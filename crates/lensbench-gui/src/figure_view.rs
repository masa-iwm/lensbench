//! 図の記述（[`lensbench_analysis::figure`]）を egui で描く。折れ線の図の解析（MTF の系統・包囲エネルギー・収差図など）は
//! 解析が作った記述をここで描くだけ（レポート・CLI の `--plot` の SVG と同じ記述）。
//!
//! 操作は [`lensbench_gui_kit::plot_tools`]（拡大・移動・カーソルの値）。前の結果（系を変える前）は薄い点線で、比べる相手の文書の
//! 結果は点線・一点鎖線で重ねる（どちらも [`Figure::overlay`]）。
//! 色の図は [`crate::figures::heatmap_aspect`]（色の帯つき）で描き、PSF は対数、波面は干渉縞でも見せる。

use egui::{Color32, RichText, Sense, Ui};
use egui_plot::{
    Bar, BarChart, HLine, Legend, Line, LineStyle, MarkerShape, Plot, PlotBounds, PlotPoint,
    PlotPoints, Points, VLine,
};
use lensbench_analysis::figure::{
    Cursor, Figure, FigureCx, Image, Key, Layer, Overlay, Panel, Stroke, Text, Tone,
};
use lensbench_analysis::Typed;

use crate::figures::{weak, Cmap, Cmp, FigState, Grid, Out};
use lensbench_core::text::fmt_sig;
use lensbench_gui_base::i18n::tr;
use lensbench_gui_kit::theme;

/// 結果の画面が置く、図の記述に渡す系の情報（[`FigureCx`]、ui の一時データの鍵）
pub(crate) const FIGURE_CX: &str = "lensbench-figure-cx";

/// 解析 cmd が図の記述を作るか（登録簿の解析。拡張の解析も）
pub(crate) fn has_figure(cmd: &str) -> bool {
    lensbench_engine::analyses()
        .get(cmd)
        .is_some_and(|d| d.has_figure())
}

/// 図の記述の作り置き 1 つ
struct Made {
    gen: u64,
    ja: bool,
    fx: FigureCx,
    fig: Option<std::sync::Arc<Figure>>,
}

/// 作った図の記述を、結果の世代で覚えておく置き場（解析 1 つに 1 つ）。新しい結果が来ると今の結果は前の結果になるので、
/// 今の図として作った記述を前の図に使い回す（値を変えるたびに前の図を作り直さない）
#[derive(Default)]
struct FigCache(Vec<Made>);

impl FigCache {
    /// 今・1 つ前・その前（新しい結果の今の図を足した直後に、前になる図がまだ残っているだけの数）
    const KEEP: usize = 3;

    /// 世代 gen の図。無ければ make で作る。same_fx なら系の情報（視野・波長の名前）も同じものだけを使う
    fn get(
        &mut self,
        (gen, ja, same_fx): (u64, bool, bool),
        fx: &FigureCx,
        make: impl FnOnce() -> Option<Figure>,
    ) -> Option<std::sync::Arc<Figure>> {
        let hit = |m: &Made| m.gen == gen && m.ja == ja && (!same_fx || m.fx == *fx);
        // 使ったものを後ろへ（あふれたら使っていないものから捨てる）
        let m = match self.0.iter().position(hit) {
            Some(i) => self.0.remove(i),
            None => Made {
                gen,
                ja,
                fx: fx.clone(),
                fig: make().map(std::sync::Arc::new),
            },
        };
        let fig = m.fig.clone();
        self.0.push(m);
        if self.0.len() > Self::KEEP {
            self.0.remove(0);
        }
        fig
    }
}

/// 図の記述にする結果
#[derive(Clone, Copy, PartialEq)]
enum Role {
    Now,
    Prev,
    Other,
}

