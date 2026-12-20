//! Real pure-Rust image processing engine (MIT/Apache-2.0 `image` crate).
//! Supports PNG, JPEG, WebP, BMP, GIF, TIFF, and ICO conversion, resize, crop,
//! rotate, flip, quality compression, and EXIF/GPS metadata stripping.

use crate::file_tools::output::{
    collision_safe_path, commit_temp_file_ctx, create_temp_file_for, log_exec, CommitContext,
};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

pub const SUPPORTED_IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tiff", "tif", "ico"];

pub fn is_supported_image_ext(ext: &str) -> bool {
    let e = ext.trim_start_matches('.').to_ascii_lowercase();
    SUPPORTED_IMAGE_EXTS.iter().any(|x| *x == e)
}

pub fn format_from_ext(ext: &str) -> Result<ImageFormat, String> {
    match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
        "png" => Ok(ImageFormat::Png),
        "jpg" | "jpeg" => Ok(ImageFormat::Jpeg),
        "webp" => Ok(ImageFormat::WebP),
        "bmp" => Ok(ImageFormat::Bmp),
        "gif" => Ok(ImageFormat::Gif),
        "tiff" | "tif" => Ok(ImageFormat::Tiff),
        "ico" => Ok(ImageFormat::Ico),
        other => Err(format!("Unsupported image format '.{other}'")),
    }
}

pub fn load_image(path: &Path) -> Result<DynamicImage, String> {
    image::open(path).map_err(|e| format!("Failed to decode image '{}': {e}", path.display()))
}

fn save_image_atomic_ctx(
    img: &DynamicImage,
    target_path: &Path,
    format: ImageFormat,
    quality: Option<u8>,
    src: Option<&Path>,
    op: &str,
) -> Result<PathBuf, String> {
    let (file, tmp, used_fallback) = create_temp_file_for(target_path)?;
    let res = (|| -> Result<(), String> {
        let mut writer = BufWriter::new(file);
        match format {
            ImageFormat::Jpeg => {
                // JPEG has no alpha channel; convert cleanly to RGB8.
                let rgb = img.to_rgb8();
                let q = quality.unwrap_or(90).clamp(1, 100);
                let mut enc = JpegEncoder::new_with_quality(&mut writer, q);
                enc.encode_image(&rgb)
                    .map_err(|e| format!("JPEG encode error: {e}"))?;
            }
            ImageFormat::Ico => {
                // ICO spec caps frames at 256x256.
                let resized = if img.width() > 256 || img.height() > 256 {
                    img.resize(256, 256, FilterType::Lanczos3)
                } else {
                    img.clone()
                };
                resized
                    .write_to(&mut writer, ImageFormat::Ico)
                    .map_err(|e| format!("ICO encode error: {e}"))?;
            }
            ImageFormat::Bmp => {
                img.to_rgb8()
                    .write_to(&mut writer, ImageFormat::Bmp)
                    .map_err(|e| format!("BMP encode error: {e}"))?;
            }
            other => {
                img.write_to(&mut writer, other)
                    .map_err(|e| format!("Image encode error: {e}"))?;
            }
        }
        writer
            .flush()
            .map_err(|e| format!("Failed flushing image output '{}': {e}", tmp.display()))?;
        let inner = writer
            .into_inner()
            .map_err(|e| format!("Failed finalizing image writer '{}': {e}", tmp.display()))?;
        let _ = inner.sync_all();
        drop(inner);
        Ok(())
    })();
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp);
        log_exec(&format!(
            "ERROR op='{op}' src='{}' dest='{}' tmp='{}' failing_op='encode' final_state='failed' err='{e}'",
            src.map(|p| p.display().to_string()).unwrap_or_else(|| "-".into()),
            target_path.display(),
            tmp.display()
        ));
        return Err(e);
    }
    commit_temp_file_ctx(
        &tmp,
        target_path,
        used_fallback,
        &CommitContext {
            job_id: "",
            op,
            src,
        },
    )
}

