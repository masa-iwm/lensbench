//! レイアウト図（2D）を描き、クリック・ドラッグを扱う。写し方・形・当たり・塗る形の並びは
//! [`lensbench_draw::view2d`]（ツールキットに依らない）で、ここは egui との当て板:
//!
//! 1. [`xform`]：拡大縮小・移動の操作を受けて写し方を決める
//! 2. [`scene`]：文書の行を図の要素・寸法線に読み、字の大きさを egui で測って形を求める
//! 3. 当たり（[`d2::hits`]）と塗る形（[`d2::paint`]）を egui で塗る。縮尺・機構部品の札・操作の道具は egui で足す
//! 4. [`interact`]：クリック・ドラッグ、[`dim_edit`]：寸法の数字のその場の入力欄
//!
//! 3D の図は [`crate::view3d::show`] が描き、要素の選択だけを返す。

use super::*;
use crate::doc_view::DocView;
use ap_seg::ap_segments;
use lensbench_docedit::block_read::BlockRead;
mod ap_seg;
use crate::draw_egui as de;
use egui::{Align2, FontId, Galley, Painter};
use lensbench_draw::view2d as d2;
pub(super) use lensbench_draw::view2d::{Dim, Xform, LOW_FIGURE};
use std::sync::Arc;

fn panning(ui: &Ui, resp: &egui::Response) -> bool {
    lensbench_gui_kit::widgets::pan_zoom_pans(ui, resp, false)
}

/// 2D の図の拡大縮小・移動・全体表示・戻る。操作はほかの図と同じ [`lensbench_gui_kit::widgets::pan_zoom`]（レイアウトのパネルの
/// 図なので素のホイールでも拡大縮小）: 中ボタン・Space＋左のドラッグで移動（タッチは何も無い所の 1 本指・2 本指、[`interact`]）、右下の＋・－・囲んで拡大（Ctrl＋左ドラッグ
/// でも）、Home キー・何も無い所のダブルクリック（[`interact`]）・「全体」で全体表示。＋・－・0・F・矢印・Backspace は
/// 要素も寸法も選んでいない間だけ（選んでいる間は矢印などが要素・寸法を動かす）。inner は図を描く所（画面。
/// 全体表示のときの中心はその中心）
fn navigate(ui: &mut Ui, inner: Rect, resp: &egui::Response, view: &mut View) {
    let fit_center = inner.center();
    let opts = lensbench_gui_kit::widgets::NavOpts {
        full: true,
        keys: view.sel.is_none() && view.dim.is_none() && view.edit.is_none(),
        ..lensbench_gui_kit::widgets::NavOpts::FIGURE
    };
    let mut pz = lensbench_gui_kit::widgets::pan_zoom(ui, resp, opts);
    let mut shown = (view.zoom_log, view.pan);
    if lensbench_gui_kit::widgets::fig_nav::history(ui, resp, &pz, &mut shown) {
        (view.zoom_log, view.pan) = shown;
        return;
    }
    // 囲んで拡大は、余白を除いた描く所いっぱいに広げる（図の場所全体で決めると囲んだ所の端が切れる）
    if let Some(z) = pz
        .area
        .and_then(|b| lensbench_gui_kit::widgets::zoom_to_box(inner, b))
    {
        pz = z;
    }
    view.pan += pz.pan;
    if let Some(c) = pz.at {
        view.zoom_about(fit_center, c, pz.zoom);
    }
    // ダブルクリックは要素・寸法線の上では別の役なので、ここでは Home と「全体」だけ（何も無い所は interact）
    if pz.reset && !resp.double_clicked() {
        view.zoom_log = 0.0;
        view.pan = Vec2::ZERO;
    }
}

