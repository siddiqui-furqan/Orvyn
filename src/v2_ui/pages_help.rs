use super::state::{HitId, V2State};
use crate::config::APP_VERSION;
use crate::render::{round_rect_path, solid};
use crate::ui_design::{
    draw_badge, draw_button_v2, draw_floating_sheet, draw_glass_pill, draw_group_heading,
    draw_separator, draw_shortcut_pills, mix_rgb, BadgeTone, ButtonVariant, ControlState,
    ThemeTokens, TypeScale,
};
use crate::ui_theme::FRect;
use crate::vector_icons;
use tiny_skia::{FillRule, Pixmap, Transform};

const HELP_TOPICS: &[(&str, &str, &[&str])] = &[
    (
        "Basics",
        "Using the radial wheel",
        &[
            "Hold Middle Mouse Button anywhere on screen to open the wheel.",
            "Move toward a slice and release to run it. Quick clicks pass through normally.",
            "Flick quickly past the flick threshold to trigger an action without waiting.",
        ],
    ),
    (
        "Editing",
        "Arranging slices and folders",
        &[
            "Drag any tile directly around the wheel in Wheel Editor to reposition it.",
            "Use Ctrl+Z and Ctrl+Y to undo or redo slice rearrangements.",
            "Create Folder slices to organize actions up to 4 levels deep.",
            "Click the center hub or press Esc to return from a nested folder.",
        ],
    ),
    (
        "Workspaces",
        "Switching contexts",
        &[
            "Keep separate wheels for General, Work, Gaming, or custom workflows.",
            "Assign a global hotkey per workspace, or scroll the mouse wheel while open.",
            "Windows reserves system shortcuts such as Win+L and Ctrl+Shift+Esc.",
        ],
    ),
    (
        "Troubleshooting",
        "Common checks",
        &[
            "Wheel not opening? Verify the engine dot is green and check Fullscreen policy.",
            "Elevated apps: Windows prevents standard hooks from injecting into Admin windows.",
            "Automatic .bak backups are written before configuration saves or migrations.",
        ],
    ),
];

