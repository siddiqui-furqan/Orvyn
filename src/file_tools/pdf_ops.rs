//! Real pure-Rust PDF engine (MIT `lopdf` crate).
//! Supports inspect, merge, split/extract pages, rotate pages, and image-to-PDF.

use crate::file_tools::output::collision_safe_path;
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct PdfInfo {
    pub version: String,
    pub page_count: usize,
    pub object_count: usize,
}

/// Inspects a PDF document without modifying it.
pub fn inspect_pdf(path: &Path) -> Result<PdfInfo, String> {
    let doc = Document::load(path)
        .map_err(|e| format!("Failed to parse PDF '{}': {e}", path.display()))?;
    Ok(PdfInfo {
        version: doc.version.clone(),
        page_count: doc.get_pages().len(),
        object_count: doc.objects.len(),
    })
}

/// Creates a simple valid multi-page PDF with empty/titled placeholder pages (used in tests)
/// or converts a list of JPEG/PNG images into a real PDF document (one page per image).
pub fn images_to_pdf(images: &[PathBuf], output_path: &Path) -> Result<PathBuf, String> {
    if images.is_empty() {
        return Err("No images supplied for PDF creation".into());
    }
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut page_ids = Vec::new();

    for img_path in images {
        let img = image::open(img_path)
            .map_err(|e| format!("Failed to open image '{}': {e}", img_path.display()))?;
        let rgb = img.to_rgb8();
        let (w, h) = (rgb.width(), rgb.height());
        let mut jpeg_bytes = Vec::new();
        {
            let mut cursor = std::io::Cursor::new(&mut jpeg_bytes);
            let mut enc =
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut cursor, 90);
            enc.encode_image(&rgb)
                .map_err(|e| format!("JPEG encode error: {e}"))?;
        }
        let img_stream = Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => w as i64,
                "Height" => h as i64,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
                "Filter" => "DCTDecode",
            },
            jpeg_bytes,
        );
        let img_id = doc.add_object(img_stream);
        let resources_id = doc.add_object(dictionary! {
            "XObject" => dictionary! { "Im0" => img_id },
        });
        let content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    vec![w.into(), 0.into(), 0.into(), h.into(), 0.into(), 0.into()],
                ),
                Operation::new("Do", vec!["Im0".into()]),
                Operation::new("Q", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap_or_default()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), w.into(), h.into()],
            "Resources" => resources_id,
            "Contents" => content_id,
        });
        page_ids.push(page_id);
    }

    let kids: Vec<Object> = page_ids.iter().map(|&id| Object::Reference(id)).collect();
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => page_ids.len() as i64,
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    doc.compress();

    let dir = output_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = output_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let final_path = collision_safe_path(dir, stem, "pdf");
    doc.save(&final_path)
        .map_err(|e| format!("Failed to save PDF: {e}"))?;
    Ok(final_path)
}

/// Merges multiple PDF files in order into a single collision-safe PDF.
pub fn merge_pdfs(inputs: &[PathBuf], output_path: &Path) -> Result<PathBuf, String> {
    if inputs.len() < 2 {
        return Err("Provide at least two PDF files to merge".into());
    }
    let mut max_id = 1u32;
    let mut documents_pages: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut documents_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();

    for path in inputs {
        let mut doc = Document::load(path)
            .map_err(|e| format!("Failed to load PDF '{}': {e}", path.display()))?;
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;
        for (_, obj_id) in doc.get_pages() {
            if let Ok(obj) = doc.get_object(obj_id) {
                documents_pages.insert(obj_id, obj.clone());
            }
        }
        documents_objects.extend(doc.objects);
    }

    let mut out = Document::with_version("1.5");
    out.objects = documents_objects;
    let pages_id = out.new_object_id();
    let mut kids = Vec::new();
    for (page_id, mut page_obj) in documents_pages {
        if let Ok(dict) = page_obj.as_dict_mut() {
            dict.set("Parent", pages_id);
        }
        out.objects.insert(page_id, page_obj);
        kids.push(Object::Reference(page_id));
    }
    out.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => out.objects.iter().filter(|(_, o)| o.as_dict().ok().and_then(|d| d.get(b"Type").ok()).and_then(|t| t.as_name().ok()) == Some(b"Page")).count() as i64,
        }),
    );
    let catalog_id = out.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    out.trailer.set("Root", catalog_id);
    out.max_id = max_id.max(catalog_id.0);

    let dir = output_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = output_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("merged");
    let final_path = collision_safe_path(dir, stem, "pdf");
    out.save(&final_path)
        .map_err(|e| format!("Failed to save merged PDF: {e}"))?;
    Ok(final_path)
}

