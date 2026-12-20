use crate::config::{Action, WheelSlice};
use std::sync::OnceLock;
use tiny_skia::*;

#[derive(Clone, Copy, Debug)]
pub struct VectorIconMeta {
    pub id: &'static str,
    pub label: &'static str,
    pub category: &'static str,
    pub keywords: &'static str,
}

pub const VECTOR_ICONS: &[VectorIconMeta] = &[
    VectorIconMeta {
        id: "copy",
        label: "Copy",
        category: "Editing",
        keywords: "copy duplicate clipboard ctrl+c",
    },
    VectorIconMeta {
        id: "paste",
        label: "Paste",
        category: "Editing",
        keywords: "paste clipboard ctrl+v",
    },
    VectorIconMeta {
        id: "cut",
        label: "Cut",
        category: "Editing",
        keywords: "cut scissors ctrl+x",
    },
    VectorIconMeta {
        id: "undo",
        label: "Undo",
        category: "Editing",
        keywords: "undo back revert ctrl+z",
    },
    VectorIconMeta {
        id: "redo",
        label: "Redo",
        category: "Editing",
        keywords: "redo forward repeat ctrl+y",
    },
    VectorIconMeta {
        id: "screenshot",
        label: "Screenshot",
        category: "System",
        keywords: "screenshot snip capture screen camera printscreen",
    },
    VectorIconMeta {
        id: "terminal",
        label: "Terminal",
        category: "Developer",
        keywords: "terminal shell cmd powershell wt console",
    },
    VectorIconMeta {
        id: "folder",
        label: "Folder",
        category: "Navigation",
        keywords: "folder directory group submenu explorer",
    },
    VectorIconMeta {
        id: "browser",
        label: "Browser",
        category: "Web",
        keywords: "browser web window chrome edge firefox",
    },
    VectorIconMeta {
        id: "globe",
        label: "Globe",
        category: "Web",
        keywords: "globe web url website internet",
    },
    VectorIconMeta {
        id: "music",
        label: "Music",
        category: "Media",
        keywords: "music audio song spotify note",
    },
    VectorIconMeta {
        id: "media",
        label: "Media",
        category: "Media",
        keywords: "media play pause video stream",
    },
    VectorIconMeta {
        id: "next",
        label: "Next Track",
        category: "Media",
        keywords: "next skip track forward media",
    },
    VectorIconMeta {
        id: "prev",
        label: "Previous Track",
        category: "Media",
        keywords: "previous back track rewind media",
    },
    VectorIconMeta {
        id: "volume_up",
        label: "Volume Up",
        category: "Media",
        keywords: "volume up louder audio speaker",
    },
    VectorIconMeta {
        id: "volume_down",
        label: "Volume Down",
        category: "Media",
        keywords: "volume down quieter audio speaker",
    },
    VectorIconMeta {
        id: "volume_mute",
        label: "Mute",
        category: "Media",
        keywords: "mute silent audio speaker",
    },
    VectorIconMeta {
        id: "settings",
        label: "Settings",
        category: "System",
        keywords: "settings gear preferences config",
    },
    VectorIconMeta {
        id: "workspace",
        label: "Workspace",
        category: "Navigation",
        keywords: "workspace layers switch context",
    },
    VectorIconMeta {
        id: "back",
        label: "Back",
        category: "Navigation",
        keywords: "back return up parent arrow",
    },
    VectorIconMeta {
        id: "home",
        label: "Home",
        category: "Navigation",
        keywords: "home house general main",
    },
    VectorIconMeta {
        id: "app",
        label: "Application",
        category: "System",
        keywords: "app application grid launch program",
    },
    VectorIconMeta {
        id: "desktop",
        label: "Desktop",
        category: "System",
        keywords: "desktop monitor screen display",
    },
    VectorIconMeta {
        id: "task_mgr",
        label: "Task Manager",
        category: "System",
        keywords: "task manager activity pulse monitor cpu",
    },
    VectorIconMeta {
        id: "lock",
        label: "Lock",
        category: "System",
        keywords: "lock security padlock sleep",
    },
    VectorIconMeta {
        id: "gamepad",
        label: "Gaming",
        category: "Apps",
        keywords: "game gaming controller xbox steam",
    },
    VectorIconMeta {
        id: "mic",
        label: "Microphone",
        category: "Media",
        keywords: "mic microphone voice mute discord",
    },
    VectorIconMeta {
        id: "record",
        label: "Record",
        category: "Media",
        keywords: "record obs stream capture",
    },
    VectorIconMeta {
        id: "search",
        label: "Search",
        category: "Navigation",
        keywords: "search find spotlight",
    },
    VectorIconMeta {
        id: "code",
        label: "Code",
        category: "Developer",
        keywords: "code dev programming ide",
    },
    VectorIconMeta {
        id: "file",
        label: "File",
        category: "System",
        keywords: "file document note",
    },
    VectorIconMeta {
        id: "file_tools",
        label: "File Tools",
        category: "System",
        keywords: "file tools convert edit batch transform",
    },
    VectorIconMeta {
        id: "link",
        label: "Link",
        category: "Web",
        keywords: "link url chain",
    },
    VectorIconMeta {
        id: "star",
        label: "Star",
        category: "General",
        keywords: "star favorite bookmark",
    },
    VectorIconMeta {
        id: "bolt",
        label: "Quick Action",
        category: "General",
        keywords: "bolt lightning fast macro",
    },
    VectorIconMeta {
        id: "orvyn",
        label: "Orvyn",
        category: "Brand",
        keywords: "orvyn brand logo symbol",
    },
];

