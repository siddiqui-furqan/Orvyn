use super::state::{ActivityFilter, FileToolsTab, HitId, V2State};
use crate::file_tools::queue::JobState;
use crate::file_tools::{self, api};
use crate::render::{round_rect_path, solid};
use crate::ui_design::{
    draw_badge, draw_button_v2, draw_floating_sheet, draw_glass_pill, draw_group_heading,
    draw_segmented_track, draw_separator, BadgeTone, ButtonVariant, ControlState, ThemeTokens,
    TypeScale,
};
use crate::ui_theme::FRect;
use crate::vector_icons;
use std::path::Path;
use tiny_skia::{FillRule, Pixmap, Stroke, Transform};

pub fn render_file_tools(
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

    // Page header
    st.text.draw_heading_left(
        pm,
        "File Tools",
        x,
        cy + 12.0 * k,
        ts.page_title,
        w - 220.0 * k,
        tok.text_primary,
        0.98,
    );
    st.text.draw_left(
        pm,
        "Convert, edit, batch-process files, and track activity in one place.",
        x,
        cy + 36.0 * k,
        ts.supporting,
        w - 220.0 * k,
        tok.text_secondary,
        0.92,
    );

    // Quick status pill on the right (active jobs count)
    let active_jobs = file_tools::runtime()
        .lock()
        .map(|rt| rt.queue.jobs.iter().filter(|j| !j.state.is_terminal()).count())
        .unwrap_or(0);
    if active_jobs > 0 {
        let lbl = format!("{active_jobs} running");
        let bw = st.text.width(&lbl, ts.meta) + 22.0 * k;
        draw_badge(
            pm,
            &mut st.text,
            x + w - bw,
            cy + 8.0 * k,
            &lbl,
            BadgeTone::Accent,
            k,
            tok,
        );
    }
    cy += 54.0 * k;

    // Horizontal tab navigation bar
    let tab_bar_w = w.min(540.0 * k);
    let tab_bar = FRect::new(x, cy, tab_bar_w, 38.0 * k);
    draw_segmented_track(pm, tab_bar, 10.0 * k, k, tok);
    let pad = 3.0 * k;
    let tab_count = FileToolsTab::ALL.len() as f32;
    let tw = (tab_bar.w - pad * 2.0 - 4.0 * k * (tab_count - 1.0)) / tab_count;
    for (i, &tab) in FileToolsTab::ALL.iter().enumerate() {
        let tr = FRect::new(
            tab_bar.x + pad + i as f32 * (tw + 4.0 * k),
            tab_bar.y + pad,
            tw,
            tab_bar.h - pad * 2.0,
        );
        let sel = st.ft.tab == tab;
        let id = HitId::FtTab(tab);
        let hov = st.is_hovered(id);
        if sel || hov {
            draw_glass_pill(pm, tr, sel, hov, k, tok);
        }
        st.text.draw_heading(
            pm,
            tab.label(),
            tr.x + tr.w * 0.5,
            tr.y + tr.h * 0.5,
            ts.supporting,
            tw - 8.0 * k,
            if sel {
                tok.text_primary
            } else {
                tok.text_secondary
            },
            0.96,
        );
        st.register_hit(tr, id, true);
    }
    cy += 52.0 * k;

    // Transient status banner (auto-dismisses via TIMER_FT_BANNER; never sticks permanently)
    if let Some((msg, is_err)) = st.ft.prune_expired_banner() {
        let col = if is_err { tok.danger } else { tok.accent };
        let text_max_w = (w - 58.0 * k).max(120.0 * k);
        let line_h = 18.0 * k;
        let lines = st.text.wrap_lines(0, &msg, ts.supporting, text_max_w);
        let shown = lines.len().min(3);
        let bh = (18.0 * k + shown as f32 * line_h).max(38.0 * k);
        let br = FRect::new(x, cy, w, bh);
        if let Some(p) = round_rect_path(br.x, br.y, br.w, br.h, 9.0 * k) {
            pm.fill_path(
                &p,
                &solid(col, if tok.dark { 0.16 } else { 0.11 }),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            pm.stroke_path(
                &p,
                &solid(col, 0.45),
                &Stroke {
                    width: 1.0 * k,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
        let text_top = br.y + (bh - shown as f32 * line_h) * 0.5;
        st.text.draw_wrapped_left(
            pm,
            0,
            &msg,
            br.x + 14.0 * k,
            text_top,
            ts.supporting,
            line_h,
            text_max_w,
            Some(3),
            if is_err { tok.danger } else { tok.text_primary },
            0.96,
        );
        let dim_r = FRect::new(br.x + br.w - 34.0 * k, br.y + (bh - 24.0 * k) * 0.5, 24.0 * k, 24.0 * k);
        let dim_hov = st.is_hovered(HitId::FtBannerDismiss);
        draw_button_v2(
            pm,
            &mut st.text,
            dim_r,
            "×",
            None,
            ButtonVariant::Ghost,
            ControlState {
                hovered: dim_hov,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(dim_r, HitId::FtBannerDismiss, true);
        cy += bh + 14.0 * k;
    }

    let bottom = match st.ft.tab {
        FileToolsTab::Overview => render_overview(pm, st, x, cy, w, k, tok),
        FileToolsTab::Batch => render_batch(pm, st, x, cy, w, k, tok),
        FileToolsTab::Activity => render_activity(pm, st, x, cy, w, k, tok),
        FileToolsTab::Engines => render_engines(pm, st, x, cy, w, k, tok),
        FileToolsTab::Preferences => render_preferences(pm, st, x, cy, w, k, tok),
    };

    bottom + 24.0 * k
}

fn format_file_size(path: &Path) -> String {
    let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn draw_dropzone(
    pm: &mut Pixmap,
    st: &mut V2State,
    r: FRect,
    title: &str,
    subtitle: &str,
    add_hit: HitId,
    k: f32,
    tok: &ThemeTokens,
) {
    let ts = TypeScale::scaled(k);
    let hov = st.is_hovered(add_hit);
    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, 14.0 * k) {
        pm.fill_path(
            &p,
            &solid(
                if hov { tok.surface_hover } else { tok.surface },
                if tok.dark { 0.72 } else { 0.92 },
            ),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &p,
            &solid(if hov { tok.accent } else { tok.border_strong }, 0.65),
            &Stroke {
                width: 1.4 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    vector_icons::draw_vector_icon(
        pm,
        "plus",
        r.x + 34.0 * k,
        r.y + r.h * 0.5,
        22.0 * k,
        tok.accent,
        0.95,
    );
    st.text.draw_heading_left(
        pm,
        title,
        r.x + 62.0 * k,
        r.y + r.h * 0.5 - 9.0 * k,
        ts.card_title,
        r.w - 220.0 * k,
        tok.text_primary,
        0.98,
    );
    st.text.draw_left(
        pm,
        subtitle,
        r.x + 62.0 * k,
        r.y + r.h * 0.5 + 11.0 * k,
        ts.supporting,
        r.w - 220.0 * k,
        tok.text_secondary,
        0.92,
    );
    let btn_r = FRect::new(r.x + r.w - 140.0 * k, r.y + (r.h - 34.0 * k) * 0.5, 122.0 * k, 34.0 * k);
    draw_button_v2(
        pm,
        &mut st.text,
        btn_r,
        "Add Files",
        Some("plus"),
        ButtonVariant::Primary,
        ControlState {
            hovered: hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(r, add_hit, true);
}

fn render_overview(
    pm: &mut Pixmap,
    st: &mut V2State,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let ts = TypeScale::scaled(k);
    let mut cy = y;

    // 1. Unified Drag-and-Drop Zone
    let dz_h = 84.0 * k;
    let dz_r = FRect::new(x, cy, w, dz_h);
    draw_dropzone(
        pm,
        st,
        dz_r,
        "Drop files here or click Add Files",
        "Images, PDFs, ZIP/7z archives, subtitles, and CSV/JSON data.",
        HitId::FtAddFiles,
        k,
        tok,
    );
    cy += dz_h + 18.0 * k;

    // 2. Output destination strip
    let dest_lbl = st
        .ft
        .output_dir_override
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "Same folder as source file".into());
    st.text.draw_left(
        pm,
        "Output:",
        x,
        cy + 14.0 * k,
        ts.supporting,
        58.0 * k,
        tok.text_secondary,
        0.94,
    );
    st.text.draw_ellipsis_left(
        pm,
        2,
        &dest_lbl,
        x + 62.0 * k,
        cy + 14.0 * k,
        ts.meta,
        (w - 256.0 * k).max(120.0 * k),
        tok.text_primary,
        0.94,
    );
    let chg_r = FRect::new(x + w - 118.0 * k, cy, 118.0 * k, 28.0 * k);
    let chg_hov = st.is_hovered(HitId::FtPickOutputDir);
    draw_button_v2(
        pm,
        &mut st.text,
        chg_r,
        "Change Folder",
        None,
        ButtonVariant::Secondary,
        ControlState {
            hovered: chg_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(chg_r, HitId::FtPickOutputDir, true);
    if st.ft.output_dir_override.is_some() {
        let rst_r = FRect::new(chg_r.x - 66.0 * k, cy, 58.0 * k, 28.0 * k);
        let rst_hov = st.is_hovered(HitId::FtResetOutputDir);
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
        st.register_hit(rst_r, HitId::FtResetOutputDir, true);
    }
    cy += 42.0 * k;

    if st.ft.selected_files.is_empty() {
        // Helpful empty state showing supported workflows
        let sheet_h = 112.0 * k;
        draw_floating_sheet(pm, FRect::new(x, cy, w, sheet_h), 14.0 * k, if tok.dark { 0.56 } else { 0.80 }, false, k, tok);
        st.text.draw_heading_left(
            pm,
            "Ready for your files",
            x + 20.0 * k,
            cy + 28.0 * k,
            ts.card_title,
            w - 40.0 * k,
            tok.text_primary,
            0.96,
        );
        st.text.draw_left(
            pm,
            "Select one or more files above to see matching convert & edit tools. Tip: Shift+Drag in File Explorer opens the quick convert wheel.",
            x + 20.0 * k,
            cy + 56.0 * k,
            ts.supporting,
            w - 40.0 * k,
            tok.text_secondary,
            0.92,
        );
        st.text.draw_left(
            pm,
            "Supported: PNG, JPG, WebP, BMP, TIFF, ICO  •  PDF merge/split/rotate  •  ZIP/7z archives  •  CSV/JSON & SRT/VTT.",
            x + 20.0 * k,
            cy + 82.0 * k,
            ts.meta,
            w - 40.0 * k,
            tok.text_muted,
            0.92,
        );
        return cy + sheet_h;
    }

    // 3. Selected files list
    let files_snapshot = st.ft.selected_files.clone();
    let heading = format!("Selected Files ({})", files_snapshot.len());
    let clear_r = FRect::new(x + w - 76.0 * k, cy - 2.0 * k, 76.0 * k, 26.0 * k);
    let clear_hov = st.is_hovered(HitId::FtClearFiles);
    draw_button_v2(
        pm,
        &mut st.text,
        clear_r,
        "Clear All",
        None,
        ButtonVariant::Ghost,
        ControlState {
            hovered: clear_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(clear_r, HitId::FtClearFiles, true);
    cy = draw_group_heading(pm, &mut st.text, x, cy, w - 90.0 * k, &heading, None, k, tok);

    for (idx, path) in files_snapshot.iter().enumerate().take(8) {
        let rh = 42.0 * k;
        let rr = FRect::new(x, cy, w, rh);
        if let Some(p) = round_rect_path(rr.x, rr.y, rr.w, rr.h, 9.0 * k) {
            pm.fill_path(&p, &solid(tok.surface, 0.85), FillRule::Winding, Transform::identity(), None);
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("FILE")
            .to_ascii_uppercase();
        let sz = format_file_size(path);
        draw_badge(pm, &mut st.text, rr.x + 10.0 * k, rr.y + rh * 0.5, &ext, BadgeTone::Accent, k, tok);
        st.text.draw_left(
            pm,
            name,
            rr.x + 68.0 * k,
            rr.y + rh * 0.5,
            ts.body,
            (rr.w - 200.0 * k).max(100.0 * k),
            tok.text_primary,
            0.96,
        );
        st.text.draw_mono_left(
            pm,
            &sz,
            rr.x + rr.w - 118.0 * k,
            rr.y + rh * 0.5,
            ts.meta,
            72.0 * k,
            tok.text_muted,
            0.92,
        );
        let rm_r = FRect::new(rr.x + rr.w - 38.0 * k, rr.y + 7.0 * k, 28.0 * k, 28.0 * k);
        let rm_hov = st.is_hovered(HitId::FtRemoveFile(idx));
        draw_button_v2(
            pm,
            &mut st.text,
            rm_r,
            "×",
            None,
            ButtonVariant::Ghost,
            ControlState {
                hovered: rm_hov,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(rm_r, HitId::FtRemoveFile(idx), true);
        cy += rh + 6.0 * k;
    }
    if files_snapshot.len() > 8 {
        st.text.draw_left(
            pm,
            &format!("... and {} more selected file(s)", files_snapshot.len() - 8),
            x + 8.0 * k,
            cy + 8.0 * k,
            ts.meta,
            w - 16.0 * k,
            tok.text_muted,
            0.9,
        );
        cy += 22.0 * k;
    }
    cy += 12.0 * k;

    // 4. Context-aware Convert Formats
    let conv_ops = st.ft.cached_convert_ops.clone();
    if !conv_ops.is_empty() {
        cy = draw_group_heading(pm, &mut st.text, x, cy, w, "Convert To", None, k, tok);
        cy = draw_op_button_grid(pm, st, x, cy, w, &conv_ops, false, k, tok);
        cy += 14.0 * k;
    }

    // 5. Context-aware Edit Tools
    let edit_ops = st.ft.cached_edit_ops.clone();
    if !edit_ops.is_empty() {
        cy = draw_group_heading(pm, &mut st.text, x, cy, w, "Edit & Tools", None, k, tok);
        cy = draw_op_button_grid(pm, st, x, cy, w, &edit_ops, true, k, tok);
    }

    cy
}

fn draw_op_button_grid(
    pm: &mut Pixmap,
    st: &mut V2State,
    x: f32,
    y: f32,
    w: f32,
    ops: &[api::WheelOption],
    is_edit: bool,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let gap = 10.0 * k;
    let cols = if w >= 900.0 * k {
        5
    } else if w >= 640.0 * k {
        4
    } else {
        3
    };
    let bw = (w - gap * (cols - 1) as f32) / cols as f32;
    let bh = 38.0 * k;
    let mut cy = y;

    for (idx, op) in ops.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let bx = x + col as f32 * (bw + gap);
        let by = y + row as f32 * (bh + gap);
        let br = FRect::new(bx, by, bw, bh);
        let id = if is_edit {
            HitId::FtRunEdit(idx)
        } else {
            HitId::FtRunConvert(idx)
        };
        let op_hov = st.is_hovered(id);
        let op_foc = st.is_focused(id);
        draw_button_v2(
            pm,
            &mut st.text,
            br,
            &op.label,
            None,
            if is_edit {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::SoftAccent
            },
            ControlState {
                hovered: op_hov,
                focused: op_foc,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(br, id, true);
        cy = by + bh;
    }
    cy + 6.0 * k
}

fn render_batch(
    pm: &mut Pixmap,
    st: &mut V2State,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let ts = TypeScale::scaled(k);
    let mut cy = y;
    let dz_r = FRect::new(x, cy, w, 78.0 * k);
    draw_dropzone(
        pm,
        st,
        dz_r,
        "Add multiple files for batch processing",
        "Runs compatible conversions across all queued files with per-file error reporting.",
        HitId::FtBatchAddFiles,
        k,
        tok,
    );
    cy += 94.0 * k;

    let files = st.ft.batch_files.clone();
    if files.is_empty() {
        st.text.draw_left(
            pm,
            "No batch files queued yet. Click Add Files above to start a batch.",
            x + 4.0 * k,
            cy + 12.0 * k,
            ts.supporting,
            w - 8.0 * k,
            tok.text_muted,
            0.92,
        );
        return cy + 36.0 * k;
    }

    let clear_r = FRect::new(x + w - 76.0 * k, cy - 2.0 * k, 76.0 * k, 26.0 * k);
    let clear_hov = st.is_hovered(HitId::FtBatchClearFiles);
    draw_button_v2(
        pm,
        &mut st.text,
        clear_r,
        "Clear Batch",
        None,
        ButtonVariant::Ghost,
        ControlState {
            hovered: clear_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(clear_r, HitId::FtBatchClearFiles, true);
    cy = draw_group_heading(
        pm,
        &mut st.text,
        x,
        cy,
        w - 90.0 * k,
        &format!("Batch Queue ({} files)", files.len()),
        None,
        k,
        tok,
    );

    for (idx, p) in files.iter().enumerate().take(10) {
        let rr = FRect::new(x, cy, w, 34.0 * k);
        if let Some(rp) = round_rect_path(rr.x, rr.y, rr.w, rr.h, 8.0 * k) {
            pm.fill_path(&rp, &solid(tok.surface, 0.80), FillRule::Winding, Transform::identity(), None);
        }
        let nm = p.file_name().and_then(|n| n.to_str()).unwrap_or("file");
        st.text.draw_left(pm, nm, rr.x + 12.0 * k, rr.y + 17.0 * k, ts.supporting, rr.w - 60.0 * k, tok.text_primary, 0.95);
        let rm_r = FRect::new(rr.x + rr.w - 34.0 * k, rr.y + 4.0 * k, 26.0 * k, 26.0 * k);
        let rm_hov = st.is_hovered(HitId::FtBatchRemoveFile(idx));
        draw_button_v2(
            pm,
            &mut st.text,
            rm_r,
            "×",
            None,
            ButtonVariant::Ghost,
            ControlState {
                hovered: rm_hov,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(rm_r, HitId::FtBatchRemoveFile(idx), true);
        cy += 40.0 * k;
    }
    cy += 12.0 * k;

    let ops = st.ft.cached_batch_ops.clone();
    if ops.is_empty() {
        st.text.draw_left(
            pm,
            "Selected files do not share a common batch conversion format.",
            x,
            cy + 12.0 * k,
            ts.supporting,
            w,
            tok.warning,
            0.94,
        );
        cy += 34.0 * k;
    } else {
        cy = draw_group_heading(pm, &mut st.text, x, cy, w, "Run Batch Conversion", None, k, tok);
        let gap = 10.0 * k;
        let cols = if w >= 860.0 * k { 5 } else { 3 };
        let bw = (w - gap * (cols - 1) as f32) / cols as f32;
        let bh = 38.0 * k;
        for (idx, op) in ops.iter().enumerate() {
            let bx = x + (idx % cols) as f32 * (bw + gap);
            let by = cy + (idx / cols) as f32 * (bh + gap);
            let br = FRect::new(bx, by, bw, bh);
            let id = HitId::FtBatchRunConvert(idx);
            let op_hov = st.is_hovered(id);
            draw_button_v2(
                pm,
                &mut st.text,
                br,
                &op.label,
                None,
                ButtonVariant::SoftAccent,
                ControlState {
                    hovered: op_hov,
                    ..ControlState::normal()
                },
                k,
                tok,
            );
            st.register_hit(br, id, true);
        }
        let rows = (ops.len() + cols - 1) / cols;
        cy += rows as f32 * (bh + gap) + 6.0 * k;
    }

    cy
}

fn render_activity(
    pm: &mut Pixmap,
    st: &mut V2State,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let ts = TypeScale::scaled(k);
    let mut cy = y;

    // Filter pills + Clear Finished button
    let mut fx = x;
    for &filter in ActivityFilter::ALL {
        let fw = st.text.width_role(1, filter.label(), ts.supporting) + 28.0 * k;
        let fr = FRect::new(fx, cy, fw, 30.0 * k);
        let sel = st.ft.activity_filter == filter;
        let id = HitId::FtActivityFilter(filter);
        draw_glass_pill(pm, fr, sel, st.is_hovered(id), k, tok);
        st.text.draw_heading(
            pm,
            filter.label(),
            fr.x + fr.w * 0.5,
            fr.y + fr.h * 0.5,
            ts.supporting,
            fw - 12.0 * k,
            if sel { tok.text_primary } else { tok.text_secondary },
            0.96,
        );
        st.register_hit(fr, id, true);
        fx += fw + 8.0 * k;
    }

    let clr_r = FRect::new(x + w - 120.0 * k, cy, 120.0 * k, 30.0 * k);
    let clr_hov = st.is_hovered(HitId::FtClearFinishedJobs);
    draw_button_v2(
        pm,
        &mut st.text,
        clr_r,
        "Clear Finished",
        None,
        ButtonVariant::Ghost,
        ControlState {
            hovered: clr_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(clr_r, HitId::FtClearFinishedJobs, true);
    cy += 44.0 * k;

    let jobs = file_tools::runtime()
        .lock()
        .map(|rt| rt.queue.jobs.clone())
        .unwrap_or_default();

    let filtered: Vec<_> = jobs
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, j)| match st.ft.activity_filter {
            ActivityFilter::All => true,
            ActivityFilter::Running => !j.state.is_terminal(),
            ActivityFilter::Completed => matches!(j.state, JobState::Completed { .. }),
            ActivityFilter::Failed => matches!(
                j.state,
                JobState::Failed { .. } | JobState::Cancelled | JobState::Interrupted
            ),
        })
        .collect();

    if filtered.is_empty() {
        draw_floating_sheet(pm, FRect::new(x, cy, w, 92.0 * k), 14.0 * k, if tok.dark { 0.54 } else { 0.80 }, false, k, tok);
        st.text.draw_heading_left(pm, "No activity yet", x + 20.0 * k, cy + 32.0 * k, ts.card_title, w - 40.0 * k, tok.text_primary, 0.96);
        st.text.draw_left(pm, "Converted, edited, and batch jobs appear here with live progress and history.", x + 20.0 * k, cy + 58.0 * k, ts.supporting, w - 40.0 * k, tok.text_secondary, 0.92);
        return cy + 96.0 * k;
    }

    for (orig_idx, job) in filtered.into_iter().take(40) {
        let is_exp = st.ft.expanded_job_id.as_deref() == Some(job.id.as_str());
        let is_failed = matches!(job.state, JobState::Failed { .. });
        let is_done = matches!(job.state, JobState::Completed { .. });
        let is_running = !job.state.is_terminal();

        let (summary_text, raw_err_text, is_cfa) = match &job.state {
            JobState::Failed { message } => {
                let (sum, raw) = crate::file_tools::output::summarize_error(message);
                let low = raw.to_ascii_lowercase();
                let cfa = low.contains("controlled folder access")
                    || low.contains("ransomware protection")
                    || low.contains("windows protected this folder");
                (sum, Some(raw), cfa)
            }
            JobState::Running { percent: Some(p), stage } => {
                (format!("{stage} ({:.0}%)", p.clamp(0.0, 100.0)), None, false)
            }
            JobState::Running { percent: None, stage } => (stage.clone(), None, false),
            JobState::Completed { outputs } => {
                (format!("{} output(s) saved to {}", outputs.len(), job.output_dir), None, false)
            }
            _ => (job.output_dir.clone(), None, false),
        };

        // Measure wrapped text height BEFORE drawing so cards never overflow horizontally
        let inner_w = (w - 28.0 * k).max(160.0 * k);
        let top_btn_reserve = if is_done {
            196.0 * k
        } else if is_failed || (is_running && job.supports_cancel) {
            166.0 * k
        } else {
            94.0 * k
        };
        let title_max_w = (w - 122.0 * k - top_btn_reserve).max(120.0 * k);
        let detail_line_h = 18.0 * k;
        let detail_lines = st.text.wrap_lines(0, &summary_text, ts.supporting, inner_w);
        let detail_count = detail_lines.len().min(3).max(1);
        let base_h = 44.0 * k + detail_count as f32 * detail_line_h + if is_running { 18.0 * k } else { 14.0 * k };

        // Expanded details panel height calculated dynamically from wrapped technical text
        let cfa_steps = [
            "1. Choose a different output folder, such as Downloads.",
            "2. Or open Windows Security.",
            "3. Go to Virus & threat protection → Ransomware protection → Allow an app through Controlled folder access.",
            "4. Add the installed Orvyn executable if you trust it.",
        ];
        let mut exp_body_lines = Vec::new();
        let meta_line_h = 17.0 * k;
        let mut exp_h = 0.0;
        let mut cfa_guide_h = 0.0;
        if is_exp {
            if is_cfa {
                for step in &cfa_steps {
                    let wl = st.text.wrap_lines(0, step, ts.supporting, inner_w - 12.0 * k);
                    cfa_guide_h += wl.len() as f32 * detail_line_h;
                }
                cfa_guide_h += 12.0 * k;
            }
            let src_line = format!("Source: {}", job.inputs.join(", "));
            let dst_line = format!("Destination: {}", job.output_dir);
            let id_line = format!("Job ID: {}  •  Engine: {}  •  Target: {}", job.id, job.engine_id, job.target_format);
            exp_body_lines.extend(st.text.wrap_lines(2, &src_line, ts.meta, inner_w - 12.0 * k));
            exp_body_lines.extend(st.text.wrap_lines(2, &dst_line, ts.meta, inner_w - 12.0 * k));
            exp_body_lines.extend(st.text.wrap_lines(2, &id_line, ts.meta, inner_w - 12.0 * k));
            if let Some(ref raw) = raw_err_text {
                let diag = format!("Diagnostic: {}", raw.replace('\n', " "));
                let wl = st.text.wrap_lines(2, &diag, ts.meta, inner_w - 12.0 * k);
                exp_body_lines.extend(wl.into_iter().take(6));
            }
            // Extra bottom bar for Copy Details + (if CFA) Open Windows Security
            exp_h = 16.0 * k + cfa_guide_h + exp_body_lines.len() as f32 * meta_line_h + 44.0 * k;
        }

        let rh = base_h + exp_h;
        let rr = FRect::new(x, cy, w, rh);
        draw_floating_sheet(pm, rr, 12.0 * k, if tok.dark { 0.72 } else { 0.94 }, false, k, tok);

        let tone = match &job.state {
            JobState::Completed { .. } => BadgeTone::Success,
            JobState::Failed { .. } => BadgeTone::Danger,
            JobState::Running { .. } | JobState::Queued | JobState::WaitingForEngine { .. } => BadgeTone::Accent,
            _ => BadgeTone::Warning,
        };
        draw_badge(pm, &mut st.text, rr.x + 14.0 * k, rr.y + 24.0 * k, job.state.label(), tone, k, tok);

        let title_x = rr.x + 108.0 * k;
        st.text.draw_ellipsis_left(
            pm,
            1,
            &job.title(),
            title_x,
            rr.y + 24.0 * k,
            ts.body,
            title_max_w,
            tok.text_primary,
            0.98,
        );

        // Wrapped readable summary (never shrinks font, never overflows horizontally)
        st.text.draw_wrapped_left(
            pm,
            0,
            &summary_text,
            rr.x + 14.0 * k,
            rr.y + 44.0 * k,
            ts.supporting,
            detail_line_h,
            inner_w,
            Some(3),
            if is_failed { tok.danger } else { tok.text_secondary },
            0.96,
        );

        // Real progress bar when running
        if let JobState::Running { percent, .. } = &job.state {
            let bar_y = rr.y + 44.0 * k + detail_count as f32 * detail_line_h + 6.0 * k;
            let bar_r = FRect::new(rr.x + 14.0 * k, bar_y, inner_w, 4.0 * k);
            if let Some(bp) = round_rect_path(bar_r.x, bar_r.y, bar_r.w, bar_r.h, 2.0 * k) {
                pm.fill_path(&bp, &solid(tok.surface_hover, 1.0), FillRule::Winding, Transform::identity(), None);
            }
            let frac = percent.map(|p| (p / 100.0).clamp(0.05, 1.0)).unwrap_or(0.35);
            if let Some(fp) = round_rect_path(bar_r.x, bar_r.y, bar_r.w * frac, bar_r.h, 2.0 * k) {
                pm.fill_path(&fp, &solid(tok.accent, 1.0), FillRule::Winding, Transform::identity(), None);
            }
        }

        // Right-aligned action buttons on the header row (cleanly separated from wrapped body)
        let mut bx = rr.x + rr.w - 14.0 * k;
        let btn_y = rr.y + 10.0 * k;
        if is_running && job.supports_cancel {
            let cr = FRect::new(bx - 72.0 * k, btn_y, 72.0 * k, 28.0 * k);
            let c_hov = st.is_hovered(HitId::FtJobCancel(orig_idx));
            draw_button_v2(
                pm, &mut st.text, cr, "Cancel", None, ButtonVariant::Danger,
                ControlState { hovered: c_hov, ..ControlState::normal() },
                k, tok,
            );
            st.register_hit(cr, HitId::FtJobCancel(orig_idx), true);
            bx = cr.x - 8.0 * k;
        } else if is_done {
            let op_r = FRect::new(bx - 102.0 * k, btn_y, 102.0 * k, 28.0 * k);
            let o_hov = st.is_hovered(HitId::FtJobOpenFolder(orig_idx));
            draw_button_v2(
                pm, &mut st.text, op_r, "Open Folder", None, ButtonVariant::SoftAccent,
                ControlState { hovered: o_hov, ..ControlState::normal() },
                k, tok,
            );
            st.register_hit(op_r, HitId::FtJobOpenFolder(orig_idx), true);
            bx = op_r.x - 8.0 * k;
        } else if is_failed {
            let rt_r = FRect::new(bx - 66.0 * k, btn_y, 66.0 * k, 28.0 * k);
            let r_hov = st.is_hovered(HitId::FtJobRetry(orig_idx));
            draw_button_v2(
                pm, &mut st.text, rt_r, "Retry", None, ButtonVariant::SoftAccent,
                ControlState { hovered: r_hov, ..ControlState::normal() },
                k, tok,
            );
            st.register_hit(rt_r, HitId::FtJobRetry(orig_idx), true);
            bx = rt_r.x - 8.0 * k;
        }

        let det_r = FRect::new(bx - 74.0 * k, btn_y, 74.0 * k, 28.0 * k);
        let d_hov = st.is_hovered(HitId::FtJobToggleExpand(orig_idx));
        draw_button_v2(
            pm, &mut st.text, det_r, if is_exp { "Hide" } else { "Details" }, None, ButtonVariant::Ghost,
            ControlState { hovered: d_hov, ..ControlState::normal() },
            k, tok,
        );
        st.register_hit(det_r, HitId::FtJobToggleExpand(orig_idx), true);

        if is_exp {
            draw_separator(pm, rr.x + 14.0 * k, rr.y + base_h, inner_w, k, tok);
            let mut dy = rr.y + base_h + 12.0 * k;
            if is_cfa {
                for step in &cfa_steps {
                    dy = st.text.draw_wrapped_left(
                        pm,
                        0,
                        step,
                        rr.x + 18.0 * k,
                        dy,
                        ts.supporting,
                        detail_line_h,
                        inner_w - 12.0 * k,
                        None,
                        tok.text_primary,
                        0.95,
                    );
                }
                dy += 10.0 * k;
            }
            for line in &exp_body_lines {
                st.text.draw_mono_left(
                    pm,
                    line,
                    rr.x + 18.0 * k,
                    dy + meta_line_h * 0.5,
                    ts.meta,
                    inner_w - 12.0 * k,
                    tok.text_secondary,
                    0.92,
                );
                dy += meta_line_h;
            }
            let act_y = rr.y + rr.h - 38.0 * k;
            let copy_r = FRect::new(rr.x + 14.0 * k, act_y, 118.0 * k, 28.0 * k);
            let copy_hov = st.is_hovered(HitId::FtJobCopyDetails(orig_idx));
            draw_button_v2(
                pm,
                &mut st.text,
                copy_r,
                "Copy Details",
                Some("copy"),
                ButtonVariant::Secondary,
                ControlState {
                    hovered: copy_hov,
                    ..ControlState::normal()
                },
                k,
                tok,
            );
            st.register_hit(copy_r, HitId::FtJobCopyDetails(orig_idx), true);

            if is_cfa {
                let ws_r = FRect::new(copy_r.x + copy_r.w + 10.0 * k, act_y, 178.0 * k, 28.0 * k);
                let ws_hov = st.is_hovered(HitId::FtOpenWindowsSecurity);
                draw_button_v2(
                    pm,
                    &mut st.text,
                    ws_r,
                    "Open Windows Security",
                    Some("link"),
                    ButtonVariant::SoftAccent,
                    ControlState {
                        hovered: ws_hov,
                        ..ControlState::normal()
                    },
                    k,
                    tok,
                );
                st.register_hit(ws_r, HitId::FtOpenWindowsSecurity, true);
            }
        }

        cy += rh + 10.0 * k;
    }

    cy
}

fn render_engines(
    pm: &mut Pixmap,
    st: &mut V2State,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let ts = TypeScale::scaled(k);
    let mut cy = y;

    // Lazily check winget availability once so Engines page never polls in the background
    if st.ft.winget_available.is_none() {
        st.ft.winget_available = Some(crate::file_tools::engine::is_winget_available());
    }
    let has_winget = st.ft.winget_available.unwrap_or(false);

    // Header utility row with Re-check button
    let recheck_r = FRect::new(x + w - 104.0 * k, cy - 2.0 * k, 104.0 * k, 28.0 * k);
    let recheck_hov = st.is_hovered(HitId::FtRefreshEngines);
    draw_button_v2(
        pm,
        &mut st.text,
        recheck_r,
        "Re-check",
        Some("refresh"),
        ButtonVariant::Ghost,
        ControlState {
            hovered: recheck_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(recheck_r, HitId::FtRefreshEngines, true);
    cy = draw_group_heading(pm, &mut st.text, x, cy, w - 116.0 * k, "Processing Engines", None, k, tok);

    let engines = file_tools::runtime()
        .lock()
        .map(|rt| rt.registry.engines.clone())
        .unwrap_or_default();

    for (idx, eng) in engines.iter().enumerate() {
        let is_ffmpeg = eng.manifest.id == "media-ffmpeg";
        let is_healthy = eng.health == crate::file_tools::engine::EngineHealth::Healthy;
        let is_corrupt = eng.health == crate::file_tools::engine::EngineHealth::Corrupt;
        let ready = is_healthy && eng.enabled;
        let tone = if ready {
            BadgeTone::Success
        } else if !eng.enabled {
            BadgeTone::Warning
        } else if is_corrupt {
            BadgeTone::Danger
        } else {
            BadgeTone::Neutral
        };
        let status_lbl = if !eng.enabled {
            "Disabled"
        } else if is_healthy {
            "Ready"
        } else if is_corrupt {
            "Needs Repair"
        } else if is_ffmpeg && st.ft.ffmpeg_installing {
            "Installing..."
        } else {
            "Not Installed"
        };

        let note = if eng.status_note.trim().is_empty() {
            "Ready for file processing."
        } else {
            eng.status_note.as_str()
        };
        let note_max_w = (w - 220.0 * k).max(180.0 * k);
        let note_lh = 17.5 * k;
        let note_lines = st.text.wrap_lines(0, note, ts.supporting, note_max_w);
        let extra_ffmpeg_h = if is_ffmpeg && !is_healthy {
            let status_h = if let Some((ref msg, _)) = st.ft.ffmpeg_status_msg {
                st.text.wrap_lines(0, msg, ts.meta, w - 36.0 * k).len().min(3) as f32 * 16.0 * k + 8.0 * k
            } else {
                0.0
            };
            48.0 * k + status_h
        } else {
            0.0
        };
        let rh = 44.0 * k + note_lines.len().min(3) as f32 * note_lh + 14.0 * k + extra_ffmpeg_h;
        let rr = FRect::new(x, cy, w, rh);
        draw_floating_sheet(pm, rr, 12.0 * k, if tok.dark { 0.70 } else { 0.92 }, false, k, tok);

        st.text.draw_heading_left(
            pm,
            &eng.manifest.name,
            rr.x + 18.0 * k,
            rr.y + 24.0 * k,
            ts.card_title,
            rr.w - 240.0 * k,
            tok.text_primary,
            0.98,
        );
        let badge_w = st.text.width_role(1, status_lbl, ts.meta) + 22.0 * k;
        let btn_r = FRect::new(rr.x + rr.w - 102.0 * k, rr.y + 16.0 * k, 86.0 * k, 32.0 * k);
        draw_badge(
            pm,
            &mut st.text,
            btn_r.x - badge_w - 12.0 * k,
            rr.y + 24.0 * k,
            status_lbl,
            tone,
            k,
            tok,
        );
        st.text.draw_wrapped_left(
            pm,
            0,
            note,
            rr.x + 18.0 * k,
            rr.y + 42.0 * k,
            ts.supporting,
            note_lh,
            note_max_w,
            Some(3),
            tok.text_secondary,
            0.92,
        );

        let eng_hov = st.is_hovered(HitId::FtEngineToggle(idx));
        draw_button_v2(
            pm,
            &mut st.text,
            btn_r,
            if eng.enabled { "Disable" } else { "Enable" },
            None,
            ButtonVariant::Secondary,
            ControlState {
                hovered: eng_hov,
                ..ControlState::normal()
            },
            k,
            tok,
        );
        st.register_hit(btn_r, HitId::FtEngineToggle(idx), true);

        if is_ffmpeg && !is_healthy {
            let mut fy = rr.y + 42.0 * k + note_lines.len().min(3) as f32 * note_lh + 12.0 * k;
            if has_winget {
                let inst_r = FRect::new(rr.x + 18.0 * k, fy, 136.0 * k, 32.0 * k);
                let busy = st.ft.ffmpeg_installing;
                let inst_hov = !busy && st.is_hovered(HitId::FtInstallFfmpeg);
                draw_button_v2(
                    pm,
                    &mut st.text,
                    inst_r,
                    if busy { "Installing..." } else { "Install FFmpeg" },
                    if busy { None } else { Some("plus") },
                    ButtonVariant::Primary,
                    ControlState {
                        hovered: inst_hov,
                        disabled: busy,
                        ..ControlState::normal()
                    },
                    k,
                    tok,
                );
                if !busy {
                    st.register_hit(inst_r, HitId::FtInstallFfmpeg, true);
                }
                let dl_r = FRect::new(inst_r.x + inst_r.w + 10.0 * k, fy, 152.0 * k, 32.0 * k);
                let dl_hov = st.is_hovered(HitId::FtFfmpegDownloadPage);
                draw_button_v2(
                    pm,
                    &mut st.text,
                    dl_r,
                    "Official Download",
                    Some("link"),
                    ButtonVariant::Ghost,
                    ControlState {
                        hovered: dl_hov,
                        ..ControlState::normal()
                    },
                    k,
                    tok,
                );
                st.register_hit(dl_r, HitId::FtFfmpegDownloadPage, true);
            } else {
                let dl_r = FRect::new(rr.x + 18.0 * k, fy, 158.0 * k, 32.0 * k);
                let dl_hov = st.is_hovered(HitId::FtFfmpegDownloadPage);
                draw_button_v2(
                    pm,
                    &mut st.text,
                    dl_r,
                    "Official Download",
                    Some("link"),
                    ButtonVariant::Primary,
                    ControlState {
                        hovered: dl_hov,
                        ..ControlState::normal()
                    },
                    k,
                    tok,
                );
                st.register_hit(dl_r, HitId::FtFfmpegDownloadPage, true);
                st.text.draw_left(
                    pm,
                    "winget not found. Download from ffmpeg.org or place ffmpeg.exe in engines folder.",
                    dl_r.x + dl_r.w + 12.0 * k,
                    fy + 16.0 * k,
                    ts.meta,
                    (rr.w - dl_r.w - 60.0 * k).max(120.0 * k),
                    tok.text_muted,
                    0.92,
                );
            }
            fy += 40.0 * k;
            if let Some((ref msg, is_err)) = st.ft.ffmpeg_status_msg {
                st.text.draw_wrapped_left(
                    pm,
                    0,
                    msg,
                    rr.x + 18.0 * k,
                    fy,
                    ts.meta,
                    16.0 * k,
                    rr.w - 36.0 * k,
                    Some(3),
                    if is_err { tok.danger } else { tok.accent },
                    0.95,
                );
            }
        }

        cy += rh + 10.0 * k;
    }

    cy
}

fn draw_settings_row_frame(
    pm: &mut Pixmap,
    r: FRect,
    k: f32,
    tok: &ThemeTokens,
) {
    if let Some(p) = round_rect_path(r.x, r.y, r.w, r.h, 12.0 * k) {
        pm.fill_path(
            &p,
            &solid(tok.surface, if tok.dark { 0.72 } else { 0.94 }),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        pm.stroke_path(
            &p,
            &solid(tok.border_subtle, 0.70),
            &Stroke {
                width: 1.0 * k,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
}

fn render_preferences(
    pm: &mut Pixmap,
    st: &mut V2State,
    x: f32,
    y: f32,
    w: f32,
    k: f32,
    tok: &ThemeTokens,
) -> f32 {
    let ts = TypeScale::scaled(k);
    let mut cy = draw_group_heading(pm, &mut st.text, x, y, w, "Output Location", None, k, tok);

    // Row 1: Output Folder
    let row_h = 68.0 * k;
    let r1 = FRect::new(x, cy, w, row_h);
    draw_settings_row_frame(pm, r1, k, tok);
    let dest = st
        .ft
        .output_dir_override
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "Same folder as source file".into());
    let right_w1 = if st.ft.output_dir_override.is_some() { 214.0 * k } else { 140.0 * k };
    let text_w1 = (r1.w - right_w1 - 36.0 * k).max(140.0 * k);
    st.text.draw_heading_left(pm, "Default Output Folder", r1.x + 18.0 * k, r1.y + 23.0 * k, ts.body, text_w1, tok.text_primary, 0.98);
    st.text.draw_ellipsis_left(pm, 2, &dest, r1.x + 18.0 * k, r1.y + 45.0 * k, ts.meta, text_w1, tok.text_secondary, 0.94);

    let pick_r = FRect::new(r1.x + r1.w - 142.0 * k, r1.y + (row_h - 32.0 * k) * 0.5, 124.0 * k, 32.0 * k);
    let pick_hov = st.is_hovered(HitId::FtPickOutputDir);
    draw_button_v2(
        pm,
        &mut st.text,
        pick_r,
        "Choose Folder",
        None,
        ButtonVariant::Secondary,
        ControlState {
            hovered: pick_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(pick_r, HitId::FtPickOutputDir, true);
    if st.ft.output_dir_override.is_some() {
        let rst_r = FRect::new(pick_r.x - 72.0 * k, r1.y + (row_h - 32.0 * k) * 0.5, 64.0 * k, 32.0 * k);
        let rst_hov = st.is_hovered(HitId::FtResetOutputDir);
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
        st.register_hit(rst_r, HitId::FtResetOutputDir, true);
    }
    cy += row_h + 18.0 * k;

    cy = draw_group_heading(pm, &mut st.text, x, cy, w, "Quality & Notifications", None, k, tok);

    // Row 2: JPEG / WebP Quality
    let r2 = FRect::new(x, cy, w, row_h);
    draw_settings_row_frame(pm, r2, k, tok);
    let text_w2 = (r2.w - 180.0 * k).max(160.0 * k);
    st.text.draw_heading_left(pm, "Image Compression Quality", r2.x + 18.0 * k, r2.y + 23.0 * k, ts.body, text_w2, tok.text_primary, 0.98);
    st.text.draw_left(pm, "Applies to lossy JPEG and WebP exports (40–100%).", r2.x + 18.0 * k, r2.y + 45.0 * k, ts.supporting, text_w2, tok.text_secondary, 0.92);

    let ctrl_y2 = r2.y + (row_h - 30.0 * k) * 0.5;
    let plus_r = FRect::new(r2.x + r2.w - 48.0 * k, ctrl_y2, 30.0 * k, 30.0 * k);
    let q_lbl = format!("{}%", st.ft.jpeg_quality);
    st.text.draw_mono(pm, &q_lbl, plus_r.x - 32.0 * k, r2.y + row_h * 0.5, ts.body, 54.0 * k, tok.text_primary, 0.98);
    let minus_r = FRect::new(plus_r.x - 94.0 * k, ctrl_y2, 30.0 * k, 30.0 * k);
    let m_hov = st.is_hovered(HitId::FtQualityStep(-1));
    let p_hov = st.is_hovered(HitId::FtQualityStep(1));
    draw_button_v2(pm, &mut st.text, minus_r, "−", None, ButtonVariant::Secondary, ControlState { hovered: m_hov, ..ControlState::normal() }, k, tok);
    draw_button_v2(pm, &mut st.text, plus_r, "+", None, ButtonVariant::Secondary, ControlState { hovered: p_hov, ..ControlState::normal() }, k, tok);
    st.register_hit(minus_r, HitId::FtQualityStep(-1), true);
    st.register_hit(plus_r, HitId::FtQualityStep(1), true);
    cy += row_h + 10.0 * k;

    // Row 3: Completion Notifications Toggle (properly aligned inside row container)
    let r3 = FRect::new(x, cy, w, row_h);
    draw_settings_row_frame(pm, r3, k, tok);
    let text_w3 = (r3.w - 104.0 * k).max(160.0 * k);
    st.text.draw_heading_left(pm, "Completion Notifications", r3.x + 18.0 * k, r3.y + 23.0 * k, ts.body, text_w3, tok.text_primary, 0.98);
    st.text.draw_left(pm, "Show a brief toast notification when a file job completes or fails.", r3.x + 18.0 * k, r3.y + 45.0 * k, ts.supporting, text_w3, tok.text_secondary, 0.92);

    let tr = FRect::new(r3.x + r3.w - 62.0 * k, r3.y + (row_h - 24.0 * k) * 0.5, 44.0 * k, 24.0 * k);
    let tog_hit = FRect::new(tr.x - 6.0 * k, tr.y - 6.0 * k, tr.w + 12.0 * k, tr.h + 12.0 * k);
    crate::ui_design::draw_toggle_v2(
        pm,
        tr,
        st.ft.notify_on_complete,
        ControlState {
            hovered: st.is_hovered(HitId::FtToggleNotify),
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(tog_hit, HitId::FtToggleNotify, true);
    cy += row_h + 18.0 * k;

    let reset_r = FRect::new(x, cy, 174.0 * k, 34.0 * k);
    let reset_hov = st.is_hovered(HitId::FtResetPrefs);
    draw_button_v2(
        pm,
        &mut st.text,
        reset_r,
        "Reset Preferences",
        None,
        ButtonVariant::Secondary,
        ControlState {
            hovered: reset_hov,
            ..ControlState::normal()
        },
        k,
        tok,
    );
    st.register_hit(reset_r, HitId::FtResetPrefs, true);
    cy + 46.0 * k
}
