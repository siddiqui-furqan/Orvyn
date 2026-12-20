use super::preview::{draw_wheel_drag_overlay, draw_wheel_preview};
use super::state::{
    action_display_name, action_icon_name, EditId, EditorTab, HitId, RecordTarget, V2State,
};
use crate::config::{self, Action, IconMode, IconRef, WheelSlice};
use crate::icons::SliceIcon;
use crate::render::{round_rect_path, solid};
use crate::ui_design::{
    draw_badge, draw_button_v2, draw_empty_state, draw_floating_sheet, draw_input_field,
    draw_panel, draw_segmented_v2, draw_separator, draw_shortcut_pills, draw_soft_shadow,
    draw_tonal_row, mix_rgb, BadgeTone, ButtonVariant, ControlState, ThemeTokens, TypeScale,
};
use crate::ui_theme::middle_truncate;
use crate::ui_theme::FRect;
use crate::vector_icons;
use tiny_skia::{FillRule, Pixmap, Stroke, Transform};

const ICON_CATEGORIES: &[(&str, &[&str])] = &[
    ("All", &[]),
    (
        "Apps & Tools",
        &[
            "app", "terminal", "code", "browser", "settings", "search", "task_mgr",
        ],
    ),
    (
        "Editing & Files",
        &["folder", "file", "copy", "paste", "cut", "undo", "redo"],
    ),
    (
        "Navigation & Web",
        &["home", "back", "globe", "link", "workspace", "desktop"],
    ),
    (
        "Media & System",
        &[
            "media",
            "music",
            "next",
            "prev",
            "volume_up",
            "volume_down",
            "volume_mute",
            "mic",
            "record",
            "lock",
            "gamepad",
            "screenshot",
            "bolt",
            "star",
            "orvyn",
        ],
    ),
];

