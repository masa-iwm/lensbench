//! 実行の結果のカードの中身（[`lensbench_gui_model::run_out`]）を egui で描く

use crate::draw_egui as de;
use egui::{RichText, Ui};
use egui_plot::{GridInput, GridMark};
use lensbench_gui_base::i18n::tr;
use lensbench_gui_kit::{plot_tools, theme};
use lensbench_gui_model::run_out::{Cell, Grid, Look, Part, Plot};

/// 並びを上から描く。表の「使う」を押したらその行の番号
pub(crate) fn show(ui: &mut Ui, parts: &[Part]) -> Option<usize> {
    let mut pick = None;
    for p in parts {
        let hit = match p {
            Part::Line { text, look, tip } => {
                let r = ui.label(styled(ui, text, *look));
                if let Some(t) = tip {
                    r.on_hover_text(t);
                }
                None
            }
            Part::Grid(g) => grid(ui, g),
            Part::Plot(p) => {
                plot(ui, p);
                None
            }
            Part::Fold {
                id,
                title,
                strong,
                open,
                parts,
            } => {
                let mut t = RichText::new(title);
                if *strong {
                    t = t.strong();
                }
                egui::CollapsingHeader::new(t)
                    .id_salt(id)
                    .default_open(*open)
                    .show(ui, |ui| show(ui, parts))
                    .body_returned
                    .flatten()
            }
        };
        pick = hit.or(pick);
    }
    pick
}

fn styled(ui: &Ui, text: &str, look: Look) -> RichText {
    let v = ui.visuals();
    let t = RichText::new(text);
    match look {
        Look::Body => t,
        Look::Strong => t.strong(),
        Look::Weak => t.color(theme::weak_text(v)),
        Look::Small => t.small(),
        Look::Note => t.small().color(theme::weak_text(v)),
        Look::Warn => t.color(v.warn_fg_color),
        Look::SmallWarn => t.small().color(theme::warn(v)),
    }
}

fn grid(ui: &mut Ui, g: &Grid) -> Option<usize> {
    if !g.wide {
        return cells(ui, g);
    }
    egui::ScrollArea::horizontal()
        .id_salt((g.id, "h"))
        .show(ui, |ui| {
            let pick = cells(ui, g);
            lensbench_gui_kit::widgets::scroll_gap(ui);
            pick
        })
        .inner
}

fn cells(ui: &mut Ui, g: &Grid) -> Option<usize> {
    let mut pick = None;
    let mut e = egui::Grid::new(g.id).striped(true);
    if g.fill {
        e = e.num_columns(g.head.len());
    }
    let head = if g.strong { Look::Strong } else { Look::Note };
    e.show(ui, |ui| {
        for h in &g.head {
            ui.label(styled(ui, h, head));
        }
        ui.end_row();
        for (i, row) in g.rows.iter().enumerate() {
            for c in row {
                match c {
                    Cell::Text(t) => {
                        ui.label(t);
                    }
                    Cell::Num(t) => {
                        ui.monospace(t);
                    }
                    Cell::Look(t, l) => {
                        ui.label(styled(ui, t, *l));
                    }
                    Cell::Use(on) => {
                        if ui
                            .add_enabled(*on, egui::Button::new(tr("Use")).small())
                            .on_hover_text(tr("Put this set into the system"))
                            .clicked()
                        {
                            pick = Some(i);
                        }
                    }
                }
            }
            ui.end_row();
        }
    });
    pick
}

/// 横軸の目盛り: 数を書ける間隔（75 点から）の 1・2・5 の刻みと、その間の細かい刻み。egui_plot の既定は 10 倍ごとなので、
/// 幅の狭い図では数が 1 つも入らないことがある
fn x_marks(g: GridInput) -> Vec<GridMark> {
    /// egui_plot が base_step_size に当てる間隔 [点]
    const BASE: f64 = 8.0;
    let want = g.base_step_size * 75.0 / BASE;
    let ten = 10_f64.powf(want.log10().floor());
    let (step, part) = [(1.0, 5), (2.0, 4), (5.0, 5), (10.0, 5)]
        .into_iter()
        .map(|(k, n)| (k * ten, n))
        .find(|s| s.0 >= want)
        .unwrap_or((10.0 * ten, 5));
    let fine = step / part as f64;
    let (a, b) = ((g.bounds.0 / fine).ceil(), (g.bounds.1 / fine).floor());
    if !(a.is_finite() && b.is_finite()) || b - a > 1e4 {
        return Vec::new();
    }
    (a as i64..=b as i64)
        .map(|i| GridMark {
            value: i as f64 * fine,
            step_size: if i % part == 0 { step } else { fine },
        })
        .collect()
}

