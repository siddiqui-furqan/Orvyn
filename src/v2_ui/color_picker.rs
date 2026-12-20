use super::pages_workspaces::ACCENT_PRESETS;
use super::state::{HitId, V2State};
use crate::config;
use crate::render::{round_rect_path, solid};
use crate::ui_design::{
    draw_button_v2, draw_floating_sheet, draw_soft_shadow, ButtonVariant, ControlState,
    ThemeTokens, TypeScale,
};
use crate::ui_theme::FRect;
use tiny_skia::{FillRule, Pixmap, Stroke, Transform};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorPickerTarget {
    GlobalAccent,
    WorkspaceAccent(usize),
}

#[derive(Clone, Copy, Debug)]
pub struct ColorPickerState {
    pub target: ColorPickerTarget,
    pub initial_rgb: [u8; 3],
    pub hue: f32, // 0.0..=360.0
    pub sat: f32, // 0.0..=1.0
    pub val: f32, // 0.0..=1.0
    pub sv_rect: FRect,
    pub hue_rect: FRect,
    pub dragging_sv: bool,
    pub dragging_hue: bool,
}

impl ColorPickerState {
    pub fn new(target: ColorPickerTarget, initial_rgb: [u8; 3]) -> Self {
        let (h, s, v) = rgb_to_hsv(initial_rgb);
        Self {
            target,
            initial_rgb,
            hue: h,
            sat: s,
            val: v,
            sv_rect: FRect::new(0.0, 0.0, 1.0, 1.0),
            hue_rect: FRect::new(0.0, 0.0, 1.0, 1.0),
            dragging_sv: false,
            dragging_hue: false,
        }
    }

    pub fn current_rgb(&self) -> [u8; 3] {
        hsv_to_rgb(self.hue, self.sat, self.val)
    }

    pub fn current_hex(&self) -> String {
        let [r, g, b] = self.current_rgb();
        format!("#{r:02X}{g:02X}{b:02X}")
    }

    pub fn set_rgb(&mut self, rgb: [u8; 3]) {
        let (h, s, v) = rgb_to_hsv(rgb);
        self.hue = h;
        self.sat = s;
        self.val = v;
    }

    pub fn update_sv(&mut self, px: f32, py: f32) {
        let s = ((px - self.sv_rect.x) / self.sv_rect.w.max(1.0)).clamp(0.0, 1.0);
        let v = (1.0 - (py - self.sv_rect.y) / self.sv_rect.h.max(1.0)).clamp(0.0, 1.0);
        self.sat = s;
        self.val = v;
    }

