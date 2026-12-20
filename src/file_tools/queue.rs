//! Persistent job queue, rotating history log, and watch-folder rules.

use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_HISTORY_BYTES: u64 = 4 * 1024 * 1024;
static NEXT_JOB_SEQ: AtomicU64 = AtomicU64::new(1);

/// Generates a collision-free unique job ID across threads and rapid bursts.
pub fn next_job_id(prefix: &str) -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = NEXT_JOB_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{ms}-{seq}")
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum JobState {
    Queued,
    WaitingForEngine { engine: String },
    Running {
        /// `Some(0.0..=100.0)` when the engine reports real progress; `None` when indeterminate.
        #[serde(default)]
        percent: Option<f32>,
        stage: String,
    },
    Paused,
    Completed { outputs: Vec<String> },
    Failed { message: String },
    Cancelled,
    Interrupted,
}

impl JobState {
    pub fn label(&self) -> &'static str {
        match self {
            JobState::Queued => "Queued",
            JobState::WaitingForEngine { .. } => "Waiting",
            JobState::Running { .. } => "Running",
            JobState::Paused => "Paused",
            JobState::Completed { .. } => "Completed",
            JobState::Failed { .. } => "Failed",
            JobState::Cancelled => "Cancelled",
            JobState::Interrupted => "Interrupted",
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            JobState::Completed { .. }
                | JobState::Failed { .. }
                | JobState::Cancelled
                | JobState::Interrupted
        )
    }

    pub fn detail(&self) -> Option<&str> {
        match self {
            JobState::WaitingForEngine { engine } => Some(engine.as_str()),
            JobState::Running { stage, .. } => Some(stage.as_str()),
            JobState::Failed { message } => Some(message.as_str()),
            JobState::Interrupted => Some("Interrupted by restart or exit"),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct JobRecord {
    pub id: String,
    pub tool_id: String,
    pub engine_id: String,
    pub inputs: Vec<String>,
    pub output_dir: String,
    pub target_format: String,
    pub state: JobState,
    pub created_unix_s: u64,
    #[serde(default)]
    pub display_title: String,
    #[serde(default)]
    pub finished_unix_s: Option<u64>,
    #[serde(default)]
    pub supports_cancel: bool,
}

impl JobRecord {
    pub fn title(&self) -> String {
        if !self.display_title.trim().is_empty() {
            return self.display_title.clone();
        }
        let name = self
            .inputs
            .first()
            .and_then(|p| Path::new(p).file_name().and_then(|n| n.to_str()))
            .unwrap_or("file");
        let suffix = if self.inputs.len() > 1 {
            format!(" (+{})", self.inputs.len() - 1)
        } else {
            String::new()
        };
        format!("{name}{suffix} → {}", self.target_format.to_ascii_uppercase())
    }

    pub fn elapsed_secs(&self) -> u64 {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(self.created_unix_s);
        let end = self.finished_unix_s.unwrap_or(now);
        end.saturating_sub(self.created_unix_s)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: String,
    pub input_name: String,
    pub target_label: String,
    pub output_path: Option<String>,
    pub success: bool,
    pub error: Option<String>,
    pub timestamp_unix_s: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WatchFolderRule {
    pub id: String,
    pub name: String,
    pub input_dir: String,
    pub output_dir: String,
    pub extensions: Vec<String>,
    pub target_format: String,
    pub enabled: bool,
    pub processed_count: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
struct QueueFile {
    #[serde(default)]
    jobs: Vec<JobRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
struct WatchRulesFile {
    #[serde(default)]
    rules: Vec<WatchFolderRule>,
}

pub struct JobQueue {
    pub jobs: Vec<JobRecord>,
    pub history: Vec<HistoryEntry>,
    pub queue_path: PathBuf,
    pub history_path: PathBuf,
}

impl JobQueue {
    pub fn load(queue_path: &Path, history_path: &Path) -> Self {
        let mut jobs: Vec<JobRecord> = fs::read_to_string(queue_path)
            .ok()
            .and_then(|raw| toml::from_str::<QueueFile>(&raw).ok())
            .map(|q| q.jobs)
            .unwrap_or_default();

        // Any job that was mid-flight or queued during a crash/exit becomes Interrupted for safe recovery.
        for j in &mut jobs {
            if matches!(
                j.state,
                JobState::Running { .. } | JobState::WaitingForEngine { .. }
            ) {
                j.state = JobState::Interrupted;
            }
        }

        let history = load_history(history_path);
        Self {
            jobs,
            history,
            queue_path: queue_path.to_path_buf(),
            history_path: history_path.to_path_buf(),
        }
    }

    pub fn save_queue(&self) -> Result<(), String> {
        if let Some(p) = self.queue_path.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let raw = toml::to_string_pretty(&QueueFile {
            jobs: self.jobs.clone(),
        })
        .map_err(|e| e.to_string())?;
        fs::write(&self.queue_path, raw).map_err(|e| e.to_string())
    }

    pub fn append_history(&mut self, entry: HistoryEntry) {
        if let Some(p) = self.history_path.parent() {
            let _ = fs::create_dir_all(p);
        }
        // Auto-rotate at 4 MB
        if let Ok(md) = fs::metadata(&self.history_path) {
            if md.len() > MAX_HISTORY_BYTES {
                let bak = self.history_path.with_extension("jsonl.old");
                let _ = fs::rename(&self.history_path, bak);
            }
        }
        if let Ok(line) = serde_json_lite(&entry) {
            if let Ok(mut f) = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.history_path)
            {
                let _ = writeln!(f, "{line}");
            }
        }
        self.history.push(entry);
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        let _ = fs::remove_file(&self.history_path);
    }

    pub fn enqueue(&mut self, job: JobRecord) {
        self.jobs.push(job);
        let _ = self.save_queue();
    }

    pub fn clear_completed(&mut self) {
        self.jobs
            .retain(|j| !matches!(j.state, JobState::Completed { .. }));
        let _ = self.save_queue();
    }

    pub fn clear_failed(&mut self) {
        self.jobs.retain(|j| {
            !matches!(
                j.state,
                JobState::Failed { .. } | JobState::Cancelled | JobState::Interrupted
            )
        });
        let _ = self.save_queue();
    }

    pub fn mark_cancelled(&mut self, id: &str) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
            if !j.state.is_terminal() {
                j.state = JobState::Cancelled;
                j.finished_unix_s = Some(now);
            }
        }
        let _ = self.save_queue();
    }
}

fn serde_json_lite(entry: &HistoryEntry) -> Result<String, String> {
    toml::to_string(entry)
        .map(|s| s.replace('\n', " | "))
        .map_err(|e| e.to_string())
}

fn load_history(path: &Path) -> Vec<HistoryEntry> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in raw.lines() {
        let toml_block = line.replace(" | ", "\n");
        if let Ok(entry) = toml::from_str::<HistoryEntry>(&toml_block) {
            out.push(entry);
        }
    }
    out
}

pub fn load_watch_rules(path: &Path) -> Vec<WatchFolderRule> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| toml::from_str::<WatchRulesFile>(&s).ok())
        .map(|w| w.rules)
        .unwrap_or_default()
}

