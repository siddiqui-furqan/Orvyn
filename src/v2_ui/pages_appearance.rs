use super::pages_workspaces::ACCENT_PRESETS;
use super::preview::draw_wheel_preview_animated;
use super::state::{DropdownId, HitId, SliderKind, V2State};
use crate::config::{self, AnimSpeed, WheelAnimStyle};
use crate::render::{round_rect_path, solid};
use crate::ui_design::{
    draw_button_v2, draw_dropdown_trigger, draw_glass_pill, draw_group_heading,
    draw_segmented_track, draw_slider_v2, draw_toggle_v2, ButtonVariant, ControlState, ThemeTokens,
    TypeScale,
};
use crate::ui_theme::{draw_color_swatch, FRect, UiPalette};
use tiny_skia::{FillRule, Pixmap, Stroke, Transform};

pub const WHEEL_STYLES: &[(&str, &str)] = &[
    ("Default", "dark"),
    ("Midnight", "midnight"),
    ("Crimson", "crimson"),
    ("Emerald", "emerald"),
    ("Amber", "amber"),
];

pub const FONT_FAMILIES: &[(&str, &str)] = &[
    ("General Sans", "General Sans"),
    ("Manrope", "Manrope"),
    ("Segoe UI Semibold", "seguisb.ttf"),
    ("Segoe UI Regular", "segoeui.ttf"),
    ("Arial", "arial.ttf"),
];

pub fn slider_fraction(cfg: &crate::config::ConfigV1, kind: SliderKind) -> f32 {
    let s = &cfg.settings;
    match kind {
        SliderKind::WheelSize => ((s.size - 240.0) / 360.0).clamp(0.0, 1.0),
        SliderKind::Opacity => ((s.opacity - 0.3) / 0.7).clamp(0.0, 1.0),
        SliderKind::BlurRadius => (s.blur_radius / 24.0).clamp(0.0, 1.0),
        SliderKind::InnerRatio => ((s.inner_ratio - 0.25) / 0.35).clamp(0.0, 1.0),
        SliderKind::IconSize => ((s.icon_size - 32.0) / 56.0).clamp(0.0, 1.0),
        SliderKind::TileSpacing => (s.tile_spacing / 36.0).clamp(0.0, 1.0),
        SliderKind::FontSize => ((s.font_size - 10.0) / 10.0).clamp(0.0, 1.0),
        SliderKind::AnimOpen => ((s.anim_open_ms as f32 - 60.0) / 340.0).clamp(0.0, 1.0),
        SliderKind::AnimClose => ((s.anim_close_ms as f32 - 40.0) / 260.0).clamp(0.0, 1.0),
        SliderKind::HoldMs => ((s.hold_ms as f32 - 80.0) / 420.0).clamp(0.0, 1.0),
        SliderKind::FlickPx => ((s.flick_px - 10.0) / 70.0).clamp(0.0, 1.0),
    }
}

pub fn apply_slider_fraction(cfg: &mut crate::config::ConfigV1, kind: SliderKind, frac: f32) {
    let f = frac.clamp(0.0, 1.0);
    let s = &mut cfg.settings;
    match kind {
        SliderKind::WheelSize => s.size = (240.0 + f * 360.0).round(),
        SliderKind::Opacity => s.opacity = ((0.3 + f * 0.7) * 100.0).round() / 100.0,
        SliderKind::BlurRadius => s.blur_radius = (f * 24.0).round(),
        SliderKind::InnerRatio => s.inner_ratio = ((0.25 + f * 0.35) * 100.0).round() / 100.0,
        SliderKind::IconSize => s.icon_size = (32.0 + f * 56.0).round(),
        SliderKind::TileSpacing => s.tile_spacing = (f * 36.0).round(),
        SliderKind::FontSize => s.font_size = (10.0 + f * 10.0).round(),
        SliderKind::AnimOpen => s.anim_open_ms = (60.0 + f * 340.0).round() as u64,
        SliderKind::AnimClose => s.anim_close_ms = (40.0 + f * 260.0).round() as u64,
        SliderKind::HoldMs => s.hold_ms = (80.0 + f * 420.0).round() as u64,
        SliderKind::FlickPx => s.flick_px = (10.0 + f * 70.0).round(),
    }
}

