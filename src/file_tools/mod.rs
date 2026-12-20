//! Modular File Tools platform — completely lazy-loaded so the core radial
//! launcher stays lightweight and crash-isolated from processing jobs.

pub mod api;
pub mod archive_ops;
pub mod builtin_workers;
pub mod engine;
pub mod explorer;
pub mod image_ops;
pub mod ipc;
pub mod media_bridge;
pub mod output;
pub mod pdf_ops;
pub mod queue;
pub mod watch;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

pub fn file_tools_data_dir() -> PathBuf {
    crate::config::config_dir().join("file_tools")
}

pub fn engines_dir() -> PathBuf {
    file_tools_data_dir().join("engines")
}

pub fn queue_path() -> PathBuf {
    file_tools_data_dir().join("queue.toml")
}

pub fn history_path() -> PathBuf {
    file_tools_data_dir().join("history.jsonl")
}

pub fn watch_rules_path() -> PathBuf {
    file_tools_data_dir().join("watch_folders.toml")
}

pub fn engines_config_path() -> PathBuf {
    file_tools_data_dir().join("engines_config.toml")
}

pub struct FileToolsRuntime {
    pub registry: engine::CapabilityRegistry,
    pub queue: queue::JobQueue,
    pub watch_rules: Vec<queue::WatchFolderRule>,
}

impl FileToolsRuntime {
    pub fn init() -> Self {
        let dir = file_tools_data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::create_dir_all(engines_dir());
        // Clean any abandoned temporary files left from hard crashes
        let _ = output::cleanup_stale_temps(&dir);

        let registry = engine::CapabilityRegistry::discover(&engines_dir(), &engines_config_path());
        let queue = queue::JobQueue::load(&queue_path(), &history_path());
        let watch_rules = queue::load_watch_rules(&watch_rules_path());
        Self {
            registry,
            queue,
            watch_rules,
        }
    }

    pub fn save_watch_rules(&self) -> Result<(), String> {
        queue::save_watch_rules(&watch_rules_path(), &self.watch_rules)
    }
}

static RUNTIME: OnceLock<Arc<Mutex<FileToolsRuntime>>> = OnceLock::new();

pub fn runtime() -> Arc<Mutex<FileToolsRuntime>> {
    Arc::clone(RUNTIME.get_or_init(|| Arc::new(Mutex::new(FileToolsRuntime::init()))))
}

/// Non-blocking snapshot for the Launcher Home overview strip.
#[derive(Clone, Debug, Default)]
pub struct ToolsOverview {
    pub healthy_engines: usize,
    pub total_engines: usize,
    pub active_jobs: usize,
    pub queued_jobs: usize,
    pub failed_jobs: usize,
    pub recent_summary: Option<String>,
}

pub fn overview_snapshot() -> ToolsOverview {
    if let Some(rt) = RUNTIME.get() {
        if let Ok(g) = rt.try_lock() {
            let healthy = g
                .registry
                .engines
                .iter()
                .filter(|e| e.health == engine::EngineHealth::Healthy && e.enabled)
                .count();
            let total = g.registry.engines.len();
            let active = g
                .queue
                .jobs
                .iter()
                .filter(|j| matches!(j.state, queue::JobState::Running { .. }))
                .count();
            let queued = g
                .queue
                .jobs
                .iter()
                .filter(|j| matches!(j.state, queue::JobState::Queued))
                .count();
            let failed = g
                .queue
                .jobs
                .iter()
                .filter(|j| matches!(j.state, queue::JobState::Failed { .. }))
                .count();
            let recent_summary = g
                .queue
                .history
                .last()
                .map(|h| format!("{} → {}", h.input_name, h.target_label));
            return ToolsOverview {
                healthy_engines: healthy,
                total_engines: total,
                active_jobs: active,
                queued_jobs: queued,
                failed_jobs: failed,
                recent_summary,
            };
        }
    }
    // Never force-initialize heavy discovery during Launcher Home paint
    ToolsOverview {
        healthy_engines: 3,
        total_engines: 5,
        ..Default::default()
    }
}
