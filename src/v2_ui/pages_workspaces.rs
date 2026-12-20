use super::preview::draw_wheel_preview;
use super::state::{EditId, HitId, RecordTarget, V2State};
use crate::config;
use crate::icons;
use crate::render::{round_rect_path, solid};
use crate::ui_design::{
    draw_button_v2, draw_floating_sheet, draw_group_heading, draw_input_field, draw_keycap,
    draw_shortcut_pills, draw_status_badge, draw_tonal_row, mix_rgb, BadgeTone, ButtonVariant,
    ControlState, ThemeTokens, TypeScale,
};
use crate::ui_theme::{draw_color_swatch, FRect, UiPalette};
use crate::vector_icons;
use tiny_skia::{FillRule, Pixmap, Stroke, Transform};

pub const WS_ICONS: &[&str] = &[
    "home",
    "workspace",
    "code",
    "app",
    "star",
    "bolt",
    "globe",
    "terminal",
];
pub const ACCENT_PRESETS: &[(&str, &str)] = &[
    ("Azure", "#38BDF8"),
    ("Blue", "#2563EB"),
    ("Indigo", "#4F46E5"),
    ("Violet", "#7C3AED"),
    ("Emerald", "#10B981"),
    ("Amber", "#F59E0B"),
    ("Rose", "#F43F5E"),
];