pub fn render_help(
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
    let two_col = w >= 780.0 * k;
    let left_w = if two_col { (w - gap) * 0.63 } else { w };
    let right_w = if two_col { w - gap - left_w } else { w };

    st.text.draw_heading_left(
        pm,
        "Help & Reference",
        x,
        y + 12.0 * k,
        ts.page_title,
        left_w,
        tok.text_primary,
        0.98,
    );

    // Topic filter pills
    let mut cx = x;
    let mut py = y + 46.0 * k;
    for (ti, (title, _, _)) in HELP_TOPICS.iter().enumerate() {
        let tw = st.text.width_role(1, title, ts.supporting) + 28.0 * k;
        if cx + tw > x + left_w {
            cx = x;
            py += 38.0 * k;
        }
        let tr = FRect::new(cx, py, tw, 30.0 * k);
        let id = HitId::HelpTopic(ti);
        let sel = st.help_topic == ti;
        let hov = st.is_hovered(id);
        draw_glass_pill(pm, tr, sel, hov, k, tok);
        st.text.draw_heading(
            pm,
            title,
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
        cx += tw + 8.0 * k;
    }

    let topic_y = py + 46.0 * k;
    let (_, sub, lines) = HELP_TOPICS[st.help_topic.min(HELP_TOPICS.len() - 1)];
    let topic_end = draw_group_heading(pm, &mut st.text, x, topic_y, left_w, sub, None, k, tok);
    let mut iy = topic_end;

    for line in lines {
        if let Some(dot) = round_rect_path(x + 6.0 * k, iy + 9.0 * k, 6.0 * k, 6.0 * k, 3.0 * k) {
            pm.fill_path(
                &dot,
                &solid(tok.accent, 0.90),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        st.text.draw_left(
            pm,
            line,
            x + 22.0 * k,
            iy + 12.0 * k,
            ts.body,
            left_w - 28.0 * k,
            tok.text_primary,
            0.94,
        );
        iy += 38.0 * k;
    }

    // Keyboard shortcuts section (open layout with hairline divider)
    let ref_y = iy + 14.0 * k;
    let mut ky = draw_group_heading(
        pm,
        &mut st.text,
        x,
        ref_y,
        left_w,
        "Keyboard Controls",
        None,
        k,
        tok,
    );
    let col_w = left_w * 0.5;
    let shortcuts = [
        ("1-9", "Select slice or folder"),
        ("Esc", "Go back or close wheel"),
        ("Backspace", "Return to parent folder"),
        ("Ctrl+F", "Search anywhere in app"),
        ("Ctrl+Z", "Undo slice reorder"),
        ("Ctrl+Y", "Redo slice reorder"),
    ];
    for (idx, (cap, desc)) in shortcuts.iter().enumerate() {
        let col = (idx % 2) as f32;
        let row = (idx / 2) as f32;
        let kx = x + col * col_w;
        let row_y = ky + row * 40.0 * k + 12.0 * k;
        let kw = draw_shortcut_pills(pm, &mut st.text, kx, row_y, cap, k, tok);
        st.text.draw_left(
            pm,
            desc,
            kx + kw + 10.0 * k,
            row_y,
            ts.supporting,
            (col_w - kw - 20.0 * k).max(60.0 * k),
            tok.text_secondary,
            0.94,
        );
    }
    ky += 3.0 * 40.0 * k + 12.0 * k;

    // Right Column: Clean Brand & Product About Sheet
    let ax = if two_col { x + left_w + gap } else { x };
    let ay = if two_col { y + 6.0 * k } else { ky + 20.0 * k };
    let ah = 420.0 * k;
    let pad = 24.0 * k;
    draw_floating_sheet(
        pm,
        FRect::new(ax, ay, right_w, ah),
        18.0 * k,
        if tok.dark { 0.76 } else { 0.94 },
        true,
        k,
        tok,
    );

    if let Some(badge_bg) = round_rect_path(
        ax + right_w * 0.5 - 30.0 * k,
        ay + 28.0 * k,
        60.0 * k,
        60.0 * k,
        16.0 * k,
    ) {
        pm.fill_path(
            &badge_bg,
            &solid(mix_rgb(tok.surface, tok.accent, 0.16), 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    vector_icons::draw_orvyn_symbol(
        pm,
        ax + right_w * 0.5,
        ay + 58.0 * k,
        34.0 * k,
        tok.accent,
        1.0,
    );
    st.text.draw_heading(
        pm,
        "Orvyn",
        ax + right_w * 0.5,
        ay + 108.0 * k,
        ts.page_title,
        right_w - 32.0 * k,
        tok.text_primary,
        0.98,
    );
    st.text.draw(
        pm,
        "Radial launcher & file tools for Windows",
        ax + right_w * 0.5,
        ay + 134.0 * k,
        ts.supporting,
        right_w - 32.0 * k,
        tok.text_secondary,
        0.94,
    );

    let ver_str = format!("Version {APP_VERSION}");
    let vw = st.text.width(&ver_str, ts.meta) + 24.0 * k;
    draw_badge(
        pm,
        &mut st.text,
        ax + (right_w - vw) * 0.5,
        ay + 160.0 * k,
        &ver_str,
        BadgeTone::Accent,
        k,
        tok,
    );

    draw_separator(pm, ax + pad, ay + 190.0 * k, right_w - pad * 2.0, k, tok);

    let info_w = right_w - pad * 2.0;
    let desc = "A fast, lightweight native Windows app combining a customizable radial launcher, workspaces, and everyday file conversion, image editing, PDF, and archive tools in one place.";
    let mut cy = ay + 210.0 * k;
    let mut line = String::new();
    for word in desc.split_whitespace() {
        let candidate = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if !line.is_empty() && st.text.width(&candidate, ts.supporting) > info_w {
            st.text
                .draw_left(pm, &line, ax + pad, cy, ts.supporting, info_w, tok.text_secondary, 0.94);
            cy += 18.0 * k;
            line = word.to_string();
        } else {
            line = candidate;
        }
    }
    if !line.is_empty() {
        st.text
            .draw_left(pm, &line, ax + pad, cy, ts.supporting, info_w, tok.text_secondary, 0.94);
    }

    draw_separator(pm, ax + pad, ay + ah - 134.0 * k, right_w - pad * 2.0, k, tok);
    st.text.draw(
        pm,
        "© 2026 Furqan Siddiqui  •  MIT License",
        ax + right_w * 0.5,
        ay + ah - 114.0 * k,
        ts.meta,
        right_w - 32.0 * k,
        tok.text_muted,
        0.92,
    );

    let btn_w = right_w - pad * 2.0;
    let tour_r = FRect::new(ax + pad, ay + ah - 96.0 * k, btn_w, 36.0 * k);
    let tour_hov = st.is_hovered(HitId::HelpStartTour);
    draw_button_v2(
        pm,
        &mut st.text,
        tour_r,
        "Restart Guided Tour",
        Some("star"),
        ButtonVariant::SoftAccent,
        ControlState {
            hovered: tour_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(tour_r, HitId::HelpStartTour, true);

    let gh_r = FRect::new(ax + pad, ay + ah - 50.0 * k, btn_w, 36.0 * k);
    let gh_hov = st.is_hovered(HitId::HelpOpenGitHub);
    draw_button_v2(
        pm,
        &mut st.text,
        gh_r,
        "GitHub Repository",
        Some("globe"),
        ButtonVariant::Secondary,
        ControlState {
            hovered: gh_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(gh_r, HitId::HelpOpenGitHub, true);

    ky.max(ay + ah) + 24.0 * k
}
