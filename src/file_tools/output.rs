//! Non-destructive output naming, atomic temp-to-final writes, and path-traversal protection.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);
const MAX_EXEC_LOG_BYTES: u64 = 512 * 1024;

/// Appends a diagnostic execution record (never file contents) to `file_tools/execution.log`.
pub fn log_exec(message: &str) {
    let dir = crate::file_tools::file_tools_data_dir();
    let _ = fs::create_dir_all(&dir);
    let log_path = dir.join("execution.log");
    if let Ok(md) = fs::metadata(&log_path) {
        if md.len() > MAX_EXEC_LOG_BYTES {
            let bak = dir.join("execution.log.old");
            let _ = fs::rename(&log_path, bak);
        }
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&log_path) {
        let _ = writeln!(f, "[{ts}] {message}");
    }
}

/// Returns a guaranteed-non-empty parent directory for `path`.
pub fn safe_parent_dir(path: &Path) -> PathBuf {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// Structured diagnostic context logged during atomic output commit.
#[derive(Clone, Debug, Default)]
pub struct CommitContext<'a> {
    pub job_id: &'a str,
    pub op: &'a str,
    pub src: Option<&'a Path>,
}

/// Splits a raw filesystem / commit error string into `(concise_summary, full_details)`
/// suitable for UI display in Job Queue rows and toast notifications.
pub fn summarize_error(raw: &str) -> (String, String) {
    let lower = raw.to_ascii_lowercase();
    let summary = if lower.contains("controlled folder access")
        || lower.contains("ransomware protection")
        || lower.contains("windows protected this folder")
    {
        "Windows protected this folder from modification.".to_string()
    } else if lower.contains("failed to decode image") || lower.contains("invalid png signature") || lower.contains("format error") {
        "Could not read this image file. It may be corrupted or not a valid image.".to_string()
    } else if lower.contains("sharing violation") || lower.contains("being used by another process") || lower.contains("os error 32") {
        "Output file is currently in use by another app. Close it and try again.".to_string()
    } else if lower.contains("access is denied") || lower.contains("permission denied") || lower.contains("os error 5") {
        "Permission denied while writing output. Check folder permissions or choose a different output folder.".to_string()
    } else if lower.contains("cannot find the path specified") || lower.contains("os error 3") {
        "The destination folder could not be found. Check that the folder still exists.".to_string()
    } else if lower.contains("disk full") || lower.contains("not enough space") || lower.contains("os error 112") {
        "Not enough free disk space to save the output file.".to_string()
    } else if lower.contains("cancelled by user") {
        "Operation cancelled before completion.".to_string()
    } else {
        // Take the first concise line up to ~150 chars without exposing noisy temp paths in the headline.
        let first_line = raw.lines().next().unwrap_or(raw).trim();
        if first_line.len() > 150 {
            let cut = first_line
                .char_indices()
                .take_while(|(i, _)| *i < 147)
                .last()
                .map(|(i, c)| i + c.len_utf8())
                .unwrap_or(147);
            format!("{}…", first_line[..cut].trim_end())
        } else {
            first_line.to_string()
        }
    };
    (summary, raw.to_string())
}

fn is_likely_cfa_protected_path(path: &Path) -> bool {
    let s = path.to_string_lossy().to_ascii_lowercase().replace('/', "\\");
    ["\\pictures\\", "\\documents\\", "\\desktop\\", "\\videos\\", "\\music\\"]
        .iter()
        .any(|seg| s.contains(seg))
}

fn should_retry_windows_lock(err: &std::io::Error) -> bool {
    matches!(err.raw_os_error(), Some(32) | Some(33))
}

