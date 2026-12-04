//! 解析の図: 図の記述（[`crate::figure_view`]）を描く解析のほか、干渉・POP・像の模擬・非順次の手書きの図。
//! スポット図は plots.rs。拡張の解析の図は登録した関数（[`crate::ext`]）で描く。
//!
//! 図はすべて serve の analyze の JSON から描く（波面は `map` を足して頼む: [`figure_params`]）。
//! 干渉縞は波面の格子から GUI で求める（参照球との干渉、OpticStudio の Interferogram の式）。

use egui::{Color32, ColorImage, RichText, TextureHandle, TextureOptions, Ui};
use egui_plot::{Plot, PlotImage, PlotPoint};
use lensbench_analysis::Typed;
use serde_json::{json, Map, Value};

use crate::figures_pop::pop;
use crate::i18n::{tr, trf};
use crate::plots::fmt_sig;
use crate::theme;

/// 図を描ける解析（スポット・回折 MTF を含む）
pub(crate) fn has_figure(cmd: &str) -> bool {
    if let Some(a) = crate::ext::get(cmd) {
        return a.figure.is_some();
    }
    if crate::figure_view::has_figure(cmd) {
        return true;
    }
    const OWN: &str = "spot interference pop pop-beam image-sim nsc pst";
    let mods = [crate::figures_aber::CMDS, crate::figures_pol::CMDS];
    OWN.split_whitespace().any(|c| c == cmd) || mods.iter().any(|c| c.contains(&cmd))
}