/// Converts an image to `target_ext` with collision-safe non-destructive output naming.
/// Re-encoding strips EXIF/GPS metadata automatically unless a raw container copy is used.
pub fn convert_image(
    input: &Path,
    output_dir: &Path,
    target_ext: &str,
    quality: Option<u8>,
) -> Result<PathBuf, String> {
    let fmt = format_from_ext(target_ext)?;
    let img = load_image(input)?;
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("image");
    let clean_ext = target_ext.trim_start_matches('.').to_ascii_lowercase();
    let target = collision_safe_path(output_dir, stem, &clean_ext);
    save_image_atomic_ctx(&img, &target, fmt, quality, Some(input), "img.convert")
}

/// Resizes an image preserving aspect ratio when only one dimension is supplied.
pub fn resize_image(
    input: &Path,
    output_dir: &Path,
    width: Option<u32>,
    height: Option<u32>,
    target_ext: Option<&str>,
    quality: Option<u8>,
) -> Result<PathBuf, String> {
    let img = load_image(input)?;
    let (ow, oh) = img.dimensions();
    if ow == 0 || oh == 0 {
        return Err("Source image has zero dimensions".into());
    }
    let (nw, nh) = match (width, height) {
        (Some(w), Some(h)) => (w.max(1), h.max(1)),
        (Some(w), None) => {
            let w = w.max(1);
            let h = ((oh as f64 * w as f64) / ow as f64).round().max(1.0) as u32;
            (w, h)
        }
        (None, Some(h)) => {
            let h = h.max(1);
            let w = ((ow as f64 * h as f64) / oh as f64).round().max(1.0) as u32;
            (w, h)
        }
        (None, None) => return Err("Provide --width and/or --height".into()),
    };
    let resized = img.resize_exact(nw, nh, FilterType::Lanczos3);
    let out_ext = target_ext
        .map(|s| s.to_string())
        .or_else(|| input.extension().and_then(|e| e.to_str()).map(|s| s.to_string()))
        .unwrap_or_else(|| "png".into());
    let fmt = format_from_ext(&out_ext)?;
    let stem = format!(
        "{} ({nw}x{nh})",
        input.file_stem().and_then(|s| s.to_str()).unwrap_or("image")
    );
    let target = collision_safe_path(output_dir, &stem, &out_ext);
    save_image_atomic_ctx(&resized, &target, fmt, quality, Some(input), "img.resize")
}

/// Crops a rectangular region `(x, y, w, h)` with strict bounds validation.
pub fn crop_image(
    input: &Path,
    output_dir: &Path,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
) -> Result<PathBuf, String> {
    let img = load_image(input)?;
    let (iw, ih) = img.dimensions();
    if w == 0 || h == 0 || x >= iw || y >= ih || x + w > iw || y + h > ih {
        return Err(format!(
            "Crop rect ({x},{y} {w}x{h}) exceeds image bounds ({iw}x{ih})"
        ));
    }
    let cropped = img.crop_imm(x, y, w, h);
    let out_ext = input
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let fmt = format_from_ext(&out_ext)?;
    let stem = format!(
        "{} (crop)",
        input.file_stem().and_then(|s| s.to_str()).unwrap_or("image")
    );
    let target = collision_safe_path(output_dir, &stem, &out_ext);
    save_image_atomic_ctx(&cropped, &target, fmt, None, Some(input), "img.crop")
}