/// Creates a short, safe temporary file for writing `target_path`.
/// First tries the sibling directory (for same-volume atomic rename).
/// If that directory cannot create the temp file (e.g. Controlled Folder Access, long path, or
/// read-only location), falls back to `std::env::temp_dir()`.
/// Returns `(file, tmp_path, is_fallback)`.
pub fn create_temp_file_for(target_path: &Path) -> Result<(File, PathBuf, bool), String> {
    let parent = safe_parent_dir(target_path);
    if let Err(e) = fs::create_dir_all(&parent) {
        log_exec(&format!(
            "WARN op='create_dir_all' dest='{}' dest_parent='{}' dest_parent_exists={} os_error={:?} err='{e}'",
            target_path.display(),
            parent.display(),
            parent.exists(),
            e.raw_os_error()
        ));
    }
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let tmp_name = format!("orvyn_tmp_{pid}_{seq}.tmp");
    let sibling_tmp = parent.join(&tmp_name);

    match File::create(&sibling_tmp) {
        Ok(f) => Ok((f, sibling_tmp, false)),
        Err(sibling_err) => {
            log_exec(&format!(
                "WARN op='create_sibling_temp' tmp='{}' dest='{}' dest_parent_exists={} os_error={:?} err='{sibling_err}' — trying system temp",
                sibling_tmp.display(),
                target_path.display(),
                parent.exists(),
                sibling_err.raw_os_error()
            ));
            let sys_dir = std::env::temp_dir();
            let _ = fs::create_dir_all(&sys_dir);
            let fallback_tmp = sys_dir.join(&tmp_name);
            match File::create(&fallback_tmp) {
                Ok(f) => Ok((f, fallback_tmp, true)),
                Err(sys_err) => {
                    let msg = format!(
                        "Could not create temp file. Sibling '{}' error (os {:?}): {sibling_err}. Fallback '{}' error (os {:?}): {sys_err}.",
                        sibling_tmp.display(),
                        sibling_err.raw_os_error(),
                        fallback_tmp.display(),
                        sys_err.raw_os_error()
                    );
                    log_exec(&format!("ERROR op='create_fallback_temp' final_state='failed' {msg}"));
                    Err(msg)
                }
            }
        }
    }
}

/// Validates that `tmp` is non-empty and commits it to `target_path` with full diagnostic logging.
pub fn commit_temp_file(
    tmp: &Path,
    target_path: &Path,
    used_fallback: bool,
) -> Result<PathBuf, String> {
    commit_temp_file_ctx(tmp, target_path, used_fallback, &CommitContext::default())
}