/// 横軸の数の字。間隔の桁まで書く（egui_plot の既定は桁を四捨五入するので、間隔 0.5 の 0.5 が 0 になる）
fn x_text(m: GridMark) -> String {
    let d = (-(m.step_size.log10() + 1e-9).floor()).max(0.0) as usize;
    // -0.0 を 0 に
    format!("{:.d$}", m.value + 0.0)
}

fn plot(ui: &mut Ui, p: &Plot) {
    use egui_plot::{Bar, BarChart, HoverPosition, Legend, LineStyle, Points, VLine};
    if let Some(t) = &p.title {
        ui.label(RichText::new(t).small().weak());
    }
    let mut e = egui_plot::Plot::new(p.id)
        .height(p.height)
        .x_axis_label(p.x.clone())
        .x_grid_spacer(x_marks)
        .x_axis_formatter(|m, _| x_text(m));
    if p.lines.iter().any(|l| l.cumulative) {
        e = e.label_formatter(|h| {
            let (HoverPosition::NearDataPoint { position, .. }
            | HoverPosition::Elsewhere { position }) = h;
            p.read(position.x)
        });
    }
    if p.legend {
        e = e.legend(Legend::default());
    }
    if let Some(y) = &p.y {
        e = e.y_axis_label(y.clone());
    }
    let dark = ui.visuals().clone();
    let r = plot_tools::nav(ui, e, true, |pu| {
        for (i, l) in p.lines.iter().enumerate() {
            let line = plot_tools::line(&l.name, l.points.clone());
            if l.dots {
                let c = theme::series(i);
                pu.line(line.color(c));
                pu.points(Points::new("", l.points.clone()).radius(3.0_f32).color(c));
            } else {
                pu.line(line);
            }
        }
        if let Some(b) = &p.bars {
            let bars = (b.bars.iter())
                .map(|(x0, w, h)| Bar::new(x0 + w / 2.0, *h).width(*w))
                .collect();
            pu.bar_chart(BarChart::new(&b.name, bars));
        }
        for (i, (n, x)) in p.at.iter().enumerate() {
            let (c, style) = match i {
                0 => (theme::weak_text(&dark), LineStyle::dashed_loose()),
                _ => (theme::series(1), LineStyle::dotted_dense()),
            };
            pu.vline(VLine::new(n, *x).color(c).style(style));
        }
    });
    // 画面の図は小さい（高さ 180 点など）ので、写す・保存する画像は大きく描き直す
    lensbench_gui_kit::widgets::fig_nav::redraw(ui, &r.response, || {
        let b = r.transform.bounds();
        let ([x0, y0], [x1, y1]) = (b.min(), b.max());
        let mem = egui_plot::PlotMemory::load(ui.ctx(), r.response.id);
        let off = |n: &&String| {
            (mem.as_ref()).is_some_and(|m| m.hidden_items.contains(&egui_plot::ItemId::new(n)))
        };
        let look = lensbench_draw::plot::Look {
            hidden: (p.lines.iter().map(|l| &l.name).filter(off))
                .cloned()
                .collect(),
            full_legend: true,
            ..Default::default()
        };
        picture(ui, p, &look, [x0, x1, y0, y1])
    });
}

