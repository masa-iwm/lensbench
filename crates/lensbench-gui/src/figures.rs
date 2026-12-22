//! 解析の図: 図の記述（[`crate::figure_view`]）を描く解析のほか、干渉・POP・像の模擬・非順次の手書きの図。
//! スポット図は plots.rs。拡張の解析の図は登録した関数（[`crate::ext`]）で描く。
//!
//! 図はすべて serve の analyze の JSON から描く（波面は `map` を足して頼む: [`figure_params`]）。
//! 干渉縞は波面の格子から GUI で求める（参照球との干渉、OpticStudio の Interferogram の式）。

use egui::{RichText, TextureHandle, TextureOptions, Ui};
use egui_plot::{Plot, PlotImage, PlotPoint};
use lensbench_analysis::Typed;
use serde_json::{json, Map, Value};

use lensbench_core::text::fmt_sig;
use lensbench_gui_kit::theme;

/// 図を描ける解析（スポット・回折 MTF を含む）
pub(crate) fn has_figure(cmd: &str) -> bool {
    if crate::figure_view::has_figure(cmd) {
        return true;
    }
    own(cmd)
}

/// GUI が自分で描く光線の絵の図（図の記述を使わない。spot は記述もある（CLI の --plot）が、GUI は Airy 円・拡大のある絵）
fn own(cmd: &str) -> bool {
    matches!(cmd, "spot" | "nsc" | "pst")
}

/// 図に要る引数（figure のとき）と、省けない引数の既定を足す（利用者が与えた引数はそのまま）。
/// cutoff は主波長の遮断周波数 [cycles/mm]
pub(crate) fn figure_params(
    cmd: &str,
    m: &mut Map<String, Value>,
    cutoff: Option<f64>,
    figure: bool,
) {
    if figure && !own(cmd) {
        if let Some(d) = lensbench_engine::analyses().get(cmd) {
            d.figure_params(m);
        }
    }
    match cmd {
        // レイアウト図に重ねる枝
        "nsc" if figure => {
            m.entry("layout_rays").or_insert(json!(NSC_LAYOUT_RAYS));
            // 経路の表の行ごとの順次の系（ゴーストの系は一時フォルダに書いて開く）
            m.entry("sequential").or_insert(json!(true));
            if let Some(d) = crate::nsc_view::ghost_dir() {
                m.entry("out").or_insert(json!(d.display().to_string()));
            }
        }
        // 周波数が要る解析は遮断周波数の 1/10・1/4・1/2（無ければ 10・20・40）
        "mtf-field" | "mtf-focus" | "mtf-map" => {
            m.entry("freqs")
                .or_insert_with(|| json!(default_freqs(cutoff)));
        }
        _ => {}
    }
}

/// 図で見せるときに設定を足す解析か（図と表を切り替えたら計算し直す）
pub(crate) fn needs_figure_params(cmd: &str) -> bool {
    let mut m = Map::new();
    figure_params(cmd, &mut m, Some(100.0), true);
    let mut t = Map::new();
    figure_params(cmd, &mut t, Some(100.0), false);
    m != t
}

/// 非順次の図で、レイアウト図に枝を描くために追い直す光源の光線の数
const NSC_LAYOUT_RAYS: usize = 100;

/// 周波数を頼まれていないときの既定（有効数字 2 桁）
pub(crate) fn default_freqs(cutoff: Option<f64>) -> Vec<f64> {
    match cutoff {
        Some(c) if c.is_finite() && c > 0.0 => [0.1, 0.25, 0.5]
            .iter()
            .map(|k| fmt_sig(c * k, 2).parse().unwrap_or(c * k))
            .collect(),
        _ => vec![10.0, 20.0, 40.0],
    }
}

/// 結果の世代 gen ごとに 1 度だけ作る（図の格子など。毎フレーム JSON から作り直さない）
pub(crate) fn memo<T: Send + Sync + 'static>(
    ui: &Ui,
    key: impl std::hash::Hash + std::fmt::Debug,
    gen: u64,
    f: impl FnOnce() -> T,
) -> std::sync::Arc<T> {
    let id = ui.make_persistent_id(("memo", key));
    if let Some((g, v)) = ui
        .ctx()
        .data(|d| d.get_temp::<(u64, std::sync::Arc<T>)>(id))
    {
        if g == gen {
            return v;
        }
    }
    let v = std::sync::Arc::new(f());
    ui.ctx().data_mut(|d| d.insert_temp(id, (gen, v.clone())));
    v
}

/// 解析の結果: JSON と、同じプロセスの計算からなら型のままの結果（[`Typed`]）
#[derive(Clone, Copy)]
pub(crate) struct Out<'a> {
    pub v: &'a Value,
    pub t: Option<&'a Typed>,
}

