//! 解析の図（の一部）: スポット図（視野ごとの光線の点）と MTF の曲線。前の結果（値を変える前）も薄く重ねる。
//! ほかの解析の図は figures.rs。

use egui::{Color32, RichText, Sense, Ui};
use egui_plot::{Line, LineStyle, Plot};
use lensbench_analysis::defs::{GeoMtfOut, MtfOut, MtfRow, SpotOut};

use crate::figures::Out;

use crate::i18n::{tr, trf};
use crate::json_view::fmt_num;
use crate::theme;

/// スポット図の光線の点（1 視野・1 波長）
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct SpotRays {
    /// 視野の番号（1 始まり）
    pub field: usize,
    /// 波長の番号（1 始まり）
    pub wave: usize,
    /// 像面の局所座標 [レンズの単位]（通った光線だけ）
    pub x: Vec<f64>,
    pub y: Vec<f64>,
}

/// 瞳の点（同心円。中心と、k 番目の輪に 6k 点）。最初の点は主光線（0, 0）
pub(crate) fn pupil_grid(rings: usize) -> (Vec<f64>, Vec<f64>) {
    let mut px = vec![0.0];
    let mut py = vec![0.0];
    for k in 1..=rings {
        let r = k as f64 / rings as f64;
        let n = 6 * k;
        for j in 0..n {
            let a = std::f64::consts::TAU * j as f64 / n as f64;
            px.push(r * a.cos());
            py.push(r * a.sin());
        }
    }
    (px, py)
}

/// trace の結果（配列）から通った光線の点を取る
pub(crate) fn rays_from(field: usize, wave: usize, arrays: &[(String, Vec<f64>)]) -> SpotRays {
    let get = |k: &str| {
        arrays
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.as_slice())
            .unwrap_or(&[])
    };
    let (x, y, err, vig) = (get("x"), get("y"), get("err"), get("vig"));
    let mut r = SpotRays {
        field,
        wave,
        ..Default::default()
    };
    for i in 0..x.len().min(y.len()) {
        let ok =
            err.get(i).copied().unwrap_or(0.0) == 0.0 && vig.get(i).copied().unwrap_or(0.0) == 0.0;
        if ok && x[i].is_finite() && y[i].is_finite() {
            r.x.push(x[i]);
            r.y.push(y[i]);
        }
    }
    r
}

/// 図に要る系の値
pub(crate) struct SysInfo<'a> {
    pub waves_um: &'a [f64],
    pub primary: usize,
    pub wfno: Option<f64>,
}

fn spot_rms(v: &SpotOut, field: usize) -> Option<f64> {
    let r = v.spot.iter().find(|s| s.field == field)?.rms_centroid;
    r.is_finite().then_some(r)
}

fn delta_text(vis: &egui::Visuals, now: f64, prev: Option<f64>) -> Option<(String, Color32)> {
    let p = prev?;
    let d = now - p;
    if d.abs() < 1e-12 * now.abs().max(1e-300) {
        return None;
    }
    let col = if d < 0.0 {
        theme::better(vis)
    } else {
        theme::worse(vis)
    };
    Some((
        format!("{}{}", if d > 0.0 { "+" } else { "" }, fmt_sig(d, 3)),
        col,
    ))
}

/// 有効数字 n 桁
pub fn fmt_sig(x: f64, n: i32) -> String {
    if x == 0.0 || !x.is_finite() {
        return fmt_num(x);
    }
    let e = x.abs().log10().floor() as i32;
    let k = 10f64.powi(n - 1 - e);
    fmt_num((x * k).round() / k)
}

