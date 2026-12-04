//! 図の記述（[`lensbench_analysis::figure`]）を egui で描く。折れ線の図の解析（MTF の系統・包囲エネルギー・収差図など）は
//! 解析が作った記述をここで描くだけ（レポート・CLI の `--plot` の SVG と同じ記述）。
//!
//! 操作は [`crate::plot_tools`]（拡大・移動・カーソルの値）。前の結果（系を変える前）は薄い点線で重ねる。

use egui::{Color32, RichText, Sense, Ui};
use egui_plot::{HLine, Legend, Line, LineStyle, Plot, PlotPoints, VLine};
use lensbench_analysis::figure::{Cursor, Figure, FigureCx, Key, Panel, Stroke, Tone};
use lensbench_analysis::Typed;

use crate::figures::{weak, Out};
use crate::i18n::tr;
use crate::theme;

/// 結果の画面が置く、図の記述に渡す系の情報（[`FigureCx`]、ui の一時データの鍵）
pub(crate) const FIGURE_CX: &str = "lensbench-figure-cx";

/// 解析 cmd が図の記述を作るか（登録簿の解析。拡張の解析も）
pub(crate) fn has_figure(cmd: &str) -> bool {
    lensbench_engine::analyses()
        .get(cmd)
        .is_some_and(|d| d.has_figure())
}

/// 結果の図の記述（今の言語に訳したもの）。結果の世代 gen と言語ごとに 1 度だけ作る
fn figure_of(
    ui: &Ui,
    key: (u64, &str, &str),
    gen: u64,
    cmd: &str,
    out: Out<'_>,
) -> Option<std::sync::Arc<Figure>> {
    let ja = lensbench_core::i18n::is_ja();
    let fx: FigureCx = ui
        .data(|d| d.get_temp(egui::Id::unique(FIGURE_CX)))
        .unwrap_or_default();
    let m = crate::figures::memo(ui, ("figure", key, ja), gen, || {
        let def = lensbench_engine::analyses().get(cmd).cloned()?;
        let f = match out.t {
            Some(t) => def.figure(t, &fx),
            None => def.figure(&Typed::json(def.meta().name, out.v.clone()), &fx),
        }?;
        Some(std::sync::Arc::new(
            f.localized(&|k| lensbench_core::i18n::tr(k)),
        ))
    });
    (*m).clone()
}

/// 図を描く。図の記述を作れない結果なら false（呼び手は表で見せる）。view は選んだ見方、show_prev は前の結果を重ねるか
#[allow(clippy::too_many_arguments)]
pub(crate) fn show(
    ui: &mut Ui,
    id: u64,
    gen: u64,
    cmd: &str,
    out: Out<'_>,
    prev: Option<Out<'_>>,
    view: &mut usize,
    show_prev: &mut bool,
) -> bool {
    let Some(f) = figure_of(ui, (id, cmd, "now"), gen, cmd, out) else {
        return false;
    };
    if !f.has_lines() {
        return false;
    }
    let before = prev.and_then(|p| figure_of(ui, (id, cmd, "prev"), gen, cmd, p));
    for n in &f.notes {
        ui.label(weak(ui, n.english()));
    }
    if f.views.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            for (i, v) in f.views.iter().enumerate() {
                ui.selectable_value(view, i, v.label.english());
            }
        });
    }
    if *view >= f.views.len() {
        *view = 0;
    }
    let Some(v) = f.views.get(*view) else {
        return false;
    };
    for n in &v.notes {
        ui.label(weak(ui, n.english()));
    }
    // 前の結果は同じ見方・同じ位置のグラフに重ねる（見方の数が違えば重ねない）
    let pv = before
        .as_ref()
        .filter(|b| b.views.len() == f.views.len())
        .and_then(|b| b.views.get(*view));
    let cols = v.columns.max(1);
    let rows = v.panels.len().div_ceil(cols).max(1);
    // 凡例と前の結果の行の分を引いてから、残りを段に分ける（引かないと凡例がパネルの下に押し出されて見えない）
    let line = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    let extra = line * (f32::from(!v.key.is_empty()) + f32::from(before.is_some()))
        + line * rows as f32 * f32::from(v.panels.iter().any(|p| p.title.is_some()));
    let h = {
        let h = (ui.available_height() - extra) / rows as f32 - ui.spacing().item_spacing.y;
        if h.is_finite() {
            h.max(if rows > 1 { 150.0 } else { 200.0 })
        } else {
            300.0
        }
    };
    let waves = &f.wavelengths;
    for (r, row) in v.panels.chunks(cols).enumerate() {
        let draw_one = |ui: &mut Ui, k: usize, p: &Panel| {
            if let Some(t) = &p.title {
                ui.label(t.english());
            }
            let i = r * cols + k;
            let old = if *show_prev {
                pv.and_then(|v| v.panels.get(i))
            } else {
                None
            };
            panel(ui, (id, cmd, *view, i), p, old, waves, h, v.key.is_empty());
        };
        if cols == 1 {
            draw_one(ui, 0, &row[0]);
        } else {
            ui.columns(cols, |cs| {
                for (k, (ui, p)) in cs.iter_mut().zip(row).enumerate() {
                    draw_one(ui, k, p);
                }
            });
        }
    }
    if !v.key.is_empty() {
        key_row(ui, &v.key, waves);
    }
    if before.is_some() {
        ui.horizontal(|ui| {
            sample(ui, theme::weak_text(ui.visuals()), Stroke::Dotted);
            ui.checkbox(
                show_prev,
                RichText::new(tr("Previous result (before the system change)")).small(),
            );
        });
    }
    true
}

