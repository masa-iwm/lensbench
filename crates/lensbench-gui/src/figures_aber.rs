//! 図の記述にまだ移していない収差の図: グリッド歪曲とフットプリント。
//!
//! グラフはどれも [`crate::plot_tools::show`] を通す（解析グラフの操作をそろえる）。色は波長の色（[`theme::wave_color`]、
//! 波長は結果の画面が [`WAVES_UM`] に置く）。

use egui::{Color32, Ui};
use egui_plot::{Legend, Line, LineStyle, MarkerShape, Plot, PlotPoints, Points};
use lensbench_analysis::defs::{FootprintOut, GridOut};

use crate::figures::{weak, Out};
use crate::i18n::{tr, trf};
use crate::plot_tools::{self};
use crate::plots::fmt_sig;
use crate::theme;

/// 結果の画面が置く、系の波長 [µm] の並び（ui の一時データの鍵）
pub(crate) const WAVES_UM: &str = "lensbench-waves-um";

/// 収差図の解析
pub(crate) const CMDS: &[&str] = &["grid-distortion", "footprint"];

/// 収差図を描く。cmd が収差図でなければ None、描けない結果なら Some(false)
pub(crate) fn show(ui: &mut Ui, id: u64, gen: u64, cmd: &str, out: Out<'_>) -> Option<bool> {
    macro_rules! get {
        ($t:ty) => {
            out.get::<$t>(ui, (id, cmd, "now"), gen)
        };
    }
    Some(match cmd {
        "grid-distortion" => get!(GridOut).is_some_and(|v| grid(ui, id, &v)),
        "footprint" => get!(FootprintOut).is_some_and(|v| footprint(ui, id, &v)),
        _ => return None,
    })
}

/// 波長の色と名前（結果の画面が置いた系の波長から）
struct Waves(Vec<f64>);

impl Waves {
    fn of(ui: &Ui) -> Waves {
        Waves(
            ui.data(|d| d.get_temp(egui::Id::unique(WAVES_UM)))
                .unwrap_or_default(),
        )
    }
    /// 波長 w（1 始まり）の色と名前
    fn style(&self, w: usize) -> (Color32, String) {
        match w.checked_sub(1).and_then(|i| self.0.get(i)) {
            Some(&u) => (theme::wave_color(u), format!("{} µm", fmt_sig(u, 4))),
            None => (
                theme::series(w.saturating_sub(1)),
                trf("Wavelength {}", &[&w]),
            ),
        }
    }
}

/// 有限な点だけの折れ線（NaN で線を切る）
pub(crate) fn segments(x: &[f64], y: &[f64]) -> Vec<Vec<[f64; 2]>> {
    let mut out = vec![Vec::new()];
    for (&a, &b) in x.iter().zip(y) {
        if a.is_finite() && b.is_finite() {
            out.last_mut().expect("not empty").push([a, b]);
        } else if !out.last().expect("not empty").is_empty() {
            out.push(Vec::new());
        }
    }
    out.retain(|s| !s.is_empty());
    out
}

/// 折れ線を描く（NaN で切れた線は同じ名前の続き）
pub(crate) fn draw(
    p: &mut egui_plot::PlotUi,
    pts: Vec<Vec<[f64; 2]>>,
    col: Color32,
    dashed: bool,
    name: &str,
) {
    // 同じ名前の線は凡例で 1 つにまとまり、凡例で隠すと全部が隠れる
    for s in pts {
        let l = Line::new(name, PlotPoints::from(s))
            .color(col)
            .width(1.6_f32)
            .style(if dashed {
                LineStyle::Dashed { length: 6.0 }
            } else {
                LineStyle::Solid
            });
        p.line(l);
    }
}

/// 図の高さ（パネルの残りを rows 段に分ける。最低 min）
pub(crate) fn row_height(ui: &Ui, rows: usize, min: f32) -> f32 {
    let bar = ui.spacing().interact_size.y * 2.0 + ui.spacing().item_spacing.y * 2.0;
    let h = (ui.available_height() / rows.max(1) as f32) - bar;
    if h.is_finite() {
        h.max(min)
    } else {
        300.0
    }
}

// ------------------------------------------------------------------------------- グリッド歪曲