/// スポット図の拡大・移動を 1 つの枠の操作で更新する。`s0` は倍率 1 の px/µm
fn spot_view(
    ui: &Ui,
    resp: &egui::Response,
    view: (f32, egui::Vec2),
    s0: f32,
) -> (f32, egui::Vec2) {
    let opts = crate::widgets::NavOpts {
        left_pans: true,
        ..crate::widgets::NavOpts::FIGURE
    };
    let pz = crate::widgets::pan_zoom(ui, resp, opts);
    let mut shown = view;
    if crate::widgets::fig_nav::history(ui, resp, &pz, &mut shown) {
        return shown;
    }
    if pz.reset {
        return (1.0, egui::Vec2::ZERO);
    }
    let (mut z, mut off) = view;
    // 画面の px の差を µm に（y は上が正）
    let to_um = |v: egui::Vec2, z: f32| egui::vec2(v.x, -v.y) / (s0 * z);
    off -= to_um(pz.pan, z);
    if let Some(p) = pz.at {
        let d = p - resp.rect.center();
        let under = off + to_um(d, z);
        z = (z * pz.zoom).clamp(1.0, 1e4);
        off = under - to_um(d, z);
    }
    if z <= 1.0 + 1e-4 {
        off = egui::Vec2::ZERO;
    }
    (z, off)
}

/// スポット図。点は µm、中心は各視野の主波長の重心（無ければ全体の重心）
/// 視野の番号（昇順）・視野ごとの中心・全視野で共通の縮尺（中心からの最大の距離 mm）
fn spot_scale(rays: &[SpotRays], primary: usize) -> (Vec<usize>, Vec<(f64, f64)>, f64) {
    let mut fields: Vec<usize> = rays.iter().map(|r| r.field).collect();
    fields.sort();
    fields.dedup();
    // 視野ごとの中心と、全視野で共通の縮尺
    let centers: Vec<(f64, f64)> = fields
        .iter()
        .map(|&f| {
            let pick = |only_primary: bool| {
                let (mut sx, mut sy, mut n) = (0.0, 0.0, 0usize);
                for r in rays
                    .iter()
                    .filter(|r| r.field == f && (!only_primary || r.wave == primary))
                {
                    for i in 0..r.x.len() {
                        sx += r.x[i];
                        sy += r.y[i];
                        n += 1;
                    }
                }
                (n > 0).then(|| (sx / n as f64, sy / n as f64))
            };
            pick(true).or_else(|| pick(false)).unwrap_or((0.0, 0.0))
        })
        .collect();
    let mut rmax: f64 = 0.0;
    for r in rays {
        let c = centers[fields.iter().position(|&f| f == r.field).unwrap()];
        for i in 0..r.x.len() {
            rmax = rmax.max(((r.x[i] - c.0).powi(2) + (r.y[i] - c.1).powi(2)).sqrt());
        }
    }
    (fields, centers, rmax)
}

/// スポット図の枠どうしの間
const SPOT_GAP: f32 = 8.0;

/// スポット図の列の数と枠の一辺。幅 w・高さ h に n 個の枠が入る中で枠がいちばん大きくなる列の数を選ぶ。
/// 枠の下には縮尺など（below）と名前の行（高さ line）。名前の行は幅 label_w で、枠より広ければ 2 行に折り返す。
/// 枠は 260 まで、狭すぎるときは 60 を下限にしてはみ出す
fn spot_grid(n: usize, w: f32, h: f32, below: f32, line: f32, label_w: f32) -> (usize, f32) {
    let n = n.max(1);
    if !h.is_finite() {
        // 高さの決まらない所では幅だけで決める
        let cols = ((w / 150.0).floor() as usize).clamp(1, n);
        let c = (w - SPOT_GAP * (cols as f32 - 1.0)) / cols as f32;
        return (cols, c.clamp(60.0, 260.0));
    }
    let mut best = (1, f32::MIN);
    for cols in 1..=n {
        let rows = n.div_ceil(cols) as f32;
        let cw = (w - SPOT_GAP * (cols as f32 - 1.0)) / cols as f32;
        let fit = |lines: f32| {
            let ch = (h - (below + line * lines + SPOT_GAP) * rows) / rows;
            cw.min(ch).min(260.0)
        };
        let c1 = fit(1.0);
        let c = if c1 >= label_w { c1 } else { fit(2.0) };
        if c > best.1 + 0.5 {
            best = (cols, c);
        }
    }
    (best.0, best.1.max(60.0))
}