/// 結果の図の記述（今の言語に訳したもの）。結果の世代 gen と言語ごとに 1 度だけ作る（[`FigCache`]）
fn figure_of(
    ui: &Ui,
    (id, cmd, role): (u64, &str, Role),
    gen: u64,
    (out, theirs): (Out<'_>, Option<&FigureCx>),
) -> Option<std::sync::Arc<Figure>> {
    // 系の情報は結果の文書のもの（比べる相手の結果は相手の系から）
    let fx: FigureCx = match theirs {
        Some(f) => f.clone(),
        None => ui
            .data(|d| d.get_temp(egui::Id::unique(FIGURE_CX)))
            .unwrap_or_default(),
    };
    let key = ui.make_persistent_id(("figures", id, cmd, role == Role::Other));
    let cache = ui.data_mut(|d| {
        d.get_temp_mut_or_default::<std::sync::Arc<egui::mutex::Mutex<FigCache>>>(key)
            .clone()
    });
    // 前の結果の視野・波長の名前は今の系のもので出すので、変わっていれば作り直す
    let want = (gen, lensbench_core::i18n::is_ja(), role == Role::Prev);
    let fig = cache.lock().get(want, &fx, || {
        let def = lensbench_engine::analyses().get(cmd).cloned()?;
        let f = match out.t {
            Some(t) => def.figure(t, &fx),
            None => def.figure(&Typed::json(def.meta().name, out.v.clone()), &fx),
        }?;
        Some(f.localized(&|k| lensbench_core::i18n::tr(k)))
    });
    fig
}

/// 図を描く。図の記述を作れない結果なら false（呼び手は表で見せる）。st の選んだ見方・前の結果を重ねるか・
/// 対数・干渉縞を使う。比べる相手があれば前の結果の代わりにそれを重ねる
pub(crate) fn show(
    ui: &mut Ui,
    id: u64,
    gen: u64,
    cmd: &str,
    (out, prev, cmp): (Out<'_>, Option<(Out<'_>, u64)>, Option<Cmp<'_>>),
    st: &mut FigState,
) -> bool {
    let Some(now) = figure_of(ui, (id, cmd, Role::Now), gen, (out, None)) else {
        return false;
    };
    if !now.has_content() {
        return false;
    }
    let other = cmp.and_then(|c| {
        let f = figure_of(ui, (id, cmd, Role::Other), c.gen, (c.out, Some(c.fx)))?;
        Some((f, c))
    });
    let before = match other {
        Some(_) => None,
        None => prev.and_then(|(p, g)| figure_of(ui, (id, cmd, Role::Prev), g, (p, None))),
    };
    // 重ねた図（結果・相手・前の結果を重ねるかが変わったときだけ作る）
    let show_prev = st.show_prev;
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (
            gen,
            other.as_ref().map(|o| (o.1.gen, o.1.name)),
            show_prev && before.is_some(),
        )
            .hash(&mut h);
        lensbench_core::i18n::is_ja().hash(&mut h);
        h.finish()
    };
    let f = crate::figures::memo(ui, ("overlay", id, cmd), key, || match (&other, &before) {
        (Some((o, c)), _) => now.overlay(o, &Overlay::Other(Text::raw(c.name))),
        (None, Some(b)) if show_prev => now.overlay(b, &Overlay::Prev),
        _ => (*now).clone(),
    });
    draw(ui, (id, cmd, gen), &f, before.is_some(), st)
}

/// スクリプトが渡した図の記述（[`Figure`]、英語の鍵）を描く。gen が変わったら訳し直す。名前 name は図の状態の鍵
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn show_given(
    ui: &mut Ui,
    (id, name): (u64, &str),
    gen: u64,
    f: &Figure,
    st: &mut FigState,
) -> bool {
    let ja = lensbench_core::i18n::is_ja();
    let f = crate::figures::memo(ui, ("given", id, name, ja), gen, || {
        f.localized(&|k| lensbench_core::i18n::tr(k))
    });
    if !f.has_content() {
        return false;
    }
    draw(ui, (id, name, gen), &f, false, st)
}

