//! 解析の図（の一部）: スポット図（視野ごとの光線の点）と MTF の曲線。前の結果（値を変える前）も薄く重ねる。
//! ほかの解析の図は figures.rs。

use egui::{Color32, RichText, Sense, Ui};
use lensbench_analysis::defs::{SpotOut, SpotPoints};

use crate::draw_egui as de;
use crate::json_view::fmt_num;
use lensbench_core::text::fmt_sig;
use lensbench_draw::spot::{self as sp, SpotRays, SpotView};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::text::{fitting, rms_radius, RMS_LEGEND, RMS_TIP};
use lensbench_gui_kit::theme;
use lensbench_gui_model::key_numbers;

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

/// 変更前 prev との差の字と色（減れば良い色）。差が無ければ None
pub(crate) fn delta_text(
    vis: &egui::Visuals,
    now: f64,
    prev: Option<f64>,
) -> Option<(String, Color32)> {
    let c = key_numbers::change(now, prev?)?;
    let col = change_color(vis, &c);
    Some((c.text, col))
}

pub(crate) fn change_color(vis: &egui::Visuals, c: &key_numbers::Change) -> Color32 {
    match c.better {
        true => theme::better(vis),
        false => theme::worse(vis),
    }
}

/// スポット図の拡大・移動を 1 つの枠の操作で更新する。`s0` は倍率 1 の px/µm
fn spot_view(ui: &Ui, resp: &egui::Response, view: SpotView, s0: f32) -> SpotView {
    let opts = lensbench_gui_kit::widgets::NavOpts {
        left_pans: true,
        ..lensbench_gui_kit::widgets::NavOpts::FIGURE
    };
    let pz = lensbench_gui_kit::widgets::pan_zoom(ui, resp, opts);
    let mut v = view;
    if !lensbench_gui_kit::widgets::fig_nav::history(ui, resp, &pz, &mut v) {
        v.apply(&pz, crate::draw_egui::v(resp.rect.center()), s0);
    }
    v
}

/// スポットの値の見せ方: 結果の単位から図の単位への倍率と、その名前（mm は µm で。アフォーカルの角度はそのまま）
fn spot_unit(v: &SpotOut) -> (f64, &str) {
    match v.unit.as_str() {
        "mm" => (1e3, "µm"),
        u => (1.0, u),
    }
}

/// 図の点（視野・波長ごと）。描き手は 1e3 倍して使うので、図の単位の値の 1/1000 で渡す
fn spot_rays(v: &SpotOut) -> Vec<SpotRays> {
    let k = spot_unit(v).0 / 1e3;
    let of = |field: usize, w: &SpotPoints| SpotRays {
        field,
        wave: w.wave,
        x: w.points.iter().map(|q| q[0] * k).collect(),
        y: w.points.iter().map(|q| q[1] * k).collect(),
    };
    v.spot
        .iter()
        .flat_map(|r| r.points.iter().map(move |w| of(r.field, w)))
        .collect()
}

/// 枠の幅（＝枠の下の縮尺の長さ、0 は自動）の欄。unit は図の単位
pub(crate) fn box_width(ui: &mut Ui, unit: &str, st: &mut crate::figures::FigState) {
    ui.horizontal(|ui| {
        let lbl = ui.label(tr("Box width"));
        ui.add(
            lensbench_gui_kit::widgets::Num::new(&mut st.spot_bar)
                .range(0.0..=1e6)
                .custom_formatter(|v, _| {
                    if v <= 0.0 {
                        tr("Auto").to_string()
                    } else {
                        format!("{} {unit}", fmt_sig(v, 6))
                    }
                })
                // 「40 µm」も「40」も読む。空と「自動」は 0＝自動
                .custom_parser(|t| {
                    let t = t.trim().trim_end_matches(unit).trim();
                    match t.is_empty() || t.eq_ignore_ascii_case(tr("Auto")) {
                        true => Some(0.0),
                        false => t.parse().ok(),
                    }
                }),
        )
        .on_hover_text(tr("Width of each box and length of the scale bar below it (0: automatic), like Scale in OpticStudio"))
        .labelled_by(lbl.id);
    });
}