pub fn render_workspaces(
    pm: &mut Pixmap,
    st: &mut V2State,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let ts = TypeScale::scaled(k);
    let gap = 24.0 * k;
    let workspaces = st.cfg.workspaces.clone();
    let active_idx = st.active_ws_index();
    let sel_idx = st.ws_selected.min(workspaces.len().saturating_sub(1));

    // Top Header Row
    st.text.draw_heading_left(
        pm,
        "Workspaces",
        x,
        y + 12.0 * k,
        ts.page_title,
        w - 180.0 * k,
        tok.text_primary,
        0.98,
    );
    st.text.draw_left(
        pm,
        "Separate wheel layouts, visual themes, and global shortcuts per context.",
        x,
        y + 38.0 * k,
        ts.supporting,
        w - 180.0 * k,
        tok.text_secondary,
        0.92,
    );

    let new_r = FRect::new(x + w - 160.0 * k, y + 6.0 * k, 160.0 * k, 36.0 * k);
    let new_hov = st.is_hovered(HitId::WsCreate);
    let new_foc = st.is_focused(HitId::WsCreate);
    draw_button_v2(
        pm,
        &mut st.text,
        new_r,
        "New Workspace",
        Some("plus"),
        ButtonVariant::Primary,
        ControlState {
            hovered: new_hov,
            focused: new_foc,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(new_r, HitId::WsCreate, true);

    let body_y = y + 64.0 * k;
    let two_col = w >= 860.0 * k;
    let master_w = if two_col {
        (w * 0.30).clamp(260.0 * k, 340.0 * k)
    } else {
        w
    };
    let detail_x = if two_col { x + master_w + gap } else { x };
    let detail_w = if two_col { w - master_w - gap } else { w };

    // --- Left Column: Master Workspace Switcher Sheet ---
    let row_h = 66.0 * k;
    let list_pad = 12.0 * k;
    let master_h = (workspaces.len() as f32 * row_h + list_pad * 2.0 + 30.0 * k).max(260.0 * k);
    let master_r = FRect::new(x, body_y, master_w, master_h);
    draw_floating_sheet(
        pm,
        master_r,
        16.0 * k,
        if tok.dark { 0.68 } else { 0.88 },
        false,
        k,
        tok,
    );

    st.text.draw_heading_left(
        pm,
        "Environments",
        x + 16.0 * k,
        body_y + 20.0 * k,
        ts.card_title,
        master_w - 32.0 * k,
        tok.text_secondary,
        0.95,
    );

    for (i, ws) in workspaces.iter().enumerate() {
        let ry = body_y + 38.0 * k + i as f32 * row_h;
        let wr = FRect::new(x + 8.0 * k, ry, master_w - 16.0 * k, row_h - 4.0 * k);
        let id = HitId::WsSelect(i);
        let is_sel = i == sel_idx;
        let is_act = i == active_idx;
        let hov = st.is_hovered(id);

        draw_tonal_row(pm, wr, hov, is_sel, i + 1 < workspaces.len(), k, tok);

        let ws_acc = ws
            .accent
            .as_deref()
            .and_then(config::parse_hex_rgb)
            .unwrap_or(tok.accent);

        if let Some(ib) = round_rect_path(
            wr.x + 10.0 * k,
            wr.y + (wr.h - 36.0 * k) * 0.5,
            36.0 * k,
            36.0 * k,
            10.0 * k,
        ) {
            pm.fill_path(
                &ib,
                &solid(mix_rgb(tok.surface, ws_acc, 0.22), 1.0),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        vector_icons::draw_vector_icon(
            pm,
            ws.icon.as_deref().unwrap_or("workspace"),
            wr.x + 28.0 * k,
            wr.y + wr.h * 0.5,
            17.0 * k,
            ws_acc,
            1.0,
        );

        let right_reserve = if is_act { 74.0 * k } else { 76.0 * k };
        st.text.draw_heading_left(
            pm,
            &ws.name,
            wr.x + 56.0 * k,
            wr.y + 21.0 * k,
            ts.body,
            wr.w - 60.0 * k - right_reserve,
            tok.text_primary,
            0.98,
        );
        let meta = if let Some(hk) = &ws.hotkey {
            format!("{} slices  •  {}", ws.slices.len(), hk)
        } else {
            format!("{} slices", ws.slices.len())
        };
        st.text.draw_left(
            pm,
            &meta,
            wr.x + 56.0 * k,
            wr.y + 42.0 * k,
            ts.meta,
            wr.w - 60.0 * k - right_reserve,
            tok.text_muted,
            0.90,
        );

        if is_act {
            draw_status_badge(
                pm,
                &mut st.text,
                wr.x + wr.w - 68.0 * k,
                wr.y + wr.h * 0.5,
                "Active",
                BadgeTone::Success,
                true,
                k,
                tok,
            );
        } else {
            let act_r = FRect::new(
                wr.x + wr.w - 72.0 * k,
                wr.y + (wr.h - 26.0 * k) * 0.5,
                64.0 * k,
                26.0 * k,
            );
            let act_id = HitId::WsActivate(i);
            let act_hov = st.is_hovered(act_id);
            draw_button_v2(
                pm,
                &mut st.text,
                act_r,
                "Activate",
                None,
                ButtonVariant::SoftAccent,
                ControlState {
                    hovered: act_hov,
                    ..ControlState::normal()
                },
                k,
                tok,
            );
            st.register_hit(act_r, act_id, false);
        }

        st.register_hit(wr, id, true);
    }

    // --- Right Column: Open Spatial Detail + Live Preview ---
    let detail_y = if two_col {
        body_y
    } else {
        body_y + master_h + 24.0 * k
    };

    if let Some(ws) = workspaces.get(sel_idx) {
        let pal = UiPalette::for_theme(tok.dark, tok.accent);
        let is_active = sel_idx == active_idx;

        // Split detail into Preview (top or right) and Controls
        let split_detail = detail_w >= 680.0 * k;
        let preview_w = if split_detail {
            (detail_w * 0.45).clamp(280.0 * k, 380.0 * k)
        } else {
            detail_w
        };
        let form_w = if split_detail {
            detail_w - preview_w - 22.0 * k
        } else {
            detail_w
        };

        // Preview Stage (floats openly on the right)
        let px = if split_detail {
            detail_x + form_w + 22.0 * k
        } else {
            detail_x
        };
        let py = detail_y;
        let ph = if split_detail { 420.0 * k } else { 320.0 * k };
        let pr = FRect::new(px, py, preview_w, ph);
        let ws_icons = icons::resolve_slice_icons(&ws.slices, None, st.cfg.settings.show_icons);
        let mut preview_cfg = st.cfg.clone();
        if let Some(acc) = &ws.accent {
            preview_cfg.settings.accent = acc.clone();
        }
        draw_wheel_preview(
            pm,
            pr,
            &preview_cfg,
            &ws.slices,
            &ws_icons,
            None,
            None,
            false,
            false,
            None,
            Some(if is_active {
                "Active workspace wheel"
            } else {
                "Selected workspace preview"
            }),
            k,
            tok,
            &mut st.text,
        );

        // Detail Form on open canvas
        let mut dy = if split_detail {
            detail_y
        } else {
            detail_y + ph + 20.0 * k
        };
        let dx = detail_x;

        let status_tag = if is_active {
            "Active workspace"
        } else {
            "Editing workspace"
        };
        dy = draw_group_heading(
            pm,
            &mut st.text,
            dx,
            dy,
            form_w,
            &ws.name,
            Some(status_tag),
            k,
            tok,
        );

        // Quick action row (Edit Slices / Activate)
        let edit_ws_r = FRect::new(dx, dy, 132.0 * k, 34.0 * k);
        let edit_id = HitId::WsEditSlices(sel_idx);
        let edit_hov = st.is_hovered(edit_id);
        draw_button_v2(
            pm,
            &mut st.text,
            edit_ws_r,
            "Edit Slices",
            Some("app"),
            ButtonVariant::Primary,
            ControlState {
                hovered: edit_hov,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(edit_ws_r, edit_id, true);

        if !is_active {
            let sw_r = FRect::new(dx + 142.0 * k, dy, 136.0 * k, 34.0 * k);
            let sw_id = HitId::WsActivate(sel_idx);
            let sw_hov = st.is_hovered(sw_id);
            draw_button_v2(
                pm,
                &mut st.text,
                sw_r,
                "Set as Active",
                Some("check"),
                ButtonVariant::SoftAccent,
                ControlState {
                    hovered: sw_hov,
                    ..ControlState::normal()
                },
                k,
                tok,
            );
            st.register_hit(sw_r, sw_id, true);
        }
        dy += 52.0 * k;

        // Name
        st.text.draw_heading_left(
            pm,
            "Workspace Name",
            dx,
            dy + 8.0 * k,
            ts.label,
            form_w,
            tok.text_secondary,
            0.95,
        );
        dy += 20.0 * k;
        let nr = FRect::new(dx, dy, form_w, 36.0 * k);
        draw_input_field(pm, nr, 10.0 * k, false, k, tok);
        st.edit_rects.push((EditId::WsName, nr));
        dy += 50.0 * k;

        // Icon
        st.text.draw_heading_left(
            pm,
            "Icon",
            dx,
            dy + 8.0 * k,
            ts.label,
            form_w,
            tok.text_secondary,
            0.95,
        );
        dy += 22.0 * k;
        for (ii, ic_name) in WS_ICONS.iter().enumerate() {
            let ir = FRect::new(dx + ii as f32 * 40.0 * k, dy, 34.0 * k, 34.0 * k);
            let id = HitId::WsIcon(ii);
            let sel = ws.icon.as_deref() == Some(*ic_name);
            let hov = st.is_hovered(id);
            if let Some(p) = round_rect_path(ir.x, ir.y, ir.w, ir.h, 9.0 * k) {
                let bg = if sel {
                    mix_rgb(tok.surface_elevated, tok.accent, 0.22)
                } else if hov {
                    tok.surface_hover
                } else {
                    tok.surface
                };
                pm.fill_path(
                    &p,
                    &solid(bg, 0.92),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
                if sel {
                    pm.stroke_path(
                        &p,
                        &solid(tok.accent, 0.8),
                        &Stroke {
                            width: 1.2 * k,
                            ..Stroke::default()
                        },
                        Transform::identity(),
                        None,
                    );
                }
            }
            vector_icons::draw_vector_icon(
                pm,
                ic_name,
                ir.x + 17.0 * k,
                ir.y + 17.0 * k,
                16.0 * k,
                if sel { tok.accent } else { tok.text_secondary },
                1.0,
            );
            st.register_hit(ir, id, true);
        }
        dy += 50.0 * k;

        // Accent Color
        st.text.draw_heading_left(
            pm,
            "Accent Color",
            dx,
            dy + 8.0 * k,
            ts.label,
            form_w,
            tok.text_secondary,
            0.95,
        );
        dy += 22.0 * k;
        for (ai, (_, hex)) in ACCENT_PRESETS.iter().enumerate() {
            let rgb = config::parse_hex_rgb(hex).unwrap_or(tok.accent);
            let sr = FRect::new(dx + ai as f32 * 34.0 * k, dy + 2.0 * k, 26.0 * k, 26.0 * k);
            let id = HitId::WsAccentPreset(ai);
            let sel = ws
                .accent
                .as_deref()
                .map(|a| a.eq_ignore_ascii_case(hex))
                .unwrap_or(false);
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
        }
        let cur_ws_rgb = ws
            .accent
            .as_deref()
            .and_then(config::parse_hex_rgb)
            .unwrap_or(tok.accent);
        let cur_ws_hex = format!(
            "#{:02X}{:02X}{:02X}",
            cur_ws_rgb[0], cur_ws_rgb[1], cur_ws_rgb[2]
        );
        let custom_w = 128.0 * k;
        let custom_r = FRect::new(dx + form_w - custom_w, dy, custom_w, 32.0 * k);
        let custom_id = HitId::WsPickCustomColor;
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
            pm.fill_path(&cp, &solid(cur_ws_rgb, 1.0), FillRule::Winding, Transform::identity(), None);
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
            &cur_ws_hex,
            chip_x + chip_s + 8.0 * k,
            custom_r.y + custom_r.h * 0.5,
            ts.meta,
            custom_r.w - (chip_s + 22.0 * k),
            tok.text_primary,
            0.96,
        );
        st.register_hit(custom_r, custom_id, true);
        st.tooltips.push((custom_r, "Pick custom workspace color"));
        dy += 50.0 * k;

        // Switch Hotkey
        st.text.draw_heading_left(
            pm,
            "Global Shortcut",
            dx,
            dy + 15.0 * k,
            ts.label,
            120.0 * k,
            tok.text_secondary,
            0.95,
        );
        let rec_active = st.recording == Some(RecordTarget::WorkspaceHotkey);
        if rec_active {
            st.text.draw_left(
                pm,
                "Press shortcut (Esc cancels)",
                dx + 124.0 * k,
                dy + 15.0 * k,
                ts.supporting,
                160.0 * k,
                tok.accent,
                0.98,
            );
        } else if let Some(hk) = &ws.hotkey {
            draw_shortcut_pills(pm, &mut st.text, dx + 124.0 * k, dy + 15.0 * k, hk, k, tok);
        } else {
            st.text.draw_left(
                pm,
                "None",
                dx + 124.0 * k,
                dy + 15.0 * k,
                ts.supporting,
                90.0 * k,
                tok.text_muted,
                0.9,
            );
        }
        let rec_r = FRect::new(dx + form_w - 172.0 * k, dy, 108.0 * k, 30.0 * k);
        let rec_hov = st.is_hovered(HitId::WsRecordHotkey);
        draw_button_v2(
            pm,
            &mut st.text,
            rec_r,
            if rec_active {
                "Listening..."
            } else {
                "Set Key"
            },
            None,
            if rec_active {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            },
            ControlState {
                hovered: rec_hov,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(rec_r, HitId::WsRecordHotkey, true);

        let clr_r = FRect::new(dx + form_w - 58.0 * k, dy, 58.0 * k, 30.0 * k);
        let clr_hov = st.is_hovered(HitId::WsClearHotkey);
        draw_button_v2(
            pm,
            &mut st.text,
            clr_r,
            "Clear",
            None,
            ButtonVariant::Ghost,
            ControlState {
                hovered: clr_hov,
                disabled: ws.hotkey.is_none(),
                ..ControlState::normal()
            },
            k,
            tok,
        );
        if ws.hotkey.is_some() {
            st.register_hit(clr_r, HitId::WsClearHotkey, true);
        }
        dy += 52.0 * k;

        // Duplicate & Delete
        let dup_r = FRect::new(dx, dy, 126.0 * k, 34.0 * k);
        let dup_id = HitId::WsDuplicate(sel_idx);
        let dup_hov = st.is_hovered(dup_id);
        draw_button_v2(
            pm,
            &mut st.text,
            dup_r,
            "Duplicate",
            Some("copy"),
            ButtonVariant::Secondary,
            ControlState {
                hovered: dup_hov,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(dup_r, dup_id, true);

        let can_del = workspaces.len() > 1;
        let del_r = FRect::new(dx + form_w - 116.0 * k, dy, 116.0 * k, 34.0 * k);
        let del_id = HitId::WsDelete(sel_idx);
        let del_hov = st.is_hovered(del_id);
        draw_button_v2(
            pm,
            &mut st.text,
            del_r,
            "Delete",
            Some("trash"),
            ButtonVariant::Danger,
            ControlState {
                hovered: del_hov,
                disabled: !can_del,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        if can_del {
            st.register_hit(del_r, del_id, true);
        }

        let _ = draw_keycap;
        return (dy + 56.0 * k)
            .max(py + ph + 24.0 * k)
            .max(body_y + master_h + 24.0 * k);
    }

    body_y + master_h + 24.0 * k
}