    pub fn update_hue(&mut self, px: f32) {
        let h = ((px - self.hue_rect.x) / self.hue_rect.w.max(1.0)).clamp(0.0, 1.0) * 360.0;
        self.hue = h.clamp(0.0, 359.99);
    }
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(360.0);
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    [
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

pub fn rgb_to_hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let hue = if delta < 1e-5 {
        0.0
    } else if (max - r).abs() < 1e-5 {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() < 1e-5 {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    let sat = if max < 1e-5 { 0.0 } else { delta / max };
    (hue, sat, max)
}

pub fn render_color_picker_modal(
    pm: &mut Pixmap,
    st: &mut V2State,
    k: f32,
    tok: &ThemeTokens,
) {
    let Some(mut cp) = st.color_picker else {
        return;
    };

    // Full modal isolation: underlying page controls cannot be clicked or hovered.
    st.hit_boxes.clear();
    st.focus_order.clear();
    st.edit_rects.clear();

    let w = pm.width() as f32;
    let h = pm.height() as f32;
    if let Some(scrim) = round_rect_path(0.0, 0.0, w, h, 0.0) {
        pm.fill_path(
            &scrim,
            &solid([0, 0, 0], if tok.dark { 0.62 } else { 0.36 }),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }

    let mw = (380.0 * k).min(w - 40.0 * k);
    let mh = (430.0 * k).min(h - 40.0 * k);
    let mx = (w - mw) * 0.5;
    let my = (h - mh) * 0.5;
    let mr = FRect::new(mx, my, mw, mh);

    draw_soft_shadow(pm, mr, 16.0 * k, k, tok.dark);
    draw_floating_sheet(
        pm,
        mr,
        16.0 * k,
        if tok.dark { 0.98 } else { 0.99 },
        true,
        k,
        tok,
    );

    let ts = TypeScale::scaled(k);
    let pad = 22.0 * k;
    let inner_w = mw - pad * 2.0;

    let title = match cp.target {
        ColorPickerTarget::GlobalAccent => "Accent Color",
        ColorPickerTarget::WorkspaceAccent(_) => "Workspace Color",
    };
    st.text.draw_heading_left(
        pm,
        title,
        mx + pad,
        my + 26.0 * k,
        ts.section_title,
        inner_w,
        tok.text_primary,
        0.98,
    );

    // 1. Saturation/Value 2D gradient square
    let sv_x = mx + pad;
    let sv_y = my + 52.0 * k;
    let sv_w = inner_w;
    let sv_h = 186.0 * k;
    cp.sv_rect = FRect::new(sv_x, sv_y, sv_w, sv_h);

    let pm_w = pm.width() as usize;
    let pm_h = pm.height() as usize;
    let data = pm.data_mut();
    let x0 = (sv_x.max(0.0).round() as usize).min(pm_w);
    let y0 = (sv_y.max(0.0).round() as usize).min(pm_h);
    let x1 = ((sv_x + sv_w).round() as usize).min(pm_w);
    let y1 = ((sv_y + sv_h).round() as usize).min(pm_h);
    let rw = (x1.saturating_sub(x0)).max(1) as f32;
    let rh = (y1.saturating_sub(y0)).max(1) as f32;

    for py in y0..y1 {
        let v = 1.0 - (py - y0) as f32 / rh;
        let row_off = py * pm_w * 4;
        for px in x0..x1 {
            let s = (px - x0) as f32 / rw;
            let [r, g, b] = hsv_to_rgb(cp.hue, s, v);
            let idx = row_off + px * 4;
            data[idx] = r;
            data[idx + 1] = g;
            data[idx + 2] = b;
            data[idx + 3] = 255;
        }
    }

    if let Some(border) = round_rect_path(sv_x, sv_y, sv_w, sv_h, 4.0 * k) {
        pm.stroke_path(
            &border,
            &solid(tok.border_strong, 0.72),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }

    // Draggable SV crosshair
    let cx = sv_x + cp.sat * sv_w;
    let cy = sv_y + (1.0 - cp.val) * sv_h;
    if let Some(outer) = round_rect_path(cx - 8.0 * k, cy - 8.0 * k, 16.0 * k, 16.0 * k, 8.0 * k) {
        pm.stroke_path(
            &outer,
            &solid([0, 0, 0], 0.55),
            &Stroke {
                width: 3.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &outer,
            &solid([255, 255, 255], 0.98),
            &Stroke {
                width: 1.8 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    st.register_hit(cp.sv_rect, HitId::ColorPickerSv, false);

    // 2. Rainbow Hue Slider Bar
    let hue_x = mx + pad;
    let hue_y = sv_y + sv_h + 16.0 * k;
    let hue_w = inner_w;
    let hue_h = 18.0 * k;
    cp.hue_rect = FRect::new(hue_x, hue_y, hue_w, hue_h);

    let hx0 = (hue_x.max(0.0).round() as usize).min(pm_w);
    let hy0 = (hue_y.max(0.0).round() as usize).min(pm_h);
    let hx1 = ((hue_x + hue_w).round() as usize).min(pm_w);
    let hy1 = ((hue_y + hue_h).round() as usize).min(pm_h);
    let hw = (hx1.saturating_sub(hx0)).max(1) as f32;
    let data = pm.data_mut();
    for py in hy0..hy1 {
        let row_off = py * pm_w * 4;
        for px in hx0..hx1 {
            let h_deg = ((px - hx0) as f32 / hw) * 360.0;
            let [r, g, b] = hsv_to_rgb(h_deg, 1.0, 1.0);
            let idx = row_off + px * 4;
            data[idx] = r;
            data[idx + 1] = g;
            data[idx + 2] = b;
            data[idx + 3] = 255;
        }
    }
    if let Some(hb) = round_rect_path(hue_x, hue_y, hue_w, hue_h, 4.0 * k) {
        pm.stroke_path(
            &hb,
            &solid(tok.border_strong, 0.7),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    let hkx = hue_x + (cp.hue / 360.0) * hue_w;
    if let Some(knob) = round_rect_path(hkx - 5.0 * k, hue_y - 3.0 * k, 10.0 * k, hue_h + 6.0 * k, 4.0 * k) {
        pm.fill_path(&knob, &solid([255, 255, 255], 0.96), FillRule::Winding, Transform::identity(), None);
        pm.stroke_path(
            &knob,
            &solid([0, 0, 0], 0.45),
            &Stroke {
                width: 1.2 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    st.register_hit(FRect::new(hue_x, hue_y - 4.0 * k, hue_w, hue_h + 8.0 * k), HitId::ColorPickerHue, false);

    // 3. Before / New swatch comparison + Hex + RGB readout
    let info_y = hue_y + hue_h + 18.0 * k;
    let cur_rgb = cp.current_rgb();
    let hex_str = cp.current_hex();
    let sw_w = 40.0 * k;
    let sw_h = 34.0 * k;
    if let Some(old_p) = round_rect_path(mx + pad, info_y, sw_w, sw_h, 8.0 * k) {
        pm.fill_path(&old_p, &solid(cp.initial_rgb, 1.0), FillRule::Winding, Transform::identity(), None);
    }
    if let Some(new_p) = round_rect_path(mx + pad + sw_w + 6.0 * k, info_y, sw_w, sw_h, 8.0 * k) {
        pm.fill_path(&new_p, &solid(cur_rgb, 1.0), FillRule::Winding, Transform::identity(), None);
        pm.stroke_path(
            &new_p,
            &solid(tok.border_strong, 0.8),
            &Stroke { width: 1.0 * k, ..Stroke::default() },
            Transform::identity(),
            None,
        );
    }
    let rx = mx + pad + sw_w * 2.0 + 18.0 * k;
    st.text.draw_mono_left(
        pm,
        &hex_str,
        rx,
        info_y + 11.0 * k,
        ts.body,
        inner_w - sw_w * 2.0 - 20.0 * k,
        tok.text_primary,
        0.98,
    );
    st.text.draw_mono_left(
        pm,
        &format!("RGB({}, {}, {})", cur_rgb[0], cur_rgb[1], cur_rgb[2]),
        rx,
        info_y + 28.0 * k,
        ts.meta,
        inner_w - sw_w * 2.0 - 20.0 * k,
        tok.text_muted,
        0.92,
    );

    // 4. Quick Presets
    let pre_y = info_y + sw_h + 16.0 * k;
    for (ai, (_, hex)) in ACCENT_PRESETS.iter().enumerate() {
        let rgb = config::parse_hex_rgb(hex).unwrap_or(tok.accent);
        let sr = FRect::new(mx + pad + ai as f32 * 34.0 * k, pre_y, 26.0 * k, 26.0 * k);
        let sel = cur_rgb == rgb;
        if let Some(p) = round_rect_path(sr.x, sr.y, sr.w, sr.h, 13.0 * k) {
            pm.fill_path(&p, &solid(rgb, 1.0), FillRule::Winding, Transform::identity(), None);
            if sel || st.is_hovered(HitId::ColorPickerPreset(ai)) {
                pm.stroke_path(
                    &p,
                    &solid(tok.text_primary, 0.92),
                    &Stroke { width: 2.0 * k, ..Stroke::default() },
                    Transform::identity(),
                    None,
                );
            }
        }
        st.register_hit(sr, HitId::ColorPickerPreset(ai), true);
    }

    // 5. Cancel / Apply footer
    let btn_y = my + mh - 50.0 * k;
    let cancel_r = FRect::new(mx + mw - pad - 188.0 * k, btn_y, 88.0 * k, 34.0 * k);
    let cancel_hov = st.is_hovered(HitId::ColorPickerCancel);
    draw_button_v2(
        pm,
        &mut st.text,
        cancel_r,
        "Cancel",
        None,
        ButtonVariant::Ghost,
        ControlState {
            hovered: cancel_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(cancel_r, HitId::ColorPickerCancel, true);

    let apply_r = FRect::new(mx + mw - pad - 92.0 * k, btn_y, 92.0 * k, 34.0 * k);
    let apply_hov = st.is_hovered(HitId::ColorPickerApply);
    draw_button_v2(
        pm,
        &mut st.text,
        apply_r,
        "Apply",
        Some("check"),
        ButtonVariant::Primary,
        ControlState {
            hovered: apply_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(apply_r, HitId::ColorPickerApply, true);

    st.color_picker = Some(cp);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_rgb_round_trip() {
        for rgb in [
            [56, 189, 248],
            [244, 63, 94],
            [16, 185, 129],
            [255, 255, 255],
            [0, 0, 0],
            [128, 128, 128],
        ] {
            let (h, s, v) = rgb_to_hsv(rgb);
            let back = hsv_to_rgb(h, s, v);
            for i in 0..3 {
                assert!((rgb[i] as i32 - back[i] as i32).abs() <= 1, "{rgb:?} -> {back:?}");
            }
        }
    }
}