/// 色の意味の色（参照の線は ref_col）
fn tone_color(t: Tone, waves: &[f64], ref_col: Color32) -> Color32 {
    match t {
        Tone::Field(n) => theme::series(n.saturating_sub(1)),
        Tone::Wave(n) => match n.checked_sub(1).and_then(|i| waves.get(i)) {
            Some(&u) => theme::wave_color(u),
            None => theme::series(n.saturating_sub(1)),
        },
        Tone::Index(i) => theme::series(i),
        Tone::Ref => ref_col,
    }
}

fn line_style(s: Stroke) -> LineStyle {
    match s {
        Stroke::Solid => LineStyle::Solid,
        Stroke::Dashed => LineStyle::Dashed { length: 6.0 },
        Stroke::Dotted => LineStyle::Dotted { spacing: 4.0 },
    }
}

/// グラフ 1 枚。old は前の結果の同じグラフ（薄い点線、今の結果の横軸の範囲で切る）
#[allow(clippy::too_many_arguments)]
fn panel(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    p: &Panel,
    old: Option<&Panel>,
    waves: &[f64],
    h: f32,
    legend: bool,
) {
    let mut plot = Plot::new(("figure", salt))
        .height(h)
        .x_axis_label(p.x.label.english())
        .y_axis_label(p.y.label.english());
    for &x in p.x.include.iter().chain(p.x.range.iter().flatten()) {
        plot = plot.include_x(x);
    }
    for &y in p.y.include.iter().chain(p.y.range.iter().flatten()) {
        plot = plot.include_y(y);
    }
    if legend && p.legend {
        plot = plot.legend(Legend::default());
    }
    let xmax = p
        .series
        .iter()
        .flat_map(|s| s.points.iter().map(|q| q[0]))
        .filter(|x| x.is_finite())
        .fold(f64::NEG_INFINITY, f64::max);
    let ref_col = theme::weak_text(ui.visuals());
    let colors: Vec<Color32> = p
        .series
        .iter()
        .map(|s| tone_color(s.tone, waves, ref_col))
        .collect();
    let body = |pu: &mut egui_plot::PlotUi, reg: &mut Vec<crate::plot_tools::Series>| {
        for r in &p.rules {
            let c = tone_color(r.tone, waves, ref_col);
            let st = line_style(r.stroke);
            if r.vertical {
                pu.vline(VLine::new("", r.at).color(c).style(st).width(0.6_f32));
            } else {
                pu.hline(HLine::new("", r.at).color(c).style(st).width(1.0_f32));
            }
        }
        if let Some(o) = old {
            for s in &o.series {
                let c = tone_color(s.tone, waves, ref_col).gamma_multiply(0.35);
                for seg in s.segments() {
                    let seg: Vec<[f64; 2]> = match p.cursor {
                        Cursor::X => seg
                            .into_iter()
                            .filter(|q| q[0] <= xmax * (1.0 + 1e-9))
                            .collect(),
                        Cursor::Y => seg,
                    };
                    pu.line(
                        Line::new("", PlotPoints::from(seg))
                            .color(c)
                            .style(LineStyle::Dotted { spacing: 4.0 })
                            .width(1.0_f32),
                    );
                }
            }
        }
        for (s, &c) in p.series.iter().zip(&colors) {
            let segs = s.segments();
            if segs.is_empty() {
                continue;
            }
            let name = if s.legend {
                s.name.english()
            } else {
                String::new()
            };
            if s.legend {
                let all: Vec<[f64; 2]> = segs.iter().flatten().copied().collect();
                reg.push(crate::plot_tools::Series::new(name.clone(), c, &all));
            }
            // 同じ名前の線は凡例で 1 つにまとまり、凡例で隠すと全部が隠れる
            for seg in segs {
                pu.line(
                    Line::new(name.clone(), PlotPoints::from(seg))
                        .color(c)
                        .style(line_style(s.stroke))
                        .width(1.6_f32),
                );
            }
        }
    };
    match p.cursor {
        Cursor::X => crate::plot_tools::show(ui, plot, &p.x.unit, body),
        Cursor::Y => crate::plot_tools::show_by_y(ui, plot, &p.y.unit, body),
    }
}

/// 線の見本
fn sample(ui: &mut Ui, color: Color32, s: Stroke) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(22.0, 10.0), Sense::hover());
    let y = r.center().y;
    let st = egui::Stroke::new(1.6_f32, color);
    let p = ui.painter();
    match s {
        Stroke::Solid => {
            p.line_segment([egui::pos2(r.left(), y), egui::pos2(r.right(), y)], st);
        }
        _ => {
            let (on, off) = if s == Stroke::Dotted {
                (1.5, 3.0)
            } else {
                (5.0, 3.0)
            };
            let mut x = r.left();
            while x < r.right() {
                let x2 = (x + on).min(r.right());
                p.line_segment([egui::pos2(x, y), egui::pos2(x2, y)], st);
                x += on + off;
            }
        }
    }
}

/// 図の外（下）の凡例: 線の見本と色の四角
fn key_row(ui: &mut Ui, key: &[Key], waves: &[f64]) {
    let weak_col = theme::weak_text(ui.visuals());
    ui.horizontal_wrapped(|ui| {
        for k in key {
            let c = k
                .tone
                .map(|t| tone_color(t, waves, weak_col))
                .unwrap_or(weak_col);
            match k.stroke {
                Some(s) => sample(ui, c, s),
                None => {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
                    ui.painter().rect_filled(r, 2.0, c);
                }
            }
            let t = RichText::new(k.label.english()).small();
            ui.label(if k.tone.is_none() {
                t.color(weak_col)
            } else {
                t
            });
        }
    });
}