/// Validates that `tmp` exists and is non-empty, handles Windows sharing violations and collision
/// re-checks, detects likely Controlled Folder Access blocks, verifies final output existence
/// and size, and logs complete diagnostics to `file_tools/execution.log`.
pub fn commit_temp_file_ctx(
    tmp: &Path,
    target_path: &Path,
    used_fallback: bool,
    ctx: &CommitContext<'_>,
) -> Result<PathBuf, String> {
    let job_id = if ctx.job_id.is_empty() { "-" } else { ctx.job_id };
    let op = if ctx.op.is_empty() { "-" } else { ctx.op };
    let src_s = ctx
        .src
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "-".into());

    let parent = safe_parent_dir(target_path);
    let tmp_exists = tmp.exists();
    let meta = match fs::metadata(tmp) {
        Ok(m) => m,
        Err(e) => {
            let _ = fs::remove_file(tmp);
            let msg = format!(
                "Output validation failed for '{}': {e}",
                tmp.display()
            );
            log_exec(&format!(
                "ERROR job='{job_id}' op='{op}' src='{src_s}' dest='{}' tmp='{}' tmp_exists={tmp_exists} tmp_size=0 dest_parent_exists={} failing_op='metadata' os_error={:?} final_state='failed' err='{msg}'",
                target_path.display(),
                tmp.display(),
                parent.exists(),
                e.raw_os_error()
            ));
            return Err(msg);
        }
    };
    let tmp_size = meta.len();
    if tmp_size == 0 {
        let _ = fs::remove_file(tmp);
        let msg = format!("Encoded output was empty for '{}'", target_path.display());
        log_exec(&format!(
            "ERROR job='{job_id}' op='{op}' src='{src_s}' dest='{}' tmp='{}' tmp_exists=true tmp_size=0 dest_parent_exists={} failing_op='validate_non_empty' os_error=None final_state='failed' err='{msg}'",
            target_path.display(),
            tmp.display(),
            parent.exists()
        ));
        return Err(msg);
    }

    if let Err(e) = fs::create_dir_all(&parent) {
        let _ = fs::remove_file(tmp);
        let msg = format!(
            "Failed to create output folder '{}': {e}",
            parent.display()
        );
        log_exec(&format!(
            "ERROR job='{job_id}' op='{op}' src='{src_s}' dest='{}' tmp='{}' tmp_exists=true tmp_size={tmp_size} dest_parent_exists={} failing_op='create_dir_all' os_error={:?} final_state='failed' err='{msg}'",
            target_path.display(),
            tmp.display(),
            parent.exists(),
            e.raw_os_error()
        ));
        return Err(msg);
    }

    // Re-check collision right before commit so concurrent jobs never overwrite existing files.
    let final_target = if target_path.exists() {
        let stem = target_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("output");
        let ext = target_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        collision_safe_path(&parent, stem, ext)
    } else {
        target_path.to_path_buf()
    };

    let dest_parent_exists = parent.exists();
    log_exec(&format!(
        "COMMIT job='{job_id}' op='{op}' src='{src_s}' dest='{}' tmp='{}' tmp_exists=true tmp_size={tmp_size} dest_parent_exists={dest_parent_exists} used_fallback={used_fallback}",
        final_target.display(),
        tmp.display()
    ));

    // Try atomic rename first when on the same directory/volume (with bounded retry for transient locks).
    if !used_fallback {
        let mut last_rename_err = None;
        for attempt in 0..3 {
            match fs::rename(tmp, &final_target) {
                Ok(()) => {
                    return verify_committed_output(&final_target, tmp_size, job_id, op, &src_s);
                }
                Err(rename_err) => {
                    let retry = should_retry_windows_lock(&rename_err) && attempt < 2;
                    log_exec(&format!(
                        "WARN job='{job_id}' op='{op}' failing_op='rename' attempt={} os_error={:?} tmp='{}' dest='{}' err='{rename_err}'",
                        attempt + 1,
                        rename_err.raw_os_error(),
                        tmp.display(),
                        final_target.display()
                    ));
                    last_rename_err = Some(rename_err);
                    if retry {
                        std::thread::sleep(std::time::Duration::from_millis(40));
                    } else {
                        break;
                    }
                }
            }
        }
        if let Some(e) = last_rename_err {
            log_exec(&format!(
                "WARN job='{job_id}' op='{op}' rename exhausted (os {:?}), falling back to copy+remove",
                e.raw_os_error()
            ));
        }
    }

    // Cross-volume or fallback commit: copy then verify then remove temp.
    let mut last_copy_err = None;
    for attempt in 0..3 {
        match fs::copy(tmp, &final_target) {
            Ok(_) => {
                let res = verify_committed_output(&final_target, tmp_size, job_id, op, &src_s);
                let _ = fs::remove_file(tmp);
                return res;
            }
            Err(copy_err) => {
                let retry = should_retry_windows_lock(&copy_err) && attempt < 2;
                log_exec(&format!(
                    "WARN job='{job_id}' op='{op}' failing_op='copy' attempt={} os_error={:?} tmp='{}' dest='{}' tmp_exists={} tmp_size={tmp_size} dest_parent_exists={} err='{copy_err}'",
                    attempt + 1,
                    copy_err.raw_os_error(),
                    tmp.display(),
                    final_target.display(),
                    tmp.exists(),
                    parent.exists()
                ));
                last_copy_err = Some(copy_err);
                if retry {
                    std::thread::sleep(std::time::Duration::from_millis(40));
                } else {
                    break;
                }
            }
        }
    }

    let copy_err = last_copy_err.expect("at least one copy attempt ran");
    let raw_code = copy_err.raw_os_error();
    let _ = fs::remove_file(tmp);

    // Accurate Windows Controlled Folder Access diagnosis:
    // When tmp exists and is valid, destination parent exists, sibling temp creation failed
    // (used_fallback == true), and CopyFileExW returns ERROR_FILE_NOT_FOUND (2) or ERROR_ACCESS_DENIED (5)
    // on a Windows protected user library, Windows Defender Controlled Folder Access blocked the write.
    let likely_cfa = used_fallback
        && dest_parent_exists
        && matches!(raw_code, Some(2) | Some(5))
        && is_likely_cfa_protected_path(&final_target);

    let msg = if likely_cfa {
        format!(
            "Windows protected this folder from modification.\nControlled Folder Access blocked saving to '{}'.\n\n1. Choose a different output folder, such as Downloads.\n2. Or open Windows Security.\n3. Go to Virus & threat protection → Ransomware protection → Allow an app through Controlled folder access.\n4. Add the installed Orvyn executable if you trust it.\n\nTechnical details: destination '{}' from temp '{}' (os error {:?}: {copy_err})",
            parent.display(),
            final_target.display(),
            tmp.display(),
            raw_code
        )
    } else {
        format!(
            "Failed to commit output '{}' from '{}' (os error {:?}): {copy_err}",
            final_target.display(),
            tmp.display(),
            raw_code
        )
    };
    log_exec(&format!(
        "ERROR job='{job_id}' op='{op}' src='{src_s}' dest='{}' tmp='{}' tmp_exists={tmp_exists} tmp_size={tmp_size} dest_parent_exists={dest_parent_exists} failing_op='copy' os_error={raw_code:?} likely_cfa={likely_cfa} final_state='failed' err='{msg}'",
        final_target.display(),
        tmp.display()
    ));
    Err(msg)
}

