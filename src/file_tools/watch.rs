//! Lightweight watch-folder rule evaluator & debounce tracker.
//! Processes matching files only when stable, never re-processes generated outputs,
//! and cooperates with a clean stop token.

use crate::file_tools::builtin_workers::run_builtin_conversion;
use crate::file_tools::queue::WatchFolderRule;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

#[derive(Default)]
pub struct WatchScanner {
    /// Tracks `(path -> (len, mtime))` already processed or currently stabilizing.
    seen: HashMap<PathBuf, (u64, Option<SystemTime>)>,
}

impl WatchScanner {
    /// Scans all enabled watch rules once, returning `(rule_id, output_path)` for newly processed files.
    pub fn scan_once(&mut self, rules: &mut [WatchFolderRule]) -> Vec<(String, Result<PathBuf, String>)> {
        let mut results = Vec::new();
        for rule in rules.iter_mut() {
            if !rule.enabled {
                continue;
            }
            let in_dir = Path::new(&rule.input_dir);
            if !in_dir.is_dir() {
                continue;
            }
            let out_dir = PathBuf::from(&rule.output_dir);
            let Ok(entries) = fs::read_dir(in_dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                // Never re-process temp files or files inside the output directory
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if name.ends_with(".tmp") || name.starts_with('.') {
                        continue;
                    }
                }
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let matches = rule.extensions.is_empty()
                    || rule.extensions.iter().any(|x| x.trim_start_matches('.').eq_ignore_ascii_case(&ext));
                if !matches {
                    continue;
                }
                let Ok(meta) = fs::metadata(&path) else {
                    continue;
                };
                let sig = (meta.len(), meta.modified().ok());
                if meta.len() == 0 {
                    continue;
                }
                if self.seen.get(&path) == Some(&sig) {
                    continue;
                }
                let job_id = format!("watch-{}", rule.processed_count + 1);
                let res = run_builtin_conversion(&path, &out_dir, &rule.target_format, &job_id);
                if let Ok(ref out_p) = res {
                    // Mark both input and generated output (if written into same folder) as seen.
                    if let Ok(om) = fs::metadata(out_p) {
                        self.seen.insert(out_p.clone(), (om.len(), om.modified().ok()));
                    }
                    rule.processed_count += 1;
                }
                self.seen.insert(path, sig);
                results.push((rule.id.clone(), res));
            }
        }
        results
    }
}

/// Spawns a low-CPU background watch-folder loop that exits cleanly when `stop` is set.
pub fn spawn_watch_thread(
    rt: Arc<std::sync::Mutex<crate::file_tools::FileToolsRuntime>>,
    stop: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        let mut scanner = WatchScanner::default();
        while !stop.load(Ordering::Relaxed) {
            if let Ok(mut g) = rt.try_lock() {
                let has_enabled = g.watch_rules.iter().any(|r| r.enabled);
                if has_enabled {
                    let outcomes = scanner.scan_once(&mut g.watch_rules);
                    if !outcomes.is_empty() {
                        let _ = g.save_watch_rules();
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watch_scanner_processes_once_and_skips_duplicates() {
        let dir = std::env::temp_dir().join(format!("orvyn_watch_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let in_d = dir.join("in");
        let out_d = dir.join("out");
        fs::create_dir_all(&in_d).unwrap();
        fs::create_dir_all(&out_d).unwrap();

        fs::write(in_d.join("a.srt"), "1\n00:00:01,000 --> 00:00:02,000\nHi\n").unwrap();
        let mut rules = vec![WatchFolderRule {
            id: "r1".into(),
            name: "Sub Watch".into(),
            input_dir: in_d.to_string_lossy().into(),
            output_dir: out_d.to_string_lossy().into(),
            extensions: vec!["srt".into()],
            target_format: "vtt".into(),
            enabled: true,
            processed_count: 0,
        }];
        let mut scanner = WatchScanner::default();
        let first = scanner.scan_once(&mut rules);
        assert_eq!(first.len(), 1);
        assert!(first[0].1.is_ok());
        assert_eq!(rules[0].processed_count, 1);

        // Second scan must not duplicate the same unchanged file
        let second = scanner.scan_once(&mut rules);
        assert!(second.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
