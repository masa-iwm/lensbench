//! 組合せをレイアウト図で組む画面（図・要素の欄・寸法）。組合せの値とプロジェクトへの書き出しは lensbench-docedit。
//!
//! 図は serve の `layout`（断面の図形・面の頂点・玉の範囲）で描き、要素のブロックの id（= 玉・群の名前）で
//! 図の玉と組合せの要素を結ぶ。間隔は CAD 風の寸法線で示し、選んだときだけ入力欄とスライダーを出す。

use egui::{Color32, Key, Modifiers, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use lensbench_docedit::elem::prelude::*;
use lensbench_draw::view2d::Spots;
use lensbench_gui_base::num::Step;
use lensbench_gui_model::catalog::{LensRow, RowKind};

use crate::draw_egui as de;
use crate::json_view::fmt_num;
use crate::state_table::mark;
use lensbench_docedit::doc_view::DocView;
/// 組合せの値（要素・系の条件）とプロジェクトへの書き出し
pub(crate) use lensbench_docedit::elem::*;
use lensbench_docedit::elem_doc::ElemDoc;
use lensbench_docedit::fig_edit::FigEdit;
pub(crate) use lensbench_docedit::figure::SolvedGap;
use lensbench_docedit::figure::{
    can_decenter, drag_mm, elem_arrow, gap_arrow, gap_bounds, within, ElemArrow,
};
use lensbench_docedit::selection::after_elem;
pub(crate) use lensbench_docedit::selection::{FRONT_GAP as STOP_GAP, OBJECT_GAP};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::fields;
use lensbench_gui_model::elem_fields as ef;
use lensbench_gui_model::fields::Kind;
use lensbench_gui_model::refocus::Refocus;
use lensbench_gui_model::state_table::Item;

pub(crate) mod add;
pub(crate) mod beams;
mod bs_fields;
pub(crate) mod element;
pub(crate) use element::ElemChange;
mod figure;
pub(crate) mod join;
mod layout_answer;
pub(crate) mod mech;
pub(crate) mod moved;
pub(crate) mod paths;
mod raw;
pub(crate) mod solved_gap;
#[cfg(test)]
mod win;
use crate::rows_ui::{self, RowCx};
pub(crate) use bs_fields::bs_ports;
use figure::figure;
use lensbench_docedit::bar_edit::BarEdit;
#[cfg(test)]
use lensbench_draw::view2d::cube_of_prism;
pub(crate) use lensbench_gui_model::combo_doc::Win;
#[cfg(test)]
pub(crate) use lensbench_gui_model::combo_doc::{lens_doc, test_doc, test_lens};
#[cfg(test)]
pub(crate) use win::TestWin;

pub(crate) use layout_answer::LayoutAnswer;
pub(crate) use lensbench_draw::layout::LayoutData;

/// レイアウト図の画面の状態（選んだ要素・寸法）
#[derive(Default)]
pub(crate) struct View {
    /// 選んだ要素（[`View::sel`]・[`View::set_sel`]）。文書の選択（`lensbench_docedit::selection`）を描く前に写したもので、
    /// 図・札・キーで選び直すと描いた後に呼ぶ側が選択へ書き戻す（`Core::sel_in`・`Core::sel_out`）
    sel: Option<usize>,
    /// 選んだ群の要素（目立たせるだけ。描く前に写す）
    pub group: Vec<usize>,
    /// 選んだ群の id（描く前に写す）。図で群の要素をつかむと群ごと動かす
    pub group_id: Option<String>,
    /// 群をつかんで動かしている
    group_drag: Option<GroupDrag>,
    /// 2D の図に出すもの（表示の設定、描く前に写す）
    pub show2: lensbench_gui_model::show2::Show2,
    /// 最後に描いた図が低い（[`figure::LOW_FIGURE`] 未満。寸法の数字は選んだ・指した要素だけなので案内を替える）
    low: bool,
    /// 先頭に自動で置く絞り（要素ではない）を選んだ（[`View::select_lead`]。要素を選ぶと外れる）
    lead: bool,
    /// 選んだ寸法（要素 k の後の空気。ほかは [`STOP_GAP`]・[`OBJECT_GAP`]）
    pub dim: Option<usize>,
    /// ドラッグの始まり（ドラッグ中の動きを始まりからの差で決める）
    drag0: Option<Drag0>,
    /// 最後に描いた図の収め方。物を引いている間はこれを使い続ける（動かした系の大きさで図を収め直すと、縮尺が変わって
    /// つかんだ物がポインタから離れる）
    fit: Option<lensbench_draw::view2d::Fit>,
    /// 寸法の数字をその場で書き換え中（寸法、文字、入力欄にフォーカスを渡したか）
    edit: Option<(usize, String, bool)>,
    /// 要素ごとの画面の上の光軸の向き（単位ベクトル、画面の座標）
    axes: Vec<Vec2>,
    /// 要素ごとの画面の上の真ん中（カタログから落としたときの差し込み位置を決める）
    mids: Vec<Option<Pos2>>,
    /// 要素ごとの、真ん中から前と次の側の端までの長さ
    reach: Vec<[f32; 2]>,
    /// 面の表で見る要素（図の要素をダブルクリックした）
    open: Option<usize>,
    /// 要素の欄で押した機構部品（呼ぶ側が選ぶ）
    pub mech: Option<String>,
    /// 像面を近軸の焦点に合わせる（最後の間隔の欄のボタン）
    focus: Option<Refocus>,
    /// 図が xz 面（[`LayoutData::xz`]）
    xz: bool,
    /// 偏心・傾きの操作を止める（展開した図・3D）
    fixed: bool,
    /// 3D 表示（矢印キーは図を回す）
    d3: bool,
    /// 2D の図の拡大縮小・移動を使う（レイアウトのパネルの図。カタログのプレビューは使わない）
    pub nav: bool,
    /// 2D の図の拡大縮小・移動（拡大率の対数は 0 で全体表示、移動は画面の pt）
    zoom: lensbench_draw::view2d::Zoom2,
    /// 面の表で選んだ面（図で目立たせる）
    pub hl_surf: Option<usize>,
    /// ポインタの下の玉の面の範囲（開いた系の図のクリックで面の表の行を選ぶ）
    pub hover_surfs: Option<[usize; 2]>,
    /// 面の頂点の画面の位置（開いた系の図へカタログから落とすとき、差し込む間隔を決める）
    pub surf_pos: Vec<Option<Pos2>>,
    /// 図の矩形（図を画像でコピー・保存するときに切り出す）
    pub fig_rect: Option<egui::Rect>,
    /// ソルブ・ピックアップで決まる寸法。図・欄・キーでは変えず、系の今の値を出す
    pub solved: Vec<SolvedGap>,
    /// 描いた間に利用者が選んだ（同じ物の選び直しと、何も無い所を押したのも。[`View::show_sel`] で戻す）
    pub picked: bool,
    /// キーで頼んだ編集（呼ぶ側が文書の操作で当てる、`Core::apply_fig`）
    pub edits: Vec<FigAct>,
    /// 経路の k 番目の要素に落とした機構部品（カタログの行）
    pub mech_drop: Option<(usize, LensRow)>,
    /// 図の画像を、選んだ背景で写す（図の「…」から。次に図を描くときに頼む）
    pub copy: bool,
}

/// 図・キーの編集
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FigAct {
    /// 文書の操作にする編集
    Edit(lensbench_docedit::fig_edit::FigEdit),
    /// 経路の k 番目の要素のロックを切り替える（見え方）
    Lock(usize),
    /// BS の分岐の欄の編集
    Port(lensbench_docedit::port_edit::PortEdit),
    /// 群の役割・移動と経路の編集
    Bar(BarEdit),
    /// 状態を選ぶ（見え方、None は基本）
    State(Option<String>),
    /// 光束を選ぶ（見え方。文書の `beams` の名前）
    Beam(String),
    /// 文書の操作そのもの（光束・光源の欄と仕上げの窓。作れなければ誤り）
    Doc(Result<Vec<lensbench_project::doc_ops::DocOp>, String>),
}

/// 図でつかんだ群
struct GroupDrag {
    id: String,
    /// 押した画面の点と、そのときの図
    p: Pos2,
    at: Scale,
    /// 始めの移動と、最後に積んだ移動 [mm]
    from: f64,
    last: f64,
}

/// 押したときの図の、つかんだ要素の光軸の向きと 1 mm の画面の長さ。引いている間は変えない（計算し直した図で測ると、
/// 前の結果に引かれて量が行き来する）
#[derive(Clone, Copy)]
struct Scale {
    u: Vec2,
    s: f64,
}

impl Scale {
    /// 画面の動き d の、光軸に沿う量と垂直な量 [mm]
    fn mm(self, d: Vec2) -> (f64, f64) {
        let (a, n) = lensbench_docedit::figure::along(de::vv(self.u), de::vv(d));
        (drag_mm(a, self.s), drag_mm(n, self.s))
    }
}

/// 図の要素のドラッグの始まり
struct Drag0 {
    /// 押した画面の点と、そのときの図
    p: Pos2,
    at: Scale,
    /// 動かす要素と、その始めの前後の間隔と縦の偏心（[`lensbench_docedit::fig_edit::drag_from`]）
    from: Option<(usize, lensbench_docedit::fig_edit::Gaps, f64)>,
    /// 最後に積んだ（光軸に沿う量, 縦の偏心の量）
    last: (f64, f64),
}

/// カタログの行を図・木・面の表へドラッグするときの荷物（カタログの行）
pub(crate) struct DropPart(pub LensRow);

impl DropPart {
    /// 要素の並びに入る品なら、要素・後の空気の初めの値・足したらロックするか（機構部品は None）
    pub(crate) fn block(&self) -> Option<(Block, f64, bool)> {
        (self.0.kind != RowKind::Mech).then(|| lensbench_gui_model::catalog::pick_from(&self.0))
    }
}

impl View {
    /// 画面の外に描き直すときの見え方: 拡大・選択・出す物は同じで、操作の途中の物は持たない
    fn paper(&self) -> View {
        View {
            sel: self.sel,
            group: self.group.clone(),
            show2: self.show2,
            lead: self.lead,
            dim: self.dim,
            nav: self.nav,
            zoom: self.zoom,
            hl_surf: self.hl_surf,
            solved: self.solved.clone(),
            ..View::default()
        }
    }

    /// 要素 k の図の上の真ん中（速さの計測と試験の筋書きがポインタで押す）
    pub(crate) fn mid(&self, k: usize) -> Option<Pos2> {
        self.mids.get(k).copied().flatten()
    }

    /// 図の全体を収める 1 mm の画面の長さ（試験の筋書きが見る）
    #[cfg(test)]
    pub(crate) fn scale(&self) -> f64 {
        self.fit.expect("drawn").fit
    }

    /// 最後に描いた図が低い（操作の案内を替える）
    pub(crate) fn low(&self) -> bool {
        self.low
    }

    /// カタログの行を落とす所を決める物を f に渡す
    fn spots<R>(&self, f: impl FnOnce(Spots) -> R) -> R {
        let mids: Vec<_> = self.mids.iter().map(|m| m.map(de::v)).collect();
        let axes: Vec<_> = self.axes.iter().map(|&u| de::vv(u)).collect();
        f(Spots {
            mids: &mids,
            axes: &axes,
            reach: &self.reach,
            image: self.surf_pos.last().copied().flatten().map(de::v),
        })
    }

    /// 図の縦の向きの偏心の番号（yz 面は y、xz 面は x）
    fn vert(&self) -> usize {
        if self.xz {
            0
        } else {
            1
        }
    }

    /// 編集を積む
    fn push(&mut self, e: FigEdit) {
        self.edits.push(FigAct::Edit(e));
    }

    /// 寸法 g を d 増やす編集を積む（[`gap_bounds`]、[`View::gap_to`]）
    fn gap_by(&mut self, w: Win, g: usize, d: f64) {
        if let Some(v) = self.gap_now(w, g) {
            self.gap_to(w, g, within(gap_bounds(v), v + d));
        }
    }

    /// 寸法 g の、このフレームで積んだ編集の後の値（積んだ編集はまだ文書に当たっていない。同じフレームで寸法と
    /// 動かすが続いても、前の分を見て足す）。積んだ図の編集を正の写しに当て、その行から読む
    fn gap_now(&self, w: Win, g: usize) -> Option<f64> {
        let edits: Vec<&FigEdit> = self
            .edits
            .iter()
            .filter_map(|a| match a {
                FigAct::Edit(e) => Some(e),
                _ => None,
            })
            .collect();
        if edits.is_empty() {
            return w.gap(g);
        }
        let mut q = w.v.on_path(w.p).into_owned();
        // 文書の操作にできない編集は、当てる側（`Core::apply_fig`）も断って文書を変えないので、ここでも飛ばす
        for e in edits {
            if let Some(Ok(ops)) = lensbench_docedit::fig_edit::fig_ops_of(w.p, &q, w.state(), e) {
                if let Ok(x) = lensbench_project::doc_ops::apply(&q, &ops) {
                    q = x;
                }
            }
        }
        let rows = DocView::build(&q, w.v.shown(), w.v).with_inside(w.rows.inside());
        Win {
            p: &q,
            rows: &rows,
            ..w
        }
        .gap(g)
    }

    /// 寸法 g を t にする編集を積む。ソルブで決まる寸法（組合せの値を変えても系ではソルブが値を決め直すので、
    /// 変えたように見えて図が変わらない）と、位置もロックした要素の後の間隔は変えない。今と同じなら積まない
    pub(crate) fn gap_to(&mut self, w: Win, g: usize, t: f64) {
        if SolvedGap::find(&self.solved, g).is_some()
            || after_elem(g).is_some_and(|k| w.rows.fixed(k))
        {
            return;
        }
        if self.gap_now(w, g).is_some_and(|v| v != t) {
            self.push(FigEdit::gap(w.v, w.rows, g, t));
        }
    }

    /// 経路の at 番目の前に要素 p（後の空気 air、lock ならロックして）を差し込む編集を積む。間に入れるときは前の
    /// 空気を半分ずつ分ける（カタログの行を落とす）。足した要素は呼ぶ側が当てた後に選ぶ（`Core::apply_fig`）
    fn insert_at(&mut self, at: usize, p: Block, air: f64, lock: bool) {
        self.push(FigEdit::Insert {
            at,
            pick: Box::new(p),
            air,
            split: true,
            lock,
        });
    }

    /// 図の要素のドラッグの 1 フレーム: 押した点から今の点 p までの動きを、光軸に沿う量
    /// （Shift なら縦の偏心）にして、前のフレームから変わった分だけ編集に積む。始めの値から置き直すので、Shift を
    /// 離せば偏心は戻る。fixed(k) は動かさない要素
    fn drag_frame(&mut self, w: Win, p: Pos2, shift: bool, fixed: impl Fn(usize) -> bool) {
        let Some(((p0, at), (k, gaps, dec), last)) = self
            .drag0
            .as_ref()
            .and_then(|d| Some(((d.p, d.at), d.from?, d.last)))
            .filter(|x| !fixed(x.1 .0))
        else {
            return;
        };
        let (dz, dy) = at.mm(p - p0);
        let now = if shift {
            // 鏡・絞りは偏心で動かさない
            let ok = !self.fixed && k < w.len() && can_decenter(w.rows.kind(k));
            (0.0, if ok { dy } else { 0.0 })
        } else if !self.before_solved(k) {
            (dz, 0.0)
        } else {
            (0.0, 0.0)
        };
        if now.0 != last.0 {
            self.push(FigEdit::Drag {
                k,
                from: gaps,
                d: now.0,
            });
        }
        if now.1 != last.1 {
            let vert = self.vert();
            self.push(FigEdit::Decenter {
                k,
                vert,
                from: dec,
                d: now.1,
            });
        }
        if let Some(d) = self.drag0.as_mut() {
            d.last = now;
        }
    }

    /// 選んだ群の要素 k をつかむ（群の移動を始める）。k が選んだ群の要素でなければ false
    fn grab_group(&mut self, w: Win, k: usize, p: Pos2, at: Scale) -> bool {
        let id = self.group_id.as_ref().filter(|_| self.group.contains(&k));
        let Some(g) = id.and_then(|id| w.rows.groups().iter().find(|g| g.id == *id)) else {
            return false;
        };
        let from = ef::group_shift(g, w.state());
        self.group_drag = Some(GroupDrag {
            id: g.id.clone(),
            p,
            at,
            from,
            last: from,
        });
        true
    }

    /// 群のドラッグの 1 フレーム: 押した点から今の点 p までの光軸に沿う動きを、始めの移動に足す
    fn drag_group(&mut self, w: Win, p: Pos2) {
        let Some(g) = self.group_drag.as_mut() else {
            return;
        };
        let d = g.at.mm(p - g.p).0;
        let x = ((g.from + d) * 100.0).round() / 100.0;
        // 押しただけ（動いていない）なら、始めの値の端数を丸めない
        if d != 0.0 && x != g.last {
            g.last = x;
            self.edits.push(FigAct::Bar(BarEdit::GroupShift {
                group: g.id.clone(),
                state: w.state().map(str::to_string),
                x,
            }));
        }
    }

    /// 経路の k 番目の要素の図の縦の偏心 d mm と傾き a° を足す編集を積む（xz 面では y 軸まわりの傾き。yz 面の x 軸まわりと、画面で同じ
    /// 向きに回るよう符号を変える）
    fn nudge_key(&mut self, k: usize, d: f64, a: f64) {
        if self.fixed || (d == 0.0 && a == 0.0) {
            return;
        }
        let (vert, xz) = (self.vert(), self.xz);
        self.push(FigEdit::Nudge { k, vert, xz, d, a });
    }

    /// 要素 k の画面の上の光軸の向き
    fn axis(&self, k: usize) -> Vec2 {
        self.axes.get(k).copied().unwrap_or(Vec2::X)
    }
}

impl View {
    /// 選んだ要素
    pub(crate) fn sel(&self) -> Option<usize> {
        self.sel
    }

    /// 選ぶ要素を変える
    pub(crate) fn set_sel(&mut self, k: Option<usize>) {
        self.picked = true;
        self.sel = k;
        self.lead = false;
    }

    /// 文書の選択を写す（描く前。寸法をその場で書き換え中なら、寸法が変わったときだけ書き換えをやめる）
    pub(crate) fn show_sel(&mut self, k: Option<usize>, lead: bool, dim: Option<usize>) {
        self.picked = false;
        self.sel = k;
        self.lead = lead;
        if self.dim != dim {
            self.edit = None;
        }
        self.dim = dim;
    }

    /// 先頭に自動で置く絞りを選ぶ（要素の選択は外す）
    pub(crate) fn select_lead(&mut self) {
        self.set_sel(None);
        self.lead = true;
        self.dim = None;
        self.edit = None;
    }

    /// 先頭に自動で置く絞りを選んでいる
    pub(crate) fn lead(&self) -> bool {
        self.lead
    }

    /// 要素 k を選ぶ
    pub(crate) fn select(&mut self, k: usize) {
        self.set_sel(Some(k));
        self.dim = None;
        self.edit = None;
    }

    pub(crate) fn start_edit(&mut self, w: Win, g: usize) {
        let v = w.gap(g).unwrap_or(0.0);
        self.dim = Some(g);
        self.set_sel(None);
        // ソルブで決まる寸法は選ぶだけ（欄に理由を出す）
        if SolvedGap::find(&self.solved, g).is_some() {
            self.edit = None;
            return;
        }
        self.edit = Some((g, dim_text(v), false));
    }
}

/// 寸法の数字の欄に見せる字（1e-4 mm まで）
fn dim_text(v: f64) -> String {
    fmt_num((v * 1e4).round() / 1e4)
}

/// 画面から GUI に頼むこと
#[derive(Clone, Debug)]
pub(crate) enum Act {
    /// 像面を近軸の焦点に合わせる
    Focus(Refocus),
    /// 今の組合せで系を作る
    Build,
    /// 要素 k の面を面の表で見る（図の要素のダブルクリック）
    Open(usize),
    /// 要素 k（から始まる範囲）をユーザーカタログに保存する
    SaveToCatalog(usize),
}

/// レイアウト図（選んだ要素の欄は右の設定の [`settings`]）。面の表で開く要素（ダブルクリックした物）を返す。右の設定は
/// 畳んでいるか小さい画面だと描かれないので、図の側で返す
pub(crate) fn ui(
    ui: &mut Ui,
    w: Win,
    data: Option<&LayoutData>,
    view: &mut View,
    building: bool,
    accent: Color32,
) -> Option<Act> {
    let weak = theme::weak_text(ui.visuals());
    if w.rows.is_empty() {
        let r = ui
            .weak(tr(
                "Add elements from the tree (＋) or the Parts panel to see the layout here (light travels left to right).",
            ))
            .union(ui.allocate_response(ui.available_size(), Sense::hover()));
        if let Some((p, air, lock)) = (r.dnd_release_payload::<DropPart>()).and_then(|p| p.block())
        {
            view.insert_at(0, p, air, lock);
        } else if (r.dnd_hover_payload::<DropPart>()).is_some_and(|p| p.0.kind != RowKind::Mech) {
            ui.painter().rect_stroke(
                r.rect,
                4.0,
                Stroke::new(1.5_f32, accent),
                egui::StrokeKind::Inside,
            );
        }
        return None;
    }
    // 番号は名前から決める。並びの順の番号だと、図の上の見張る数に変更前との差が出入りするたびに変わり、引いている間の
    // ドラッグとキーのフォーカスが切れる
    let (_, rect) = ui.allocate_space(ui.available_size());
    let resp = ui.interact(
        rect,
        ui.scope_id().with("layout figure"),
        Sense::click_and_drag(),
    );
    view.fig_rect = Some(rect);
    lensbench_gui_kit::widgets::name_figure(&resp, || {
        fig_name(data.as_ref().is_some_and(|d| d.d3.is_some())).to_owned()
    });
    let id = resp.id;
    if resp.clicked() || resp.drag_started() {
        resp.request_focus();
    }
    let focused = resp.has_focus();
    if let Some(d) = data {
        view.nav = true;
        figure(ui, rect, &resp, Some(w), d, view, accent);
    } else if building {
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            crate::app::waiting::show(ui, tr("Building the system…"))
        });
    } else {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            tr("The layout appears once the system can be built (the status bar shows what is missing)"),
            egui::FontId::proportional(14.0),
            weak,
        );
    }
    if focused {
        // 矢印キーは図の中で使う（パネルの間の移動に取られない）
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    tab: false,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            )
        });
        keys(ui, w, view);
        ui.painter().rect_stroke(
            rect,
            4.0,
            Stroke::new(1.0_f32, accent.gamma_multiply(0.6)),
            egui::StrokeKind::Inside,
        );
    }
    // カタログの行を落とす: 一番近い要素の前か後ろへ差し込む
    // 別のウィジェット（カタログの行）をドラッグ中は hover_pos が無いので、ポインタの位置を直に見る
    if let Some(q) = ui.ctx().pointer_latest_pos().filter(|q| rect.contains(*q)) {
        if let Some(p) = resp.dnd_hover_payload::<DropPart>() {
            if p.0.kind != RowKind::Mech {
                let at = view.spots(|s| s.insert_at(de::v(q), w.len()));
                drop_marker(ui, rect, view, at, accent);
            } else if let Some((_, m)) = view.spots(|s| s.nearest(de::v(q))) {
                // 機構部品は要素の間でなく、一番近い要素に置く
                let c = ui.painter_at(rect);
                c.circle_stroke(de::pos(m), 16.0, Stroke::new(2.5_f32, accent));
            }
        }
        if let Some(p) = resp.dnd_release_payload::<DropPart>() {
            if let Some((b, air, lock)) = p.block() {
                let at = view.spots(|s| s.insert_at(de::v(q), w.len()));
                view.insert_at(at, b, air, lock);
            } else if let Some((k, _)) = view.spots(|s| s.nearest(de::v(q))) {
                view.mech_drop = Some((k, p.0.clone()));
            }
        }
    }
    view.open.take().map(Act::Open)
}