fn verify_committed_output(
    final_target: &Path,
    expected_min_size: u64,
    job_id: &str,
    op: &str,
    src_s: &str,
) -> Result<PathBuf, String> {
    match fs::metadata(final_target) {
        Ok(m) if m.len() > 0 => {
            log_exec(&format!(
                "COMMITTED job='{job_id}' op='{op}' src='{src_s}' dest='{}' size={} expected_size={expected_min_size} final_state='completed'",
                final_target.display(),
                m.len()
            ));
            Ok(final_target.to_path_buf())
        }
        Ok(m) => {
            let msg = format!(
                "Output verification failed: '{}' is empty ({} bytes)",
                final_target.display(),
                m.len()
            );
            log_exec(&format!(
                "ERROR job='{job_id}' op='{op}' src='{src_s}' dest='{}' failing_op='verify_final' size=0 final_state='failed' err='{msg}'",
                final_target.display()
            ));
            Err(msg)
        }
        Err(e) => {
            let msg = format!(
                "Output verification failed: '{}' does not exist after commit (os {:?}): {e}",
                final_target.display(),
                e.raw_os_error()
            );
            log_exec(&format!(
                "ERROR job='{job_id}' op='{op}' src='{src_s}' dest='{}' failing_op='verify_final' os_error={:?} final_state='failed' err='{msg}'",
                final_target.display(),
                e.raw_os_error()
            ));
            Err(msg)
        }
    }
}

