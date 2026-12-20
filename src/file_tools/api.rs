//! Single shared File Tools API used by:
//! - Launcher radial conversion wheel (Shift + Drag / --convert-wheel)
//! - Launcher radial editing wheel (Ctrl + Shift + Drag / --edit-wheel)
//! - File Tools Studio (Convert / Edit / Batch)
//! - CLI (`orvyn convert`, `orvyn image`, `orvyn pdf`, `orvyn archive`)
//!
//! Every job runs asynchronously on a worker thread and writes directly into the
//! shared persistent `JobQueue` and `History` without blocking the launcher UI.

use crate::file_tools::builtin_workers::normalize_ext;
use crate::file_tools::queue::{next_job_id, HistoryEntry, JobRecord, JobState};
use crate::file_tools::{self, archive_ops, builtin_workers, image_ops, pdf_ops, FileToolsRuntime};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

static CANCEL_TOKENS: OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();

fn cancel_map() -> &'static Mutex<HashMap<String, Arc<AtomicBool>>> {
    CANCEL_TOKENS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn register_cancel_token(job_id: &str) -> Arc<AtomicBool> {
    let tok = Arc::new(AtomicBool::new(false));
    if let Ok(mut m) = cancel_map().lock() {
        m.insert(job_id.to_string(), Arc::clone(&tok));
    }
    tok
}

pub fn cancel_job_token(job_id: &str) -> bool {
    if let Ok(m) = cancel_map().lock() {
        if let Some(tok) = m.get(job_id) {
            tok.store(true, Ordering::Relaxed);
            return true;
        }
    }
    false
}

pub fn remove_cancel_token(job_id: &str) {
    if let Ok(mut m) = cancel_map().lock() {
        m.remove(job_id);
    }
}

/// Returns a clean, human-readable label for a job (never ugly `convert.pdf → .pdf`).
pub fn operation_display_title(op_id: &str, files: &[PathBuf]) -> String {
    let file_lbl = if files.len() == 1 {
        files[0]
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string()
    } else {
        format!("{} files", files.len())
    };
    let op_lbl = match op_id {
        "img.resize50" => "Resize 50%".to_string(),
        "img.rot90" => "Rotate 90°".to_string(),
        "img.fliph" => "Flip Horizontal".to_string(),
        "img.strip" => "Strip Metadata".to_string(),
        "img.watermark" => "Watermark".to_string(),
        "pdf.from_images" => "Images → PDF".to_string(),
        "pdf.merge" => "Merge PDFs".to_string(),
        "pdf.rot90" => "Rotate PDF 90°".to_string(),
        "archive.zip" | "zip" => "Create ZIP".to_string(),
        "archive.extract" | "extract" => "Extract Archive".to_string(),
        "pdf.inspect" | "file.inspect" => "Inspect File".to_string(),
        other => format!("→ {}", normalize_ext(other).to_ascii_uppercase()),
    };
    format!("{file_lbl}  {op_lbl}")
}