/// 先頭に自動で置く絞り（図でクリックして選んだ）の設定: 最初の要素までの間隔と、要素にするボタン
/// （径・偏心・傾きを変えるには要素にする。システムの設定の「開口絞り」と同じ）
fn lead_stop_settings(ui: &mut Ui, w: Win, view: &mut View) {
    ui.label(tr("Before the first element (automatic)"));
    if let Some(sv) = SolvedGap::find(&view.solved, STOP_GAP) {
        solved_gap::show(sv, ui, tr("Gap"));
    } else {
        let t0 = w.gap(STOP_GAP).unwrap_or(0.0);
        let mut t = t0;
        fields::row(ui, tr("Gap"), |ui, lbl| {
            value_num(ui, lbl, &mut t, " mm", 0.0);
        });
        // 欄で変えたときだけ（同じフレームに積んだ寸法の編集を打ち消さない）
        if t != t0 {
            view.gap_to(w, STOP_GAP, t);
        }
    }
    if ui
        .button(tr("Make the stop an element"))
        .on_hover_text(tr(
            "Put a \"Stop\" element at the head of the sequence. Drag it in the figure to move it anywhere",
        ))
        .clicked()
    {
        view.push(FigEdit::MakeStop);
    }
}

/// 右の設定の、選んだ要素・寸法・先頭の絞りの欄（何も選んでいなければ選び方の案内）。像面を焦点へ、を返す
pub(crate) fn settings(
    ui: &mut Ui,
    w: Win,
    view: &mut View,
    changed: &mut Option<element::ElemChange>,
) -> Option<Act> {
    element::editor(ui, w, view, changed);
    view.focus.take().map(Act::Focus)
}