/// スポット図。rays_gen は光線の世代（届くたびに変わる。中心・縮尺はそのときだけ求める）
pub(crate) fn spot(
    ui: &mut Ui,
    rays: &[SpotRays],
    rays_gen: u64,
    result: Option<&SpotOut>,
    prev: Option<&SpotOut>,
    sys: &SysInfo,
    st: &mut crate::figures::FigState,
) {
    let scale = crate::figures::memo(ui, ("spot-scale", sys.primary), rays_gen, || {
        spot_scale(rays, sys.primary)
    });
    let (fields, centers, rmax) = (&scale.0, &scale.1, scale.2);
    if fields.is_empty() {
        ui.weak(tr("Tracing rays…"));
        return;
    }
    let airy_um = sys.wfno.map(|f| {
        1.22 * sys
            .waves_um
            .get(sys.primary.saturating_sub(1))
            .copied()
            .unwrap_or(0.55)
            * f
    });
    // 枠の幅（µm）は OpticStudio の Scale と同じ: 指定（spot_bar）があればその長さ、無ければ点と Airy 円が入る
    // きりのよい長さ（1・2・5×10^n）。枠の下の縮尺は倍率 1 のとき枠の幅
    let fit_um = (rmax * 1e3).max(airy_um.unwrap_or(0.0)).max(1e-3) * 2.3;
    let box_um = if st.spot_bar > 0.0 {
        st.spot_bar
    } else {
        crate::widgets::scale_bar::nice_up(fit_um * 1e-3).map_or(fit_um, |mm| mm * 1e3)
    };
    let half_um = box_um / 2.0;
    let n = fields.len();
    // 枠を並べる幅は上の行（凡例など）で広がる前の幅
    let avail_w = ui.available_width();
    let vis = ui.visuals().clone();
    // 拡大・移動（全視野で共通。倍率と中心のずれ µm）。ホイール＝拡大、右・中ドラッグ＝移動、
    // ダブルクリック・Home＝全体
    let mut view: (f32, egui::Vec2) = (st.spot_zoom, egui::Vec2::from(st.spot_pan));
    // 狭いパネルでは折り返す（横にはみ出すと枠を並べる幅も広がる）
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(trf(
                "Half width of a box {} µm",
                &[&fmt_sig(half_um / view.0 as f64, 3)],
            ))
            .small()
            .color(theme::weak_text(&vis)),
        );
        // 枠の幅（＝枠の下の縮尺の長さ、0 は自動）
        let lbl = ui.label(
            RichText::new(tr("Box width"))
                .small()
                .color(theme::weak_text(&vis)),
        );
        ui.add(
            crate::widgets::Num::new(&mut st.spot_bar)
                .range(0.0..=1e6)
                .custom_formatter(|v, _| {
                    if v <= 0.0 {
                        tr("Auto").to_string()
                    } else {
                        format!("{} µm", fmt_sig(v, 6))
                    }
                })
                // 「40 µm」も「40」も読む。数でなければ（「自動」など）0＝自動
                .custom_parser(|t| {
                    Some(
                        t.trim()
                            .trim_end_matches("µm")
                            .trim()
                            .parse::<f64>()
                            .unwrap_or(0.0),
                    )
                }),
        )
        .on_hover_text(tr("Width of each box and length of the scale bar below it (0: automatic), like Scale in OpticStudio")).labelled_by(lbl.id);
        if let Some(a) = airy_um {
            ui.label(
                RichText::new(trf("Dashed circle: Airy radius {} µm", &[&fmt_sig(a, 3)]))
                    .small()
                    .color(theme::weak_text(&vis)),
            );
        }
        // 波長の凡例
        let mut waves: Vec<usize> = rays.iter().map(|r| r.wave).collect();
        waves.sort();
        waves.dedup();
        for w in waves {
            let um = sys.waves_um.get(w - 1).copied().unwrap_or(0.55);
            ui.label(
                RichText::new(format!("● {} µm", fmt_num(um)))
                    .small()
                    .color(theme::wave_color(um)),
            );
        }
    });
    // 枠の大きさは残りの幅と高さの両方に合わせ、全視野の枠・縮尺・名前が見えるようにする
    // （枠の上のホイールは拡大なので、はみ出すと下の視野へスクロールしにくい）
    let sp = ui.spacing().clone();
    // 枠の下の縮尺の高さは字体から（決め打ちだと日本語の字体で文字の上が切れた）
    let bar_h = crate::widgets::scale_bar::height(ui.ctx()) + 1.0;
    let below = bar_h + 2.0 * sp.item_spacing.y;
    let line = sp
        .interact_size
        .y
        .max(ui.text_style_height(&egui::TextStyle::Body))
        + sp.item_spacing.y;
    // 名前の行（視野の名前と RMS）のいちばん広い幅
    let namer = field_namer(ui);
    let body = egui::TextStyle::Body.resolve(ui.style());
    let mono = egui::TextStyle::Monospace.resolve(ui.style());
    let smallf = egui::TextStyle::Small.resolve(ui.style());
    let label_w = ui.fonts_mut(|fo| {
        let mut w = |t: String, f: &egui::FontId| {
            fo.layout_no_wrap(t, f.clone(), egui::Color32::WHITE)
                .size()
                .x
        };
        fields
            .iter()
            .map(|&f| {
                let rms = result.and_then(|r| spot_rms(r, f)).map_or(0.0, |r| {
                    // 前との差の表示も同じ行に並ぶ
                    let d = delta_text(
                        &vis,
                        r * 1e3,
                        prev.and_then(|p| spot_rms(p, f)).map(|x| x * 1e3),
                    )
                    .map_or(0.0, |(t, _)| sp.item_spacing.x + w(t, &smallf));
                    sp.item_spacing.x + w(format!("RMS {} µm", fmt_sig(r * 1e3, 3)), &mono) + d
                });
                w(namer(f), &body) + rms
            })
            .fold(0.0f32, f32::max)
    });
    let (cols, cell) = spot_grid(n, avail_w, ui.available_height(), below, line, label_w);
    // 名前の行が枠に収まらなければ、視野の名前と RMS を 2 行に分ける
    let two_lines = cell < label_w;
    let small = ui.text_style_height(&egui::TextStyle::Small);
    egui::Grid::new(ui.next_auto_id())
        .spacing([SPOT_GAP, SPOT_GAP])
        .show(ui, |ui| {
            for (k, &f) in fields.iter().enumerate() {
                ui.vertical(|ui| {
                    // 名前の行が枠より広ければ折り返す（列の幅を枠に揃える）
                    ui.set_max_width(cell);
                    let (resp, painter) =
                        ui.allocate_painter(egui::vec2(cell, cell), Sense::click_and_drag());
                    // 名前の関数は Context を握ったまま呼ばれるので、中で ui・ctx を読まない（読むと止まる）
                    let fname = field_namer(ui)(f);
                    crate::widgets::name_figure(&resp, || trf("Spot diagram, {}", &[&fname]));
                    let rect = resp.rect;
                    painter.rect_filled(rect, 8.0, vis.extreme_bg_color);
                    let painter = painter.with_clip_rect(rect.intersect(ui.clip_rect()));
                    let s0 = (cell / 2.0 - 4.0) / half_um as f32;
                    view = spot_view(ui, &resp, view, s0);
                    let s = s0 * view.0;
                    // 拡大の中心（重心から view.1 µm ずれた所）を枠の中央に
                    let c = rect.center() - egui::vec2(view.1.x, -view.1.y) * s;
                    let grid = vis.widgets.noninteractive.bg_stroke.color;
                    painter.line_segment(
                        [
                            egui::pos2(rect.left() + 4.0, c.y),
                            egui::pos2(rect.right() - 4.0, c.y),
                        ],
                        (0.5, grid),
                    );
                    painter.line_segment(
                        [
                            egui::pos2(c.x, rect.top() + 4.0),
                            egui::pos2(c.x, rect.bottom() - 4.0),
                        ],
                        (0.5, grid),
                    );
                    if let Some(a) = airy_um {
                        let pts: Vec<egui::Pos2> = (0..=48)
                            .map(|j| {
                                let t = std::f32::consts::TAU * j as f32 / 48.0;
                                c + egui::vec2(t.cos(), t.sin()) * a as f32 * s
                            })
                            .collect();
                        painter.add(egui::Shape::dashed_line(
                            &pts,
                            (1.0, theme::weak_text(&vis).gamma_multiply(0.7)),
                            3.0,
                            3.0,
                        ));
                    }
                    let cc = centers[k];
                    for r in rays.iter().filter(|r| r.field == f) {
                        let col = theme::wave_color(
                            sys.waves_um.get(r.wave - 1).copied().unwrap_or(0.55),
                        );
                        for i in 0..r.x.len() {
                            let p = c + egui::vec2(
                                ((r.x[i] - cc.0) * 1e3) as f32 * s,
                                // 像の y は上が正
                                -((r.y[i] - cc.1) * 1e3) as f32 * s,
                            );
                            painter.circle_filled(p, 1.3, col);
                        }
                    }
                    crate::widgets::paint_zoom_tools(ui, &resp);
                    // 枠の下に縮尺（OpticStudio と同じく倍率 1 では枠の幅、拡大したら見えている幅までのきりのよい長さ）
                    let (br, bp) = ui.allocate_painter(egui::vec2(cell, bar_h), Sense::hover());
                    let at = br.rect.left_bottom() + egui::vec2(4.0, -1.0);
                    let al = egui::Align2::LEFT_BOTTOM;
                    let weak = theme::weak_text(&vis);
                    if (view.0 - 1.0).abs() < 1e-4 {
                        crate::widgets::scale_bar::draw_len(
                            &bp,
                            at,
                            al,
                            s as f64 * 1e3,
                            box_um * 1e-3,
                            weak,
                        );
                    } else {
                        crate::widgets::scale_bar::draw(
                            &bp,
                            at,
                            al,
                            s as f64 * 1e3,
                            cell - 8.0,
                            weak,
                        );
                    }
                    // 指した所の座標（重心から µm）
                    if let Some(p) = resp.hover_pos() {
                        let d = (p - c) / s;
                        resp.clone().on_hover_text_at_pointer(format!(
                            "x {} µm, y {} µm",
                            fmt_sig(d.x as f64, 3),
                            fmt_sig(-d.y as f64, 3)
                        ));
                    }
                    let rms_row = |ui: &mut Ui| {
                        if let Some(rms) = result.and_then(|r| spot_rms(r, f)) {
                            let um = rms * 1e3;
                            let t = RichText::new(format!("RMS {} µm", fmt_sig(um, 3))).monospace();
                            // 2 行に分けるほど狭いときは小さい字にして折り返しを避ける
                            ui.label(if two_lines { t.size(small) } else { t });
                            if let Some((t, col)) = delta_text(
                                &vis,
                                um,
                                prev.and_then(|p| spot_rms(p, f)).map(|x| x * 1e3),
                            ) {
                                ui.label(RichText::new(t).small().color(col))
                                    .on_hover_text(tr("Difference from before the change"));
                            }
                        }
                    };
                    let name = RichText::new(fname.as_str()).color(theme::weak_text(&vis));
                    if two_lines {
                        ui.label(name.small());
                        ui.horizontal_wrapped(rms_row);
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(name);
                            rms_row(ui);
                        });
                    }
                });
                if (k + 1) % cols == 0 {
                    ui.end_row();
                }
            }
        });
    (st.spot_zoom, st.spot_pan) = (view.0, view.1.into());
}