/// 訳した図の記述を描く（before は前の結果を重ねたか: 重ねる・重ねないの欄を出す）
fn draw(
    ui: &mut Ui,
    (id, cmd, gen): (u64, &str, u64),
    f: &Figure,
    before: bool,
    st: &mut FigState,
) -> bool {
    for n in &f.notes {
        ui.label(weak(ui, n.english()));
    }
    if f.views.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            for (i, v) in f.views.iter().enumerate() {
                ui.selectable_value(&mut st.view, i, v.label.english());
            }
        });
    }
    if st.view >= f.views.len() {
        st.view = 0;
    }
    let view = st.view;
    let Some(v) = f.views.get(view) else {
        return false;
    };
    for n in &v.notes {
        ui.label(weak(ui, n.english()));
    }
    // 色の図の見せ方（対数・干渉縞）
    if let Some(im) = v.panels.iter().find_map(|p| p.image.as_ref()) {
        image_controls(ui, im, st);
    }
    let (log, fringe) = (st.psf_log, st.fringe);
    let cols = v.columns.max(1);
    let rows = v.panels.len().div_ceil(cols).max(1);
    // 凡例と前の結果の行の分を引いてから、残りを段に分ける（引かないと凡例がパネルの下に押し出されて見えない）
    let line = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    let extra = line * (f32::from(!v.key.is_empty()) + f32::from(before))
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
            match &p.image {
                _ if !p.table.is_empty() => table_panel(ui, (id, view, i), p, h),
                Some(im) => image_panel(ui, (id, cmd, view, i), gen, p, im, h, log, fringe),
                None => panel(ui, (id, cmd, view, i), p, waves, h, v.key.is_empty()),
            }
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
    if before
        && v.panels
            .iter()
            .any(|p| p.image.is_none() && !p.series.is_empty())
    {
        ui.horizontal(|ui| {
            sample(ui, theme::weak_text(ui.visuals()), Stroke::Dotted);
            ui.checkbox(
                &mut st.show_prev,
                RichText::new(tr("Previous result (before the system change)")).small(),
            );
        });
    }
    true
}

/// 表のパネル（[`Panel::table`]）: 名前と値の列（比べる相手の値と差の列も。値は選んで写せる）
fn table_panel(ui: &mut Ui, salt: (u64, usize, usize), p: &Panel, h: f32) {
    egui::ScrollArea::vertical()
        .id_salt(("figure-table-scroll", salt))
        .max_height(h)
        .show(ui, |ui| {
            let cols = 2 + p.table.iter().map(|r| r.more.len()).max().unwrap_or(0);
            egui::Grid::new(("figure-table", salt))
                .num_columns(cols)
                .striped(true)
                .spacing([16.0, 2.0])
                .show(ui, |ui| {
                    // 見出し（比べる相手の値と差の列があるとき）
                    if !p.head.is_empty() {
                        for h in &p.head {
                            ui.label(RichText::new(h.english()).strong());
                        }
                        ui.end_row();
                    }
                    for r in &p.table {
                        ui.label(r.label.english());
                        for v in std::iter::once(&r.value).chain(&r.more) {
                            ui.add(
                                egui::Label::new(RichText::new(v.english()).monospace())
                                    .selectable(true),
                            );
                        }
                        ui.end_row();
                    }
                });
        });
}

/// 色の図の見せ方の選び: 対数（[`Image::log`]）・干渉縞（[`Image::fringes`]）
fn image_controls(ui: &mut Ui, im: &Image, st: &mut FigState) {
    if im.log {
        ui.checkbox(&mut st.psf_log, tr("Log (log10)"));
    }
    if im.fringes {
        let f = &mut st.fringe;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut f.on, false, tr("Wavefront"));
            ui.selectable_value(&mut f.on, true, tr("Fringes"))
                .on_hover_text(tr(
                "Interference with the reference sphere (I = (1 + cos 2πΔ)/2, Δ = scale·W + tilt)",
            ));
            if f.on {
                let lbl = ui.label(RichText::new(tr("Scale")).small());
                ui.add(lensbench_gui_kit::widgets::Num::new(&mut f.scale).range(0.0..=10.0))
                    .on_hover_text(tr("Factor applied to the OPD (2 for double pass)"))
                    .labelled_by(lbl.id);
                let lbl = ui.label(RichText::new(tr("Tilt x")).small());
                ui.add(lensbench_gui_kit::widgets::Num::new(&mut f.xtilt).range(-200.0..=200.0))
                    .on_hover_text(tr("Fringes across the pupil diameter"))
                    .labelled_by(lbl.id);
                let lbl = ui.label(RichText::new(tr("Tilt y")).small());
                ui.add(lensbench_gui_kit::widgets::Num::new(&mut f.ytilt).range(-200.0..=200.0))
                    .labelled_by(lbl.id);
            }
        });
    }
}