impl<'a> Out<'a> {
    pub(crate) fn new(v: &'a Value, t: Option<&'a Typed>) -> Out<'a> {
        Out { v, t }
    }

    /// 結果の型 T の値（型のままの結果があれば写さずに。Web 版は JSON から読む）。世代 gen ごとに 1 度だけ作る。
    /// 読めなければ None（呼び手は表で見せる）
    pub(crate) fn get<T: serde::de::DeserializeOwned + Send + Sync + 'static>(
        &self,
        ui: &Ui,
        key: impl std::hash::Hash + std::fmt::Debug,
        gen: u64,
    ) -> Option<std::sync::Arc<T>> {
        let (v, t) = (self.v, self.t);
        let m = memo(ui, ("out", key), gen, || {
            t.and_then(|t| t.get_arc::<T>()).or_else(|| {
                serde_json::from_value::<T>(v.clone())
                    .ok()
                    .map(std::sync::Arc::new)
            })
        });
        (*m).clone()
    }
}

/// 比べる相手の文書の同じ解析の結果（名前は凡例に出す文書の名前、gen は届くたびに変わる世代）
#[derive(Clone, Copy)]
pub(crate) struct Cmp<'a> {
    pub out: Out<'a>,
    pub name: &'a str,
    pub gen: u64,
    /// 相手の系の波長・視野
    pub fx: &'a lensbench_analysis::figure::FigureCx,
}

/// 図を描く。描けない結果なら false（呼び手が表で見せる）。gen は結果の世代（届くたびに変わる。前の
/// 結果 prev は自分の世代を添える）。比べる相手 cmp が
/// あれば前の結果の代わりにそれを重ねる
#[allow(clippy::too_many_arguments)]
pub(crate) fn show(
    ui: &mut Ui,
    id: u64,
    gen: u64,
    cmd: &str,
    out: Out<'_>,
    prev: Option<(Out<'_>, u64)>,
    cmp: Option<Cmp<'_>>,
    st: &mut FigState,
) -> bool {
    let v = out.v;
    // 図の記述を作る解析（折れ線の図）は記述を描くだけ（レポート・CLI の --plot と同じ記述）
    if crate::figure_view::has_figure(cmd) {
        return crate::figure_view::show(ui, id, gen, cmd, (out, prev, cmp), st);
    }
    match cmd {
        "mech-check" => crate::mech_table::show(ui, id, v),
        "nsc" => crate::nsc_view::show(ui, id, gen, v, &mut st.nsc),
        "pst" => crate::pst_view::show(ui, id, v, &mut st.nsc.pst_angle),
        _ => false,
    }
}

// ------------------------------------------------------------------------------------- 色の表

/// 色の表（図の記述と同じ表: GUI・SVG で同じ色）
pub(crate) use lensbench_analysis::figure::Colormap as Cmap;

/// 2 次元の値の格子（行 0 が上 = +y、NaN は透明）。色の画素の束にするのは描き手の側
pub(crate) use lensbench_draw::raster::Grid;

/// 格子を色の図で描く（軸・拡大・ホバーで値）。lo・hi は色の範囲
#[allow(clippy::too_many_arguments)]
pub(crate) fn heatmap(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    g: &Grid,
    c: Cmap,
    lo: f64,
    hi: f64,
    labels: (&str, &str, &str),
    height: f32,
) {
    heatmap_aspect(ui, salt, g, c, lo, hi, labels, height, true);
}

/// [`heatmap`] で、square が false なら縦横の軸の単位が違う図（縦横比を固定せず、目盛りの上で軸ごとに拡大できる）
#[allow(clippy::too_many_arguments)]
pub(crate) fn heatmap_aspect(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    g: &Grid,
    c: Cmap,
    lo: f64,
    hi: f64,
    labels: (&str, &str, &str),
    height: f32,
    square: bool,
) {
    let id = ui.make_persistent_id(&salt);
    // 図の画像は値が変わったときだけ作り直す
    let key = g.key(lo, hi, c as u64);
    let tex = ui
        .ctx()
        .data_mut(|d| d.get_temp::<(u64, TextureHandle)>(id));
    let tex = match tex {
        Some((k, t)) if k == key => t,
        _ => {
            let t = ui.ctx().load_texture(
                format!("fig-{:?}", id),
                crate::draw_egui::image(g.w, g.h, g.pixels(lo, hi, |t| c.rgb(t))),
                TextureOptions::NEAREST,
            );
            ui.ctx().data_mut(|d| d.insert_temp(id, (key, t.clone())));
            t
        }
    };
    let [x0, x1, y0, y1] = g.extent;
    let (xl, yl, vl) = labels;
    let vl = vl.to_string();
    ui.horizontal(|ui| {
        let mut plot = Plot::new(("heat", id));
        if square {
            plot = plot.data_aspect(1.0);
        }
        let plot = plot
            .height(height)
            .width((ui.available_width() - 72.0).max(80.0))
            .x_axis_label(xl)
            .y_axis_label(yl)
            .show_grid(false)
            .label_formatter(|h| {
                let p = match h {
                    egui_plot::HoverPosition::NearDataPoint { position, .. }
                    | egui_plot::HoverPosition::Elsewhere { position } => position,
                };
                Some(match g.at(p.x, p.y) {
                    Some(z) => format!(
                        "x {}\ny {}\n{} {}",
                        fmt_sig(p.x, 4),
                        fmt_sig(p.y, 4),
                        vl,
                        fmt_sig(z, 4)
                    ),
                    None => format!("x {}\ny {}", fmt_sig(p.x, 4), fmt_sig(p.y, 4)),
                })
            });
        // 縦横比を固定した図なので、目盛りの上でその軸だけの拡大はしない
        lensbench_gui_kit::plot_tools::nav(ui, plot, !square, |p| {
            p.image(PlotImage::new(
                "",
                tex.id(),
                PlotPoint::new((x0 + x1) / 2.0, (y0 + y1) / 2.0),
                [(x1 - x0) as f32, (y1 - y0) as f32],
            ));
        });
        colorbar(ui, c, lo, hi, height);
    });
}

/// 色の帯と上下の値
fn colorbar(ui: &mut Ui, c: Cmap, lo: f64, hi: f64, height: f32) {
    ui.vertical(|ui| {
        let vis = ui.visuals().clone();
        ui.label(RichText::new(fmt_sig(hi, 3)).small().monospace());
        let bh = (height - 40.0).max(20.0);
        let (r, painter) = ui.allocate_painter(egui::vec2(12.0, bh), egui::Sense::hover());
        crate::draw_egui::paint2(
            &painter,
            lensbench_draw::raster::colorbar(crate::draw_egui::rect2(r.rect), |t| c.rgb(t)),
        );
        painter.rect_stroke(
            r.rect,
            0.0,
            (0.5, vis.widgets.noninteractive.bg_stroke.color),
            egui::StrokeKind::Inside,
        );
        ui.label(RichText::new(fmt_sig(lo, 3)).small().monospace());
    });
}

/// 数の並び（数でない要素は NaN）
pub(crate) fn f64s(v: &Value) -> Vec<f64> {
    v.as_array()
        .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect())
        .unwrap_or_default()
}

