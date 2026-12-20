use super::state::action_display_name;
use crate::config::{self, Action, CenterAction, ConfigV1, SelectionMode, WheelSlice};
use crate::icons::SliceIcon;
use crate::render::{self, solid, Scene, TextEngine, WheelTile};
use crate::selection::{compute_radial_layout, hit_test_tiles, HitResult};
use crate::ui_design::{draw_glass_pill, ThemeTokens, TypeScale};
use crate::ui_theme::FRect;
use tiny_skia::{PathBuilder, Pixmap, Stroke, Transform};

fn stage_geometry(
    rect: FRect,
    cfg: &ConfigV1,
    slice_count: usize,
    k: f32,
) -> (FRect, f32, crate::selection::RadialLayout) {
    let foot_h = 30.0 * k;
    let stage = FRect::new(rect.x, rect.y, rect.w, (rect.h - foot_h).max(120.0));
    let min_dim = stage.w.min(stage.h);
    let target_diam = cfg.settings.size.clamp(240.0, 600.0);
    let wheel_scale = ((min_dim - 28.0 * k) / (target_diam * k)).clamp(0.45, 1.42);
    let eff_k = k * wheel_scale;
    let layout = compute_radial_layout(
        slice_count,
        cfg.settings.size,
        cfg.settings.icon_size,
        cfg.settings.tile_spacing,
        cfg.settings.inner_ratio,
        (min_dim - 24.0 * k) / eff_k,
    );
    (stage, eff_k, layout)
}