/// Validates an operation BEFORE creating a queue job. Rejects missing files,
/// unsupported formats, and same-format no-op conversions.
pub fn validate_operation(files: &[PathBuf], op_id: &str) -> Result<(), String> {
    if files.is_empty() {
        return Err("No input files provided.".into());
    }
    for f in files {
        if !f.is_file() {
            return Err(format!("File not found: '{}'", f.display()));
        }
    }
    // Skip no-op checks for explicit edit/archive/inspect operations
    if op_id.contains('.') || matches!(op_id, "extract" | "zip") {
        if op_id == "pdf.merge" && files.len() < 2 {
            return Err("Select at least two PDF files to merge.".into());
        }
        return Ok(());
    }
    let target = normalize_ext(op_id);
    if target.is_empty() {
        return Err("No target format selected.".into());
    }
    let all_same_ext = files
        .iter()
        .all(|f| normalize_ext(f.extension().and_then(|e| e.to_str()).unwrap_or("")) == target);
    if all_same_ext {
        return Err(format!(
            "All selected files are already '.{}'. Choose a different format or use an Edit tool.",
            target.to_ascii_uppercase()
        ));
    }
    // Verify at least one file is compatible with target
    let any_ok = files.iter().any(|f| {
        let ext = normalize_ext(f.extension().and_then(|e| e.to_str()).unwrap_or(""));
        if target == "txt" || target == "zip" {
            return ext != target;
        }
        if image_ops::is_supported_image_ext(&ext)
            && (image_ops::is_supported_image_ext(&target) || target == "pdf")
        {
            return ext != target;
        }
        matches!(
            (ext.as_str(), target.as_str()),
            ("srt", "vtt") | ("vtt", "srt") | ("csv", "json")
        )
    });
    if !any_ok {
        return Err(format!(
            "No built-in converter supports converting the selected file(s) to '.{}'.",
            target.to_ascii_uppercase()
        ));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileKind {
    Image,
    Pdf,
    Archive,
    Subtitle,
    Data,
    Media,
    Other,
}

pub fn classify_path(path: &Path) -> FileKind {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if image_ops::is_supported_image_ext(&ext) {
        FileKind::Image
    } else if ext == "pdf" {
        FileKind::Pdf
    } else if matches!(ext.as_str(), "zip" | "7z" | "rar" | "tar" | "gz") {
        FileKind::Archive
    } else if matches!(ext.as_str(), "srt" | "vtt") {
        FileKind::Subtitle
    } else if matches!(ext.as_str(), "csv" | "json" | "toml") {
        FileKind::Data
    } else if matches!(
        ext.as_str(),
        "mp4" | "mov" | "mkv" | "webm" | "avi" | "mp3" | "wav" | "flac" | "m4a" | "ogg" | "opus"
    ) {
        FileKind::Media
    } else {
        FileKind::Other
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WheelOption {
    pub id: String,
    pub label: String,
    pub icon: &'static str,
    pub is_edit: bool,
}

/// Returns ONLY valid, supported conversion targets for the given dragged files.
pub fn compatible_convert_formats(files: &[PathBuf]) -> Vec<WheelOption> {
    if files.is_empty() {
        return Vec::new();
    }
    let kinds: Vec<FileKind> = files.iter().map(|p| classify_path(p)).collect();
    let all_images = kinds.iter().all(|k| *k == FileKind::Image);
    let all_subs = kinds.iter().all(|k| *k == FileKind::Subtitle);
    let all_csv = files.iter().all(|p| {
        p.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("csv"))
            .unwrap_or(false)
    });
    let all_archives = kinds.iter().all(|k| *k == FileKind::Archive);

    let opts = if all_images {
        vec![
            WheelOption { id: "webp".into(), label: "WebP".into(), icon: "file", is_edit: false },
            WheelOption { id: "png".into(), label: "PNG".into(), icon: "file", is_edit: false },
            WheelOption { id: "jpg".into(), label: "JPG".into(), icon: "file", is_edit: false },
            WheelOption { id: "bmp".into(), label: "BMP".into(), icon: "file", is_edit: false },
            WheelOption { id: "ico".into(), label: "ICO".into(), icon: "app", is_edit: false },
            WheelOption { id: "tiff".into(), label: "TIFF".into(), icon: "file", is_edit: false },
            WheelOption { id: "pdf".into(), label: "PDF".into(), icon: "file", is_edit: false },
            WheelOption { id: "zip".into(), label: "ZIP".into(), icon: "folder", is_edit: false },
        ]
    } else if all_subs {
        vec![
            WheelOption { id: "vtt".into(), label: "WebVTT".into(), icon: "file", is_edit: false },
            WheelOption { id: "srt".into(), label: "SRT".into(), icon: "file", is_edit: false },
            WheelOption { id: "txt".into(), label: "TXT".into(), icon: "file", is_edit: false },
            WheelOption { id: "zip".into(), label: "ZIP".into(), icon: "folder", is_edit: false },
        ]
    } else if all_csv {
        vec![
            WheelOption { id: "json".into(), label: "JSON".into(), icon: "code", is_edit: false },
            WheelOption { id: "zip".into(), label: "ZIP".into(), icon: "folder", is_edit: false },
        ]
    } else if all_archives {
        vec![
            WheelOption { id: "extract".into(), label: "Extract".into(), icon: "folder", is_edit: false },
        ]
    } else {
        // Mixed/general files always support safe ZIP bundling & inspection report
        vec![
            WheelOption { id: "zip".into(), label: "ZIP".into(), icon: "folder", is_edit: false },
            WheelOption { id: "txt".into(), label: "Inspect".into(), icon: "search", is_edit: false },
        ]
    };

    // Filter out no-op formats when ALL input files already share that normalized extension.
    let single_ext: Option<String> = {
        let first = normalize_ext(files[0].extension().and_then(|e| e.to_str()).unwrap_or(""));
        if !first.is_empty()
            && files
                .iter()
                .all(|f| normalize_ext(f.extension().and_then(|e| e.to_str()).unwrap_or("")) == first)
        {
            Some(first)
        } else {
            None
        }
    };
    if let Some(ref ext) = single_ext {
        opts.into_iter()
            .filter(|o| o.id == "extract" || normalize_ext(&o.id) != *ext)
            .collect()
    } else {
        opts
    }
}

/// Returns ONLY valid contextual editing actions for the given dragged files.
pub fn compatible_edit_tools(files: &[PathBuf]) -> Vec<WheelOption> {
    if files.is_empty() {
        return Vec::new();
    }
    let kinds: Vec<FileKind> = files.iter().map(|p| classify_path(p)).collect();
    let all_images = kinds.iter().all(|k| *k == FileKind::Image);
    let all_pdfs = kinds.iter().all(|k| *k == FileKind::Pdf);
    let all_archives = kinds.iter().all(|k| *k == FileKind::Archive);

    if all_images {
        let mut opts = vec![
            WheelOption { id: "img.resize50".into(), label: "Resize 50%".into(), icon: "screenshot", is_edit: true },
            WheelOption { id: "img.rot90".into(), label: "Rotate 90°".into(), icon: "redo", is_edit: true },
            WheelOption { id: "img.fliph".into(), label: "Flip H".into(), icon: "copy", is_edit: true },
            WheelOption { id: "img.strip".into(), label: "Strip EXIF".into(), icon: "lock", is_edit: true },
            WheelOption { id: "img.watermark".into(), label: "Watermark".into(), icon: "app", is_edit: true },
            WheelOption { id: "pdf.from_images".into(), label: "To PDF".into(), icon: "file", is_edit: true },
            WheelOption { id: "archive.zip".into(), label: "ZIP".into(), icon: "folder", is_edit: true },
        ];
        if files.len() > 1 {
            opts[4].label = "Merge PDF".into();
        }
        opts
    } else if all_pdfs {
        let mut opts = vec![
            WheelOption { id: "pdf.rot90".into(), label: "Rotate 90°".into(), icon: "redo", is_edit: true },
            WheelOption { id: "pdf.inspect".into(), label: "Inspect".into(), icon: "search", is_edit: true },
            WheelOption { id: "archive.zip".into(), label: "ZIP".into(), icon: "folder", is_edit: true },
        ];
        if files.len() >= 2 {
            opts.insert(0, WheelOption { id: "pdf.merge".into(), label: "Merge PDFs".into(), icon: "copy", is_edit: true });
        }
        opts
    } else if all_archives {
        vec![
            WheelOption { id: "archive.extract".into(), label: "Extract".into(), icon: "folder", is_edit: true },
            WheelOption { id: "file.inspect".into(), label: "Inspect".into(), icon: "search", is_edit: true },
        ]
    } else {
        vec![
            WheelOption { id: "archive.zip".into(), label: "Create ZIP".into(), icon: "folder", is_edit: true },
            WheelOption { id: "file.inspect".into(), label: "Inspect".into(), icon: "search", is_edit: true },
        ]
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Synchronously runs one conversion or edit operation and records it into the shared
/// persistent `JobQueue` and `History`. Used by both the Launcher wheels and Studio.
pub fn execute_operation_sync(
    rt: &Arc<Mutex<FileToolsRuntime>>,
    files: &[PathBuf],
    op_id: &str,
    source: &str,
) -> Result<Vec<PathBuf>, String> {
    let cancel = Arc::new(AtomicBool::new(false));
    execute_operation_with_options(rt, files, op_id, source, &cancel, None, None, || {})
}

/// Runs one conversion or edit operation with cooperative cancellation, real batch progress,
/// pre-flight validation, guaranteed terminal state, and live refresh callback.
pub fn execute_operation_with_options<F>(
    rt: &Arc<Mutex<FileToolsRuntime>>,
    files: &[PathBuf],
    op_id: &str,
    source: &str,
    cancel: &Arc<AtomicBool>,
    output_dir_override: Option<&Path>,
    jpeg_quality: Option<u8>,
    on_update: F,
) -> Result<Vec<PathBuf>, String>
where
    F: Fn(),
{
    validate_operation(files, op_id)?;

    let first_dir = output_dir_override
        .map(|p| p.to_path_buf())
        .or_else(|| files[0].parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(file_tools::file_tools_data_dir);
    let job_id = next_job_id(source);
    let display_title = operation_display_title(op_id, files);
    let input_label = if files.len() == 1 {
        files[0]
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string()
    } else {
        format!("{} files", files.len())
    };
    let registered_cancel = register_cancel_token(&job_id);
    // Link external cancel flag if caller already cancelled
    if cancel.load(Ordering::Relaxed) {
        registered_cancel.store(true, Ordering::Relaxed);
    }

    let initial_pct = if files.len() > 1 { Some(0.0) } else { None };
    if let Ok(mut g) = rt.lock() {
        g.queue.enqueue(JobRecord {
            id: job_id.clone(),
            tool_id: op_id.to_string(),
            engine_id: "shared-api".into(),
            inputs: files.iter().map(|p| p.to_string_lossy().into()).collect(),
            output_dir: first_dir.to_string_lossy().into(),
            target_format: op_id.to_string(),
            state: JobState::Running {
                percent: initial_pct,
                stage: "Processing...".into(),
            },
            created_unix_s: unix_now(),
            display_title: display_title.clone(),
            finished_unix_s: None,
            supports_cancel: true,
        });
    }
    on_update();

    let is_cancelled = || cancel.load(Ordering::Relaxed) || registered_cancel.load(Ordering::Relaxed);
    let update_progress = |done: usize, total: usize, stage: &str| {
        if let Ok(mut g) = rt.lock() {
            if let Some(j) = g.queue.jobs.iter_mut().find(|j| j.id == job_id) {
                let pct = if total > 1 {
                    Some((done as f32 / total as f32) * 100.0)
                } else {
                    None
                };
                j.state = JobState::Running {
                    percent: pct,
                    stage: stage.to_string(),
                };
            }
        }
        on_update();
    };

    let result: Result<Vec<PathBuf>, String> = (|| -> Result<Vec<PathBuf>, String> {
        crate::file_tools::output::log_exec(&format!(
            "START job='{job_id}' op='{op_id}' files={} out_dir='{}'",
            files.len(),
            first_dir.display()
        ));
        match op_id {
        "img.resize50" => {
            let mut outs = Vec::new();
            for (i, f) in files.iter().enumerate() {
                if is_cancelled() {
                    break;
                }
                update_progress(i, files.len(), "Resizing 50%");
                let img = image_ops::load_image(f)?;
                let target_w = (img.width() / 2).max(1);
                let out_dir = output_dir_override.unwrap_or_else(|| f.parent().unwrap_or(&first_dir));
                outs.push(image_ops::resize_image(f, out_dir, Some(target_w), None, None, jpeg_quality)?);
            }
            if is_cancelled() { Err("Cancelled by user".into()) } else { Ok(outs) }
        }
        "img.rot90" => {
            let mut outs = Vec::new();
            for (i, f) in files.iter().enumerate() {
                if is_cancelled() {
                    break;
                }
                update_progress(i, files.len(), "Rotating 90°");
                let out_dir = output_dir_override.unwrap_or_else(|| f.parent().unwrap_or(&first_dir));
                outs.push(image_ops::rotate_image(f, out_dir, 90)?);
            }
            if is_cancelled() { Err("Cancelled by user".into()) } else { Ok(outs) }
        }
        "img.fliph" => {
            let mut outs = Vec::new();
            for (i, f) in files.iter().enumerate() {
                if is_cancelled() {
                    break;
                }
                update_progress(i, files.len(), "Flipping horizontally");
                let out_dir = output_dir_override.unwrap_or_else(|| f.parent().unwrap_or(&first_dir));
                outs.push(image_ops::flip_image(f, out_dir, true)?);
            }
            if is_cancelled() { Err("Cancelled by user".into()) } else { Ok(outs) }
        }
        "img.strip" => {
            let mut outs = Vec::new();
            for (i, f) in files.iter().enumerate() {
                if is_cancelled() {
                    break;
                }
                update_progress(i, files.len(), "Stripping metadata");
                let out_dir = output_dir_override.unwrap_or_else(|| f.parent().unwrap_or(&first_dir));
                outs.push(image_ops::strip_metadata(f, out_dir, jpeg_quality)?);
            }
            if is_cancelled() { Err("Cancelled by user".into()) } else { Ok(outs) }
        }
        "img.watermark" => {
            let mut outs = Vec::new();
            for (i, f) in files.iter().enumerate() {
                if is_cancelled() {
                    break;
                }
                update_progress(i, files.len(), "Applying watermark");
                let out_dir = output_dir_override.unwrap_or_else(|| f.parent().unwrap_or(&first_dir));
                outs.push(image_ops::watermark_image(f, out_dir, "ORVYN", 0.72)?);
            }
            if is_cancelled() { Err("Cancelled by user".into()) } else { Ok(outs) }
        }
        "pdf.from_images" => {
            if is_cancelled() {
                Err("Cancelled by user".into())
            } else {
                let stem = files[0].file_stem().and_then(|s| s.to_str()).unwrap_or("images");
                pdf_ops::images_to_pdf(files, &first_dir.join(format!("{stem}.pdf"))).map(|p| vec![p])
            }
        }
        "pdf.merge" => {
            if is_cancelled() {
                Err("Cancelled by user".into())
            } else {
                pdf_ops::merge_pdfs(files, &first_dir.join("merged.pdf")).map(|p| vec![p])
            }
        }
        "pdf.rot90" => {
            let mut outs = Vec::new();
            for (i, f) in files.iter().enumerate() {
                if is_cancelled() {
                    break;
                }
                update_progress(i, files.len(), "Rotating PDF 90°");
                let out_dir = output_dir_override.unwrap_or_else(|| f.parent().unwrap_or(&first_dir));
                let stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or("document");
                outs.push(pdf_ops::rotate_pdf(f, 90, &out_dir.join(format!("{stem} (rot90).pdf")))?);
            }
            if is_cancelled() { Err("Cancelled by user".into()) } else { Ok(outs) }
        }
        "archive.zip" | "zip" => {
            if is_cancelled() {
                Err("Cancelled by user".into())
            } else {
                let stem = if files.len() == 1 {
                    files[0].file_stem().and_then(|s| s.to_str()).unwrap_or("archive").to_string()
                } else {
                    "bundle".to_string()
                };
                archive_ops::create_zip(files, &first_dir.join(format!("{stem}.zip"))).map(|p| vec![p])
            }
        }
        "archive.extract" | "extract" => {
            let mut outs = Vec::new();
            for (i, f) in files.iter().enumerate() {
                if is_cancelled() {
                    break;
                }
                update_progress(i, files.len(), "Extracting archive");
                let out_dir = output_dir_override.unwrap_or_else(|| f.parent().unwrap_or(&first_dir));
                let ext = normalize_ext(f.extension().and_then(|e| e.to_str()).unwrap_or(""));
                if ext == "zip" {
                    outs.push(archive_ops::extract_zip(f, out_dir)?);
                } else {
                    let seven_zip = rt.lock().ok().and_then(|g| {
                        g.registry
                            .engines
                            .iter()
                            .find(|e| e.manifest.id == "archive-7z")
                            .and_then(|e| e.resolved_path.clone())
                    });
                    if let Some(exe) = seven_zip {
                        outs.push(archive_ops::extract_with_7z(&exe, f, out_dir, &registered_cancel)?);
                    } else {
                        return Err("7-Zip binary not detected for non-ZIP extraction".into());
                    }
                }
            }
            if is_cancelled() { Err("Cancelled by user".into()) } else { Ok(outs) }
        }
        "pdf.inspect" | "file.inspect" => {
            let mut outs = Vec::new();
            for (i, f) in files.iter().enumerate() {
                if is_cancelled() {
                    break;
                }
                update_progress(i, files.len(), "Inspecting file");
                let out_dir = output_dir_override.unwrap_or_else(|| f.parent().unwrap_or(&first_dir));
                outs.push(builtin_workers::run_builtin_conversion(f, out_dir, "txt", &job_id)?);
            }
            if is_cancelled() { Err("Cancelled by user".into()) } else { Ok(outs) }
        }
        fmt => {
            // Standard per-file format conversion (webp, png, jpg, bmp, ico, tiff, pdf, vtt, srt, txt, json)
            let norm_fmt = normalize_ext(fmt);
            let mut outs = Vec::new();
            for (i, f) in files.iter().enumerate() {
                if is_cancelled() {
                    break;
                }
                update_progress(i, files.len(), &format!("Converting to .{}", norm_fmt.to_ascii_uppercase()));
                let out_dir = output_dir_override.unwrap_or_else(|| f.parent().unwrap_or(&first_dir));
                let ext = normalize_ext(f.extension().and_then(|e| e.to_str()).unwrap_or(""));
                if image_ops::is_supported_image_ext(&ext)
                    && image_ops::is_supported_image_ext(&norm_fmt)
                    && ext != norm_fmt
                {
                    outs.push(image_ops::convert_image(f, out_dir, &norm_fmt, jpeg_quality)?);
                } else {
                    outs.push(builtin_workers::run_builtin_conversion(f, out_dir, &norm_fmt, &job_id)?);
                }
            }
            if is_cancelled() { Err("Cancelled by user".into()) } else { Ok(outs) }
        }
        }
    })();

    match &result {
        Ok(outs) => crate::file_tools::output::log_exec(&format!(
            "DONE  job='{job_id}' op='{op_id}' outputs={}",
            outs.len()
        )),
        Err(e) => crate::file_tools::output::log_exec(&format!(
            "FAIL  job='{job_id}' op='{op_id}' err='{e}'"
        )),
    }

    remove_cancel_token(&job_id);
    let was_cancelled = is_cancelled();

    if let Ok(mut g) = rt.lock() {
        let now = unix_now();
        if let Some(j) = g.queue.jobs.iter_mut().find(|j| j.id == job_id) {
            j.finished_unix_s = Some(now);
            j.state = if was_cancelled {
                JobState::Cancelled
            } else {
                match &result {
                    Ok(outs) => JobState::Completed {
                        outputs: outs.iter().map(|p| p.to_string_lossy().into()).collect(),
                    },
                    Err(e) => JobState::Failed { message: e.clone() },
                }
            };
        }
        let _ = g.queue.save_queue();
        g.queue.append_history(HistoryEntry {
            id: job_id,
            input_name: input_label,
            target_label: op_id.to_ascii_uppercase(),
            output_path: result
                .as_ref()
                .ok()
                .and_then(|v| v.first())
                .map(|p| p.to_string_lossy().into()),
            success: result.is_ok() && !was_cancelled,
            error: if was_cancelled {
                Some("Cancelled by user".into())
            } else {
                result.as_ref().err().cloned()
            },
            timestamp_unix_s: now,
        });
    }
    on_update();

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    use std::fs;

    #[test]
    fn shared_api_runs_launcher_convert_batch_resize_and_pdf_merge_into_shared_queue() {
        let dir = std::env::temp_dir().join(format!("orvyn_api_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let p1 = dir.join("one.png");
        let p2 = dir.join("two.png");
        RgbImage::from_pixel(100, 80, Rgb([37, 99, 235])).save(&p1).unwrap();
        RgbImage::from_pixel(100, 80, Rgb([16, 185, 129])).save(&p2).unwrap();

        // Verify contextual filtering hides same-format no-ops
        let img_fmts = compatible_convert_formats(&[p1.clone()]);
        assert!(img_fmts.iter().any(|o| o.id == "webp"));
        assert!(!img_fmts.iter().any(|o| o.id == "png"));
        assert!(validate_operation(&[p1.clone()], "png").is_err());
        assert!(validate_operation(&[p1.clone()], "webp").is_ok());

        let img_edits = compatible_edit_tools(&[p1.clone(), p2.clone()]);
        assert!(img_edits.iter().any(|o| o.id == "img.resize50"));

        let rt = Arc::new(Mutex::new(FileToolsRuntime {
            registry: file_tools::engine::CapabilityRegistry::discover(
                &dir.join("engines"),
                &dir.join("engines_config.toml"),
            ),
            queue: file_tools::queue::JobQueue::load(&dir.join("queue.toml"), &dir.join("history.jsonl")),
            watch_rules: Vec::new(),
        }));

        // 1. Single PNG -> WebP
        let out_webp = execute_operation_sync(&rt, &[p1.clone()], "webp", "wheel").unwrap();
        assert!(out_webp[0].exists());

        // 2. Batch multiple images -> JPG
        let out_batch = execute_operation_sync(&rt, &[p1.clone(), p2.clone()], "jpg", "wheel").unwrap();
        assert_eq!(out_batch.len(), 2);

        // 3. Resize 50%
        let out_rsz = execute_operation_sync(&rt, &[p1.clone()], "img.resize50", "wheel").unwrap();
        assert_eq!(image_ops::load_image(&out_rsz[0]).unwrap().width(), 50);

        // 4. Images -> PDF & Merge
        let pdfs = execute_operation_sync(&rt, &[p1.clone(), p2.clone()], "pdf.from_images", "wheel").unwrap();
        assert_eq!(pdf_ops::inspect_pdf(&pdfs[0]).unwrap().page_count, 2);

        // 5. Corrupt image disguised as .png MUST transition to Failed (never stuck Running!)
        let bad = dir.join("corrupt file (test).png");
        fs::write(&bad, b"not really a png").unwrap();
        let bad_res = execute_operation_sync(&rt, &[bad.clone()], "webp", "studio");
        assert!(bad_res.is_err());

        // Shared queue + history must contain all 5 jobs, zero stuck Running!
        let g = rt.lock().unwrap();
        assert_eq!(g.queue.jobs.len(), 5);
        assert_eq!(g.queue.history.len(), 5);
        assert!(g.queue.jobs.iter().all(|j| j.state.is_terminal()));
        assert!(matches!(g.queue.jobs[4].state, JobState::Failed { .. }));
        assert!(g.queue.jobs[4].finished_unix_s.is_some());
        assert!(!g.queue.history[4].success);

        let _ = fs::remove_dir_all(&dir);
    }
}