/// 右の設定の、選んだ群の欄（役割・移動）。変えたら編集
pub(crate) fn group_settings(ui: &mut Ui, w: Win, id: &str) -> Option<BarEdit> {
    groups_ui(ui, w, &[id.to_string()])
}

/// レイアウト図の AccessKit の名前（2D か 3D か）
fn fig_name(d3: bool) -> &'static str {
    if d3 {
        tr("Layout figure (3D)")
    } else {
        tr("Layout figure (2D)")
    }
}

/// 組合せでない系のレイアウト図（見るだけ。玉・鏡・像面・光線は組合せの図と同じ描き方。カタログの下見）
pub(crate) fn view_only(ui: &mut Ui, d: &LayoutData, h: f32, accent: Color32) {
    // 3D は回す・拡大の操作を受ける
    let sense = if d.d3.is_some() {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), sense);
    lensbench_gui_kit::widgets::name_figure(&resp, || fig_name(d.d3.is_some()).to_owned());
    if resp.clicked() || resp.drag_started() {
        resp.request_focus();
    }
    let mut view = View::default();
    figure(ui, rect, &resp, None, d, &mut view, accent);
}

/// 差し込む位置の印（前後の要素の真ん中の間の縦線）
fn drop_marker(ui: &Ui, rect: Rect, view: &View, at: usize, accent: Color32) {
    let ends = view.spots(|s| s.insert_mark(at, de::v(rect.center())));
    ui.painter_at(rect)
        .line_segment(ends.map(de::pos), Stroke::new(2.5_f32, accent));
}