pub fn render_appearance(
    pm: &mut Pixmap,
    st: &mut V2State,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let ts = TypeScale::scaled(k);
    let gap = 28.0 * k;
    let two_col = w >= 820.0 * k;
    let left_w = if two_col { (w - gap) * 0.50 } else { w };
    let right_w = if two_col { w - gap - left_w } else { w };

    let mut cy = y + 4.0 * k;
    let pal = UiPalette::for_theme(tok.dark, tok.accent);

    st.text.draw_heading_left(
        pm,
        "Appearance",
        x,
        cy + 12.0 * k,
        ts.page_title,
        left_w,
        tok.text_primary,
        0.98,
    );
    st.text.draw_left(
        pm,
        "Customize theme, colors, wheel geometry, and motion.",
        x,
        cy + 38.0 * k,
        ts.supporting,
        left_w,
        tok.text_secondary,
        0.92,
    );
    cy += 52.0 * k;

    // 1. Theme & Accent
    cy = draw_group_heading(
        pm,
        &mut st.text,
        x,
        cy,
        left_w,
        "Theme & Accent",
        None,
        k,
        tok,
    );

    let raw_theme = st.cfg.settings.theme.as_str();
    let is_sys = raw_theme.eq_ignore_ascii_case("system");
    let is_light = raw_theme.eq_ignore_ascii_case("light");
    let is_dark_sel = !is_sys && !is_light;
    let tgap = 10.0 * k;
    let tw = (left_w - tgap * 2.0) / 3.0;
    let th = 50.0 * k;
    let d_r = FRect::new(x, cy, tw, th);
    let l_r = FRect::new(x + tw + tgap, cy, tw, th);
    let s_r = FRect::new(x + (tw + tgap) * 2.0, cy, tw, th);

    let sys_is_dark = !config::windows_apps_use_light_theme();
    for (idx, (tr, title, sub, swatch_bg, swatch_fg, sel)) in [
        (
            d_r,
            "Obsidian",
            "Dark",
            [9, 11, 16],
            [241, 245, 249],
            is_dark_sel,
        ),
        (
            l_r,
            "Alabaster",
            "Light",
            [246, 248, 252],
            [15, 23, 42],
            is_light,
        ),
        (
            s_r,
            "System",
            if sys_is_dark { "Dark now" } else { "Light now" },
            if sys_is_dark { [17, 24, 39] } else { [241, 245, 249] },
            if sys_is_dark { [56, 189, 248] } else { [37, 99, 235] },
            is_sys,
        ),
    ]
    .iter()
    .enumerate()
    {
        let id = HitId::AppTheme(idx);
        let hov = st.is_hovered(id);
        if let Some(p) = round_rect_path(tr.x, tr.y, tr.w, tr.h, 12.0 * k) {
            let bg = if *sel {
                crate::ui_design::mix_rgb(tok.surface_elevated, tok.accent, 0.16)
            } else if hov {
                tok.surface_hover
            } else {
                tok.surface
            };
            pm.fill_path(
                &p,
                &solid(bg, 0.94),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            pm.stroke_path(
                &p,
                &solid(
                    if *sel { tok.accent } else { tok.border_subtle },
                    if *sel { 0.90 } else { 0.65 },
                ),
                &Stroke {
                    width: (if *sel { 1.5 } else { 1.0 }) * k,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
        // Mini theme swatch box (vertically centered inside card)
        let sw_size = 32.0 * k;
        let sw_y = tr.y + (tr.h - sw_size) * 0.5;
        if let Some(sp) = round_rect_path(tr.x + 12.0 * k, sw_y, sw_size, sw_size, 8.0 * k) {
            pm.fill_path(
                &sp,
                &solid(*swatch_bg, 1.0),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            pm.stroke_path(
                &sp,
                &solid(tok.border_strong, 0.65),
                &Stroke {
                    width: 1.0 * k,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
        let dot_s = 10.0 * k;
        if let Some(dot) = round_rect_path(
            tr.x + 12.0 * k + (sw_size - dot_s) * 0.5,
            sw_y + (sw_size - dot_s) * 0.5,
            dot_s,
            dot_s,
            5.0 * k,
        ) {
            pm.fill_path(
                &dot,
                &solid(*swatch_fg, 0.92),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        st.text.draw_heading_left(
            pm,
            title,
            tr.x + 54.0 * k,
            tr.y + 21.0 * k,
            ts.body,
            tr.w - 64.0 * k,
            tok.text_primary,
            0.98,
        );
        st.text.draw_left(
            pm,
            sub,
            tr.x + 54.0 * k,
            tr.y + 40.0 * k,
            ts.meta,
            tr.w - 64.0 * k,
            tok.text_muted,
            0.90,
        );
        st.register_hit(*tr, id, true);
    }
    cy += th + 14.0 * k;

    // Wheel Surface Tint (inside recessed segmented track)
    st.text.draw_heading_left(
        pm,
        "Wheel Tint",
        x,
        cy + 16.0 * k,
        ts.body,
        110.0 * k,
        tok.text_primary,
        0.96,
    );
    let tint_track = FRect::new(x + 112.0 * k, cy, left_w - 112.0 * k, 32.0 * k);
    draw_segmented_track(pm, tint_track, 9.0 * k, k, tok);
    let pad = 3.0 * k;
    let sw = (tint_track.w - pad * 2.0 - 4.0 * k * (WHEEL_STYLES.len() - 1) as f32)
        / WHEEL_STYLES.len() as f32;
    for (si, (slbl, skey)) in WHEEL_STYLES.iter().enumerate() {
        let sr = FRect::new(
            tint_track.x + pad + si as f32 * (sw + 4.0 * k),
            tint_track.y + pad,
            sw,
            tint_track.h - pad * 2.0,
        );
        let id = HitId::AppWheelStyle(si);
        let sel = st.cfg.settings.theme.eq_ignore_ascii_case(skey);
        let hov = st.is_hovered(id);
        if sel || hov {
            draw_glass_pill(pm, sr, sel, hov, k, tok);
        }
        st.text.draw_heading(
            pm,
            slbl,
            sr.x + sr.w * 0.5,
            sr.y + sr.h * 0.5,
            ts.meta,
            sw - 6.0 * k,
            if sel {
                tok.text_primary
            } else {
                tok.text_secondary
            },
            0.96,
        );
        st.register_hit(sr, id, true);
    }
    cy += 40.0 * k;

    // Accent Swatches + Native Custom Color Picker
    st.text.draw_heading_left(
        pm,
        "Accent",
        x,
        cy + 16.0 * k,
        ts.body,
        110.0 * k,
        tok.text_primary,
        0.96,
    );
    let mut sx = x + 112.0 * k;
    for (ai, (_, hex)) in ACCENT_PRESETS.iter().enumerate() {
        let rgb = config::parse_hex_rgb(hex).unwrap_or(tok.accent);
        let sr = FRect::new(sx, cy + 3.0 * k, 26.0 * k, 26.0 * k);
        let id = HitId::AppAccentPreset(ai);
        let sel = st.cfg.settings.accent.eq_ignore_ascii_case(hex);
        draw_color_swatch(
            pm,
            sr.x + sr.w * 0.5,
            sr.y + sr.h * 0.5,
            sr.w * 0.5,
            rgb,
            sel,
            st.is_hovered(id),
            k,
            &pal,
        );
        st.register_hit(sr, id, true);
        sx += 32.0 * k;
    }
    let cur_rgb = config::parse_hex_rgb(&st.cfg.settings.accent).unwrap_or(tok.accent);
    let cur_hex = format!("#{:02X}{:02X}{:02X}", cur_rgb[0], cur_rgb[1], cur_rgb[2]);
    let custom_w = (left_w - (sx - x) - 6.0 * k).clamp(112.0 * k, 152.0 * k);
    let custom_r = FRect::new(x + left_w - custom_w, cy, custom_w, 32.0 * k);
    let custom_id = HitId::AppPickCustomColor;
    let custom_hov = st.is_hovered(custom_id);
    let custom_foc = st.is_focused(custom_id);
    if let Some(p) = round_rect_path(custom_r.x, custom_r.y, custom_r.w, custom_r.h, 8.0 * k) {
        let bg = if custom_hov {
            tok.surface_hover
        } else {
            tok.surface_elevated
        };
        pm.fill_path(&p, &solid(bg, 0.96), FillRule::Winding, Transform::identity(), None);
        pm.stroke_path(
            &p,
            &solid(
                if custom_foc { tok.accent } else { tok.border_subtle },
                if custom_foc { 0.92 } else { 0.72 },
            ),
            &Stroke {
                width: (if custom_foc { 1.5 } else { 1.0 }) * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    let chip_s = 14.0 * k;
    let chip_x = custom_r.x + 9.0 * k;
    let chip_y = custom_r.y + (custom_r.h - chip_s) * 0.5;
    if let Some(cp) = round_rect_path(chip_x, chip_y, chip_s, chip_s, 4.0 * k) {
        pm.fill_path(&cp, &solid(cur_rgb, 1.0), FillRule::Winding, Transform::identity(), None);
        pm.stroke_path(
            &cp,
            &solid([255, 255, 255], 0.25),
            &Stroke { width: 1.0 * k, ..Stroke::default() },
            Transform::identity(),
            None,
        );
    }
    st.text.draw_mono_left(
        pm,
        &cur_hex,
        chip_x + chip_s + 8.0 * k,
        custom_r.y + custom_r.h * 0.5,
        ts.meta,
        custom_r.w - (chip_s + 22.0 * k),
        tok.text_primary,
        0.96,
    );
    st.register_hit(custom_r, custom_id, true);
    st.tooltips.push((custom_r, "Pick custom accent color"));
    cy += 44.0 * k;

    // 2. Wheel Geometry & Clarity
    cy = draw_group_heading(
        pm,
        &mut st.text,
        x,
        cy,
        left_w,
        "Geometry & Clarity",
        None,
        k,
        tok,
    );

    let sliders = [
        (
            SliderKind::WheelSize,
            "Wheel Diameter",
            format!("{} px", st.cfg.settings.size as i32),
        ),
        (
            SliderKind::IconSize,
            "Tile Size",
            format!("{} px", st.cfg.settings.icon_size as i32),
        ),
        (
            SliderKind::TileSpacing,
            "Tile Spacing",
            format!("{} px", st.cfg.settings.tile_spacing as i32),
        ),
        (
            SliderKind::InnerRatio,
            "Center Hub Ratio",
            format!("{}%", (st.cfg.settings.inner_ratio * 100.0).round() as i32),
        ),
        (
            SliderKind::Opacity,
            "Surface Opacity",
            format!("{}%", (st.cfg.settings.opacity * 100.0).round() as i32),
        ),
        (
            SliderKind::BlurRadius,
            "Backdrop Blur",
            format!("{} px", st.cfg.settings.blur_radius as i32),
        ),
        (
            SliderKind::FontSize,
            "Label Size",
            format!("{} px", st.cfg.settings.font_size as i32),
        ),
    ];
    for (sk, label, val) in sliders {
        st.text.draw_left(
            pm,
            label,
            x,
            cy + 9.0 * k,
            ts.body,
            148.0 * k,
            tok.text_primary,
            0.96,
        );
        st.text.draw_mono_left(
            pm,
            &val,
            x + left_w - 54.0 * k,
            cy + 9.0 * k,
            ts.supporting,
            54.0 * k,
            tok.text_secondary,
            0.94,
        );
        let sr = FRect::new(x + 150.0 * k, cy, left_w - 214.0 * k, 18.0 * k);
        let id = HitId::Slider(sk);
        draw_slider_v2(
            pm,
            sr,
            slider_fraction(&st.cfg, sk),
            ControlState {
                hovered: st.is_hovered(id),
                pressed: st.active_slider.map(|(k2, _)| k2 == sk).unwrap_or(false),
                focused: st.is_focused(id),
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(sr, id, true);
        cy += 27.0 * k;
    }

    cy += 2.0 * k;
    // Font Family Dropdown
    st.text.draw_left(
        pm,
        "Wheel Font",
        x,
        cy + 16.0 * k,
        ts.body,
        148.0 * k,
        tok.text_primary,
        0.96,
    );
    let cur_font_lbl = FONT_FAMILIES
        .iter()
        .find(|(_, file)| file.eq_ignore_ascii_case(&st.cfg.settings.font_family))
        .map(|(lbl, _)| *lbl)
        .unwrap_or("Segoe UI Semibold");
    let dd_r = FRect::new(x + 150.0 * k, cy, left_w - 150.0 * k, 32.0 * k);
    let dd_id = HitId::AppDropdown(DropdownId::FontFamily);
    let dd_open = st.dropdown == Some(DropdownId::FontFamily);
    let dd_hov = st.is_hovered(dd_id);
    let dd_foc = st.is_focused(dd_id);
    draw_dropdown_trigger(
        pm,
        &mut st.text,
        dd_r,
        cur_font_lbl,
        dd_open,
        ControlState {
            hovered: dd_hov,
            focused: dd_foc,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(dd_r, dd_id, true);
    if dd_open {
        st.dropdown_anchor = Some(dd_r);
    }
    cy += 42.0 * k;

    // 3. Labels (compact 3-column row so the entire Motion section fits above the fold at 1440x900)
    cy = draw_group_heading(pm, &mut st.text, x, cy, left_w, "Labels", None, k, tok);

    let l_gap = 18.0 * k;
    let l_w = (left_w - l_gap * 2.0) / 3.0;
    for (li, (lbl, on, id)) in [
        ("Tile icons", st.cfg.settings.show_icons, HitId::AppToggleShowIcons),
        ("Hover labels", st.cfg.settings.show_labels, HitId::AppToggleShowLabels),
        ("Always on", st.cfg.settings.always_show_labels, HitId::AppToggleAlwaysLabels),
    ]
    .into_iter()
    .enumerate()
    {
        let lx = x + li as f32 * (l_w + l_gap);
        st.text.draw_left(pm, lbl, lx, cy + 11.0 * k, ts.supporting, l_w - 50.0 * k, tok.text_primary, 0.96);
        let tr = FRect::new(lx + l_w - 44.0 * k, cy, 44.0 * k, 22.0 * k);
        draw_toggle_v2(
            pm,
            tr,
            on,
            ControlState {
                hovered: st.is_hovered(id),
                focused: st.is_focused(id),
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(tr, id, true);
    }
    cy += 34.0 * k;

    // 4. Motion (card grid selector with clear descriptions, mini motion samples & Replay Preview)
    cy = draw_group_heading(pm, &mut st.text, x, cy, left_w, "Entrance Animation", None, k, tok);

    let s_pad = 3.0 * k;
    let card_gap = 8.0 * k;
    let cols = if left_w >= 460.0 * k { 3 } else { 2 };
    let card_w = (left_w - card_gap * (cols - 1) as f32) / cols as f32;
    let card_h = 56.0 * k;
    let styles = WheelAnimStyle::ALL;
    for (ai, style) in styles.iter().enumerate() {
        let col = ai % cols;
        let row = ai / cols;
        let cx = x + col as f32 * (card_w + card_gap);
        let ry = cy + row as f32 * (card_h + card_gap);
        let cr = FRect::new(cx, ry, card_w, card_h);
        let id = HitId::AppAnimStyle(ai);
        let sel = st.cfg.settings.wheel_animation == *style;
        let hov = st.is_hovered(id);
        if let Some(p) = round_rect_path(cr.x, cr.y, cr.w, cr.h, 10.0 * k) {
            let bg = if sel {
                crate::ui_design::mix_rgb(tok.surface_elevated, tok.accent, 0.16)
            } else if hov {
                tok.surface_hover
            } else {
                tok.surface
            };
            pm.fill_path(&p, &solid(bg, 0.94), FillRule::Winding, Transform::identity(), None);
            pm.stroke_path(
                &p,
                &solid(if sel { tok.accent } else { tok.border_subtle }, if sel { 0.92 } else { 0.65 }),
                &Stroke { width: (if sel { 1.5 } else { 1.0 }) * k, ..Stroke::default() },
                Transform::identity(),
                None,
            );
        }
        // Mini radial motion sample icon showing each animation's distinct path
        let mx = cr.x + 20.0 * k;
        let my = cr.y + 21.0 * k;
        let dot_col = if sel { tok.accent } else { tok.text_secondary };
        for di in 0..5 {
            let base_a = -std::f32::consts::FRAC_PI_2 + di as f32 * (std::f32::consts::TAU / 5.0);
            let (r_m, a_o, s_m, al, _) = crate::render::tile_anim_transform(*style, 0.45, di, 5);
            let rad = 9.0 * k * r_m.max(0.28);
            let dx = mx + rad * (base_a + a_o).cos();
            let dy = my + rad * (base_a + a_o).sin();
            let ds = (3.4 * k * s_m).max(1.6 * k);
            if let Some(dp) = round_rect_path(dx - ds * 0.5, dy - ds * 0.5, ds, ds, ds * 0.5) {
                pm.fill_path(&dp, &solid(dot_col, (0.35 + 0.65 * al).clamp(0.2, 0.98)), FillRule::Winding, Transform::identity(), None);
            }
        }
        st.text.draw_heading_left(
            pm,
            style.label(),
            cr.x + 36.0 * k,
            cr.y + 20.0 * k,
            ts.supporting,
            cr.w - 44.0 * k,
            if sel { tok.text_primary } else { tok.text_secondary },
            0.98,
        );
        st.text.draw_ellipsis_left(
            pm,
            0,
            style.description(),
            cr.x + 10.0 * k,
            cr.y + 42.0 * k,
            ts.meta,
            cr.w - 18.0 * k,
            tok.text_muted,
            0.90,
        );
        st.register_hit(cr, id, true);
    }
    let anim_rows = (styles.len() + cols - 1) / cols;
    cy += anim_rows as f32 * (card_h + card_gap) + 6.0 * k;

    // Speed segmented track + Replay Preview button
    st.text.draw_left(
        pm,
        "Speed",
        x,
        cy + 16.0 * k,
        ts.body,
        110.0 * k,
        tok.text_primary,
        0.96,
    );
    let replay_w = 118.0 * k;
    let speed_track_w = (left_w - 112.0 * k - replay_w - 10.0 * k).max(150.0 * k);
    let speed_track = FRect::new(x + 112.0 * k, cy, speed_track_w, 32.0 * k);
    draw_segmented_track(pm, speed_track, 9.0 * k, k, tok);
    let sp_w = (speed_track.w - s_pad * 2.0 - 4.0 * k * (AnimSpeed::ALL.len() - 1) as f32)
        / AnimSpeed::ALL.len() as f32;
    for (si, sp) in AnimSpeed::ALL.iter().enumerate() {
        let sr = FRect::new(
            speed_track.x + s_pad + si as f32 * (sp_w + 4.0 * k),
            speed_track.y + s_pad,
            sp_w,
            speed_track.h - s_pad * 2.0,
        );
        let id = HitId::AppAnimSpeed(si);
        let sel = st.cfg.settings.anim_speed == *sp;
        let hov = st.is_hovered(id);
        if sel || hov {
            draw_glass_pill(pm, sr, sel, hov, k, tok);
        }
        st.text.draw_heading(
            pm,
            sp.label(),
            sr.x + sr.w * 0.5,
            sr.y + sr.h * 0.5,
            ts.meta,
            sp_w - 6.0 * k,
            if sel { tok.text_primary } else { tok.text_secondary },
            0.96,
        );
        st.register_hit(sr, id, true);
    }
    let rep_r = FRect::new(x + left_w - replay_w, cy, replay_w, 32.0 * k);
    let rep_id = HitId::AppReplayPreview;
    let rep_hov = st.is_hovered(rep_id);
    let rep_foc = st.is_focused(rep_id);
    draw_button_v2(
        pm,
        &mut st.text,
        rep_r,
        "Replay Preview",
        None,
        ButtonVariant::SoftAccent,
        ControlState {
            hovered: rep_hov,
            focused: rep_foc,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(rep_r, rep_id, true);
    cy += 40.0 * k;

    // Side-by-side Open & Close Duration sliders (saves vertical space, keeps everything above the fold)
    let dur_gap = 20.0 * k;
    let dur_w = (left_w - dur_gap) * 0.5;
    for (di, (sk, label, val)) in [
        (
            SliderKind::AnimOpen,
            "Open Duration",
            format!("{} ms", st.cfg.settings.anim_open_ms),
        ),
        (
            SliderKind::AnimClose,
            "Close Duration",
            format!("{} ms", st.cfg.settings.anim_close_ms),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let dx = x + di as f32 * (dur_w + dur_gap);
        st.text.draw_left(pm, label, dx, cy + 8.0 * k, ts.supporting, dur_w - 58.0 * k, tok.text_secondary, 0.94);
        st.text.draw_mono_left(pm, &val, dx + dur_w - 50.0 * k, cy + 8.0 * k, ts.supporting, 50.0 * k, tok.text_primary, 0.94);
        let sr = FRect::new(dx, cy + 20.0 * k, dur_w, 18.0 * k);
        let id = HitId::Slider(sk);
        draw_slider_v2(
            pm,
            sr,
            slider_fraction(&st.cfg, sk),
            ControlState {
                hovered: st.is_hovered(id),
                pressed: st.active_slider.map(|(k2, _)| k2 == sk).unwrap_or(false),
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(sr, id, true);
    }
    cy += 44.0 * k;

    // Reduced motion toggle + Windows status note
    st.text.draw_left(pm, "Reduced motion", x, cy + 11.0 * k, ts.body, left_w - 64.0 * k, tok.text_primary, 0.96);
    let tr_rm = FRect::new(x + left_w - 44.0 * k, cy, 44.0 * k, 22.0 * k);
    let tr_rm_hit = FRect::new(tr_rm.x - 6.0 * k, tr_rm.y - 6.0 * k, tr_rm.w + 12.0 * k, tr_rm.h + 12.0 * k);
    draw_toggle_v2(
        pm,
        tr_rm,
        st.cfg.settings.reduced_motion,
        ControlState {
            hovered: st.is_hovered(HitId::AppToggleReducedMotion),
            focused: st.is_focused(HitId::AppToggleReducedMotion),
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(tr_rm_hit, HitId::AppToggleReducedMotion, true);
    cy += 28.0 * k;

    let os_allows = config::windows_allows_animations();
    if !os_allows {
        st.text.draw_left(
            pm,
            "Windows Animation effects are off. Motion is paused automatically.",
            x,
            cy + 2.0 * k,
            ts.meta,
            left_w,
            tok.warning,
            0.94,
        );
        cy += 20.0 * k;
    }

    // --- Right: Sticky Live Wheel Preview Stage ---
    let px = if two_col { x + left_w + gap } else { x };
    let view_h = (pm.height() as f32 - (y + st.scroll_y)).max(460.0 * k);
    let ph = if two_col {
        (view_h - 32.0 * k).clamp(420.0 * k, 560.0 * k)
    } else {
        360.0 * k
    };
    let py = if two_col {
        y + st.scroll_y.min((cy - y - ph).max(0.0))
    } else {
        cy + 16.0 * k
    };
    let pr = FRect::new(px, py, right_w, ph);
    let slices = st.active_ws().slices.clone();
    let icons = st.preview_icons.clone();
    let eff_style = st.cfg.effective_anim_style();
    let anim_progress = if let Some(start) = st.preview_anim_start {
        let open_ms = st.cfg.effective_open_ms();
        if eff_style == WheelAnimStyle::None || open_ms == 0 {
            1.0
        } else {
            let secs = (open_ms as f32 / 1000.0).max(0.001);
            (start.elapsed().as_secs_f32() / secs).clamp(0.0, 1.0)
        }
    } else {
        1.0
    };
    let footer = if eff_style == WheelAnimStyle::None && !config::windows_allows_animations() {
        "Motion paused by Windows Animation effects"
    } else if eff_style == WheelAnimStyle::None {
        "Animation disabled (instant open)"
    } else {
        "Live preview updates as you customize"
    };
    draw_wheel_preview_animated(
        pm,
        pr,
        &st.cfg,
        &slices,
        &icons,
        st.preview_hover,
        None,
        st.preview_center_hover,
        false,
        None,
        Some(footer),
        eff_style,
        anim_progress,
        k,
        tok,
        &mut st.text,
    );
    st.preview_rect = Some(pr);

    cy.max(py + ph) + 24.0 * k
}
