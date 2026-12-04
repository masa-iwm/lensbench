//! 収差図の図: 横収差・OPD の扇、像面湾曲と歪曲、縦収差、倍率色収差、色の焦点ずれ、グリッド歪曲、ザイデル係数。
//! フットプリント・相対照度・けられの図と、近軸ガウスビームの輪郭、Zernike 係数と視野も。
//!
//! グラフはどれも [`crate::plot_tools::show`] を通す（解析グラフの操作をそろえる）。色は波長の色（[`theme::wave_color`]、
//! 波長は結果の画面が [`WAVES_UM`] に置く）。

use egui::{Color32, Ui};
use egui_plot::{Bar, BarChart, Legend, Line, LineStyle, Plot, PlotPoints};
use egui_plot::{MarkerShape, PlotBounds, PlotPoint, Points, Text};
use lensbench_analysis::defs::{FootprintOut, GridOut, SeidelOut, SeidelRow};

use crate::figures::{weak, Out};
use crate::i18n::{tr, trf};
use crate::plot_tools::{self};
use crate::plots::fmt_sig;
use crate::theme;

/// 結果の画面が置く、系の波長 [µm] の並び（ui の一時データの鍵）
pub(crate) const WAVES_UM: &str = "lensbench-waves-um";

/// 収差図の解析
pub(crate) const CMDS: &[&str] = &["grid-distortion", "seidel", "footprint"];