/// 視野の座標の文字の並び（画面の一時データの鍵。解析パネルが描く前に入れる）
pub(crate) const FIELD_LABELS: &str = "lensbench-field-labels";

/// 視野の名前「視野 2 (0, 14)」を作る関数（座標が分かれば添える）。視野の番号は 1 から
pub(crate) fn field_namer(ui: &Ui) -> impl Fn(usize) -> String {
    let coords: Vec<String> = ui
        .data(|d| d.get_temp(egui::Id::unique(FIELD_LABELS)))
        .unwrap_or_default();
    move |f| match f.checked_sub(1).and_then(|i| coords.get(i)) {
        Some(c) => trf("Field {} {}", &[&f, c]),
        None => trf("Field {}", &[&f]),
    }
}

/// MTF の図の縦軸（OTF の値の種類 part と位相の単位ごと）: (名前, 下限, 上限)。単位の無い出力は rad（0.14.0 まで）
pub(crate) fn otf_axis(
    part: lensbench_analysis::defs::OtfType,
    unit: Option<lensbench_analysis::defs::PhaseUnit>,
) -> (&'static str, f64, f64) {
    use lensbench_analysis::defs::{OtfType, PhaseUnit};
    match part {
        OtfType::Modulus => ("MTF", 0.0, 1.0),
        OtfType::Real => (tr("OTF real part"), -1.0, 1.0),
        OtfType::Imaginary => (tr("OTF imaginary part"), -1.0, 1.0),
        OtfType::Phase if unit == Some(PhaseUnit::Deg) => (tr("OTF phase [deg]"), -180.0, 180.0),
        OtfType::Phase => (
            tr("OTF phase [rad]"),
            -std::f64::consts::PI,
            std::f64::consts::PI,
        ),
        OtfType::Square => (tr("Square-wave MTF"), 0.0, 1.0),
    }
}