/// 図を描き、クリック・ドラッグを扱う
pub(super) fn figure(
    ui: &mut Ui,
    rect: Rect,
    resp: &egui::Response,
    w: Option<Win>,
    d: &LayoutData,
    view: &mut View,
    accent: Color32,
) {
    // 開いた系・カタログのプレビュー（w なし）は描くだけ。行は空、機構部品は無い
    static EMPTY: std::sync::LazyLock<DocView> = std::sync::LazyLock::new(DocView::default);
    view.d3 = d.d3.is_some();
    view.fixed = d.unfold || view.d3;
    let combo = w;
    let dv: &DocView = w.map_or(&*EMPTY, |w| w.rows);
    let mechanics: &[lensbench_project::MechPlacement] = w.map_or(&[], |w| &w.p.mechanics);
    // 前の絞りの半径（描くだけの図は組合せの初めの値と同じ STOP_SEMI）
    let lead_semi = w.map_or(lensbench_docedit::elem::STOP_SEMI, |w| w.lead_semi());
    if let Some(sc) = &d.d3 {
        // 3D: 要素の選択だけ（寸法線・ドラッグでの移動はなし）
        let spans = d.spans_for(&dv.ids(), dv.lead_stop);
        let owner = |sf: [usize; 2]| {
            spans
                .iter()
                .position(|sp| sp.is_some_and(|sp| sp[0] <= sf[0] && sf[0] <= sp[1]))
        };
        view.axes.clear();
        view.mids.clear();
        // 機構部品も選べる（組合せの図だけ。2D と同じく欄の品番と選択を分け合う）
        let mech_sel = combo
            .is_some()
            .then(|| super::mech::selected(ui.ctx()))
            .flatten();
        let ms = mech_sel.as_deref();
        use crate::view3d::Click3;
        match crate::view3d::show(
            ui,
            resp,
            view.nav,
            sc,
            &d.configs,
            &owner,
            view.sel,
            ms,
            combo.is_some(),
            accent,
            crate::nsc_view::stray(ui.ctx()).as_ref(),
        ) {
            Some(Click3::Mech(n)) if combo.is_some() => {
                let again = ms == Some(n.as_str());
                super::mech::select(ui.ctx(), (!again).then_some(n.as_str()));
                if !again {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(super::mech::scroll_id(), true));
                }
            }
            Some(Click3::El(k)) => {
                view.set_sel(Some(k));
                view.dim = None;
            }
            Some(_) => {
                view.set_sel(None);
                view.dim = None;
            }
            None => {}
        }
        if let Some(m) = ms.and_then(|n| mechanics.iter().find(|m| m.name == n)) {
            let vis = ui.visuals().clone();
            mech_card(
                &ui.painter_at(rect),
                &vis,
                rect,
                &card_lines(ui.ctx(), m),
                accent,
            );
        }
        return;
    }
    let vis = ui.visuals().clone();
    let weak = theme::weak_text(&vis);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, vis.extreme_bg_color);
    let Some((xf, inner)) = xform(ui, rect, resp, dv.is_empty(), d, view) else {
        return;
    };
    view.surf_pos = d
        .vertices
        .iter()
        .map(|v| v.map(|p| de::pos(xf.to(p))))
        .collect();
    view.xz = d.xz;
    view.low = rect.height() < LOW_FIGURE;
    let (sc, elems) = scene(&painter, rect, inner, xf, lead_semi, dv, d, view, weak);
    view.axes = sc.axes.iter().map(|&u| de::vec(u)).collect();
    view.mids = sc.mids.iter().map(|m| m.map(de::pos)).collect();
    let h = d2::hits(
        &sc,
        resp.interact_pointer_pos().or(resp.hover_pos()).map(de::v),
    );
    if h.surfs.is_some() {
        view.hover_surfs = h.surfs;
    }
    // 選んだ機構部品（組合せの図だけ。欄の品番でも選べる）と、指した部品の名前・品番
    let mech_sel = combo
        .is_some()
        .then(|| super::mech::selected(ui.ctx()))
        .flatten();
    let pick = |n: &str| mechanics.iter().find(|m| m.name == n);
    let mech_hover = h.mech.as_deref().map(|n| match pick(n) {
        Some(m) => format!("{n}  {}", super::mech::MechExt::item(m)),
        None => n.to_string(),
    });
    let ms = (mech_sel.as_deref(), mech_hover.as_deref());
    let prims = d2::paint(
        &layout2(d),
        &elems,
        &sc,
        &h,
        xf,
        de::rect2(rect),
        &style2(&vis, accent, weak),
        ms,
    );
    de::paint2(&painter, prims);
    // 非順次の枝（解析の結果から。展開した図は位置が合わないので描かない）
    if let Some(st) = crate::nsc_view::stray(ui.ctx()).filter(|_| !d.unfold) {
        for (c, pts) in &st.lines {
            let line: Vec<Pos2> = pts
                .iter()
                .map(|q| de::pos(xf.to(if d.xz { [q[2], q[0]] } else { [q[2], q[1]] })))
                .collect();
            painter.add(egui::Shape::line(line, Stroke::new(1.0_f32, *c)));
        }
    }
    if let Some(m) = mech_sel.as_deref().and_then(pick) {
        mech_card(&painter, &vis, rect, &card_lines(ui.ctx(), m), accent);
    }
    // 縮尺（レイアウトのパネルの図。OpticStudio と同じく左下）
    if view.nav {
        lensbench_gui_kit::widgets::scale_bar::draw(
            &painter,
            rect.left_bottom() + egui::vec2(12.0, -6.0),
            Align2::LEFT_BOTTOM,
            xf.s,
            (rect.width() / 5.0).clamp(40.0, 160.0),
            weak,
        );
    }
    if view.nav {
        lensbench_gui_kit::widgets::paint_zoom_tools(ui, resp);
    }
    // 組合せを変える操作（寸法の書き換え・ドラッグで動かす）は組合せの図だけ
    interact(ui, resp, combo, dv, view, &h, xf.s);
    let editable = combo.is_some();
    if let Some(combo) = combo {
        dim_edit(ui, resp, combo, view, &sc.dims);
    }
    if h.el.is_some() || h.dim.is_some() || (h.lead && editable) || (h.mech.is_some() && editable) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