/// 収差図を描く。cmd が収差図でなければ None、描けない結果なら Some(false)
pub(crate) fn show(ui: &mut Ui, id: u64, gen: u64, cmd: &str, out: Out<'_>) -> Option<bool> {
    macro_rules! get {
        ($t:ty) => {
            out.get::<$t>(ui, (id, cmd, "now"), gen)
        };
    }
    Some(match cmd {
        "grid-distortion" => get!(GridOut).is_some_and(|v| grid(ui, id, &v)),
        "seidel" => get!(SeidelOut).is_some_and(|v| seidel(ui, id, &v)),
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

// ------------------------------------------------------------------------------- ザイデル係数

/// ザイデル係数の棒（面ごとに SPHA・COMA・ASTI・FCUR・DIST・CLA・CTR、最後の組が和）
fn seidel(ui: &mut Ui, id: u64, v: &SeidelOut) -> bool {
    const NAMES: [&str; 7] = ["SPHA", "COMA", "ASTI", "FCUR", "DIST", "CLA", "CTR"];
    let vals = |r: &SeidelRow| [r.spha, r.coma, r.asti, r.fcur, r.dist, r.cla, r.ctr];
    let rows: Vec<&SeidelRow> = v.surfaces.iter().chain(std::iter::once(&v.sum)).collect();
    let n = rows.len();
    let wbar = 0.8 / NAMES.len() as f64;
    let s = &v.sum;
    ui.label(weak(
        ui,
        trf(
            "Sum: SPHA {} · COMA {} · ASTI {} · FCUR {} · DIST {} · CLA {} · CTR {} [{}]",
            &[
                &fmt_sig(s.spha, 4),
                &fmt_sig(s.coma, 4),
                &fmt_sig(s.asti, 4),
                &fmt_sig(s.fcur, 4),
                &fmt_sig(s.dist, 4),
                &fmt_sig(s.cla, 4),
                &fmt_sig(s.ctr, 4),
                &v.unit,
            ],
        ),
    ));
    // 選んだ棒の札（x、半分の幅、値、文字）。egui_plot の札は棒の上端の右に付くので、上端が図の外（高い棒・
    // 拡大した時）や右端の棒でははみ出る。自前で図の中に描く
    let mut hits: Vec<(f64, f64, f64, String)> = Vec::new();
    let charts: Vec<BarChart> = NAMES
        .iter()
        .enumerate()
        .map(|(k, name)| {
            let off = (k as f64 - (NAMES.len() as f64 - 1.0) / 2.0) * wbar;
            let bars: Vec<Bar> = rows
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    let label = if i + 1 == n {
                        tr("Sum").to_string()
                    } else {
                        trf("Surface {}", &[&r.surf])
                    };
                    let (x, y) = ((i + 1) as f64 + off, vals(r)[k]);
                    let text = format!("{label} {name}  {}", fmt_sig(y, 4));
                    hits.push((x, wbar / 2.0, y, text));
                    Bar::new(x, y)
                        .width(wbar * 0.95)
                        .name(format!("{label} {name}"))
                })
                .collect();
            BarChart::new(*name, bars)
                .color(theme::series(k))
                .element_formatter(Box::new(|_, _| String::new()))
        })
        .collect();
    // 凡例はグラフの外（中に置くと右の面・和の棒に重なる）
    ui.horizontal_wrapped(|ui| {
        for (k, name) in NAMES.iter().enumerate() {
            ui.label(
                egui::RichText::new(format!("■ {name}"))
                    .small()
                    .color(theme::series(k)),
            );
        }
    });
    let h = row_height(ui, 1, 220.0);
    let surfs: Vec<String> = v.surfaces.iter().map(|r| r.surf.to_string()).collect();
    let sum = tr("Sum").to_string();
    let all: Vec<f64> = rows
        .iter()
        .flat_map(|r| vals(r))
        .filter(|x| x.is_finite())
        .collect();
    let (lo, hi) = all
        .iter()
        .fold((0.0_f64, 0.0_f64), |(a, b), &x| (a.min(x), b.max(x)));
    let pad = (hi - lo).max(1e-12) * 0.12;
    let plot = Plot::new(("seidel", id))
        .height(h)
        .include_y(hi + pad)
        .include_y(lo - pad)
        .x_axis_formatter(move |m, _| {
            let i = m.value.round();
            if (m.value - i).abs() > 1e-6 || i < 1.0 {
                return String::new();
            }
            let i = i as usize;
            if i <= surfs.len() {
                surfs[i - 1].clone()
            } else if i == surfs.len() + 1 {
                sum.clone()
            } else {
                String::new()
            }
        })
        .x_axis_label(tr("Surface"))
        .y_axis_label(trf("Seidel sum [{}]", &[&v.unit]));
    let color = ui.visuals().text_color();
    plot_tools::show(ui, plot, "", |p, _| {
        for c in charts {
            p.bar_chart(c);
        }
        let at = p.pointer_coordinate().filter(|_| p.response().hovered());
        let hit = at.and_then(|m| hits.iter().find(|h| (m.x - h.0).abs() <= h.1));
        if let Some((x, _, y, text)) = hit {
            let (pos, anchor) = bar_label_at(*x, *y, &p.plot_bounds());
            p.text(Text::new("", pos, egui::RichText::new(text).color(color)).anchor(anchor));
        }
    });
    true
}

/// 棒 (x, 値 y) の札の位置と向き。図の範囲 b の中に収める: 上向きの棒は上端の上（図の上端に近ければ
/// 下）、下向きは逆。左半分の棒は右へ、右半分は左へ伸ばす。端から少し内側に置く（自動の範囲を広げない）
fn bar_label_at(x: f64, y: f64, b: &PlotBounds) -> (PlotPoint, egui::Align2) {
    use egui::Align2;
    let ([x0, y0], [x1, y1]) = (b.min(), b.max());
    let (rx, ry) = ((x1 - x0) * 0.08, (y1 - y0) * 0.08);
    let yc = y.clamp(y0 + ry, (y1 - ry).max(y0 + ry));
    let above = if y >= 0.0 {
        y <= y1 - 2.0 * ry
    } else {
        y < y0 + 2.0 * ry
    };
    let right = x < (x0 + x1) / 2.0;
    let xc = x.clamp(x0 + rx, (x1 - rx).max(x0 + rx));
    let anchor = match (above, right) {
        (true, true) => Align2::LEFT_BOTTOM,
        (true, false) => Align2::RIGHT_BOTTOM,
        (false, true) => Align2::LEFT_TOP,
        (false, false) => Align2::RIGHT_TOP,
    };
    (PlotPoint::new(xc, yc), anchor)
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
    /// 棒の札は図の中: 上端が図の上より高い棒は上端の内側で下向きに、右半分の棒は左へ伸ばす
    #[test]
    fn bar_label_stays_inside() {
        use egui::Align2;
        let b = super::PlotBounds::from_min_max([2.0, 0.0], [5.5, 0.4]);
        let (p, a) = super::bar_label_at(3.1, 0.9, &b);
        assert!(p.y < 0.4 && p.y > 0.0, "{p:?}");
        assert_eq!(a, Align2::LEFT_TOP);
        let (p, a) = super::bar_label_at(5.4, 0.05, &b);
        assert!(p.x < 5.5, "{p:?}");
        assert_eq!(a, Align2::RIGHT_BOTTOM);
        let (p, a) = super::bar_label_at(2.5, -0.3, &b);
        assert!(p.y >= 0.0, "{p:?}");
        assert_eq!(a, Align2::LEFT_BOTTOM);
        // 図の外の右の棒も内側へ
        let (p, _) = super::bar_label_at(9.0, 0.1, &b);
        assert!(p.x < 5.5);
    }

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