/// 写す・保存する図の画像: 範囲 `range` [x0, x1, y0, y1] を、画面の大きさに依らず同じ大きさで
fn picture(
    ui: &Ui,
    p: &Plot,
    look: &lensbench_draw::plot::Look,
    range: [f64; 4],
) -> egui::ColorImage {
    /// 大きさ [点] と、1 点の画素の数
    const SIZE: egui::Vec2 = egui::vec2(720.0, 420.0);
    const PPP: f32 = 2.0;
    const PAD: f32 = 12.0;
    let v = ui.visuals();
    let fig = p.figure();
    let plot = lensbench_draw::plot::Plot {
        fig: &fig,
        look,
        style: lensbench_gui_base::colors::style_plot(v.dark_mode),
    };
    let zoom = [(0, range)].into();
    lensbench_gui_kit::image_util::render(ui.ctx(), SIZE, PPP, v.panel_fill, |ui| {
        let size = de::vv(SIZE - egui::Vec2::splat(2.0 * PAD));
        let d = plot.draw(&zoom, size, &mut crate::figure_view::measure(ui));
        let off = egui::Vec2::splat(PAD);
        for g in &d.graphs {
            let r = de::rect(g.rect).translate(off);
            ui.painter().rect_filled(r, 0.0, v.extreme_bg_color);
        }
        de::paint2_at(ui.painter(), off, d.prims);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 横軸の数は、間隔が 5 × 10^-n でも隣と同じ字にならない
    #[test]
    fn numbers_on_the_horizontal_axis_keep_their_digits() {
        for (value, step_size, want) in [
            (0.5, 0.5, "0.5"),
            (0.15, 0.05, "0.15"),
            (0.4, 0.2, "0.4"),
            (3.0, 1.0, "3"),
            (150.0, 50.0, "150"),
        ] {
            assert_eq!(x_text(GridMark { value, step_size }), want);
        }
    }

    /// 写す画像は、画面の図の大きさに依らず大きく描き、軸の数字と曲線が入る
    #[test]
    fn the_copied_picture_is_drawn_large() {
        let p = Plot {
            height: 180.0,
            x: "Position".into(),
            legend: true,
            lines: vec![lensbench_gui_model::run_out::Line {
                name: "G2.shift".into(),
                points: vec![[1.0, -3.0], [2.0, 0.5], [3.0, 4.0]],
                dots: true,
                cumulative: false,
            }],
            ..Plot::default()
        };
        let ctx = egui::Context::default();
        let mut img = None;
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(358.0, 180.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run_ui(raw, |ui| {
            let look = lensbench_draw::plot::Look::default();
            img = Some(picture(ui, &p, &look, [1.0, 3.0, -4.0, 5.0]));
        });
        let img = img.unwrap();
        assert_eq!(img.resolution(), [1440, 840]);
        let back = img.pixels()[0];
        // 下の 1 割は横軸の数字と名前、左の 6 % は縦軸の数字
        let inked = |x: std::ops::Range<usize>, y: std::ops::Range<usize>| {
            y.flat_map(|j| x.clone().map(move |i| j * 1440 + i))
                .filter(|&k| img.pixels()[k] != back)
                .count()
        };
        assert!(inked(0..1440, 760..840) > 300);
        assert!(inked(24..86, 24..700) > 300);
        let line = theme::series(0);
        let near = |c: &egui::Color32| {
            let d = (c.to_array().into_iter().zip(line.to_array())).map(|(a, b)| a.abs_diff(b));
            d.max().is_some_and(|d| d < 8)
        };
        assert!(img.pixels().iter().filter(|c| near(c)).count() > 1000);
    }

    /// 幅が狭くても、横軸の数を書ける間隔（60 点から）の目盛りが図の中にある
    #[test]
    fn narrow_plots_keep_numbers_on_the_horizontal_axis() {
        for width in [220.0, 300.0, 700.0] {
            for (a, b) in [(0.012, 0.041), (0.9, 1.3), (-35.0, 5.0), (0.0, 1e-7)] {
                let point = (b - a) / width;
                let marks = x_marks(GridInput {
                    bounds: (a, b),
                    base_step_size: 8.0 * point,
                });
                let named: Vec<_> = (marks.iter())
                    .filter(|m| m.step_size / point >= 60.0)
                    .collect();
                let n = named.len();
                assert!(
                    n >= 1 && n as f64 <= width / 75.0 + 1.0,
                    "{width} {a} {b}: {n}"
                );
                assert!(marks.iter().all(|m| (a..=b).contains(&m.value)));
            }
        }
    }

    /// 細かい段の続く累積分布も 1 本の線で描く（塗りつぶしの帯に替えない）
    #[test]
    fn a_dense_cumulative_curve_stays_a_line() {
        // 横の 1 点の間に何点も入る所と、離れる所がある
        let points: Vec<_> = (0..200)
            .map(|i| [(f64::from(i) / 200.0).powi(4), f64::from(i + 1) / 2.0])
            .collect();
        let p = Plot {
            id: "dense",
            height: 180.0,
            lines: vec![lensbench_gui_model::run_out::Line {
                name: "Cumulative distribution".into(),
                points,
                dots: false,
                cumulative: true,
            }],
            ..Plot::default()
        };
        let ctx = egui::Context::default();
        let raw = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(420.0, 200.0),
            )),
            ..Default::default()
        };
        // 1 フレーム目は軸の範囲が決まらない
        let _ = ctx.run_ui(raw(), |ui| plot(ui, &p));
        let out = ctx.run_ui(raw(), |ui| plot(ui, &p));
        let shapes: Vec<_> = out.shapes.iter().map(|s| &s.shape).collect();
        let band = |s: &&&egui::Shape| matches!(s, egui::Shape::Band(_));
        assert_eq!(shapes.iter().filter(band).count(), 0);
        let whole = |s: &&egui::Shape| matches!(s, egui::Shape::Path(l) if l.points.len() == 200);
        assert!(shapes.iter().any(whole));
    }
}