/// Generates a collision-safe output path beside `output_dir` (never overwrites existing files).
/// Example: `photo.webp`, `photo (1).webp`, `photo (2).webp`.
pub fn collision_safe_path(output_dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let clean_ext = ext.trim_start_matches('.');
    let first = if clean_ext.is_empty() {
        output_dir.join(stem)
    } else {
        output_dir.join(format!("{stem}.{clean_ext}"))
    };
    if !first.exists() {
        return first;
    }
    for n in 1..10_000u32 {
        let candidate = if clean_ext.is_empty() {
            output_dir.join(format!("{stem} ({n})"))
        } else {
            output_dir.join(format!("{stem} ({n}).{clean_ext}"))
        };
        if !candidate.exists() {
            return candidate;
        }
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    if clean_ext.is_empty() {
        output_dir.join(format!("{stem} ({ts})"))
    } else {
        output_dir.join(format!("{stem} ({ts}).{clean_ext}"))
    }
}

/// Returns a sibling temporary file path used for atomic write-then-rename.
pub fn temp_sibling_path(final_path: &Path, job_id: &str) -> PathBuf {
    let name = final_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("output");
    let safe_id: String = job_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    final_path.with_file_name(format!(".{name}.orvyn.{safe_id}.tmp"))
}

/// Atomically writes `bytes` via a sibling temp file, renaming to `final_path` only on success.
pub fn write_bytes_atomic(final_path: &Path, job_id: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    if let Some(parent) = final_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create output folder '{}': {e}", parent.display()))?;
    }
    let tmp = temp_sibling_path(final_path, job_id);
    if let Err(e) = fs::write(&tmp, bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Failed to write temp file: {e}"));
    }
    // Re-check collision right before commit so concurrent workers never overwrite each other.
    let target = if final_path.exists() {
        let dir = final_path.parent().unwrap_or_else(|| Path::new("."));
        let stem = final_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("output");
        let ext = final_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        collision_safe_path(dir, stem, ext)
    } else {
        final_path.to_path_buf()
    };
    if let Err(e) = fs::rename(&tmp, &target) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Failed to commit output file: {e}"));
    }
    Ok(target)
}

/// Validates an archive entry path against zip-slip / directory traversal attacks.
pub fn safe_extract_path(dest_root: &Path, entry_name: &str) -> Result<PathBuf, String> {
    let normalized = entry_name.replace('\\', "/");
    let rel = Path::new(&normalized);
    if rel.is_absolute() {
        return Err(format!("Rejected absolute archive entry path: {entry_name}"));
    }
    let mut clean = PathBuf::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("Rejected unsafe archive entry path: {entry_name}"));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err("Empty archive entry path".into());
    }
    Ok(dest_root.join(clean))
}

/// Cleans up abandoned `.orvyn.*.tmp` files older than a crash/restart in `dir`.
pub fn cleanup_stale_temps(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.contains(".orvyn.") && name.ends_with(".tmp") && fs::remove_file(&path).is_ok()
                {
                    removed += 1;
                }
            }
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collision_safe_naming_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("orvyn_col_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let p0 = collision_safe_path(&dir, "photo", "webp");
        assert_eq!(p0.file_name().unwrap(), "photo.webp");
        fs::write(&p0, b"a").unwrap();

        let p1 = collision_safe_path(&dir, "photo", "webp");
        assert_eq!(p1.file_name().unwrap(), "photo (1).webp");
        fs::write(&p1, b"b").unwrap();

        let p2 = collision_safe_path(&dir, "photo", "webp");
        assert_eq!(p2.file_name().unwrap(), "photo (2).webp");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn safe_extract_blocks_path_traversal() {
        let root = Path::new("C:\\extract");
        assert!(safe_extract_path(root, "../evil.exe").is_err());
        assert!(safe_extract_path(root, "sub/../../evil.exe").is_err());
        assert!(safe_extract_path(root, "C:\\Windows\\System32\\cmd.exe").is_err());
        assert!(safe_extract_path(root, "/etc/passwd").is_err());
        let ok = safe_extract_path(root, "docs/readme.txt").unwrap();
        assert!(ok.ends_with("docs\\readme.txt") || ok.ends_with("docs/readme.txt"));
    }

    #[test]
    fn atomic_write_commits_cleanly_and_leaves_no_tmp() {
        let dir = std::env::temp_dir().join(format!("orvyn_atom_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let target = dir.join("out.txt");
        let committed = write_bytes_atomic(&target, "job-1", b"hello orvyn").unwrap();
        assert_eq!(committed, target);
        assert_eq!(fs::read(&target).unwrap(), b"hello orvyn");
        assert!(!temp_sibling_path(&target, "job-1").exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