pub fn save_watch_rules(path: &Path, rules: &[WatchFolderRule]) -> Result<(), String> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let raw = toml::to_string_pretty(&WatchRulesFile {
        rules: rules.to_vec(),
    })
    .map_err(|e| e.to_string())?;
    fs::write(path, raw).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_recovers_running_jobs_as_interrupted() {
        let dir = std::env::temp_dir().join(format!("orvyn_q_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let qp = dir.join("queue.toml");
        let hp = dir.join("history.jsonl");

        let mut q = JobQueue::load(&qp, &hp);
        q.enqueue(JobRecord {
            id: "j1".into(),
            tool_id: "subs.convert".into(),
            engine_id: "media-subs".into(),
            inputs: vec!["movie.srt".into()],
            output_dir: dir.to_string_lossy().into(),
            target_format: "vtt".into(),
            state: JobState::Running {
                percent: Some(50.0),
                stage: "Converting".into(),
            },
            created_unix_s: 1,
            display_title: "movie.srt → VTT".into(),
            finished_unix_s: None,
            supports_cancel: true,
        });

        let reloaded = JobQueue::load(&qp, &hp);
        assert_eq!(reloaded.jobs.len(), 1);
        assert_eq!(reloaded.jobs[0].state, JobState::Interrupted);

        let _ = fs::remove_dir_all(&dir);
    }
}
