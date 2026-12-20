//! Optional external FFmpeg media bridge (audio/video conversion, trim, resize, extract audio).
//! Never bundles FFmpeg inside `orvyn.exe`; runs user-installed binary safely with explicit argv.

use crate::file_tools::ipc::run_external_cli;
use crate::file_tools::output::collision_safe_path;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

pub fn convert_media(
    ffmpeg_exe: &Path,
    input: &Path,
    output_dir: &Path,
    target_ext: &str,
    cancel: &Arc<AtomicBool>,
) -> Result<PathBuf, String> {
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("media");
    let clean_ext = target_ext.trim_start_matches('.').to_ascii_lowercase();
    let target = collision_safe_path(output_dir, stem, &clean_ext);

    let args = vec![
        "-hide_banner".to_string(),
        "-y".to_string(),
        "-i".to_string(),
        input.to_string_lossy().to_string(),
        target.to_string_lossy().to_string(),
    ];
    let (code, stderr) = run_external_cli(ffmpeg_exe, &args, cancel, Duration::from_secs(600))?;
    if code != 0 {
        let _ = std::fs::remove_file(&target);
        return Err(format!("FFmpeg exited with {code}: {stderr}"));
    }
    Ok(target)
}

pub fn trim_media(
    ffmpeg_exe: &Path,
    input: &Path,
    output_dir: &Path,
    start_s: &str,
    end_s: &str,
    cancel: &Arc<AtomicBool>,
) -> Result<PathBuf, String> {
    let ext = input
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mp4");
    let stem = format!(
        "{} (trim)",
        input.file_stem().and_then(|s| s.to_str()).unwrap_or("media")
    );
    let target = collision_safe_path(output_dir, &stem, ext);
    let args = vec![
        "-hide_banner".to_string(),
        "-y".to_string(),
        "-ss".to_string(),
        start_s.to_string(),
        "-to".to_string(),
        end_s.to_string(),
        "-i".to_string(),
        input.to_string_lossy().to_string(),
        "-c".to_string(),
        "copy".to_string(),
        target.to_string_lossy().to_string(),
    ];
    let (code, stderr) = run_external_cli(ffmpeg_exe, &args, cancel, Duration::from_secs(300))?;
    if code != 0 {
        let _ = std::fs::remove_file(&target);
        return Err(format!("FFmpeg trim failed (exit {code}): {stderr}"));
    }
    Ok(target)
}

/// Extracts audio track from a video file into MP3/WAV/FLAC/M4A/OGG/Opus.
pub fn extract_audio(
    ffmpeg_exe: &Path,
    input: &Path,
    output_dir: &Path,
    target_ext: &str,
    bitrate: Option<&str>,
    cancel: &Arc<AtomicBool>,
) -> Result<PathBuf, String> {
    let stem = format!(
        "{} (audio)",
        input.file_stem().and_then(|s| s.to_str()).unwrap_or("audio")
    );
    let clean_ext = target_ext.trim_start_matches('.').to_ascii_lowercase();
    let target = collision_safe_path(output_dir, &stem, &clean_ext);
    let mut args = vec![
        "-hide_banner".to_string(),
        "-y".to_string(),
        "-i".to_string(),
        input.to_string_lossy().to_string(),
        "-vn".to_string(),
    ];
    if let Some(br) = bitrate {
        args.push("-b:a".to_string());
        args.push(br.to_string());
    }
    args.push(target.to_string_lossy().to_string());
    let (code, stderr) = run_external_cli(ffmpeg_exe, &args, cancel, Duration::from_secs(600))?;
    if code != 0 {
        let _ = std::fs::remove_file(&target);
        return Err(format!("FFmpeg extract-audio failed (exit {code}): {stderr}"));
    }
    Ok(target)
}

/// Converts a video clip to an animated GIF preview.
pub fn video_to_gif(
    ffmpeg_exe: &Path,
    input: &Path,
    output_dir: &Path,
    width: u32,
    fps: u32,
    cancel: &Arc<AtomicBool>,
) -> Result<PathBuf, String> {
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("clip");
    let target = collision_safe_path(output_dir, stem, "gif");
    let vf = format!("fps={},scale={}:-1:flags=lanczos", fps.clamp(1, 30), width.max(64));
    let args = vec![
        "-hide_banner".to_string(),
        "-y".to_string(),
        "-i".to_string(),
        input.to_string_lossy().to_string(),
        "-vf".to_string(),
        vf,
        target.to_string_lossy().to_string(),
    ];
    let (code, stderr) = run_external_cli(ffmpeg_exe, &args, cancel, Duration::from_secs(600))?;
    if code != 0 {
        let _ = std::fs::remove_file(&target);
        return Err(format!("FFmpeg GIF conversion failed (exit {code}): {stderr}"));
    }
    Ok(target)
}

/// Resizes a video to a target width (height auto-scaled to even pixels for H.264/HEVC).
pub fn resize_video(
    ffmpeg_exe: &Path,
    input: &Path,
    output_dir: &Path,
    width: u32,
    cancel: &Arc<AtomicBool>,
) -> Result<PathBuf, String> {
    let ext = input.extension().and_then(|e| e.to_str()).unwrap_or("mp4");
    let stem = format!(
        "{} ({}p)",
        input.file_stem().and_then(|s| s.to_str()).unwrap_or("video"),
        width
    );
    let target = collision_safe_path(output_dir, &stem, ext);
    let vf = format!("scale={}:-2", width.max(64));
    let args = vec![
        "-hide_banner".to_string(),
        "-y".to_string(),
        "-i".to_string(),
        input.to_string_lossy().to_string(),
        "-vf".to_string(),
        vf,
        target.to_string_lossy().to_string(),
    ];
    let (code, stderr) = run_external_cli(ffmpeg_exe, &args, cancel, Duration::from_secs(900))?;
    if code != 0 {
        let _ = std::fs::remove_file(&target);
        return Err(format!("FFmpeg resize failed (exit {code}): {stderr}"));
    }
    Ok(target)
}