#[allow(dead_code)]
pub fn all_vector_icons() -> &'static [VectorIconMeta] {
    VECTOR_ICONS
}

pub fn search_vector_icons(query: &str) -> Vec<&'static VectorIconMeta> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return VECTOR_ICONS.iter().collect();
    }
    VECTOR_ICONS
        .iter()
        .filter(|m| {
            m.id.contains(&q)
                || m.label.to_ascii_lowercase().contains(&q)
                || m.category.to_ascii_lowercase().contains(&q)
                || m.keywords.contains(&q)
        })
        .collect()
}

pub fn smart_vector_icon_for_slice(slice: &WheelSlice) -> &'static str {
    let lbl = slice.label.to_ascii_lowercase();
    match &slice.action {
        Action::Folder => return "folder",
        Action::WorkspacePicker | Action::SwitchWorkspace { .. } => return "workspace",
        Action::Url { .. } => {
            if lbl.contains("music") || lbl.contains("spotify") {
                return "music";
            }
            if lbl.contains("twitch") || lbl.contains("youtube") || lbl.contains("stream") {
                return "media";
            }
            return "globe";
        }
        Action::Launch { executable, .. } | Action::Command { executable, .. } => {
            let exe = executable.to_string_lossy().to_ascii_lowercase();
            if exe.contains("wt") || exe.contains("cmd") || exe.contains("powershell") {
                return "terminal";
            }
            if exe.contains("explorer") {
                return "folder";
            }
            if exe.contains("chrome")
                || exe.contains("msedge")
                || exe.contains("firefox")
                || exe.contains("brave")
            {
                return "browser";
            }
            return "app";
        }
        Action::OpenTarget { .. } => return "file",
        Action::Shortcut { chord } => {
            let c = chord.to_ascii_lowercase();
            if c == "ctrl+c" || lbl.contains("copy") {
                return "copy";
            }
            if c == "ctrl+v" || lbl.contains("paste") {
                return "paste";
            }
            if c == "ctrl+x" || lbl.contains("cut") {
                return "cut";
            }
            if c == "ctrl+z" || lbl.contains("undo") {
                return "undo";
            }
            if c == "ctrl+y" || c == "ctrl+shift+z" || lbl.contains("redo") {
                return "redo";
            }
            if c.contains("printscreen")
                || c == "win+shift+s"
                || lbl.contains("snip")
                || lbl.contains("screenshot")
            {
                return "screenshot";
            }
            if c == "win+d" || lbl.contains("desktop") {
                return "desktop";
            }
            if c == "ctrl+shift+esc" || lbl.contains("task") {
                return "task_mgr";
            }
            if c == "win+l" || lbl.contains("lock") {
                return "lock";
            }
            if c.contains("media_next") || lbl.contains("next") {
                return "next";
            }
            if c.contains("media_prev") || lbl.contains("prev") {
                return "prev";
            }
            if c.contains("media_") || lbl.contains("play") || lbl.contains("pause") {
                return "media";
            }
            if c.contains("volume_mute") || lbl.contains("mute") {
                if lbl.contains("mic") {
                    return "mic";
                }
                return "volume_mute";
            }
            if c.contains("volume_up") {
                return "volume_up";
            }
            if c.contains("volume_down") {
                return "volume_down";
            }
            if lbl.contains("record") {
                return "record";
            }
            if lbl.contains("game") || c == "win+g" {
                return "gamepad";
            }
            if lbl.contains("search") {
                return "search";
            }
            return "bolt";
        }
        Action::LegacyCommand { raw } => {
            let r = raw.to_ascii_lowercase();
            if r.contains("wt") || r.contains("cmd") || r.contains("powershell") {
                return "terminal";
            }
            return "bolt";
        }
        Action::UnsupportedLegacy { .. } => return "bolt",
    }
}

fn solid(rgb: [u8; 3], alpha: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(
        rgb[0],
        rgb[1],
        rgb[2],
        (alpha.clamp(0.0, 1.0) * 255.0) as u8,
    );
    p.anti_alias = true;
    p
}

fn rounded_stroke(width: f32) -> Stroke {
    Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}