/// 解析パネルの図の見せ方（パネルごと。[`crate::layout::AnaCfg`] に入れて並びと一緒に保存する）
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct FigState {
    /// 波面の図の干渉縞
    pub fringe: FringeCfg,
    /// PSF を対数で
    pub psf_log: bool,
    /// 図の記述の選んだ見方（視野・周波数・量など）
    pub view: usize,
    /// 折れ線の図に前の結果（点線）を出す
    pub show_prev: bool,
    /// スポット図の倍率と、中心のずれ [µm]
    pub spot_zoom: f32,
    pub spot_pan: [f32; 2],
    /// スポット図の縮尺の長さ [µm]（0 は自動: 枠に合わせたきりのよい長さ）
    pub spot_bar: f64,
    /// 非順次の図の見せ方
    pub nsc: crate::nsc_view::NscFig,
}

impl Default for FigState {
    fn default() -> Self {
        FigState {
            fringe: FringeCfg::default(),
            psf_log: false,
            view: 0,
            show_prev: true,
            spot_zoom: 1.0,
            spot_pan: [0.0; 2],
            spot_bar: 0.0,
            nsc: Default::default(),
        }
    }
}

/// 小さい薄い字
pub(crate) fn weak(ui: &Ui, s: impl Into<String>) -> RichText {
    RichText::new(s.into())
        .small()
        .color(theme::weak_text(ui.visuals()))
}

// ------------------------------------------------------------------------------------- 干渉縞

/// 干渉縞の設定（パネルごと。[`FigState`] に入れて並びと一緒に保存する）
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct FringeCfg {
    pub on: bool,
    /// OPD にかける数（ダブルパスは 2）
    pub scale: f64,
    /// 傾きの縞の数（瞳の直径あたり）
    pub xtilt: f64,
    pub ytilt: f64,
}

impl Default for FringeCfg {
    fn default() -> Self {
        FringeCfg {
            on: false,
            scale: 1.0,
            xtilt: 0.0,
            ytilt: 0.0,
        }
    }
}

/// 参照球との干渉縞（[`Grid::interferogram`]、OpticStudio の Interferogram）
pub(crate) fn interferogram(g: &Grid, f: &FringeCfg) -> Grid {
    g.interferogram(f.scale, f.xtilt, f.ytilt)
}

#[cfg(test)]
#[path = "figures_tests.rs"]
mod tests;