pub fn draw_wheel_preview(
    pm: &mut Pixmap,
    rect: FRect,
    cfg: &ConfigV1,
    slices: &[WheelSlice],
    icons: &[SliceIcon],
    hover_idx: Option<usize>,
    selected_idx: Option<usize>,
    center_hover: bool,
    is_submenu: bool,
    context_label: Option<&str>,
    footer_hint: Option<&str>,
    k: f32,
    tok: &ThemeTokens,
    text: &mut TextEngine,
) {
    draw_wheel_preview_animated(
        pm,
        rect,
        cfg,
        slices,
        icons,
        hover_idx,
        selected_idx,
        center_hover,
        is_submenu,
        context_label,
        footer_hint,
        cfg.effective_anim_style(),
        1.0,
        k,
        tok,
        text,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_wheel_preview_animated(
    pm: &mut Pixmap,
    rect: FRect,
    cfg: &ConfigV1,
    slices: &[WheelSlice],
    icons: &[SliceIcon],
    hover_idx: Option<usize>,
    selected_idx: Option<usize>,
    center_hover: bool,
    is_submenu: bool,
    context_label: Option<&str>,
    footer_hint: Option<&str>,
    anim_style: config::WheelAnimStyle,
    anim_progress: f32,
    k: f32,
    tok: &ThemeTokens,
    text: &mut TextEngine,
) {
    let (stage, eff_k, layout) = stage_geometry(rect, cfg, slices.len(), k);
    let cx = stage.x + stage.w * 0.5;
    let cy = stage.y + stage.h * 0.5;

    let accent = cfg.effective_accent_rgb();

    // Subtle precision coordinate rings extending gently into the open canvas
    let ring_rgb = if tok.dark {
        [255, 255, 255]
    } else {
        [15, 23, 42]
    };
    for mult in [0.60f32, 1.0, 1.38] {
        let rr = (layout.menu_radius * eff_k * mult).min(stage.w.min(stage.h) * 0.47);
        if rr > 14.0 {
            if let Some(cp) = PathBuilder::from_circle(cx, cy, rr) {
                pm.stroke_path(
                    &cp,
                    &solid(ring_rgb, if tok.dark { 0.025 } else { 0.03 }),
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

    let pw = (stage.w as u32).max(120);
    let ph = (stage.h as u32).max(120);
    if let Some(mut sub) = Pixmap::new(pw, ph) {
        let fallback_icon = SliceIcon::Vector(String::new());
        let active_idx = hover_idx.or(selected_idx);
        let mut tiles = Vec::with_capacity(slices.len());
        for (i, s) in slices.iter().enumerate() {
            let icon = icons.get(i).unwrap_or(&fallback_icon);
            let hover_val = if hover_idx == Some(i) {
                1.0
            } else if selected_idx == Some(i) && hover_idx.is_none() {
                0.78
            } else {
                0.0
            };
            tiles.push(WheelTile {
                label: &s.label,
                description: s.description.as_deref(),
                icon,
                is_folder: matches!(s.action, Action::Folder),
                shortcut_hint: None,
                hover: hover_val,
            });
        }

        let center_icon = if is_submenu {
            "back"
        } else {
            match cfg.settings.center_action {
                CenterAction::WorkspacePicker => "workspace",
                CenterAction::Shortcut { .. } => "bolt",
                CenterAction::Launch { .. } => "app",
                CenterAction::OpenTarget { .. } => "folder",
                CenterAction::Url { .. } => "globe",
                CenterAction::None | CenterAction::Cancel => "orvyn",
            }
        };

        let scene = Scene {
            tiles: &tiles,
            theme: cfg.effective_theme(),
            dark: tok.dark,
            accent,
            opacity: cfg.settings.opacity,
            blur_radius: 0.0,
            font_size: cfg.settings.font_size,
            anim: 1.0,
            anim_style,
            anim_progress,
            k: eff_k,
            layout,
            center_hover: if center_hover { 1.0 } else { 0.0 },
            is_submenu,
            center_icon,
            context_pill: context_label,
            show_labels: cfg.settings.show_labels && (hover_idx.is_some() || cfg.settings.always_show_labels),
            always_show_labels: cfg.settings.always_show_labels,
            draw_scrim: false,
        };

        render::draw(&mut sub, None, &scene, text);
        pm.draw_pixmap(
            stage.x as i32,
            stage.y as i32,
            sub.as_ref(),
            &tiny_skia::PixmapPaint::default(),
            Transform::identity(),
            None,
        );

        let _ = active_idx;
    }

    // Floating status pill beneath the wheel
    let ts = TypeScale::scaled(k);
    let inspect_idx = hover_idx.or(selected_idx);
    let status_text = if slices.is_empty() {
        "No slices in this level".to_string()
    } else if center_hover {
        if is_submenu {
            "Center Hub: Step back to parent folder".to_string()
        } else {
            format!("Center Hub: {:?}", cfg.settings.center_action)
        }
    } else if let Some(idx) = inspect_idx.and_then(|i| slices.get(i).map(|s| (i, s))) {
        let (i, s) = idx;
        let kind = action_display_name(&s.action);
        if matches!(s.action, Action::Folder) {
            format!(
                "#{} {}  •  Folder ({} items)",
                i + 1,
                s.label,
                s.children.len()
            )
        } else {
            format!("#{} {}  •  {}", i + 1, s.label, kind)
        }
    } else if let Some(hint) = footer_hint {
        if hint.is_empty() {
            return;
        }
        hint.to_string()
    } else {
        format!("{} slices  •  Hover tiles to inspect", slices.len())
    };

    let pill_h = 26.0 * k;
    let pill_w = (text.width(&status_text, ts.supporting) + 28.0 * k)
        .min((rect.w - 20.0 * k).max(120.0 * k))
        .max(120.0 * k);
    let pill_r = FRect::new(
        rect.x + (rect.w - pill_w) * 0.5,
        rect.y + rect.h - pill_h - 2.0 * k,
        pill_w,
        pill_h,
    );
    draw_glass_pill(
        pm,
        pill_r,
        inspect_idx.is_some() || center_hover,
        false,
        k,
        tok,
    );

    text.draw(
        pm,
        &status_text,
        pill_r.x + pill_r.w * 0.5,
        pill_r.y + pill_r.h * 0.5,
        ts.supporting,
        pill_r.w - 18.0 * k,
        if inspect_idx.is_some() || center_hover {
            tok.text_primary
        } else {
            tok.text_secondary
        },
        0.95,
    );
}

pub fn hit_test_wheel_preview(
    rect: FRect,
    px: f32,
    py: f32,
    cfg: &ConfigV1,
    slice_count: usize,
    k: f32,
) -> (Option<usize>, bool) {
    let (stage, eff_k, layout) = stage_geometry(rect, cfg, slice_count, k);
    if !stage.contains(px, py) {
        return (None, false);
    }
    if slice_count == 0 {
        let cx = stage.x + stage.w * 0.5;
        let cy = stage.y + stage.h * 0.5;
        let dist = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
        return (None, dist < layout.dead_zone_radius * eff_k);
    }
    let cx = stage.x + stage.w * 0.5;
    let cy = stage.y + stage.h * 0.5;
    match hit_test_tiles(
        SelectionMode::Pointer,
        (cx as i32, cy as i32),
        (px as i32, py as i32),
        layout,
        eff_k,
        slice_count,
    ) {
        HitResult::Slice(i) => (Some(i), false),
        HitResult::Center => (None, true),
        HitResult::None => (None, false),
    }
}

/// Returns the nearest angular slot index `0..slice_count` for any cursor point around the wheel.
pub fn slot_from_angle(
    rect: FRect,
    px: f32,
    py: f32,
    cfg: &ConfigV1,
    slice_count: usize,
    k: f32,
) -> Option<usize> {
    if slice_count == 0 {
        return None;
    }
    let (stage, _, _) = stage_geometry(rect, cfg, slice_count, k);
    let cx = stage.x + stage.w * 0.5;
    let cy = stage.y + stage.h * 0.5;
    let dx = px - cx;
    let dy = py - cy;
    if dx * dx + dy * dy < 16.0 {
        return None;
    }
    // Slice 0 is at 12 o'clock (angle 0 = -PI/2 in screen coords), clockwise.
    let mut theta = dx.atan2(-dy);
    if theta < 0.0 {
        theta += std::f32::consts::TAU;
    }
    let step = std::f32::consts::TAU / slice_count as f32;
    let idx = ((theta + step * 0.5) / step).floor() as usize % slice_count;
    Some(idx)
}

/// Renders a crisp destination slot halo + position badge during direct wheel drag-and-drop.
pub fn draw_wheel_drag_overlay(
    pm: &mut Pixmap,
    rect: FRect,
    cfg: &ConfigV1,
    slices: &[WheelSlice],
    from_idx: usize,
    target_slot: usize,
    cursor: (f32, f32),
    k: f32,
    tok: &ThemeTokens,
    text: &mut TextEngine,
) {
    let n = slices.len();
    if n == 0 || from_idx >= n || target_slot >= n {
        return;
    }
    let (stage, eff_k, layout) = stage_geometry(rect, cfg, n, k);
    let cx = stage.x + stage.w * 0.5;
    let cy = stage.y + stage.h * 0.5;
    let step = std::f32::consts::TAU / n as f32;
    let radius = layout.menu_radius * eff_k;
    let tile_px = layout.tile_size * eff_k;

    // Destination slot angle & center
    let ta = target_slot as f32 * step;
    let tx = cx + radius * ta.sin();
    let ty = cy - radius * ta.cos();

    // Dashed/bright destination ring around target slot
    let ring_r = tile_px * 0.62;
    if let Some(p) = PathBuilder::from_circle(tx, ty, ring_r) {
        pm.fill_path(
            &p,
            &solid(tok.accent, 0.16),
            tiny_skia::FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &p,
            &solid(tok.accent, 0.95),
            &Stroke {
                width: 2.2 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }

    // Subtle connector line from cursor to target slot
    let mut pb = PathBuilder::new();
    pb.move_to(cursor.0, cursor.1);
    pb.line_to(tx, ty);
    if let Some(lp) = pb.finish() {
        pm.stroke_path(
            &lp,
            &solid(tok.accent, 0.55),
            &Stroke {
                width: 1.5 * k,
                line_cap: tiny_skia::LineCap::Round,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }

    // Position badge pill near the top of the stage
    let label = &slices[from_idx].label;
    let badge = if from_idx == target_slot {
        format!("Dragging \"{label}\"  •  Position #{}", target_slot + 1)
    } else {
        format!(
            "Move \"{label}\"  →  Position #{} (was #{})",
            target_slot + 1,
            from_idx + 1
        )
    };
    let ts = TypeScale::scaled(k);
    let bw = (text.width(&badge, ts.supporting) + 28.0 * k).min(rect.w - 24.0 * k);
    let bh = 28.0 * k;
    let br = FRect::new(rect.x + (rect.w - bw) * 0.5, rect.y + 8.0 * k, bw, bh);
    draw_glass_pill(pm, br, true, false, k, tok);
    text.draw(
        pm,
        &badge,
        br.x + br.w * 0.5,
        br.y + br.h * 0.5,
        ts.supporting,
        bw - 18.0 * k,
        tok.text_primary,
        0.98,
    );
}
