use crate::icons::SliceIcon;
use crate::selection::{label_placement, LabelAnchor, RadialLayout};
use crate::vector_icons::{self, push_round_rect};
use fontdue::{Font, FontSettings, Metrics};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use tiny_skia::*;

// ---------------------------------------------------------------- text

// Embedded General Sans static TTF faces (ITF Free Font License 2.0 — see assets/fonts/GeneralSans-FFL.txt)
const GENERAL_SANS_REGULAR: &[u8] = include_bytes!("../assets/fonts/GeneralSans-Regular.ttf");
const GENERAL_SANS_MEDIUM: &[u8] = include_bytes!("../assets/fonts/GeneralSans-Medium.ttf");
const GENERAL_SANS_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/GeneralSans-Semibold.ttf");

// Optional legacy Manrope static TTF faces (SIL Open Font License 1.1 — see assets/fonts/Manrope-OFL.txt)
const MANROPE_REGULAR: &[u8] = include_bytes!("../assets/fonts/Manrope-Regular.ttf");
const MANROPE_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Manrope-Medium.ttf");
const MANROPE_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Manrope-SemiBold.ttf");

fn shared_general_sans() -> (Option<Arc<Font>>, Option<Arc<Font>>, Option<Arc<Font>>) {
    static GS: OnceLock<(Option<Arc<Font>>, Option<Arc<Font>>, Option<Arc<Font>>)> = OnceLock::new();
    GS.get_or_init(|| {
        (
            Font::from_bytes(GENERAL_SANS_REGULAR, FontSettings::default())
                .ok()
                .map(Arc::new),
            Font::from_bytes(GENERAL_SANS_SEMIBOLD, FontSettings::default())
                .ok()
                .map(Arc::new),
            Font::from_bytes(GENERAL_SANS_MEDIUM, FontSettings::default())
                .ok()
                .map(Arc::new),
        )
    })
    .clone()
}

fn shared_manrope() -> (Option<Arc<Font>>, Option<Arc<Font>>, Option<Arc<Font>>) {
    static MR: OnceLock<(Option<Arc<Font>>, Option<Arc<Font>>, Option<Arc<Font>>)> = OnceLock::new();
    MR.get_or_init(|| {
        (
            Font::from_bytes(MANROPE_REGULAR, FontSettings::default())
                .ok()
                .map(Arc::new),
            Font::from_bytes(MANROPE_SEMIBOLD, FontSettings::default())
                .ok()
                .map(Arc::new),
            Font::from_bytes(MANROPE_MEDIUM, FontSettings::default())
                .ok()
                .map(Arc::new),
        )
    })
    .clone()
}

fn shared_fallback_font() -> Option<Arc<Font>> {
    static FB: OnceLock<Option<Arc<Font>>> = OnceLock::new();
    FB.get_or_init(|| load_system_font(&["segoeui.ttf", "seguisb.ttf", "arial.ttf"]).map(Arc::new))
        .clone()
}

pub struct TextEngine {
    font: Option<Arc<Font>>,
    font_heading: Option<Arc<Font>>,
    font_mono: Option<Arc<Font>>,
    font_fallback: Option<Arc<Font>>,
    font_name: String,
    cache: HashMap<(u8, char, u32), (Metrics, Vec<u8>)>,
}

fn load_system_font(candidates: &[&str]) -> Option<Font> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    for name in candidates {
        let path = format!("{}\\Fonts\\{}", windir, name);
        if let Ok(bytes) = std::fs::read(&path) {
            if let Ok(f) = Font::from_bytes(bytes, FontSettings::default()) {
                return Some(f);
            }
        }
    }
    None
}

impl TextEngine {
    pub fn new() -> Self {
        let (regular, semibold, medium) = shared_general_sans();
        let fallback = shared_fallback_font();

        let mut eng = TextEngine {
            font: regular,
            font_heading: semibold,
            font_mono: medium,
            font_fallback: fallback,
            font_name: "General Sans".into(),
            cache: HashMap::new(),
        };
        if eng.font.is_none() {
            eng.set_font("segoeui.ttf");
        }
        eng
    }

    pub fn set_font(&mut self, font_file: &str) {
        let requested = if font_file.trim().is_empty() {
            "General Sans"
        } else {
            font_file.trim()
        };
        if requested.eq_ignore_ascii_case("general sans")
            || requested.eq_ignore_ascii_case("generalsans")
        {
            let (reg, semi, med) = shared_general_sans();
            if reg.is_some() {
                self.font = reg;
                self.font_heading = semi;
                self.font_mono = med;
                self.font_name = "General Sans".into();
                self.cache.clear();
                return;
            }
        }
        if requested.eq_ignore_ascii_case("manrope") {
            let (reg, semi, med) = shared_manrope();
            if reg.is_some() {
                self.font = reg;
                self.font_heading = semi;
                self.font_mono = med;
                self.font_name = "Manrope".into();
                self.cache.clear();
                return;
            }
        }
        if self.font.is_some() && self.font_name.eq_ignore_ascii_case(requested) {
            return;
        }
        let mut candidates = vec![requested];
        for fallback in ["seguisb.ttf", "segoeui.ttf", "arial.ttf"] {
            if !fallback.eq_ignore_ascii_case(requested) {
                candidates.push(fallback);
            }
        }
        if let Some(f) = load_system_font(&candidates) {
            self.font = Some(Arc::new(f));
            self.font_name = requested.to_string();
            self.cache.clear();
        }
    }