/// Draw a monochrome vector icon centered at `(cx, cy)` inside `size_px`.
pub fn draw_vector_icon(
    pm: &mut Pixmap,
    id: &str,
    cx: f32,
    cy: f32,
    size_px: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    if size_px <= 1.0 || alpha <= 0.01 {
        return;
    }
    if id.eq_ignore_ascii_case("orvyn") {
        draw_orvyn_symbol(pm, cx, cy, size_px, rgb, alpha);
        return;
    }
    let scale = size_px / 24.0;
    let tf = Transform::from_translate(-12.0, -12.0)
        .post_scale(scale, scale)
        .post_translate(cx, cy);
    let paint = solid(rgb, alpha);
    let stroke = rounded_stroke(1.85);
    let thin = rounded_stroke(1.55);

    let mut stroke_cmds = |pb: PathBuilder| {
        if let Some(p) = pb.finish() {
            pm.stroke_path(&p, &paint, &stroke, tf, None);
        }
    };

    let canonical = id.trim().to_ascii_lowercase();
    match canonical.as_str() {
        "copy" => {
            let mut pb = PathBuilder::new();
            if let Some(r) = Rect::from_xywh(9.0, 9.0, 11.0, 11.0) {
                push_round_rect(&mut pb, r, 2.2);
            }
            pb.move_to(5.0, 15.0);
            pb.line_to(4.5, 15.0);
            pb.quad_to(3.5, 15.0, 3.5, 13.5);
            pb.line_to(3.5, 5.5);
            pb.quad_to(3.5, 4.0, 5.0, 4.0);
            pb.line_to(13.5, 4.0);
            pb.quad_to(15.0, 4.0, 15.0, 5.5);
            pb.line_to(15.0, 6.0);
            stroke_cmds(pb);
        }
        "paste" => {
            let mut pb = PathBuilder::new();
            if let Some(r) = Rect::from_xywh(8.5, 3.0, 7.0, 3.2) {
                push_round_rect(&mut pb, r, 1.2);
            }
            pb.move_to(15.5, 4.5);
            pb.line_to(18.0, 4.5);
            pb.quad_to(19.5, 4.5, 19.5, 6.0);
            pb.line_to(19.5, 19.5);
            pb.quad_to(19.5, 21.0, 18.0, 21.0);
            pb.line_to(6.0, 21.0);
            pb.quad_to(4.5, 21.0, 4.5, 19.5);
            pb.line_to(4.5, 6.0);
            pb.quad_to(4.5, 4.5, 6.0, 4.5);
            pb.line_to(8.5, 4.5);
            pb.move_to(8.5, 12.0);
            pb.line_to(15.5, 12.0);
            pb.move_to(8.5, 16.0);
            pb.line_to(13.5, 16.0);
            stroke_cmds(pb);
        }
        "cut" => {
            let mut pb = PathBuilder::new();
            pb.push_circle(6.5, 7.5, 2.7);
            pb.push_circle(6.5, 16.5, 2.7);
            pb.move_to(8.6, 9.4);
            pb.line_to(20.0, 19.0);
            pb.move_to(8.6, 14.6);
            pb.line_to(20.0, 5.0);
            stroke_cmds(pb);
        }
        "undo" => {
            let mut pb = PathBuilder::new();
            pb.move_to(9.0, 14.0);
            pb.line_to(4.0, 9.0);
            pb.line_to(9.0, 4.0);
            pb.move_to(4.0, 9.0);
            pb.line_to(14.5, 9.0);
            pb.cubic_to(18.5, 9.0, 20.5, 11.5, 20.5, 14.5);
            pb.cubic_to(20.5, 17.5, 18.5, 20.0, 14.5, 20.0);
            pb.line_to(11.0, 20.0);
            stroke_cmds(pb);
        }
        "redo" => {
            let mut pb = PathBuilder::new();
            pb.move_to(15.0, 14.0);
            pb.line_to(20.0, 9.0);
            pb.line_to(15.0, 4.0);
            pb.move_to(20.0, 9.0);
            pb.line_to(9.5, 9.0);
            pb.cubic_to(5.5, 9.0, 3.5, 11.5, 3.5, 14.5);
            pb.cubic_to(3.5, 17.5, 5.5, 20.0, 9.5, 20.0);
            pb.line_to(13.0, 20.0);
            stroke_cmds(pb);
        }
        "screenshot" => {
            let mut pb = PathBuilder::new();
            // Viewfinder corners
            pb.move_to(4.0, 8.5);
            pb.line_to(4.0, 5.2);
            pb.quad_to(4.0, 4.0, 5.2, 4.0);
            pb.line_to(8.5, 4.0);
            pb.move_to(15.5, 4.0);
            pb.line_to(18.8, 4.0);
            pb.quad_to(20.0, 4.0, 20.0, 5.2);
            pb.line_to(20.0, 8.5);
            pb.move_to(20.0, 15.5);
            pb.line_to(20.0, 18.8);
            pb.quad_to(20.0, 20.0, 18.8, 20.0);
            pb.line_to(15.5, 20.0);
            pb.move_to(8.5, 20.0);
            pb.line_to(5.2, 20.0);
            pb.quad_to(4.0, 20.0, 4.0, 18.8);
            pb.line_to(4.0, 15.5);
            pb.push_circle(12.0, 12.0, 3.2);
            stroke_cmds(pb);
        }
        "terminal" => {
            let mut pb = PathBuilder::new();
            if let Some(r) = Rect::from_xywh(3.0, 4.5, 18.0, 15.0) {
                push_round_rect(&mut pb, r, 2.5);
            }
            pb.move_to(7.5, 9.5);
            pb.line_to(10.8, 12.2);
            pb.line_to(7.5, 15.0);
            pb.move_to(12.5, 15.0);
            pb.line_to(16.8, 15.0);
            stroke_cmds(pb);
        }
        "folder" => {
            let mut pb = PathBuilder::new();
            pb.move_to(3.5, 7.0);
            pb.quad_to(3.5, 5.0, 5.5, 5.0);
            pb.line_to(9.5, 5.0);
            pb.line_to(11.5, 7.2);
            pb.line_to(18.5, 7.2);
            pb.quad_to(20.5, 7.2, 20.5, 9.2);
            pb.line_to(20.5, 17.5);
            pb.quad_to(20.5, 19.5, 18.5, 19.5);
            pb.line_to(5.5, 19.5);
            pb.quad_to(3.5, 19.5, 3.5, 17.5);
            pb.close();
            stroke_cmds(pb);
        }
        "browser" => {
            let mut pb = PathBuilder::new();
            if let Some(r) = Rect::from_xywh(3.0, 4.0, 18.0, 16.0) {
                push_round_rect(&mut pb, r, 2.5);
            }
            pb.move_to(3.0, 9.0);
            pb.line_to(21.0, 9.0);
            pb.move_to(6.5, 6.5);
            pb.line_to(6.6, 6.5);
            pb.move_to(9.5, 6.5);
            pb.line_to(9.6, 6.5);
            stroke_cmds(pb);
        }
        "globe" => {
            let mut pb = PathBuilder::new();
            pb.push_circle(12.0, 12.0, 9.0);
            pb.move_to(3.2, 12.0);
            pb.line_to(20.8, 12.0);
            pb.move_to(12.0, 3.0);
            pb.cubic_to(15.2, 6.5, 15.2, 17.5, 12.0, 21.0);
            pb.move_to(12.0, 3.0);
            pb.cubic_to(8.8, 6.5, 8.8, 17.5, 12.0, 21.0);
            stroke_cmds(pb);
        }
        "music" => {
            let mut pb = PathBuilder::new();
            pb.move_to(9.0, 17.5);
            pb.line_to(9.0, 5.5);
            pb.line_to(19.0, 4.0);
            pb.line_to(19.0, 15.5);
            pb.push_circle(6.8, 17.5, 2.3);
            pb.push_circle(16.8, 15.5, 2.3);
            stroke_cmds(pb);
        }
        "media" => {
            let mut pb = PathBuilder::new();
            pb.move_to(7.5, 5.5);
            pb.line_to(18.5, 12.0);
            pb.line_to(7.5, 18.5);
            pb.close();
            if let Some(p) = pb.finish() {
                pm.stroke_path(&p, &paint, &stroke, tf, None);
            }
        }
        "next" => {
            let mut pb = PathBuilder::new();
            pb.move_to(5.5, 6.0);
            pb.line_to(14.5, 12.0);
            pb.line_to(5.5, 18.0);
            pb.close();
            pb.move_to(18.5, 6.0);
            pb.line_to(18.5, 18.0);
            stroke_cmds(pb);
        }
        "prev" => {
            let mut pb = PathBuilder::new();
            pb.move_to(18.5, 6.0);
            pb.line_to(9.5, 12.0);
            pb.line_to(18.5, 18.0);
            pb.close();
            pb.move_to(5.5, 6.0);
            pb.line_to(5.5, 18.0);
            stroke_cmds(pb);
        }
        "volume_up" => {
            let mut pb = PathBuilder::new();
            pb.move_to(4.0, 9.5);
            pb.line_to(8.0, 9.5);
            pb.line_to(12.8, 5.5);
            pb.line_to(12.8, 18.5);
            pb.line_to(8.0, 14.5);
            pb.line_to(4.0, 14.5);
            pb.close();
            pb.move_to(16.2, 9.2);
            pb.quad_to(18.2, 12.0, 16.2, 14.8);
            pb.move_to(18.8, 6.8);
            pb.quad_to(21.8, 12.0, 18.8, 17.2);
            stroke_cmds(pb);
        }
        "volume_down" => {
            let mut pb = PathBuilder::new();
            pb.move_to(5.0, 9.5);
            pb.line_to(9.0, 9.5);
            pb.line_to(13.8, 5.5);
            pb.line_to(13.8, 18.5);
            pb.line_to(9.0, 14.5);
            pb.line_to(5.0, 14.5);
            pb.close();
            pb.move_to(17.2, 9.2);
            pb.quad_to(19.2, 12.0, 17.2, 14.8);
            stroke_cmds(pb);
        }
        "volume_mute" => {
            let mut pb = PathBuilder::new();
            pb.move_to(4.0, 9.5);
            pb.line_to(8.0, 9.5);
            pb.line_to(12.8, 5.5);
            pb.line_to(12.8, 18.5);
            pb.line_to(8.0, 14.5);
            pb.line_to(4.0, 14.5);
            pb.close();
            pb.move_to(16.2, 9.5);
            pb.line_to(20.5, 14.5);
            pb.move_to(20.5, 9.5);
            pb.line_to(16.2, 14.5);
            stroke_cmds(pb);
        }
        "settings" => {
            let mut pb = PathBuilder::new();
            pb.push_circle(12.0, 12.0, 3.1);
            // Outer gear contour with 8 spokes/teeth
            let teeth = 8;
            for i in 0..teeth {
                let a = (i as f32) * std::f32::consts::TAU / (teeth as f32);
                let r1 = 6.2;
                let r2 = 8.9;
                pb.move_to(12.0 + r1 * a.cos(), 12.0 + r1 * a.sin());
                pb.line_to(12.0 + r2 * a.cos(), 12.0 + r2 * a.sin());
            }
            pb.push_circle(12.0, 12.0, 6.2);
            if let Some(p) = pb.finish() {
                pm.stroke_path(&p, &paint, &thin, tf, None);
            }
        }
        "workspace" => {
            let mut pb = PathBuilder::new();
            // Three stacked layer diamonds
            pb.move_to(12.0, 3.8);
            pb.line_to(20.2, 8.2);
            pb.line_to(12.0, 12.6);
            pb.line_to(3.8, 8.2);
            pb.close();
            pb.move_to(4.2, 12.2);
            pb.line_to(12.0, 16.4);
            pb.line_to(19.8, 12.2);
            pb.move_to(4.2, 16.0);
            pb.line_to(12.0, 20.2);
            pb.line_to(19.8, 16.0);
            stroke_cmds(pb);
        }
        "back" => {
            let mut pb = PathBuilder::new();
            pb.move_to(9.0, 14.0);
            pb.line_to(4.5, 9.5);
            pb.line_to(9.0, 5.0);
            pb.move_to(4.5, 9.5);
            pb.line_to(15.5, 9.5);
            pb.quad_to(19.5, 9.5, 19.5, 13.5);
            pb.line_to(19.5, 18.5);
            stroke_cmds(pb);
        }
        "home" => {
            let mut pb = PathBuilder::new();
            pb.move_to(3.8, 10.8);
            pb.line_to(12.0, 4.0);
            pb.line_to(20.2, 10.8);
            pb.move_to(5.8, 9.5);
            pb.line_to(5.8, 19.5);
            pb.line_to(18.2, 19.5);
            pb.line_to(18.2, 9.5);
            pb.move_to(9.8, 19.5);
            pb.line_to(9.8, 14.0);
            pb.line_to(14.2, 14.0);
            pb.line_to(14.2, 19.5);
            stroke_cmds(pb);
        }
        "app" => {
            let mut pb = PathBuilder::new();
            for (x, y) in [(4.2, 4.2), (13.4, 4.2), (4.2, 13.4), (13.4, 13.4)] {
                if let Some(r) = Rect::from_xywh(x, y, 6.4, 6.4) {
                    push_round_rect(&mut pb, r, 1.6);
                }
            }
            stroke_cmds(pb);
        }
        "desktop" => {
            let mut pb = PathBuilder::new();
            if let Some(r) = Rect::from_xywh(3.0, 4.0, 18.0, 12.0) {
                push_round_rect(&mut pb, r, 2.0);
            }
            pb.move_to(12.0, 16.0);
            pb.line_to(12.0, 20.0);
            pb.move_to(8.0, 20.0);
            pb.line_to(16.0, 20.0);
            stroke_cmds(pb);
        }
        "task_mgr" => {
            let mut pb = PathBuilder::new();
            pb.move_to(3.0, 12.5);
            pb.line_to(7.0, 12.5);
            pb.line_to(9.5, 5.5);
            pb.line_to(14.0, 18.5);
            pb.line_to(16.8, 11.5);
            pb.line_to(21.0, 11.5);
            stroke_cmds(pb);
        }
        "lock" => {
            let mut pb = PathBuilder::new();
            if let Some(r) = Rect::from_xywh(5.0, 10.5, 14.0, 9.5) {
                push_round_rect(&mut pb, r, 2.0);
            }
            pb.move_to(8.0, 10.5);
            pb.line_to(8.0, 7.5);
            pb.cubic_to(8.0, 4.5, 16.0, 4.5, 16.0, 7.5);
            pb.line_to(16.0, 10.5);
            pb.push_circle(12.0, 15.2, 1.1);
            stroke_cmds(pb);
        }
        "gamepad" => {
            let mut pb = PathBuilder::new();
            if let Some(r) = Rect::from_xywh(3.0, 6.5, 18.0, 11.0) {
                push_round_rect(&mut pb, r, 5.0);
            }
            pb.move_to(7.0, 12.0);
            pb.line_to(10.5, 12.0);
            pb.move_to(8.75, 10.25);
            pb.line_to(8.75, 13.75);
            pb.push_circle(15.2, 10.8, 0.8);
            pb.push_circle(17.0, 12.8, 0.8);
            stroke_cmds(pb);
        }
        "mic" => {
            let mut pb = PathBuilder::new();
            if let Some(r) = Rect::from_xywh(9.0, 3.5, 6.0, 10.0) {
                push_round_rect(&mut pb, r, 3.0);
            }
            pb.move_to(6.0, 11.5);
            pb.cubic_to(6.0, 16.0, 18.0, 16.0, 18.0, 11.5);
            pb.move_to(12.0, 15.5);
            pb.line_to(12.0, 20.0);
            pb.move_to(8.5, 20.0);
            pb.line_to(15.5, 20.0);
            stroke_cmds(pb);
        }
        "record" => {
            let mut pb = PathBuilder::new();
            pb.push_circle(12.0, 12.0, 8.5);
            stroke_cmds(pb);
            let mut inner = PathBuilder::new();
            inner.push_circle(12.0, 12.0, 3.6);
            if let Some(p) = inner.finish() {
                pm.fill_path(&p, &paint, FillRule::Winding, tf, None);
            }
        }
        "search" => {
            let mut pb = PathBuilder::new();
            pb.push_circle(10.5, 10.5, 6.2);
            pb.move_to(15.0, 15.0);
            pb.line_to(20.0, 20.0);
            stroke_cmds(pb);
        }
        "code" => {
            let mut pb = PathBuilder::new();
            pb.move_to(8.2, 7.2);
            pb.line_to(3.8, 12.0);
            pb.line_to(8.2, 16.8);
            pb.move_to(15.8, 7.2);
            pb.line_to(20.2, 12.0);
            pb.line_to(15.8, 16.8);
            pb.move_to(13.6, 5.2);
            pb.line_to(10.4, 18.8);
            stroke_cmds(pb);
        }
        "file" => {
            let mut pb = PathBuilder::new();
            pb.move_to(6.0, 3.5);
            pb.line_to(14.0, 3.5);
            pb.line_to(18.5, 8.0);
            pb.line_to(18.5, 20.5);
            pb.line_to(6.0, 20.5);
            pb.close();
            pb.move_to(13.5, 3.8);
            pb.line_to(13.5, 8.5);
            pb.line_to(18.2, 8.5);
            stroke_cmds(pb);
        }
        "file_tools" => {
            // Dual-layer conversion cards with bidirectional swap arrows
            let mut pb = PathBuilder::new();
            // Front document card (bottom-right)
            pb.move_to(10.5, 9.5);
            pb.line_to(18.5, 9.5);
            pb.line_to(20.5, 11.5);
            pb.line_to(20.5, 20.5);
            pb.line_to(10.5, 20.5);
            pb.close();
            // Back card frame (top-left)
            pb.move_to(13.5, 6.5);
            pb.line_to(13.5, 4.0);
            pb.line_to(4.0, 4.0);
            pb.line_to(4.0, 15.0);
            pb.line_to(7.5, 15.0);
            // Convert arrow: right-ward (top)
            pb.move_to(16.0, 4.5);
            pb.line_to(20.0, 4.5);
            pb.move_to(18.2, 2.7);
            pb.line_to(20.2, 4.5);
            pb.line_to(18.2, 6.3);
            // Edit/convert glyph inside front card
            pb.move_to(13.2, 14.2);
            pb.line_to(17.8, 14.2);
            pb.move_to(13.2, 17.2);
            pb.line_to(16.2, 17.2);
            // Return arrow: left-ward (bottom-left)
            pb.move_to(7.8, 19.2);
            pb.line_to(3.8, 19.2);
            pb.move_to(5.6, 17.4);
            pb.line_to(3.6, 19.2);
            pb.line_to(5.6, 21.0);
            stroke_cmds(pb);
        }
        "link" => {
            let mut pb = PathBuilder::new();
            pb.move_to(10.0, 14.0);
            pb.line_to(14.0, 10.0);
            pb.move_to(11.5, 6.8);
            pb.line_to(13.8, 4.5);
            pb.cubic_to(15.8, 2.5, 21.5, 8.2, 19.5, 10.2);
            pb.line_to(17.2, 12.5);
            pb.move_to(12.5, 17.2);
            pb.line_to(10.2, 19.5);
            pb.cubic_to(8.2, 21.5, 2.5, 15.8, 4.5, 13.8);
            pb.line_to(6.8, 11.5);
            stroke_cmds(pb);
        }
        "star" => {
            let mut pb = PathBuilder::new();
            for i in 0..10 {
                let r = if i % 2 == 0 { 8.8 } else { 3.9 };
                let a = (i as f32) * std::f32::consts::PI / 5.0 - std::f32::consts::FRAC_PI_2;
                let x = 12.0 + r * a.cos();
                let y = 12.0 + r * a.sin();
                if i == 0 {
                    pb.move_to(x, y);
                } else {
                    pb.line_to(x, y);
                }
            }
            pb.close();
            stroke_cmds(pb);
        }
        "check" => {
            let mut pb = PathBuilder::new();
            pb.move_to(5.0, 12.5);
            pb.line_to(9.8, 17.2);
            pb.line_to(19.0, 7.2);
            stroke_cmds(pb);
        }
        "close" => {
            let mut pb = PathBuilder::new();
            pb.move_to(6.2, 6.2);
            pb.line_to(17.8, 17.8);
            pb.move_to(17.8, 6.2);
            pb.line_to(6.2, 17.8);
            stroke_cmds(pb);
        }
        "plus" => {
            let mut pb = PathBuilder::new();
            pb.move_to(12.0, 5.2);
            pb.line_to(12.0, 18.8);
            pb.move_to(5.2, 12.0);
            pb.line_to(18.8, 12.0);
            stroke_cmds(pb);
        }
        "trash" => {
            let mut pb = PathBuilder::new();
            pb.move_to(4.5, 6.8);
            pb.line_to(19.5, 6.8);
            pb.move_to(9.2, 6.8);
            pb.line_to(9.2, 4.4);
            pb.line_to(14.8, 4.4);
            pb.line_to(14.8, 6.8);
            pb.move_to(6.8, 6.8);
            pb.line_to(7.8, 19.2);
            pb.line_to(16.2, 19.2);
            pb.line_to(17.2, 6.8);
            pb.move_to(10.3, 10.2);
            pb.line_to(10.5, 16.0);
            pb.move_to(13.7, 10.2);
            pb.line_to(13.5, 16.0);
            stroke_cmds(pb);
        }
        "up" => {
            let mut pb = PathBuilder::new();
            pb.move_to(6.5, 14.5);
            pb.line_to(12.0, 8.8);
            pb.line_to(17.5, 14.5);
            stroke_cmds(pb);
        }
        "down" => {
            let mut pb = PathBuilder::new();
            pb.move_to(6.5, 9.5);
            pb.line_to(12.0, 15.2);
            pb.line_to(17.5, 9.5);
            stroke_cmds(pb);
        }
        "arrow_right" => {
            let mut pb = PathBuilder::new();
            pb.move_to(9.0, 6.2);
            pb.line_to(15.2, 12.0);
            pb.line_to(9.0, 17.8);
            stroke_cmds(pb);
        }
        "arrow_left" => {
            let mut pb = PathBuilder::new();
            pb.move_to(15.0, 6.2);
            pb.line_to(8.8, 12.0);
            pb.line_to(15.0, 17.8);
            stroke_cmds(pb);
        }
        "moon" => {
            let mut pb = PathBuilder::new();
            pb.move_to(18.5, 14.2);
            pb.cubic_to(16.2, 15.2, 13.4, 14.8, 11.4, 12.8);
            pb.cubic_to(9.4, 10.8, 9.0, 8.0, 10.0, 5.6);
            pb.cubic_to(6.4, 6.4, 4.2, 10.0, 5.0, 13.8);
            pb.cubic_to(5.8, 17.4, 9.4, 19.8, 13.2, 19.2);
            pb.cubic_to(15.8, 18.8, 17.8, 16.8, 18.5, 14.2);
            pb.close();
            stroke_cmds(pb);
        }
        "sun" => {
            let mut pb = PathBuilder::new();
            pb.push_circle(12.0, 12.0, 4.2);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                pb.move_to(12.0 + 6.6 * a.cos(), 12.0 + 6.6 * a.sin());
                pb.line_to(12.0 + 9.0 * a.cos(), 12.0 + 9.0 * a.sin());
            }
            stroke_cmds(pb);
        }
        "save" => {
            let mut pb = PathBuilder::new();
            if let Some(r) = Rect::from_xywh(4.5, 4.5, 15.0, 15.0) {
                push_round_rect(&mut pb, r, 2.2);
            }
            pb.move_to(8.0, 4.5);
            pb.line_to(8.0, 9.5);
            pb.line_to(15.2, 9.5);
            pb.line_to(15.2, 4.5);
            pb.move_to(8.2, 19.5);
            pb.line_to(8.2, 14.0);
            pb.line_to(15.8, 14.0);
            pb.line_to(15.8, 19.5);
            stroke_cmds(pb);
        }
        "refresh" => {
            let mut pb = PathBuilder::new();
            pb.move_to(18.5, 10.2);
            pb.cubic_to(17.5, 6.8, 14.2, 4.8, 10.6, 5.4);
            pb.cubic_to(7.2, 6.0, 5.0, 9.0, 5.4, 12.5);
            pb.cubic_to(5.8, 16.0, 8.8, 18.6, 12.4, 18.6);
            pb.cubic_to(15.0, 18.6, 17.2, 17.2, 18.2, 14.8);
            pb.move_to(15.4, 10.4);
            pb.line_to(18.8, 10.4);
            pb.line_to(18.8, 7.0);
            stroke_cmds(pb);
        }
        "info" => {
            let mut pb = PathBuilder::new();
            pb.push_circle(12.0, 12.0, 8.5);
            pb.move_to(12.0, 11.2);
            pb.line_to(12.0, 16.2);
            pb.move_to(12.0, 8.2);
            pb.line_to(12.0, 8.5);
            stroke_cmds(pb);
        }
        "sliders" => {
            let mut pb = PathBuilder::new();
            pb.move_to(4.5, 7.5);
            pb.line_to(19.5, 7.5);
            pb.move_to(4.5, 12.0);
            pb.line_to(19.5, 12.0);
            pb.move_to(4.5, 16.5);
            pb.line_to(19.5, 16.5);
            pb.push_circle(9.0, 7.5, 1.8);
            pb.push_circle(15.0, 12.0, 1.8);
            pb.push_circle(10.5, 16.5, 1.8);
            stroke_cmds(pb);
        }
        "grip" => {
            let mut pb = PathBuilder::new();
            for row in [8.0, 12.0, 16.0] {
                pb.push_circle(9.2, row, 1.0);
                pb.push_circle(14.8, row, 1.0);
            }
            if let Some(p) = pb.finish() {
                pm.fill_path(&p, &paint, FillRule::Winding, tf, None);
            }
        }
        "play" => {
            let mut pb = PathBuilder::new();
            pb.move_to(7.5, 5.5);
            pb.line_to(18.5, 12.0);
            pb.line_to(7.5, 18.5);
            pb.close();
            stroke_cmds(pb);
        }
        "volume" => {
            let mut pb = PathBuilder::new();
            pb.move_to(4.5, 9.5);
            pb.line_to(8.5, 9.5);
            pb.line_to(13.5, 5.5);
            pb.line_to(13.5, 18.5);
            pb.line_to(8.5, 14.5);
            pb.line_to(4.5, 14.5);
            pb.close();
            pb.move_to(16.8, 9.2);
            pb.quad_to(18.8, 12.0, 16.8, 14.8);
            stroke_cmds(pb);
        }
        "mute" => {
            let mut pb = PathBuilder::new();
            pb.move_to(4.5, 9.5);
            pb.line_to(8.5, 9.5);
            pb.line_to(13.5, 5.5);
            pb.line_to(13.5, 18.5);
            pb.line_to(8.5, 14.5);
            pb.line_to(4.5, 14.5);
            pb.close();
            pb.move_to(16.2, 9.5);
            pb.line_to(20.0, 14.5);
            pb.move_to(20.0, 9.5);
            pb.line_to(16.2, 14.5);
            stroke_cmds(pb);
        }
        _ => {
            // "bolt" and fallback
            let mut pb = PathBuilder::new();
            pb.move_to(13.2, 3.2);
            pb.line_to(5.8, 13.2);
            pb.line_to(11.5, 13.2);
            pb.line_to(10.5, 20.8);
            pb.line_to(18.2, 10.6);
            pb.line_to(12.5, 10.6);
            pb.close();
            stroke_cmds(pb);
        }
    }
}