/// 色の図の格子
fn grid_of(im: &Image) -> Grid {
    Grid {
        w: im.w,
        h: im.h,
        v: im.values.clone(),
        extent: im.extent,
    }
}

/// 色の図 1 枚（色の帯つき）。log・fringe は見せ方の選び（その図が許すときだけ当てる）
#[allow(clippy::too_many_arguments)]
fn image_panel(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    gen: u64,
    p: &Panel,
    im: &Image,
    h: f32,
    log: bool,
    fringe: crate::figures::FringeCfg,
) {
    let (xl, yl) = (p.x.label.english(), p.y.label.english());
    if !im.rgb.is_empty() {
        rgb_panel(ui, salt, gen, p, im, h);
        return;
    }
    if im.fringes && fringe.on {
        // 縞の設定は鍵でなく世代に混ぜる（スライダーの値ごとに格子を残さない）
        let stamp = {
            use std::hash::{Hash, Hasher};
            let mut hs = std::collections::hash_map::DefaultHasher::new();
            (
                gen,
                [fringe.scale, fringe.xtilt, fringe.ytilt].map(f64::to_bits),
            )
                .hash(&mut hs);
            hs.finish()
        };
        let ig = crate::figures::memo(ui, ("fig-ifg", salt), stamp, || {
            let g = grid_of(im);
            crate::figures::interferogram(&g.upsample((256 / g.w.max(1)).clamp(1, 8)), &fringe)
        });
        let vl = tr("Intensity");
        crate::figures::heatmap_aspect(
            ui,
            ("fig-ifg", salt),
            &ig,
            Cmap::Gray,
            0.0,
            1.0,
            (&xl, &yl, vl),
            h,
            p.equal,
        );
        return;
    }
    let use_log = im.log && log;
    let ja = lensbench_core::i18n::is_ja();
    let m = crate::figures::memo(ui, ("fig-grid", salt, use_log, ja), gen, || {
        if use_log {
            let l = im.to_log();
            (grid_of(&l), l.range, l.value.english())
        } else {
            (grid_of(im), im.range, im.value.english())
        }
    });
    let (g, [lo, hi], vl) = &*m;
    crate::figures::heatmap_aspect(
        ui,
        ("fig-img", salt, use_log),
        g,
        im.colors,
        *lo,
        *hi,
        (&xl, &yl, vl),
        h,
        p.equal,
    );
}

/// 色そのものの図（像の模擬の RGB。色の帯なし）
fn rgb_panel(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    gen: u64,
    p: &Panel,
    im: &Image,
    h: f32,
) {
    let tex = crate::figures::memo(ui, ("fig-rgb", salt), gen, || {
        ui.ctx().load_texture(
            format!("fig-rgb-{salt:?}"),
            crate::draw_egui::image(
                im.w,
                im.h,
                lensbench_draw::raster::unmultiplied(&im.pixels(0.0, 1.0)),
            ),
            egui::TextureOptions::NEAREST,
        )
    });
    let [x0, x1, y0, y1] = im.extent;
    let mut plot = Plot::new(("fig-rgb-plot", salt))
        .height(h)
        .show_grid(false)
        .x_axis_label(p.x.label.english())
        .y_axis_label(p.y.label.english());
    if p.equal {
        plot = plot.data_aspect(1.0);
    }
    lensbench_gui_kit::plot_tools::nav(ui, plot, !p.equal, |pu| {
        pu.image(egui_plot::PlotImage::new(
            "",
            tex.id(),
            PlotPoint::new((x0 + x1) / 2.0, (y0 + y1) / 2.0),
            [(x1 - x0) as f32, (y1 - y0) as f32],
        ));
    });
}

