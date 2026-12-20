use crate::render::{readable_foreground, round_rect_path, solid, TextEngine};
use crate::ui_theme::FRect;
use crate::vector_icons;
use tiny_skia::{
    FillRule, GradientStop, Paint, PathBuilder, Pixmap, Point, RadialGradient, SpreadMode, Stroke,
    Transform,
};

#[derive(Clone, Copy, Debug)]
pub struct ThemeTokens {
    pub dark: bool,
    pub bg: [u8; 3],
    pub sidebar: [u8; 3],
    pub surface: [u8; 3],
    pub surface_elevated: [u8; 3],
    pub surface_hover: [u8; 3],
    pub surface_pressed: [u8; 3],
    pub input_bg: [u8; 3],
    pub border_subtle: [u8; 3],
    pub border_strong: [u8; 3],
    pub text_primary: [u8; 3],
    pub text_secondary: [u8; 3],
    pub text_muted: [u8; 3],
    pub accent: [u8; 3],
    pub accent_hover: [u8; 3],
    pub success: [u8; 3],
    pub warning: [u8; 3],
    pub danger: [u8; 3],
    pub info: [u8; 3],
}

impl ThemeTokens {
    pub fn for_theme(dark: bool, accent: [u8; 3]) -> Self {
        let accent_hover = if dark {
            [
                accent[0].saturating_add(18),
                accent[1].saturating_add(18),
                accent[2].saturating_add(18),
            ]
        } else {
            [
                accent[0].saturating_sub(16),
                accent[1].saturating_sub(16),
                accent[2].saturating_sub(16),
            ]
        };
        if dark {
            // Obsidian Mist — Spatial Studio dark theme
            Self {
                dark: true,
                bg: [10, 12, 16],                // #0A0C10
                sidebar: [17, 20, 27],           // #11141B
                surface: [17, 20, 27],           // #11141B
                surface_elevated: [23, 28, 38],  // #171C26
                surface_hover: [30, 37, 51],     // #1E2533
                surface_pressed: [38, 47, 64],   // #262F40
                input_bg: [14, 17, 23],          // #0E1117
                border_subtle: [35, 42, 56],     // #232A38
                border_strong: [54, 65, 84],     // #364154
                text_primary: [243, 245, 249],   // #F3F5F9
                text_secondary: [155, 166, 184], // #9BA6B8
                text_muted: [100, 112, 132],     // #647084
                accent,
                accent_hover,
                success: [52, 211, 153],
                warning: [251, 191, 36],
                danger: [248, 113, 113],
                info: [56, 189, 248],
            }
        } else {
            // Frosted Alabaster — calibrated Fluent light material (no stark flat white boxes)
            Self {
                dark: false,
                bg: [238, 241, 246],               // #EEF1F6
                sidebar: [248, 250, 252],          // #F8FAFC
                surface: [250, 251, 253],          // #FAFBFD
                surface_elevated: [228, 233, 241], // #E4E9F1
                surface_hover: [221, 227, 238],    // #DDE3EE
                surface_pressed: [209, 218, 232],  // #D1DAE8
                input_bg: [255, 255, 255],         // #FFFFFF
                border_subtle: [213, 220, 231],    // #D5DCE7
                border_strong: [179, 191, 209],    // #B3BFD1
                text_primary: [15, 23, 42],        // #0F172A
                text_secondary: [68, 82, 102],     // #445266
                text_muted: [100, 116, 139],       // #64748B
                accent,
                accent_hover,
                success: [16, 185, 129],
                warning: [217, 119, 6],
                danger: [220, 38, 38],
                info: [2, 132, 199],
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TypeScale {
    pub display: f32,
    pub page_title: f32,
    pub section_title: f32,
    pub card_title: f32,
    pub body: f32,
    pub supporting: f32,
    pub label: f32,
    pub meta: f32,
}

impl TypeScale {
    pub fn scaled(k: f32) -> Self {
        Self {
            display: 28.0 * k,
            page_title: 24.0 * k,
            section_title: 17.5 * k,
            card_title: 15.0 * k,
            body: 14.0 * k,
            supporting: 12.5 * k,
            label: 12.0 * k,
            meta: 11.5 * k,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ControlState {
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    pub selected: bool,
    pub disabled: bool,
    pub error: bool,
}

impl ControlState {
    pub fn normal() -> Self {
        Self::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
    Danger,
    SoftAccent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

pub fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t).round() as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t).round() as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t).round() as u8,
    ]
}

pub fn draw_focus_ring(pm: &mut Pixmap, r: FRect, radius: f32, k: f32, tok: &ThemeTokens) {
    let pad = 2.5 * k;
    if let Some(p) = round_rect_path(
        r.x - pad,
        r.y - pad,
        r.w + pad * 2.0,
        r.h + pad * 2.0,
        radius + pad * 0.7,
    ) {
        pm.stroke_path(
            &p,
            &solid(tok.accent, 0.85),
            &Stroke {
                width: 2.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
}

pub fn draw_panel(
    pm: &mut Pixmap,
    r: FRect,
    radius: f32,
    elevated: bool,
    selected: bool,
    ambient_glow: bool,
    k: f32,
    tok: &ThemeTokens,
) {
    let bg = if elevated {
        tok.surface_elevated
    } else {
        tok.surface
    };
    let alpha = if tok.dark { 0.86 } else { 0.94 };
    let border = if selected {
        tok.accent
    } else {
        tok.border_subtle
    };

    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, radius) {
        pm.fill_path(
            &p,
            &solid(bg, alpha),
            FillRule::Winding,
            Transform::identity(),
            None,
        );

        if ambient_glow && r.w > 40.0 && r.h > 40.0 {
            let cx = r.x + r.w * 0.5;
            let cy = r.y + r.h * 0.48;
            let rad = (r.w.min(r.h) * 0.65).max(24.0);
            let peak = if tok.dark { 36 } else { 20 };
            if let Some(sh) = RadialGradient::new(
                Point::from_xy(cx, cy),
                Point::from_xy(cx, cy),
                rad,
                vec![
                    GradientStop::new(
                        0.0,
                        tiny_skia::Color::from_rgba8(
                            tok.accent[0],
                            tok.accent[1],
                            tok.accent[2],
                            peak,
                        ),
                    ),
                    GradientStop::new(
                        0.62,
                        tiny_skia::Color::from_rgba8(
                            tok.accent[0],
                            tok.accent[1],
                            tok.accent[2],
                            peak / 4,
                        ),
                    ),
                    GradientStop::new(1.0, tiny_skia::Color::TRANSPARENT),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let mut gp = Paint::default();
                gp.shader = sh;
                gp.anti_alias = true;
                pm.fill_path(&p, &gp, FillRule::Winding, Transform::identity(), None);
            }
        }

        // Top subtle specular rim for layered glass depth
        if tok.dark && r.w > 24.0 && r.h > 24.0 {
            let mut top_pb = PathBuilder::new();
            let inset = radius.min(r.w * 0.4);
            top_pb.move_to(r.x + inset, r.y + 0.8 * k);
            top_pb.line_to(r.x + r.w - inset, r.y + 0.8 * k);
            if let Some(tp) = top_pb.finish() {
                pm.stroke_path(
                    &tp,
                    &solid([255, 255, 255], if elevated { 0.11 } else { 0.065 }),
                    &Stroke {
                        width: 1.0 * k,
                        ..Stroke::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
        }

        pm.stroke_path(
            &p,
            &solid(
                border,
                if selected {
                    0.92
                } else if tok.dark {
                    0.55
                } else {
                    0.78
                },
            ),
            &Stroke {
                width: if selected { 1.4 * k } else { 1.0 * k },
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
}

/// Soft ambient illumination gradient painted directly onto the open Spatial Studio canvas.
pub fn draw_ambient_canvas_glow(
    pm: &mut Pixmap,
    cx: f32,
    cy: f32,
    radius: f32,
    color: [u8; 3],
    peak_alpha: u8,
) {
    let rad = radius.max(20.0);
    if let (Some(sh), Some(p)) = (
        RadialGradient::new(
            Point::from_xy(cx, cy),
            Point::from_xy(cx, cy),
            rad,
            vec![
                GradientStop::new(
                    0.0,
                    tiny_skia::Color::from_rgba8(color[0], color[1], color[2], peak_alpha),
                ),
                GradientStop::new(
                    0.45,
                    tiny_skia::Color::from_rgba8(color[0], color[1], color[2], peak_alpha / 3),
                ),
                GradientStop::new(1.0, tiny_skia::Color::TRANSPARENT),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ),
        PathBuilder::from_circle(cx, cy, rad),
    ) {
        let mut gp = Paint::default();
        gp.shader = sh;
        gp.anti_alias = true;
        pm.fill_path(&p, &gp, FillRule::Winding, Transform::identity(), None);
    }
}

/// Multi-pass soft elevation shadow beneath floating rails, docks, and dialogs.
pub fn draw_soft_shadow(pm: &mut Pixmap, r: FRect, radius: f32, k: f32, dark: bool) {
    let base_a = if dark { 0.065 } else { 0.016 };
    for i in (1..=4).rev() {
        let sp = i as f32 * 2.0 * k;
        let dy = i as f32 * 1.2 * k;
        if let Some(p) = round_rect_path(
            r.x - sp * 0.55,
            r.y - sp * 0.2 + dy,
            r.w + sp * 1.1,
            r.h + sp * 0.75,
            radius + sp * 0.35,
        ) {
            pm.fill_path(
                &p,
                &solid([0, 0, 0], base_a * (1.0 - i as f32 * 0.14)),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
}

/// Airy tonal sheet with crisp Fluent border.
pub fn draw_floating_sheet(
    pm: &mut Pixmap,
    r: FRect,
    radius: f32,
    alpha: f32,
    elevated: bool,
    k: f32,
    tok: &ThemeTokens,
) {
    let bg = if elevated {
        tok.surface_elevated
    } else {
        tok.surface
    };
    let fill_a = if tok.dark {
        alpha.clamp(0.0, 1.0)
    } else {
        1.0
    };
    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, radius) {
        pm.fill_path(
            &p,
            &solid(bg, fill_a),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        // Subtle top-edge highlight in dark mode only
        if tok.dark && r.w > 28.0 && r.h > 20.0 {
            let mut top_pb = PathBuilder::new();
            let inset = radius.min(r.w * 0.42);
            top_pb.move_to(r.x + inset, r.y + 0.75 * k);
            top_pb.line_to(r.x + r.w - inset, r.y + 0.75 * k);
            if let Some(tp) = top_pb.finish() {
                pm.stroke_path(
                    &tp,
                    &solid([255, 255, 255], 0.065),
                    &Stroke {
                        width: 1.0 * k,
                        ..Stroke::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
        }
        // Crisp 1px hairline outline
        let outline_a = if tok.dark { 0.65 } else { 0.92 };
        pm.stroke_path(
            &p,
            &solid(tok.border_subtle, outline_a),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
}

/// Sleek flat pill used for telemetry chips, workspace pills, and status readouts.
pub fn draw_segmented_track(pm: &mut Pixmap, r: FRect, radius: f32, k: f32, tok: &ThemeTokens) {
    let track_bg = if tok.dark {
        mix_rgb(tok.bg, tok.surface_elevated, 0.50)
    } else {
        mix_rgb(tok.bg, tok.surface_elevated, 0.85)
    };
    let track_border = if tok.dark {
        [255, 255, 255]
    } else {
        [15, 23, 42]
    };
    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, radius) {
        pm.fill_path(
            &p,
            &solid(track_bg, if tok.dark { 0.86 } else { 0.92 }),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &p,
            &solid(track_border, if tok.dark { 0.06 } else { 0.07 }),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
}

pub fn draw_glass_pill(
    pm: &mut Pixmap,
    r: FRect,
    active: bool,
    hovered: bool,
    k: f32,
    tok: &ThemeTokens,
) {
    let radius = (r.h * 0.34).max(7.0 * k);
    let bg = if active {
        if tok.dark {
            mix_rgb(tok.surface_elevated, tok.accent, 0.22)
        } else {
            [255, 255, 255]
        }
    } else if hovered {
        if tok.dark {
            tok.surface_hover
        } else {
            mix_rgb(tok.surface_elevated, [255, 255, 255], 0.60)
        }
    } else if tok.dark {
        mix_rgb(tok.bg, tok.surface_elevated, 0.52)
    } else {
        mix_rgb(tok.surface_elevated, [255, 255, 255], 0.30)
    };
    let bg_a = if tok.dark {
        if active { 0.96 } else if hovered { 0.85 } else { 0.68 }
    } else if active {
        0.98
    } else if hovered {
        0.85
    } else {
        0.65
    };
    let border_rgb = if active {
        if tok.dark {
            mix_rgb(tok.accent, [255, 255, 255], 0.14)
        } else {
            mix_rgb(tok.accent, [15, 23, 42], 0.06)
        }
    } else if hovered {
        tok.border_strong
    } else if tok.dark {
        [255, 255, 255]
    } else {
        [15, 23, 42]
    };
    let border_a = if active {
        if tok.dark { 0.54 } else { 0.44 }
    } else if hovered {
        0.48
    } else if tok.dark {
        0.07
    } else {
        0.08
    };
    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, radius) {
        pm.fill_path(
            &p,
            &solid(bg, bg_a),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        // Subtle 1px top-edge specular highlight for Fluent depth (no heavy shadows)
        if active || (!tok.dark && hovered) {
            let mut hl = PathBuilder::new();
            hl.move_to(r.x + radius * 0.6, r.y + 1.0 * k);
            hl.line_to(r.x + r.w - radius * 0.6, r.y + 1.0 * k);
            if let Some(hp) = hl.finish() {
                pm.stroke_path(
                    &hp,
                    &solid([255, 255, 255], if tok.dark { 0.10 } else { 0.78 }),
                    &Stroke {
                        width: 1.0 * k,
                        ..Stroke::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
        }
        pm.stroke_path(
            &p,
            &solid(border_rgb, border_a),
            &Stroke {
                width: (if active { 1.15 } else { 1.0 }) * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
}

/// Slim vertical navigation rail for the Spatial Studio shell.
pub fn draw_spatial_rail(pm: &mut Pixmap, r: FRect, k: f32, tok: &ThemeTokens) {
    let radius = 14.0 * k;
    if tok.dark {
        draw_soft_shadow(pm, r, radius, k, true);
    }
    draw_floating_sheet(
        pm,
        r,
        radius,
        if tok.dark { 0.94 } else { 1.0 },
        false,
        k,
        tok,
    );
}

/// Action dock centered below the Home wheel.
pub fn draw_floating_dock(pm: &mut Pixmap, r: FRect, k: f32, tok: &ThemeTokens) {
    let radius = 14.0 * k;
    if tok.dark {
        draw_soft_shadow(pm, r, radius, k, true);
    }
    draw_floating_sheet(
        pm,
        r,
        radius,
        if tok.dark { 0.95 } else { 1.0 },
        tok.dark,
        k,
        tok,
    );
}

pub fn draw_input_field(
    pm: &mut Pixmap,
    r: FRect,
    radius: f32,
    focused: bool,
    k: f32,
    tok: &ThemeTokens,
) {
    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, radius) {
        pm.fill_path(
            &p,
            &solid(tok.input_bg, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        let border = if focused {
            tok.accent
        } else {
            tok.border_subtle
        };
        pm.stroke_path(
            &p,
            &solid(border, if focused { 0.95 } else { 0.9 }),
            &Stroke {
                width: (if focused { 1.5 } else { 1.0 }) * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
}

pub fn draw_separator(pm: &mut Pixmap, x: f32, y: f32, w: f32, k: f32, tok: &ThemeTokens) {
    if let Some(p) = round_rect_path(x, y, w.max(1.0), 1.0 * k, 0.0) {
        pm.fill_path(
            &p,
            &solid(tok.border_subtle, 0.85),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

#[allow(dead_code)]
pub fn draw_vertical_separator(pm: &mut Pixmap, x: f32, y: f32, h: f32, k: f32, tok: &ThemeTokens) {
    if let Some(p) = round_rect_path(x, y, 1.0 * k, h.max(1.0), 0.0) {
        pm.fill_path(
            &p,
            &solid(tok.border_subtle, 0.85),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

#[allow(dead_code)]
pub fn draw_section_header(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    x: f32,
    y: f32,
    title: &str,
    subtitle: Option<&str>,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let ts = TypeScale::scaled(k);
    text.draw_heading_left(
        pm,
        title,
        x,
        y + 10.0 * k,
        ts.section_title,
        740.0 * k,
        tok.text_primary,
        0.98,
    );
    if let Some(sub) = subtitle {
        text.draw_left(
            pm,
            sub,
            x,
            y + 32.0 * k,
            ts.supporting,
            820.0 * k,
            tok.text_secondary,
            0.9,
        );
        y + 52.0 * k
    } else {
        y + 30.0 * k
    }
}

/// Clean Spatial Studio open-canvas group heading with a hairline divider (no boxed card).
pub fn draw_group_heading(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    x: f32,
    y: f32,
    w: f32,
    title: &str,
    subtitle: Option<&str>,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let ts = TypeScale::scaled(k);
    text.draw_heading_left(
        pm,
        title,
        x,
        y + 10.0 * k,
        ts.section_title,
        w,
        tok.text_primary,
        0.98,
    );
    let mut ny = y + 26.0 * k;
    if let Some(sub) = subtitle {
        text.draw_left(
            pm,
            sub,
            x,
            y + 32.0 * k,
            ts.supporting,
            w,
            tok.text_muted,
            0.92,
        );
        ny = y + 46.0 * k;
    }
    draw_separator(pm, x, ny, w, k, tok);
    ny + 14.0 * k
}

/// Subtle open tonal row highlight used in Spatial Studio lists and preference rows.
pub fn draw_tonal_row(
    pm: &mut Pixmap,
    r: FRect,
    hovered: bool,
    selected: bool,
    draw_bottom_divider: bool,
    k: f32,
    tok: &ThemeTokens,
) {
    let rad = 10.0 * k;
    if selected || hovered {
        let bg = if selected {
            mix_rgb(
                tok.surface_elevated,
                tok.accent,
                if tok.dark { 0.18 } else { 0.12 },
            )
        } else {
            tok.surface_hover
        };
        if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, rad) {
            pm.fill_path(
                &p,
                &solid(bg, if selected { 0.92 } else { 0.65 }),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            if selected {
                pm.stroke_path(
                    &p,
                    &solid(tok.accent, 0.48),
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
    if draw_bottom_divider && !selected {
        draw_separator(
            pm,
            r.x + 10.0 * k,
            r.y + r.h,
            (r.w - 20.0 * k).max(10.0),
            k,
            tok,
        );
    }
}

pub fn draw_button_v2(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    r: FRect,
    label: &str,
    icon: Option<&str>,
    variant: ButtonVariant,
    state: ControlState,
    k: f32,
    tok: &ThemeTokens,
) {
    let radius = 8.0 * k;
    let alpha = if state.disabled { 0.45 } else { 1.0 };

    let (bg, border, fg) = match variant {
        ButtonVariant::Primary => {
            let base = if state.pressed {
                mix_rgb(tok.accent, [0, 0, 0], 0.14)
            } else if state.hovered {
                tok.accent_hover
            } else {
                tok.accent
            };
            (base, base, readable_foreground(base))
        }
        ButtonVariant::Secondary => {
            let base = if state.pressed {
                tok.surface_pressed
            } else if state.hovered {
                tok.surface_hover
            } else if tok.dark {
                tok.surface_elevated
            } else {
                tok.input_bg
            };
            let bdr = if state.error {
                tok.danger
            } else if state.hovered || state.focused {
                tok.border_strong
            } else {
                tok.border_subtle
            };
            (base, bdr, tok.text_primary)
        }
        ButtonVariant::Ghost => {
            let base = if state.pressed {
                tok.surface_pressed
            } else if state.hovered {
                tok.surface_hover
            } else {
                tok.bg
            };
            let bdr = if state.hovered {
                tok.border_subtle
            } else {
                base
            };
            (
                base,
                bdr,
                if state.hovered {
                    tok.text_primary
                } else {
                    tok.text_secondary
                },
            )
        }
        ButtonVariant::Danger => {
            let soft = mix_rgb(
                tok.surface,
                tok.danger,
                if state.hovered { 0.26 } else { 0.14 },
            );
            (soft, tok.danger, tok.danger)
        }
        ButtonVariant::SoftAccent => {
            let soft = mix_rgb(
                tok.surface,
                tok.accent,
                if state.hovered {
                    0.26
                } else if state.selected {
                    0.18
                } else {
                    0.14
                },
            );
            let bdr = if state.selected {
                tok.accent
            } else {
                mix_rgb(tok.border_subtle, tok.accent, 0.55)
            };
            (soft, bdr, tok.text_primary)
        }
    };

    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, radius) {
        if variant != ButtonVariant::Ghost || state.hovered || state.pressed {
            pm.fill_path(
                &p,
                &solid(bg, alpha),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        if variant != ButtonVariant::Primary && (variant != ButtonVariant::Ghost || state.hovered) {
            let sw = if state.selected && variant == ButtonVariant::SoftAccent {
                1.5 * k
            } else {
                1.0 * k
            };
            pm.stroke_path(
                &p,
                &solid(border, alpha * 0.92),
                &Stroke {
                    width: sw,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
    }

    if state.focused && !state.disabled {
        draw_focus_ring(pm, r, radius, k, tok);
    }

    let font_px = 13.0 * k;
    let icon_sz = 14.5 * k;
    let gap = 7.0 * k;
    let text_w = if label.is_empty() {
        0.0
    } else {
        text.width_role(1, label, font_px)
    };

    if let Some(ic) = icon {
        if label.is_empty() {
            vector_icons::draw_vector_icon(
                pm,
                ic,
                r.x + r.w * 0.5,
                r.y + r.h * 0.5,
                icon_sz,
                fg,
                alpha,
            );
        } else {
            let total_w = icon_sz + gap + text_w;
            let start_x = (r.x + (r.w - total_w) * 0.5).max(r.x + 8.0 * k);
            vector_icons::draw_vector_icon(
                pm,
                ic,
                start_x + icon_sz * 0.5,
                r.y + r.h * 0.5,
                icon_sz,
                fg,
                alpha,
            );
            text.draw_heading_left(
                pm,
                label,
                start_x + icon_sz + gap,
                r.y + r.h * 0.5,
                font_px,
                (r.x + r.w - (start_x + icon_sz + gap) - 6.0 * k).max(16.0),
                fg,
                alpha * 0.98,
            );
        }
    } else {
        text.draw_heading(
            pm,
            label,
            r.x + r.w * 0.5,
            r.y + r.h * 0.5,
            font_px,
            r.w - 14.0 * k,
            fg,
            alpha * 0.98,
        );
    }
}

pub fn draw_badge(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    x: f32,
    cy: f32,
    label: &str,
    tone: BadgeTone,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    draw_status_badge(pm, text, x, cy, label, tone, false, k, tok)
}

pub fn draw_status_badge(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    x: f32,
    cy: f32,
    label: &str,
    tone: BadgeTone,
    with_dot: bool,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let font_px = 10.5 * k;
    let pad_x = 8.0 * k;
    let dot_space = if with_dot { 11.0 * k } else { 0.0 };
    let h = 21.0 * k;
    let w = text.width(label, font_px) + pad_x * 2.0 + dot_space;
    let r = FRect::new(x, cy - h * 0.5, w, h);

    let tint = match tone {
        BadgeTone::Neutral => tok.surface_elevated,
        BadgeTone::Accent => tok.accent,
        BadgeTone::Success => tok.success,
        BadgeTone::Warning => tok.warning,
        BadgeTone::Danger => tok.danger,
    };
    let bg = if tone == BadgeTone::Neutral {
        tok.surface_elevated
    } else {
        mix_rgb(tok.surface, tint, if tok.dark { 0.22 } else { 0.14 })
    };
    let fg = if tone == BadgeTone::Neutral {
        tok.text_secondary
    } else {
        tint
    };

    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, h * 0.5) {
        pm.fill_path(
            &p,
            &solid(bg, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &p,
            &solid(
                mix_rgb(
                    tok.border_subtle,
                    tint,
                    if tone == BadgeTone::Neutral {
                        0.0
                    } else {
                        0.45
                    },
                ),
                0.75,
            ),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    if with_dot {
        if let Some(dp) = PathBuilder::from_circle(r.x + pad_x + 3.0 * k, cy, 3.0 * k) {
            pm.fill_path(
                &dp,
                &solid(fg, 0.96),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
    text.draw_left(
        pm,
        label,
        r.x + pad_x + dot_space,
        cy,
        font_px,
        w - pad_x,
        fg,
        0.98,
    );
    w
}

pub fn draw_keycap(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    x: f32,
    cy: f32,
    label: &str,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let font_px = 11.5 * k;
    let w = (text.width_role(2, label, font_px) + 16.0 * k).max(26.0 * k);
    let h = 24.0 * k;
    let r = FRect::new(x, cy - h * 0.5, w, h);
    if let Some(sh) = round_rect_path(r.x, r.y + 1.5 * k, r.w, r.h, 6.0 * k) {
        pm.fill_path(
            &sh,
            &solid(tok.border_strong, 0.55),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, 6.0 * k) {
        pm.fill_path(
            &p,
            &solid(tok.surface_elevated, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &p,
            &solid(tok.border_strong, 0.9),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    text.draw_mono(
        pm,
        label,
        r.x + r.w * 0.5,
        cy,
        font_px,
        w,
        tok.text_primary,
        0.96,
    );
    w
}

pub fn draw_shortcut_pills(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    mut x: f32,
    cy: f32,
    chord: &str,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let start_x = x;
    let parts: Vec<&str> = chord
        .split('+')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return 0.0;
    }
    for (i, part) in parts.iter().enumerate() {
        let cap = format_key_token(part);
        let w = draw_keycap(pm, text, x, cy, &cap, k, tok);
        x += w + 4.0 * k;
        if i + 1 < parts.len() {
            text.draw(
                pm,
                "+",
                x + 2.0 * k,
                cy,
                10.5 * k,
                10.0 * k,
                tok.text_muted,
                0.85,
            );
            x += 8.0 * k;
        }
    }
    x - start_x
}

fn format_key_token(raw: &str) -> String {
    match raw.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => "Ctrl".into(),
        "alt" | "menu" => "Alt".into(),
        "shift" => "Shift".into(),
        "win" | "lwin" | "rwin" => "Win".into(),
        "esc" | "escape" => "Esc".into(),
        "enter" | "return" => "Enter".into(),
        "space" => "Space".into(),
        "tab" => "Tab".into(),
        "backspace" | "back" => "Backspace".into(),
        "mediaplaypause" | "media_play_pause" => "Play/Pause".into(),
        "medianext" | "media_next" => "Next".into(),
        "mediaprev" | "media_prev" => "Prev".into(),
        "volumeup" | "volume_up" => "Vol+".into(),
        "volumedown" | "volume_down" => "Vol-".into(),
        "volumemute" | "volume_mute" => "Mute".into(),
        other if other.len() == 1 => other.to_ascii_uppercase(),
        other => {
            let mut chs = other.chars();
            match chs.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chs.as_str()),
                None => String::new(),
            }
        }
    }
}

pub fn draw_toggle_v2(
    pm: &mut Pixmap,
    r: FRect,
    on: bool,
    state: ControlState,
    k: f32,
    tok: &ThemeTokens,
) {
    let rad = r.h * 0.5;
    let bg = if on {
        if state.hovered {
            tok.accent_hover
        } else {
            tok.accent
        }
    } else if state.hovered {
        tok.surface_hover
    } else {
        tok.surface_elevated
    };
    let alpha = if state.disabled { 0.45 } else { 1.0 };

    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, rad) {
        pm.fill_path(
            &p,
            &solid(bg, alpha),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        if !on {
            pm.stroke_path(
                &p,
                &solid(
                    if state.hovered {
                        tok.border_strong
                    } else {
                        tok.border_subtle
                    },
                    alpha,
                ),
                &Stroke {
                    width: 1.0 * k,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
    }

    let knob_d = r.h - 6.0 * k;
    let kx = if on {
        r.x + r.w - knob_d - 3.0 * k
    } else {
        r.x + 3.0 * k
    };
    let ky = r.y + 3.0 * k;
    if let Some(kp) = round_rect_path(kx, ky, knob_d, knob_d, knob_d * 0.5) {
        let knob_rgb = if on {
            readable_foreground(tok.accent)
        } else {
            tok.text_secondary
        };
        pm.fill_path(
            &kp,
            &solid(knob_rgb, alpha),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }

    if state.focused && !state.disabled {
        draw_focus_ring(pm, r, rad, k, tok);
    }
}

pub fn draw_slider_v2(
    pm: &mut Pixmap,
    r: FRect,
    frac: f32,
    state: ControlState,
    k: f32,
    tok: &ThemeTokens,
) {
    let frac = frac.clamp(0.0, 1.0);
    let track_h = 5.0 * k;
    let ty = r.y + (r.h - track_h) * 0.5;
    if let Some(tp) = round_rect_path(r.x, ty, r.w, track_h, track_h * 0.5) {
        pm.fill_path(
            &tp,
            &solid(tok.surface_elevated, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    let fill_w = (r.w * frac).max(track_h);
    if let Some(fp) = round_rect_path(r.x, ty, fill_w, track_h, track_h * 0.5) {
        pm.fill_path(
            &fp,
            &solid(tok.accent, 0.95),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    let knob_r = if state.pressed || state.hovered {
        8.5 * k
    } else {
        7.0 * k
    };
    let kx = r.x + r.w * frac;
    let ky = r.y + r.h * 0.5;
    if let Some(kp) = PathBuilder::from_circle(kx, ky, knob_r) {
        pm.fill_path(
            &kp,
            &solid(tok.text_primary, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &kp,
            &solid(tok.accent, 1.0),
            &Stroke {
                width: 2.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    if state.focused {
        draw_focus_ring(pm, r, 6.0 * k, k, tok);
    }
}

pub fn draw_segmented_v2(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    r: FRect,
    labels: &[&str],
    selected: usize,
    hovered_idx: Option<usize>,
    focused: bool,
    k: f32,
    tok: &ThemeTokens,
) {
    let rad = 8.0 * k;
    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, rad) {
        pm.fill_path(
            &p,
            &solid(tok.input_bg, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &p,
            &solid(tok.border_subtle, 0.9),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    if labels.is_empty() {
        return;
    }
    let pad = 3.0 * k;
    let seg_w = (r.w - pad * 2.0) / labels.len() as f32;
    for (i, label) in labels.iter().enumerate() {
        let sx = r.x + pad + i as f32 * seg_w;
        let sr = FRect::new(sx, r.y + pad, seg_w, r.h - pad * 2.0);
        let is_sel = i == selected;
        let is_hov = hovered_idx == Some(i);
        if is_sel || is_hov {
            if let Some(sp) = round_rect_path(sr.x, sr.y, sr.w, sr.h, 6.0 * k) {
                let bg = if is_sel {
                    tok.accent
                } else {
                    tok.surface_hover
                };
                pm.fill_path(
                    &sp,
                    &solid(bg, 1.0),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        let fg = if is_sel {
            readable_foreground(tok.accent)
        } else if is_hov {
            tok.text_primary
        } else {
            tok.text_secondary
        };
        text.draw_heading(
            pm,
            label,
            sr.x + sr.w * 0.5,
            sr.y + sr.h * 0.5,
            12.6 * k,
            sr.w - 8.0 * k,
            fg,
            0.98,
        );
    }
    if focused {
        draw_focus_ring(pm, r, rad, k, tok);
    }
}

pub fn draw_dropdown_trigger(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    r: FRect,
    value: &str,
    open: bool,
    state: ControlState,
    k: f32,
    tok: &ThemeTokens,
) {
    let rad = 8.0 * k;
    let bg = if state.hovered || open {
        tok.surface_hover
    } else {
        tok.input_bg
    };
    let bdr = if open || state.focused {
        tok.accent
    } else if state.hovered {
        tok.border_strong
    } else {
        tok.border_subtle
    };
    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, rad) {
        pm.fill_path(
            &p,
            &solid(bg, 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &p,
            &solid(bdr, 0.95),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    if state.focused {
        draw_focus_ring(pm, r, rad, k, tok);
    }
    text.draw_left(
        pm,
        value,
        r.x + 12.0 * k,
        r.y + r.h * 0.5,
        12.2 * k,
        r.w - 34.0 * k,
        tok.text_primary,
        0.96,
    );
    let cx = r.x + r.w - 16.0 * k;
    let cy = r.y + r.h * 0.5;
    let mut pb = PathBuilder::new();
    if open {
        pb.move_to(cx - 4.0 * k, cy + 2.0 * k);
        pb.line_to(cx, cy - 2.0 * k);
        pb.line_to(cx + 4.0 * k, cy + 2.0 * k);
    } else {
        pb.move_to(cx - 4.0 * k, cy - 2.0 * k);
        pb.line_to(cx, cy + 2.0 * k);
        pb.line_to(cx + 4.0 * k, cy - 2.0 * k);
    }
    if let Some(cp) = pb.finish() {
        pm.stroke_path(
            &cp,
            &solid(tok.text_secondary, 0.9),
            &Stroke {
                width: 1.6 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
}

pub fn draw_dropdown_menu(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    anchor: FRect,
    items: &[&str],
    selected: usize,
    hovered: Option<usize>,
    k: f32,
    tok: &ThemeTokens,
) -> Vec<(FRect, usize)> {
    let row_h = 30.0 * k;
    let pad = 4.0 * k;
    let menu_h = items.len() as f32 * row_h + pad * 2.0;
    let max_y = pm.height() as f32 - menu_h - 8.0 * k;
    let my = if anchor.y + anchor.h + 4.0 * k <= max_y {
        anchor.y + anchor.h + 4.0 * k
    } else {
        (anchor.y - menu_h - 4.0 * k).max(8.0 * k)
    };
    let mr = FRect::new(anchor.x, my, anchor.w, menu_h);
    if let Some(sh) = round_rect_path(mr.x, mr.y + 3.0 * k, mr.w, mr.h, 10.0 * k) {
        pm.fill_path(
            &sh,
            &solid([0, 0, 0], 0.35),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    draw_panel(pm, mr, 10.0 * k, true, false, false, k, tok);
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let ir = FRect::new(
            mr.x + pad,
            mr.y + pad + i as f32 * row_h,
            mr.w - pad * 2.0,
            row_h,
        );
        let is_sel = i == selected;
        let is_hov = hovered == Some(i);
        if is_sel || is_hov {
            if let Some(p) = round_rect_path(ir.x, ir.y, ir.w, ir.h, 6.0 * k) {
                let bg = if is_sel {
                    mix_rgb(tok.surface_elevated, tok.accent, 0.22)
                } else {
                    tok.surface_hover
                };
                pm.fill_path(
                    &p,
                    &solid(bg, 1.0),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        text.draw_left(
            pm,
            item,
            ir.x + 10.0 * k,
            ir.y + ir.h * 0.5,
            12.0 * k,
            ir.w - 30.0 * k,
            if is_sel { tok.accent } else { tok.text_primary },
            0.98,
        );
        if is_sel {
            vector_icons::draw_vector_icon(
                pm,
                "check",
                ir.x + ir.w - 14.0 * k,
                ir.y + ir.h * 0.5,
                13.0 * k,
                tok.accent,
                1.0,
            );
        }
        out.push((ir, i));
    }
    out
}

pub fn draw_empty_state(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    r: FRect,
    icon: &str,
    title: &str,
    description: &str,
    k: f32,
    tok: &ThemeTokens,
) {
    draw_panel(pm, r, 12.0 * k, false, false, false, k, tok);
    let cx = r.x + r.w * 0.5;
    let cy = r.y + r.h * 0.5 - 18.0 * k;
    if let Some(ic_bg) = round_rect_path(cx - 22.0 * k, cy - 22.0 * k, 44.0 * k, 44.0 * k, 12.0 * k)
    {
        pm.fill_path(
            &ic_bg,
            &solid(mix_rgb(tok.surface, tok.accent, 0.14), 1.0),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    vector_icons::draw_vector_icon(pm, icon, cx, cy, 20.0 * k, tok.accent, 1.0);
    text.draw(
        pm,
        title,
        cx,
        cy + 36.0 * k,
        14.0 * k,
        r.w - 40.0 * k,
        tok.text_primary,
        0.98,
    );
    text.draw(
        pm,
        description,
        cx,
        cy + 56.0 * k,
        12.0 * k,
        r.w - 48.0 * k,
        tok.text_secondary,
        0.9,
    );
}

/// Tooltip placed cleanly to the right of a vertical rail item.
pub fn draw_tooltip_right(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    left_x: f32,
    center_y: f32,
    tip: &str,
    k: f32,
    tok: &ThemeTokens,
) {
    let font_px = 12.0 * k;
    let w = (text.width_role(1, tip, font_px) + 20.0 * k).min(240.0 * k);
    let h = 28.0 * k;
    let x = left_x.clamp(8.0 * k, (pm.width() as f32 - w - 8.0 * k).max(8.0 * k));
    let y = (center_y - h * 0.5).clamp(8.0 * k, (pm.height() as f32 - h - 8.0 * k).max(8.0 * k));
    if let Some(p) = round_rect_path(x, y, w, h, 8.0 * k) {
        pm.fill_path(
            &p,
            &solid(tok.surface_elevated, 0.98),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &p,
            &solid(tok.border_strong, 0.85),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    text.draw_heading(
        pm,
        tip,
        x + w * 0.5,
        y + h * 0.5,
        font_px,
        w - 14.0 * k,
        tok.text_primary,
        0.98,
    );
}

pub fn draw_tooltip(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    anchor_x: f32,
    anchor_y: f32,
    tip: &str,
    k: f32,
    tok: &ThemeTokens,
) {
    let font_px = 11.2 * k;
    let w = (text.width(tip, font_px) + 18.0 * k).min(300.0 * k);
    let h = 26.0 * k;
    let max_x = (pm.width() as f32 - w - 8.0 * k).max(8.0 * k);
    let x = (anchor_x - w * 0.5).clamp(8.0 * k, max_x);
    let y = (anchor_y - h - 8.0 * k).max(8.0 * k);
    if let Some(p) = round_rect_path(x, y, w, h, 6.0 * k) {
        pm.fill_path(
            &p,
            &solid(tok.surface_elevated, 0.98),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &p,
            &solid(tok.border_strong, 0.95),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    text.draw(
        pm,
        tip,
        x + w * 0.5,
        y + h * 0.5,
        font_px,
        w - 12.0 * k,
        tok.text_primary,
        0.98,
    );
}

pub fn draw_confirm_dialog(
    pm: &mut Pixmap,
    text: &mut TextEngine,
    title: &str,
    body: &str,
    confirm_label: &str,
    danger: bool,
    hover_cancel: bool,
    hover_confirm: bool,
    k: f32,
    tok: &ThemeTokens,
) -> (FRect, FRect) {
    if let Some(bg) = round_rect_path(0.0, 0.0, pm.width() as f32, pm.height() as f32, 0.0) {
        pm.fill_path(
            &bg,
            &solid([0, 0, 0], 0.58),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    let dw = (430.0 * k).min(pm.width() as f32 - 48.0 * k);
    let dh = 172.0 * k;
    let dx = (pm.width() as f32 - dw) * 0.5;
    let dy = (pm.height() as f32 - dh) * 0.5;
    let dr = FRect::new(dx, dy, dw, dh);
    draw_soft_shadow(pm, dr, 16.0 * k, k, tok.dark);
    draw_floating_sheet(
        pm,
        dr,
        16.0 * k,
        if tok.dark { 0.96 } else { 0.99 },
        true,
        k,
        tok,
    );

    text.draw_left(
        pm,
        title,
        dx + 22.0 * k,
        dy + 28.0 * k,
        15.5 * k,
        dw - 44.0 * k,
        tok.text_primary,
        0.98,
    );
    text.draw_left(
        pm,
        body,
        dx + 22.0 * k,
        dy + 58.0 * k,
        12.2 * k,
        dw - 44.0 * k,
        tok.text_secondary,
        0.92,
    );

    let btn_w = 108.0 * k;
    let btn_h = 34.0 * k;
    let by = dy + dh - btn_h - 18.0 * k;
    let confirm_r = FRect::new(dx + dw - btn_w - 22.0 * k, by, btn_w, btn_h);
    let cancel_r = FRect::new(confirm_r.x - btn_w - 10.0 * k, by, btn_w, btn_h);

    draw_button_v2(
        pm,
        text,
        cancel_r,
        "Cancel",
        None,
        ButtonVariant::Secondary,
        ControlState {
            hovered: hover_cancel,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    draw_button_v2(
        pm,
        text,
        confirm_r,
        confirm_label,
        None,
        if danger {
            ButtonVariant::Danger
        } else {
            ButtonVariant::Primary
        },
        ControlState {
            hovered: hover_confirm,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    (cancel_r, confirm_r)
}
