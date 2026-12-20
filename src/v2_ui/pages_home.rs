use super::preview::draw_wheel_preview;
use super::state::{HitId, V2State};
use crate::config::{self, APP_VERSION};
use crate::render::{round_rect_path, solid};
use crate::ui_design::{
    draw_ambient_canvas_glow, draw_button_v2, draw_floating_dock, draw_floating_sheet,
    draw_glass_pill, draw_separator, draw_soft_shadow, mix_rgb, ButtonVariant, ControlState,
    ThemeTokens, TypeScale,
};
use crate::ui_theme::FRect;
use crate::vector_icons;
use tiny_skia::{FillRule, Pixmap, Stroke, Transform};

pub fn render_home(
    pm: &mut Pixmap,
    st: &mut V2State,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let ts = TypeScale::scaled(k);
    let avail_h = (pm.height() as f32 - (y + st.scroll_y) - 32.0 * k).max(460.0 * k);
    let ws = st.active_ws().clone();
    let ws_accent = ws
        .accent
        .as_deref()
        .and_then(config::parse_hex_rgb)
        .unwrap_or(tok.accent);

    // --- 1. Clean Inline Telemetry Strip (no pill clutter) ---
    let bar_h = 28.0 * k;
    let engine_lbl = if st.hook_error.is_some() {
        "Hook Warning"
    } else if st.hook_enabled {
        "Engine Active"
    } else {
        "Engine Paused"
    };
    let engine_col = if st.hook_error.is_some() {
        tok.danger
    } else if st.hook_enabled {
        tok.success
    } else {
        tok.warning
    };
    let dirty = st.has_unsaved_changes();
    let cfg_lbl = if dirty { "Unsaved" } else { "Saved" };
    let slices_lbl = format!("{} slices", ws.slices.len());

    let w_eng = st.text.width_role(1, engine_lbl, ts.supporting) + 22.0 * k;
    let w_ws = st.text.width_role(1, &ws.name, ts.supporting) + 22.0 * k;
    let w_sl = st.text.width(&slices_lbl, ts.supporting) + 8.0 * k;
    let w_cfg = st.text.width(cfg_lbl, ts.supporting) + 8.0 * k;
    let sep_w = 24.0 * k;

    let row_w = w_eng + w_ws + w_sl + w_cfg + sep_w * 3.0;
    let mut px = x + (w - row_w).max(0.0) * 0.5;
    let py = y;
    let mid_y = py + bar_h * 0.5;

    // Engine Status (clickable inline toggle)
    let eng_r = FRect::new(px, py, w_eng, bar_h);
    let eng_hov = st.is_hovered(HitId::HomeToggleWheel);
    if eng_hov {
        draw_glass_pill(pm, eng_r, false, true, k, tok);
    }
    if let Some(dp) = round_rect_path(
        eng_r.x + 4.0 * k,
        mid_y - 4.0 * k,
        8.0 * k,
        8.0 * k,
        4.0 * k,
    ) {
        pm.fill_path(
            &dp,
            &solid(engine_col, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    st.text.draw_heading_left(
        pm,
        engine_lbl,
        eng_r.x + 17.0 * k,
        mid_y,
        ts.supporting,
        w_eng - 18.0 * k,
        tok.text_primary,
        0.96,
    );
    st.register_hit(eng_r, HitId::HomeToggleWheel, true);
    st.register_tooltip(eng_r, "Click to pause or resume mouse trigger");
    px += w_eng;

    st.text.draw(
        pm,
        "•",
        px + sep_w * 0.5,
        mid_y,
        ts.supporting,
        sep_w,
        tok.text_muted,
        0.7,
    );
    px += sep_w;

    // Active Workspace (clickable link to Workspaces)
    let ws_r = FRect::new(px, py, w_ws, bar_h);
    let ws_hov = st.is_hovered(HitId::HomeOpenWorkspaces);
    if ws_hov {
        draw_glass_pill(pm, ws_r, false, true, k, tok);
    }
    if let Some(dp) = round_rect_path(ws_r.x + 4.0 * k, mid_y - 4.0 * k, 8.0 * k, 8.0 * k, 4.0 * k)
    {
        pm.fill_path(
            &dp,
            &solid(ws_accent, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    st.text.draw_heading_left(
        pm,
        &ws.name,
        ws_r.x + 17.0 * k,
        mid_y,
        ts.supporting,
        w_ws - 18.0 * k,
        tok.text_primary,
        0.96,
    );
    st.register_hit(ws_r, HitId::HomeOpenWorkspaces, true);
    px += w_ws;

    st.text.draw(
        pm,
        "•",
        px + sep_w * 0.5,
        mid_y,
        ts.supporting,
        sep_w,
        tok.text_muted,
        0.7,
    );
    px += sep_w;

    st.text.draw_left(
        pm,
        &slices_lbl,
        px + 4.0 * k,
        mid_y,
        ts.supporting,
        w_sl,
        tok.text_secondary,
        0.92,
    );
    px += w_sl;

    st.text.draw(
        pm,
        "•",
        px + sep_w * 0.5,
        mid_y,
        ts.supporting,
        sep_w,
        tok.text_muted,
        0.7,
    );
    px += sep_w;

    st.text.draw_left(
        pm,
        cfg_lbl,
        px + 4.0 * k,
        mid_y,
        ts.supporting,
        w_cfg,
        if dirty { tok.warning } else { tok.text_muted },
        0.92,
    );

    // --- 2. Hero Radial Wheel Stage (Unmistakable Centerpiece) ---
    let stage_top = py + bar_h + 8.0 * k;
    let ws_strip_h = 28.0 * k;
    let dock_h = 48.0 * k;
    let footer_h = 34.0 * k;
    let bottom_stack_h = 8.0 * k + ws_strip_h + 10.0 * k + dock_h + 14.0 * k + footer_h;
    let stage_h = (avail_h - (stage_top - y) - bottom_stack_h).clamp(280.0 * k, 560.0 * k);
    let stage_w = w.min(780.0 * k);
    let stage_r = FRect::new(x + (w - stage_w) * 0.5, stage_top, stage_w, stage_h);

    let icons = st.preview_icons.clone();
    let cfg_snap = st.cfg.clone();
    let prev_hover = st.preview_hover;
    let prev_center = st.preview_center_hover;
    draw_wheel_preview(
        pm,
        stage_r,
        &cfg_snap,
        &ws.slices,
        &icons,
        prev_hover,
        None,
        prev_center,
        false,
        None,
        Some(""),
        k,
        tok,
        &mut st.text,
    );
    st.preview_rect = Some(stage_r);

    // --- 3. Quick Workspace Switcher Pills ---
    let ws_y = stage_r.y + stage_r.h + 8.0 * k;
    let ws_list = st.cfg.workspaces.clone();
    let max_pills = ws_list.len().min(6);
    let chip_h = 28.0 * k;
    let chip_gap = 8.0 * k;
    let chip_widths: Vec<f32> = ws_list
        .iter()
        .take(max_pills)
        .map(|wsi| (st.text.width(&wsi.name, ts.supporting) + 34.0 * k).clamp(74.0 * k, 150.0 * k))
        .collect();
    let ws_row_w: f32 =
        chip_widths.iter().sum::<f32>() + chip_gap * (max_pills.saturating_sub(1)) as f32;
    let mut wx = x + (w - ws_row_w).max(0.0) * 0.5;

    for (i, wsi) in ws_list.iter().take(max_pills).enumerate() {
        let cw = chip_widths[i];
        let cr = FRect::new(wx, ws_y, cw, chip_h);
        let is_active = wsi.id == st.cfg.active_workspace;
        let hov = st.is_hovered(HitId::HomeSelectWorkspace(i));
        let acc = wsi
            .accent
            .as_deref()
            .and_then(config::parse_hex_rgb)
            .unwrap_or(tok.accent);

        draw_glass_pill(pm, cr, is_active, hov, k, tok);
        if let Some(dp) = round_rect_path(
            cr.x + 11.0 * k,
            cr.y + (chip_h - 8.0 * k) * 0.5,
            8.0 * k,
            8.0 * k,
            4.0 * k,
        ) {
            pm.fill_path(
                &dp,
                &solid(acc, 1.0),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        st.text.draw_left(
            pm,
            &wsi.name,
            cr.x + 24.0 * k,
            cr.y + chip_h * 0.5,
            ts.supporting,
            cw - 30.0 * k,
            if is_active {
                tok.text_primary
            } else {
                tok.text_secondary
            },
            0.96,
        );
        st.register_hit(cr, HitId::HomeSelectWorkspace(i), true);
        wx += cw + chip_gap;
    }

    // --- 4. Floating Action Dock ---
    let dock_y = ws_y + ws_strip_h + 10.0 * k;
    let dock_btn_h = 34.0 * k;
    let dock_pad_x = 10.0 * k;
    let b1_w = 140.0 * k;
    let b2_w = 116.0 * k;
    let b3_w = 138.0 * k;
    let b4_w = 142.0 * k;
    let dock_gap = 8.0 * k;
    let dock_w = b1_w + b2_w + b3_w + b4_w + dock_gap * 3.0 + dock_pad_x * 2.0;
    let dock_r = FRect::new(x + (w - dock_w) * 0.5, dock_y, dock_w, dock_h);
    draw_floating_dock(pm, dock_r, k, tok);

    let by = dock_r.y + (dock_h - dock_btn_h) * 0.5;
    let try_r = FRect::new(dock_r.x + dock_pad_x, by, b1_w, dock_btn_h);
    let try_hov = st.is_hovered(HitId::HomeTryWheel);
    let try_prs = st.is_pressed(HitId::HomeTryWheel);
    let try_foc = st.is_focused(HitId::HomeTryWheel);
    draw_button_v2(
        pm,
        &mut st.text,
        try_r,
        "Try Live Wheel",
        Some("orvyn"),
        ButtonVariant::Primary,
        ControlState {
            hovered: try_hov,
            pressed: try_prs,
            focused: try_foc,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(try_r, HitId::HomeTryWheel, true);

    let edit_r = FRect::new(try_r.x + b1_w + dock_gap, by, b2_w, dock_btn_h);
    let edit_hov = st.is_hovered(HitId::HomeOpenEditor);
    let edit_prs = st.is_pressed(HitId::HomeOpenEditor);
    let edit_foc = st.is_focused(HitId::HomeOpenEditor);
    draw_button_v2(
        pm,
        &mut st.text,
        edit_r,
        "Edit Wheel",
        Some("app"),
        ButtonVariant::Secondary,
        ControlState {
            hovered: edit_hov,
            pressed: edit_prs,
            focused: edit_foc,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(edit_r, HitId::HomeOpenEditor, true);

    let sw_r = FRect::new(edit_r.x + b2_w + dock_gap, by, b3_w, dock_btn_h);
    let sw_hov = st.is_hovered(HitId::HomeOpenWorkspaces);
    let sw_prs = st.is_pressed(HitId::HomeOpenWorkspaces);
    let sw_foc = st.is_focused(HitId::HomeOpenWorkspaces);
    draw_button_v2(
        pm,
        &mut st.text,
        sw_r,
        "Workspaces",
        Some("workspace"),
        ButtonVariant::Ghost,
        ControlState {
            hovered: sw_hov,
            pressed: sw_prs,
            focused: sw_foc,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(sw_r, HitId::HomeOpenWorkspaces, true);

    let st_r = FRect::new(sw_r.x + b3_w + dock_gap, by, b4_w, dock_btn_h);
    let st_hov = st.is_hovered(HitId::HomeOpenStudio);
    let st_prs = st.is_pressed(HitId::HomeOpenStudio);
    let st_foc = st.is_focused(HitId::HomeOpenStudio);
    draw_button_v2(
        pm,
        &mut st.text,
        st_r,
        "File Tools",
        Some("file_tools"),
        ButtonVariant::SoftAccent,
        ControlState {
            hovered: st_hov,
            pressed: st_prs,
            focused: st_foc,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(st_r, HitId::HomeOpenStudio, true);

    // --- 5. Integrated Footer ---
    let foot_div_y = dock_r.y + dock_r.h + 14.0 * k;
    draw_separator(pm, x, foot_div_y, w, k, tok);
    let foot_y = foot_div_y + 10.0 * k;
    let storage_lbl = match config::storage_info().kind {
        config::StorageKind::Portable => "Portable",
        config::StorageKind::Installed => "Installed",
    };
    let mem_str = format!(
        "Orvyn v{APP_VERSION}  •  {:.1} MB RAM  •  {storage_lbl}",
        st.mem_info.working_set_mb
    );
    st.text.draw_mono_left(
        pm,
        &mem_str,
        x + 2.0 * k,
        foot_y + 10.0 * k,
        ts.meta,
        w * 0.55,
        tok.text_muted,
        0.88,
    );

    let link_w = 104.0 * k;
    let tour_r = FRect::new(x + w - link_w, foot_y, link_w, 22.0 * k);
    let tour_hov = st.is_hovered(HitId::HomeStartTour);
    st.text.draw(
        pm,
        "Restart Tour →",
        tour_r.x + tour_r.w * 0.5,
        tour_r.y + 11.0 * k,
        ts.supporting,
        link_w,
        if tour_hov { tok.accent } else { tok.text_muted },
        0.95,
    );
    st.register_hit(tour_r, HitId::HomeStartTour, true);

    let app_r = FRect::new(tour_r.x - 98.0 * k, foot_y, 90.0 * k, 22.0 * k);
    let app_hov = st.is_hovered(HitId::HomeOpenAppearance);
    st.text.draw(
        pm,
        "Appearance",
        app_r.x + app_r.w * 0.5,
        app_r.y + 11.0 * k,
        ts.supporting,
        90.0 * k,
        if app_hov { tok.accent } else { tok.text_muted },
        0.95,
    );
    st.register_hit(app_r, HitId::HomeOpenAppearance, true);

    let set_r = FRect::new(app_r.x - 78.0 * k, foot_y, 70.0 * k, 22.0 * k);
    let set_hov = st.is_hovered(HitId::HomeOpenSettings);
    st.text.draw(
        pm,
        "Settings",
        set_r.x + set_r.w * 0.5,
        set_r.y + 11.0 * k,
        ts.supporting,
        70.0 * k,
        if set_hov { tok.accent } else { tok.text_muted },
        0.95,
    );
    st.register_hit(set_r, HitId::HomeOpenSettings, true);

    foot_y + 24.0 * k
}

// =========================================================================
// Spatial Studio Guided Onboarding
// =========================================================================

pub const ONBOARDING_STEPS: &[(&str, &str, &str, &[&str])] = &[
    (
        "Welcome to Orvyn",
        "Native radial launcher & file tools for Windows.",
        "orvyn",
        &[
            "Built in Rust and Win32 for instant response and low memory usage.",
            "Launch apps, switch workspaces, and convert or edit files right from your cursor.",
            "Works across apps without Electron, WebView, or browser overhead.",
        ],
    ),
    (
        "Meet the Radial Wheel",
        "Hold Middle Mouse Button anywhere on screen to open your wheel.",
        "bolt",
        &[
            "Quick clicks pass straight through so normal browsing keeps working.",
            "Aim toward any floating tile and release to run it.",
            "Try the interactive wheel right now below.",
        ],
    ),
    (
        "Slices and Folders",
        "Organize actions into radial folders up to 4 levels deep.",
        "folder",
        &[
            "Each slice can run a shortcut, launch an app, open a file or URL, or open a folder.",
            "Drag tiles directly around the wheel in Wheel Editor to arrange them.",
            "Click the center hub anytime to cancel or step back from a folder.",
        ],
    ),
    (
        "Workspaces",
        "Keep dedicated wheels for General, Work, Gaming, and Streaming.",
        "workspace",
        &[
            "Customize each workspace with its own slices, icon, accent color, and hotkey.",
            "Scroll the mouse wheel while open or press 1-9 to switch spaces quickly.",
        ],
    ),
    (
        "Obsidian Mist & Frosted Alabaster",
        "Personalize your theme, accent color, geometry, and motion.",
        "star",
        &[
            "Switch between Obsidian Mist dark and Frosted Alabaster light themes.",
            "Adjust wheel size, tile spacing, opacity, and label visibility live.",
        ],
    ),
    (
        "Ready in Your System Tray",
        "Closing this window keeps Orvyn active quietly in the background.",
        "check",
        &[
            "Right-click the Orvyn tray icon anytime to open Home or switch workspaces.",
            "You can replay this tour anytime from Home or Help.",
        ],
    ),
];

pub fn render_onboarding(pm: &mut Pixmap, st: &mut V2State, k: f32, tok: &ThemeTokens) {
    let w = pm.width() as f32;
    let h = pm.height() as f32;
    let ts = TypeScale::scaled(k);
    let step = st.onboarding_step.min(ONBOARDING_STEPS.len() - 1);
    let (title, subtitle, icon, bullets) = ONBOARDING_STEPS[step];

    // Spatial Studio ambient backdrop illumination
    draw_ambient_canvas_glow(
        pm,
        w * 0.5,
        h * 0.38,
        w.max(h) * 0.45,
        tok.accent,
        if tok.dark { 34 } else { 18 },
    );

    let card_w = (820.0 * k).min(w - 56.0 * k);
    let card_h = (560.0 * k).min(h - 56.0 * k);
    let cx = (w - card_w) * 0.5;
    let cy = (h - card_h) * 0.5;
    let card_r = FRect::new(cx, cy, card_w, card_h);

    draw_soft_shadow(pm, card_r, 22.0 * k, k, tok.dark);
    draw_floating_sheet(
        pm,
        card_r,
        22.0 * k,
        if tok.dark { 0.90 } else { 0.96 },
        true,
        k,
        tok,
    );

    // Progress dots
    let total = ONBOARDING_STEPS.len();
    let dot_gap = 10.0 * k;
    let dots_w = (total - 1) as f32 * 16.0 * k + 34.0 * k + (total - 1) as f32 * dot_gap;
    let mut dx = cx + (card_w - dots_w) * 0.5;
    let dy = cy + 28.0 * k;
    for i in 0..total {
        let dw = if i == step { 34.0 * k } else { 16.0 * k };
        let col = if i <= step {
            tok.accent
        } else {
            tok.border_strong
        };
        if let Some(dp) = round_rect_path(dx, dy, dw, 5.0 * k, 2.5 * k) {
            pm.fill_path(
                &dp,
                &solid(col, if i == step { 1.0 } else { 0.48 }),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        dx += dw + dot_gap;
    }

    st.text.draw(
        pm,
        &format!("Step {} of {total}", step + 1),
        cx + card_w * 0.5,
        cy + 50.0 * k,
        ts.meta,
        card_w,
        tok.text_muted,
        0.95,
    );

    // Brand / step icon orb
    let ic_cy = cy + 102.0 * k;
    if let Some(ib) = round_rect_path(
        cx + card_w * 0.5 - 30.0 * k,
        ic_cy - 30.0 * k,
        60.0 * k,
        60.0 * k,
        18.0 * k,
    ) {
        pm.fill_path(
            &ib,
            &solid(mix_rgb(tok.surface, tok.accent, 0.18), 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &ib,
            &solid(tok.accent, 0.48),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    vector_icons::draw_vector_icon(
        pm,
        icon,
        cx + card_w * 0.5,
        ic_cy,
        26.0 * k,
        tok.accent,
        1.0,
    );

    st.text.draw_heading(
        pm,
        title,
        cx + card_w * 0.5,
        cy + 160.0 * k,
        ts.display,
        card_w - 64.0 * k,
        tok.text_primary,
        0.98,
    );
    st.text.draw(
        pm,
        subtitle,
        cx + card_w * 0.5,
        cy + 190.0 * k,
        ts.section_title,
        card_w - 64.0 * k,
        tok.text_secondary,
        0.92,
    );

    // Content region (step 1 showcases a live wheel preview alongside bullets)
    if step == 1 {
        let preview_w = 240.0 * k;
        let preview_h = 220.0 * k;
        let pr = FRect::new(
            cx + card_w - preview_w - 42.0 * k,
            cy + 220.0 * k,
            preview_w,
            preview_h,
        );
        let ws = st.active_ws().clone();
        let icons = st.preview_icons.clone();
        let cfg_snap = st.cfg.clone();
        draw_wheel_preview(
            pm,
            pr,
            &cfg_snap,
            &ws.slices,
            &icons,
            st.preview_hover,
            None,
            st.preview_center_hover,
            false,
            None,
            Some("Live preview"),
            k,
            tok,
            &mut st.text,
        );
        st.preview_rect = Some(pr);

        let list_x = cx + 48.0 * k;
        let list_w = card_w - preview_w - 110.0 * k;
        for (bi, line) in bullets.iter().enumerate() {
            let ly = cy + 252.0 * k + bi as f32 * 48.0 * k;
            if let Some(dot) = round_rect_path(list_x, ly - 3.0 * k, 6.0 * k, 6.0 * k, 3.0 * k) {
                pm.fill_path(
                    &dot,
                    &solid(tok.accent, 0.92),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
            st.text.draw_left(
                pm,
                line,
                list_x + 18.0 * k,
                ly,
                ts.body,
                list_w - 18.0 * k,
                tok.text_primary,
                0.95,
            );
        }

        let try_r = FRect::new(list_x, cy + 402.0 * k, 176.0 * k, 34.0 * k);
        let try_hov = st.is_hovered(HitId::OnbTryWheel);
        let try_foc = st.is_focused(HitId::OnbTryWheel);
        draw_button_v2(
            pm,
            &mut st.text,
            try_r,
            "Try Live Wheel",
            Some("orvyn"),
            ButtonVariant::SoftAccent,
            ControlState {
                hovered: try_hov,
                focused: try_foc,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(try_r, HitId::OnbTryWheel, true);
    } else {
        let box_r = FRect::new(cx + 48.0 * k, cy + 226.0 * k, card_w - 96.0 * k, 210.0 * k);
        draw_floating_sheet(
            pm,
            box_r,
            16.0 * k,
            if tok.dark { 0.55 } else { 0.78 },
            false,
            k,
            tok,
        );
        for (bi, line) in bullets.iter().enumerate() {
            let ly = box_r.y + 42.0 * k + bi as f32 * 52.0 * k;
            if let Some(dot) =
                round_rect_path(box_r.x + 24.0 * k, ly - 3.0 * k, 6.0 * k, 6.0 * k, 3.0 * k)
            {
                pm.fill_path(
                    &dot,
                    &solid(tok.accent, 0.92),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
            st.text.draw_left(
                pm,
                line,
                box_r.x + 42.0 * k,
                ly,
                ts.body,
                box_r.w - 64.0 * k,
                tok.text_primary,
                0.95,
            );
        }
    }

    // Footer actions
    let btn_y = cy + card_h - 56.0 * k;
    let skip_r = FRect::new(cx + 40.0 * k, btn_y, 100.0 * k, 36.0 * k);
    let skip_hov = st.is_hovered(HitId::OnbSkip);
    let skip_foc = st.is_focused(HitId::OnbSkip);
    draw_button_v2(
        pm,
        &mut st.text,
        skip_r,
        "Skip Tour",
        None,
        ButtonVariant::Ghost,
        ControlState {
            hovered: skip_hov,
            focused: skip_foc,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(skip_r, HitId::OnbSkip, true);

    let next_r = FRect::new(
        cx + card_w - 40.0 * k - 134.0 * k,
        btn_y,
        134.0 * k,
        36.0 * k,
    );
    let is_last = step + 1 >= total;
    let next_id = if is_last {
        HitId::OnbFinish
    } else {
        HitId::OnbNext
    };
    let next_hov = st.is_hovered(next_id);
    let next_foc = st.is_focused(next_id);
    draw_button_v2(
        pm,
        &mut st.text,
        next_r,
        if is_last { "Get Started" } else { "Next →" },
        if is_last { Some("check") } else { None },
        ButtonVariant::Primary,
        ControlState {
            hovered: next_hov,
            focused: next_foc,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(next_r, next_id, true);

    if step > 0 {
        let prev_r = FRect::new(next_r.x - 110.0 * k, btn_y, 100.0 * k, 36.0 * k);
        let prev_hov = st.is_hovered(HitId::OnbPrev);
        let prev_foc = st.is_focused(HitId::OnbPrev);
        draw_button_v2(
            pm,
            &mut st.text,
            prev_r,
            "Previous",
            None,
            ButtonVariant::Secondary,
            ControlState {
                hovered: prev_hov,
                focused: prev_foc,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(prev_r, HitId::OnbPrev, true);
    }
}
