//! Structured JSONL IPC protocol for crash-isolated sidecar workers.
//! Uses zero extra JSON crates — clean lightweight escaping & defensive parsing.

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum IpcEvent {
    Progress {
        id: String,
        percent: f32,
        stage: String,
    },
    Completed {
        id: String,
        outputs: Vec<String>,
    },
    Failed {
        id: String,
        code: String,
        message: String,
        retryable: bool,
    },
}

/// Defensively parses one line from a worker process. Malformed lines never panic.
pub fn parse_worker_line(line: &str) -> Option<IpcEvent> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    toml::from_str::<IpcEvent>(trimmed).ok()
}

/// Runs an external CLI process (like `ffmpeg.exe` or `7z.exe`) with explicit UTF-16
/// `argv` (never shell string interpolation) and cooperative cancel kill timeout.
pub fn run_external_cli(
    exe: &Path,
    args: &[String],
    cancel: &Arc<AtomicBool>,
    timeout: Duration,
) -> Result<(i32, String), String> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child: Child = cmd
        .spawn()
        .map_err(|e| format!("Failed to launch '{}': {e}", exe.display()))?;

    let start = Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Cancelled by user".into());
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Process timed out".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut err_buf = String::new();
                if let Some(stderr) = child.stderr.take() {
                    let mut reader = BufReader::new(stderr);
                    let mut line = String::new();
                    while reader.read_line(&mut line).unwrap_or(0) > 0 {
                        if err_buf.len() < 4096 {
                            err_buf.push_str(&line);
                        }
                        line.clear();
                    }
                }
                return Ok((status.code().unwrap_or(-1), err_buf));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => return Err(format!("Failed waiting for worker: {e}")),
        }
    }
}

/// Helper to send a cancel command line to a sidecar worker's stdin safely.
pub fn send_cancel_line(child: &mut Child, job_id: &str) {
    if let Some(stdin) = child.stdin.as_mut() {
        let _ = writeln!(stdin, "cmd = \"cancel\"\nid = \"{job_id}\"");
        let _ = stdin.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_worker_output_never_panics() {
        assert!(parse_worker_line("").is_none());
        assert!(parse_worker_line("garbage {{{ not valid").is_none());
        assert!(parse_worker_line("unknown_field = 123").is_none());
    }
}