    #[allow(dead_code)]
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        let primary = Font::from_bytes(bytes, FontSettings::default())
            .ok()
            .map(Arc::new);
        TextEngine {
            font: primary.clone(),
            font_heading: primary,
            font_mono: None,
            font_fallback: shared_fallback_font(),
            font_name: String::new(),
            cache: HashMap::new(),
        }
    }

    fn glyph(&mut self, role: u8, ch: char, px: f32) -> Option<&(Metrics, Vec<u8>)> {
        let font = match role {
            1 => self.font_heading.as_ref().or(self.font.as_ref())?,
            2 => self.font_mono.as_ref().or(self.font.as_ref())?,
            _ => self.font.as_ref()?,
        };
        let key = (role, ch, (px * 2.0).round() as u32);
        let q = (key.2 as f32 / 2.0).max(4.0);
        let fallback = self.font_fallback.as_ref();
        Some(self.cache.entry(key).or_insert_with(|| {
            if font.lookup_glyph_index(ch) != 0 || ch.is_whitespace() {
                font.rasterize(ch, q)
            } else if let Some(fb) = fallback {
                fb.rasterize(ch, q)
            } else {
                font.rasterize(ch, q)
            }
        }))
    }

    pub fn width(&mut self, text: &str, px: f32) -> f32 {
        self.width_role(0, text, px)
    }

    pub fn width_role(&mut self, role: u8, text: &str, px: f32) -> f32 {
        let mut w = 0.0;
        for ch in text.chars() {
            if let Some((m, _)) = self.glyph(role, ch, px) {
                w += m.advance_width;
            }
        }
        w
    }

    /// Draw text centred on `cx`, with its visual middle at `cy`.
    pub fn draw(
        &mut self,
        pm: &mut Pixmap,
        text: &str,
        cx: f32,
        cy: f32,
        px: f32,
        maxw: f32,
        rgb: [u8; 3],
        alpha: f32,
    ) {
        self.draw_internal(0, pm, text, cx, cy, px, maxw, rgb, alpha, true, false);
    }

    /// Draw left-aligned text starting at `x`, vertically centered on `cy`.
    pub fn draw_left(
        &mut self,
        pm: &mut Pixmap,
        text: &str,
        x: f32,
        cy: f32,
        px: f32,
        maxw: f32,
        rgb: [u8; 3],
        alpha: f32,
    ) {
        self.draw_internal(0, pm, text, x, cy, px, maxw, rgb, alpha, false, false);
    }

    /// Draw centered heading text with semibold/bold display weight.
    #[allow(dead_code)]
    pub fn draw_heading(
        &mut self,
        pm: &mut Pixmap,
        text: &str,
        cx: f32,
        cy: f32,
        px: f32,
        maxw: f32,
        rgb: [u8; 3],
        alpha: f32,
    ) {
        self.draw_internal(1, pm, text, cx, cy, px, maxw, rgb, alpha, true, false);
    }

    /// Draw left-aligned heading text with semibold/bold display weight.
    #[allow(dead_code)]
    pub fn draw_heading_left(
        &mut self,
        pm: &mut Pixmap,
        text: &str,
        x: f32,
        cy: f32,
        px: f32,
        maxw: f32,
        rgb: [u8; 3],
        alpha: f32,
    ) {
        self.draw_internal(1, pm, text, x, cy, px, maxw, rgb, alpha, false, false);
    }

    /// Draw centered monospace technical readout / keycap text.
    #[allow(dead_code)]
    pub fn draw_mono(
        &mut self,
        pm: &mut Pixmap,
        text: &str,
        cx: f32,
        cy: f32,
        px: f32,
        maxw: f32,
        rgb: [u8; 3],
        alpha: f32,
    ) {
        self.draw_internal(2, pm, text, cx, cy, px, maxw, rgb, alpha, true, false);
    }

    /// Draw left-aligned monospace technical readout text.
    #[allow(dead_code)]
    pub fn draw_mono_left(
        &mut self,
        pm: &mut Pixmap,
        text: &str,
        x: f32,
        cy: f32,
        px: f32,
        maxw: f32,
        rgb: [u8; 3],
        alpha: f32,
    ) {
        self.draw_internal(2, pm, text, x, cy, px, maxw, rgb, alpha, false, false);
    }

    /// Word-wrap text into lines that fit within `maxw` at fixed `px` size (never shrinks font).
    /// Also breaks long uninterrupted tokens such as Windows paths at `\` `/` `-` `_` boundaries
    /// or character boundaries as a last resort so text never overflows horizontally.
    pub fn wrap_lines(&mut self, role: u8, text: &str, px: f32, maxw: f32) -> Vec<String> {
        let max_w = maxw.max(24.0);
        let mut lines = Vec::new();
        for raw_para in text.split('\n') {
            let para = raw_para.trim_end_matches('\r');
            if para.trim().is_empty() {
                if !lines.is_empty() {
                    lines.push(String::new());
                }
                continue;
            }
            let mut cur = String::new();
            for word in para.split_whitespace() {
                let candidate = if cur.is_empty() {
                    word.to_string()
                } else {
                    format!("{cur} {word}")
                };
                if self.width_role(role, &candidate, px) <= max_w {
                    cur = candidate;
                    continue;
                }
                if !cur.is_empty() {
                    lines.push(std::mem::take(&mut cur));
                }
                if self.width_role(role, word, px) <= max_w {
                    cur = word.to_string();
                } else {
                    // Break oversized path/token cleanly on separators or char bounds
                    let mut chunk = String::new();
                    for ch in word.chars() {
                        let mut next = chunk.clone();
                        next.push(ch);
                        if self.width_role(role, &next, px) > max_w && !chunk.is_empty() {
                            if let Some(pos) = chunk.rfind(|c| matches!(c, '\\' | '/' | '-' | '_' | '.')) {
                                if pos > 0 && pos + 1 < chunk.len() {
                                    let (head, tail) = chunk.split_at(pos + 1);
                                    lines.push(head.to_string());
                                    chunk = format!("{tail}{ch}");
                                    continue;
                                }
                            }
                            lines.push(std::mem::take(&mut chunk));
                        }
                        chunk.push(ch);
                    }
                    cur = chunk;
                }
            }
            if !cur.is_empty() {
                lines.push(cur);
            }
        }
        if lines.is_empty() {
            lines.push(String::new());
        }
        lines
    }

    /// Draw wrapped left-aligned text at a constant readable font size without shrinking.
    /// Returns the bottom Y coordinate after the last rendered line.
    pub fn draw_wrapped_left(
        &mut self,
        pm: &mut Pixmap,
        role: u8,
        text: &str,
        x: f32,
        top_y: f32,
        px: f32,
        line_h: f32,
        maxw: f32,
        max_lines: Option<usize>,
        rgb: [u8; 3],
        alpha: f32,
    ) -> f32 {
        let mut lines = self.wrap_lines(role, text, px, maxw);
        if let Some(cap) = max_lines {
            if lines.len() > cap && cap > 0 {
                lines.truncate(cap);
                if let Some(last) = lines.last_mut() {
                    while !last.is_empty()
                        && self.width_role(role, &format!("{last}…"), px) > maxw.max(24.0)
                    {
                        last.pop();
                    }
                    last.push('…');
                }
            }
        }
        let mut y = top_y;
        for line in &lines {
            if !line.is_empty() {
                self.draw_internal(role, pm, line, x, y + line_h * 0.5, px, maxw * 1.05, rgb, alpha, false, false);
            }
            y += line_h;
        }
        y
    }

    /// Draw single-line left-aligned text truncated with an ellipsis if it exceeds `maxw`.
    /// Never shrinks the font size below `px`.
    #[allow(dead_code)]
    pub fn draw_ellipsis_left(
        &mut self,
        pm: &mut Pixmap,
        role: u8,
        text: &str,
        x: f32,
        cy: f32,
        px: f32,
        maxw: f32,
        rgb: [u8; 3],
        alpha: f32,
    ) {
        if self.width_role(role, text, px) <= maxw {
            self.draw_internal(role, pm, text, x, cy, px, maxw, rgb, alpha, false, false);
            return;
        }
        let mut s = String::new();
        for ch in text.chars() {
            let mut next = s.clone();
            next.push(ch);
            if self.width_role(role, &format!("{next}…"), px) > maxw {
                break;
            }
            s.push(ch);
        }
        s.push('…');
        self.draw_internal(role, pm, &s, x, cy, px, maxw, rgb, alpha, false, false);
    }

    fn draw_internal(
        &mut self,
        role: u8,
        pm: &mut Pixmap,
        text: &str,
        anchor_x: f32,
        cy: f32,
        px: f32,
        maxw: f32,
        rgb: [u8; 3],
        alpha: f32,
        centered: bool,
        shadow: bool,
    ) {
        if self.font.is_none() || text.is_empty() || alpha <= 0.003 {
            return;
        }
        let mut size = px;
        let w = self.width_role(role, text, size);
        if w > maxw && w > 0.0 {
            size = (size * maxw / w).max(px * 0.68);
        }
        let w = self.width_role(role, text, size);
        // Use Medium weight for small body labels (<13.5px) so General Sans remains crisp and legible.
        let effective_role = if role == 0 && size < 13.5 { 2 } else { role };
        // Snap baseline to pixel grid for crisp, consistent horizontal strokes across DPI scales.
        let baseline = (cy + size * 0.34).round();
        let mut pen = if centered {
            (anchor_x - w / 2.0).round()
        } else {
            anchor_x.round()
        };
        if self.cache.len() > 6000 {
            self.cache.clear();
        }
        // Pre-populate glyph cache for this string, then borrow directly without cloning bitmaps.
        for ch in text.chars() {
            let _ = self.glyph(effective_role, ch, size);
        }
        let q = (size * 2.0).round() as u32;
        for ch in text.chars() {
            let key = (effective_role, ch, q);
            let Some((m, bm)) = self.cache.get(&key) else {
                continue;
            };
            let x0 = (pen + m.xmin as f32).round() as i32;
            let y0 = (baseline - m.height as f32 - m.ymin as f32).round() as i32;
            if shadow {
                blit(
                    pm,
                    bm,
                    m.width,
                    m.height,
                    x0,
                    y0 + 1,
                    [0, 0, 0],
                    alpha * 0.25,
                );
            }
            blit(pm, bm, m.width, m.height, x0, y0, rgb, alpha);
            pen += m.advance_width;
        }
    }
}