/// Parses a 1-based page-range expression such as `"1-3, 5, 8-10"` into sorted unique pages.
pub fn parse_page_ranges(spec: &str) -> Result<Vec<u32>, String> {
    let mut out = Vec::new();
    for part in spec.split(',') {
        let t = part.trim();
        if t.is_empty() {
            continue;
        }
        if let Some((a, b)) = t.split_once('-') {
            let start = a.trim().parse::<u32>().map_err(|_| format!("Invalid page '{a}'"))?;
            let end = b.trim().parse::<u32>().map_err(|_| format!("Invalid page '{b}'"))?;
            if start == 0 || end == 0 || start > end {
                return Err(format!("Invalid page range '{t}'"));
            }
            for p in start..=end {
                out.push(p);
            }
        } else {
            let p = t.parse::<u32>().map_err(|_| format!("Invalid page '{t}'"))?;
            if p == 0 {
                return Err("Page numbers start at 1".into());
            }
            out.push(p);
        }
    }
    out.sort_unstable();
    out.dedup();
    if out.is_empty() {
        return Err("Page range cannot be empty".into());
    }
    Ok(out)
}

/// Extracts specific 1-based page numbers into a new collision-safe PDF.
pub fn extract_pdf_pages(
    input: &Path,
    pages_1based: &[u32],
    output_path: &Path,
) -> Result<PathBuf, String> {
    if pages_1based.is_empty() {
        return Err("Provide at least one page number to extract".into());
    }
    let mut doc = Document::load(input)
        .map_err(|e| format!("Failed to load PDF '{}': {e}", input.display()))?;
    let all_pages = doc.get_pages();
    let total = all_pages.len() as u32;
    let to_delete: Vec<u32> = (1..=total).filter(|p| !pages_1based.contains(p)).collect();
    if to_delete.len() == total as usize {
        return Err(format!("None of the requested pages exist (document has {total} pages)"));
    }
    doc.delete_pages(&to_delete);

    let dir = output_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = output_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("extracted");
    let final_path = collision_safe_path(dir, stem, "pdf");
    doc.save(&final_path)
        .map_err(|e| format!("Failed to save extracted PDF: {e}"))?;
    Ok(final_path)
}

/// Rotates all pages of a PDF clockwise by 90, 180, or 270 degrees.
pub fn rotate_pdf(input: &Path, degrees: i64, output_path: &Path) -> Result<PathBuf, String> {
    let mut doc = Document::load(input)
        .map_err(|e| format!("Failed to load PDF '{}': {e}", input.display()))?;
    for (_, page_id) in doc.get_pages() {
        if let Ok(dict) = doc.get_object_mut(page_id).and_then(|o| o.as_dict_mut()) {
            let cur = dict.get(b"Rotate").ok().and_then(|o| o.as_i64().ok()).unwrap_or(0);
            dict.set("Rotate", (cur + degrees).rem_euclid(360));
        }
    }
    let dir = output_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = output_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("rotated");
    let final_path = collision_safe_path(dir, stem, "pdf");
    doc.save(&final_path)
        .map_err(|e| format!("Failed to save rotated PDF: {e}"))?;
    Ok(final_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    use std::fs;

    #[test]
    fn images_to_pdf_merge_split_rotate_inspect_round_trip() {
        let dir = std::env::temp_dir().join(format!("orvyn_pdf_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let img1 = dir.join("p1.png");
        let img2 = dir.join("p2.png");
        RgbImage::from_pixel(120, 80, Rgb([40, 120, 220])).save(&img1).unwrap();
        RgbImage::from_pixel(120, 80, Rgb([220, 120, 40])).save(&img2).unwrap();

        let pdf_a = images_to_pdf(&[img1], &dir.join("a.pdf")).unwrap();
        let pdf_b = images_to_pdf(&[img2], &dir.join("b.pdf")).unwrap();
        assert_eq!(inspect_pdf(&pdf_a).unwrap().page_count, 1);

        let merged = merge_pdfs(&[pdf_a.clone(), pdf_b.clone()], &dir.join("merged.pdf")).unwrap();
        assert_eq!(inspect_pdf(&merged).unwrap().page_count, 2);

        let split = extract_pdf_pages(&merged, &[2], &dir.join("page2.pdf")).unwrap();
        assert_eq!(inspect_pdf(&split).unwrap().page_count, 1);

        let rotated = rotate_pdf(&split, 90, &dir.join("rotated.pdf")).unwrap();
        assert_eq!(inspect_pdf(&rotated).unwrap().page_count, 1);

        assert_eq!(parse_page_ranges("1-3, 5, 2").unwrap(), vec![1, 2, 3, 5]);
        assert!(parse_page_ranges("5-2").is_err());
        assert!(parse_page_ranges("0").is_err());
        assert!(parse_page_ranges("").is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
