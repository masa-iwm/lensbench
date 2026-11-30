//! 面の形の図: 面の図（surface-map）・断面（surface-section）・Sag Table（sag-table）

use egui::Ui;
use egui_plot::Plot;
use lensbench_analysis::defs::{SagTableOut, SurfDir, SurfQty, SurfaceMapOut, SurfaceSectionOut};

use crate::figures::{fig_height, heatmap, weak, Cmap, Grid, Out};
use crate::figures_aber::{draw, row_height, segments, warn_text};
use crate::i18n::{tr, trf};
use crate::plot_tools::{self, Series};
use crate::plots::fmt_sig;
use crate::theme;

/// 図を描く解析
pub(crate) const CMDS: &[&str] = &["surface-map", "surface-section", "sag-table"];

/// 量の名前（単位つき）
fn qty_label(q: SurfQty, d: SurfDir, unit: &str) -> String {
    let dir = match d {
        SurfDir::Tangential => tr("tangential"),
        SurfDir::Sagittal => tr("sagittal"),
        SurfDir::X => "x",
        SurfDir::Y => "y",
        SurfDir::Modulus => tr("modulus"),
    };
    let name = match q {
        SurfQty::Sag => tr("Sag").to_string(),
        SurfQty::Curvature => format!("{} ({dir})", tr("Curvature")),
        SurfQty::Slope => format!("{} ({dir})", tr("Slope")),
        SurfQty::Phase => tr("Phase").to_string(),
        SurfQty::PhaseSlope => format!("{} ({dir})", tr("Phase slope")),
    };
    if unit.is_empty() {
        name
    } else {
        format!("{name} [{unit}]")
    }
}

/// 面の番号・コメント・引いた球の 1 行
fn caption(ui: &mut Ui, surface: usize, comment: &str, sphere: Option<f64>, warnings: &[String]) {
    let mut s = trf("Surface {}", &[&surface]);
    if !comment.is_empty() {
        s = format!("{s} · {comment}");
    }
    if let Some(r) = sphere {
        s = format!(
            "{s} · {}",
            trf("sphere removed, radius {}", &[&fmt_sig(r, 7)])
        );
    }
    ui.label(weak(ui, s));
    if !warnings.is_empty() {
        ui.label(weak(ui, warn_text(warnings)));
    }
}

fn surface_map(ui: &mut Ui, id: u64, m: &SurfaceMapOut) -> bool {
    let n = m.x.len();
    if n == 0 || m.values.len() != m.y.len() {
        return false;
    }
    caption(
        ui,
        m.surface,
        &m.comment,
        m.sphere.as_ref().map(|s| s.radius),
        &m.warnings,
    );
    ui.label(weak(
        ui,
        trf("P-V {} · RMS {}", &[&fmt_sig(m.pv, 4), &fmt_sig(m.rms, 4)]),
    ));
    // 行 0 が +y の格子に
    let mut v = Vec::with_capacity(n * m.y.len());
    for r in m.values.iter().rev() {
        v.extend((0..n).map(|i| r.get(i).copied().unwrap_or(f64::NAN)));
    }
    let d = if n > 1 {
        (m.x[n - 1] - m.x[0]) / (n - 1) as f64
    } else {
        1.0
    };
    let g = Grid {
        w: n,
        h: m.y.len(),
        v,
        extent: [
            m.x[0] - d / 2.0,
            m.x[n - 1] + d / 2.0,
            m.y[0] - d / 2.0,
            m.y[m.y.len() - 1] + d / 2.0,
        ],
    };
    let (lo, hi) = g.range().unwrap_or((0.0, 1.0));
    let (lo, hi) = if hi > lo {
        (lo, hi)
    } else {
        (lo - 0.5, hi + 0.5)
    };
    let h = fig_height(ui, 8.0);
    heatmap(
        ui,
        ("surface-map", id),
        &g,
        Cmap::Viridis,
        lo,
        hi,
        ("x [mm]", "y [mm]", &qty_label(m.data, m.dir, &m.unit)),
        h,
    );
    true
}

