use crate::config::SelectionMode;
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadialLayout {
    pub menu_radius: f32,
    pub tile_size: f32,
    pub hub_radius: f32,
    pub dead_zone_radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitResult {
    Center,
    Slice(usize),
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelAnchor {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelPlacement {
    pub dx: f32,
    pub dy: f32,
    pub anchor: LabelAnchor,
}

/// Compute balanced floating-tile spacing, dynamic ring radius, and constant hub size.
/// Shared identically between the live overlay and the Settings live preview.
pub fn compute_radial_layout(
    item_count: usize,
    wheel_diameter: f32,
    base_tile_size: f32,
    tile_spacing: f32,
    inner_ratio: f32,
    max_viewport_dim: f32,
) -> RadialLayout {
    let n = item_count.max(1);
    let max_screen_radius = (max_viewport_dim * 0.42).max(120.0);
    let sin_half = if n > 1 { (PI / n as f32).sin() } else { 1.0 };

    let density = ((n as f32 - 3.0) / 6.0).clamp(0.0, 1.0);
    let mut tile_size = (base_tile_size * (0.86 + 0.14 * density)).round();

    let hub_radius = (base_tile_size * 0.46)
        .max(20.0)
        .min((wheel_diameter * 0.22).max(20.0));
    let dead_zone_radius =
        (hub_radius * 1.18).max(wheel_diameter * inner_ratio.clamp(0.25, 0.60) * 0.42);

    let neighbour_gap = tile_spacing.max(0.0) + 12.0;
    let packed_radius = |sz: f32| -> f32 {
        if n > 1 {
            (sz + neighbour_gap) / 2.0 / sin_half
        } else {
            0.0
        }
    };
    let floor_radius = |sz: f32| -> f32 {
        (wheel_diameter * 0.34)
            .max(hub_radius + sz * 0.68 + tile_spacing.max(6.0))
            .max(dead_zone_radius + sz * 0.52 + 6.0)
    };

    let mut menu_radius = floor_radius(tile_size).max(packed_radius(tile_size));
    if menu_radius + tile_size * 0.65 > max_screen_radius && n > 1 {
        let avail_r = (max_screen_radius - tile_size * 0.5).max(80.0);
        let possible_tile = 2.0 * avail_r * sin_half - neighbour_gap;
        let scale = (possible_tile / tile_size).clamp(0.55, 1.0);
        tile_size = (tile_size * scale).round().max(28.0);
        menu_radius = floor_radius(tile_size)
            .max(packed_radius(tile_size))
            .min(max_screen_radius - tile_size * 0.5);
    }

    RadialLayout {
        menu_radius,
        tile_size,
        hub_radius: hub_radius.min((menu_radius - tile_size * 0.5 - 6.0).max(16.0)),
        dead_zone_radius,
    }
}

/// Place a floating label pill outside the wheel along the radial side of the tile.
pub fn label_placement(angle_rad: f32, tile_size: f32) -> LabelPlacement {
    let cos_x = angle_rad.sin();
    let sin_y = -angle_rad.cos();
    let edge = tile_size * 0.5 + 14.0;
    if cos_x > 0.35 {
        LabelPlacement {
            dx: edge,
            dy: 0.0,
            anchor: LabelAnchor::Left,
        }
    } else if cos_x < -0.35 {
        LabelPlacement {
            dx: -edge,
            dy: 0.0,
            anchor: LabelAnchor::Right,
        }
    } else if sin_y < 0.0 {
        LabelPlacement {
            dx: 0.0,
            dy: -edge,
            anchor: LabelAnchor::Bottom,
        }
    } else {
        LabelPlacement {
            dx: 0.0,
            dy: edge,
            anchor: LabelAnchor::Top,
        }
    }
}

/// Hit-test against the floating radial tiles and center hub.
pub fn hit_test_tiles(
    mode: SelectionMode,
    origin: (i32, i32),
    cursor: (i32, i32),
    layout: RadialLayout,
    dpi_scale: f32,
    slice_count: usize,
) -> HitResult {
    let k = dpi_scale.max(0.5);
    let dx = (cursor.0 - origin.0) as f32;
    let dy = (cursor.1 - origin.1) as f32;
    let dist = (dx * dx + dy * dy).sqrt();

    if dist < layout.dead_zone_radius * k {
        return HitResult::Center;
    }
    if slice_count == 0 {
        return HitResult::None;
    }

    let step = TAU / slice_count as f32;
    match mode {
        SelectionMode::Direction => {
            let mut ang = dx.atan2(-dy);
            if ang < 0.0 {
                ang += TAU;
            }
            let idx = ((ang + step / 2.0) / step) as usize % slice_count;
            HitResult::Slice(idx)
        }
        SelectionMode::Pointer => {
            let hit_r = (layout.tile_size * 0.85 * k).max(24.0 * k);
            let r = layout.menu_radius * k;
            let mut best: Option<(usize, f32)> = None;
            for i in 0..slice_count {
                let a = i as f32 * step;
                let tx = r * a.sin();
                let ty = -r * a.cos();
                let d = ((dx - tx).powi(2) + (dy - ty).powi(2)).sqrt();
                if d <= hit_r && best.map_or(true, |(_, bd)| d < bd) {
                    best = Some((i, d));
                }
            }
            match best {
                Some((i, _)) => HitResult::Slice(i),
                None => HitResult::None,
            }
        }
    }
}

/// Pure hit-testing shared between frame hover highlighting and release action selection.
#[allow(dead_code)]
pub fn hit_test(
    mode: SelectionMode,
    center: (i32, i32),
    cursor: (i32, i32),
    hub_r: f32,
    r_in: f32,
    r_out: f32,
    slice_count: usize,
) -> Option<usize> {
    if slice_count == 0 {
        return None;
    }
    let dx = (cursor.0 - center.0) as f32;
    let dy = (cursor.1 - center.1) as f32;
    let dist = (dx * dx + dy * dy).sqrt();

    match mode {
        SelectionMode::Direction => {
            if dist < hub_r * 1.18 {
                return None;
            }
        }
        SelectionMode::Pointer => {
            if dist < r_in * 0.88 || dist > r_out * 1.15 {
                return None;
            }
        }
    }

    let mut ang = dx.atan2(-dy);
    if ang < 0.0 {
        ang += TAU;
    }
    let step = TAU / slice_count as f32;
    Some(((ang + step / 2.0) / step) as usize % slice_count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_mode_selects_beyond_hub_at_any_outer_distance() {
        let center = (500, 500);
        assert_eq!(
            hit_test(
                SelectionMode::Direction,
                center,
                (505, 505),
                50.0,
                76.0,
                190.0,
                8
            ),
            None
        );
        assert_eq!(
            hit_test(
                SelectionMode::Direction,
                center,
                (500, 400),
                50.0,
                76.0,
                190.0,
                8
            ),
            Some(0)
        );
        assert_eq!(
            hit_test(
                SelectionMode::Direction,
                center,
                (900, 500),
                50.0,
                76.0,
                190.0,
                8
            ),
            Some(2)
        );
    }

    #[test]
    fn pointer_mode_requires_cursor_within_ring_band() {
        let center = (500, 500);
        assert_eq!(
            hit_test(
                SelectionMode::Pointer,
                center,
                (500, 480),
                50.0,
                76.0,
                190.0,
                8
            ),
            None
        );
        assert_eq!(
            hit_test(
                SelectionMode::Pointer,
                center,
                (500, 370),
                50.0,
                76.0,
                190.0,
                8
            ),
            Some(0)
        );
        assert_eq!(
            hit_test(
                SelectionMode::Pointer,
                center,
                (500, 200),
                50.0,
                76.0,
                190.0,
                8
            ),
            None
        );
    }

    #[test]
    fn empty_slices_always_returns_none() {
        assert_eq!(
            hit_test(
                SelectionMode::Direction,
                (0, 0),
                (100, 0),
                50.0,
                76.0,
                190.0,
                0
            ),
            None
        );
    }

    #[test]
    fn tile_layout_grows_radius_for_dense_wheels_and_hit_tests_center_and_tiles() {
        let sparse = compute_radial_layout(3, 360.0, 56.0, 14.0, 0.40, 1080.0);
        let dense = compute_radial_layout(12, 360.0, 56.0, 14.0, 0.40, 1080.0);
        assert!(dense.menu_radius > sparse.menu_radius);
        assert_eq!(
            hit_test_tiles(
                SelectionMode::Pointer,
                (500, 500),
                (500, 500),
                dense,
                1.0,
                12
            ),
            HitResult::Center
        );
        // Top tile is at (500, 500 - menu_radius)
        let top_y = (500.0 - dense.menu_radius).round() as i32;
        assert_eq!(
            hit_test_tiles(
                SelectionMode::Pointer,
                (500, 500),
                (500, top_y),
                dense,
                1.0,
                12
            ),
            HitResult::Slice(0)
        );
        // Far away in Pointer mode returns None
        assert_eq!(
            hit_test_tiles(
                SelectionMode::Pointer,
                (500, 500),
                (900, 900),
                dense,
                1.0,
                12
            ),
            HitResult::None
        );
    }

    #[test]
    fn no_tile_overlap_across_all_slice_counts_and_wheel_sizes() {
        for wheel_diam in [240.0f32, 360.0, 480.0, 640.0] {
            for count in 2..=12usize {
                let layout = compute_radial_layout(count, wheel_diam, 56.0, 14.0, 0.40, 1080.0);
                let step = TAU / count as f32;
                let center_dist = 2.0 * layout.menu_radius * (step / 2.0).sin();
                assert!(
                    center_dist >= layout.tile_size + 2.0,
                    "overlap at diam={wheel_diam} count={count}: center_dist={center_dist} tile={}",
                    layout.tile_size
                );
                assert!(
                    layout.menu_radius - layout.tile_size * 0.5 >= layout.hub_radius + 2.0,
                    "tile hits hub at diam={wheel_diam} count={count}"
                );
            }
        }
    }
}
