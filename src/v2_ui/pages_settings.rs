use super::state::{HitId, V2State};
use crate::config::{self, StorageKind};
use crate::ui_design::{
    draw_badge, draw_button_v2, draw_floating_sheet, draw_group_heading, draw_status_badge,
    draw_toggle_v2, draw_tonal_row, BadgeTone, ButtonVariant, ControlState, ThemeTokens, TypeScale,
};
use crate::ui_theme::FRect;
use tiny_skia::Pixmap;

pub fn render_settings(
    pm: &mut Pixmap,
    st: &mut V2State,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let ts = TypeScale::scaled(k);
    let col_w = w.min(860.0 * k);
    let sx = x + (w - col_w) * 0.5;
    let mut cy = y + 4.0 * k;

    st.text.draw_heading_left(
        pm,
        "Preferences",
        sx,
        cy + 12.0 * k,
        ts.page_title,
        col_w,
        tok.text_primary,
        0.98,
    );
    st.text.draw_left(
        pm,
        "Startup, configuration storage, and recovery options.",
        sx,
        cy + 38.0 * k,
        ts.supporting,
        col_w,
        tok.text_secondary,
        0.92,
    );
    cy += 64.0 * k;

    // 1. Startup & Lifecycle
    cy = draw_group_heading(
        pm,
        &mut st.text,
        sx,
        cy,
        col_w,
        "Startup & Lifecycle",
        None,
        k,
        tok,
    );

    let row_h = 56.0 * k;
    let r1 = FRect::new(sx, cy, col_w, row_h);
    let auto_hov = st.is_hovered(HitId::SettingsToggleAutostart);
    draw_tonal_row(pm, r1, auto_hov, false, true, k, tok);
    st.text.draw_heading_left(
        pm,
        "Start with Windows",
        sx + 12.0 * k,
        cy + 20.0 * k,
        ts.body,
        col_w - 90.0 * k,
        tok.text_primary,
        0.98,
    );
    st.text.draw_left(
        pm,
        "Launch Orvyn silently into the tray when signing in.",
        sx + 12.0 * k,
        cy + 39.0 * k,
        ts.supporting,
        col_w - 90.0 * k,
        tok.text_muted,
        0.92,
    );
    let auto_r = FRect::new(
        sx + col_w - 58.0 * k,
        cy + (row_h - 24.0 * k) * 0.5,
        44.0 * k,
        24.0 * k,
    );
    draw_toggle_v2(
        pm,
        auto_r,
        st.autostart,
        ControlState {
            hovered: auto_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(auto_r, HitId::SettingsToggleAutostart, true);
    cy += row_h + 2.0 * k;

    let r2 = FRect::new(sx, cy, col_w, row_h);
    let show_hov = st.is_hovered(HitId::SettingsToggleShowOnLaunch);
    draw_tonal_row(pm, r2, show_hov, false, true, k, tok);
    st.text.draw_heading_left(
        pm,
        "Open Orvyn window on launch",
        sx + 12.0 * k,
        cy + 20.0 * k,
        ts.body,
        col_w - 90.0 * k,
        tok.text_primary,
        0.98,
    );
    st.text.draw_left(
        pm,
        "Show Home automatically instead of starting minimized in the tray.",
        sx + 12.0 * k,
        cy + 39.0 * k,
        ts.supporting,
        col_w - 90.0 * k,
        tok.text_muted,
        0.92,
    );
    let show_r = FRect::new(
        sx + col_w - 58.0 * k,
        cy + (row_h - 24.0 * k) * 0.5,
        44.0 * k,
        24.0 * k,
    );
    draw_toggle_v2(
        pm,
        show_r,
        st.cfg.settings.show_dashboard_on_launch,
        ControlState {
            hovered: show_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(show_r, HitId::SettingsToggleShowOnLaunch, true);
    cy += row_h + 2.0 * k;

    let r3 = FRect::new(sx, cy, col_w, row_h);
    let quit_hov = st.is_hovered(HitId::SettingsQuit);
    draw_tonal_row(pm, r3, false, false, false, k, tok);
    st.text.draw_heading_left(
        pm,
        "Background process",
        sx + 12.0 * k,
        cy + 20.0 * k,
        ts.body,
        col_w - 160.0 * k,
        tok.text_primary,
        0.98,
    );
    st.text.draw_left(
        pm,
        "Closing this window minimizes Orvyn to the system tray.",
        sx + 12.0 * k,
        cy + 39.0 * k,
        ts.supporting,
        col_w - 160.0 * k,
        tok.text_muted,
        0.92,
    );
    let quit_r = FRect::new(
        sx + col_w - 126.0 * k,
        cy + (row_h - 32.0 * k) * 0.5,
        114.0 * k,
        32.0 * k,
    );
    draw_button_v2(
        pm,
        &mut st.text,
        quit_r,
        "Quit Orvyn",
        Some("close"),
        ButtonVariant::Danger,
        ControlState {
            hovered: quit_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(quit_r, HitId::SettingsQuit, true);
    cy += row_h + 26.0 * k;

    // 2. Storage & Configuration
    let st_info = config::storage_info();
    let cfg_path = config::config_path();
    let err_count = st.cfg.validate().len();

    cy = draw_group_heading(
        pm,
        &mut st.text,
        sx,
        cy,
        col_w,
        "Storage & Configuration",
        None,
        k,
        tok,
    );

    let sheet_h = 128.0 * k;
    let sheet_r = FRect::new(sx, cy, col_w, sheet_h);
    draw_floating_sheet(
        pm,
        sheet_r,
        14.0 * k,
        if tok.dark { 0.62 } else { 0.85 },
        false,
        k,
        tok,
    );
    let pad = 18.0 * k;
    let mode_lbl = match st_info.kind {
        StorageKind::Portable => "Portable Mode",
        StorageKind::Installed => "Installed Mode",
    };
    let bw = draw_badge(
        pm,
        &mut st.text,
        sx + pad,
        cy + 26.0 * k,
        mode_lbl,
        BadgeTone::Accent,
        k,
        tok,
    );
    let health_lbl = if err_count > 0 {
        format!("{err_count} issue(s)")
    } else {
        "Valid configuration".to_string()
    };
    draw_status_badge(
        pm,
        &mut st.text,
        sx + pad + bw + 10.0 * k,
        cy + 26.0 * k,
        &health_lbl,
        if err_count > 0 {
            BadgeTone::Warning
        } else {
            BadgeTone::Success
        },
        true,
        k,
        tok,
    );

    let reload_r = FRect::new(
        sx + col_w - pad - 252.0 * k,
        cy + 16.0 * k,
        120.0 * k,
        32.0 * k,
    );
    let reload_hov = st.is_hovered(HitId::SettingsReloadConfig);
    draw_button_v2(
        pm,
        &mut st.text,
        reload_r,
        "Reload",
        Some("refresh"),
        ButtonVariant::Secondary,
        ControlState {
            hovered: reload_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(reload_r, HitId::SettingsReloadConfig, true);

    let open_r = FRect::new(
        sx + col_w - pad - 124.0 * k,
        cy + 16.0 * k,
        124.0 * k,
        32.0 * k,
    );
    let open_hov = st.is_hovered(HitId::SettingsOpenConfigFolder);
    draw_button_v2(
        pm,
        &mut st.text,
        open_r,
        "Open Folder",
        Some("folder"),
        ButtonVariant::Secondary,
        ControlState {
            hovered: open_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(open_r, HitId::SettingsOpenConfigFolder, true);

    st.text.draw_mono_left(
        pm,
        &cfg_path.to_string_lossy(),
        sx + pad,
        cy + 66.0 * k,
        ts.supporting,
        col_w - pad * 2.0,
        tok.text_primary,
        0.92,
    );
    st.text.draw_mono_left(
        pm,
        &format!(
            "Memory: {:.1} MB working set, {:.1} MB private",
            st.mem_info.working_set_mb, st.mem_info.private_mb
        ),
        sx + pad,
        cy + 98.0 * k,
        ts.meta,
        col_w - pad * 2.0,
        tok.text_muted,
        0.90,
    );
    cy += sheet_h + 26.0 * k;

    // 3. Recovery
    cy = draw_group_heading(pm, &mut st.text, sx, cy, col_w, "Recovery", None, k, tok);
    let rec_r = FRect::new(sx, cy, col_w, row_h);
    draw_tonal_row(pm, rec_r, false, false, false, k, tok);
    st.text.draw_heading_left(
        pm,
        "Reset or restore defaults",
        sx + 12.0 * k,
        cy + 20.0 * k,
        ts.body,
        col_w - 190.0 * k,
        tok.text_primary,
        0.98,
    );
    st.text.draw_left(
        pm,
        "Revert preferences or restore factory settings.",
        sx + 12.0 * k,
        cy + 39.0 * k,
        ts.supporting,
        col_w - 190.0 * k,
        tok.text_muted,
        0.92,
    );
    let tog_adv = FRect::new(
        sx + col_w - 156.0 * k,
        cy + (row_h - 32.0 * k) * 0.5,
        144.0 * k,
        32.0 * k,
    );
    let tog_hov = st.is_hovered(HitId::SettingsToggleAdvanced);
    draw_button_v2(
        pm,
        &mut st.text,
        tog_adv,
        if st.show_advanced_settings {
            "Hide Options"
        } else {
            "Show Options"
        },
        None,
        ButtonVariant::Secondary,
        ControlState {
            hovered: tog_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(tog_adv, HitId::SettingsToggleAdvanced, true);
    cy += row_h + 8.0 * k;

    if st.show_advanced_settings {
        let rst_sec = FRect::new(sx + 12.0 * k, cy, 196.0 * k, 36.0 * k);
        let rst_hov = st.is_hovered(HitId::SettingsResetSection);
        draw_button_v2(
            pm,
            &mut st.text,
            rst_sec,
            "Reset General Settings",
            Some("refresh"),
            ButtonVariant::Secondary,
            ControlState {
                hovered: rst_hov,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(rst_sec, HitId::SettingsResetSection, true);

        let rst_all = FRect::new(rst_sec.x + rst_sec.w + 12.0 * k, cy, 204.0 * k, 36.0 * k);
        let all_hov = st.is_hovered(HitId::SettingsRestoreAll);
        draw_button_v2(
            pm,
            &mut st.text,
            rst_all,
            "Restore Factory Defaults",
            Some("trash"),
            ButtonVariant::Danger,
            ControlState {
                hovered: all_hov,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(rst_all, HitId::SettingsRestoreAll, true);
        cy += 52.0 * k;
    }

    cy + 20.0 * k
}
