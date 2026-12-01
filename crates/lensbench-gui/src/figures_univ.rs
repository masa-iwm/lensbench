//! Universal Plot の図（universal-plot）: 1-D は折れ線と今の値の印、2-D は色の図

use egui::Ui;
use egui_plot::{Plot, Points};
use lensbench_engine::defs::UniversalPlotOut;

use crate::figures::{fig_height, heatmap_aspect, weak, Cmap, Grid, Out};
use crate::figures_aber::{draw, row_height, segments, warn_text};
use crate::i18n::{tr, trf};
use crate::plot_tools::{self, Series};
use crate::plots::fmt_sig;
use crate::theme;

/// 図を描く解析
pub(crate) const CMDS: &[&str] = &["universal-plot"];

/// 描いた量の名前（演算子の行ならその行、JSON の項なら種類と量）
pub(crate) fn term_label(o: &UniversalPlotOut) -> String {
    if !o.operand.is_empty() {
        return o.operand.clone();
    }
    let t = &o.term;
    let ty = t["type"].as_str().unwrap_or("term");
    match t["q"].as_str() {
        Some(q) => format!("{ty} {q}"),
        None => ty.to_string(),
    }
}

/// 今の値などの 1 行と注意
fn caption(ui: &mut Ui, o: &UniversalPlotOut) {
    let mut s = term_label(o);
    if let Some(v) = o.now {
        s = format!("{s} · {}", trf("current value {}", &[&fmt_sig(v, 6)]));
    }
    if let (Some(a), Some(b)) = (o.min, o.max) {
        s = format!(
            "{s} · {}",
            trf("min {} · max {}", &[&fmt_sig(a, 6), &fmt_sig(b, 6)])
        );
    }
    ui.label(weak(ui, s));
    if !o.warnings.is_empty() {
        ui.label(weak(ui, warn_text(&o.warnings)));
    }
}

fn one_d(ui: &mut Ui, id: u64, o: &UniversalPlotOut) -> bool {
    let Some(row) = o.values.first() else {
        return false;
    };
    let name = term_label(o);
    let ys: Vec<f64> = row.iter().map(|v| v.unwrap_or(f64::NAN)).collect();
    let h = row_height(ui, 1, 200.0);
    let plot = Plot::new(("universal-plot", id))
        .height(h)
        .x_axis_label(o.x.clone())
        .y_axis_label(name.clone());
    plot_tools::show(ui, plot, "", |p, reg| {
        let col = theme::series(0);
        let segs = segments(&o.x_values, &ys);
        let pts: Vec<[f64; 2]> = segs.iter().flatten().copied().collect();
        reg.push(Series::new(name.clone(), col, &pts));
        draw(p, segs, col, false, &name);
        // 今の系の点
        if let (Some(x), Some(v)) = (o.x_now, o.now) {
            p.points(
                Points::new(tr("Current"), vec![[x, v]])
                    .color(theme::series(1))
                    .radius(4.0),
            );
        }
    });
    true
}

fn two_d(ui: &mut Ui, id: u64, o: &UniversalPlotOut) -> bool {
    let (nx, ny) = (o.x_values.len(), o.y_values.len());
    if nx < 2 || ny < 2 || o.values.len() != ny {
        return false;
    }
    // 行 0 が縦軸の大きい側の格子に（縦軸の値が減る向きに振ったときもそのまま）
    let up = o.y_values[ny - 1] >= o.y_values[0];
    let mut v = Vec::with_capacity(nx * ny);
    let rows: Box<dyn Iterator<Item = &Vec<Option<f64>>>> = if up {
        Box::new(o.values.iter().rev())
    } else {
        Box::new(o.values.iter())
    };
    for r in rows {
        v.extend((0..nx).map(|i| r.get(i).copied().flatten().unwrap_or(f64::NAN)));
    }
    let (xa, xb) = (o.x_values[0], o.x_values[nx - 1]);
    let dx = (xb - xa) / (nx - 1) as f64;
    let (ya, yb) = (o.y_values[0], o.y_values[ny - 1]);
    let dy = (yb - ya) / (ny - 1) as f64;
    // 左右・上下が逆向きの刻みでも画素の端は小さい側から
    let ext = |a: f64, b: f64, d: f64| {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        (lo - d.abs() / 2.0, hi + d.abs() / 2.0)
    };
    let (x0, x1) = ext(xa, xb, dx);
    let (y0, y1) = ext(ya, yb, dy);
    let mut g = Grid {
        w: nx,
        h: ny,
        v,
        extent: [x0, x1, y0, y1],
    };
    if xb < xa {
        // 横軸が減る向き: 各行を左右に返して小さい値を左に
        for r in g.v.chunks_mut(nx) {
            r.reverse();
        }
    }
    let (lo, hi) = g.range().unwrap_or((0.0, 1.0));
    let (lo, hi) = if hi > lo {
        (lo, hi)
    } else {
        (lo - 0.5, hi + 0.5)
    };
    let name = term_label(o);
    let h = fig_height(ui, 8.0);
    heatmap_aspect(
        ui,
        ("universal-plot", id),
        &g,
        Cmap::Viridis,
        lo,
        hi,
        (&o.x, &o.y, &name),
        h,
        false,
    );
    true
}

/// Universal Plot の図（[`crate::figures::show`] から）
pub(crate) fn show(ui: &mut Ui, id: u64, gen: u64, out: Out<'_>) -> bool {
    let Some(o) = out.get::<UniversalPlotOut>(ui, (id, "universal-plot", "now"), gen) else {
        return false;
    };
    caption(ui, &o);
    if o.y.is_empty() {
        one_d(ui, id, &o)
    } else {
        two_d(ui, id, &o)
    }
}