/// 図の範囲から画面への写し方と、図を収める範囲（[`d2::fit`]）。描くものが無ければ None。
/// レイアウトのパネルの図では、ここで拡大縮小・移動の操作も受ける
fn xform(
    ui: &mut Ui,
    rect: Rect,
    resp: &egui::Response,
    empty: bool,
    d: &LayoutData,
    view: &mut View,
) -> Option<(Xform, Rect)> {
    let f = d2::fit(&layout2(d), de::rect2(rect), empty)?;
    let inner = de::rect(f.inner);
    if view.nav {
        navigate(ui, inner, resp, view);
    }
    let pan = lensbench_draw::geom::v2(view.pan.x, view.pan.y);
    Some((f.xform(pan, view.zoom_log), inner))
}

/// serve の `layout` の結果のうち 2D の図に要るもの
fn layout2(d: &LayoutData) -> d2::Layout2<'_> {
    d2::Layout2 {
        solids: &d.solids,
        plates: &d.plates,
        mechs: &d.mechs,
        rays: &d.rays,
        configs: &d.configs,
        vertices: &d.vertices,
        stop: d.stop,
        stop_semi: d.stop_semi,
        xz: d.xz,
    }
}

/// 行 k の後の寸法線を描かない: 後の空気の無い行（往路を戻る鏡・合流）と、次の行の前の空気が別のもの（戻って
/// 口 D へ）。最後の行は空気のブロックが無くても像面までを描く（値は 0、選ぶと空気を足せる）
pub(super) fn skips_gap(dv: &DocView, k: usize) -> bool {
    let rows = &dv.rows;
    let turns = matches!(
        rows[k].block,
        lensbench_project::Block::Mirror { back: true, .. } | lensbench_project::Block::Join { .. }
    );
    (rows[k].air.is_none() && (turns || k + 1 < rows.len()))
        || rows.get(k + 1).is_some_and(|n| n.lead.is_some())
}

/// 寸法線 g の今の値（行の後ろの空気。前の絞りの後は最初の行の前の空気）。今の状態を当てた行から読む
pub(super) fn gap_of(dv: &DocView, g: usize) -> f64 {
    let air = if g == STOP_GAP {
        dv.rows.first().and_then(|r| r.lead.as_ref())
    } else {
        dv.rows.get(g).and_then(|r| r.air.as_ref())
    };
    air.map_or(0.0, |a| a.t)
}