/// キーボード: [ ] で要素を選ぶ、← → で光軸に沿って動かす（寸法を選んでいればその間隔）、↑ ↓ で偏心、
/// Shift+↑ ↓ で傾き、R で反転、Delete で外す、Ctrl+L でロック（表と同じ）、Esc でやめる。刻みは表と同じ。
/// 寸法を選んで数を打てば書き換えを始める（表のセルと同じ）
/// 図のキー: 選ぶ・寸法と要素を動かす・ロック・反転・消す。編集は [`View::edits`] に積む（組合せは変えない）
fn keys(ui: &mut Ui, w: Win, view: &mut View) {
    let n = w.len();
    // 経路に沿った要素（「位置も」のロックが無い）。中身だけのロックなら動かす・向きを変えるのはできる
    let free = |k: usize| k < n && !w.rows.fixed(k);
    let ev: Vec<(Key, Modifiers)> = ui.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => Some((*key, *modifiers)),
                _ => None,
            })
            .collect()
    });
    figure::type_to_edit(ui, w, view);
    for (key, m) in ev {
        // 刻みは表と同じ（widgets::num::key_step）。Shift は傾きに使う所では刻みに数えない
        let step = lensbench_gui_kit::widgets::num::key_step(m, Step::Gap);
        let fine = lensbench_gui_kit::widgets::num::key_step(
            Modifiers { shift: false, ..m },
            Step::Offset,
        );
        match key {
            Key::OpenBracket if n > 0 => {
                view.set_sel(Some(view.sel.map(|k| (k + n - 1) % n).unwrap_or(n - 1)));
                view.dim = None;
            }
            Key::CloseBracket if n > 0 => {
                view.set_sel(Some(view.sel.map(|k| (k + 1) % n).unwrap_or(0)));
                view.dim = None;
            }
            Key::Escape => {
                view.set_sel(None);
                view.dim = None;
            }
            Key::Enter | Key::F2 => {
                if let Some(g) = view.dim {
                    view.start_edit(w, g);
                }
            }
            // PageUp/PageDown は選んだ寸法を矢印の 10 倍で増減する（表と同じ）
            Key::PageUp | Key::PageDown if view.dim.is_some() => {
                let d =
                    lensbench_gui_base::num::PAGE * if key == Key::PageUp { step } else { -step };
                if let Some(g) = view.dim {
                    view.gap_by(w, g, d);
                }
            }
            // 3D 表示では矢印キーは図を回す（view3d）
            Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown if !view.d3 => {
                // 画面の向き
                let dv = match key {
                    Key::ArrowLeft => Vec2::new(-1.0, 0.0),
                    Key::ArrowRight => Vec2::new(1.0, 0.0),
                    Key::ArrowUp => Vec2::new(0.0, -1.0),
                    _ => Vec2::new(0.0, 1.0),
                };
                if let Some(g) = view.dim {
                    // 寸法: 右・上で広げる
                    view.gap_by(w, g, gap_arrow(de::vv(dv), step));
                } else if let Some(k) = view.sel.filter(|&k| free(k)) {
                    // 要素: 光軸に近い向きの矢印（光軸が斜めでも ← → か ↑ ↓ のどちらか一方）で光軸に沿って
                    // 動かし、もう一方で偏心（Shift で傾き）
                    let u = de::vv(view.axis(k));
                    match elem_arrow(u, de::vv(dv), m.shift, step, fine) {
                        ElemArrow::Slide(d) => {
                            if !view.before_solved(k) {
                                view.push(FigEdit::Shift { k, d });
                            }
                        }
                        ElemArrow::Tilt(a) => view.nudge_key(k, 0.0, a),
                        ElemArrow::Decenter(d) => {
                            if can_decenter(w.rows.kind(k)) {
                                view.nudge_key(k, d, 0.0);
                            }
                        }
                    }
                }
            }
            Key::L if m.command => {
                if let Some(k) = view.sel.filter(|&k| k < n) {
                    view.edits.push(FigAct::Lock(k));
                }
            }
            Key::R if m.is_none() => {
                let k = view.sel.filter(|&k| free(k));
                if let Some(a) = k.and_then(|k| reverse_act(w, k)) {
                    view.edits.push(a);
                }
            }
            Key::F if m.is_none() => {
                if let Some(k) = view
                    .sel
                    .filter(|&k| free(k) && w.rows.kind(k) == ElemKind::Splitter)
                {
                    view.push(FigEdit::Flip(k));
                }
            }
            Key::Delete => {
                // 外すのは中身だけのロック（カタログの玉の既定）でもできる。「位置も」ロックした要素は外さない
                if let Some(k) = view.sel.filter(|&k| free(k)) {
                    view.push(FigEdit::Remove(k));
                    view.set_sel(None);
                    view.dim = None;
                }
            }
            _ => {}
        }
    }
}

