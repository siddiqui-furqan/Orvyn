use super::pages_appearance::slider_fraction;
use super::state::{EditId, HitId, RecordTarget, SliderKind, V2State};
use crate::config::{
    self, CenterAction, FullscreenPolicy, SelectionMode, Trigger, WorkspaceSwitchMode,
};
use crate::hotkeys;
use crate::ui_design::{
    draw_badge, draw_button_v2, draw_floating_sheet, draw_glass_pill, draw_group_heading,
    draw_input_field, draw_segmented_v2, draw_shortcut_pills, draw_slider_v2, draw_toggle_v2,
    BadgeTone, ButtonVariant, ControlState, ThemeTokens, TypeScale,
};
use crate::ui_theme::FRect;
use std::path::PathBuf;
use tiny_skia::Pixmap;

pub fn render_input(
    pm: &mut Pixmap,
    st: &mut V2State,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let ts = TypeScale::scaled(k);
    let col_w = w.min(900.0 * k);
    let sx = x + (w - col_w) * 0.5;
    let mut cy = y + 4.0 * k;

    st.text.draw_heading_left(
        pm,
        "Input & Shortcuts",
        sx,
        cy + 12.0 * k,
        ts.page_title,
        col_w,
        tok.text_primary,
        0.98,
    );
    st.text.draw_left(
        pm,
        "Configure how you summon and navigate the radial wheel.",
        sx,
        cy + 38.0 * k,
        ts.supporting,
        col_w,
        tok.text_secondary,
        0.92,
    );
    cy += 64.0 * k;

    // 1. Activation Input
    cy = draw_group_heading(
        pm,
        &mut st.text,
        sx,
        cy,
        col_w,
        "Activation Trigger",
        Some("Hold this trigger to summon the radial wheel. Left and right clicks stay normal."),
        k,
        tok,
    );

    let active_trigger_label = match st.cfg.trigger {
        Trigger::Middle => "Middle Mouse (Default)",
        Trigger::ShiftRight => "Shift + Right Hold",
        Trigger::XButton1 => "Custom: Side Button Back (X1)",
        Trigger::XButton2 => "Custom: Side Button Forward (X2)",
    };

    // Primary widely-available triggers + Custom Trigger recorder
    let mut tx = sx;
    for (trig, label) in [
        (Trigger::Middle, "Middle Mouse"),
        (Trigger::ShiftRight, "Shift + Right Hold"),
    ] {
        let tw = st.text.width_role(1, label, ts.supporting) + 30.0 * k;
        let tr = FRect::new(tx, cy, tw, 34.0 * k);
        let id = HitId::InputTrigger(trig);
        let sel = st.cfg.trigger == trig && !st.recording_custom_trigger;
        let hov = st.is_hovered(id);
        draw_glass_pill(pm, tr, sel, hov, k, tok);
        st.text.draw_heading(
            pm,
            label,
            tr.x + tr.w * 0.5,
            tr.y + tr.h * 0.5,
            ts.supporting,
            tw - 14.0 * k,
            if sel {
                tok.text_primary
            } else {
                tok.text_secondary
            },
            0.96,
        );
        st.register_hit(tr, id, true);
        tx += tw + 10.0 * k;
    }

    let is_custom_active = matches!(st.cfg.trigger, Trigger::XButton1 | Trigger::XButton2);
    let custom_lbl = if st.recording_custom_trigger {
        "Press button... (Esc cancels)"
    } else if is_custom_active {
        active_trigger_label
    } else {
        "Custom Trigger..."
    };
    let cw = (st.text.width_role(1, custom_lbl, ts.supporting) + 30.0 * k).max(146.0 * k);
    let cr = FRect::new(tx, cy, cw, 34.0 * k);
    let cid = HitId::InputRecordCustomTrigger;
    let c_hov = st.is_hovered(cid);
    draw_button_v2(
        pm,
        &mut st.text,
        cr,
        custom_lbl,
        None,
        if st.recording_custom_trigger {
            ButtonVariant::Primary
        } else if is_custom_active {
            ButtonVariant::SoftAccent
        } else {
            ButtonVariant::Secondary
        },
        ControlState {
            hovered: c_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(cr, cid, true);

    if st.cfg.trigger != Trigger::Middle
        || st.cfg.settings.hold_ms != 180
        || (st.cfg.settings.flick_px - 26.0).abs() > 0.5
    {
        let rst_r = FRect::new(sx + col_w - 146.0 * k, cy, 146.0 * k, 34.0 * k);
        let rst_hov = st.is_hovered(HitId::InputRestoreDefaultTrigger);
        draw_button_v2(
            pm,
            &mut st.text,
            rst_r,
            "Restore Default",
            Some("refresh"),
            ButtonVariant::Ghost,
            ControlState {
                hovered: rst_hov,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(rst_r, HitId::InputRestoreDefaultTrigger, true);
    }
    cy += 42.0 * k;

    let trig_summary = if st.recording_custom_trigger {
        "Click Middle Mouse, Shift + Right Click, or an optional mouse side button (X1/X2) inside the test area below.".to_string()
    } else {
        format!("Selected trigger: {active_trigger_label}. Side buttons are only required if you assign one via Custom Trigger.")
    };
    st.text.draw_left(
        pm,
        &trig_summary,
        sx,
        cy + 6.0 * k,
        ts.meta,
        col_w,
        if st.recording_custom_trigger { tok.accent } else { tok.text_muted },
        0.92,
    );
    cy += 22.0 * k;

    // Trigger Test Strip
    let test_r = FRect::new(sx, cy, col_w, 44.0 * k);
    draw_floating_sheet(
        pm,
        test_r,
        12.0 * k,
        if tok.dark { 0.58 } else { 0.84 },
        st.trigger_test_msg.is_some() || st.recording_custom_trigger,
        k,
        tok,
    );
    let pad_msg = if st.recording_custom_trigger {
        "Recording Custom Trigger — press a supported mouse button here (Esc cancels)"
    } else {
        st.trigger_test_msg.as_deref().unwrap_or(
            "Trigger Test Area: press your selected trigger here to verify detection",
        )
    };
    st.text.draw(
        pm,
        pad_msg,
        test_r.x + test_r.w * 0.5,
        test_r.y + test_r.h * 0.5,
        ts.supporting,
        test_r.w - 28.0 * k,
        if st.trigger_test_msg.is_some() || st.recording_custom_trigger {
            tok.accent
        } else {
            tok.text_secondary
        },
        0.95,
    );
    st.trigger_test_rect = Some(test_r);
    cy += 64.0 * k;

    // 2. Gesture & Selection Behavior
    cy = draw_group_heading(
        pm,
        &mut st.text,
        sx,
        cy,
        col_w,
        "Gesture & Selection",
        None,
        k,
        tok,
    );

    let lbl_w = 180.0 * k;
    let val_w = 70.0 * k;
    let slider_x = sx + lbl_w;
    let slider_w = col_w - lbl_w - val_w - 12.0 * k;

    st.text.draw_left(
        pm,
        "Hold Duration",
        sx,
        cy + 9.0 * k,
        ts.body,
        lbl_w,
        tok.text_primary,
        0.96,
    );
    st.text.draw_mono_left(
        pm,
        &format!("{} ms", st.cfg.settings.hold_ms),
        sx + col_w - val_w,
        cy + 9.0 * k,
        ts.supporting,
        val_w,
        tok.text_secondary,
        0.94,
    );
    let hold_r = FRect::new(slider_x, cy, slider_w, 18.0 * k);
    draw_slider_v2(
        pm,
        hold_r,
        slider_fraction(&st.cfg, SliderKind::HoldMs),
        ControlState {
            hovered: st.is_hovered(HitId::Slider(SliderKind::HoldMs)),
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(hold_r, HitId::Slider(SliderKind::HoldMs), true);
    cy += 40.0 * k;

    st.text.draw_left(
        pm,
        "Flick Threshold",
        sx,
        cy + 9.0 * k,
        ts.body,
        lbl_w,
        tok.text_primary,
        0.96,
    );
    st.text.draw_mono_left(
        pm,
        &format!("{} px", st.cfg.settings.flick_px as i32),
        sx + col_w - val_w,
        cy + 9.0 * k,
        ts.supporting,
        val_w,
        tok.text_secondary,
        0.94,
    );
    let flick_r = FRect::new(slider_x, cy, slider_w, 18.0 * k);
    draw_slider_v2(
        pm,
        flick_r,
        slider_fraction(&st.cfg, SliderKind::FlickPx),
        ControlState {
            hovered: st.is_hovered(HitId::Slider(SliderKind::FlickPx)),
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(flick_r, HitId::Slider(SliderKind::FlickPx), true);
    cy += 48.0 * k;

    st.text.draw_left(
        pm,
        "Selection Mode",
        sx,
        cy + 16.0 * k,
        ts.body,
        lbl_w,
        tok.text_primary,
        0.96,
    );
    let sel_idx = match st.cfg.settings.selection_mode {
        SelectionMode::Direction => 0,
        SelectionMode::Pointer => 1,
    };
    let seg_r = FRect::new(slider_x, cy, 340.0 * k, 34.0 * k);
    let hov_s = [0, 1]
        .iter()
        .position(|i| st.is_hovered(HitId::InputSelectionMode(*i)));
    draw_segmented_v2(
        pm,
        &mut st.text,
        seg_r,
        &["Direction (Flick)", "Pointer (Hover)"],
        sel_idx,
        hov_s,
        false,
        k,
        tok,
    );
    st.register_hit(
        FRect::new(seg_r.x, seg_r.y, seg_r.w * 0.5, seg_r.h),
        HitId::InputSelectionMode(0),
        true,
    );
    st.register_hit(
        FRect::new(seg_r.x + seg_r.w * 0.5, seg_r.y, seg_r.w * 0.5, seg_r.h),
        HitId::InputSelectionMode(1),
        true,
    );
    cy += 48.0 * k;

    st.text.draw_left(
        pm,
        "Fullscreen Apps",
        sx,
        cy + 16.0 * k,
        ts.body,
        lbl_w,
        tok.text_primary,
        0.96,
    );
    let fs_idx = match st.cfg.settings.fullscreen_policy {
        FullscreenPolicy::Allow => 0,
        FullscreenPolicy::SuppressFullscreen => 1,
        FullscreenPolicy::SuppressGames => 2,
    };
    let fs_r = FRect::new(slider_x, cy, (col_w - lbl_w).min(450.0 * k), 34.0 * k);
    let hov_fs = [0, 1, 2]
        .iter()
        .position(|i| st.is_hovered(HitId::InputFullscreenPolicy(*i)));
    draw_segmented_v2(
        pm,
        &mut st.text,
        fs_r,
        &["Allow Everywhere", "Pause Fullscreen", "Pause Games"],
        fs_idx,
        hov_fs,
        false,
        k,
        tok,
    );
    for i in 0..3 {
        st.register_hit(
            FRect::new(
                fs_r.x + i as f32 * (fs_r.w / 3.0),
                fs_r.y,
                fs_r.w / 3.0,
                fs_r.h,
            ),
            HitId::InputFullscreenPolicy(i),
            true,
        );
    }
    cy += 64.0 * k;

    // 3. Keyboard Summoning & Center Hub
    cy = draw_group_heading(
        pm,
        &mut st.text,
        sx,
        cy,
        col_w,
        "Keyboard Summon & Center Hub",
        Some("Windows reserves system combinations such as Win+L and Ctrl+Shift+Esc."),
        k,
        tok,
    );

    st.text.draw_left(
        pm,
        "Keyboard Hotkey",
        sx,
        cy + 16.0 * k,
        ts.body,
        lbl_w,
        tok.text_primary,
        0.96,
    );
    let rec_wk = st.recording == Some(RecordTarget::WheelHotkey);
    if rec_wk {
        st.text.draw_left(
            pm,
            "Press shortcut... (Esc alone cancels)",
            slider_x,
            cy + 16.0 * k,
            ts.supporting,
            240.0 * k,
            tok.accent,
            0.98,
        );
    } else if let Some(hk) = &st.cfg.settings.wheel_hotkey {
        draw_shortcut_pills(pm, &mut st.text, slider_x, cy + 16.0 * k, hk, k, tok);
    } else {
        st.text.draw_left(
            pm,
            "Not assigned",
            slider_x,
            cy + 16.0 * k,
            ts.supporting,
            120.0 * k,
            tok.text_muted,
            0.9,
        );
    }
    let rec_r = FRect::new(sx + col_w - 186.0 * k, cy, 114.0 * k, 32.0 * k);
    let rec_hov = st.is_hovered(HitId::InputRecordWheelHotkey);
    draw_button_v2(
        pm,
        &mut st.text,
        rec_r,
        if rec_wk { "Listening..." } else { "Record Key" },
        None,
        if rec_wk {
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
    st.register_hit(rec_r, HitId::InputRecordWheelHotkey, true);

    let clr_r = FRect::new(sx + col_w - 64.0 * k, cy, 64.0 * k, 32.0 * k);
    let clr_hov = st.is_hovered(HitId::InputClearWheelHotkey);
    draw_button_v2(
        pm,
        &mut st.text,
        clr_r,
        "Clear",
        None,
        ButtonVariant::Ghost,
        ControlState {
            hovered: clr_hov,
            disabled: st.cfg.settings.wheel_hotkey.is_none(),
            ..ControlState::normal()
        },
        k,
        tok,
    );
    if st.cfg.settings.wheel_hotkey.is_some() {
        st.register_hit(clr_r, HitId::InputClearWheelHotkey, true);
    }
    cy += 44.0 * k;

    let hk_plan = hotkeys::plan_hotkeys(&st.cfg);
    if !hk_plan.1.is_empty() {
        draw_badge(
            pm,
            &mut st.text,
            sx,
            cy,
            &hk_plan.1[0],
            BadgeTone::Danger,
            k,
            tok,
        );
        cy += 28.0 * k;
    }

    st.text.draw_left(
        pm,
        "Center Hub Action",
        sx,
        cy + 16.0 * k,
        ts.body,
        lbl_w,
        tok.text_primary,
        0.96,
    );
    let c_idx = match st.cfg.settings.center_action {
        CenterAction::Cancel => 0,
        CenterAction::WorkspacePicker => 1,
        CenterAction::None => 2,
        CenterAction::Shortcut { .. } => 3,
        CenterAction::Launch { .. }
        | CenterAction::OpenTarget { .. }
        | CenterAction::Url { .. } => 4,
    };
    let c_r = FRect::new(slider_x, cy, (col_w - lbl_w).min(520.0 * k), 34.0 * k);
    let hov_c = [0, 1, 2, 3, 4]
        .iter()
        .position(|i| st.is_hovered(HitId::InputCenterAction(*i)));
    draw_segmented_v2(
        pm,
        &mut st.text,
        c_r,
        &["Cancel", "Picker", "None", "Shortcut", "URL / App"],
        c_idx,
        hov_c,
        false,
        k,
        tok,
    );
    for i in 0..5 {
        st.register_hit(
            FRect::new(c_r.x + i as f32 * (c_r.w / 5.0), c_r.y, c_r.w / 5.0, c_r.h),
            HitId::InputCenterAction(i),
            true,
        );
    }
    cy += 48.0 * k;

    match &st.cfg.settings.center_action {
        CenterAction::Shortcut { chord } => {
            let rec_cs = st.recording == Some(RecordTarget::CenterShortcut);
            st.text.draw_left(
                pm,
                "Center Shortcut",
                sx,
                cy + 16.0 * k,
                ts.supporting,
                lbl_w,
                tok.text_secondary,
                0.95,
            );
            if rec_cs {
                st.text.draw_left(
                    pm,
                    "Press key combination...",
                    slider_x,
                    cy + 16.0 * k,
                    ts.supporting,
                    200.0 * k,
                    tok.accent,
                    0.98,
                );
            } else {
                draw_shortcut_pills(pm, &mut st.text, slider_x, cy + 16.0 * k, chord, k, tok);
            }
            let rbtn = FRect::new(sx + col_w - 130.0 * k, cy, 130.0 * k, 32.0 * k);
            let rbtn_hov = st.is_hovered(HitId::InputRecordCenterShortcut);
            draw_button_v2(
                pm,
                &mut st.text,
                rbtn,
                if rec_cs { "Listening..." } else { "Record Key" },
                None,
                if rec_cs {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                },
                ControlState {
                    hovered: rbtn_hov,
                    ..ControlState::normal()
                },
                k,
                tok,
            );
            st.register_hit(rbtn, HitId::InputRecordCenterShortcut, true);
            cy += 46.0 * k;
        }
        CenterAction::Launch { .. }
        | CenterAction::OpenTarget { .. }
        | CenterAction::Url { .. } => {
            st.text.draw_left(
                pm,
                "Center Target",
                sx,
                cy + 16.0 * k,
                ts.supporting,
                lbl_w,
                tok.text_secondary,
                0.95,
            );
            let cr = FRect::new(slider_x, cy, (col_w - lbl_w).min(420.0 * k), 34.0 * k);
            draw_input_field(pm, cr, 8.0 * k, false, k, tok);
            st.edit_rects.push((EditId::CenterTarget, cr));
            cy += 46.0 * k;
        }
        _ => {}
    }

    st.text.draw_left(
        pm,
        "Workspace Switching",
        sx,
        cy + 16.0 * k,
        ts.body,
        lbl_w,
        tok.text_primary,
        0.96,
    );
    let ws_idx = match st.cfg.settings.workspace_switch_mode {
        WorkspaceSwitchMode::Hotkeys => 0,
        WorkspaceSwitchMode::Picker => 1,
    };
    let ws_r = FRect::new(slider_x, cy, 300.0 * k, 34.0 * k);
    let hov_ws = [0, 1]
        .iter()
        .position(|i| st.is_hovered(HitId::InputWorkspaceSwitchMode(*i)));
    draw_segmented_v2(
        pm,
        &mut st.text,
        ws_r,
        &["Hotkeys", "Visual Picker"],
        ws_idx,
        hov_ws,
        false,
        k,
        tok,
    );
    st.register_hit(
        FRect::new(ws_r.x, ws_r.y, ws_r.w * 0.5, ws_r.h),
        HitId::InputWorkspaceSwitchMode(0),
        true,
    );
    st.register_hit(
        FRect::new(ws_r.x + ws_r.w * 0.5, ws_r.y, ws_r.w * 0.5, ws_r.h),
        HitId::InputWorkspaceSwitchMode(1),
        true,
    );
    cy += 52.0 * k;

    // Advanced compatibility toggle (consistent settings row)
    let row_r = FRect::new(sx, cy, col_w, 58.0 * k);
    draw_floating_sheet(pm, row_r, 12.0 * k, if tok.dark { 0.62 } else { 0.88 }, false, k, tok);
    st.text.draw_heading_left(
        pm,
        "Accept injected mouse events",
        row_r.x + 16.0 * k,
        row_r.y + 20.0 * k,
        ts.body,
        row_r.w - 92.0 * k,
        tok.text_primary,
        0.96,
    );
    st.text.draw_left(
        pm,
        "Helpful for virtual mice, remote desktop tools, or pen drivers.",
        row_r.x + 16.0 * k,
        row_r.y + 40.0 * k,
        ts.supporting,
        row_r.w - 92.0 * k,
        tok.text_secondary,
        0.92,
    );
    let inj_r = FRect::new(row_r.x + row_r.w - 60.0 * k, row_r.y + 17.0 * k, 44.0 * k, 24.0 * k);
    let inj_hit = FRect::new(inj_r.x - 6.0 * k, inj_r.y - 6.0 * k, inj_r.w + 12.0 * k, inj_r.h + 12.0 * k);
    draw_toggle_v2(
        pm,
        inj_r,
        st.cfg.settings.allow_injected,
        ControlState {
            hovered: st.is_hovered(HitId::InputToggleAllowInjected),
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(inj_hit, HitId::InputToggleAllowInjected, true);

    let _ = PathBuf::new();
    let _ = config::validate_action_url;
    cy + 72.0 * k
}
