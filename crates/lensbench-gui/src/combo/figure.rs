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
use egui::{Align2, FontId, Galley, Painter};
use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::figure as df;
use lensbench_draw::axis_points;
use lensbench_draw::geom::Rect2;
use lensbench_draw::view2d as d2;
pub(super) use lensbench_draw::view2d::{Dim, Xform, LOW_FIGURE};
use lensbench_gui_base::colors;
use lensbench_gui_base::num::Pull;
use lensbench_gui_kit::widgets::cell_ime;
use lensbench_gui_model::fields::gap_step;
use lensbench_gui_model::show2;
use std::sync::Arc;

/// 3D の図で押した物を選ぶ。2D と同じく、要素・何も無い所を押したら機構部品の選びは外し、選んでいる部品をもう一度押すと外す。
/// ms は選んでいる部品、返すのは押した後の部品（部品を押したときの要素の選びは右の欄の側が決める）
fn click3(view: &mut View, ms: Option<&str>, hit: crate::view3d::Click3) -> Option<String> {
    use crate::view3d::Click3;
    match hit {
        Click3::Mech(n) => return (ms != Some(n.as_str())).then_some(n),
        Click3::El(k) => view.set_sel(Some(k)),
        Click3::Open(k) => {
            view.select(k);
            view.open = Some(k);
        }
        Click3::Empty => view.set_sel(None),
    }
    view.dim = None;
    None
}

fn panning(ui: &Ui, resp: &egui::Response) -> bool {
    lensbench_gui_kit::widgets::pan_zoom_pans(ui, resp, false)
}

/// 2D の図の拡大縮小・移動・全体表示・戻る。操作はほかの図と同じ [`lensbench_gui_kit::widgets::pan_zoom`]（レイアウトのパネルの
/// 図なので素のホイールでも拡大縮小）: 中ボタン・Space＋左のドラッグで移動（タッチは何も無い所の 1 本指・2 本指、[`interact`]）、右下の＋・－・囲んで拡大（Ctrl＋左ドラッグ
/// でも）、Home キー・何も無い所のダブルクリック（[`interact`]）・「全体」で全体表示。＋・－・0・F・矢印・Backspace は
/// 要素も寸法も選んでいない間だけ（選んでいる間は矢印などが要素・寸法を動かす）。inner は図を描く所（画面。
/// 全体表示のときの中心はその中心）
fn navigate(ui: &mut Ui, inner: Rect, resp: &egui::Response, view: &mut View) {
    let opts = lensbench_gui_kit::widgets::NavOpts {
        full: true,
        redraws: true,
        keys: view.sel.is_none() && view.dim.is_none() && view.edit.is_none(),
        ..lensbench_gui_kit::widgets::NavOpts::FIGURE
    };
    let mut pz = lensbench_gui_kit::widgets::pan_zoom(ui, resp, opts);
    if lensbench_gui_kit::widgets::fig_nav::history(ui, resp, &pz, &mut view.zoom) {
        return;
    }
    // ダブルクリックは要素・寸法線の上では別の役なので、ここでは Home と「全体」だけ（何も無い所は interact）
    pz.reset &= !resp.double_clicked();
    view.zoom.apply(&pz, de::rect2(inner));
}

/// 図を描き、クリック・ドラッグを扱う。背景を選んだ画像の頼みがあれば、同じ見え方で画面の外にも描く
pub(super) fn figure(
    ui: &mut Ui,
    rect: Rect,
    resp: &egui::Response,
    w: Option<Win>,
    d: &LayoutData,
    view: &mut View,
    accent: Color32,
) {
    use lensbench_gui_kit::image_util::{halved, redraw_figure};
    use lensbench_gui_kit::widgets::fig_nav;
    if std::mem::take(&mut view.copy) {
        fig_nav::request_shot(ui.ctx(), resp, true, fig_nav::image_back(ui.ctx()));
    }
    draw(ui, rect, resp, w, d, view, accent);
    fig_nav::redraw_on(ui, resp, |back| {
        // 3D の網の縁はなめらかに塗らないので、2 倍で描いて縮める
        let fine = if d.d3.is_some() { 2.0 } else { 1.0 };
        let ppp = ui.ctx().pixels_per_point() * fine;
        let img = redraw_figure(ui, resp, back, ppp, |ui, resp| {
            draw(ui, resp.rect, resp, w, d, &mut view.paper(), accent);
        });
        if fine > 1.0 {
            let size = resp.rect.size() * ui.ctx().pixels_per_point();
            halved(&img, [size.x, size.y].map(|v| v.round() as usize))
        } else {
            img
        }
    });
}