/// 行 k の要素を反転する編集（R のキー・木の操作で。反転できない種類なら None、反転できないカタログの品なら理由の誤り）
pub(crate) fn reverse_act(w: Win, k: usize) -> Option<FigAct> {
    use lensbench_docedit::elem_doc::{can_reverse, reverse_refusal};
    let id = w.rows.rows.get(k)?.id.as_str();
    if can_reverse(w.p, w.state(), id) {
        return Some(FigAct::Edit(FigEdit::Reverse { k, faces: None }));
    }
    reverse_refusal(w.p, w.state(), id).map(|why| FigAct::Doc(Err(why)))
}

fn role_combo(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, role: &mut String) {
    let cur = ef::ROLES
        .iter()
        .find(|r| r.0 == role.as_str())
        .map_or(role.clone(), |r| tr(r.1).to_string());
    egui::ComboBox::from_id_salt(id)
        .selected_text(cur)
        .show_ui(ui, |ui| {
            for (k, name) in ef::ROLES {
                ui.selectable_value(role, k.to_string(), tr(name));
            }
        })
        .response
        .accessible_name(tr("Role"));
}

/// .zmx の取り込みの玉モードの群（玉の境を手で直す）
fn zgroups_ui(ui: &mut Ui, p: &mut Block) {
    let mut remove = None;
    let path = p.source_file().to_string();
    let mut gs = p.zgroups();
    let hint = tr("Group .zmx surfaces from–to into one group (lens/group parameters). Without groups, one per lens automatically");
    for (i, g) in gs.iter_mut().enumerate() {
        fields::row_marked(
            ui,
            tr("Lens groups"),
            hint,
            |_| (),
            |ui, _| {
                ui.add(
                    lensbench_gui_kit::widgets::Num::new(&mut g.from)
                        .range(1..=9999)
                        .prefix(tr("Surface ")),
                );
                let lbl = ui.label("〜");
                ui.add(lensbench_gui_kit::widgets::Num::new(&mut g.to).range(1..=9999))
                    .labelled_by(lbl.id);
                lensbench_gui_kit::widgets::word(ui, &mut g.name, |t| {
                    t.hint_text(tr("Name")).desired_width(50.0)
                });
                role_combo(ui, ("zg_role", path.as_str(), i), &mut g.role);
                if ui.small_button("✖").on_hover_text(tr("Remove")).clicked() {
                    remove = Some(i);
                }
            },
        );
    }
    if let Some(i) = remove {
        gs.remove(i);
    }
    let name = if gs.is_empty() { tr("Lens groups") } else { "" };
    let add = fields::row_marked(
        ui,
        name,
        hint,
        |_| (),
        |ui, _| ui.small_button(tr("+ Group")).clicked(),
    );
    if add {
        let from = gs.last().map_or(p.range()[0].max(1), |g| g.to + 1);
        gs.push(ZGroup {
            from,
            to: from,
            ..Default::default()
        });
    }
    p.with_zgroups(|v| *v = gs);
}