/// 図に要る引数（figure のとき）と、省けない引数の既定を足す（利用者が与えた引数はそのまま）。
/// cutoff は主波長の遮断周波数 [cycles/mm]
pub(crate) fn figure_params(
    cmd: &str,
    m: &mut Map<String, Value>,
    cutoff: Option<f64>,
    figure: bool,
) {
    if let Some(f) = crate::ext::get(cmd).and_then(|a| a.figure_params) {
        f(m, figure);
        return;
    }
    if figure {
        if let Some(d) = lensbench_engine::analyses().get(cmd) {
            d.figure_params(m);
        }
    }
    match cmd {
        "interference" | "pop" | "pop-beam" | "image-sim" if figure => {
            m.entry("grid").or_insert(json!(true));
        }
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

/// 図を描く。描けない結果なら false（呼び手が表で見せる）。gen は結果の世代（届くたびに変わる）
pub(crate) fn show(
    ui: &mut Ui,
    id: u64,
    gen: u64,
    cmd: &str,
    out: Out<'_>,
    prev: Option<Out<'_>>,
    st: &mut FigState,
) -> bool {
    let v = out.v;
    if let Some(a) = crate::ext::get(cmd) {
        return a.figure.is_some_and(|f| f(ui, id, v));
    }
    // 図の記述を作る解析（折れ線の図）は記述を描くだけ（レポート・CLI の --plot と同じ記述）
    if crate::figure_view::has_figure(cmd) {
        return crate::figure_view::show(ui, id, gen, cmd, out, prev, st);
    }
    if let Some(shown) = crate::figures_aber::show(ui, id, gen, cmd, out)
        .or_else(|| crate::figures_pol::show(ui, id, gen, cmd, out))
    {
        return shown;
    }
    match cmd {
        "mech-check" => crate::mech_table::show(ui, id, v),
        "interference" => interference(ui, id, v),
        "pop" | "pop-beam" => pop(ui, id, gen, v),
        "image-sim" => image_sim(ui, id, gen, v),
        "nsc" => crate::nsc_view::show(ui, id, gen, v, &mut st.nsc),
        "pst" => crate::pst_view::show(ui, id, v, &mut st.nsc.pst_angle),
        _ => false,
    }
}

// ------------------------------------------------------------------------------------- 色の表

/// 色の表（図の記述と同じ表: GUI・SVG で同じ色）
pub use lensbench_analysis::figure::Colormap as Cmap;

/// t（0〜1）の色
pub fn cmap(c: Cmap, t: f64) -> Color32 {
    let [r, g, b] = c.rgb(t);
    Color32::from_rgb(r, g, b)
}

/// 2 次元の値の格子（行 0 が上 = +y）。NaN は透明
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub w: usize,
    pub h: usize,
    pub v: Vec<f64>,
    /// 図の座標の範囲 [x0, x1, y0, y1]（画素の端）
    pub extent: [f64; 4],
}

impl Grid {
    /// 有限な値の最小・最大
    pub fn range(&self) -> Option<(f64, f64)> {
        let mut r: Option<(f64, f64)> = None;
        for &x in self.v.iter().filter(|x| x.is_finite()) {
            r = Some(r.map_or((x, x), |(a, b)| (a.min(x), b.max(x))));
        }
        r
    }

    /// 図の座標 (x, y) の値
    pub fn at(&self, x: f64, y: f64) -> Option<f64> {
        let [x0, x1, y0, y1] = self.extent;
        let ix = ((x - x0) / (x1 - x0) * self.w as f64).floor();
        let iy = ((y1 - y) / (y1 - y0) * self.h as f64).floor();
        if ix < 0.0 || iy < 0.0 || ix >= self.w as f64 || iy >= self.h as f64 {
            return None;
        }
        let v = self.v[iy as usize * self.w + ix as usize];
        v.is_finite().then_some(v)
    }

    fn image(&self, c: Cmap, lo: f64, hi: f64) -> ColorImage {
        let span = if hi > lo { hi - lo } else { 1.0 };
        let px: Vec<Color32> = self
            .v
            .iter()
            .map(|&x| {
                if x.is_finite() {
                    cmap(c, (x - lo) / span)
                } else {
                    Color32::TRANSPARENT
                }
            })
            .collect();
        ColorImage::new([self.w, self.h], px)
    }

    /// 値を k 倍の細かさに双一次で補間する（4 つの隣が有限な所だけ。干渉縞を滑らかに）
    pub fn upsample(&self, k: usize) -> Grid {
        if k <= 1 || self.w < 2 || self.h < 2 {
            return self.clone();
        }
        let (w, h) = (self.w * k, self.h * k);
        let mut v = vec![f64::NAN; w * h];
        let g = |x: usize, y: usize| self.v[y * self.w + x];
        for oy in 0..h {
            // 画素の中心の位置（元の画素の単位）
            let fy = ((oy as f64 + 0.5) / k as f64 - 0.5).clamp(0.0, (self.h - 1) as f64);
            let y0 = (fy.floor() as usize).min(self.h - 2);
            let ty = fy - y0 as f64;
            for ox in 0..w {
                let fx = ((ox as f64 + 0.5) / k as f64 - 0.5).clamp(0.0, (self.w - 1) as f64);
                let x0 = (fx.floor() as usize).min(self.w - 2);
                let tx = fx - x0 as f64;
                let near = g(
                    (fx.round() as usize).min(self.w - 1),
                    (fy.round() as usize).min(self.h - 1),
                );
                if !near.is_finite() {
                    continue;
                }
                let q = [g(x0, y0), g(x0 + 1, y0), g(x0, y0 + 1), g(x0 + 1, y0 + 1)];
                v[oy * w + ox] = if q.iter().all(|x| x.is_finite()) {
                    (q[0] * (1.0 - tx) + q[1] * tx) * (1.0 - ty)
                        + (q[2] * (1.0 - tx) + q[3] * tx) * ty
                } else {
                    near
                };
            }
        }
        Grid {
            w,
            h,
            v,
            extent: self.extent,
        }
    }
}

/// 格子を色の図で描く（軸・拡大・ホバーで値）。lo・hi は色の範囲
#[allow(clippy::too_many_arguments)]
pub fn heatmap(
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
    // 毎フレーム全画素を通すので、SipHash ではなく 64 ビットずつ混ぜる軽いもの
    let key = {
        let mix = |h: u64, x: u64| (h.rotate_left(5) ^ x).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
        let mut h = 0u64;
        for x in &g.v {
            h = mix(h, x.to_bits());
        }
        for x in [g.w as u64, g.h as u64, c as u64, lo.to_bits(), hi.to_bits()] {
            h = mix(h, x);
        }
        h
    };
    let tex = ui
        .ctx()
        .data_mut(|d| d.get_temp::<(u64, TextureHandle)>(id));
    let tex = match tex {
        Some((k, t)) if k == key => t,
        _ => {
            let t = ui.ctx().load_texture(
                format!("fig-{:?}", id),
                g.image(c, lo, hi),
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
        crate::plot_tools::nav(ui, plot, !square, |p| {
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
        let n = 32;
        for k in 0..n {
            let t0 = k as f32 / n as f32;
            let t1 = (k + 1) as f32 / n as f32;
            let rr = egui::Rect::from_min_max(
                egui::pos2(r.rect.left(), r.rect.bottom() - t1 * bh),
                egui::pos2(r.rect.right(), r.rect.bottom() - t0 * bh),
            );
            painter.rect_filled(rr, 0.0, cmap(c, (t0 + t1) as f64 / 2.0));
        }
        painter.rect_stroke(
            r.rect,
            0.0,
            (0.5, vis.widgets.noninteractive.bg_stroke.color),
            egui::StrokeKind::Inside,
        );
        ui.label(RichText::new(fmt_sig(lo, 3)).small().monospace());
    });
}

/// 図の高さ（パネルの残りから）
pub fn fig_height(ui: &Ui, reserve: f32) -> f32 {
    (ui.available_height() - reserve).clamp(160.0, 560.0)
}

/// 数の並び（数でない要素は NaN）
pub fn f64s(v: &Value) -> Vec<f64> {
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

/// 視野の選び（全視野の結果のとき）。選んだ項目の位置を返す。選びは画面の一時データに持つ
/// （拡張の解析の図から）
pub fn pick_field(ui: &mut Ui, id: u64, what: &str, items: &[Value]) -> usize {
    let key = ui.make_persistent_id(("fig-field", id, what));
    let mut k: usize = ui.ctx().data_mut(|d| *d.get_temp_mut_or(key, 0usize));
    let fields: Vec<usize> = items
        .iter()
        .enumerate()
        .map(|(i, it)| it["field"].as_u64().map_or(i + 1, |f| f as usize))
        .collect();
    pick_in(ui, &mut k, &fields);
    ui.ctx().data_mut(|d| d.insert_temp(key, k));
    k
}

/// 視野の選び（k を書き換える。範囲の外なら 0 に戻す）。fields は項目ごとの視野の番号
fn pick_in(ui: &mut Ui, k: &mut usize, fields: &[usize]) {
    let fname = crate::plots::field_namer(ui);
    if *k >= fields.len() {
        *k = 0;
    }
    if fields.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            for (i, &f) in fields.iter().enumerate() {
                ui.selectable_value(k, i, fname(f));
            }
        });
    }
}

/// 小さい薄い字
pub fn weak(ui: &Ui, s: impl Into<String>) -> RichText {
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

/// 参照球との干渉縞: Δ = scale·W + (xtilt·px + ytilt·py)/2、I = (1 + cos 2πΔ)/2（OpticStudio の Interferogram）
pub(crate) fn interferogram(g: &Grid, f: &FringeCfg) -> Grid {
    let [x0, x1, y0, y1] = g.extent;
    let mut out = g.clone();
    for iy in 0..g.h {
        let py = y1 - (iy as f64 + 0.5) / g.h as f64 * (y1 - y0);
        for ix in 0..g.w {
            let px = x0 + (ix as f64 + 0.5) / g.w as f64 * (x1 - x0);
            let w = g.v[iy * g.w + ix];
            out.v[iy * g.w + ix] = if w.is_finite() {
                let d = f.scale * w + (f.xtilt * px + f.ytilt * py) / 2.0;
                0.5 * (1.0 + (std::f64::consts::TAU * d).cos())
            } else {
                f64::NAN
            };
        }
    }
    out
}

// ------------------------------------------------------------------------------------- 干渉（interference・拡張の干渉の図）

/// 干渉の JSON（interference と同じ形: nx・ny・grid（番号 j·nx + i、j = 0 が下）・mode・pupil_min・pupil_step・
/// top_left_pixel_center_mm・pixel_mm）から格子を作る（行 0 = 上）。座標は mm（瞳上の縞は正規化瞳座標）
pub fn interference_grid(v: &Value) -> Option<Grid> {
    let nx = v["nx"].as_u64()? as usize;
    let ny = v["ny"].as_u64()? as usize;
    let g = f64s(&v["grid"]);
    if nx == 0 || ny == 0 || g.len() != nx * ny {
        return None;
    }
    let mut out = Vec::with_capacity(nx * ny);
    for j in (0..ny).rev() {
        out.extend_from_slice(&g[j * nx..(j + 1) * nx]);
    }
    // 左上の画素の中心と間隔
    let (x0, ytop, d) = if v["mode"].as_str() == Some("pupil") {
        let p0 = v["pupil_min"].as_f64()?;
        let d = v["pupil_step"].as_f64()?;
        (p0, p0 + (ny as f64 - 1.0) * d, d)
    } else {
        let tl = &v["top_left_pixel_center_mm"];
        (tl[0].as_f64()?, tl[1].as_f64()?, v["pixel_mm"].as_f64()?)
    };
    Some(Grid {
        w: nx,
        h: ny,
        v: out,
        extent: [
            x0 - d / 2.0,
            x0 + (nx as f64 - 0.5) * d,
            ytop - (ny as f64 - 0.5) * d,
            ytop + d / 2.0,
        ],
    })
}

/// 量の色の表（符号のある量は青→赤、縞の強度は白黒、ほかは紺→黄）。gray_intensity は quantity が intensity
/// のとき白黒にするか（interference）。quantity を書かない結果は強度で白黒
fn interference_cmap(v: &Value, gray_intensity: bool) -> Cmap {
    let q = v["quantity"].as_str().unwrap_or("intensity");
    match q {
        "opd" | "gd" | "delta" | "aolp" | "chi" => Cmap::CoolWarm,
        "intensity" if gray_intensity || v["quantity"].is_null() => Cmap::Gray,
        _ => Cmap::Viridis,
    }
}

fn interference(ui: &mut Ui, id: u64, v: &Value) -> bool {
    let n = |k: &str| fmt_sig(v[k].as_f64().unwrap_or(f64::NAN), 3);
    let q = v["quantity"].as_str().unwrap_or("intensity");
    let info = if v["mode"].as_str() == Some("pupil") {
        trf(
            "{} · pupil · P-V {} · RMS {} waves",
            &[&q, &n("pv_waves"), &n("rms_waves")],
        )
    } else {
        trf(
            "{} · detector · mean visibility {}",
            &[&q, &n("visibility_mean")],
        )
    };
    interference_view(ui, ("interference", id), v, &info, true)
}

/// 干渉の図（[`interference_grid`] の形の JSON）。info は図の上の説明、gray_intensity は強度を白黒にするか。
/// 格子が無ければ false
pub fn interference_view(
    ui: &mut Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    v: &Value,
    info: &str,
    gray_intensity: bool,
) -> bool {
    let Some(g) = interference_grid(v) else {
        return false;
    };
    let q = v["quantity"].as_str().unwrap_or("intensity").to_string();
    ui.label(weak(ui, info)).on_hover_text(tr(
        "Set the quantity, configurations, delay and so on in ⚙ Settings (same arguments as the CLI subcommand)",
    ));
    let (lo, hi) = g.range().unwrap_or((0.0, 1.0));
    let c = interference_cmap(v, gray_intensity);
    let (lo, hi) = if c == Cmap::CoolWarm {
        let m = lo.abs().max(hi.abs());
        (-m, m)
    } else if c == Cmap::Gray && lo >= 0.0 {
        (0.0, hi.max(1e-300))
    } else {
        (lo, hi)
    };
    let pupil = v["mode"].as_str() == Some("pupil");
    let (xl, yl) = if pupil {
        (tr("Pupil x"), tr("Pupil y"))
    } else {
        ("x [mm]", "y [mm]")
    };
    let h = fig_height(ui, 8.0);
    heatmap(ui, ("ifr", salt), &g, c, lo, hi, (xl, yl, &q), h);
    true
}

#[cfg(test)]
#[path = "figures_tests.rs"]
mod tests;

/// 像の模擬の像（検出器の画素、1 で白。グレーは値も読める、RGB はそのまま色に）
fn image_sim(ui: &mut Ui, id: u64, gen: u64, v: &Value) -> bool {
    let (w, h) = (
        v["width"].as_u64().unwrap_or(0) as usize,
        v["height"].as_u64().unwrap_or(0) as usize,
    );
    let ch: Vec<Vec<f64>> = v["image"]
        .as_array()
        .map(|a| a.iter().map(f64s).collect())
        .unwrap_or_default();
    if w == 0 || ch.is_empty() || ch.iter().any(|c| c.len() != w * h) {
        return false;
    }
    let px = v["pixel"].as_f64().unwrap_or(1.0);
    let c = f64s(&v["center"]);
    let (cx, cy) = (
        c.first().copied().unwrap_or(0.0),
        c.get(1).copied().unwrap_or(0.0),
    );
    let (hw, hh) = (w as f64 * px / 2.0, h as f64 * px / 2.0);
    let extent = [cx - hw, cx + hw, cy - hh, cy + hh];
    let height = (ui.available_height() * 0.8).clamp(200.0, 720.0);
    if ch.len() == 1 {
        let g = Grid {
            w,
            h,
            v: ch[0].clone(),
            extent,
        };
        heatmap(
            ui,
            ("image-sim", id),
            &g,
            Cmap::Gray,
            0.0,
            1.0,
            ("x", "y", tr("Brightness")),
            height,
        );
        return true;
    }
    let tex = memo(ui, ("image-sim-rgb", id), gen, || {
        let u = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        let pixels = (0..w * h)
            .map(|k| Color32::from_rgb(u(ch[0][k]), u(ch[1][k]), u(ch[2][k])))
            .collect();
        ui.ctx().load_texture(
            format!("image-sim-{id}"),
            ColorImage::new([w, h], pixels),
            TextureOptions::NEAREST,
        )
    });
    let plot = Plot::new(("image-sim-plot", id))
        .data_aspect(1.0)
        .height(height)
        .show_grid(false);
    crate::plot_tools::nav(ui, plot, false, |p| {
        p.image(PlotImage::new(
            "",
            tex.id(),
            PlotPoint::new(cx, cy),
            [(2.0 * hw) as f32, (2.0 * hh) as f32],
        ));
    });
    true
}
