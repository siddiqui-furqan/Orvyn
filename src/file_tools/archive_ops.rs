//! Real archive engine:
//! - Pure-Rust `zip` crate (MIT) for zero-dependency ZIP create, extract, inspect.
//! - Live external `7z.exe` bridge for `.7z`, `.rar`, `.tar`, `.gz`, `.zip` operations.
//! Enforces zip-slip path traversal protection and collision-safe non-destructive extraction.

use crate::file_tools::ipc::run_external_cli;
use crate::file_tools::output::{collision_safe_path, safe_extract_path};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[derive(Clone, Debug)]
pub struct ArchiveEntryInfo {
    pub name: String,
    pub uncompressed_bytes: u64,
    pub compressed_bytes: u64,
    pub is_dir: bool,
}

/// Lists entries inside a `.zip` archive without extracting anything.
pub fn inspect_zip(archive_path: &Path) -> Result<Vec<ArchiveEntryInfo>, String> {
    let file = File::open(archive_path)
        .map_err(|e| format!("Failed to open '{}': {e}", archive_path.display()))?;
    let mut zip = ZipArchive::new(file).map_err(|e| format!("Invalid ZIP archive: {e}"))?;
    let mut entries = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let f = zip
            .by_index(i)
            .map_err(|e| format!("Failed reading entry #{i}: {e}"))?;
        entries.push(ArchiveEntryInfo {
            name: f.name().to_string(),
            uncompressed_bytes: f.size(),
            compressed_bytes: f.compressed_size(),
            is_dir: f.is_dir(),
        });
    }
    Ok(entries)
}

/// Creates a `.zip` archive from one or more files or directories using Deflate compression.
pub fn create_zip(inputs: &[PathBuf], output_path: &Path) -> Result<PathBuf, String> {
    if inputs.is_empty() {
        return Err("No input files provided for ZIP creation".into());
    }
    let dir = output_path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir).map_err(|e| format!("Failed to create output folder: {e}"))?;
    let stem = output_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("archive");
    let final_path = collision_safe_path(dir, stem, "zip");
    let file =
        File::create(&final_path).map_err(|e| format!("Failed to create archive file: {e}"))?;
    let mut writer = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    for input in inputs {
        if input.is_file() {
            let name = input
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or("Invalid filename")?;
            writer
                .start_file(name, opts)
                .map_err(|e| format!("ZIP write error: {e}"))?;
            let mut src = File::open(input).map_err(|e| format!("Read error: {e}"))?;
            io::copy(&mut src, &mut writer).map_err(|e| format!("ZIP copy error: {e}"))?;
        } else if input.is_dir() {
            let base = input.parent().unwrap_or(input);
            add_dir_recursive(&mut writer, input, base, opts)?;
        }
    }
    writer
        .finish()
        .map_err(|e| format!("Failed to finalize ZIP: {e}"))?;
    Ok(final_path)
}

fn add_dir_recursive(
    writer: &mut ZipWriter<File>,
    dir: &Path,
    base: &Path,
    opts: SimpleFileOptions,
) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let path = entry.path();
        let rel = path
            .strip_prefix(base)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if path.is_dir() {
            writer
                .add_directory(format!("{rel}/"), opts)
                .map_err(|e| e.to_string())?;
            add_dir_recursive(writer, &path, base, opts)?;
        } else if path.is_file() {
            writer.start_file(rel, opts).map_err(|e| e.to_string())?;
            let mut src = File::open(&path).map_err(|e| e.to_string())?;
            io::copy(&mut src, writer).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Safely extracts a `.zip` archive into a collision-safe destination subfolder.
pub fn extract_zip(archive_path: &Path, dest_dir: &Path) -> Result<PathBuf, String> {
    let file = File::open(archive_path)
        .map_err(|e| format!("Failed to open '{}': {e}", archive_path.display()))?;
    let mut zip = ZipArchive::new(file).map_err(|e| format!("Invalid ZIP archive: {e}"))?;
    let stem = archive_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("extracted");
    let target_root = collision_safe_path(dest_dir, stem, "");
    fs::create_dir_all(&target_root).map_err(|e| format!("Failed to create extract dir: {e}"))?;

    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| format!("ZIP entry #{i} error: {e}"))?;
        let out_path = safe_extract_path(&target_root, entry.name())?;
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut out_file = File::create(&out_path).map_err(|e| e.to_string())?;
            io::copy(&mut entry, &mut out_file).map_err(|e| e.to_string())?;
        }
    }
    Ok(target_root)
}

/// Extracts an archive using an external `7z.exe` binary (supports `.7z`, `.rar`, `.tar`, `.gz`, `.zip`).
pub fn extract_with_7z(
    seven_zip_exe: &Path,
    archive_path: &Path,
    dest_dir: &Path,
    cancel: &Arc<AtomicBool>,
) -> Result<PathBuf, String> {
    let stem = archive_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("extracted");
    let target_root = collision_safe_path(dest_dir, stem, "");
    fs::create_dir_all(&target_root).map_err(|e| e.to_string())?;

    let args = vec![
        "x".to_string(),
        "-y".to_string(),
        format!("-o{}", target_root.display()),
        archive_path.to_string_lossy().to_string(),
    ];
    let (code, stderr) = run_external_cli(seven_zip_exe, &args, cancel, Duration::from_secs(300))?;
    if code != 0 {
        return Err(format!("7-Zip extraction failed (exit {code}): {stderr}"));
    }
    Ok(target_root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_create_inspect_extract_round_trip() {
        let dir = std::env::temp_dir().join(format!("orvyn_zip_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let a = dir.join("hello.txt");
        let b = dir.join("note.md");
        fs::write(&a, b"Hello ZIP from Orvyn!").unwrap();
        fs::write(&b, b"# Note\nLine 2\n").unwrap();

        let zip_path = create_zip(&[a.clone(), b.clone()], &dir.join("bundle.zip")).unwrap();
        assert!(zip_path.exists());

        let entries = inspect_zip(&zip_path).unwrap();
        assert_eq!(entries.len(), 2);

        let extracted = extract_zip(&zip_path, &dir).unwrap();
        assert_eq!(
            fs::read(extracted.join("hello.txt")).unwrap(),
            b"Hello ZIP from Orvyn!"
        );
        assert_eq!(
            fs::read(extracted.join("note.md")).unwrap(),
            b"# Note\nLine 2\n"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