/// MTF の曲線（視野ごとに色、子午は実線・球欠は破線）。前の結果は薄い点線。描けなければ false
pub(crate) fn mtf(
    ui: &mut Ui,
    out: Out<'_>,
    prev: Option<Out<'_>>,
    id: u64,
    gen: u64,
    show_prev: &mut bool,
) -> bool {
    let Some(now) = out.get::<MtfOut>(ui, ("mtf", id, "now"), gen) else {
        return false;
    };
    let before = prev.and_then(|p| p.get::<MtfOut>(ui, ("mtf", id, "prev"), gen));
    let before = before.as_ref().map(|b| &b.mtf[..]);
    let ax = otf_axis(now.part, now.phase_unit);
    mtf_curves(
        ui,
        &now.mtf,
        &now.unit,
        before,
        id,
        gen,
        "mtf",
        show_prev,
        ax,
        now.diffraction_limit.as_ref(),
    );
    true
}

/// 幾何 MTF の曲線（[`mtf`] と同じ描き方）。描けなければ false
pub(crate) fn geo_mtf(
    ui: &mut Ui,
    out: Out<'_>,
    prev: Option<Out<'_>>,
    id: u64,
    gen: u64,
    show_prev: &mut bool,
) -> bool {
    let Some(now) = out.get::<GeoMtfOut>(ui, ("geo-mtf", id, "now"), gen) else {
        return false;
    };
    let before = prev.and_then(|p| p.get::<GeoMtfOut>(ui, ("geo-mtf", id, "prev"), gen));
    let before = before.as_ref().map(|b| &b.geometric_mtf[..]);
    mtf_curves(
        ui,
        &now.geometric_mtf,
        &now.unit,
        before,
        id,
        gen,
        "geometric_mtf",
        show_prev,
        otf_axis(Default::default(), None),
        None,
    );
    true
}

