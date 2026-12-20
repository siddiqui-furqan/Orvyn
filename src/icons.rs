use crate::actions::wide;
use crate::config::{Action, IconMode, IconRef, WheelSlice};
use crate::vector_icons;
use std::collections::{HashMap, HashSet};
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use tiny_skia::{FilterQuality, Pixmap, PixmapRef, Transform};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, PostMessageW, HICON, ICONINFO, WM_APP,
};

pub const WM_ICONS_READY: u32 = WM_APP + 21;

#[derive(Clone, Debug)]
pub struct IconImage {
    pub width: u32,
    pub height: u32,
    /// Premultiplied RGBA8 pixels ready for `tiny-skia` `PixmapRef::from_bytes`.
    pub rgba: Vec<u8>,
}

impl IconImage {
    pub fn from_pixmap(pm: &Pixmap) -> Self {
        Self {
            width: pm.width(),
            height: pm.height(),
            rgba: pm.data().to_vec(),
        }
    }

    pub fn draw_into(&self, pm: &mut Pixmap, cx: f32, cy: f32, target_px: f32, alpha: f32) {
        if self.width == 0 || self.height == 0 || alpha <= 0.01 {
            return;
        }
        let Some(src) = PixmapRef::from_bytes(&self.rgba, self.width, self.height) else {
            return;
        };
        let scale = (target_px / self.width as f32).min(target_px / self.height as f32);
        let draw_w = self.width as f32 * scale;
        let draw_h = self.height as f32 * scale;
        let transform = Transform::from_scale(scale, scale)
            .post_translate(cx - draw_w / 2.0, cy - draw_h / 2.0);
        let mut p = tiny_skia::PixmapPaint::default();
        p.opacity = alpha.clamp(0.0, 1.0);
        p.quality = FilterQuality::Bilinear;
        pm.draw_pixmap(0, 0, src, &p, transform, None);
    }
}

