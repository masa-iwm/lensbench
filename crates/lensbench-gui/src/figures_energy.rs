//! 包囲エネルギー（encircled）と線像・縁像（line-spread）の図。色は視野ごと（[`theme::series`]）

use egui::Ui;
use egui_plot::{Legend, Plot};
use lensbench_analysis::defs::{EncircledOut, LineSpreadOut};

use crate::figures::{weak, Out};
use crate::figures_aber::{draw, row_height, segments, warn_text};
use crate::i18n::{tr, trf};
use crate::plot_tools::{self, Series};
use crate::theme;

/// この図の解析
pub(crate) const CMDS: &[&str] = &["encircled", "line-spread"];

/// 図を描く。cmd がこの図でなければ None、描けない結果なら Some(false)
pub(crate) fn show(ui: &mut Ui, id: u64, gen: u64, cmd: &str, out: Out<'_>) -> Option<bool> {
    Some(match cmd {
        "encircled" => out
            .get::<EncircledOut>(ui, (id, cmd, "now"), gen)
            .is_some_and(|v| encircled(ui, id, &v)),
        "line-spread" => out
            .get::<LineSpreadOut>(ui, (id, cmd, "now"), gen)
            .is_some_and(|v| line_spread(ui, id, &v)),
        _ => return None,
    })
}

/// 横軸の倍率と単位: mm は µm で見せる（像の点の大きさ）
fn scale(unit: &str) -> (f64, String) {
    if unit == "mm" {
        (1e3, "µm".into())
    } else {
        (1.0, unit.to_string())
    }
}

/// 包囲エネルギー: 視野ごとの割合（と回折限界の破線）
fn encircled(ui: &mut Ui, id: u64, v: &EncircledOut) -> bool {
    if v.curves.is_empty() {
        return false;
    }
    if !v.warnings.is_empty() {
        ui.label(weak(ui, warn_text(&v.warnings)));
    }
    let (k, unit) = scale(&v.unit);
    let x_label = match v.shape {
        lensbench_analysis::defs::EnergyShapeSel::Circle => trf("Radius [{}]", &[&unit]),
        _ => trf("Half width [{}]", &[&unit]),
    };
    let h = row_height(ui, 1, 200.0);
    let plot = Plot::new(("encircled", id))
        .height(h)
        .include_y(0.0)
        .include_y(1.0)
        .include_x(0.0)
        .legend(Legend::default())
        .x_axis_label(x_label)
        .y_axis_label(tr("Fraction of enclosed energy"));
    plot_tools::show(ui, plot, &unit, |p, reg| {
        for c in &v.curves {
            let col = theme::series(c.field.saturating_sub(1));
            let x: Vec<f64> = c.size.iter().map(|r| r * k).collect();
            let segs = segments(&x, &c.fraction);
            let name = trf("Field {}", &[&c.field]);
            reg.push(Series::new(name.clone(), col, &segs.concat()));
            draw(p, segs, col, false, &name);
            if let Some(d) = &c.diff_limit {
                let segs = segments(&x, d);
                let name = trf("Diffraction limit (field {})", &[&c.field]);
                reg.push(Series::new(name.clone(), col, &segs.concat()));
                draw(p, segs, col, true, &name);
            }
        }
    });
    true
}

/// 線像・縁像: 上に線像（各視野の最大を 1）、下に縁像。x は実線、y は破線
fn line_spread(ui: &mut Ui, id: u64, v: &LineSpreadOut) -> bool {
    if v.rows.is_empty() {
        return false;
    }
    if !v.warnings.is_empty() {
        ui.label(weak(ui, warn_text(&v.warnings)));
    }
    let (k, unit) = scale(&v.unit);
    let h = row_height(ui, 2, 160.0);
    let rel = |l: &[f64]| -> Vec<f64> {
        let top = l
            .iter()
            .copied()
            .filter(|x| x.is_finite())
            .fold(0.0, f64::max);
        l.iter()
            .map(|x| if top > 0.0 { x / top } else { f64::NAN })
            .collect()
    };
    for (what, title) in [(0, tr("Line spread (relative)")), (1, tr("Edge spread"))] {
        let plot = Plot::new(("line-spread", id, what))
            .height(h)
            .include_y(0.0)
            .include_y(1.0)
            .legend(Legend::default())
            .x_axis_label(trf("Position [{}]", &[&unit]))
            .y_axis_label(title);
        plot_tools::show(ui, plot, &unit, |p, reg| {
            for r in &v.rows {
                let col = theme::series(r.field.saturating_sub(1));
                let x: Vec<f64> = r.position.iter().map(|u| u * k).collect();
                let (ax, ay) = if what == 0 {
                    (rel(&r.lsf_x), rel(&r.lsf_y))
                } else {
                    (r.esf_x.clone(), r.esf_y.clone())
                };
                for (y, dashed, axis) in [(ax, false, "x"), (ay, true, "y")] {
                    let segs = segments(&x, &y);
                    let name = trf("Field {} {}", &[&r.field, &axis]);
                    reg.push(Series::new(name.clone(), col, &segs.concat()));
                    draw(p, segs, col, dashed, &name);
                }
            }
        });
    }
    true
}