/// MTF の曲線（key は図の名前: 回折 MTF は mtf、幾何 MTF は geometric_mtf）。gen は結果の世代
/// （曲線はそのときだけ作る）
#[allow(clippy::too_many_arguments)]
fn mtf_curves(
    ui: &mut Ui,
    rows: &[MtfRow],
    unit: &str,
    prev: Option<&[MtfRow]>,
    id: u64,
    gen: u64,
    key: &str,
    show_prev: &mut bool,
    (ylabel, ylo, yhi): (&str, f64, f64),
    dl: Option<&lensbench_analysis::defs::MtfDiffLimit>,
) {
    let unit = unit.to_string();
    let lines = |rows: &[MtfRow]| -> Vec<(usize, &'static str, Vec<[f64; 2]>)> {
        let mut out = Vec::new();
        for c in rows {
            for (k, a) in [("tangential", &c.tangential), ("sagittal", &c.sagittal)] {
                // JSON に書けない値（NaN）は点にしない
                let pts: Vec<[f64; 2]> = c
                    .freqs
                    .iter()
                    .zip(a)
                    .filter(|(_, y)| y.is_finite())
                    .map(|(x, y)| [*x, *y])
                    .collect();
                out.push((c.field, k, pts));
            }
        }
        out
    };
    let both = crate::figures::memo(ui, ("mtf-lines", key, id), gen, || {
        (lines(rows), prev.map(lines).unwrap_or_default())
    });
    let (now, prev_lines) = (&both.0, &both.1);
    // 前の結果（点線）は出すかを選べる。出すときも今の結果の周波数の範囲で切る（軸を引き伸ばさない）
    let xmax = now
        .iter()
        .flat_map(|(_, _, p)| p.iter().map(|q| q[0]))
        .filter(|x| x.is_finite())
        .fold(f64::NEG_INFINITY, f64::max);
    let before: Vec<(usize, &str, Vec<[f64; 2]>)> = if *show_prev {
        prev_lines
            .iter()
            .map(|(f, k, p)| {
                (
                    *f,
                    *k,
                    p.iter()
                        .copied()
                        .filter(|q| q[0] <= xmax * (1.0 + 1e-9))
                        .collect(),
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut fields: Vec<usize> = now.iter().map(|x| x.0).collect();
    fields.dedup();
    let has_prev = prev.is_some();
    // 凡例は図の外（下）に、線の見本と視野の値で。順は視野 → 子午・球欠に固定。凡例の行の分を引く
    // （引かないと凡例がパネルの下に押し出されて見えない）
    let row = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    let legend_h = row * if has_prev { 2.0 } else { 1.0 };
    let plot = Plot::new((key, id))
        .include_y(ylo)
        .include_y(yhi)
        .include_x(0.0)
        .height({
            let h = ui.available_height() - legend_h;
            if h.is_finite() {
                h.max(80.0)
            } else {
                300.0
            }
        })
        .x_axis_label(unit.clone())
        .y_axis_label(ylabel);
    let field_label = field_namer(ui);
    // 回折限界（mtf の show_diff_limit）は弱い色で、子午は実線・球欠は破線
    let dl_color = theme::weak_text(ui.visuals());
    let dl_lines: Vec<(bool, Vec<[f64; 2]>)> = dl
        .map(|d| {
            [(true, &d.tangential), (false, &d.sagittal)]
                .into_iter()
                .map(|(t, a)| {
                    (
                        t,
                        d.freqs
                            .iter()
                            .zip(a)
                            .filter(|(_, y)| y.is_finite())
                            .map(|(x, y)| [*x, *y])
                            .collect(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    crate::plot_tools::show(ui, plot, &unit, |p, reg| {
        for (t, pts) in &dl_lines {
            let name = if *t {
                tr("Diffraction limit tangential")
            } else {
                tr("Diffraction limit sagittal")
            };
            reg.push(crate::plot_tools::Series::new(
                name.to_string(),
                dl_color,
                pts,
            ));
            p.line(
                Line::new("", pts.clone())
                    .color(dl_color)
                    .style(if *t {
                        LineStyle::Solid
                    } else {
                        LineStyle::Dashed { length: 6.0 }
                    })
                    .width(1.2_f32),
            );
        }
        for (f, _k, pts) in before {
            p.line(
                Line::new("", pts)
                    .color(theme::series(f.saturating_sub(1)).gamma_multiply(0.35))
                    .style(LineStyle::Dotted { spacing: 4.0 })
                    .width(1.0_f32),
            );
        }
        for &(f, k, ref pts) in now.iter() {
            let t = k == "tangential";
            let name = if t {
                trf("Field {} tangential", &[&f])
            } else {
                trf("Field {} sagittal", &[&f])
            };
            let color = theme::series(f.saturating_sub(1));
            reg.push(crate::plot_tools::Series::new(name.clone(), color, pts));
            p.line(
                Line::new("", pts.clone())
                    .color(color)
                    .style(if t {
                        LineStyle::Solid
                    } else {
                        LineStyle::Dashed { length: 6.0 }
                    })
                    .width(1.6_f32),
            );
        }
    });
    let weak = theme::weak_text(ui.visuals());
    let sample = |ui: &mut Ui, color: Color32, dashed: bool, dotted: bool| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(22.0, 10.0), Sense::hover());
        let y = r.center().y;
        let st = egui::Stroke::new(1.6_f32, color);
        let p = ui.painter();
        if dashed || dotted {
            let (on, off) = if dotted { (1.5, 3.0) } else { (5.0, 3.0) };
            let mut x = r.left();
            while x < r.right() {
                let x2 = (x + on).min(r.right());
                p.line_segment([egui::pos2(x, y), egui::pos2(x2, y)], st);
                x += on + off;
            }
        } else {
            p.line_segment([egui::pos2(r.left(), y), egui::pos2(r.right(), y)], st);
        }
    };
    ui.horizontal_wrapped(|ui| {
        sample(ui, weak, false, false);
        ui.label(RichText::new(tr("tangential")).small().color(weak));
        sample(ui, weak, true, false);
        ui.label(RichText::new(tr("sagittal")).small().color(weak));
        ui.add_space(8.0);
        for f in &fields {
            let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
            ui.painter()
                .rect_filled(r, 2.0, theme::series(f.saturating_sub(1)));
            ui.label(RichText::new(field_label(*f)).small());
        }
        if !dl_lines.is_empty() {
            let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
            ui.painter().rect_filled(r, 2.0, dl_color);
            ui.label(RichText::new(tr("Diffraction limit")).small());
        }
    });
    if has_prev {
        ui.horizontal(|ui| {
            sample(ui, weak, false, true);
            ui.checkbox(
                show_prev,
                RichText::new(tr("Previous result (before the system change)")).small(),
            );
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn spot_grid_fits_height() {
        use super::{spot_grid, SPOT_GAP};
        let (below, line) = (22.0, 22.0);
        // 幅 380・高さ 300・視野 4・名前の行 150: 最後の行の縮尺・名前（折り返しも）まで入る
        let (cols, cell) = spot_grid(4, 380.0, 300.0, below, line, 150.0);
        let rows = 4usize.div_ceil(cols) as f32;
        let lines = if cell >= 150.0 { 1.0 } else { 2.0 };
        assert!(rows * (cell + below + line * lines + SPOT_GAP) <= 300.0 + 1e-3);
        assert!(cols as f32 * cell + (cols as f32 - 1.0) * SPOT_GAP <= 380.0 + 1e-3);
        // 横長なら 1 行、縦長なら 1 列
        assert_eq!(spot_grid(4, 1200.0, 300.0, below, line, 100.0).0, 4);
        assert_eq!(spot_grid(4, 200.0, 1200.0, below, line, 100.0).0, 1);
        // 1 つだけなら上限 260
        assert_eq!(spot_grid(1, 1000.0, 1000.0, below, line, 100.0), (1, 260.0));
        // 狭すぎるときは下限 60
        assert_eq!(spot_grid(9, 100.0, 100.0, below, line, 100.0).1, 60.0);
        // 高さが決まらないときは幅だけ
        assert_eq!(spot_grid(4, 500.0, f32::INFINITY, below, line, 100.0).0, 3);
    }

    use super::*;

    #[test]
    fn grid_and_rays() {
        let (px, py) = pupil_grid(3);
        assert_eq!(px.len(), 1 + 6 + 12 + 18);
        assert_eq!((px[0], py[0]), (0.0, 0.0));
        assert!(px
            .iter()
            .zip(&py)
            .all(|(x, y)| x * x + y * y <= 1.0 + 1e-12));
        let a = vec![
            ("x".to_string(), vec![0.0, 1.0, 2.0]),
            ("y".to_string(), vec![0.0, 1.0, f64::NAN]),
            ("err".to_string(), vec![0.0, 0.0, 0.0]),
            ("vig".to_string(), vec![0.0, 1.0, 0.0]),
        ];
        let r = rays_from(2, 1, &a);
        assert_eq!(r.x, vec![0.0]);
        assert_eq!(r.field, 2);
    }

    #[test]
    fn sig() {
        assert_eq!(fmt_sig(0.0123456, 3), "0.0123");
        assert_eq!(fmt_sig(-1234.5, 2), "-1200");
    }
}