/// 群の役割と移動。群の名前は要素の欄の「群」で付ける。状態を選んでいれば移動はその状態の値。
/// only の群だけ（要素の入っている群か、選んだ群）。変えたら編集（文書の操作にする）
fn groups_ui(ui: &mut Ui, w: Win, only: &[String]) -> Option<BarEdit> {
    let mut edit = None;
    for d in (w.rows.groups().iter()).filter(|g| only.contains(&g.id)) {
        let n = d.id.clone();
        // 入れ子なら、どの群の値かを名前に添える
        let name = |t: &str| ef::group_label(t, &n, only.len() > 1);
        let mut role = d.role.clone();
        fields::row(ui, &name(tr("Role")), |ui, _| {
            role_combo(ui, ("g_role", n.as_str()), &mut role);
        });
        if role != d.role {
            edit = Some(BarEdit::GroupRole {
                group: n.clone(),
                role,
            });
        }
        let mut on = ef::group_on(d, w.state());
        let was = on;
        let item = Item::On(n.clone());
        fields::row_marked(
            ui,
            &name(tr("Part of the system")),
            "",
            |ui| mark::mark(ui, item),
            |ui, _| {
                ui.checkbox(&mut on, "ON")
                    .on_hover_text(ef::group_on_hint(w.state()));
            },
        );
        if on != was {
            edit = Some(BarEdit::GroupOn {
                group: n.clone(),
                state: w.state().map(str::to_string),
                on,
            });
        }
        let was = ef::group_off_air(d);
        let mut air = was;
        let off = name(tr("When OFF"));
        fields::row(ui, &off, |ui, _| {
            let text = |air: bool| tr(ef::OFF_MODES[usize::from(air)]);
            egui::ComboBox::from_id_salt(("g_off", n.as_str()))
                .selected_text(text(air))
                .show_ui(ui, |ui| {
                    for x in [false, true] {
                        ui.selectable_value(&mut air, x, text(x));
                    }
                })
                .response
                .accessible_name(&off);
        });
        if air != was {
            edit = Some(BarEdit::GroupOff {
                group: n.clone(),
                air,
            });
        }
        if moved::row(ui, &name(tr("Shift")), &format!("{n}.shift")) {
            continue;
        }
        let cur = ef::group_shift(d, w.state());
        let mut x = cur;
        let hint = tr("Positive along the light. Added to the gap before and subtracted from the gap after. With the group selected in the tree, dragging any of its elements in the figure moves it too");
        fields::row_marked(
            ui,
            &name(tr("Shift")),
            hint,
            |ui| mark::group(ui, &n),
            |ui, lbl| {
                value_num(ui, lbl, &mut x, " mm", f64::NEG_INFINITY);
            },
        );
        if let Some(t) = ef::shift_state(w.state()) {
            ui.label(RichText::new(t).small().color(theme::state(ui.visuals())));
        }
        if x != cur {
            edit = Some(BarEdit::GroupShift {
                group: n.clone(),
                state: w.state().map(str::to_string),
                x,
            });
        }
    }
    edit
}