pub fn push_round_rect(pb: &mut PathBuilder, r: Rect, rad: f32) {
    let rad = rad.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    let x0 = r.x();
    let y0 = r.y();
    let x1 = r.right();
    let y1 = r.bottom();
    let k = rad * 0.5522848;
    pb.move_to(x0 + rad, y0);
    pb.line_to(x1 - rad, y0);
    pb.cubic_to(x1 - rad + k, y0, x1, y0 + rad - k, x1, y0 + rad);
    pb.line_to(x1, y1 - rad);
    pb.cubic_to(x1, y1 - rad + k, x1 - rad + k, y1, x1 - rad, y1);
    pb.line_to(x0 + rad, y1);
    pb.cubic_to(x0 + rad - k, y1, x0, y1 - rad + k, x0, y1 - rad);
    pb.line_to(x0, y0 + rad);
    pb.cubic_to(x0, y0 + rad - k, x0 + rad - k, y0, x0 + rad, y0);
    pb.close();
}

/// Draw the approved Orvyn Origami Orbit Vertex mark at `(cx, cy)` with `size_px` width/height.
pub fn draw_orvyn_symbol(
    pm: &mut Pixmap,
    cx: f32,
    cy: f32,
    size_px: f32,
    rgb: [u8; 3],
    alpha: f32,
) {
    let s = size_px / 256.0;
    let tf = Transform::from_translate(-128.0, -128.0)
        .post_scale(s, s)
        .post_translate(cx, cy);
    let paint = solid(rgb, alpha);

    let mut add_path = |build: &dyn Fn(&mut PathBuilder)| {
        let mut pb = PathBuilder::new();
        build(&mut pb);
        if let Some(path) = pb.finish() {
            pm.fill_path(&path, &paint, FillRule::Winding, tf, None);
        }
    };

    add_path(&|pb| {
        pb.move_to(42.0, 184.0);
        pb.cubic_to(24.0, 134.0, 48.0, 64.0, 128.0, 56.0);
        pb.line_to(104.0, 82.0);
        pb.line_to(129.0, 94.0);
        pb.cubic_to(76.0, 102.0, 46.0, 138.0, 42.0, 184.0);
        pb.close();
    });
    add_path(&|pb| {
        pb.move_to(48.0, 188.0);
        pb.cubic_to(48.0, 148.0, 66.0, 122.0, 92.0, 106.0);
        pb.cubic_to(70.0, 132.0, 68.0, 172.0, 102.0, 188.0);
        pb.cubic_to(142.0, 206.0, 194.0, 176.0, 206.0, 112.0);
        pb.cubic_to(214.0, 146.0, 198.0, 194.0, 152.0, 214.0);
        pb.cubic_to(104.0, 234.0, 52.0, 216.0, 48.0, 188.0);
        pb.close();
    });
    add_path(&|pb| {
        pb.move_to(142.0, 182.0);
        pb.cubic_to(166.0, 164.0, 174.0, 132.0, 166.0, 100.0);
        pb.line_to(188.0, 126.0);
        pb.cubic_to(182.0, 154.0, 166.0, 172.0, 142.0, 182.0);
        pb.close();
    });
    add_path(&|pb| {
        pb.move_to(134.0, 62.0);
        pb.line_to(222.0, 24.0);
        pb.line_to(160.0, 84.0);
        pb.line_to(114.0, 80.0);
        pb.close();
    });
    add_path(&|pb| {
        pb.move_to(122.0, 86.0);
        pb.line_to(160.0, 88.0);
        pb.line_to(154.0, 102.0);
        pb.close();
    });
    add_path(&|pb| {
        pb.move_to(222.0, 24.0);
        pb.line_to(194.0, 122.0);
        pb.line_to(168.0, 92.0);
        pb.close();
    });
}