pub fn render_wheel_editor(
    pm: &mut Pixmap,
    st: &mut V2State,
    x: f32,
    y: f32,
    w: f32,
    h_avail: f32,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let ts = TypeScale::scaled(k);
    let gap = 14.0 * k;
    let pad = 16.0 * k;

    // Integrated workspace toolbar: Folder breadcrumbs + Undo/Redo + Add Slice & Add Folder
    let bar_h = 40.0 * k;
    let crumbs = st.folder_breadcrumb();
    let mut cx = x;
    for (idx, (depth, name)) in crumbs.iter().enumerate() {
        let lbl = middle_truncate(name, 16);
        let bw = (st.text.width(&lbl, ts.label) + 32.0 * k).max(60.0 * k);
        let br = FRect::new(cx, y + 2.0 * k, bw, 30.0 * k);
        let is_last = idx + 1 == crumbs.len();
        let id = HitId::EditorBreadcrumb(*depth);
        let b_hov = st.is_hovered(id);
        let b_foc = st.is_focused(id);
        draw_button_v2(
            pm,
            &mut st.text,
            br,
            &lbl,
            if *depth == 0 {
                Some("home")
            } else {
                Some("folder")
            },
            if is_last {
                ButtonVariant::SoftAccent
            } else {
                ButtonVariant::Ghost
            },
            ControlState {
                hovered: b_hov,
                focused: b_foc,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(br, id, true);
        cx += bw + 4.0 * k;
        if !is_last {
            vector_icons::draw_vector_icon(
                pm,
                "arrow_right",
                cx + 4.0 * k,
                y + 17.0 * k,
                11.0 * k,
                tok.text_muted,
                0.75,
            );
            cx += 12.0 * k;
        }
    }

    let slice_count = st.current_slices().len();
    let add_folder_r = FRect::new(x + w - 104.0 * k, y + 2.0 * k, 104.0 * k, 30.0 * k);
    let af_hov = st.is_hovered(HitId::EditorAddFolder);
    let af_foc = st.is_focused(HitId::EditorAddFolder);
    draw_button_v2(
        pm,
        &mut st.text,
        add_folder_r,
        "Add Folder",
        Some("folder"),
        ButtonVariant::Secondary,
        ControlState {
            hovered: af_hov,
            focused: af_foc,
            disabled: slice_count >= 12 || st.editor_folder_path.len() >= 4,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    if slice_count < 12 && st.editor_folder_path.len() < 4 {
        st.register_hit(add_folder_r, HitId::EditorAddFolder, true);
    }

    let add_r = FRect::new(add_folder_r.x - 118.0 * k, y + 2.0 * k, 110.0 * k, 30.0 * k);
    let add_hov = st.is_hovered(HitId::EditorAddSlice);
    let add_foc = st.is_focused(HitId::EditorAddSlice);
    draw_button_v2(
        pm,
        &mut st.text,
        add_r,
        "Add Slice",
        Some("plus"),
        ButtonVariant::Primary,
        ControlState {
            hovered: add_hov,
            focused: add_foc,
            disabled: slice_count >= 12,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    if slice_count < 12 {
        st.register_hit(add_r, HitId::EditorAddSlice, true);
    }

    let can_redo = !st.redo_stack.is_empty();
    let redo_r = FRect::new(add_r.x - 42.0 * k, y + 2.0 * k, 34.0 * k, 30.0 * k);
    let redo_hov = st.is_hovered(HitId::EditorRedo);
    draw_button_v2(
        pm,
        &mut st.text,
        redo_r,
        "",
        Some("redo"),
        ButtonVariant::Ghost,
        ControlState {
            hovered: redo_hov,
            disabled: !can_redo,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    if can_redo {
        st.register_hit(redo_r, HitId::EditorRedo, true);
    }
    st.register_tooltip(redo_r, "Redo slice change (Ctrl+Y)");

    let can_undo = !st.undo_stack.is_empty();
    let undo_r = FRect::new(redo_r.x - 38.0 * k, y + 2.0 * k, 34.0 * k, 30.0 * k);
    let undo_hov = st.is_hovered(HitId::EditorUndo);
    draw_button_v2(
        pm,
        &mut st.text,
        undo_r,
        "",
        Some("undo"),
        ButtonVariant::Ghost,
        ControlState {
            hovered: undo_hov,
            disabled: !can_undo,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    if can_undo {
        st.register_hit(undo_r, HitId::EditorUndo, true);
    }
    st.register_tooltip(undo_r, "Undo slice change (Ctrl+Z)");

    draw_separator(pm, x, y + bar_h - 1.0 * k, w, k, tok);

    // 3-pane Studio Layout (fits 1440x900 and 1040x700 with zero page scrollbar)
    let pane_y = y + bar_h + gap;
    let pane_h = (h_avail - 16.0 * k - bar_h - gap - 48.0 * k).max(440.0 * k);

    let left_w = (w * 0.215).clamp(210.0 * k, 255.0 * k);
    let right_w = (w * 0.285).clamp(280.0 * k, 345.0 * k);
    let center_w = (w - left_w - right_w - gap * 2.0).max(320.0 * k);

    // --- LEFT PANE: Slice Order & Hierarchy (supports Drag-and-Drop!) ---
    let left_r = FRect::new(x, pane_y, left_w, pane_h);
    draw_floating_sheet(
        pm,
        left_r,
        12.0 * k,
        if tok.dark { 0.92 } else { 1.0 },
        false,
        k,
        tok,
    );
    st.text.draw_heading_left(
        pm,
        &format!("Slices ({slice_count}/12)"),
        left_r.x + pad,
        left_r.y + 20.0 * k,
        ts.card_title,
        left_w - 28.0 * k,
        tok.text_primary,
        0.98,
    );

    st.editor_row_rects.clear();
    let slices: Vec<WheelSlice> = st.current_slices().to_vec();
    if slices.is_empty() {
        let emp_r = FRect::new(
            left_r.x + 12.0 * k,
            left_r.y + 44.0 * k,
            left_w - 24.0 * k,
            180.0 * k,
        );
        draw_empty_state(
            pm,
            &mut st.text,
            emp_r,
            "app",
            "No slices yet",
            "Click '+ Slice' or '+ Folder' above to build this wheel.",
            k,
            tok,
        );
    } else {
        let avail_list_h = (left_r.h - 48.0 * k).max(160.0);
        let row_gap = 3.0 * k;
        let row_h = ((avail_list_h - row_gap * 11.0) / 12.0).clamp(32.0 * k, 40.0 * k);
        for (i, s) in slices.iter().enumerate() {
            let ry = left_r.y + 40.0 * k + i as f32 * (row_h + row_gap);
            if ry + row_h > left_r.y + left_r.h - 8.0 * k {
                break;
            }
            let rr = FRect::new(left_r.x + 8.0 * k, ry, left_w - 16.0 * k, row_h);
            st.editor_row_rects.push(rr);

            let is_sel = i == st.editor_selected_slice;
            let sel_id = HitId::EditorSelectSlice(i);
            let hov = st.is_hovered(sel_id);
            let is_drag_src = st
                .editor_dragging_slice
                .map(|(from, _, _)| from == i)
                .unwrap_or(false);
            draw_tonal_row(
                pm,
                rr,
                hov || is_drag_src,
                is_sel,
                i + 1 < slices.len(),
                k,
                tok,
            );

            let num_str = format!("{}", i + 1);
            st.text.draw_mono(
                pm,
                &num_str,
                rr.x + 12.0 * k,
                rr.y + row_h * 0.5,
                ts.meta,
                18.0 * k,
                if is_sel { tok.accent } else { tok.text_muted },
                0.85,
            );
            let ic = action_icon_name(&s.action);
            vector_icons::draw_vector_icon(
                pm,
                ic,
                rr.x + 28.0 * k,
                rr.y + row_h * 0.5,
                14.5 * k,
                if is_sel {
                    tok.accent
                } else {
                    tok.text_secondary
                },
                1.0,
            );
            st.text.draw_heading_left(
                pm,
                &s.label,
                rr.x + 43.0 * k,
                rr.y + row_h * 0.34,
                ts.body,
                rr.w - 110.0 * k,
                tok.text_primary,
                0.98,
            );
            st.text.draw_left(
                pm,
                action_display_name(&s.action),
                rr.x + 43.0 * k,
                rr.y + row_h * 0.72,
                ts.meta,
                rr.w - 110.0 * k,
                tok.text_muted,
                0.9,
            );

            // Inline controls: Delete, Folder Open, Down, Up
            let mut bx = rr.x + rr.w - 23.0 * k;
            let del_id = HitId::EditorDeleteSlice(i);
            let del_hov = st.is_hovered(del_id);
            if is_sel || hov || del_hov {
                let del_r = FRect::new(bx, rr.y + (row_h - 22.0 * k) * 0.5, 20.0 * k, 22.0 * k);
                draw_button_v2(
                    pm,
                    &mut st.text,
                    del_r,
                    "",
                    Some("trash"),
                    ButtonVariant::Ghost,
                    ControlState {
                        hovered: del_hov,
                        ..ControlState::normal()
                    },
                    k,
                    tok,
                );
                st.register_hit(del_r, del_id, false);
                bx -= 21.0 * k;
            }

            if matches!(s.action, Action::Folder) && st.editor_folder_path.len() < 4 {
                let open_id = HitId::EditorOpenFolder(i);
                let open_r = FRect::new(bx, rr.y + (row_h - 22.0 * k) * 0.5, 20.0 * k, 22.0 * k);
                let open_hov = st.is_hovered(open_id);
                draw_button_v2(
                    pm,
                    &mut st.text,
                    open_r,
                    "",
                    Some("arrow_right"),
                    ButtonVariant::SoftAccent,
                    ControlState {
                        hovered: open_hov,
                        ..ControlState::normal()
                    },
                    k,
                    tok,
                );
                st.register_hit(open_r, open_id, false);
                bx -= 21.0 * k;
            }

            if is_sel && i + 1 < slices.len() {
                let dn_id = HitId::EditorMoveSliceDown(i);
                let dn_r = FRect::new(bx, rr.y + (row_h - 22.0 * k) * 0.5, 20.0 * k, 22.0 * k);
                let dn_hov = st.is_hovered(dn_id);
                draw_button_v2(
                    pm,
                    &mut st.text,
                    dn_r,
                    "",
                    Some("down"),
                    ButtonVariant::Ghost,
                    ControlState {
                        hovered: dn_hov,
                        ..ControlState::normal()
                    },
                    k,
                    tok,
                );
                st.register_hit(dn_r, dn_id, false);
                bx -= 21.0 * k;
            }

            if is_sel && i > 0 {
                let up_id = HitId::EditorMoveSliceUp(i);
                let up_r = FRect::new(bx, rr.y + (row_h - 22.0 * k) * 0.5, 20.0 * k, 22.0 * k);
                let up_hov = st.is_hovered(up_id);
                draw_button_v2(
                    pm,
                    &mut st.text,
                    up_r,
                    "",
                    Some("up"),
                    ButtonVariant::Ghost,
                    ControlState {
                        hovered: up_hov,
                        ..ControlState::normal()
                    },
                    k,
                    tok,
                );
                st.register_hit(up_r, up_id, false);
            }

            st.register_hit(rr, sel_id, true);
        }

        // Insertion indicator line while dragging
        if let Some((from_idx, _, target_idx)) = st.editor_dragging_slice {
            if target_idx != from_idx && !st.editor_row_rects.is_empty() {
                let line_y = if target_idx < st.editor_row_rects.len() {
                    st.editor_row_rects[target_idx].y - 2.0 * k
                } else {
                    let last = st.editor_row_rects[st.editor_row_rects.len() - 1];
                    last.y + last.h + 2.0 * k
                };
                if let Some(lp) = round_rect_path(
                    left_r.x + 12.0 * k,
                    line_y,
                    left_w - 24.0 * k,
                    2.5 * k,
                    1.2 * k,
                ) {
                    pm.fill_path(
                        &lp,
                        &solid(tok.accent, 0.95),
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
            }
        }
    }

    // --- CENTER PANE: Interactive Live Wheel Stage ---
    let center_x = x + left_w + gap;
    let center_r = FRect::new(center_x, pane_y, center_w, pane_h);
    let icons = st.preview_icons.clone();
    let is_sub = !st.editor_folder_path.is_empty();
    draw_wheel_preview(
        pm,
        center_r,
        &st.cfg,
        &slices,
        &icons,
        st.preview_hover,
        Some(st.editor_selected_slice),
        st.preview_center_hover,
        is_sub,
        None,
        Some("Drag tiles to reorder  •  Click to edit"),
        k,
        tok,
        &mut st.text,
    );
    if let Some((from_idx, _sx, _sy, target_slot)) = st.wheel_dragging {
        draw_wheel_drag_overlay(
            pm,
            center_r,
            &st.cfg,
            &slices,
            from_idx,
            target_slot,
            st.mouse_pos,
            k,
            tok,
            &mut st.text,
        );
    }
    st.preview_rect = Some(center_r);

    // --- RIGHT PANE: Contextual Inspector ---
    let right_x = center_x + center_w + gap;
    let right_r = FRect::new(right_x, pane_y, right_w, pane_h);
    draw_floating_sheet(
        pm,
        right_r,
        12.0 * k,
        if tok.dark { 0.92 } else { 1.0 },
        false,
        k,
        tok,
    );

    if let Some(slice) = slices.get(st.editor_selected_slice).cloned() {
        let tab_r = FRect::new(
            right_x + pad,
            pane_y + 12.0 * k,
            right_w - pad * 2.0,
            32.0 * k,
        );
        let tab_idx = match st.editor_tab {
            EditorTab::Basic => 0,
            EditorTab::Action => 1,
        };
        let hov_tab = [EditorTab::Basic, EditorTab::Action]
            .iter()
            .position(|t| st.is_hovered(HitId::EditorTab(*t)));
        draw_segmented_v2(
            pm,
            &mut st.text,
            tab_r,
            &["Basic", "Action"],
            tab_idx,
            hov_tab,
            false,
            k,
            tok,
        );
        let seg_w = tab_r.w / 2.0;
        for (ti, tab) in [EditorTab::Basic, EditorTab::Action].iter().enumerate() {
            st.register_hit(
                FRect::new(tab_r.x + ti as f32 * seg_w, tab_r.y, seg_w, tab_r.h),
                HitId::EditorTab(*tab),
                true,
            );
        }

        let mut ey = pane_y + 58.0 * k;
        let ew = right_w - pad * 2.0;
        let ex = right_x + pad;

        match st.editor_tab {
            EditorTab::Basic => {
                st.text.draw_left(
                    pm,
                    "Slice Label",
                    ex,
                    ey + 8.0 * k,
                    ts.label,
                    ew,
                    tok.text_secondary,
                    0.95,
                );
                ey += 20.0 * k;
                let lbl_r = FRect::new(ex, ey, ew, 36.0 * k);
                draw_input_field(pm, lbl_r, 8.0 * k, false, k, tok);
                st.edit_rects.push((EditId::SliceLabel, lbl_r));
                ey += 48.0 * k;

                st.text.draw_left(
                    pm,
                    "Subtitle",
                    ex,
                    ey + 8.0 * k,
                    ts.label,
                    ew,
                    tok.text_secondary,
                    0.95,
                );
                ey += 20.0 * k;
                let desc_r = FRect::new(ex, ey, ew, 36.0 * k);
                draw_input_field(pm, desc_r, 8.0 * k, false, k, tok);
                st.edit_rects.push((EditId::SliceDesc, desc_r));
                ey += 48.0 * k;

                // Simplified Icon Section (Automatic vs Custom + live preview + single obvious action)
                st.text.draw_left(
                    pm,
                    "Icon",
                    ex,
                    ey + 8.0 * k,
                    ts.label,
                    ew,
                    tok.text_secondary,
                    0.95,
                );
                ey += 22.0 * k;
                let is_custom = slice.icon_mode == IconMode::Custom
                    || matches!(slice.icon, Some(IconRef::File { .. }));
                let is_auto = !is_custom;
                let mw = (ew - 8.0 * k) / 2.0;
                for (mi, (m, mlbl, sel)) in [
                    (IconMode::Auto, "Automatic", is_auto),
                    (IconMode::Custom, "Custom", is_custom),
                ]
                .iter()
                .enumerate()
                {
                    let mr = FRect::new(ex + mi as f32 * (mw + 8.0 * k), ey, mw, 32.0 * k);
                    let id = HitId::EditorIconMode(*m);
                    let m_hov = st.is_hovered(id);
                    draw_button_v2(
                        pm,
                        &mut st.text,
                        mr,
                        mlbl,
                        None,
                        if *sel {
                            ButtonVariant::SoftAccent
                        } else {
                            ButtonVariant::Secondary
                        },
                        ControlState {
                            hovered: m_hov,
                            selected: *sel,
                            ..ControlState::normal()
                        },
                        k,
                        tok,
                    );
                    st.register_hit(mr, id, true);
                }
                ey += 44.0 * k;

                if let Some(tile_box) =
                    round_rect_path(ex, ey, 50.0 * k, 50.0 * k, 12.0 * k)
                {
                    pm.fill_path(
                        &tile_box,
                        &solid(tok.surface_elevated, 1.0),
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                    pm.stroke_path(
                        &tile_box,
                        &solid(tok.border_subtle, 0.9),
                        &Stroke {
                            width: 1.0 * k,
                            ..Stroke::default()
                        },
                        Transform::identity(),
                        None,
                    );
                }
                match icons.get(st.editor_selected_slice) {
                    Some(SliceIcon::Raster(img)) => {
                        img.draw_into(pm, ex + 25.0 * k, ey + 25.0 * k, 32.0 * k, 0.98)
                    }
                    Some(SliceIcon::Vector(v)) if !v.is_empty() => {
                        vector_icons::draw_vector_icon(
                            pm,
                            v,
                            ex + 25.0 * k,
                            ey + 25.0 * k,
                            24.0 * k,
                            tok.accent,
                            1.0,
                        );
                    }
                    _ => {
                        let cur_ic = match &slice.icon {
                            Some(IconRef::Builtin { name }) => name.as_str(),
                            _ => action_icon_name(&slice.action),
                        };
                        vector_icons::draw_vector_icon(
                            pm,
                            cur_ic,
                            ex + 25.0 * k,
                            ey + 25.0 * k,
                            24.0 * k,
                            tok.accent,
                            1.0,
                        );
                    }
                }
                let custom_file_label = match &slice.icon {
                    Some(IconRef::File { path }) => path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Custom image")
                        .to_string(),
                    Some(IconRef::Builtin { name }) if is_custom => {
                        format!("Library: {name}")
                    }
                    _ => "No custom icon selected".to_string(),
                };
                let mode_str = if is_custom {
                    "Custom icon"
                } else {
                    "Automatic"
                };
                let mode_hint = if is_custom {
                    custom_file_label.as_str()
                } else {
                    "App, favicon, or vector icon"
                };
                let has_override = slice.icon.is_some() || slice.icon_mode != IconMode::Auto;
                let pick_lbl = if is_custom {
                    "Choose Image"
                } else {
                    "Choose Icon"
                };
                let pick_id = if is_custom {
                    HitId::EditorBrowseCustomIcon
                } else {
                    HitId::EditorOpenIconPicker
                };
                // Row 1: Preview icon + full-width title & description (never squeezed next to buttons)
                let info_x = ex + 64.0 * k;
                let info_w = (ew - 64.0 * k).max(80.0 * k);
                st.text.draw_heading_left(
                    pm,
                    mode_str,
                    info_x,
                    ey + 16.0 * k,
                    ts.body,
                    info_w,
                    tok.text_primary,
                    0.98,
                );
                st.text.draw_left(
                    pm,
                    mode_hint,
                    info_x,
                    ey + 35.0 * k,
                    ts.supporting,
                    info_w,
                    tok.text_muted,
                    0.92,
                );
                ey += 60.0 * k;

                // Row 2: Dedicated action buttons with generous width & spacing
                let pick_w = (128.0 * k).min(if has_override { ew * 0.62 } else { ew });
                let pick_r = FRect::new(ex, ey, pick_w, 32.0 * k);
                let pick_hov = st.is_hovered(pick_id);
                let pick_foc = st.is_focused(pick_id);
                draw_button_v2(
                    pm,
                    &mut st.text,
                    pick_r,
                    pick_lbl,
                    None,
                    ButtonVariant::SoftAccent,
                    ControlState {
                        hovered: pick_hov,
                        focused: pick_foc,
                        ..ControlState::normal()
                    },
                    k,
                    tok,
                );
                st.register_hit(pick_r, pick_id, true);

                if has_override {
                    let reset_w = 72.0 * k;
                    let rst_r = FRect::new(pick_r.x + pick_r.w + 8.0 * k, ey, reset_w, 32.0 * k);
                    let rst_hov = st.is_hovered(HitId::EditorResetIcon);
                    draw_button_v2(
                        pm,
                        &mut st.text,
                        rst_r,
                        "Reset",
                        None,
                        ButtonVariant::Ghost,
                        ControlState {
                            hovered: rst_hov,
                            ..ControlState::normal()
                        },
                        k,
                        tok,
                    );
                    st.register_hit(rst_r, HitId::EditorResetIcon, true);
                }
                ey += 48.0 * k;

                // Action Summary & Quick Duplicate / Remove
                draw_separator(pm, ex, ey, ew, k, tok);
                ey += 16.0 * k;
                st.text.draw_left(
                    pm,
                    &format!("Action Type: {}", action_display_name(&slice.action)),
                    ex,
                    ey + 8.0 * k,
                    ts.supporting,
                    ew,
                    tok.text_secondary,
                    0.95,
                );
                ey += 26.0 * k;
                let dup_r = FRect::new(ex, ey, (ew - 10.0 * k) * 0.5, 32.0 * k);
                let dup_id = HitId::EditorDuplicateSlice(st.editor_selected_slice);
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
                        disabled: slice_count >= 12,
                        ..ControlState::normal()
                    },
                    k,
                    tok,
                );
                if slice_count < 12 {
                    st.register_hit(dup_r, dup_id, true);
                }
                let del_r = FRect::new(
                    dup_r.x + dup_r.w + 10.0 * k,
                    ey,
                    (ew - 10.0 * k) * 0.5,
                    32.0 * k,
                );
                let del_id = HitId::EditorDeleteSlice(st.editor_selected_slice);
                let del_hov = st.is_hovered(del_id);
                draw_button_v2(
                    pm,
                    &mut st.text,
                    del_r,
                    "Remove Slice",
                    Some("trash"),
                    ButtonVariant::Danger,
                    ControlState {
                        hovered: del_hov,
                        ..ControlState::normal()
                    },
                    k,
                    tok,
                );
                st.register_hit(del_r, del_id, true);
            }
            EditorTab::Action => {
                st.text.draw_left(
                    pm,
                    "Action Type",
                    ex,
                    ey + 8.0 * k,
                    ts.label,
                    ew,
                    tok.text_secondary,
                    0.95,
                );
                ey += 22.0 * k;

                let kinds = [
                    (0, "Shortcut", "bolt"),
                    (1, "Application", "app"),
                    (2, "File / Folder", "file"),
                    (3, "Web / URL", "globe"),
                    (4, "Nested Folder", "folder"),
                    (5, "Workspace", "workspace"),
                ];
                let cur_kind = match &slice.action {
                    Action::Shortcut { .. } => 0,
                    Action::Launch { .. } | Action::Command { .. } => 1,
                    Action::OpenTarget { .. } => 2,
                    Action::Url { .. } => 3,
                    Action::Folder => 4,
                    Action::SwitchWorkspace { .. } | Action::WorkspacePicker => 5,
                    _ => 99,
                };
                let cols = 2;
                let kw = (ew - 8.0 * k) / cols as f32;
                let kh = 33.0 * k;
                for (idx, (kind_id, klbl, kic)) in kinds.iter().enumerate() {
                    let c = idx % cols;
                    let r = idx / cols;
                    let kr = FRect::new(
                        ex + c as f32 * (kw + 8.0 * k),
                        ey + r as f32 * (kh + 6.0 * k),
                        kw,
                        kh,
                    );
                    let id = HitId::EditorActionKind(*kind_id);
                    let sel = cur_kind == *kind_id;
                    let k_hov = st.is_hovered(id);
                    let k_foc = st.is_focused(id);
                    draw_button_v2(
                        pm,
                        &mut st.text,
                        kr,
                        klbl,
                        Some(kic),
                        if sel {
                            ButtonVariant::SoftAccent
                        } else {
                            ButtonVariant::Secondary
                        },
                        ControlState {
                            hovered: k_hov,
                            selected: sel,
                            focused: k_foc,
                            ..ControlState::normal()
                        },
                        k,
                        tok,
                    );
                    st.register_hit(kr, id, true);
                }
                ey += 3.0 * (kh + 6.0 * k) + 14.0 * k;

                match &slice.action {
                    Action::Shortcut { chord } => {
                        st.text.draw_left(
                            pm,
                            "Keyboard Shortcut",
                            ex,
                            ey + 8.0 * k,
                            ts.label,
                            ew,
                            tok.text_secondary,
                            0.95,
                        );
                        ey += 22.0 * k;
                        let rec_active = st.recording == Some(RecordTarget::SliceShortcut);
                        let box_r = FRect::new(ex, ey, ew, 42.0 * k);
                        draw_panel(pm, box_r, 8.0 * k, true, rec_active, false, k, tok);
                        if rec_active {
                            st.text.draw_left(
                                pm,
                                "Press shortcut... (Esc alone cancels)",
                                ex + 12.0 * k,
                                ey + 21.0 * k,
                                ts.supporting,
                                ew - 24.0 * k,
                                tok.accent,
                                0.98,
                            );
                        } else {
                            draw_shortcut_pills(
                                pm,
                                &mut st.text,
                                ex + 10.0 * k,
                                ey + 21.0 * k,
                                chord,
                                k,
                                tok,
                            );
                        }
                        ey += 50.0 * k;
                        let rec_r = FRect::new(ex, ey, ew, 34.0 * k);
                        let rec_hov = st.is_hovered(HitId::EditorRecordSliceShortcut);
                        let rec_foc = st.is_focused(HitId::EditorRecordSliceShortcut);
                        draw_button_v2(
                            pm,
                            &mut st.text,
                            rec_r,
                            if rec_active {
                                "Listening for shortcut..."
                            } else {
                                "Record Shortcut"
                            },
                            Some("bolt"),
                            if rec_active {
                                ButtonVariant::Primary
                            } else {
                                ButtonVariant::Secondary
                            },
                            ControlState {
                                hovered: rec_hov,
                                focused: rec_foc,
                                ..ControlState::normal()
                            },
                            k,
                            tok,
                        );
                        st.register_hit(rec_r, HitId::EditorRecordSliceShortcut, true);
                    }
                    Action::Launch { .. } | Action::Command { .. } | Action::OpenTarget { .. } => {
                        let lbl = if matches!(slice.action, Action::OpenTarget { .. }) {
                            "File or Folder Path"
                        } else {
                            "Application Executable"
                        };
                        st.text.draw_left(
                            pm,
                            lbl,
                            ex,
                            ey + 8.0 * k,
                            ts.label,
                            ew,
                            tok.text_secondary,
                            0.95,
                        );
                        ey += 22.0 * k;
                        let tr = FRect::new(ex, ey, ew - 84.0 * k, 34.0 * k);
                        draw_input_field(pm, tr, 8.0 * k, false, k, tok);
                        st.edit_rects.push((EditId::SliceTarget, tr));
                        let br = FRect::new(ex + ew - 76.0 * k, ey, 76.0 * k, 34.0 * k);
                        let br_hov = st.is_hovered(HitId::EditorBrowseTarget);
                        draw_button_v2(
                            pm,
                            &mut st.text,
                            br,
                            "Browse",
                            None,
                            ButtonVariant::Secondary,
                            ControlState {
                                hovered: br_hov,
                                ..ControlState::normal()
                            },
                            k,
                            tok,
                        );
                        st.register_hit(br, HitId::EditorBrowseTarget, true);
                    }
                    Action::Url { url } => {
                        st.text.draw_left(
                            pm,
                            "Website URL or Windows URI",
                            ex,
                            ey + 8.0 * k,
                            ts.label,
                            ew,
                            tok.text_secondary,
                            0.95,
                        );
                        ey += 22.0 * k;
                        let tr = FRect::new(ex, ey, ew, 34.0 * k);
                        draw_input_field(pm, tr, 8.0 * k, false, k, tok);
                        st.edit_rects.push((EditId::SliceTarget, tr));
                        ey += 44.0 * k;
                        match config::validate_action_url(url) {
                            Ok(_) => {
                                draw_badge(
                                    pm,
                                    &mut st.text,
                                    ex,
                                    ey + 6.0 * k,
                                    "Valid destination",
                                    BadgeTone::Success,
                                    k,
                                    tok,
                                );
                            }
                            Err(msg) => {
                                draw_badge(
                                    pm,
                                    &mut st.text,
                                    ex,
                                    ey + 6.0 * k,
                                    &middle_truncate(&msg, 38),
                                    BadgeTone::Warning,
                                    k,
                                    tok,
                                );
                            }
                        }
                        ey += 24.0 * k;
                        st.text.draw_left(
                            pm,
                            "Examples: https://github.com or ms-settings:display",
                            ex,
                            ey + 8.0 * k,
                            ts.meta,
                            ew,
                            tok.text_muted,
                            0.9,
                        );
                    }
                    Action::Folder => {
                        st.text.draw_left(
                            pm,
                            &format!("Contains {} nested slices.", slice.children.len()),
                            ex,
                            ey + 12.0 * k,
                            ts.body,
                            ew,
                            tok.text_secondary,
                            0.95,
                        );
                        ey += 30.0 * k;
                        let open_r = FRect::new(ex, ey, ew, 34.0 * k);
                        let open_id = HitId::EditorOpenFolder(st.editor_selected_slice);
                        let open_hov = st.is_hovered(open_id);
                        draw_button_v2(
                            pm,
                            &mut st.text,
                            open_r,
                            "Open Nested Folder",
                            Some("folder"),
                            ButtonVariant::SoftAccent,
                            ControlState {
                                hovered: open_hov,
                                ..ControlState::normal()
                            },
                            k,
                            tok,
                        );
                        st.register_hit(open_r, open_id, true);
                    }
                    Action::SwitchWorkspace { workspace_id } => {
                        st.text.draw_left(
                            pm,
                            "Target Workspace",
                            ex,
                            ey + 8.0 * k,
                            ts.label,
                            ew,
                            tok.text_secondary,
                            0.95,
                        );
                        ey += 22.0 * k;
                        let wss = st.cfg.workspaces.clone();
                        for (wi, witem) in wss.iter().enumerate().take(4) {
                            let wr = FRect::new(ex, ey, ew, 30.0 * k);
                            let id = HitId::EditorSwitchWsTarget(wi);
                            let sel = witem.id == *workspace_id;
                            let w_hov = st.is_hovered(id);
                            draw_button_v2(
                                pm,
                                &mut st.text,
                                wr,
                                &witem.name,
                                witem.icon.as_deref(),
                                if sel {
                                    ButtonVariant::SoftAccent
                                } else {
                                    ButtonVariant::Secondary
                                },
                                ControlState {
                                    hovered: w_hov,
                                    selected: sel,
                                    ..ControlState::normal()
                                },
                                k,
                                tok,
                            );
                            st.register_hit(wr, id, true);
                            ey += 35.0 * k;
                        }
                        let pk_r = FRect::new(ex, ey + 4.0 * k, ew, 30.0 * k);
                        let pk_hov = st.is_hovered(HitId::EditorPickWsPickerAction);
                        draw_button_v2(
                            pm,
                            &mut st.text,
                            pk_r,
                            "Use Interactive Workspace Picker",
                            Some("workspace"),
                            ButtonVariant::Secondary,
                            ControlState {
                                hovered: pk_hov,
                                ..ControlState::normal()
                            },
                            k,
                            tok,
                        );
                        st.register_hit(pk_r, HitId::EditorPickWsPickerAction, true);
                    }
                    Action::WorkspacePicker => {
                        st.text.draw_left(
                            pm,
                            "Opens the radial Workspace Picker to switch contexts.",
                            ex,
                            ey + 12.0 * k,
                            ts.supporting,
                            ew,
                            tok.text_secondary,
                            0.95,
                        );
                        ey += 34.0 * k;
                        if !st.cfg.workspaces.is_empty() {
                            let sw_r = FRect::new(ex, ey, ew, 32.0 * k);
                            let sw_hov = st.is_hovered(HitId::EditorSwitchWsTarget(0));
                            draw_button_v2(
                                pm,
                                &mut st.text,
                                sw_r,
                                "Switch to Specific Workspace Instead",
                                Some("workspace"),
                                ButtonVariant::Secondary,
                                ControlState {
                                    hovered: sw_hov,
                                    ..ControlState::normal()
                                },
                                k,
                                tok,
                            );
                            st.register_hit(sw_r, HitId::EditorSwitchWsTarget(0), true);
                        }
                    }
                    _ => {}
                }

                // Launch Arguments & Working Directory live cleanly under Action for Launch/Command actions
                if matches!(slice.action, Action::Launch { .. } | Action::Command { .. }) {
                    ey += 14.0 * k;
                    st.text.draw_left(
                        pm,
                        "Launch Arguments (Optional)",
                        ex,
                        ey + 8.0 * k,
                        ts.label,
                        ew,
                        tok.text_secondary,
                        0.95,
                    );
                    ey += 20.0 * k;
                    let ar = FRect::new(ex, ey, ew, 36.0 * k);
                    draw_input_field(pm, ar, 8.0 * k, false, k, tok);
                    st.edit_rects.push((EditId::SliceArgs, ar));
                    ey += 46.0 * k;

                    st.text.draw_left(
                        pm,
                        "Working Directory (Optional)",
                        ex,
                        ey + 8.0 * k,
                        ts.label,
                        ew,
                        tok.text_secondary,
                        0.95,
                    );
                    ey += 20.0 * k;
                    let wr = FRect::new(ex, ey, ew - 84.0 * k, 36.0 * k);
                    draw_input_field(pm, wr, 8.0 * k, false, k, tok);
                    st.edit_rects.push((EditId::SliceWorkDir, wr));
                    let br = FRect::new(ex + ew - 76.0 * k, ey, 76.0 * k, 36.0 * k);
                    let br_hov = st.is_hovered(HitId::EditorBrowseWorkDir);
                    draw_button_v2(
                        pm,
                        &mut st.text,
                        br,
                        "Browse",
                        None,
                        ButtonVariant::Secondary,
                        ControlState {
                            hovered: br_hov,
                            ..ControlState::normal()
                        },
                        k,
                        tok,
                    );
                    st.register_hit(br, HitId::EditorBrowseWorkDir, true);
                }
            }
        }
    } else {
        draw_empty_state(
            pm,
            &mut st.text,
            FRect::new(
                right_x + 16.0 * k,
                pane_y + 40.0 * k,
                right_w - 32.0 * k,
                200.0 * k,
            ),
            "settings",
            "No Slice Selected",
            "Select a slice on the left or click '+ Slice' to configure it.",
            k,
            tok,
        );
    }

    if st.icon_picker_open {
        render_icon_picker_modal(pm, st, k, tok);
    }

    let _ = Stroke::default();
    let _ = mix_rgb;
    pane_y + pane_h
}

fn render_icon_picker_modal(pm: &mut Pixmap, st: &mut V2State, k: f32, tok: &ThemeTokens) {
    // True modal isolation: clear underlying hitboxes, focus targets, and edit rects so the
    // editor and wheel preview cannot react to hover/clicks while the picker is open.
    st.hit_boxes.clear();
    st.focus_order.clear();
    st.edit_rects.clear();

    let w = pm.width() as f32;
    let h = pm.height() as f32;
    if let Some(bg) = round_rect_path(0.0, 0.0, w, h, 0.0) {
        pm.fill_path(
            &bg,
            &solid([0, 0, 0], 0.62),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    let mw = (660.0 * k).min(w - 64.0 * k);
    let mh = (530.0 * k).min(h - 64.0 * k);
    let mx = (w - mw) * 0.5;
    let my = (h - mh) * 0.5;
    let mr = FRect::new(mx, my, mw, mh);
    draw_soft_shadow(pm, mr, 18.0 * k, k, tok.dark);
    draw_floating_sheet(
        pm,
        mr,
        18.0 * k,
        if tok.dark { 0.97 } else { 0.99 },
        true,
        k,
        tok,
    );

    let ts = TypeScale::scaled(k);
    st.text.draw_heading_left(
        pm,
        "Choose Icon",
        mx + 20.0 * k,
        my + 26.0 * k,
        ts.section_title,
        200.0 * k,
        tok.text_primary,
        0.98,
    );

    let cancel_r = FRect::new(mx + mw - 180.0 * k, my + 12.0 * k, 78.0 * k, 30.0 * k);
    let cancel_hov = st.is_hovered(HitId::EditorCancelIconPicker);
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
    st.register_hit(cancel_r, HitId::EditorCancelIconPicker, true);

    let close_r = FRect::new(mx + mw - 96.0 * k, my + 12.0 * k, 80.0 * k, 30.0 * k);
    let close_hov = st.is_hovered(HitId::EditorCloseIconPicker);
    draw_button_v2(
        pm,
        &mut st.text,
        close_r,
        "Done",
        Some("check"),
        ButtonVariant::Primary,
        ControlState {
            hovered: close_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(close_r, HitId::EditorCloseIconPicker, true);

    let sr = FRect::new(mx + 20.0 * k, my + 52.0 * k, mw - 180.0 * k, 34.0 * k);
    draw_input_field(pm, sr, 8.0 * k, false, k, tok);
    st.edit_rects.push((EditId::IconSearch, sr));

    let custom_r = FRect::new(mx + mw - 150.0 * k, my + 52.0 * k, 130.0 * k, 34.0 * k);
    let custom_hov = st.is_hovered(HitId::EditorBrowseCustomIcon);
    draw_button_v2(
        pm,
        &mut st.text,
        custom_r,
        "Import PNG/ICO",
        Some("file"),
        ButtonVariant::Secondary,
        ControlState {
            hovered: custom_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(custom_r, HitId::EditorBrowseCustomIcon, true);

    st.text.draw_left(
        pm,
        "Custom import supports PNG and ICO with transparency (max 4096×4096). Press Esc to cancel without saving.",
        mx + 20.0 * k,
        my + 96.0 * k,
        ts.meta,
        mw - 40.0 * k,
        tok.text_muted,
        0.92,
    );

    let mut cx = mx + 20.0 * k;
    let cy = my + 114.0 * k;
    for (ci, (cat_name, _)) in ICON_CATEGORIES.iter().enumerate() {
        let cw = st.text.width(cat_name, ts.label) + 20.0 * k;
        let cr = FRect::new(cx, cy, cw, 26.0 * k);
        let id = HitId::EditorIconCategory(ci);
        let sel = st.icon_category == ci;
        let c_hov = st.is_hovered(id);
        draw_button_v2(
            pm,
            &mut st.text,
            cr,
            cat_name,
            None,
            if sel {
                ButtonVariant::SoftAccent
            } else {
                ButtonVariant::Ghost
            },
            ControlState {
                hovered: c_hov,
                selected: sel,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(cr, id, true);
        cx += cw + 6.0 * k;
    }

    let q = st.icon_search.trim().to_ascii_lowercase();
    let all_icons = vector_icons::all_vector_icons();
    let (_, cat_list) = ICON_CATEGORIES[st.icon_category.min(ICON_CATEGORIES.len() - 1)];
    let filtered: Vec<(usize, &str, &str)> = all_icons
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            let cat_ok = cat_list.is_empty() || cat_list.contains(&m.id);
            let q_ok = q.is_empty()
                || m.id.contains(&q)
                || m.label.to_ascii_lowercase().contains(&q)
                || m.keywords.contains(&q);
            cat_ok && q_ok
        })
        .map(|(i, m)| (i, m.id, m.label))
        .collect();

    let gx0 = mx + 20.0 * k;
    let gy0 = my + 152.0 * k;
    let cols = 7;
    let cell = 80.0 * k;
    let cgap = 8.0 * k;
    let cur_ic_id = st.current_slice().and_then(|s| match &s.icon {
        Some(IconRef::Builtin { name }) => Some(name.clone()),
        _ => None,
    });

    for (vi, (orig_idx, name, label)) in filtered.iter().enumerate().take(28) {
        let col = vi % cols;
        let row = vi / cols;
        let ir = FRect::new(
            gx0 + col as f32 * (cell + cgap),
            gy0 + row as f32 * (cell + cgap),
            cell,
            cell,
        );
        let id = HitId::EditorPickVectorIcon(*orig_idx);
        let sel = cur_ic_id.as_deref() == Some(*name);
        draw_panel(
            pm,
            ir,
            10.0 * k,
            st.is_hovered(id) || sel,
            sel,
            false,
            k,
            tok,
        );
        vector_icons::draw_vector_icon(
            pm,
            name,
            ir.x + cell * 0.5,
            ir.y + 28.0 * k,
            22.0 * k,
            if sel { tok.accent } else { tok.text_primary },
            1.0,
        );
        st.text.draw(
            pm,
            label,
            ir.x + cell * 0.5,
            ir.y + 58.0 * k,
            ts.meta,
            cell - 8.0 * k,
            tok.text_muted,
            0.92,
        );
        st.register_hit(ir, id, true);
    }
}