/// 要素の群の欄。groups は組合せにある群の名前（補完）。変えたら群の道 group を書き換える
fn group_field(ui: &mut Ui, group: &mut Vec<String>, groups: &[String]) {
    // 入れ子の群は外から内へ「/」で区切る（G1/G2）
    let mut text = group.join("/");
    let hint = tr("Consecutive elements with the same name form one group (role and shift below, or with the group selected in the tree). Nested groups go from outer to inner separated by / (G1/G2). In Lens Data, select surfaces with Shift and right-click to make a group");
    let changed = fields::row_marked(
        ui,
        tr("Group name"),
        hint,
        |_| (),
        |ui, _| {
            let none = tr("Off");
            lensbench_gui_kit::widgets::name_edit::name_edit(
                ui,
                &mut text,
                80.0,
                none,
                groups,
                |_| Ok(()),
            )
            .on_hover_text(hint)
            .changed()
        },
    );
    if changed {
        *group = crate::group_edit::group_path_of(&text);
    }
}

/// 「状態ごとの値」の節（[`ef::state_rows`]）
fn state_fields(ui: &mut Ui, d: &mut ElemDoc, st: Option<&str>, cx: &RowCx) {
    for (part, per, r) in ef::state_rows(d, st) {
        let mark = |ui: &mut Ui| {
            mark::elem(ui, |id| per.item(&id).unwrap_or(Item::On(id)));
        };
        ui.add_enabled_ui(!part.held(d), |ui| match (&per, &r.kind) {
            (ef::Per::On, Kind::Check { get, set }) => {
                let mut on = get(d, r.i);
                fields::row_marked(ui, &r.name, "", mark, |ui, _| {
                    ui.checkbox(&mut on, "ON").on_hover_text(&*r.hint);
                });
                if on != get(d, r.i) {
                    set(d, r.i, on);
                }
            }
            (ef::Per::Config, _) => {
                rows_ui::draw(ui, d, &r, cx, mark);
            }
            _ => {
                rows_ui::draw(ui, d, &r, cx, |_| ());
            }
        });
    }
}