/// Rotates an image clockwise by 90, 180, or 270 degrees.
pub fn rotate_image(input: &Path, output_dir: &Path, degrees: u16) -> Result<PathBuf, String> {
    let img = load_image(input)?;
    let norm_deg = degrees % 360;
    let rotated = match norm_deg {
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        0 => img,
        other => return Err(format!("Unsupported rotation {other}°. Use 90, 180, or 270.")),
    };
    let out_ext = input
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let fmt = format_from_ext(&out_ext)?;
    let stem = format!(
        "{} (rot{norm_deg})",
        input.file_stem().and_then(|s| s.to_str()).unwrap_or("image")
    );
    let target = collision_safe_path(output_dir, &stem, &out_ext);
    save_image_atomic_ctx(&rotated, &target, fmt, None, Some(input), "img.rotate")
}

/// Flips an image horizontally or vertically.
pub fn flip_image(input: &Path, output_dir: &Path, horizontal: bool) -> Result<PathBuf, String> {
    let img = load_image(input)?;
    let flipped = if horizontal { img.fliph() } else { img.flipv() };
    let out_ext = input
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let fmt = format_from_ext(&out_ext)?;
    let tag = if horizontal { "fliph" } else { "flipv" };
    let stem = format!(
        "{} ({tag})",
        input.file_stem().and_then(|s| s.to_str()).unwrap_or("image")
    );
    let target = collision_safe_path(output_dir, &stem, &out_ext);
    save_image_atomic_ctx(&flipped, &target, fmt, None, Some(input), "img.flip")
}

/// Composites a crisp semi-transparent text watermark onto an image using embedded Manrope.
pub fn watermark_image(
    input: &Path,
    output_dir: &Path,
    text: &str,
    opacity: f32,
) -> Result<PathBuf, String> {
    let label = text.trim();
    if label.is_empty() {
        return Err("Watermark text cannot be empty".into());
    }
    let img = load_image(input)?;
    let (iw, ih) = img.dimensions();
    if iw == 0 || ih == 0 {
        return Err("Source image has zero dimensions".into());
    }
    let rgba = img.to_rgba8();
    let Some(mut pm) = tiny_skia::Pixmap::new(iw, ih) else {
        return Err("Failed to allocate watermark canvas".into());
    };
    // Copy source RGBA (premultiply for tiny-skia)
    for (src, dst) in rgba.as_raw().chunks_exact(4).zip(pm.data_mut().chunks_exact_mut(4)) {
        let a = src[3] as f32 / 255.0;
        dst[0] = (src[0] as f32 * a).round() as u8;
        dst[1] = (src[1] as f32 * a).round() as u8;
        dst[2] = (src[2] as f32 * a).round() as u8;
        dst[3] = src[3];
    }

    let mut te = crate::render::TextEngine::new();
    let px = (iw.min(ih) as f32 * 0.085).clamp(14.0, 72.0);
    let pad = (px * 0.75).max(10.0);
    let tw = te.width_role(1, label, px).min(iw as f32 - pad * 2.0).max(20.0);
    let tx = (iw as f32 - tw - pad).max(pad);
    let ty = (ih as f32 - px * 0.85 - pad).max(pad);
    let a = opacity.clamp(0.10, 1.0);
    // Subtle dark backing for legibility on light photos, then crisp white text.
    te.draw_heading_left(&mut pm, label, tx + 1.5, ty + 1.5, px, iw as f32, [0, 0, 0], a * 0.48);
    te.draw_heading_left(&mut pm, label, tx, ty, px, iw as f32, [255, 255, 255], a);

    // Un-premultiply back to straight RGBA for `image` crate encoding
    let mut straight = vec![0u8; (iw * ih * 4) as usize];
    for (src, dst) in pm.data().chunks_exact(4).zip(straight.chunks_exact_mut(4)) {
        let al = src[3];
        if al == 0 {
            dst.copy_from_slice(&[0, 0, 0, 0]);
        } else {
            let inv = 255.0 / al as f32;
            dst[0] = ((src[0] as f32 * inv).round()).min(255.0) as u8;
            dst[1] = ((src[1] as f32 * inv).round()).min(255.0) as u8;
            dst[2] = ((src[2] as f32 * inv).round()).min(255.0) as u8;
            dst[3] = al;
        }
    }
    let out_buf = image::RgbaImage::from_raw(iw, ih, straight)
        .ok_or_else(|| "Failed to rebuild watermarked image buffer".to_string())?;
    let out_img = DynamicImage::ImageRgba8(out_buf);
    let out_ext = input
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let fmt = format_from_ext(&out_ext)?;
    let stem = format!(
        "{} (watermark)",
        input.file_stem().and_then(|s| s.to_str()).unwrap_or("image")
    );
    let target = collision_safe_path(output_dir, &stem, &out_ext);
    save_image_atomic_ctx(&out_img, &target, fmt, None, Some(input), "img.watermark")
}