#[derive(Clone, Debug)]
pub enum SliceIcon {
    Raster(Arc<IconImage>),
    Vector(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum IconRequest {
    Vector(String),
    File(PathBuf),
    Favicon(String),
}

struct CacheState {
    entries: HashMap<String, Option<Arc<IconImage>>>,
    in_flight: HashSet<String>,
}

static ICON_CACHE: OnceLock<Mutex<CacheState>> = OnceLock::new();

fn cache() -> &'static Mutex<CacheState> {
    ICON_CACHE.get_or_init(|| {
        Mutex::new(CacheState {
            entries: HashMap::new(),
            in_flight: HashSet::new(),
        })
    })
}

fn extract_url_host(url: &str) -> Option<String> {
    let rest = url
        .trim()
        .strip_prefix("https://")
        .or_else(|| url.trim().strip_prefix("http://"))?;
    let host_port = rest.split('/').next()?.split('?').next()?.trim();
    let host = host_port.split(':').next()?.trim().to_ascii_lowercase();
    if host.is_empty() || !host.contains('.') {
        return None;
    }
    Some(host)
}

fn resolve_request(slice: &WheelSlice) -> IconRequest {
    let fallback_vec = || vector_icons::smart_vector_icon_for_slice(slice).to_string();

    if slice.icon_mode == IconMode::Vector {
        if let Some(IconRef::Builtin { name }) = &slice.icon {
            return IconRequest::Vector(name.clone());
        }
        return IconRequest::Vector(fallback_vec());
    }

    if slice.icon_mode == IconMode::Custom {
        match &slice.icon {
            Some(IconRef::File { path }) => return IconRequest::File(path.clone()),
            Some(IconRef::Favicon { url }) => return IconRequest::Favicon(url.clone()),
            Some(IconRef::Builtin { name }) => return IconRequest::Vector(name.clone()),
            None => {}
        }
    }

    if let Some(icon) = &slice.icon {
        match icon {
            IconRef::File { path } => return IconRequest::File(path.clone()),
            IconRef::Favicon { url } => return IconRequest::Favicon(url.clone()),
            IconRef::Builtin { name } if slice.icon_mode == IconMode::Auto => {
                return IconRequest::Vector(name.clone());
            }
            IconRef::Builtin { .. } => {}
        }
    }

    match &slice.action {
        Action::Launch { executable, .. } | Action::Command { executable, .. } => {
            let exe_lower = executable.to_string_lossy().to_ascii_lowercase();
            if slice.icon_mode == IconMode::Auto
                && (exe_lower == "wt.exe"
                    || exe_lower == "cmd.exe"
                    || exe_lower == "powershell.exe"
                    || exe_lower == "pwsh.exe")
            {
                return IconRequest::Vector("terminal".into());
            }
            IconRequest::File(executable.clone())
        }
        Action::OpenTarget { target } => IconRequest::File(target.clone()),
        Action::Url { url } => {
            if slice.icon_mode == IconMode::Native {
                IconRequest::Vector(fallback_vec())
            } else {
                IconRequest::Favicon(url.clone())
            }
        }
        _ => IconRequest::Vector(fallback_vec()),
    }
}

/// Resolve icons for a list of slices without blocking the UI thread.
/// Any uncached native/favicon asset is fetched in a background thread and notifies `notify_hwnd`.
pub fn resolve_slice_icons(
    slices: &[WheelSlice],
    notify_hwnd: Option<isize>,
    show_icons: bool,
) -> Vec<SliceIcon> {
    if !show_icons {
        return slices
            .iter()
            .map(|s| SliceIcon::Vector(vector_icons::smart_vector_icon_for_slice(s).to_string()))
            .collect();
    }

    let mut missing: Vec<(String, IconRequest)> = Vec::new();
    let mut out = Vec::with_capacity(slices.len());

    if let Ok(mut guard) = cache().lock() {
        if guard.entries.len() > 256 {
            guard.entries.clear();
        }
        for slice in slices {
            let req = resolve_request(slice);
            match &req {
                IconRequest::Vector(name) => {
                    out.push(SliceIcon::Vector(name.clone()));
                }
                IconRequest::File(path) => {
                    let key = format!("file:{}", path.to_string_lossy().to_ascii_lowercase());
                    if let Some(found) = guard.entries.get(&key) {
                        if let Some(img) = found {
                            out.push(SliceIcon::Raster(img.clone()));
                        } else {
                            out.push(SliceIcon::Vector(
                                vector_icons::smart_vector_icon_for_slice(slice).to_string(),
                            ));
                        }
                    } else {
                        if guard.in_flight.insert(key.clone()) {
                            missing.push((key, req));
                        }
                        out.push(SliceIcon::Vector(
                            vector_icons::smart_vector_icon_for_slice(slice).to_string(),
                        ));
                    }
                }
                IconRequest::Favicon(url) => {
                    let host = extract_url_host(url).unwrap_or_else(|| url.to_ascii_lowercase());
                    let key = format!("fav:{host}");
                    if let Some(found) = guard.entries.get(&key) {
                        if let Some(img) = found {
                            out.push(SliceIcon::Raster(img.clone()));
                        } else {
                            out.push(SliceIcon::Vector(
                                vector_icons::smart_vector_icon_for_slice(slice).to_string(),
                            ));
                        }
                    } else {
                        if guard.in_flight.insert(key.clone()) {
                            missing.push((key, req));
                        }
                        out.push(SliceIcon::Vector(
                            vector_icons::smart_vector_icon_for_slice(slice).to_string(),
                        ));
                    }
                }
            }
        }
    } else {
        for slice in slices {
            out.push(SliceIcon::Vector(
                vector_icons::smart_vector_icon_for_slice(slice).to_string(),
            ));
        }
    }

    if !missing.is_empty() {
        std::thread::spawn(move || {
            for (key, req) in missing {
                let loaded = match req {
                    IconRequest::File(path) => load_or_extract_file_icon(&key, &path).map(Arc::new),
                    IconRequest::Favicon(url) => load_or_fetch_favicon(&key, &url).map(Arc::new),
                    IconRequest::Vector(_) => None,
                };
                if let Ok(mut guard) = cache().lock() {
                    guard.entries.insert(key.clone(), loaded);
                    guard.in_flight.remove(&key);
                }
            }
            if let Some(raw) = notify_hwnd {
                let hwnd = HWND(raw as *mut std::ffi::c_void);
                unsafe {
                    let _ = PostMessageW(hwnd, WM_ICONS_READY, WPARAM(0), LPARAM(0));
                }
            }
        });
    }

    out
}

fn cache_dir() -> PathBuf {
    crate::config::icon_cache_dir()
}

fn cache_file_for(key: &str) -> PathBuf {
    let mut h = 0xcbf29ce484222325u64;
    for b in key.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    cache_dir().join(format!("{h:016x}.rgba"))
}

fn read_disk_cache(key: &str) -> Option<IconImage> {
    let disk = cache_file_for(key);
    let bytes = std::fs::read(&disk).ok()?;
    if bytes.len() < 8 {
        return None;
    }
    let w = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let h = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    let expected = 8 + (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if w > 0 && h > 0 && w <= 256 && h <= 256 && bytes.len() == expected {
        Some(IconImage {
            width: w,
            height: h,
            rgba: bytes[8..].to_vec(),
        })
    } else {
        None
    }
}

fn write_disk_cache(key: &str, img: &IconImage) {
    let _ = std::fs::create_dir_all(cache_dir());
    let mut buf = Vec::with_capacity(8 + img.rgba.len());
    buf.extend_from_slice(&img.width.to_le_bytes());
    buf.extend_from_slice(&img.height.to_le_bytes());
    buf.extend_from_slice(&img.rgba);
    let _ = std::fs::write(cache_file_for(key), &buf);
}

/// Remove any cached in-memory or on-disk icon entry for `path` (e.g. after the user picks a
/// custom PNG/ICO file or replaces an existing icon on disk).
pub fn invalidate_file_icon_cache(path: &Path) {
    let key = format!("file:{}", path.to_string_lossy().to_ascii_lowercase());
    if let Ok(mut guard) = cache().lock() {
        guard.entries.remove(&key);
        guard.in_flight.remove(&key);
    }
    let _ = std::fs::remove_file(cache_file_for(&key));
}

fn decode_custom_image_file(path: &Path) -> Option<IconImage> {
    let img = image::open(path).ok()?;
    let w = img.width();
    let h = img.height();
    if w == 0 || h == 0 {
        return None;
    }
    let resized = if w > 128 || h > 128 {
        img.resize(128, 128, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let (rw, rh) = rgba.dimensions();
    let mut premul = Vec::with_capacity((rw * rh * 4) as usize);
    for px in rgba.pixels() {
        let a = px[3] as f32 / 255.0;
        premul.push((px[0] as f32 * a).round() as u8);
        premul.push((px[1] as f32 * a).round() as u8);
        premul.push((px[2] as f32 * a).round() as u8);
        premul.push(px[3]);
    }
    Some(IconImage {
        width: rw,
        height: rh,
        rgba: premul,
    })
}

fn load_or_extract_file_icon(key: &str, path: &Path) -> Option<IconImage> {
    if let Some(cached) = read_disk_cache(key) {
        return Some(cached);
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();

    if matches!(ext.as_str(), "png" | "ico") {
        if let Some(img) = decode_custom_image_file(path) {
            write_disk_cache(key, &img);
            return Some(img);
        }
        if let Ok(bytes) = std::fs::read(path) {
            if let Some(img) = decode_png_or_ico(&bytes) {
                if img.width <= 256 && img.height <= 256 {
                    write_disk_cache(key, &img);
                }
                return Some(img);
            }
        }
    }

    let resolved = resolve_on_path_if_bare(path);
    let img = unsafe { extract_shell_icon(&resolved) }?;
    write_disk_cache(key, &img);
    Some(img)
}

fn load_or_fetch_favicon(key: &str, url: &str) -> Option<IconImage> {
    if let Some(cached) = read_disk_cache(key) {
        return Some(cached);
    }
    let host = extract_url_host(url)?;
    let path = format!("/s2/favicons?domain={host}&sz=64");
    let bytes = http_get_bytes("www.google.com", &path, true, 2500)?;
    let img = decode_png_or_ico(&bytes)?;
    write_disk_cache(key, &img);
    Some(img)
}

fn decode_png_or_ico(bytes: &[u8]) -> Option<IconImage> {
    if let Ok(pm) = Pixmap::decode_png(bytes) {
        return Some(IconImage::from_pixmap(&pm));
    }
    if bytes.len() >= 22 && bytes[0] == 0 && bytes[1] == 0 && bytes[2] == 1 && bytes[3] == 0 {
        let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
        for i in 0..count.min(16) {
            let off = 6 + i * 16;
            if off + 16 > bytes.len() {
                break;
            }
            let size = u32::from_le_bytes([
                bytes[off + 8],
                bytes[off + 9],
                bytes[off + 10],
                bytes[off + 11],
            ]) as usize;
            let data_off = u32::from_le_bytes([
                bytes[off + 12],
                bytes[off + 13],
                bytes[off + 14],
                bytes[off + 15],
            ]) as usize;
            if data_off + size <= bytes.len() {
                if let Ok(pm) = Pixmap::decode_png(&bytes[data_off..data_off + size]) {
                    return Some(IconImage::from_pixmap(&pm));
                }
            }
        }
    }
    None
}

fn http_get_bytes(
    host: &str,
    path_and_query: &str,
    https: bool,
    timeout_ms: i32,
) -> Option<Vec<u8>> {
    unsafe {
        let ua = wide(&format!("Orvyn/{}", crate::config::APP_VERSION));
        let h_session = WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_session.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(h_session, timeout_ms, timeout_ms, timeout_ms, timeout_ms);

        let whost = wide(host);
        let port = if https { 443 } else { 80 };
        let h_connect = WinHttpConnect(h_session, PCWSTR(whost.as_ptr()), port, 0);
        if h_connect.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }

        let verb = wide("GET");
        let wpath = wide(path_and_query);
        let flags = if https {
            WINHTTP_FLAG_SECURE
        } else {
            WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let h_request = WinHttpOpenRequest(
            h_connect,
            PCWSTR(verb.as_ptr()),
            PCWSTR(wpath.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if h_request.is_null() {
            let _ = WinHttpCloseHandle(h_connect);
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }

        let sent = WinHttpSendRequest(h_request, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(h_request, std::ptr::null_mut()).is_ok();
        if !sent {
            let _ = WinHttpCloseHandle(h_request);
            let _ = WinHttpCloseHandle(h_connect);
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }

        let mut status: u32 = 0;
        let mut status_len: u32 = size_of::<u32>() as u32;
        let ok_status = WinHttpQueryHeaders(
            h_request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut _),
            &mut status_len,
            std::ptr::null_mut(),
        )
        .is_ok();
        if !ok_status || status != 200 {
            let _ = WinHttpCloseHandle(h_request);
            let _ = WinHttpCloseHandle(h_connect);
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }

        let mut out = Vec::new();
        let max_bytes = 256 * 1024usize;
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(h_request, &mut avail).is_err() || avail == 0 {
                break;
            }
            if out.len() + avail as usize > max_bytes {
                out.clear();
                break;
            }
            let start = out.len();
            out.resize(start + avail as usize, 0);
            let mut read: u32 = 0;
            if WinHttpReadData(
                h_request,
                out[start..].as_mut_ptr() as *mut _,
                avail,
                &mut read,
            )
            .is_err()
                || read == 0
            {
                out.truncate(start);
                break;
            }
            out.truncate(start + read as usize);
        }

        let _ = WinHttpCloseHandle(h_request);
        let _ = WinHttpCloseHandle(h_connect);
        let _ = WinHttpCloseHandle(h_session);
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }
}

fn resolve_on_path_if_bare(path: &Path) -> PathBuf {
    if path.is_absolute() || path.exists() {
        return path.to_path_buf();
    }
    if let Some(name) = path.file_name() {
        if let Some(path_env) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_env) {
                let candidate = dir.join(name);
                if candidate.exists() {
                    return candidate;
                }
            }
        }
        let sys = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let sys32 = sys.join("System32").join(name);
        if sys32.exists() {
            return sys32;
        }
    }
    path.to_path_buf()
}

unsafe fn extract_shell_icon(path: &Path) -> Option<IconImage> {
    let wpath = wide(&path.to_string_lossy());
    let mut sfi = SHFILEINFOW::default();
    let res = SHGetFileInfoW(
        PCWSTR(wpath.as_ptr()),
        Default::default(),
        Some(&mut sfi),
        size_of::<SHFILEINFOW>() as u32,
        SHGFI_ICON | SHGFI_LARGEICON,
    );
    if res == 0 || sfi.hIcon.is_invalid() {
        return None;
    }
    let hicon: HICON = sfi.hIcon;
    let img = hicon_to_rgba(hicon);
    let _ = DestroyIcon(hicon);
    img
}

unsafe fn hicon_to_rgba(hicon: HICON) -> Option<IconImage> {
    let mut ii = ICONINFO::default();
    if GetIconInfo(hicon, &mut ii).is_err() {
        return None;
    }
    let cleanup = || {
        if !ii.hbmColor.is_invalid() {
            let _ = DeleteObject(ii.hbmColor);
        }
        if !ii.hbmMask.is_invalid() {
            let _ = DeleteObject(ii.hbmMask);
        }
    };

    if ii.hbmColor.is_invalid() {
        cleanup();
        return None;
    }

    let mut bmp = BITMAP::default();
    let got = windows::Win32::Graphics::Gdi::GetObjectW(
        ii.hbmColor,
        size_of::<BITMAP>() as i32,
        Some(&mut bmp as *mut _ as *mut _),
    );
    if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
        cleanup();
        return None;
    }

    let w = bmp.bmWidth as u32;
    let h = bmp.bmHeight as u32;
    let hdc = CreateCompatibleDC(None);
    let mut bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bgra = vec![0u8; (w * h * 4) as usize];
    let lines = GetDIBits(
        hdc,
        ii.hbmColor,
        0,
        h,
        Some(bgra.as_mut_ptr() as *mut _),
        &mut bi,
        DIB_RGB_COLORS,
    );
    let _ = DeleteDC(hdc);
    cleanup();

    if lines == 0 {
        return None;
    }

    let any_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
    let mut rgba = vec![0u8; bgra.len()];
    for (s, d) in bgra.chunks_exact(4).zip(rgba.chunks_exact_mut(4)) {
        let a = if any_alpha { s[3] } else { 255 };
        let af = a as f32 / 255.0;
        d[0] = (s[2] as f32 * af).round() as u8;
        d[1] = (s[1] as f32 * af).round() as u8;
        d[2] = (s[0] as f32 * af).round() as u8;
        d[3] = a;
    }

    Some(IconImage {
        width: w,
        height: h,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_extraction_handles_http_https_and_ports() {
        assert_eq!(
            extract_url_host("https://github.com/openai"),
            Some("github.com".into())
        );
        assert_eq!(
            extract_url_host("http://docs.rs:8080/crate"),
            Some("docs.rs".into())
        );
        assert_eq!(extract_url_host("not-a-url"), None);
    }

    #[test]
    fn icon_mode_resolution_respects_user_choice() {
        let mut s = WheelSlice::new(
            "1",
            "Terminal",
            Action::Launch {
                executable: PathBuf::from("wt.exe"),
                args: vec![],
                working_directory: None,
            },
        );
        assert_eq!(resolve_request(&s), IconRequest::Vector("terminal".into()));

        s.icon_mode = IconMode::Native;
        assert_eq!(
            resolve_request(&s),
            IconRequest::File(PathBuf::from("wt.exe"))
        );

        s.icon_mode = IconMode::Vector;
        s.icon = Some(IconRef::Builtin {
            name: "code".into(),
        });
        assert_eq!(resolve_request(&s), IconRequest::Vector("code".into()));
    }

    #[test]
    fn custom_file_icon_resolves_and_decodes_png() {
        let mut pm = Pixmap::new(4, 4).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(64, 128, 255, 255));
        let png = pm.encode_png().unwrap();
        let path = std::env::temp_dir().join(format!(
            "orvyn-custom-icon-{}-{}.png",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::write(&path, &png).unwrap();

        let mut s = WheelSlice::new(
            "custom-1",
            "Custom",
            Action::Shortcut {
                chord: "ctrl+c".into(),
            },
        );
        s.icon_mode = IconMode::Custom;
        s.icon = Some(IconRef::File { path: path.clone() });
        assert_eq!(resolve_request(&s), IconRequest::File(path.clone()));

        let decoded = load_or_extract_file_icon(
            &format!("test-file:{}", path.to_string_lossy().to_ascii_lowercase()),
            &path,
        );
        let _ = std::fs::remove_file(&path);
        let img = decoded.expect("custom PNG icon should decode cleanly");
        assert_eq!(img.width, 4);
        assert_eq!(img.height, 4);
    }
}
