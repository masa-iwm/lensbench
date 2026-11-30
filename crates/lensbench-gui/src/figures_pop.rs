//! POP の図（pop・pop-beam）: 照度の格子と断面、ビームの評価の要約

use egui::Ui;
use egui_plot::{Legend, Line, LineStyle, Plot};
use serde_json::Value;

use crate::figures::{f64s, heatmap, memo, weak, Cmap, Grid};
use crate::i18n::{tr, trf};
use crate::plots::fmt_sig;
use crate::theme;

/// 簡易 POP の出力の照度の格子（`grid_irradiance`、番号 j·nx + i、j は +y の向き）。上の行から並べ直す
pub(crate) fn pop_grid(v: &Value) -> Option<Grid> {
    let xs = f64s(&v["x"]);
    let ys = f64s(&v["y"]);
    let g = f64s(&v["grid_irradiance"]);
    let (nx, ny) = (xs.len(), ys.len());
    if nx < 2 || ny < 2 || g.len() != nx * ny {
        return None;
    }
    let mut out = Vec::with_capacity(nx * ny);
    for j in (0..ny).rev() {
        out.extend_from_slice(&g[j * nx..(j + 1) * nx]);
    }
    let dx = (xs[nx - 1] - xs[0]) / (nx - 1) as f64;
    let dy = (ys[ny - 1] - ys[0]) / (ny - 1) as f64;
    Some(Grid {
        w: nx,
        h: ny,
        v: out,
        extent: [
            xs[0] - dx / 2.0,
            xs[nx - 1] + dx / 2.0,
            ys[0] - dy / 2.0,
            ys[ny - 1] + dy / 2.0,
        ],
    })
}

/// 簡易 POP: 出力の照度の図と、中心を通る x・y の断面
pub(crate) fn pop(ui: &mut Ui, id: u64, gen: u64, v: &Value) -> bool {
    let xs = f64s(&v["x"]);
    let ys = f64s(&v["y"]);
    let ix = f64s(&v["irradiance_x"]);
    let iy = f64s(&v["irradiance_y"]);
    if xs.len() != ix.len() || ys.len() != iy.len() || xs.is_empty() {
        return false;
    }
    let n = |x: &Value| fmt_sig(x.as_f64().unwrap_or(f64::NAN), 4);
    let o = &v["output"];
    ui.label(weak(
        ui,
        trf(
            "After surface {}: {} mm · {} · power {} · RMS width {} mm",
            &[
                &v["surface"],
                &n(&v["distance"]),
                &v["method"].as_str().unwrap_or_default(),
                &n(&o["power"]),
                &o["rms_width"]
                    .as_array()
                    .map(|a| a.iter().map(n).collect::<Vec<_>>().join(" × "))
                    .unwrap_or_else(|| n(&o["rms_width"])),
            ],
        ),
    ));
    if o["m2"].is_array() {
        let p2 = |k: &str| {
            let a = &o[k];
            format!("{} × {}", n(&a[0]), n(&a[1]))
        };
        ui.label(weak(
            ui,
            trf(
                "D4σ {} mm · M² {} · waist {} mm at {} mm · 86% encircled radius {} mm",
                &[
                    &p2("d4s"),
                    &p2("m2"),
                    &p2("waist"),
                    &p2("waist_z"),
                    &n(&v["encircled"]["r86"]),
                ],
            ),
        ));
    }
    let h = (ui.available_height() * 0.55).clamp(160.0, 520.0);
    if let Some(g) = &*memo(ui, ("pop-grid", id), gen, || pop_grid(v)) {
        let (lo, hi) = g.range().unwrap_or((0.0, 1.0));
        heatmap(
            ui,
            ("pop", id),
            g,
            Cmap::Viridis,
            lo.min(0.0),
            hi,
            ("x [mm]", "y [mm]", tr("Irradiance")),
            h,
        );
    }
    let plot = Plot::new(("pop-cut", id))
        .legend(Legend::default())
        .include_y(0.0)
        .x_axis_label(tr("Position [mm]"))
        .y_axis_label(tr("Irradiance [W/mm²]"));
    crate::plot_tools::show(ui, plot, "mm", |p, reg| {
        let pts = |a: &[f64], b: &[f64]| -> Vec<[f64; 2]> {
            a.iter().zip(b).map(|(x, y)| [*x, *y]).collect()
        };
        reg.push(crate::plot_tools::Series::new(
            tr("x section"),
            theme::series(0),
            &pts(&xs, &ix),
        ));
        reg.push(crate::plot_tools::Series::new(
            tr("y section"),
            theme::series(1),
            &pts(&ys, &iy),
        ));
        p.line(Line::new(tr("x section"), pts(&xs, &ix)).color(theme::series(0)));
        p.line(
            Line::new(tr("y section"), pts(&ys, &iy))
                .color(theme::series(1))
                .style(LineStyle::Dashed { length: 6.0 }),
        );
    });
    true
}