/// Re-encodes pixel buffer cleanly to remove EXIF, GPS, XMP, and IPTC metadata chunks.
pub fn strip_metadata(input: &Path, output_dir: &Path, quality: Option<u8>) -> Result<PathBuf, String> {
    let img = load_image(input)?;
    let out_ext = input
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let fmt = format_from_ext(&out_ext)?;
    let stem = format!(
        "{} (clean)",
        input.file_stem().and_then(|s| s.to_str()).unwrap_or("image")
    );
    let target = collision_safe_path(output_dir, &stem, &out_ext);
    save_image_atomic_ctx(&img, &target, fmt, quality, Some(input), "img.strip")
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};
    use std::fs;

    #[test]
    fn image_convert_resize_crop_rotate_strip_round_trip() {
        let dir = std::env::temp_dir().join(format!("orvyn_img_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let src = dir.join("sample.png");
        let mut buf = RgbaImage::new(64, 48);
        for (x, y, px) in buf.enumerate_pixels_mut() {
            *px = Rgba([(x * 3) as u8, (y * 4) as u8, 200, 255]);
        }
        buf.save(&src).unwrap();

        let webp = convert_image(&src, &dir, "webp", None).unwrap();
        assert!(webp.exists());
        assert_eq!(load_image(&webp).unwrap().dimensions(), (64, 48));

        let jpg = convert_image(&src, &dir, "jpg", Some(85)).unwrap();
        assert!(jpg.exists());
        assert_eq!(load_image(&jpg).unwrap().dimensions(), (64, 48));

        let bmp = convert_image(&src, &dir, "bmp", None).unwrap();
        assert!(bmp.exists());

        let ico = convert_image(&src, &dir, "ico", None).unwrap();
        assert!(ico.exists());

        let resized = resize_image(&src, &dir, Some(32), None, None, None).unwrap();
        assert_eq!(load_image(&resized).unwrap().dimensions(), (32, 24));

        let cropped = crop_image(&src, &dir, 10, 10, 20, 20).unwrap();
        assert_eq!(load_image(&cropped).unwrap().dimensions(), (20, 20));

        let rot = rotate_image(&src, &dir, 90).unwrap();
        assert_eq!(load_image(&rot).unwrap().dimensions(), (48, 64));
        assert!(rot.file_name().unwrap().to_string_lossy().contains("(rot90)"));

        let rot180 = rotate_image(&src, &dir, 180).unwrap();
        assert_eq!(load_image(&rot180).unwrap().dimensions(), (64, 48));
        assert!(rot180.file_name().unwrap().to_string_lossy().contains("(rot180)"));

        let rot270 = rotate_image(&src, &dir, 270).unwrap();
        assert_eq!(load_image(&rot270).unwrap().dimensions(), (48, 64));
        assert!(rot270.file_name().unwrap().to_string_lossy().contains("(rot270)"));

        let clean = strip_metadata(&src, &dir, None).unwrap();
        assert!(clean.exists());

        let wm = watermark_image(&src, &dir, "ORVYN", 0.72).unwrap();
        assert!(wm.exists());
        assert_eq!(load_image(&wm).unwrap().dimensions(), (64, 48));

        let _ = fs::remove_dir_all(&dir);
    }
}