/// スポット図。点は値を求めた光線（結果の points）。key はパネルの番号と結果の世代（点・中心・縮尺は世代ごとに
/// 1 度だけ求める）
pub(crate) fn spot(
    ui: &mut Ui,
    key: (u64, u64),
    result: Option<&SpotOut>,
    prev: Option<&SpotOut>,
    sys: &SysInfo,
    st: &mut crate::figures::FigState,
) {
    let made = crate::figures::memo(ui, key.0, ("spot-rays", key.0, sys.primary), key.1, || {
        let rays = result.map(spot_rays).unwrap_or_default();
        let scale = sp::scale(&rays, sys.primary);
        (rays, scale)
    });
    // 単位の違う結果（アフォーカルに切り替えたときの長さと角度）とは、差を出さない
    let prev = prev.filter(|p| result.is_some_and(|r| r.unit == p.unit));
    let (rays, (fields, centers, rmax)) = (&made.0, &made.1);
    let rmax = *rmax;
    let (k, unit) = result.map_or((1e3, "µm"), spot_unit);
    // Airy 円は長さなので、角度の図（アフォーカル）には描かない
    let is_len = unit == "µm";
    crate::figure_view::set_head(
        ui,
        key.0,
        crate::figure_view::Head {
            cmd: "spot".into(),
            spot: unit.into(),
            ..Default::default()
        },
    );
    if fields.is_empty() {
        ui.weak(tr("Tracing rays…"));
        return;
    }
    let airy_um = sys.wfno.filter(|_| is_len).map(|f| {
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
        lensbench_draw::scale::nice_up(fit_um * 1e-3).map_or(fit_um, |mm| mm * 1e3)
    };
    let half_um = box_um / 2.0;
    let n = fields.len();
    // 枠を並べる幅は上の行（凡例など）で広がる前の幅
    let avail_w = ui.available_width();
    let vis = ui.visuals().clone();
    // 拡大・移動（全視野で共通。倍率と中心のずれ µm）。ホイール＝拡大、右・中ドラッグ＝移動、
    // ダブルクリック・Home＝全体
    let mut view = SpotView {
        z: st.spot_zoom,
        off: lensbench_draw::geom::V2::from(st.spot_pan),
    };
    // 狭いパネルでは折り返す（横にはみ出すと枠を並べる幅も広がる）
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(trf(
                "Half width of a box {} {}",
                &[&fmt_sig(half_um / view.z as f64, 3), &unit],
            ))
            .small()
            .color(theme::weak_text(&vis)),
        );
        if let Some(a) = airy_um {
            ui.label(
                RichText::new(trf("Dashed circle: Airy radius {} µm", &[&fmt_sig(a, 3)]))
                    .small()
                    .color(theme::weak_text(&vis)),
            );
        }
        // RMS の横の小さい数が何との差か
        let differ = |&f: &usize| {
            let old = prev.and_then(|p| spot_rms(p, f));
            let now = result.and_then(|r| spot_rms(r, f));
            now.is_some_and(|x| delta_text(&vis, x, old).is_some())
        };
        if fields.iter().any(differ) {
            ui.label(
                RichText::new(tr(
                    "Small colored numbers: difference from before the change",
                ))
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
    let bar_h = lensbench_gui_kit::widgets::scale_bar::height(ui.ctx()) + 1.0;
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
    let small = ui.text_style_height(&egui::TextStyle::Small);
    let small_mono = egui::FontId::new(small, mono.family.clone());
    // 1 行に並べたときの幅と、2 行に分けたときの RMS の行の幅（書き方ごと）
    let (label_w, rms_w) = ui.fonts_mut(|fo| {
        let mut w = |t: &str, f: &egui::FontId| {
            fo.layout_no_wrap(t.to_owned(), f.clone(), egui::Color32::WHITE)
                .size()
                .x
        };
        let (mut one, mut two) = (0.0f32, [0.0f32; 3]);
        for &f in fields {
            let mut line = w(&namer(f), &body);
            if let Some(r) = result.and_then(|r| spot_rms(r, f)) {
                // 前との差の表示も同じ行に並ぶ
                let was = prev.and_then(|p| spot_rms(p, f)).map(|x| x * k);
                let d = delta_text(&vis, r * k, was)
                    .map_or(0.0, |(t, _)| sp.item_spacing.x + w(&t, &smallf));
                let forms = rms_radius(r * k, unit);
                line += sp.item_spacing.x + w(&forms[0], &mono) + d;
                for (x, t) in two.iter_mut().zip(&forms) {
                    *x = x.max(w(t, &small_mono) + d);
                }
            }
            one = one.max(line);
        }
        (one, two)
    });
    let text = sp::Caption {
        all: label_w,
        value: rms_w[2],
    };
    // 前との差が RMS の行に入らなければ次の行へ回る。その行も高さに入れる
    // 名前の行が列に収まらなければ、視野の名前と RMS を 2 行に分ける。RMS は列に入る書き方にする（折り返すと下が切れる）
    let place = |height: f32| {
        let g = sp::grid(n, avail_w, height, below, line, text);
        let form = match g.lines {
            1 => 0,
            _ => fitting(&rms_w, g.width),
        };
        (g, form)
    };
    let (mut cells, mut form) = place(ui.available_height());
    // 「RMS 半径」と書けなければ、何の数かを枠の並びの上に
    if form > 0 && rms_w[0] > 0.0 {
        let t = RichText::new(tr(RMS_LEGEND))
            .small()
            .color(theme::weak_text(&vis));
        ui.add(egui::Label::new(t).truncate())
            .on_hover_text(tr(RMS_TIP));
        (cells, form) = place(ui.available_height());
    }
    let (cell, two_lines) = (cells.side, cells.lines > 1);
    egui::Grid::new(ui.next_auto_id())
        .spacing([sp::GAP, sp::GAP])
        .show(ui, |ui| {
            for (n, &f) in fields.iter().enumerate() {
                ui.vertical(|ui| {
                    // 名前の行が列より広ければ折り返す
                    ui.set_width(cells.width);
                    let (resp, painter) =
                        ui.allocate_painter(egui::vec2(cell, cell), Sense::click_and_drag());
                    // 名前の関数は Context を握ったまま呼ばれるので、中で ui・ctx を読まない（読むと止まる）
                    let fname = field_namer(ui)(f);
                    lensbench_gui_kit::widgets::name_figure(&resp, || {
                        trf("Spot diagram, {}", &[&fname])
                    });
                    let rect = resp.rect;
                    painter.rect_filled(rect, 8.0, vis.extreme_bg_color);
                    let painter = painter.with_clip_rect(rect.intersect(ui.clip_rect()));
                    let s0 = (cell / 2.0 - 4.0) / half_um as f32;
                    view = spot_view(ui, &resp, view, s0);
                    let cl = view.cell(de::rect2(rect), s0);
                    let s = cl.s;
                    let wave_col = |w: usize| {
                        de::rgba(theme::wave_color(
                            sys.waves_um.get(w - 1).copied().unwrap_or(0.55),
                        ))
                    };
                    let style = sp::Style {
                        grid: de::rgba(vis.widgets.noninteractive.bg_stroke.color),
                        airy: de::rgba(theme::weak_text(&vis).gamma_multiply(0.7)),
                    };
                    de::paint2(
                        &painter,
                        sp::paint(
                            de::rect2(rect),
                            cl,
                            airy_um,
                            centers[n],
                            rays.iter().filter(|r| r.field == f),
                            &wave_col,
                            style,
                        ),
                    );
                    lensbench_gui_kit::widgets::paint_zoom_tools(ui, &resp);
                    // 枠の下に縮尺（OpticStudio と同じく倍率 1 では枠の幅、拡大したら見えている幅までのきりのよい長さ）
                    let (br, bp) = ui.allocate_painter(egui::vec2(cell, bar_h), Sense::hover());
                    let at = br.rect.left_bottom() + egui::vec2(4.0, -1.0);
                    let al = egui::Align2::LEFT_BOTTOM;
                    let weak = theme::weak_text(&vis);
                    let len = if (view.z - 1.0).abs() < 1e-4 {
                        Some(box_um)
                    } else {
                        lensbench_draw::scale::auto_length(s as f64, cell - 8.0)
                    };
                    if let Some(len) = len {
                        let label = if is_len {
                            lensbench_gui_base::text::length(len * 1e-3)
                        } else {
                            format!("{} {unit}", fmt_sig(len, 3))
                        };
                        lensbench_gui_kit::widgets::scale_bar::draw_text(
                            &bp, at, al, s as f64, len, label, weak,
                        );
                    }
                    // 指した所の座標（重心から、図の単位）
                    if let Some(p) = lensbench_gui_kit::image_util::pointed(&resp) {
                        let d = cl.at(de::v(p));
                        resp.clone().on_hover_text_at_pointer(format!(
                            "x {} {unit}, y {} {unit}",
                            fmt_sig(d.x as f64, 3),
                            fmt_sig(d.y as f64, 3)
                        ));
                    }
                    let rms_row = |ui: &mut Ui| {
                        if let Some(rms) = result.and_then(|r| spot_rms(r, f)) {
                            let um = rms * k;
                            let t = RichText::new(&rms_radius(um, unit)[form]).monospace();
                            // 2 行に分けるほど狭いときは小さい字にして折り返しを避ける
                            // 字の途中で折ると、数と単位が別の行になり、下の行がカードの外へ出る
                            let t = if two_lines { t.size(small) } else { t };
                            ui.add(egui::Label::new(t).extend())
                                .on_hover_text(tr(RMS_TIP));
                            if let Some((t, col)) = delta_text(
                                &vis,
                                um,
                                prev.and_then(|p| spot_rms(p, f)).map(|x| x * k),
                            ) {
                                let t = RichText::new(t).small().color(col);
                                ui.add(egui::Label::new(t).extend())
                                    .on_hover_text(tr("Difference from before the change"));
                            }
                        }
                    };
                    let name = RichText::new(fname.as_str()).color(theme::weak_text(&vis));
                    if two_lines {
                        ui.add(egui::Label::new(name.small()).truncate());
                        ui.horizontal_wrapped(rms_row);
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(name);
                            rms_row(ui);
                        });
                    }
                });
                if (n + 1) % cells.cols == 0 {
                    ui.end_row();
                }
            }
        });
    (st.spot_zoom, st.spot_pan) = (view.z, view.off.into());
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 図の点は長さなら µm、アフォーカルの角度ならその単位（描き手が 1e3 倍する前の値）
    #[test]
    fn spot_rays_in_the_unit_of_the_figure() {
        let out = |unit: &str| -> SpotOut {
            serde_json::from_value(serde_json::json!({ "unit": unit, "spot": [{
                "field": 2, "rms_centroid": 0.1, "rms_chief": 0.1, "geo": 0.1,
                "centroid": [0.0, 0.0], "chief": [0.0, 0.0],
                "rays": { "total": 1, "vignetted": 0, "missed": 0, "tir": 0, "evanescent": 0, "aim_failed": 0 },
                "points": [{ "wave": 3, "points": [[0.5, -0.25]] }],
            }] }))
            .unwrap()
        };
        let (mm, rad) = (out("mm"), out("mrad"));
        assert_eq!(spot_unit(&mm), (1e3, "µm"));
        assert_eq!(spot_unit(&rad), (1.0, "mrad"));
        let r = spot_rays(&mm);
        assert_eq!((r[0].field, r[0].wave), (2, 3));
        assert_eq!((r[0].x[0], r[0].y[0]), (0.5, -0.25));
        assert_eq!(spot_rays(&rad)[0].x[0], 0.5e-3);
    }

    /// 狭いカードでも、枠の下の RMS の数と単位・前との差が折れず、カードの下へはみ出さない
    #[test]
    fn the_rms_below_a_box_is_not_folded() {
        let out = |unit: &str, k: f64, n: usize| -> SpotOut {
            let one = |f: usize| {
                serde_json::json!({
                    "field": f, "rms_centroid": 0.0123 * k * f as f64, "rms_chief": 0.1, "geo": 0.1,
                    "centroid": [0.0, 0.0], "chief": [0.0, 0.0],
                    "rays": { "total": 2, "vignetted": 0, "missed": 0, "tir": 0, "evanescent": 0, "aim_failed": 0 },
                    "points": (1..=3).map(|w| serde_json::json!({ "wave": w, "points": [[0.01, 0.0], [-0.01, 0.0]] })).collect::<Vec<_>>(),
                })
            };
            let all: Vec<_> = (1..=n).map(one).collect();
            serde_json::from_value(serde_json::json!({ "unit": unit, "spot": all })).unwrap()
        };
        fn texts(s: &egui::Shape, l: &mut Vec<(String, usize, egui::Rect)>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, l)),
                egui::Shape::Text(t) => {
                    let g = &t.galley;
                    l.push((g.text().to_string(), g.rows.len(), t.visual_bounding_rect()));
                }
                _ => {}
            }
        }
        let sys = SysInfo {
            waves_um: &[0.486133, 0.587562, 0.656273],
            primary: 2,
            wfno: Some(4.0),
        };
        let ctx = egui::Context::default();
        let mut bad = Vec::new();
        // 高さ 200 はいちばん低いカード（240）の題の下。大きい値（桁の多い差）でも入る
        for (unit, k, n, h) in [
            ("mm", 1.0, 4, 260.0),
            ("mm", 0.0321, 4, 260.0),
            ("mrad", 1.0, 4, 260.0),
            ("mm", 1.0, 3, 200.0),
            ("mm", 210.0, 3, 200.0),
            ("mm", 0.0321, 2, 200.0),
        ] {
            let (now, was) = (out(unit, k, n), out(unit, k * 1.137, n));
            let from = if n == 4 { 240 } else { 300 };
            for w in (from..700).step_by(5) {
                let size = egui::vec2(w as f32, h);
                let raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                };
                let mut st = crate::figures::FigState::default();
                let got = ctx.run_ui(raw, |ui| {
                    spot(ui, (1, 1), Some(&now), Some(&was), &sys, &mut st);
                });
                let mut l = Vec::new();
                got.shapes.iter().for_each(|s| texts(&s.shape, &mut l));
                let name = spot_unit(&now).1;
                let rms = |t: &str| t.ends_with(name) && !t.starts_with(['●', 'H', 'D']);
                let of = l.iter().filter(|x| rms(&x.0) || x.0.starts_with('-'));
                let of: Vec<_> = of.collect();
                assert!(of.len() >= 2 * n, "{l:?}");
                for (t, rows, r) in of {
                    if *rows > 1 || r.max.y > size.y + 0.5 {
                        bad.push(format!(
                            "{unit} {k} {n} {w}x{h}: {t:?} {rows} rows, to {}",
                            r.max.y
                        ));
                    }
                }
            }
        }
        assert!(
            bad.is_empty(),
            "{} {:#?}",
            bad.len(),
            &bad[..bad.len().min(12)]
        );
    }

    #[test]
    fn sig() {
        assert_eq!(fmt_sig(0.0123456, 3), "0.0123");
        assert_eq!(fmt_sig(-1234.5, 2), "-1200");
    }
}