/// グリッド歪曲: 理想の格子（薄い線）と実際の主光線の点を結んだ格子
fn grid(ui: &mut Ui, id: u64, v: &GridOut) -> bool {
    let n = v.grid;
    if n < 2 || v.points.len() != n * n {
        return false;
    }
    ui.label(weak(
        ui,
        trf(
            "Maximum distortion {} % at field ({}, {})",
            &[
                &fmt_sig(v.max_distortion, 4),
                &fmt_sig(v.max_at[0], 3),
                &fmt_sig(v.max_at[1], 3),
            ],
        ),
    ));
    if !v.warnings.is_empty() {
        ui.label(weak(ui, warn_text(&v.warnings)));
    }
    let h = row_height(ui, 1, 240.0);
    let (col, _) = Waves::of(ui).style(v.wave);
    let ideal_col = theme::weak_text(ui.visuals());
    let at = |i: usize, j: usize| &v.points[j * n + i];
    let plot = Plot::new(("grid-distortion", id))
        .height(h)
        .data_aspect(1.0)
        .legend(Legend::default())
        .x_axis_label(format!("x [{}]", v.unit))
        .y_axis_label(format!("y [{}]", v.unit));
    plot_tools::show(ui, plot, "", |p, _| {
        for (pick, c, name) in [
            (0usize, ideal_col, tr("Ideal (paraxial)").to_string()),
            (1, col, tr("Real chief rays").to_string()),
        ] {
            let pt = |g: &lensbench_analysis::defs::GridPoint| {
                if pick == 0 {
                    g.ideal
                } else {
                    g.real
                }
            };
            for a in 0..n {
                for row in [true, false] {
                    let line: Vec<[f64; 2]> = (0..n)
                        .map(|b| pt(if row { at(b, a) } else { at(a, b) }))
                        .collect();
                    let l = Line::new(name.clone(), PlotPoints::from(line))
                        .color(c)
                        .width(if pick == 0 { 1.0_f32 } else { 1.4 });
                    p.line(l);
                }
            }
        }
    });
    true
}

// ------------------------------------------------------------------------------- フットプリント

/// フットプリント: 面の開口の輪郭（薄い線）と、視野ごとの色の光線の交点・瞳の縁
fn footprint(ui: &mut Ui, id: u64, v: &FootprintOut) -> bool {
    let fname = crate::plots::field_namer(ui);
    ui.label(weak(
        ui,
        trf(
            "Surface {} · semi-diameter {} {} · largest beam radius {} {} ({} % of the semi-diameter)",
            &[
                &v.surface,
                &fmt_sig(v.semi, 4),
                &v.unit,
                &fmt_sig(v.max_radius, 4),
                &v.unit,
                &fmt_sig(100.0 * v.fill, 3),
            ],
        ),
    ));
    let detail: Vec<String> = v
        .rows
        .iter()
        .map(|r| {
            trf(
                "{} · wavelength {}: radius {} · through {} % · clipped here {} %",
                &[
                    &fname(r.field),
                    &r.wave,
                    &fmt_sig(r.max_radius, 4),
                    &fmt_sig(100.0 * r.through, 3),
                    &fmt_sig(100.0 * r.clipped, 3),
                ],
            )
        })
        .collect();
    ui.label(weak(ui, tr("Per field (hover)")))
        .on_hover_text(detail.join("\n"));
    if !v.warnings.is_empty() {
        ui.label(weak(ui, warn_text(&v.warnings)));
    }
    let h = row_height(ui, 1, 240.0);
    let ap_col = theme::weak_text(ui.visuals());
    let plot = Plot::new(("footprint", id))
        .height(h)
        .data_aspect(1.0)
        .legend(Legend::default())
        .x_axis_label(format!("x [{}]", v.unit))
        .y_axis_label(format!("y [{}]", v.unit));
    plot_tools::show(ui, plot, "", |p, _| {
        for a in &v.aperture {
            let l = Line::new(tr("Aperture"), PlotPoints::from(a.clone()))
                .color(ap_col)
                .width(1.2_f32);
            p.line(l);
        }
        for r in &v.rows {
            let col = theme::series(r.field.saturating_sub(1));
            let pts = Points::new(fname(r.field), PlotPoints::from(r.points.clone()))
                .color(col.gamma_multiply(0.8))
                .radius(1.5_f32)
                .shape(MarkerShape::Circle);
            p.points(pts);
            let ex: Vec<f64> = r.edge.iter().map(|q| q[0].unwrap_or(f64::NAN)).collect();
            let ey: Vec<f64> = r.edge.iter().map(|q| q[1].unwrap_or(f64::NAN)).collect();
            for s in segments(&ex, &ey) {
                p.line(Line::new("", PlotPoints::from(s)).color(col).width(1.2_f32));
            }
        }
    });
    true
}

/// 解析の結果の注意（英語の文）を今の言語で 1 行ずつ
pub(crate) fn warn_text(w: &[String]) -> String {
    w.iter()
        .map(|w| lensbench_core::i18n::tr(w))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_split_at_nan() {
        let x = [0.0, 1.0, 2.0, 3.0, 4.0];
        let y = [1.0, f64::NAN, 2.0, 3.0, f64::NAN];
        assert_eq!(
            segments(&x, &y),
            vec![vec![[0.0, 1.0]], vec![[2.0, 2.0], [3.0, 3.0]]]
        );
    }
}