fn surface_section(ui: &mut Ui, id: u64, s: &SurfaceSectionOut) -> bool {
    if s.s.is_empty() {
        return false;
    }
    caption(
        ui,
        s.surface,
        &s.comment,
        s.sphere.as_ref().map(|x| x.radius),
        &s.warnings,
    );
    let name = qty_label(s.data, s.dir, &s.unit);
    let h = row_height(ui, 1, 200.0);
    let plot = Plot::new(("surface-section", id))
        .height(h)
        .x_axis_label(trf("Position along {} deg [mm]", &[&fmt_sig(s.angle, 4)]))
        .y_axis_label(name.clone());
    plot_tools::show(ui, plot, "", |p, reg| {
        let col = theme::series(0);
        let segs = segments(&s.s, &s.values);
        let pts: Vec<[f64; 2]> = segs.iter().flatten().copied().collect();
        reg.push(Series::new(name.clone(), col, &pts));
        draw(p, segs, col, false, &name);
    });
    true
}

fn sag_table(ui: &mut Ui, id: u64, t: &SagTableOut) -> bool {
    if t.y.is_empty() {
        return false;
    }
    caption(ui, t.surface, &t.comment, Some(t.bfs_radius), &t.warnings);
    ui.label(weak(
        ui,
        trf(
            "Max depth {} · volume {} mm³ · max slope deviation {}",
            &[
                &fmt_sig(t.max_depth, 4),
                &fmt_sig(t.volume, 4),
                &fmt_sig(t.max_slope_dev, 4),
            ],
        ),
    ));
    let key = egui::Id::unique(("sag-table-q", id));
    let mut q: usize = ui.ctx().data_mut(|d| *d.get_temp_mut_or(key, 0usize));
    ui.horizontal(|ui| {
        ui.selectable_value(&mut q, 0, tr("Deviation from the sphere"));
        ui.selectable_value(&mut q, 1, tr("Slope deviation"));
        ui.selectable_value(&mut q, 2, tr("Sag"));
    });
    ui.ctx().data_mut(|d| d.insert_temp(key, q));
    let lines: Vec<(String, &Vec<f64>, bool)> = match q {
        0 => vec![
            (tr("Deviation").to_string(), &t.deviation, false),
            (tr("Depth to remove").to_string(), &t.remove, true),
        ],
        1 => vec![(tr("Slope deviation").to_string(), &t.slope_delta, false)],
        _ => vec![
            (tr("Sag").to_string(), &t.sag, false),
            (tr("Sphere").to_string(), &t.bfs_sag, true),
        ],
    };
    let yl = if q == 1 {
        String::new()
    } else {
        "[mm]".to_string()
    };
    let h = row_height(ui, 1, 200.0);
    let plot = Plot::new(("sag-table", id, q))
        .height(h)
        .x_axis_label("y [mm]")
        .y_axis_label(yl);
    plot_tools::show(ui, plot, "", |p, reg| {
        for (i, (name, v, dashed)) in lines.into_iter().enumerate() {
            let col = theme::series(i);
            let segs = segments(&t.y, v);
            let pts: Vec<[f64; 2]> = segs.iter().flatten().copied().collect();
            reg.push(Series::new(name.clone(), col, &pts));
            draw(p, segs, col, dashed, &name);
        }
    });
    true
}

/// 面の形の図（[`crate::figures::show`] から）
pub(crate) fn show(ui: &mut Ui, id: u64, gen: u64, cmd: &str, out: Out<'_>) -> bool {
    match cmd {
        "surface-map" => out
            .get::<SurfaceMapOut>(ui, (id, cmd, "now"), gen)
            .is_some_and(|m| surface_map(ui, id, &m)),
        "surface-section" => out
            .get::<SurfaceSectionOut>(ui, (id, cmd, "now"), gen)
            .is_some_and(|s| surface_section(ui, id, &s)),
        "sag-table" => out
            .get::<SagTableOut>(ui, (id, cmd, "now"), gen)
            .is_some_and(|t| sag_table(ui, id, &t)),
        _ => false,
    }
}