// ------------------------------------------------------------------ embedded Orvyn PNG brand marks

static LOGO_DARK: OnceLock<Option<Pixmap>> = OnceLock::new();
static LOGO_LIGHT: OnceLock<Option<Pixmap>> = OnceLock::new();
static APP_ICON: OnceLock<Option<Pixmap>> = OnceLock::new();

pub fn brand_logo_pixmap(dark_bg: bool) -> Option<&'static Pixmap> {
    if dark_bg {
        LOGO_DARK
            .get_or_init(|| {
                Pixmap::decode_png(include_bytes!(
                    "../assets/branding/Orvyn-Brand-Assets/PNG/orvyn-logo-dark.png"
                ))
                .ok()
            })
            .as_ref()
    } else {
        LOGO_LIGHT
            .get_or_init(|| {
                Pixmap::decode_png(include_bytes!(
                    "../assets/branding/Orvyn-Brand-Assets/PNG/orvyn-logo-light.png"
                ))
                .ok()
            })
            .as_ref()
    }
}

pub fn brand_app_icon_pixmap() -> Option<&'static Pixmap> {
    APP_ICON
        .get_or_init(|| {
            Pixmap::decode_png(include_bytes!(
                "../assets/branding/Orvyn-Brand-Assets/PNG/orvyn-app-icon-256.png"
            ))
            .ok()
        })
        .as_ref()
}