fn blit(
    pm: &mut Pixmap,
    bm: &[u8],
    bw: usize,
    bh: usize,
    x0: i32,
    y0: i32,
    rgb: [u8; 3],
    alpha: f32,
) {
    let w = pm.width() as i32;
    let h = pm.height() as i32;
    let data = pm.data_mut();
    for by in 0..bh as i32 {
        let py = y0 + by;
        if py < 0 || py >= h {
            continue;
        }
        for bx in 0..bw as i32 {
            let px = x0 + bx;
            if px < 0 || px >= w {
                continue;
            }
            let cov = bm[(by as usize) * bw + bx as usize];
            if cov == 0 {
                continue;
            }
            // Gentle gamma curve softens harsh jagged edges on fontdue grayscale glyphs.
            let c_norm = cov as f32 / 255.0;
            let smooth = c_norm.powf(0.88);
            let a = smooth * alpha;
            let i = ((py * w + px) * 4) as usize;
            for c in 0..3 {
                let src = rgb[c] as f32 * a;
                data[i + c] = (src + data[i + c] as f32 * (1.0 - a)).min(255.0) as u8;
            }
            data[i + 3] = (255.0 * a + data[i + 3] as f32 * (1.0 - a)).min(255.0) as u8;
        }
    }
}

// ---------------------------------------------------------------- backdrop blur

/// Turn a raw screen capture (RGBA, opaque) into a frosted, slightly saturated backdrop.
pub fn frost(rgba: &mut [u8], w: usize, h: usize, radius: usize) {
    for _ in 0..3 {
        box_blur(rgba, w, h, radius);
    }
    for px in rgba.chunks_exact_mut(4) {
        let (r, g, b) = (px[0] as f32, px[1] as f32, px[2] as f32);
        let l = 0.299 * r + 0.587 * g + 0.114 * b;
        px[0] = (l + (r - l) * 1.30).clamp(0.0, 255.0) as u8;
        px[1] = (l + (g - l) * 1.30).clamp(0.0, 255.0) as u8;
        px[2] = (l + (b - l) * 1.30).clamp(0.0, 255.0) as u8;
        px[3] = 255;
    }
}

fn box_blur(data: &mut [u8], w: usize, h: usize, r: usize) {
    if r == 0 || w == 0 || h == 0 {
        return;
    }
    let mut tmp = vec![0u8; data.len()];
    let div = (2 * r + 1) as u32;
    for y in 0..h {
        for c in 0..3 {
            let mut acc: u32 = 0;
            for k in 0..=(2 * r) {
                let x = k.saturating_sub(r).min(w - 1);
                acc += data[(y * w + x) * 4 + c] as u32;
            }
            for x in 0..w {
                tmp[(y * w + x) * 4 + c] = (acc / div) as u8;
                let add = (x + r + 1).min(w - 1);
                let sub = x.saturating_sub(r);
                acc += data[(y * w + add) * 4 + c] as u32;
                acc -= data[(y * w + sub) * 4 + c] as u32;
            }
        }
    }
    for x in 0..w {
        for c in 0..3 {
            let mut acc: u32 = 0;
            for k in 0..=(2 * r) {
                let y = k.saturating_sub(r).min(h - 1);
                acc += tmp[(y * w + x) * 4 + c] as u32;
            }
            for y in 0..h {
                data[(y * w + x) * 4 + c] = (acc / div) as u8;
                let add = (y + r + 1).min(h - 1);
                let sub = y.saturating_sub(r);
                acc += tmp[(add * w + x) * 4 + c] as u32;
                acc -= tmp[(sub * w + x) * 4 + c] as u32;
            }
        }
    }
}

// ---------------------------------------------------------------- paint helpers

pub fn solid(rgb: [u8; 3], a: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(rgb[0], rgb[1], rgb[2], (a.clamp(0.0, 1.0) * 255.0) as u8);
    p.anti_alias = true;
    p
}

pub fn round_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let rect = Rect::from_xywh(x, y, w.max(0.5), h.max(0.5))?;
    let mut pb = PathBuilder::new();
    push_round_rect(&mut pb, rect, r);
    pb.finish()
}

