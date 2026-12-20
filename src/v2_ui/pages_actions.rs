use super::state::{EditId, HitId, V2State};
use crate::config::{Action, IconMode, IconRef, WheelSlice};
use crate::ui_design::{
    draw_badge, draw_button_v2, draw_empty_state, draw_glass_pill, draw_input_field,
    draw_shortcut_pills, draw_tonal_row, BadgeTone, ButtonVariant, ControlState, ThemeTokens,
    TypeScale,
};
use crate::ui_theme::FRect;
use crate::vector_icons;
use std::path::PathBuf;
use tiny_skia::Pixmap;

pub struct ActionTemplate {
    pub cat: usize,
    pub label: &'static str,
    pub desc: &'static str,
    pub icon: &'static str,
    pub kind: TemplateKind,
}

pub enum TemplateKind {
    Shortcut(&'static str),
    Uri(&'static str),
    Launch(&'static str),
}

pub const ACTION_CATEGORIES: &[&str] = &[
    "All",
    "Productivity",
    "Navigation",
    "Window",
    "Media",
    "System",
    "Editing",
    "Installed Apps",
];

pub const TEMPLATES: &[ActionTemplate] = &[
    // 1: Productivity
    ActionTemplate {
        cat: 1,
        label: "Screenshot",
        desc: "Capture screen region with Snipping Tool",
        icon: "screenshot",
        kind: TemplateKind::Shortcut("win+shift+s"),
    },
    ActionTemplate {
        cat: 1,
        label: "Clipboard History",
        desc: "Open Windows clipboard history",
        icon: "copy",
        kind: TemplateKind::Shortcut("win+v"),
    },
    ActionTemplate {
        cat: 1,
        label: "Emoji Picker",
        desc: "Insert emoji and symbols",
        icon: "star",
        kind: TemplateKind::Shortcut("win+."),
    },
    ActionTemplate {
        cat: 1,
        label: "Windows Terminal",
        desc: "Launch wt.exe",
        icon: "terminal",
        kind: TemplateKind::Launch("wt.exe"),
    },
    // 2: Navigation
    ActionTemplate {
        cat: 2,
        label: "Back",
        desc: "Navigate back in browsers and Explorer",
        icon: "back",
        kind: TemplateKind::Shortcut("alt+left"),
    },
    ActionTemplate {
        cat: 2,
        label: "Forward",
        desc: "Navigate forward",
        icon: "arrow_right",
        kind: TemplateKind::Shortcut("alt+right"),
    },
    ActionTemplate {
        cat: 2,
        label: "New Tab",
        desc: "Open a new tab",
        icon: "globe",
        kind: TemplateKind::Shortcut("ctrl+t"),
    },
    ActionTemplate {
        cat: 2,
        label: "Close Tab",
        desc: "Close the active tab",
        icon: "close",
        kind: TemplateKind::Shortcut("ctrl+w"),
    },
    // 3: Window
    ActionTemplate {
        cat: 3,
        label: "Snap Left",
        desc: "Snap active window to the left half",
        icon: "arrow_left",
        kind: TemplateKind::Shortcut("win+left"),
    },
    ActionTemplate {
        cat: 3,
        label: "Snap Right",
        desc: "Snap active window to the right half",
        icon: "arrow_right",
        kind: TemplateKind::Shortcut("win+right"),
    },
    ActionTemplate {
        cat: 3,
        label: "Task View",
        desc: "Open windows and virtual desktops",
        icon: "workspace",
        kind: TemplateKind::Shortcut("win+tab"),
    },
    ActionTemplate {
        cat: 3,
        label: "Show Desktop",
        desc: "Minimize or restore all windows",
        icon: "desktop",
        kind: TemplateKind::Shortcut("win+d"),
    },
    // 4: Media
    ActionTemplate {
        cat: 4,
        label: "Play / Pause",
        desc: "Toggle media playback",
        icon: "media",
        kind: TemplateKind::Shortcut("media_play_pause"),
    },
    ActionTemplate {
        cat: 4,
        label: "Next Track",
        desc: "Skip to next track",
        icon: "next",
        kind: TemplateKind::Shortcut("media_next"),
    },
    ActionTemplate {
        cat: 4,
        label: "Volume Up",
        desc: "Increase system volume",
        icon: "volume_up",
        kind: TemplateKind::Shortcut("volume_up"),
    },
    ActionTemplate {
        cat: 4,
        label: "Mute Audio",
        desc: "Toggle system mute",
        icon: "volume_mute",
        kind: TemplateKind::Shortcut("volume_mute"),
    },
    // 5: System
    ActionTemplate {
        cat: 5,
        label: "Windows Settings",
        desc: "Open system settings",
        icon: "settings",
        kind: TemplateKind::Uri("ms-settings:"),
    },
    ActionTemplate {
        cat: 5,
        label: "Bluetooth",
        desc: "Manage Bluetooth devices",
        icon: "bolt",
        kind: TemplateKind::Uri("ms-settings:bluetooth"),
    },
    ActionTemplate {
        cat: 5,
        label: "Display",
        desc: "Open display and scaling settings",
        icon: "app",
        kind: TemplateKind::Uri("ms-settings:display"),
    },
    ActionTemplate {
        cat: 5,
        label: "File Explorer",
        desc: "Open Windows File Explorer",
        icon: "folder",
        kind: TemplateKind::Shortcut("win+e"),
    },
    // 6: Editing
    ActionTemplate {
        cat: 6,
        label: "Copy",
        desc: "Copy selection",
        icon: "copy",
        kind: TemplateKind::Shortcut("ctrl+c"),
    },
    ActionTemplate {
        cat: 6,
        label: "Paste",
        desc: "Paste from clipboard",
        icon: "paste",
        kind: TemplateKind::Shortcut("ctrl+v"),
    },
    ActionTemplate {
        cat: 6,
        label: "Undo",
        desc: "Undo last edit",
        icon: "undo",
        kind: TemplateKind::Shortcut("ctrl+z"),
    },
    ActionTemplate {
        cat: 6,
        label: "Redo",
        desc: "Redo last edit",
        icon: "redo",
        kind: TemplateKind::Shortcut("ctrl+y"),
    },
];

pub fn build_template_slice(tpl: &ActionTemplate, id: String) -> WheelSlice {
    let action = match tpl.kind {
        TemplateKind::Shortcut(c) => Action::Shortcut { chord: c.into() },
        TemplateKind::Uri(u) => Action::Url { url: u.into() },
        TemplateKind::Launch(exe) => Action::Launch {
            executable: PathBuf::from(exe),
            args: Vec::new(),
            working_directory: None,
        },
    };
    WheelSlice {
        id,
        label: tpl.label.into(),
        description: Some(tpl.desc.into()),
        icon: Some(IconRef::Builtin {
            name: tpl.icon.into(),
        }),
        icon_mode: IconMode::Auto,
        action,
        children: Vec::new(),
    }
}

pub fn render_actions(
    pm: &mut Pixmap,
    st: &mut V2State,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let ts = TypeScale::scaled(k);
    let mut cy = y + 4.0 * k;

    st.text.draw_heading_left(
        pm,
        "Actions & Apps",
        x,
        cy + 12.0 * k,
        ts.page_title,
        w - 220.0 * k,
        tok.text_primary,
        0.98,
    );
    st.text.draw_left(
        pm,
        "Add shortcuts, system pages, or installed apps to the active wheel.",
        x,
        cy + 38.0 * k,
        ts.supporting,
        w - 220.0 * k,
        tok.text_secondary,
        0.92,
    );

    let active_ws_name = st.active_ws().name.clone();
    let cur_len = st.current_slices().len();
    let target_lbl = format!("{active_ws_name}: {cur_len}/12 slices");
    let bw = st.text.width(&target_lbl, ts.meta) + 22.0 * k;
    draw_badge(
        pm,
        &mut st.text,
        x + w - bw,
        cy + 20.0 * k,
        &target_lbl,
        if cur_len < 12 {
            BadgeTone::Accent
        } else {
            BadgeTone::Warning
        },
        k,
        tok,
    );
    cy += 60.0 * k;

    // Search capsule + optional Refresh Apps
    let sr = FRect::new(x, cy, (w * 0.44).clamp(260.0 * k, 420.0 * k), 36.0 * k);
    draw_input_field(pm, sr, 10.0 * k, false, k, tok);
    vector_icons::draw_vector_icon(
        pm,
        "search",
        sr.x + 16.0 * k,
        sr.y + sr.h * 0.5,
        14.0 * k,
        tok.text_muted,
        0.9,
    );
    st.edit_rects.push((
        EditId::AppSearch,
        FRect::new(sr.x + 26.0 * k, sr.y, sr.w - 30.0 * k, sr.h),
    ));

    if st.actions_category == 7 {
        let ref_r = FRect::new(x + w - 136.0 * k, cy, 136.0 * k, 36.0 * k);
        let ref_hov = st.is_hovered(HitId::ActionsRefreshApps);
        draw_button_v2(
            pm,
            &mut st.text,
            ref_r,
            "Refresh Apps",
            Some("refresh"),
            ButtonVariant::Secondary,
            ControlState {
                hovered: ref_hov,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(ref_r, HitId::ActionsRefreshApps, true);
    }
    cy += 50.0 * k;

    // Category filter pills
    let mut cx = x;
    for (ci, cat) in ACTION_CATEGORIES.iter().enumerate() {
        let cw = st.text.width_role(1, cat, ts.supporting) + 26.0 * k;
        if cx + cw > x + w {
            cx = x;
            cy += 36.0 * k;
        }
        let cr = FRect::new(cx, cy, cw, 30.0 * k);
        let id = HitId::ActionsCategory(ci);
        let sel = st.actions_category == ci;
        let hov = st.is_hovered(id);
        draw_glass_pill(pm, cr, sel, hov, k, tok);
        st.text.draw_heading(
            pm,
            cat,
            cr.x + cr.w * 0.5,
            cr.y + cr.h * 0.5,
            ts.supporting,
            cw - 12.0 * k,
            if sel {
                tok.text_primary
            } else {
                tok.text_secondary
            },
            0.96,
        );
        st.register_hit(cr, id, true);
        cx += cw + 8.0 * k;
    }
    cy += 44.0 * k;

    let q = st.app_search.trim().to_ascii_lowercase();
    let can_add = cur_len < 12;
    let two_col = w >= 940.0 * k;
    let col_gap = 28.0 * k;
    let row_w = if two_col { (w - col_gap) * 0.5 } else { w };
    let row_h = 64.0 * k;

    if st.actions_category < 7 {
        let items: Vec<(usize, &ActionTemplate)> = TEMPLATES
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                (st.actions_category == 0 || t.cat == st.actions_category)
                    && (q.is_empty()
                        || t.label.to_ascii_lowercase().contains(&q)
                        || t.desc.to_ascii_lowercase().contains(&q))
            })
            .collect();

        if items.is_empty() {
            draw_empty_state(
                pm,
                &mut st.text,
                FRect::new(x, cy, w, 180.0 * k),
                "search",
                "No matching actions",
                "Try clearing your search or choosing another category.",
                k,
                tok,
            );
            return cy + 200.0 * k;
        }

        let cols = if two_col { 2 } else { 1 };
        let rows_count = (items.len() + cols - 1) / cols;
        for (vi, (orig_idx, tpl)) in items.iter().enumerate() {
            let col = vi % cols;
            let row = vi / cols;
            let ax = x + col as f32 * (row_w + col_gap);
            let ay = cy + row as f32 * row_h;
            let ar = FRect::new(ax, ay, row_w, row_h);
            let id = HitId::ActionsAddTemplate(*orig_idx);
            let add_hov = st.is_hovered(id);
            let is_last_row = row + 1 == rows_count;
            draw_tonal_row(pm, ar, add_hov, false, !is_last_row, k, tok);

            vector_icons::draw_vector_icon(
                pm,
                tpl.icon,
                ax + 24.0 * k,
                ay + row_h * 0.5,
                20.0 * k,
                tok.accent,
                1.0,
            );

            let add_w = 82.0 * k;
            let key_reserve = if matches!(tpl.kind, TemplateKind::Shortcut(_)) {
                172.0 * k
            } else {
                16.0 * k
            };
            let text_max = (row_w - 54.0 * k - add_w - key_reserve).max(110.0 * k);

            st.text.draw_heading_left(
                pm,
                tpl.label,
                ax + 48.0 * k,
                ay + 22.0 * k,
                ts.card_title,
                text_max,
                tok.text_primary,
                0.98,
            );
            st.text.draw_left(
                pm,
                tpl.desc,
                ax + 48.0 * k,
                ay + 44.0 * k,
                ts.supporting,
                text_max,
                tok.text_muted,
                0.92,
            );

            if let TemplateKind::Shortcut(chord) = tpl.kind {
                draw_shortcut_pills(
                    pm,
                    &mut st.text,
                    ax + row_w - add_w - 178.0 * k,
                    ay + row_h * 0.5,
                    chord,
                    k,
                    tok,
                );
            }

            let add_r = FRect::new(
                ax + row_w - add_w - 8.0 * k,
                ay + (row_h - 32.0 * k) * 0.5,
                add_w,
                32.0 * k,
            );
            draw_button_v2(
                pm,
                &mut st.text,
                add_r,
                "Add",
                Some("plus"),
                ButtonVariant::SoftAccent,
                ControlState {
                    hovered: add_hov,
                    disabled: !can_add,
                    ..ControlState::normal()
                },
                k,
                tok,
            );
            if can_add {
                st.register_hit(add_r, id, true);
            }
        }
        return cy + rows_count as f32 * row_h + 24.0 * k;
    }

    // Category 7: Installed Apps
    if !st.apps_loaded {
        draw_empty_state(
            pm,
            &mut st.text,
            FRect::new(x, cy, w, 180.0 * k),
            "app",
            "Scanning Start Menu...",
            "Discovering installed Windows applications.",
            k,
            tok,
        );
        return cy + 200.0 * k;
    }

    let apps: Vec<(usize, String, String)> = st
        .discovered_apps
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            q.is_empty()
                || a.name.to_ascii_lowercase().contains(&q)
                || a.path.to_string_lossy().to_ascii_lowercase().contains(&q)
        })
        .take(40)
        .map(|(i, a)| (i, a.name.clone(), a.path.to_string_lossy().into_owned()))
        .collect();

    if apps.is_empty() {
        draw_empty_state(
            pm,
            &mut st.text,
            FRect::new(x, cy, w, 180.0 * k),
            "app",
            "No apps found",
            "Click Refresh Apps or adjust your search query.",
            k,
            tok,
        );
        return cy + 200.0 * k;
    }

    let cols = if two_col { 2 } else { 1 };
    let rows_count = (apps.len() + cols - 1) / cols;
    for (vi, (orig_idx, name, path)) in apps.iter().enumerate() {
        let col = vi % cols;
        let row = vi / cols;
        let ax = x + col as f32 * (row_w + col_gap);
        let ay = cy + row as f32 * row_h;
        let ar = FRect::new(ax, ay, row_w, row_h);
        let id = HitId::ActionsAddApp(*orig_idx);
        let add_hov = st.is_hovered(id);
        let is_last_row = row + 1 == rows_count;
        draw_tonal_row(pm, ar, add_hov, false, !is_last_row, k, tok);

        vector_icons::draw_vector_icon(
            pm,
            "app",
            ax + 24.0 * k,
            ay + row_h * 0.5,
            20.0 * k,
            tok.accent,
            1.0,
        );
        let add_w = 82.0 * k;
        let text_max = (row_w - 64.0 * k - add_w).max(120.0 * k);
        st.text.draw_heading_left(
            pm,
            name,
            ax + 48.0 * k,
            ay + 22.0 * k,
            ts.card_title,
            text_max,
            tok.text_primary,
            0.98,
        );
        st.text.draw_mono_left(
            pm,
            path,
            ax + 48.0 * k,
            ay + 44.0 * k,
            ts.meta,
            text_max,
            tok.text_muted,
            0.88,
        );

        let add_r = FRect::new(
            ax + row_w - add_w - 8.0 * k,
            ay + (row_h - 32.0 * k) * 0.5,
            add_w,
            32.0 * k,
        );
        draw_button_v2(
            pm,
            &mut st.text,
            add_r,
            "Add",
            Some("plus"),
            ButtonVariant::SoftAccent,
            ControlState {
                hovered: add_hov,
                disabled: !can_add,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        if can_add {
            st.register_hit(add_r, id, true);
        }
    }
    cy + rows_count as f32 * row_h + 24.0 * k
}