fn draw(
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
        view.reach.clear();
        // 機構部品も選べる（組合せの図だけ。2D と同じく欄の品番と選択を分け合う）
        let mech_sel = combo
            .is_some()
            .then(|| super::mech::selected(ui.ctx()))
            .flatten();
        let ms = mech_sel.as_deref();
        if let Some(hit) = crate::view3d::show(
            ui,
            resp,
            view.nav,
            sc,
            &d.configs,
            &owner,
            view.sel,
            &view.group,
            ms,
            combo.is_some(),
            accent,
            crate::nsc_view::stray(ui.ctx()).as_ref(),
        ) {
            super::mech::select(ui.ctx(), click3(view, ms, hit).as_deref());
        }
        if let Some(m) = ms.and_then(|n| mechanics.iter().find(|m| m.name == n)) {
            let vis = ui.visuals().clone();
            mech_card(
                &ui.painter_at(rect),
                &vis,
                rect,
                &super::mech::card(ui.ctx(), m),
                accent,
            );
        }
        return;
    }
    let vis = ui.visuals().clone();
    let weak = theme::weak_text(&vis);
    let painter = ui.painter_at(rect);
    crate::view3d::ground(&painter, rect, &vis);
    let mut legend = crate::view3d::legend(&painter, resp, rect, &d.configs, d.hidden_rays, weak);
    // 図の外・無限遠の点の断り（拡大・移動で変わらないよう、全体表示の写し方で見る）
    if let Some(f) = d2::fit(&layout2(d), de::rect2(rect), dv.is_empty(), legend.height) {
        let whole = f.xform(lensbench_draw::geom::V2::ZERO, 0.0);
        let notes = view.show2.outside(&d.points, whole, de::rect2(rect));
        legend = crate::view3d::add_notes(&painter, rect, legend, &notes, weak);
    }
    let Some((xf, inner)) = xform(ui, rect, resp, dv.is_empty(), d, view, legend.height) else {
        return;
    };
    view.surf_pos = d
        .vertices
        .iter()
        .map(|v| v.map(|p| de::pos(xf.to(p))))
        .collect();
    view.xz = d.xz;
    view.low = rect.height() < LOW_FIGURE;
    let names = de::rect(legend.below(de::rect2(rect)));
    let (sc, elems) = scene(&painter, names, inner, xf, lead_semi, dv, d, view, weak);
    view.axes = sc.axes.iter().map(|&u| de::vec(u)).collect();
    view.mids = sc.mids.iter().map(|m| m.map(de::pos)).collect();
    view.reach = sc.reach.clone();
    // ドラッグの始まりは、数 px 動いて始まった所でなく押した所の物（薄い玉をつかみ損ねない）
    let at = (resp.drag_started())
        .then(|| ui.input(|i| i.pointer.press_origin()))
        .flatten()
        .or(resp.interact_pointer_pos())
        .or(lensbench_gui_kit::image_util::pointed(resp));
    let h = d2::hits(&sc, de::rect2(rect), at.map(de::v));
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
        &colors::style2(vis.dark_mode, de::rgba(accent)),
        ms,
    );
    de::paint2(&painter, prims);
    let points = point_marks(&painter, de::rect2(names), xf, d, &sc, view, &vis);
    de::paint2(
        &painter,
        axis_points::prims(&points, de::rect2(rect), look(&vis)),
    );
    crate::view3d::paint_legend(&painter, &legend, &vis);
    // 非順次の枝（解析の結果から。展開した図は位置が合わないので描かない）
    if let Some(st) = crate::nsc_view::stray(ui.ctx()).filter(|_| !d.unfold) {
        de::paint2(&painter, st.prims2(xf, d.xz));
    }
    if let Some(m) = mech_sel.as_deref().and_then(pick) {
        mech_card(
            &painter,
            &vis,
            rect,
            &super::mech::card(ui.ctx(), m),
            accent,
        );
    }
    // 縮尺（レイアウトのパネルの図。OpticStudio と同じく左下）
    if view.nav {
        lensbench_gui_kit::widgets::scale_bar::draw(
            &painter,
            rect.left_bottom() + egui::vec2(12.0, -6.0),
            Align2::LEFT_BOTTOM,
            xf.s,
            lensbench_draw::scale::max_width(rect.width()),
            weak,
        );
    }
    if view.nav {
        if let Some(p) = pointed(ui, resp) {
            if view.show2.cursor {
                cursor(ui, &painter, rect, p, d, xf);
            }
            point_tip(&painter, rect, &points, d, p, &vis);
        }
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

/// 指している点。ドラッグの間（動かす物に重なる）と、画像に写す間は無し
fn pointed(ui: &Ui, resp: &egui::Response) -> Option<egui::Pos2> {
    let shot = lensbench_gui_kit::widgets::fig_nav::pending_shot(ui.ctx());
    lensbench_gui_kit::image_util::pointed(resp)
        .filter(|_| !resp.dragged() && shot.is_none_or(|s| s.fig != resp.id))
}

fn look(vis: &egui::Visuals) -> d2::CursorLook {
    d2::CursorLook {
        ink: de::rgba(vis.text_color()),
        weak: de::rgba(theme::weak_text(vis)),
        back: de::rgba(vis.extreme_bg_color),
    }
}

/// 指した点 p の座標とクロスライン（[`d2::cursor`]）。写し方を戻すだけで、光線の計算はしない
fn cursor(ui: &Ui, painter: &Painter, rect: Rect, p: egui::Pos2, d: &LayoutData, xf: Xform) {
    let vis = ui.visuals();
    let text = lensbench_gui_base::text::figure_point(xf.from(de::v(p)), xf.s, d.xz, d.unfold);
    let mut measure = crate::view3d::measure(painter, vis.text_color());
    let prims = d2::cursor(xf, de::rect2(rect), de::v(p), text, look(vis), &mut measure);
    de::paint2(painter, prims);
}

/// 光軸の上の点の印（名前は、要素の名前と寸法の数字を避けて置く）
fn point_marks(
    painter: &Painter,
    area: Rect2,
    xf: Xform,
    d: &LayoutData,
    sc: &d2::Scene,
    view: &View,
    vis: &egui::Visuals,
) -> Vec<axis_points::Mark> {
    axis_points::marks(
        &d.points,
        &|p| view.show2.point(p),
        &show2::point_name,
        xf,
        area,
        &sc.texts(),
        &mut crate::view3d::measure(painter, vis.text_color()),
    )
}

/// 指した光軸の上の点の説明
fn point_tip(
    painter: &Painter,
    rect: Rect,
    marks: &[axis_points::Mark],
    d: &LayoutData,
    p: egui::Pos2,
    vis: &egui::Visuals,
) {
    let q = de::v(p);
    let Some(m) = axis_points::hit(marks, q) else {
        return;
    };
    let lines = m.of.iter().map(|&i| show2::point_tip(&d.points[i]));
    let mut measure = crate::view3d::measure(painter, vis.text_color());
    let prims = axis_points::tip(lines.collect(), q, de::rect2(rect), look(vis), &mut measure);
    de::paint2(painter, prims);
}

/// 図の範囲から画面への写し方と、図を収める範囲（[`d2::fit`]）。描くものが無ければ None。
/// top は重ねた図の一覧の高さ。物を引いている間は、つかんだときの写し方のまま（離したら収め直す）。
/// レイアウトのパネルの図では、ここで拡大縮小・移動の操作も受ける
fn xform(
    ui: &mut Ui,
    rect: Rect,
    resp: &egui::Response,
    empty: bool,
    d: &LayoutData,
    view: &mut View,
    top: f32,
) -> Option<(Xform, Rect)> {
    let f = d2::fit(&layout2(d), de::rect2(rect), empty, top)?;
    let pulling = resp.dragged_by(egui::PointerButton::Primary)
        && (view.drag0.is_some()
            || view.group_drag.is_some()
            || ui.data(|d| d.get_temp::<(usize, Pull)>(dim_drag_id()).is_some()));
    let f = view.fit.filter(|_| pulling).unwrap_or(f);
    view.fit = Some(f);
    let inner = de::rect(f.inner);
    if view.nav {
        navigate(ui, inner, resp, view);
    }
    Some((f.xform(view.zoom.pan, view.zoom.log), inner))
}

/// 寸法の数字を引いている間の覚えの id
fn dim_drag_id() -> egui::Id {
    egui::Id::unique("lensbench-dim-drag")
}

/// serve の `layout` の結果のうち 2D の図に要るもの
fn layout2(d: &LayoutData) -> d2::Layout2<'_> {
    d2::Layout2 {
        solids: &d.solids,
        plates: &d.plates,
        mechs: &d.mechs,
        rays: &d.rays,
        vertices: &d.vertices,
        axes: &d.axes,
        stop: d.stop,
        stop_semi: d.stop_semi,
        ends: &d.ends,
    }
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
    let mut elems = df::elems(dv, &spans, d.xz, xf.s);
    if !view.show2.names {
        elems.iter_mut().for_each(|e| e.label.clear());
    }
    let gaps = if view.show2.dims {
        df::gaps(dv, d, &spans)
    } else {
        Vec::new()
    };
    let doc = d2::Doc2 {
        elems: &elems,
        gaps: &gaps,
        gap_text: &|g| df::gap_text(dv, &view.solved, g),
        lead_semi,
        lead_stop: dv.lead_stop,
        lead_sel: view.lead(),
        sel: view.sel,
        also: &view.group,
        dim: view.dim,
        hl_surf: view.hl_surf,
    };
    // 字は塗るときと同じ色で測る（多くは弱い色。組んだ字の覚えを塗るときにも使う）
    let mut measure = |t: &str, f: lensbench_draw::prim::Font| {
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
            view.zoom = d2::Zoom2::default();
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
            // 要素の無い所の機構部品の壁: その部品を選ぶ（説明を図の右下に、欄を右の設定に出す）
            super::mech::select(ui.ctx(), Some(n));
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
                view.zoom.pan += de::vv(resp.drag_delta());
            }
        } else {
            ui.data_mut(|d| d.remove::<bool>(tp));
        }
    }
    // 移動・囲んで拡大のドラッグは要素を選ぶ・動かす役をしない
    let pan_drag = view.nav
        && (touch_pan || panning(ui, resp) || lensbench_gui_kit::widgets::box_zooming(ui, resp));
    // 寸法の数字（Alt なら寸法線も）のドラッグはその間隔を増減する（数の変え方は表のセルの Alt+ドラッグと同じ）
    let dd = dim_drag_id();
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
            ui.data_mut(|d| d.insert_temp(dd, (g, Pull::new(v, gap_step(g)))));
            view.dim = Some(g);
            view.set_sel(None);
        }
    }
    if let (Some((g, mut pull)), Some(c)) = (ui.data(|d| d.get_temp::<(usize, Pull)>(dd)), combo) {
        if resp.drag_stopped() || !resp.dragged() {
            ui.data_mut(|d| d.remove::<(usize, Pull)>(dd));
        } else {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            let m = resp.drag_delta();
            lensbench_gui_kit::widgets::num::pull_by(ui, &mut pull, m.x - m.y);
            ui.data_mut(|d| d.insert_temp(dd, (g, pull)));
            view.gap_to(c, g, df::within(df::gap_bounds(pull.start()), pull.value()));
        }
        return;
    }
    if resp.drag_started_by(egui::PointerButton::Primary) && !pan_drag {
        // 引いていると分かるまでに動いた分も数える
        let p = ui.input(|i| i.pointer.press_origin());
        let group = match (h.el, p, combo) {
            (Some(k), Some(p), Some(w)) => view.grab_group(w, k, p, Scale { u: view.axis(k), s }),
            _ => false,
        };
        if let Some(k) = h.el.filter(|_| !group) {
            view.set_sel(Some(k));
            view.dim = None;
        }
        if let (Some(p), Some(combo), false) = (p, combo, group) {
            let vert = view.vert();
            let from = view
                .sel
                .and_then(|k| {
                    let from = lensbench_docedit::fig_edit::drag_from_doc(
                        &combo.v.on_path(combo.p),
                        combo.state(),
                        k,
                        vert,
                    )?;
                    Some((k, from))
                })
                .map(|(k, (gaps, dec))| (k, gaps, dec));
            let u = view.sel.map_or(Vec2::X, |k| view.axis(k));
            view.drag0 = Some(super::Drag0 {
                p,
                at: Scale { u, s },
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
            if view.group_drag.is_some() {
                view.drag_group(combo, p);
            } else {
                view.drag_frame(combo, p, ui.input(|i| i.modifiers.shift), fixed);
            }
        }
    }
    if resp.drag_stopped() {
        view.drag0 = None;
        view.group_drag = None;
    }
}

/// 寸法の数字のその場の入力欄（Enter・Tab・外をクリックで決める、Esc でやめる）
fn dim_edit(ui: &mut Ui, resp: &egui::Response, combo: Win, view: &mut View, dims: &[Dim]) {
    let mut done = None;
    if let Some((g, text, focused)) = view.edit.as_mut() {
        let lo = df::gap_range(*g)[0];
        let was = super::dim_text(combo.gap(*g).unwrap_or(0.0));
        if let Some(r) = dims
            .iter()
            .find(|dm| dm.g == *g)
            .map(|dm| de::rect(dm.text))
        {
            let r =
                Rect::from_center_size(r.center(), egui::vec2(r.width().max(40.0) + 36.0, 20.0));
            let te_id = egui::Id::unique(("lensbench-dim-edit", *g));
            // 字を変えたか（変えずに決めたら、見せている丸めた数を書かない）
            let changed_id = te_id.with("changed");
            let now = ui
                .data(|d| d.get_temp::<bool>(changed_id).unwrap_or(false))
                .then(|| text.clone());
            let dropped = cell_ime::before(ui, te_id, now.as_deref());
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
            if te.changed() {
                // Ctrl+Z で元の字に戻したら、変えていないのと同じ
                let typed = !lensbench_gui_kit::widgets::cell::undone(ui);
                ui.data_mut(|d| d.insert_temp(changed_id, typed));
            }
            if let Some(back) = cell_ime::after(ui, te_id, dropped) {
                ui.data_mut(|d| d.insert_temp(changed_id, back.is_some()));
                *text = back.unwrap_or_else(|| was.clone());
            }
            if !*focused || te.gained_focus() {
                // 全選択（打てば今の数字が置き換わる。表のセルと同じ）。打ち込みで始めたら後ろにカーソル
                let typed = ui.data_mut(|d| d.remove_temp::<bool>(te_id.with("typed")));
                if !*focused {
                    ui.data_mut(|d| d.insert_temp(changed_id, typed == Some(true)));
                }
                lensbench_gui_kit::widgets::cell::start(ui, &te, text, &was, typed != Some(true));
                *focused = true;
            } else if te.lost_focus() {
                let (esc, enter) =
                    ui.input(|i| (i.key_pressed(Key::Escape), i.key_pressed(Key::Enter)));
                let v = text
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= lo);
                let err_id = te_id.with("err");
                if !esc && v.is_none() {
                    // 数でない・範囲の外の値は黙って捨てず、欄を残して赤枠にする（Esc でやめる）
                    ui.data_mut(|d| d.insert_temp(err_id, true));
                    *focused = false;
                } else {
                    ui.data_mut(|d| d.remove::<bool>(err_id));
                    // Enter・Esc で終えたら図にフォーカスを戻す（寸法は選んだまま、← → が効く）
                    if esc || enter {
                        resp.request_focus();
                    }
                    let changed = ui.data_mut(|d| d.remove_temp::<bool>(changed_id));
                    let same = changed != Some(true);
                    done = Some((*g, if esc || same { None } else { v }));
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
                te.on_hover_text(tr("A number (Esc to cancel)"));
            }
        } else {
            done = Some((*g, None));
        }
    }
    if let Some((g, v)) = done {
        view.edit = None;
        if let Some(v) = v {
            view.gap_to(combo, g, v);
        }
    }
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
        let ok = |c: char| c.is_ascii_digit() || ".,-".contains(c);
        if !t.is_empty() && t.chars().all(ok) {
            view.start_edit(combo, g);
            if let Some(e) = view.edit.as_mut() {
                e.1 = t;
            }
            let id = egui::Id::unique(("lensbench-dim-edit", g)).with("typed");
            ui.data_mut(|d| d.insert_temp(id, true));
        }
    }
}