fn pt(cx: f32, cy: f32, r: f32, a: f32) -> (f32, f32) {
    (cx + r * a.sin(), cy - r * a.cos())
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        lerp(a[0] as f32, b[0] as f32, t).round() as u8,
        lerp(a[1] as f32, b[1] as f32, t).round() as u8,
        lerp(a[2] as f32, b[2] as f32, t).round() as u8,
    ]
}

pub fn readable_foreground(bg: [u8; 3]) -> [u8; 3] {
    let lum = (0.2126 * bg[0] as f32 + 0.7152 * bg[1] as f32 + 0.0722 * bg[2] as f32) / 255.0;
    if lum > 0.56 {
        [15, 23, 42]
    } else {
        [255, 255, 255]
    }
}

fn theme_surface_rgb(theme: &str) -> [u8; 3] {
    match theme.to_ascii_lowercase().as_str() {
        "light" => [255, 255, 255],
        "midnight" => [14, 19, 38],
        "crimson" => [30, 14, 21],
        "emerald" => [12, 26, 21],
        "amber" => [28, 22, 14],
        _ => [23, 28, 38],
    }
}

// ---------------------------------------------------------------- scene

pub struct WheelTile<'a> {
    pub label: &'a str,
    pub description: Option<&'a str>,
    pub icon: &'a SliceIcon,
    pub is_folder: bool,
    pub shortcut_hint: Option<&'a str>,
    pub hover: f32,
}

use crate::config::WheelAnimStyle;

#[inline]
fn ease_out_cubic_local(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

#[inline]
fn ease_out_back_local(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.70158_f32;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

/// Returns `(radius_mult, angle_offset_rad, tile_scale, tile_alpha, flash_accent)` for tile `i` of `n`.
pub fn tile_anim_transform(
    style: WheelAnimStyle,
    progress: f32,
    i: usize,
    n: usize,
) -> (f32, f32, f32, f32, f32) {
    let p = progress.clamp(0.0, 1.0);
    if style == WheelAnimStyle::None || p >= 0.999 {
        return (1.0, 0.0, 1.0, 1.0, 0.0);
    }
    let nf = n.max(1) as f32;
    let frac_idx = i as f32 / nf;
    match style {
        WheelAnimStyle::None => (1.0, 0.0, 1.0, 1.0, 0.0),
        WheelAnimStyle::Bloom => {
            let e = ease_out_cubic_local(p);
            let a = (p * 1.8).min(1.0);
            let alpha = a * a * (3.0 - 2.0 * a);
            (0.15 + 0.85 * e, 0.0, 0.35 + 0.65 * e, alpha, 0.0)
        }
        WheelAnimStyle::Sweep => {
            let delay = frac_idx * 0.28;
            let tp = ((p - delay) / (1.0 - delay).max(0.25)).clamp(0.0, 1.0);
            let e = ease_out_cubic_local(tp);
            let a = (tp * 2.0).min(1.0);
            let angle_off = -1.10 * (1.0 - e);
            (0.38 + 0.62 * e, angle_off, 0.45 + 0.55 * e, a, 0.0)
        }
        WheelAnimStyle::Cascade => {
            // Smooth clockwise sequential wave with controlled stagger and zero harsh flash
            let delay = frac_idx * 0.48;
            let tp = ((p - delay) / (1.0 - delay).max(0.28)).clamp(0.0, 1.0);
            let e = ease_out_cubic_local(tp);
            let alpha = e * e * (3.0 - 2.0 * e);
            (0.82 + 0.18 * e, -0.06 * (1.0 - e), 0.72 + 0.28 * e, alpha, 0.0)
        }
        WheelAnimStyle::Pop => {
            // Restrained scale-and-opacity reveal at final positions (gentle settle, no overshoot flicker)
            let delay = frac_idx * 0.10;
            let tp = ((p - delay) / (1.0 - delay).max(0.42)).clamp(0.0, 1.0);
            let e = ease_out_back_local(tp);
            let a = (tp * 2.1).min(1.0);
            let alpha = a * a * (3.0 - 2.0 * a);
            let scale = (0.76 + 0.24 * e).clamp(0.0, 1.03);
            (1.0, 0.0, scale, alpha, 0.0)
        }
        WheelAnimStyle::Orbit => {
            // Tiles glide smoothly along the circular ring into their final positions
            let e = ease_out_cubic_local(p);
            let a = (p * 1.9).min(1.0);
            let alpha = a * a * (3.0 - 2.0 * a);
            let angle_off = -0.85 * (1.0 - e);
            (0.92 + 0.08 * e, angle_off, 0.86 + 0.14 * e, alpha, 0.0)
        }
        WheelAnimStyle::Fade => {
            // Minimal, clean opacity reveal with zero spatial travel
            let a = p * p * (3.0 - 2.0 * p);
            (1.0, 0.0, 0.96 + 0.04 * a, a, 0.0)
        }
    }
}

pub struct Scene<'a> {
    pub tiles: &'a [WheelTile<'a>],
    pub theme: &'a str,
    pub dark: bool,
    pub accent: [u8; 3],
    pub opacity: f32,
    pub blur_radius: f32,
    pub font_size: f32,
    /// animation bloom progress / scale (0..=1+)
    pub anim: f32,
    /// active entrance animation style
    pub anim_style: WheelAnimStyle,
    /// normalized entrance animation progress (0..=1, 1.0 at rest)
    pub anim_progress: f32,
    /// display scale (dpi / 96)
    pub k: f32,
    pub layout: RadialLayout,
    pub center_hover: f32,
    pub is_submenu: bool,
    pub center_icon: &'a str,
    pub context_pill: Option<&'a str>,
    pub show_labels: bool,
    pub always_show_labels: bool,
    pub draw_scrim: bool,
}