/// 文書の行（今の経路に沿った並び）を図の要素に読む。s は図の 1 mm の画面の長さ（開口の縁の外の区間に使う）
fn elems(dv: &DocView, spans: &[Option<[usize; 2]>], xz: bool, s: f64) -> Vec<d2::Elem> {
    dv.rows
        .iter()
        .enumerate()
        .map(|(k, row)| {
            let p = &row.block;
            let kind = match dv.kind(k) {
                ElemKind::Splitter => d2::Kind::Splitter,
                ElemKind::Mirror => d2::Kind::Mirror,
                ElemKind::Stop => d2::Kind::Stop,
                ElemKind::Aperture => d2::Kind::Aperture,
                _ => d2::Kind::Other,
            };
            let span = spans[k];
            // 名前は図に出る要素だけ組む
            let label = match span {
                None => String::new(),
                Some(_) if dv.locked(k) => format!("{} [{}]", dv.label(k), tr("Lock")),
                Some(_) => dv.label(k),
            };
            let aperture = kind == d2::Kind::Aperture;
            d2::Elem {
                kind,
                span,
                label,
                semi: p.drawn_semi(),
                ap_extent: if aperture { p.ap_extent() } else { 0.0 },
                bs_size: if kind == d2::Kind::Splitter {
                    p.bs().length()
                } else {
                    0.0
                },
                ap: if aperture {
                    ap_segments(p, if xz { 0 } else { 1 }, s)
                } else {
                    Vec::new()
                },
            }
        })
        .collect()
}

/// 寸法線 g に出す数（ソルブ・ピックアップで決まる寸法は系の今の値に「S」・「P」。レンズデータの表の印と同じ）
fn gap_text(dv: &DocView, view: &View, g: usize) -> String {
    let solved = super::SolvedGap::find(&view.solved, g);
    let val = solved.map_or_else(|| gap_of(dv, g), |x| x.value);
    let num = fmt_num((val * 1e3).round() / 1e3);
    match solved {
        Some(x) => format!("{num} {}", x.mark),
        None => num,
    }
}

/// 寸法線（要素の後の空気。最後は像面まで）の両端
fn gaps(dv: &DocView, d: &LayoutData, spans: &[Option<[usize; 2]>]) -> Vec<d2::Gap> {
    let mut out = Vec::new();
    if dv.lead_stop {
        if let (Some(j), Some(sp)) = (d.stop, spans.first().copied().flatten()) {
            if let (Some(a), Some(b)) = (d.vertices.get(j).copied().flatten(), d.port(sp, false)) {
                out.push(d2::Gap { g: STOP_GAP, a, b });
            }
        }
    }
    let rows = &dv.rows;
    for k in 0..rows.len() {
        let Some(sp) = spans[k] else { continue };
        // 後の間隔の無い要素（往路を戻る鏡）・後の要素の前の間隔が別のもの（戻って口 D へ）は描かない
        if skips_gap(dv, k) {
            continue;
        }
        // 間隔の両端は、光軸が要素を出る点と次の要素に入る点（プリズムは面の頂点でなく基準の点）
        let a = d.port(sp, true);
        let b = if k + 1 < rows.len() {
            spans[k + 1].and_then(|n| d.port(n, false))
        } else {
            d.image_vertex()
        };
        if let (Some(a), Some(b)) = (a, b) {
            out.push(d2::Gap { g: k, a, b });
        }
    }
    out
}

/// 画面の上の形を求める（[`d2::scene`]。painter は字の大きさを測るのにだけ使う）。図の要素（名前の字）も返す
#[allow(clippy::too_many_arguments)]
fn scene(
    painter: &Painter,
    rect: Rect,
    inner: Rect,
    xf: Xform,
    lead_semi: f64,
    dv: &DocView,
    d: &LayoutData,
    view: &View,
    weak: Color32,
) -> (d2::Scene, Vec<d2::Elem>) {
    let spans = d.spans_for(&dv.span_ids(), dv.lead_stop);
    let elems = elems(dv, &spans, d.xz, xf.s);
    let gaps = gaps(dv, d, &spans);
    let doc = d2::Doc2 {
        elems: &elems,
        gaps: &gaps,
        gap_text: &|g| gap_text(dv, view, g),
        lead_semi,
        lead_stop: dv.lead_stop,
        lead_sel: view.lead(),
        sel: view.sel,
        dim: view.dim,
        hl_surf: view.hl_surf,
    };
    // 字は塗るときと同じ色で測る（多くは弱い色。組んだ字の覚えを塗るときにも使う）
    let mut measure = |t: &str, f: d2::Font| {
        de::v(
            painter
                .layout_no_wrap(t.to_string(), de::font(f), weak)
                .size()
                .to_pos2(),
        )
    };
    let sc = d2::scene(
        &layout2(d),
        &doc,
        xf,
        de::rect2(rect),
        de::rect2(inner),
        &mut measure,
    );
    (sc, elems)
}