/// 名前 lbl の間隔・移動の欄
fn value_num(ui: &mut Ui, lbl: egui::Id, v: &mut f64, unit: &str, min: f64) {
    let max = lensbench_gui_base::num::max_of(unit);
    ui.add(
        lensbench_gui_kit::widgets::Num::new(v)
            .step(Step::Gap)
            .max_decimals(4)
            .range(min.max(-max)..=max)
            .suffix(unit),
    )
    .labelled_by(lbl);
}

/// 面の並びの面の並びと種類。半径・コーニック・厚さ・ガラス・半直径はレンズデータの表で編集し、
/// ここでは面の種類・足す・消すと、偏光子・波長板・Jones・座標ブレークの値（表の列に無いもの）だけを出す
fn surf_table(ui: &mut Ui, e: &mut ElemDoc, cx: &RowCx) {
    let (k, weak) = (cx.k, theme::weak_text(ui.visuals()));
    let mut rows = e.pick.surf_rows();
    let n = rows.len();
    let (mut del, mut add) = (None, None);
    ui.label(
        RichText::new(tr(
            "Radius, conic, thickness and semi-diameter are edited in the Lens Data table (surfaces in air only)",
        ))
        .small()
        .color(weak),
    );
    for (i, r) in rows.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.label(RichText::new((i + 1).to_string()).color(weak));
            egui::ComboBox::from_id_salt(("surf_kind", k, i))
                .selected_text(r.kind.label())
                .show_ui(ui, |ui| {
                    for x in ef::SURF_KINDS {
                        ui.selectable_value(&mut r.kind, x, x.label());
                    }
                })
                .response
                .accessible_name(tr("Surface type"));
            if r.kind == SurfKind::Standard && (r.special() || r.acts()) {
                ui.label(
                    RichText::new(tr("Special surface (values in the Lens Data table)"))
                        .small()
                        .color(weak),
                );
            } else if r.kind == SurfKind::Standard {
                let rad = if r.radius == 0.0 {
                    "∞".to_string()
                } else {
                    format!("{}", r.radius)
                };
                ui.label(
                    RichText::new(format!("R {rad}  t {}", r.t))
                        .small()
                        .color(weak),
                );
            }
            if ui
                .small_button("＋")
                .on_hover_text(tr("Add a surface after"))
                .clicked()
            {
                add = Some(i);
            }
            if ui
                .add_enabled(n > 1, egui::Button::new("✖").small())
                .on_hover_text(tr("Remove surface"))
                .clicked()
            {
                del = Some(i);
            }
        });
        if r.kind == SurfKind::Standard {
            continue;
        }
        // 種類ごとの値は 1 行に 1 つ（波長板の 11 個を横に並べない）
        ui.indent(("surf_vals", k, i), |ui| {
            rows_ui::list(ui, r, cx, |r| {
                let mut rows = ef::surf_rows(r);
                if r.kind == SurfKind::Coordbrk {
                    // 座標ブレークの数は名前だけで分かるので、単位を付けない
                    let bare =
                        |r: lensbench_gui_model::fields::Row<SurfRow>| r.with(|n| n.unit = "");
                    rows = rows.into_iter().map(bare).collect();
                }
                rows
            })
        });
    }
    let add = add.map(|i| ef::insert_row(&mut rows, i));
    if let Some(i) = del {
        rows.remove(i);
    }
    ef::write_rows(e, &rows, add, del);
}

#[cfg(test)]
#[path = "combo_tests.rs"]
mod tests;