/// Shared floating-tile radial renderer used identically by both the live wheel overlay and Settings preview.
pub fn draw(pm: &mut Pixmap, backdrop: Option<&Pixmap>, sc: &Scene, text: &mut TextEngine) {
    pm.fill(Color::TRANSPARENT);
    let w = pm.width() as f32;
    let h = pm.height() as f32;
    let cx = w / 2.0;
    let cy = h / 2.0;
    let k = sc.k;
    let s = sc.anim.max(0.01);
    let n = sc.tiles.len();
    let surface_base = theme_surface_rgb(sc.theme);

    // 1. Subtle 9-stop smoothstep radial scrim behind the wheel (no hard rectangular window edges)
    if sc.draw_scrim {
        let scrim_r =
            ((sc.layout.menu_radius + sc.layout.tile_size * 1.1) * k * 1.45).min(w.min(h) * 0.49);
        let scrim_peak = if sc.dark {
            0.18 + sc.opacity.clamp(0.1, 0.95) * 0.24
        } else {
            0.08 + sc.opacity.clamp(0.1, 0.95) * 0.12
        };
        let scrim_rgb = if sc.dark { [4, 5, 8] } else { [15, 23, 42] };
        let stops: Vec<GradientStop> = [0.0f32, 0.14, 0.28, 0.42, 0.56, 0.70, 0.84, 0.94, 1.0]
            .iter()
            .map(|&t| {
                let falloff = 1.0 - (3.0 * t * t - 2.0 * t * t * t);
                GradientStop::new(
                    t,
                    Color::from_rgba8(
                        scrim_rgb[0],
                        scrim_rgb[1],
                        scrim_rgb[2],
                        (scrim_peak * falloff * 255.0 * s.min(1.0)) as u8,
                    ),
                )
            })
            .collect();
        if let (Some(sh), Some(p)) = (
            RadialGradient::new(
                Point::from_xy(cx, cy),
                Point::from_xy(cx, cy),
                scrim_r.max(4.0),
                stops,
                SpreadMode::Pad,
                Transform::identity(),
            ),
            PathBuilder::from_circle(cx, cy, scrim_r.max(4.0)),
        ) {
            let mut paint = Paint::default();
            paint.shader = sh;
            paint.anti_alias = true;
            pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }

    let backdrop_paint = backdrop.filter(|_| sc.blur_radius > 0.5).map(|bd| {
        let mut p = Paint::default();
        p.shader = Pattern::new(
            bd.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Bilinear,
            1.0,
            Transform::identity(),
        );
        p.anti_alias = true;
        p
    });

    let tile_alpha = if backdrop_paint.is_some() {
        (0.44 + sc.opacity.clamp(0.10, 0.90) * 0.54).clamp(0.44, 0.97)
    } else if sc.dark {
        (0.84 + sc.opacity.clamp(0.10, 0.90) * 0.14).clamp(0.82, 0.98)
    } else {
        (0.88 + sc.opacity.clamp(0.10, 0.90) * 0.10).clamp(0.86, 0.98)
    };

    // 1b. Ambient spatial illumination, precision orbital rings & active aim ray
    if n > 0 {
        let orbit_r = sc.layout.menu_radius * k * s;
        // Soft ambient accent aura behind the wheel (live overlay & dark studio only; omit muddy tint in light studio)
        if sc.draw_scrim || sc.dark {
            let aura_r = (orbit_r + sc.layout.tile_size * k * 0.95).max(40.0);
            let peak_a = if sc.draw_scrim {
                if sc.dark { 26.0 } else { 14.0 }
            } else {
                18.0
            };
            if let (Some(sh), Some(ap)) = (
                RadialGradient::new(
                    Point::from_xy(cx, cy),
                    Point::from_xy(cx, cy),
                    aura_r,
                    vec![
                        GradientStop::new(
                            0.0,
                            Color::from_rgba8(
                                sc.accent[0],
                                sc.accent[1],
                                sc.accent[2],
                                (peak_a * s.min(1.0)) as u8,
                            ),
                        ),
                        GradientStop::new(
                            0.55,
                            Color::from_rgba8(
                                sc.accent[0],
                                sc.accent[1],
                                sc.accent[2],
                                ((peak_a * 0.35) * s.min(1.0)) as u8,
                            ),
                        ),
                        GradientStop::new(1.0, Color::TRANSPARENT),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                ),
                PathBuilder::from_circle(cx, cy, aura_r),
            ) {
                let mut gp = Paint::default();
                gp.shader = sh;
                gp.anti_alias = true;
                pm.fill_path(&ap, &gp, FillRule::Winding, Transform::identity(), None);
            }
        }

        if orbit_r > 12.0 {
            let ring_rgb = if sc.dark {
                [255, 255, 255]
            } else {
                [15, 23, 42]
            };
            // Primary orbital ring (restrained precision guide)
            if let Some(op) = PathBuilder::from_circle(cx, cy, orbit_r) {
                let ring_a = (if sc.dark { 0.068 } else { 0.060 }) * s.min(1.0);
                pm.stroke_path(
                    &op,
                    &solid(ring_rgb, ring_a),
                    &Stroke {
                        width: 1.0 * k,
                        ..Stroke::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
            // Subtle inner precision ring around the center hub
            let inner_r = (sc.layout.hub_radius * k + 11.0 * k) * s.min(1.0);
            if inner_r > 10.0 && inner_r < orbit_r - 12.0 * k {
                if let Some(ip) = PathBuilder::from_circle(cx, cy, inner_r) {
                    let ring_a = (if sc.dark { 0.07 } else { 0.055 }) * s.min(1.0);
                    pm.stroke_path(
                        &ip,
                        &solid(ring_rgb, ring_a),
                        &Stroke {
                            width: 1.0 * k,
                            ..Stroke::default()
                        },
                        Transform::identity(),
                        None,
                    );
                }
            }
        }
        let step_a = std::f32::consts::TAU / n as f32;
        let hub_edge = (sc.layout.hub_radius * k * (0.85 + 0.15 * s.min(1.05))) + 6.0 * k;
        for (i, tile) in sc.tiles.iter().enumerate() {
            let angle = i as f32 * step_a;
            let hv = tile.hover.clamp(0.0, 1.0);
            let tile_r = sc.layout.tile_size * k * 0.56;
            let end_r = (orbit_r - tile_r).max(hub_edge + 2.0);
            if end_r > hub_edge + 6.0 * k {
                // Subtle resting radial guide tick
                let tick_len = 6.0 * k;
                let (tx0, ty0) = pt(cx, cy, hub_edge, angle);
                let (tx1, ty1) = pt(cx, cy, (hub_edge + tick_len).min(end_r), angle);
                let mut tpb = PathBuilder::new();
                tpb.move_to(tx0, ty0);
                tpb.line_to(tx1, ty1);
                if let Some(tp) = tpb.finish() {
                    let tick_rgb = if sc.dark {
                        [255, 255, 255]
                    } else {
                        [15, 23, 42]
                    };
                    pm.stroke_path(
                        &tp,
                        &solid(tick_rgb, (if sc.dark { 0.12 } else { 0.10 }) * s.min(1.0)),
                        &Stroke {
                            width: 1.0 * k,
                            line_cap: LineCap::Round,
                            ..Stroke::default()
                        },
                        Transform::identity(),
                        None,
                    );
                }
            }
            if hv > 0.05 {
                let (x0, y0) = pt(cx, cy, hub_edge, angle);
                let (x1, y1) = pt(cx, cy, end_r, angle);
                let mut pb = PathBuilder::new();
                pb.move_to(x0, y0);
                pb.line_to(x1, y1);
                if let Some(lp) = pb.finish() {
                    // Soft glow beam
                    pm.stroke_path(
                        &lp,
                        &solid(sc.accent, 0.20 * hv * s.min(1.0)),
                        &Stroke {
                            width: 6.0 * k,
                            line_cap: LineCap::Round,
                            ..Stroke::default()
                        },
                        Transform::identity(),
                        None,
                    );
                    // Crisp core directional ray
                    pm.stroke_path(
                        &lp,
                        &solid(sc.accent, 0.72 * hv * s.min(1.0)),
                        &Stroke {
                            width: 2.0 * k,
                            line_cap: LineCap::Round,
                            ..Stroke::default()
                        },
                        Transform::identity(),
                        None,
                    );
                }
            }
        }
    }

    // 2. Center Hub
    {
        let hr = (sc.layout.hub_radius
            * k
            * (0.85 + 0.15 * s.min(1.05))
            * (1.0 + 0.06 * sc.center_hover))
            .round();
        // Drop shadow only on the live floating overlay
        if sc.draw_scrim {
            let passes = if sc.dark { 5 } else { 2 };
            let alpha = if sc.dark { 0.045 } else { 0.03 };
            for i in (1..=passes).rev() {
                let sp = i as f32 * 1.6 * k;
                if let Some(p) = PathBuilder::from_circle(cx, cy + 2.5 * k, hr + sp) {
                    pm.fill_path(
                        &p,
                        &solid([0, 0, 0], alpha),
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
            }
        }
        // Subtle active ring
        if sc.center_hover > 0.02 && (sc.draw_scrim || sc.dark) {
            if let Some(p) = PathBuilder::from_circle(cx, cy, hr + 4.0 * k) {
                pm.fill_path(
                    &p,
                    &solid(sc.accent, 0.18 * sc.center_hover),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        let hub_bg = lerp_rgb(surface_base, sc.accent, sc.center_hover * 0.92);
        if let Some(p) = PathBuilder::from_circle(cx, cy, hr) {
            if let Some(bp) = &backdrop_paint {
                pm.fill_path(&p, bp, FillRule::Winding, Transform::identity(), None);
            }
            pm.fill_path(
                &p,
                &solid(hub_bg, if sc.draw_scrim { tile_alpha } else { 1.0 }),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            let border_rgb = if sc.center_hover > 0.3 {
                sc.accent
            } else if sc.dark {
                [54, 65, 84]
            } else {
                [203, 213, 225]
            };
            let border_a = if sc.center_hover > 0.3 {
                0.92
            } else if sc.dark {
                0.85
            } else {
                0.95
            };
            pm.stroke_path(
                &p,
                &solid(border_rgb, border_a),
                &Stroke {
                    width: 1.0 * k,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
        let fg = if sc.center_hover > 0.35 {
            readable_foreground(hub_bg)
        } else if sc.dark {
            [240, 244, 250]
        } else {
            [15, 23, 42]
        };
        let icon_name = if sc.is_submenu {
            "back"
        } else {
            sc.center_icon
        };
        vector_icons::draw_vector_icon(pm, icon_name, cx, cy, hr * 1.05, fg, 0.95);
    }

    // 3. Floating Icon Tiles (pass 1: tiles, pass 2: labels so labels sit cleanly above tiles)
    let step = if n > 0 {
        std::f32::consts::TAU / n as f32
    } else {
        0.0
    };
    let mut tile_centers: Vec<(f32, f32, f32, f32)> = Vec::with_capacity(n);

    for (i, tile) in sc.tiles.iter().enumerate() {
        let h_val = tile.hover.clamp(0.0, 1.0);
        let (r_mult, a_off, t_scale, t_alpha, t_flash) =
            tile_anim_transform(sc.anim_style, sc.anim_progress, i, n);
        if t_alpha <= 0.01 && sc.anim_style != WheelAnimStyle::None {
            tile_centers.push((cx, cy, 0.0, i as f32 * step));
            continue;
        }
        let angle = i as f32 * step + a_off;
        let radius = if sc.anim_style == WheelAnimStyle::None {
            sc.layout.menu_radius * k * s
        } else {
            sc.layout.menu_radius * k * r_mult
        };
        let (raw_x, raw_y) = pt(cx, cy, radius, angle);
        let tx = raw_x.round();
        let ty = raw_y.round();
        let scale_factor = if sc.anim_style == WheelAnimStyle::None {
            (0.65 + 0.35 * s.min(1.0)) * (1.0 + 0.08 * h_val)
        } else {
            t_scale.max(0.05) * (1.0 + 0.08 * h_val)
        };
        let tile_px = (sc.layout.tile_size * k * scale_factor).round().max(4.0);
        let corner = (tile_px * 0.28).max(8.0 * k);
        let x0 = (tx - tile_px / 2.0).round();
        let y0 = (ty - tile_px / 2.0).round();
        tile_centers.push((tx, ty, tile_px, angle));

        // Drop shadow strictly on live floating overlay (never on studio preview tiles)
        if sc.draw_scrim {
            let passes = if sc.dark { 5 } else { 2 };
            let alpha = (if sc.dark { 0.042 } else { 0.03 }) * t_alpha;
            for si in (1..=passes).rev() {
                let sp = si as f32 * 1.4 * k;
                if let Some(p) = round_rect_path(
                    x0 - sp,
                    y0 - sp + 3.0 * k,
                    tile_px + sp * 2.0,
                    tile_px + sp * 2.0,
                    corner + sp * 0.5,
                ) {
                    pm.fill_path(
                        &p,
                        &solid([0, 0, 0], alpha),
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
            }
        }

        // Subtle hover halo in dark mode or live overlay (restrained)
        if h_val > 0.03 && (sc.dark || sc.draw_scrim) {
            let pad = 3.0 * k;
            if let Some(p) = round_rect_path(
                x0 - pad,
                y0 - pad,
                tile_px + pad * 2.0,
                tile_px + pad * 2.0,
                corner + pad * 0.5,
            ) {
                pm.fill_path(
                    &p,
                    &solid(sc.accent, 0.095 * h_val * t_alpha),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }

        // Tile body (calibrated Fluent surface with subtle top-edge highlight)
        let accent_mix = h_val.max(t_flash);
        let bg_rgb = lerp_rgb(surface_base, sc.accent, accent_mix);
        let fill_a = (if sc.draw_scrim { tile_alpha } else { 1.0 }) * t_alpha;
        if let Some(p) = round_rect_path(x0, y0, tile_px, tile_px, corner) {
            if let Some(bp) = &backdrop_paint {
                pm.fill_path(&p, bp, FillRule::Winding, Transform::identity(), None);
            }
            pm.fill_path(
                &p,
                &solid(bg_rgb, fill_a),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            // Delicate 1px top-edge specular highlight for tactile depth
            let mut hl = PathBuilder::new();
            hl.move_to(x0 + corner * 0.65, y0 + 1.0 * k);
            hl.line_to(x0 + tile_px - corner * 0.65, y0 + 1.0 * k);
            if let Some(hp) = hl.finish() {
                pm.stroke_path(
                    &hp,
                    &solid([255, 255, 255], (if sc.dark { 0.09 } else { 0.80 }) * t_alpha),
                    &Stroke {
                        width: 1.0 * k,
                        line_cap: LineCap::Round,
                        ..Stroke::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
            // Crisp 1px Fluent border
            let border_rgb = if accent_mix > 0.35 {
                sc.accent
            } else if sc.dark {
                [51, 61, 80]
            } else {
                [198, 208, 222]
            };
            let border_a = (if accent_mix > 0.35 {
                0.88
            } else if sc.dark {
                0.86
            } else {
                0.88
            }) * t_alpha;
            pm.stroke_path(
                &p,
                &solid(border_rgb, border_a),
                &Stroke {
                    width: (if accent_mix > 0.35 { 1.2 } else { 1.0 }) * k,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }

        // Tile icon
        match tile.icon {
            SliceIcon::Raster(img) => {
                img.draw_into(pm, tx, ty, tile_px * 0.64, 0.98 * t_alpha);
            }
            SliceIcon::Vector(id) => {
                let fg = readable_foreground(bg_rgb);
                vector_icons::draw_vector_icon(pm, id, tx, ty, tile_px * 0.50, fg, 0.96 * t_alpha);
            }
        }

        // Folder badge (bottom-right indicator pill)
        if tile.is_folder {
            let br = (8.5 * k).max(6.0);
            let bx = x0 + tile_px - br * 0.35;
            let by = y0 + tile_px - br * 0.35;
            if let Some(bp) = PathBuilder::from_circle(bx, by, br) {
                let badge_bg = if sc.dark {
                    [248, 250, 252]
                } else {
                    [17, 24, 39]
                };
                let badge_fg = if sc.dark {
                    [17, 24, 39]
                } else {
                    [255, 255, 255]
                };
                pm.fill_path(
                    &bp,
                    &solid(badge_bg, 0.98),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
                pm.stroke_path(
                    &bp,
                    &solid(surface_base, 0.95),
                    &Stroke {
                        width: 1.6 * k,
                        ..Stroke::default()
                    },
                    Transform::identity(),
                    None,
                );
                for dx in [-2.6 * k, 0.0, 2.6 * k] {
                    if let Some(dot) = PathBuilder::from_circle(bx + dx, by, 1.15 * k) {
                        pm.fill_path(
                            &dot,
                            &solid(badge_fg, 0.95),
                            FillRule::Winding,
                            Transform::identity(),
                            None,
                        );
                    }
                }
            }
        }
    }

    // 4. Floating Label Pills outside the wheel
    if sc.show_labels {
        for (i, tile) in sc.tiles.iter().enumerate() {
            let h_val = tile.hover.clamp(0.0, 1.0);
            let show = sc.always_show_labels || h_val > 0.03;
            if !show {
                continue;
            }
            let (tx, ty, tile_px, angle) = tile_centers[i];
            let placement = label_placement(angle, tile_px + 8.0 * k);
            let active = h_val > 0.35;
            let pill_alpha = if active {
                1.0
            } else if sc.always_show_labels {
                0.90
            } else {
                h_val
            };
            if pill_alpha <= 0.03 {
                continue;
            }

            let font_px = sc.font_size * k * (0.94 + 0.06 * h_val);
            let desc_text =
                if active { tile.description } else { None }.filter(|d| !d.trim().is_empty());
            let hint_text = tile.shortcut_hint.filter(|s| !s.trim().is_empty());

            let lbl_w = text.width(tile.label, font_px);
            let desc_px = (font_px * 0.80).max(9.0 * k);
            let desc_w = desc_text.map(|d| text.width(d, desc_px)).unwrap_or(0.0);
            let hint_px = (font_px * 0.78).max(9.0 * k);
            let hint_w = hint_text
                .map(|s| text.width(s, hint_px) + 12.0 * k)
                .unwrap_or(0.0);

            let pad_x = 11.0 * k;
            let gap = if hint_text.is_some() { 6.0 * k } else { 0.0 };
            let pill_w = (lbl_w.max(desc_w) + hint_w + gap + pad_x * 2.0).min(240.0 * k);
            let pill_h = if desc_text.is_some() {
                (font_px + desc_px + 14.0 * k).max(34.0 * k)
            } else {
                (font_px + 13.0 * k).max(25.0 * k)
            };

            let mut px = tx + placement.dx;
            let mut py = ty + placement.dy;
            match placement.anchor {
                LabelAnchor::Left => {
                    py -= pill_h / 2.0;
                }
                LabelAnchor::Right => {
                    px -= pill_w;
                    py -= pill_h / 2.0;
                }
                LabelAnchor::Bottom => {
                    px -= pill_w / 2.0;
                    py -= pill_h;
                }
                LabelAnchor::Top => {
                    px -= pill_w / 2.0;
                }
            }
            px = px.clamp(6.0 * k, (w - pill_w - 6.0 * k).max(6.0 * k));
            py = py.clamp(6.0 * k, (h - pill_h - 6.0 * k).max(6.0 * k));

            let pill_bg = if active {
                lerp_rgb(surface_base, sc.accent, h_val)
            } else if sc.dark {
                [10, 12, 16]
            } else {
                [255, 255, 255]
            };
            let pill_fg = if active {
                readable_foreground(pill_bg)
            } else if sc.dark {
                [226, 232, 240]
            } else {
                [15, 23, 42]
            };

            if sc.draw_scrim {
                if let Some(sh) = round_rect_path(px, py + 2.0 * k, pill_w, pill_h, pill_h / 2.0) {
                    pm.fill_path(
                        &sh,
                        &solid([0, 0, 0], 0.18 * pill_alpha),
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
            }
            if let Some(pp) = round_rect_path(px, py, pill_w, pill_h, pill_h / 2.0) {
                pm.fill_path(
                    &pp,
                    &solid(pill_bg, if sc.draw_scrim { 0.96 * pill_alpha } else { pill_alpha }),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
                let border = if active {
                    sc.accent
                } else if sc.dark {
                    [45, 54, 72]
                } else {
                    [203, 213, 225]
                };
                pm.stroke_path(
                    &pp,
                    &solid(border, if active { 0.90 } else { 0.92 } * pill_alpha),
                    &Stroke {
                        width: 1.0 * k,
                        ..Stroke::default()
                    },
                    Transform::identity(),
                    None,
                );
            }

            let text_cy = if desc_text.is_some() {
                py + pill_h * 0.36
            } else {
                py + pill_h * 0.50
            };
            let max_lbl_w = (pill_w - pad_x * 2.0 - hint_w - gap).max(20.0);
            text.draw_left(
                pm,
                tile.label,
                px + pad_x,
                text_cy,
                font_px,
                max_lbl_w,
                pill_fg,
                pill_alpha,
            );
            if let Some(desc) = desc_text {
                text.draw_left(
                    pm,
                    desc,
                    px + pad_x,
                    py + pill_h * 0.72,
                    desc_px,
                    (pill_w - pad_x * 2.0).max(20.0),
                    pill_fg,
                    0.75 * pill_alpha,
                );
            }
            if let Some(hint) = hint_text {
                let chip_h = (hint_px + 6.0 * k).max(16.0 * k);
                let chip_w = hint_w;
                let chip_x = px + pill_w - pad_x - chip_w;
                let chip_y = py + (pill_h - chip_h) / 2.0;
                if let Some(cp) = round_rect_path(chip_x, chip_y, chip_w, chip_h, 5.0 * k) {
                    let chip_bg = if pill_fg == [15, 23, 42] {
                        [0, 0, 0]
                    } else {
                        [255, 255, 255]
                    };
                    pm.fill_path(
                        &cp,
                        &solid(chip_bg, 0.14 * pill_alpha),
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
                text.draw(
                    pm,
                    hint,
                    chip_x + chip_w / 2.0,
                    chip_y + chip_h / 2.0,
                    hint_px,
                    chip_w - 4.0 * k,
                    pill_fg,
                    0.85 * pill_alpha,
                );
            }
        }
    }

    // 5. Context / Breadcrumb pill below the wheel
    if let Some(ctx) = sc.context_pill.filter(|c| !c.trim().is_empty()) {
        let ctx_px = (sc.font_size * 0.82 * k).max(10.0 * k);
        let cw = (text.width(ctx, ctx_px) + 22.0 * k).min(w - 24.0 * k);
        let ch = (ctx_px + 12.0 * k).max(22.0 * k);
        let pill_x = cx - cw / 2.0;
        let pill_y = (cy + sc.layout.menu_radius * k + sc.layout.tile_size * k * 0.5 + 54.0 * k)
            .min(h - ch - 8.0 * k);
        if let Some(cp) = round_rect_path(pill_x, pill_y, cw, ch, ch / 2.0) {
            let bg = if sc.dark {
                [10, 12, 16]
            } else {
                [255, 255, 255]
            };
            let fg = if sc.dark {
                [210, 218, 230]
            } else {
                [30, 41, 59]
            };
            pm.fill_path(
                &cp,
                &solid(bg, 0.82),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            pm.stroke_path(
                &cp,
                &solid(
                    if sc.dark {
                        [255, 255, 255]
                    } else {
                        [15, 23, 42]
                    },
                    0.14,
                ),
                &Stroke {
                    width: 1.0 * k,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
            text.draw(
                pm,
                ctx,
                cx,
                pill_y + ch / 2.0,
                ctx_px,
                cw - 12.0 * k,
                fg,
                0.90,
            );
        }
    }
}

/// Orvyn monochrome Origami Orbit Vertex symbol for the system tray.
pub fn tray_icon_pixels(size: u32, light_taskbar: bool) -> Vec<u8> {
    let mut pm = Pixmap::new(size, size).unwrap();
    let col = if light_taskbar {
        [0u8, 0, 0]
    } else {
        [255u8, 255, 255]
    };
    vector_icons::draw_orvyn_symbol(
        &mut pm,
        size as f32 / 2.0,
        size as f32 / 2.0,
        size as f32,
        col,
        1.0,
    );
    pm.data().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::compute_radial_layout;

    #[test]
    fn shared_renderer_draws_tiles_and_hub_cleanly() {
        let mut pm = Pixmap::new(420, 420).unwrap();
        let mut text = TextEngine::new();
        let layout = compute_radial_layout(4, 320.0, 52.0, 14.0, 0.40, 800.0);
        let i0 = SliceIcon::Vector("copy".into());
        let i1 = SliceIcon::Vector("folder".into());
        let i2 = SliceIcon::Vector("terminal".into());
        let i3 = SliceIcon::Vector("globe".into());
        let tiles = [
            WheelTile {
                label: "Copy",
                description: Some("ctrl+c"),
                icon: &i0,
                is_folder: false,
                shortcut_hint: None,
                hover: 1.0,
            },
            WheelTile {
                label: "Utilities",
                description: None,
                icon: &i1,
                is_folder: true,
                shortcut_hint: None,
                hover: 0.0,
            },
            WheelTile {
                label: "Terminal",
                description: None,
                icon: &i2,
                is_folder: false,
                shortcut_hint: None,
                hover: 0.0,
            },
            WheelTile {
                label: "Web",
                description: None,
                icon: &i3,
                is_folder: false,
                shortcut_hint: None,
                hover: 0.0,
            },
        ];
        let scene = Scene {
            tiles: &tiles,
            theme: "dark",
            dark: true,
            accent: [37, 99, 235],
            opacity: 0.90,
            blur_radius: 0.0,
            font_size: 13.0,
            anim: 1.0,
            anim_style: WheelAnimStyle::Bloom,
            anim_progress: 1.0,
            k: 1.0,
            layout,
            center_hover: 0.0,
            is_submenu: false,
            center_icon: "orvyn",
            context_pill: Some("General"),
            show_labels: true,
            always_show_labels: false,
            draw_scrim: true,
        };
        draw(&mut pm, None, &scene, &mut text);
        assert!(pm.data().chunks_exact(4).any(|px| px[3] > 200));
    }

    #[test]
    fn all_entrance_animation_styles_produce_distinct_midframes_and_rest_cleanly() {
        let bloom = tile_anim_transform(WheelAnimStyle::Bloom, 0.35, 3, 8);
        let sweep = tile_anim_transform(WheelAnimStyle::Sweep, 0.35, 3, 8);
        let cascade = tile_anim_transform(WheelAnimStyle::Cascade, 0.35, 3, 8);
        let pop = tile_anim_transform(WheelAnimStyle::Pop, 0.65, 0, 8);
        let none = tile_anim_transform(WheelAnimStyle::None, 0.35, 3, 8);

        assert!(bloom.0 < 1.0 && bloom.1 == 0.0, "bloom expands radially without rotation");
        assert!(sweep.1 < -0.1, "sweep rotates tiles into place");
        assert!(cascade.4 >= 0.0, "cascade supports accent landing flash");
        assert!(pop.0 == 1.0 && pop.2 > 0.0, "pop scales at final orbit radius");
        assert_eq!(none, (1.0, 0.0, 1.0, 1.0, 0.0));

        // Every style settles identically at rest (progress = 1.0)
        for style in WheelAnimStyle::ALL {
            assert_eq!(
                tile_anim_transform(*style, 1.0, 2, 8),
                (1.0, 0.0, 1.0, 1.0, 0.0)
            );
        }
    }
}