/// 図の色（見た目の設定から）
fn style2(vis: &egui::Visuals, accent: Color32, weak: Color32) -> d2::Style2<'static> {
    d2::Style2 {
        accent: de::rgba(accent),
        weak: de::rgba(weak),
        glass: de::rgba(theme::glass_fill(vis)),
        mirror: de::rgba(theme::mirror_fill(vis)),
        mech_fill: de::rgba(theme::mech_fill(vis)),
        mech_line: de::rgba(theme::mech_line(vis)),
        highlight: de::rgba(theme::highlight(vis)),
        axis: de::rgba(vis.widgets.noninteractive.bg_stroke.color),
        image: de::rgba(vis.strong_text_color()),
        sensor: de::rgba(vis.warn_fg_color),
        series: &series,
    }
}

fn series(k: usize) -> lensbench_draw::color::Rgba {
    de::rgba(theme::series(k))
}

/// クリック・ドラッグ（要素を選ぶ・開く・光軸に沿って動かす・Shift で偏心、寸法を選ぶ・書き換えを始める）。
/// s は図の 1 mm の画面の長さ。combo（窓の文書）が無ければ（描くだけの図）選ぶ・開く・全体表示だけ
fn interact(
    ui: &mut Ui,
    resp: &egui::Response,
    combo: Option<Win>,
    dv: &DocView,
    view: &mut View,
    h: &d2::Hits,
    s: f64,
) {
    if resp.double_clicked() {
        if let (Some(g), Some(combo)) = (h.dim, combo) {
            // 寸法線のダブルクリックでも数字を書き換える
            view.start_edit(combo, g);
        } else if let Some(k) = h.el {
            // 要素のダブルクリックは、その要素の面を面の表で
            view.select(k);
            view.open = Some(k);
        } else if view.nav {
            // 何も無い所のダブルクリックは全体表示
            view.zoom_log = 0.0;
            view.pan = Vec2::ZERO;
        }
    } else if resp.clicked() {
        if let (Some(g), Some(combo)) = (h.num, combo) {
            // 数字のクリックはその場で書き換える（今の数字は全選択で、打てば置き換わる）
            view.start_edit(combo, g);
        } else if let Some(g) = h.dim {
            // 寸法線（数字の外）のクリックは選ぶだけ（スライダー・← →）
            view.dim = Some(g);
            view.set_sel(None);
        } else if h.el.is_none() && h.lead && combo.is_some() {
            view.select_lead();
        } else if let (None, Some(n), true) = (h.el, h.mech.as_deref(), combo.is_some()) {
            // 要素の無い所の機構部品の壁: その部品を選ぶ（説明を図の右下に、欄のその行まで送る）
            super::mech::select(ui.ctx(), Some(n));
            ui.data_mut(|d| d.insert_temp(super::mech::scroll_id(), true));
            view.set_sel(None);
            view.dim = None;
        } else {
            view.set_sel(h.el);
            view.dim = None;
        }
        if h.mech.is_none() || h.el.is_some() {
            super::mech::select(ui.ctx(), None);
        }
    }
    // タッチ: 何も無い所から始めた 1 本指のドラッグは図の移動（要素・寸法の上からは動かす・増減する）
    let tp = resp.id.with("lensbench-touch-pan");
    if resp.drag_started_by(egui::PointerButton::Primary)
        && view.nav
        && ui.input(|i| i.any_touches())
        && !lensbench_gui_kit::widgets::box_zooming(ui, resp)
        && h.el.is_none()
        && h.dim.is_none()
        && h.num.is_none()
        && h.mech.is_none()
        && !h.lead
    {
        ui.data_mut(|d| d.insert_temp(tp, true));
    }
    let touch_pan = ui.data(|d| d.get_temp::<bool>(tp).unwrap_or(false));
    if touch_pan {
        if resp.dragged() {
            // 2 本指の間は pan_zoom が指の中心の動きで動かす
            if lensbench_gui_kit::widgets::multi_touch(ui).is_none() {
                view.pan += resp.drag_delta();
            }
        } else {
            ui.data_mut(|d| d.remove::<bool>(tp));
        }
    }
    // 移動・囲んで拡大のドラッグは要素を選ぶ・動かす役をしない
    let pan_drag = view.nav
        && (touch_pan || panning(ui, resp) || lensbench_gui_kit::widgets::box_zooming(ui, resp));
    // 寸法の数字（Alt なら寸法線も）のドラッグはその間隔を増減する（表のセルの Alt+ドラッグと同じ量）
    let dd = egui::Id::unique("lensbench-dim-drag");
    let dim_hit = h.num.or(h.dim.filter(|_| ui.input(|i| i.modifiers.alt)));
    if let (true, false, Some(g), Some(c)) = (
        resp.drag_started_by(egui::PointerButton::Primary),
        pan_drag,
        dim_hit,
        combo,
    ) {
        if super::SolvedGap::find(&view.solved, g).is_some() {
            // ソルブで決まる寸法はドラッグで変えない（選んで理由を出す）
            view.dim = Some(g);
            view.set_sel(None);
        } else if let Some(v) = c.gap(g) {
            ui.data_mut(|d| d.insert_temp(dd, (g, v, 0.0_f32)));
            view.dim = Some(g);
            view.set_sel(None);
        }
    }
    if let (Some((g, v0, dx)), Some(c)) = (ui.data(|d| d.get_temp::<(usize, f64, f32)>(dd)), combo)
    {
        if resp.drag_stopped() || !resp.dragged() {
            ui.data_mut(|d| d.remove::<(usize, f64, f32)>(dd));
        } else {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            let m = resp.drag_delta();
            let dx = dx
                + (m.x - m.y)
                    * if ui.input(|i| i.modifiers.shift) {
                        0.1
                    } else {
                        1.0
                    };
            ui.data_mut(|d| d.insert_temp(dd, (g, v0, dx)));
            view.gap_to(
                c,
                g,
                lensbench_gui_kit::widgets::num::drag_value(v0, dx, false).max(0.0),
            );
        }
        return;
    }
    if resp.drag_started_by(egui::PointerButton::Primary) && !pan_drag {
        if let Some(k) = h.el {
            view.set_sel(Some(k));
            view.dim = None;
        }
        if let (Some(p), Some(combo)) = (resp.interact_pointer_pos(), combo) {
            let vert = view.vert();
            let from = view
                .sel
                .and_then(|k| {
                    let from = lensbench_docedit::fig_edit::drag_from_doc(
                        combo.p,
                        combo.state(),
                        k,
                        vert,
                    )?;
                    Some((k, from))
                })
                .map(|(k, (gaps, dec))| (k, gaps, dec));
            view.drag0 = Some(super::Drag0 {
                p,
                from,
                last: (0.0, 0.0),
            });
        }
    }
    let Some(combo) = combo else {
        return;
    };
    if resp.dragged_by(egui::PointerButton::Primary) && !pan_drag {
        let fixed = |k: usize| k >= dv.len() || dv.fixed(k);
        if let Some(p) = resp.interact_pointer_pos() {
            view.drag_frame(combo, p, s, ui.input(|i| i.modifiers.shift), fixed);
        }
    }
    if resp.drag_stopped() {
        view.drag0 = None;
    }
}