/// 色の意味の色（参照の線は ref_col、文字の色は ink）
fn tone_color(t: Tone, waves: &[f64], (ref_col, ink): (Color32, Color32)) -> Color32 {
    match t {
        Tone::Field(n) => theme::series(n.saturating_sub(1)),
        Tone::Wave(n) => match n.checked_sub(1).and_then(|i| waves.get(i)) {
            Some(&u) => theme::wave_color(u),
            None => theme::series(n.saturating_sub(1)),
        },
        Tone::Index(i) => theme::series(i),
        Tone::Ref => ref_col,
        Tone::Ink => ink,
    }
}

fn line_style(s: Stroke) -> LineStyle {
    match s {
        Stroke::Solid => LineStyle::Solid,
        Stroke::Dashed => LineStyle::Dashed { length: 6.0 },
        Stroke::Dotted => LineStyle::Dotted { spacing: 4.0 },
        // egui_plot に一点鎖線は無いので長い破線で
        Stroke::DashDot => LineStyle::Dashed { length: 12.0 },
    }
}

/// グラフ 1 枚。前の結果の線（[`Layer::Prev`]）は薄く、今の結果の横軸の範囲で切る
fn panel(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    p: &Panel,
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
    // 棒の図は上下に余白（札を棒に重ねない）
    if !p.bars.is_empty() {
        let (lo, hi) = p
            .bars
            .iter()
            .flat_map(|b| b.bars.iter().map(|q| q[1]))
            .filter(|y| y.is_finite())
            .fold((0.0_f64, 0.0_f64), |(a, b), y| (a.min(y), b.max(y)));
        let pad = (hi - lo).max(1e-12) * 0.12;
        plot = plot.include_y(hi + pad).include_y(lo - pad);
    }
    if legend && p.legend {
        plot = plot.legend(Legend::default());
    }
    if p.equal {
        plot = plot.data_aspect(1.0);
    }
    if !p.x.ticks.is_empty() {
        let ticks: Vec<(f64, String)> =
            p.x.ticks
                .iter()
                .map(|t| (t.at, t.label.english()))
                .collect();
        plot = plot.x_axis_formatter(move |m, _| {
            ticks
                .iter()
                .find(|t| (t.0 - m.value).abs() < 1e-6)
                .map(|t| t.1.clone())
                .unwrap_or_default()
        });
    }
    // 棒の札（x、半分の幅、値、文字）。egui_plot の札は棒の上端の右に付いて図の外にはみ出るので、自前で図の中に描く
    let hits: Vec<(f64, f64, f64, String)> = p
        .bars
        .iter()
        .flat_map(|b| {
            let name = b.name.english();
            b.bars.iter().enumerate().map(move |(i, q)| {
                let label = b.labels.get(i).map(|l| l.english());
                let text = match label {
                    Some(l) => format!("{l} {name}  {}", fmt_sig(q[1], 4)),
                    None => format!("{name}  {}", fmt_sig(q[1], 4)),
                };
                (q[0], b.width / 2.0, q[1], text)
            })
        })
        .collect();
    let text_col = ui.visuals().text_color();
    let xmax = p
        .series
        .iter()
        .filter(|s| s.layer != Layer::Prev)
        .flat_map(|s| s.points.iter().map(|q| q[0]))
        .filter(|x| x.is_finite())
        .fold(f64::NEG_INFINITY, f64::max);
    let ref_col = (theme::weak_text(ui.visuals()), text_col);
    let colors: Vec<Color32> = p
        .series
        .iter()
        .map(|s| tone_color(s.tone, waves, ref_col))
        .collect();
    let body = |pu: &mut egui_plot::PlotUi,
                reg: &mut Vec<lensbench_gui_kit::plot_tools::Series>| {
        for r in &p.rules {
            let c = tone_color(r.tone, waves, ref_col);
            let st = line_style(r.stroke);
            if r.vertical {
                pu.vline(VLine::new("", r.at).color(c).style(st).width(0.6_f32));
            } else {
                pu.hline(HLine::new("", r.at).color(c).style(st).width(1.0_f32));
            }
        }
        for b in &p.bars {
            let bars: Vec<Bar> = b
                .bars
                .iter()
                .map(|q| Bar::new(q[0], q[1]).width(b.width))
                .collect();
            pu.bar_chart(
                BarChart::new(b.name.english(), bars)
                    .color(tone_color(b.tone, waves, ref_col))
                    .element_formatter(Box::new(|_, _| String::new())),
            );
        }
        if !hits.is_empty() {
            let at = pu.pointer_coordinate().filter(|_| pu.response().hovered());
            let hit = at.and_then(|m| hits.iter().find(|h| (m.x - h.0).abs() <= h.1));
            if let Some((x, _, y, text)) = hit {
                let (pos, anchor) = bar_label_at(*x, *y, &pu.plot_bounds());
                pu.text(
                    egui_plot::Text::new("", pos, RichText::new(text).color(text_col))
                        .anchor(anchor),
                );
            }
        }
        for (s, &c) in p.series.iter().zip(&colors) {
            let segs = s.segments();
            if segs.is_empty() {
                continue;
            }
            // 前の結果: 薄い点線、今の結果の横軸の範囲で切る
            if s.layer == Layer::Prev {
                let c = c.gamma_multiply(0.35);
                for seg in segs {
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
                            .style(line_style(s.stroke))
                            .width(1.0_f32),
                    );
                }
                continue;
            }
            if s.dots {
                let pts: Vec<[f64; 2]> = segs.into_iter().flatten().collect();
                // 点の雲（フットプリントなど）は小さく薄く
                let (r, c) = if pts.len() > 50 {
                    (1.5, c.gamma_multiply(0.8))
                } else {
                    (4.0, c)
                };
                let name = if s.legend {
                    s.name.english()
                } else {
                    String::new()
                };
                // 比べる相手の点は白抜き（今の点と見分ける）
                let other = s.layer == Layer::Other;
                pu.points(
                    Points::new(name, PlotPoints::from(pts))
                        .color(c)
                        .radius(if other { r + 0.5 } else { r })
                        .filled(!other)
                        .shape(MarkerShape::Circle),
                );
                continue;
            }
            let name = if s.legend {
                s.name.english()
            } else {
                String::new()
            };
            if s.legend {
                let all: Vec<[f64; 2]> = segs.iter().flatten().copied().collect();
                reg.push(lensbench_gui_kit::plot_tools::Series::new(
                    name.clone(),
                    c,
                    &all,
                ));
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
        Cursor::X => lensbench_gui_kit::plot_tools::show(ui, plot, &p.x.unit, body),
        Cursor::Y => lensbench_gui_kit::plot_tools::show_by_y(ui, plot, &p.y.unit, body),
    }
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
            let (on, off) = match s {
                Stroke::Dotted => (1.5, 3.0),
                Stroke::DashDot => (9.0, 3.0),
                _ => (5.0, 3.0),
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
                .map(|t| tone_color(t, waves, (weak_col, ui.visuals().text_color())))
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

#[cfg(test)]
mod tests {
    /// 新しい結果が来たら、今の図だった記述を前の図に使い回す。視野・波長が変わっていれば前の図だけ作り直す
    #[test]
    fn the_previous_figure_is_not_rebuilt() {
        use super::{FigCache, Figure, FigureCx};
        let made = std::cell::Cell::new(0);
        let mut c = FigCache::default();
        let mut get = |gen: u64, prev: bool, wave: f64| {
            let fx = FigureCx {
                wavelengths: vec![wave],
                fields: vec![],
            };
            c.get((gen, false, prev), &fx, || {
                made.set(made.get() + 1);
                Some(Figure::default())
            })
            .expect("figure")
        };
        let one = get(1, false, 0.5);
        for gen in 2..6 {
            // 1 つの結果を何フレームも描く
            for _ in 0..3 {
                get(gen, false, 0.5);
                get(gen - 1, true, 0.5);
            }
        }
        assert_eq!(made.get(), 5, "one figure per result");
        drop(one);
        get(5, false, 0.6);
        assert_eq!(made.get(), 5);
        get(4, true, 0.6);
        assert_eq!(made.get(), 6);
    }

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
}