pub fn draw_brand_pixmap(
    dst: &mut Pixmap,
    src: &Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    alpha: f32,
) {
    if src.width() == 0 || src.height() == 0 {
        return;
    }
    let sx = w / src.width() as f32;
    let sy = h / src.height() as f32;
    let tf = Transform::from_scale(sx, sy).post_translate(x, y);
    let mut pp = PixmapPaint::default();
    pp.opacity = alpha.clamp(0.0, 1.0);
    pp.quality = FilterQuality::Bilinear;
    dst.draw_pixmap(0, 0, src.as_ref(), &pp, tf, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_vector_icons_exist_and_render() {
        let required = [
            "copy",
            "paste",
            "undo",
            "redo",
            "cut",
            "screenshot",
            "terminal",
            "folder",
            "browser",
            "globe",
            "music",
            "media",
            "settings",
            "workspace",
            "back",
            "home",
        ];
        for id in required {
            assert!(
                all_vector_icons().iter().any(|m| m.id == id),
                "missing required vector icon '{id}'"
            );
            let mut pm = Pixmap::new(48, 48).unwrap();
            draw_vector_icon(&mut pm, id, 24.0, 24.0, 32.0, [255, 255, 255], 1.0);
            assert!(
                pm.data().chunks_exact(4).any(|px| px[3] > 0),
                "vector icon '{id}' drew zero pixels"
            );
        }
    }

    #[test]
    fn embedded_brand_pngs_decode_cleanly() {
        assert!(brand_logo_pixmap(true).is_some());
        assert!(brand_logo_pixmap(false).is_some());
        assert!(brand_app_icon_pixmap().is_some());
    }
}