/// 寸法の数字のその場の入力欄（Enter・Tab・外をクリックで決める、Esc でやめる）
fn dim_edit(ui: &mut Ui, resp: &egui::Response, combo: Win, view: &mut View, dims: &[Dim]) {
    let mut done = None;
    if let Some((g, text, focused)) = view.edit.as_mut() {
        if let Some(r) = dims
            .iter()
            .find(|dm| dm.g == *g)
            .map(|dm| de::rect(dm.text))
        {
            let r =
                Rect::from_center_size(r.center(), egui::vec2(r.width().max(40.0) + 36.0, 20.0));
            let te_id = egui::Id::unique(("lensbench-dim-edit", *g));
            let te = ui
                .put(
                    r,
                    egui::TextEdit::singleline(text)
                        .id(te_id)
                        .font(FontId::monospace(12.0))
                        .align(egui::Align2::CENTER_TOP)
                        .margin(egui::Margin::symmetric(4, 2)),
                )
                .accessible_name(tr("Dimension"));
            if !*focused || te.gained_focus() {
                // 全選択（打てば今の数字が置き換わる。表のセルと同じ）。打ち込みで始めたら後ろにカーソル
                let typed = ui.data_mut(|d| d.remove_temp::<bool>(te_id.with("typed")));
                lensbench_gui_kit::widgets::cell::start(ui, &te, text, typed != Some(true));
                *focused = true;
            } else if te.lost_focus() {
                let (esc, enter) =
                    ui.input(|i| (i.key_pressed(Key::Escape), i.key_pressed(Key::Enter)));
                let v = text
                    .trim()
                    .replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0);
                let err_id = te_id.with("err");
                if !esc && v.is_none() {
                    // 数でない・負の値は黙って捨てず、欄を残して赤枠にする（Esc でやめる）
                    ui.data_mut(|d| d.insert_temp(err_id, true));
                    *focused = false;
                } else {
                    ui.data_mut(|d| d.remove::<bool>(err_id));
                    // Enter・Esc で終えたら図にフォーカスを戻す（寸法は選んだまま、← → が効く）
                    if esc || enter {
                        resp.request_focus();
                    }
                    done = Some((*g, if esc { None } else { v }));
                }
            }
            if ui
                .data(|d| d.get_temp::<bool>(te_id.with("err")))
                .unwrap_or(false)
            {
                ui.painter().rect_stroke(
                    te.rect.expand(1.0),
                    2.0,
                    egui::Stroke::new(1.5_f32, ui.visuals().error_fg_color),
                    egui::StrokeKind::Outside,
                );
                te.on_hover_text(tr("A number ≥ 0 (Esc to cancel)"));
            }
        } else {
            done = Some((*g, None));
        }
    }
    if let Some((g, v)) = done {
        view.edit = None;
        if let Some(v) = v.filter(|v| v.is_finite() && *v >= 0.0) {
            view.gap_to(combo, g, v);
        }
    }
}

/// 選んだ機構部品の札の行: 品と配置（[`super::mech::MechPlacement::card`]）に、mech-check のケラレと収まりを足す
fn card_lines(ctx: &egui::Context, m: &super::mech::MechPlacement) -> Vec<String> {
    let mut v = super::mech::card(m);
    if let Some(c) = super::mech::check(ctx) {
        v.extend(super::mech::check_lines(&m.name, &c));
    }
    v
}

/// 選んだ機構部品の説明（図の右下の札。1 行目は名前と品番）
fn mech_card(
    painter: &Painter,
    vis: &egui::Visuals,
    rect: Rect,
    lines: &[String],
    accent: Color32,
) {
    let wrap = (rect.width() * 0.5).clamp(160.0, 420.0);
    let galleys: Vec<Arc<Galley>> = lines
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let (font, col) = if i == 0 {
                (FontId::proportional(13.0), vis.strong_text_color())
            } else {
                (FontId::proportional(11.5), vis.text_color())
            };
            painter.layout(t.clone(), font, col, wrap)
        })
        .collect();
    let w = galleys.iter().map(|g| g.size().x).fold(0.0, f32::max);
    let h: f32 = galleys.iter().map(|g| g.size().y + 2.0).sum();
    let pad = 8.0;
    let r = Rect::from_min_size(
        rect.right_bottom() - egui::vec2(w + 2.0 * pad + 10.0, h + 2.0 * pad + 10.0),
        egui::vec2(w + 2.0 * pad, h + 2.0 * pad),
    );
    painter.rect(
        r,
        6.0,
        vis.window_fill.gamma_multiply(0.95),
        Stroke::new(1.0_f32, accent),
        egui::StrokeKind::Inside,
    );
    let mut y = r.top() + pad;
    for g in galleys {
        let gh = g.size().y;
        painter.galley(egui::pos2(r.left() + pad, y), g, vis.text_color());
        y += gh + 2.0;
    }
}

#[cfg(test)]
#[path = "figure_tests.rs"]
mod tests;
/// 寸法を選んでいるときに数を打てば、その字から書き換えを始める（表のセルと同じ。後ろにカーソル）
pub(super) fn type_to_edit(ui: &mut Ui, combo: Win, view: &mut View) {
    if let (Some(g), None) = (view.dim, view.edit.as_ref()) {
        let t: String = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Text(t) => Some(t.as_str()),
                    _ => None,
                })
                .collect()
        });
        if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit() || ".,".contains(c)) {
            view.start_edit(combo, g);
            if let Some(e) = view.edit.as_mut() {
                e.1 = t;
            }
            let id = egui::Id::unique(("lensbench-dim-edit", g)).with("typed");
            ui.data_mut(|d| d.insert_temp(id, true));
        }
    }
}
