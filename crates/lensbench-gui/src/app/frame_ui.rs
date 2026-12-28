//! 区画の枠を描く: 左に構造、右端に結果、右に設定、中央の下に表、残りに図。境はドラッグで動かし（ダブルクリックで
//! 既定）、図のほかはたためる（端の帯。押すと開く）。大きさとたたみはアプリの設定（[`Frame`]）が覚え、どこまで
//! 入るかの決め方は egui に依らない [`Frame::place`]。どの区画も別の窓に出せる（閉じると本体に戻す。窓の位置と大きさも
//! 設定が覚える）。
//!
//! 見出しは 1 行。表の区画はタブの行が見出しを兼ね（タブは分割でき、1 枚ずつ別の窓に出せる）、ほかは区画の名前。右端に
//! 別の窓へ・たたむの印。小さい画面の下のタブと図・結果の切り替えは [`super::narrow`]。見出しのダブルクリックでその区画だけを枠いっぱいに広げ、もう一度か Esc で戻す（覚えない）

use super::*;
use crate::layout::Areas;
use lensbench_gui_base::frame::{Area, Frame, Placed, Shown, Side, Tier, View, STRIP};
use lensbench_gui_model::menu::area_title;

/// 区画の見出しの高さ（表の区画のタブの行も同じ）
pub(super) const HEAD: f32 = 24.0;
/// 境のつかむ所の太さ
const GRIP: f32 = 6.0;
/// 表の区画を割る向き: 窓の幅（論理ピクセル）がこれ以上なら左右、狭ければ上下
const SPLIT_SIDE_W: f32 = 1600.0;
/// 狭い窓でも、上下に割った片方がこれより低くなる（見出しと数行しか入らない）なら左右に割る
const SPLIT_MIN_H: f32 = 180.0;
/// 1 区画ずつの段で、構造の区画を左から重ねる幅
const DRAWER_W: f32 = 360.0;
/// 別の窓へのボタンの字（egui のフォントにある字。OS のフォントにしか無い字は四角になることがある）
pub(super) const TO_WINDOW: &str = "🗗";
/// 広げた区画を戻すボタンの字（戻すキー）
const UNZOOM: &str = "Esc";

/// たたむボタンの字（区画の寄る向き。[`TO_WINDOW`] と同じく egui のフォントにある字）
pub(super) fn fold_icon(a: Area) -> &'static str {
    match a.side() {
        Side::Left => "⏴",
        Side::Right => "⏵",
        _ => "⏷",
    }
}

/// パネルの中身のまわりの余白
pub(super) const PANE_MARGIN: egui::Margin = egui::Margin::same(10);

/// 枠の画面の様子（保存しない）
#[derive(Default)]
pub(super) struct AreasUi {
    /// 最後に触った区画（パネルの順送り）
    pub(super) last: Option<Area>,
    /// たたんでいる間にパネルを足した・選んだ区画（帯に印。開くと消す）
    pub(super) marks: std::collections::BTreeSet<Area>,
    /// 1 区画ずつの段で出している区画（無ければ図）
    pub(super) one: Option<Area>,
    /// 1 区画ずつの段で、キーでプロパティを出す前の区画
    back: Option<Area>,
    /// 前のフレームは、隠れる区画の書きかけの欄に値を決めさせるために、前の並べ方のまま描いた
    held: bool,
    /// 前のフレームの窓の段
    pub(super) tier: Tier,
    /// 1 区画ずつの段の下のタブの場所（試験の口が見る）と、帯の全体
    pub(super) tabs: Vec<(Area, egui::Rect)>,
    pub(super) bar: Option<egui::Rect>,
    /// 窓が狭くてその場だけ帯にした区画（1 区画ずつの段では構造）を、図の上に重ねて開いている
    pub(super) drawer: Option<Area>,
    /// 前のフレームで重ねて描いた区画
    drawn_drawer: Option<Area>,
    /// 一時的に枠いっぱいに広げている区画
    pub(super) zoomed: Option<Area>,
    /// Esc で広げた・重ねた区画を戻さないか: 前のフレームの終わりに欄・メニュー・窓が開いていた（Esc はそれを閉じる）
    esc_busy: bool,
    /// 前のフレームの終わりの選択の版（Esc で選択が外れたフレームでは広げた区画を戻さない）
    sel_rev: u64,
    /// キー（F6）で移った区画と、これからフォーカスを移すか
    pub(super) keyed: Option<Area>,
    pub(super) key_to: bool,
    /// 組むのほかのワークスペースで、左の区画に出す一覧
    pub(super) list: Vec<lensbench_gui_model::menu::Row>,
    /// 前のフレームの区画の見え方（試験の口が見る）
    pub(super) placed: Option<Placed>,
}

/// たたんだ帯の文字: 開くと出る中身の名前。表の区画は見出しがタブなので、タブの名前を並べる
fn strip_text(a: Area, areas: &Areas, s: Space) -> String {
    let tabs: Vec<String> = match a {
        Area::Table => areas.panes(a).map(|p| p.title()).collect(),
        _ => Vec::new(),
    };
    if tabs.is_empty() {
        area_title(a, s).to_string()
    } else {
        tabs.join(" · ")
    }
}

impl AreasUi {
    /// 区画を枠いっぱいに広げる・戻す
    fn toggle_zoom(&mut self, a: Area) {
        self.zoomed = (self.zoomed != Some(a)).then_some(a);
        self.drawer = None;
        self.marks.remove(&a);
    }

    /// 1 区画ずつの段で区画を出す。構造は左から重ねる（出ていれば閉じる）
    fn show_one(&mut self, a: Area, toggle: bool) {
        self.marks.remove(&a);
        self.last = Some(a);
        self.back = None;
        if a == Area::Structure {
            self.drawer = (!toggle || self.drawer != Some(a)).then_some(a);
        } else {
            self.one = Some(a);
            self.drawer = None;
        }
    }

    /// 窓の段が替わった: 1 区画ずつになったら、最後に触った区画から始める
    fn set_tier(&mut self, t: Tier) {
        if t == self.tier {
            return;
        }
        self.tier = t;
        self.drawer = None;
        if t == Tier::One {
            self.one = self.last.filter(|&a| a != Area::Structure);
        }
        self.zoomed = None;
        self.tabs.clear();
        self.bar = None;
    }

    /// このフレームの並べ方
    fn place(&self, frame: &Frame, window: f32, full: egui::Rect) -> Placed {
        match self.zoomed {
            _ if self.tier == Tier::One => frame.place_one(self.one.unwrap_or(Area::Figure)),
            Some(a) => Placed::only(self.tier, Some(a)),
            None => frame.place(window, full.width(), full.height()),
        }
    }

    /// 並べ方が `next` に替わると隠れる区画があり、欄に書いている途中なら、前の並べ方（と重ねていた区画）。フォーカスを
    /// 外すので、もう 1 フレームだけ前のまま描けば欄が値を決める（描かれない欄は、フォーカスを失ったことに気づけない）
    fn hold(
        &mut self,
        ctx: &egui::Context,
        frame: &Frame,
        next: &Placed,
    ) -> Option<(Placed, Option<Area>)> {
        let held = std::mem::take(&mut self.held);
        let (prev, was) = (self.placed.as_ref()?, self.drawn_drawer);
        if held || !ctx.text_edit_focused() {
            return None;
        }
        let mut before = Area::ALL
            .into_iter()
            .filter(|&a| prev.in_main(a) || was == Some(a));
        // 別の窓に出した区画は、その窓で描き続ける
        let hides = before
            .clone()
            .any(|a| !next.in_main(a) && self.drawer != Some(a));
        if !hides || before.any(|a| frame.is_away(a)) {
            return None;
        }
        ctx.memory_mut(|m| m.stop_text_input());
        ctx.request_repaint();
        self.held = true;
        Some((prev.clone(), was))
    }
}

impl App {
    /// 区画の枠と中のパネル
    pub(super) fn show_areas(&mut self, ui: &mut Ui) -> ViewerOut {
        self.card_edit_in();
        let ctx = ui.ctx().clone();
        let items = self.window_palette(|k| matches!(k, windows::WinKey::Area(_)));
        let doc = self.window_doc();
        let mut areas = std::mem::take(&mut self.c.d.lay.areas);
        let mut frame = self.c.s.frame.clone();
        let mut st = std::mem::take(&mut self.areas_ui);
        st.list = lensbench_gui_model::menu::space_rows(self);
        let mut viewer = Viewer {
            c: &mut self.c,
            to_window: Vec::new(),
            added: Vec::new(),
            dragging: None,
            head_twice: false,
        };
        st.set_tier(narrow::tier(&ctx));
        let tab = match st.tier {
            Tier::One => narrow::area_tabs(ui, &frame, &mut st, viewer.c.s.space),
            _ => None,
        };
        if !narrow::phone(&ctx) {
            let to = space_ui::rail(ui, viewer.c.s.space);
            viewer.c.msgs.extend(to);
        }
        // 地はウィンドウを消した色（`App::clear_color`）をそのまま見せる。塗らずに、地の色だけ egui に教える
        // （送る欄の端は、この色へ薄れる）
        let ground = egui::Frame::NONE.fill(ui.visuals().window_fill());
        let info = egui::UiStackInfo::new(egui::UiKind::Frame).with_frame(ground);
        ui.scope_builder(egui::UiBuilder::new().ui_stack_info(info), |ui| {
            frame_ui(ui, &mut areas, &mut frame, &mut st, &mut viewer);
        });
        // 別の窓の中のドックのタブは、本体の外へ引きずっても別の窓にしない（座標が本体の窓のものでない）
        let dragging = viewer.dragging.take();
        let mut pal = (&mut self.palette, &items[..]);
        let wins = &mut self.wins;
        windows::area_windows(
            &ctx,
            (&mut areas, &mut frame, &mut st),
            (wins, &mut pal, &doc),
            &mut viewer,
        );
        viewer.dragging = dragging;
        let out = ViewerOut {
            to_window: viewer.to_window,
            added: viewer.added,
            dragging: viewer.dragging,
        };
        board_ui::card_edit_out(&mut self.c.d.p.board_ui, &mut areas);
        self.c.d.lay.areas = areas;
        if frame != self.c.s.frame {
            self.c.s.frame = frame;
        }
        self.areas_ui = st;
        if let Some(a) = tab {
            self.show_area(a, true);
        }
        out
    }

    /// 1 区画ずつの段で区画を出す（下のタブ・メニュー・パレット）。別の窓に出していれば、その窓を前に出す
    fn show_area(&mut self, a: Area, toggle: bool) {
        if self.c.s.frame.is_away(a) {
            self.wins.raise(windows::WinKey::Area(a));
        } else {
            self.areas_ui.show_one(a, toggle);
        }
    }

    /// 最後に触った区画（無ければ図）で選んでいるパネル（試験の口）
    #[cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]
    pub(crate) fn focused_pane(&self) -> Option<&Pane> {
        let areas = &self.c.d.lay.areas;
        areas
            .shown(self.areas_ui.last.unwrap_or(Area::Figure))
            .or_else(|| areas.tabs().next())
    }

    /// 中くらいの幅で中央に出すものを次へ（図 → 半分 → 結果）。1 区画ずつの段では図と結果を行き来する
    pub(super) fn next_view(&mut self) {
        match self.areas_ui.tier {
            Tier::Wide => {}
            Tier::Mid => self.set_view(self.c.s.frame.mid_view().next()),
            Tier::One if self.areas_ui.one == Some(Area::Results) => {
                self.show_area(Area::Figure, false)
            }
            Tier::One => self.show_area(Area::Results, false),
        }
    }

    /// 中くらいの幅で中央に出すものを選ぶ
    pub(super) fn set_view(&mut self, v: View) {
        self.areas_ui.zoomed = None;
        self.c.s.frame.set_view(v);
        if v != View::Figure {
            self.areas_ui.marks.remove(&Area::Results);
        }
    }

    /// 区画をたたむ・開く（メニュー・パレット・帯から）。開いたら印を消す
    /// 1 区画ずつの段では、開くとその区画を出す。中くらいの幅の結果は、図との切り替え
    pub(super) fn fold_area(&mut self, a: Area, on: bool) {
        if self.areas_ui.tier == Tier::One {
            if !on {
                self.show_area(a, false);
            }
            return;
        }
        self.areas_ui.zoomed = None;
        if self.areas_ui.tier == Tier::Mid && a == Area::Results {
            self.set_view(if on { View::Figure } else { View::Both });
        } else {
            self.c.s.frame.fold(a, on);
        }
        if !on {
            self.areas_ui.marks.remove(&a);
            self.areas_ui.drawer = None;
        }
    }

    /// 選んだ物のプロパティを出し、キーのフォーカスを移す。たたんでいれば開く。1 区画ずつの段では、出ていれば前に
    /// 出していた区画に戻る
    pub(super) fn show_properties(&mut self) {
        let a = Area::Settings;
        let one = self.areas_ui.tier == Tier::One && !self.c.s.frame.is_away(a);
        if one && self.areas_ui.one == Some(a) && self.areas_ui.drawer.is_none() {
            let back = self.areas_ui.back.take().unwrap_or(Area::Figure);
            return self.show_area(back, false);
        }
        let back = self.areas_ui.drawer.or(self.areas_ui.one);
        self.fold_area(a, false);
        // 区画を替えると戻る先は消えるので、替えた後に覚える
        self.areas_ui.back = back.filter(|_| one);
        if self.c.s.frame.is_away(a) {
            return self.wins.raise(windows::WinKey::Area(a));
        }
        self.c.fx.push(super::msg::Effect::LeaveMenus);
        let st = &mut self.areas_ui;
        (st.last, st.keyed, st.key_to) = (Some(a), Some(a), true);
    }

    /// 区画を枠いっぱいに広げる・戻す（パレットから）
    pub(super) fn zoom_area(&mut self, a: Area) {
        if self.areas_ui.tier == Tier::One {
            return self.show_area(a, false);
        }
        self.areas_ui.toggle_zoom(a);
    }

    /// Esc: 重ねた区画を閉じ、無ければ広げた区画を戻す。欄・メニュー・窓を閉じる Esc と、選択を外す Esc では戻さない（もう一度押すと戻る）
    pub(super) fn unzoom_on_esc(&mut self, ctx: &egui::Context) {
        let esc = ctx.input(|i| i.key_pressed(Key::Escape));
        let rev = self.c.d.p.sel.rev();
        let st = &mut self.areas_ui;
        if esc && !st.esc_busy && st.sel_rev == rev && st.drawer.take().is_none() {
            st.zoomed = None;
        }
        st.sel_rev = rev;
        st.esc_busy = self.palette.open
            || self.wins.dragging()
            || self.c.help_open
            || ctx.text_edit_focused()
            || egui::Popup::is_any_open(ctx)
            || ctx.memory(|m| m.top_modal_layer().is_some());
    }

    /// 区画を別の窓に出す（true）・本体に戻す（false）
    pub(super) fn area_window(&mut self, a: Area, on: bool) {
        if on {
            self.c.s.frame.detach(a);
        } else {
            self.c.s.frame.attach(a);
            self.wins.forget(windows::WinKey::Area(a));
        }
    }

    /// パネルを選んだ・足した区画がたたんであれば帯に印（勝手には開かない）。別の窓なら前に出す。1 区画ずつの段では
    /// その区画に替える
    pub(super) fn mark_if_folded(&mut self, a: Area) {
        self.areas_ui.last = Some(a);
        if self.areas_ui.tier == Tier::One {
            return self.show_area(a, false);
        }
        // 中くらいの幅で結果だけを出しているときに図を選んだら、並べる
        let frame = &mut self.c.s.frame;
        let mid = self.areas_ui.tier == Tier::Mid;
        if mid && a == Area::Figure && frame.view == View::Results && !frame.is_away(a) {
            frame.set_view(View::Both);
        }
        // ほかの区画を広げていれば戻す（選んだパネルが見えるように）
        if self.areas_ui.zoomed.is_some_and(|z| z != a) {
            self.areas_ui.zoomed = None;
            if !self.c.s.frame.is_away(a) && !self.c.s.frame.is_folded(a) {
                return;
            }
        }
        if self.c.s.frame.is_away(a) {
            self.wins.raise(windows::WinKey::Area(a));
            return;
        }
        // 前のフレームで帯だったか（中央を埋めている表は、たたんだ印があっても見えている）。まだ並べていなければ
        // たたんだ印で
        let folded = match self.areas_ui.placed.as_ref() {
            Some(p) => matches!(p.get(a), Shown::Strip { .. }),
            None => self.c.s.frame.is_folded(a),
        };
        if folded {
            self.areas_ui.marks.insert(a);
        }
    }
}

/// [`Viewer`] がこのフレームに集めた操作（区画の外で当てる）
pub(super) struct ViewerOut {
    pub(super) to_window: Vec<(u64, Option<u64>)>,
    pub(super) added: Vec<(Option<egui_dock::NodePath>, Kind)>,
    pub(super) dragging: Option<u64>,
}

fn frame_ui(
    ui: &mut Ui,
    areas: &mut Areas,
    frame: &mut Frame,
    st: &mut AreasUi,
    viewer: &mut Viewer<'_>,
) {
    let full = ui.available_rect_before_wrap();
    st.zoomed = st.zoomed.filter(|&a| !frame.is_away(a));
    let mut placed = st.place(frame, ui.ctx().content_rect().width(), full);
    // 隠れる区画に書きかけの欄があれば、このフレームだけ前の並べ方のまま描く
    let mut after = None;
    if let Some((p, d)) = st.hold(ui.ctx(), frame, &placed) {
        placed = p;
        after = Some(std::mem::replace(&mut st.drawer, d));
    }
    if !placed.in_main(Area::Results) && !frame.is_away(Area::Results) {
        let spot = |p: &Pane| match &p.kind {
            Kind::Analysis(a) if a.cmd == "spot" => Some((p.id, viewer.c.outdated(p.id, a))),
            _ => None,
        };
        let card = areas.cards.iter().find_map(spot);
        viewer.c.key_values = Some(card);
    }
    let panel_frame = egui::Frame::central_panel(&ui.ctx().global_style())
        .inner_margin(egui::Margin::ZERO)
        .fill(egui::Color32::TRANSPARENT);
    // 外側から: 左・右端・右・下、残りに図。中くらいの幅で図と並べる結果は、表の上の中央の右側
    let halves = placed.tier == Tier::Mid && placed.results.is_open();
    let order = if halves {
        [Area::Structure, Area::Settings, Area::Table, Area::Results]
    } else {
        [Area::Structure, Area::Results, Area::Settings, Area::Table]
    };
    let mut lines = Vec::new();
    for a in order {
        let shown = placed.get(a);
        if shown == Shown::Away {
            continue;
        }
        let panel = match a.side() {
            Side::Left => egui::Panel::left(("area", a)),
            Side::Right => egui::Panel::right(("area", a)),
            _ => egui::Panel::bottom(("area", a)),
        };
        let r = panel
            .resizable(false)
            .show_separator_line(false)
            .exact_size(shown.extent())
            .frame(panel_frame)
            .show(ui, |ui| match shown {
                Shown::Open(_) => open_area(ui, a, areas, frame, st, viewer),
                Shown::Strip { auto } => {
                    let s = viewer.c.s.space;
                    let names = (area_title(a, s), strip_text(a, areas, s));
                    strip(ui, a, auto, names, frame, st)
                }
                Shown::Away => {}
            });
        if let Shown::Open(v) = shown {
            let name = area_title(a, viewer.c.s.space);
            lines.push(grip(
                ui,
                (a, name),
                r.response.rect,
                v,
                &placed,
                frame,
                full,
            ));
        }
    }
    egui::CentralPanel::default()
        .frame(panel_frame)
        .show(ui, |ui| match placed.center {
            Some(a) => open_area(ui, a, areas, frame, st, viewer),
            None => {
                ui.vertical_centered(|ui| {
                    ui.add_space(24.0);
                    ui.weak(tr("The figure and the tables are in separate windows"));
                });
            }
        });
    // 境の線は区画と同じ層に（上の層に描くと、境に重ねた窓の上に透ける）
    ui.painter().extend(lines);
    // その場だけ帯にした区画を図の上に重ねる（外を押すか Esc で閉じる）
    let one = |a| placed.tier == Tier::One && !frame.is_away(a);
    let open = st
        .drawer
        .filter(|&a| one(a) || matches!(placed.get(a), Shown::Strip { .. }));
    if let Some(a) = open {
        drawer(
            ui,
            a,
            areas,
            frame,
            st,
            viewer,
            drawer_rect(a, full, &placed),
        );
    } else {
        st.drawer = None;
    }
    if let Some(d) = after {
        st.drawer = d;
    }
    viewer.c.key_values = None;
    st.drawn_drawer = open;
    st.placed = Some(placed);
}

/// 見出しの印のボタン（字と名前と説明）
fn head_icon(ui: &mut Ui, icon: &str, name: String, tip: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(icon).small()).frame(false))
        .accessible_name(name)
        .on_hover_text(tip)
}

/// 区画を別の窓に出すボタン。表の区画はタブ 1 枚か全部かを選ぶ
fn to_window_button(
    ui: &mut Ui,
    a: Area,
    areas: &Areas,
    frame: &mut Frame,
    viewer: &mut Viewer<'_>,
) {
    let name = trf(
        "Open {} in a separate window",
        &[&area_title(a, viewer.c.s.space)],
    );
    let b = head_icon(ui, TO_WINDOW, name, tr("Open in a separate window"));
    if a == Area::Table {
        egui::Popup::menu(&b).show(|ui| {
            for p in areas.panes(a) {
                if ui.button(p.title()).clicked() {
                    viewer.to_window.push((p.id, None));
                }
            }
            if !frame.is_away(a) {
                ui.separator();
                if ui.button(tr("All tables")).clicked() {
                    frame.detach(a);
                }
            }
        });
    } else if b.clicked() {
        // Web 版は区画の窓が本体の中にしか出ないので、パネルをブラウザの別の窓に出す
        match areas.fixed(a).filter(|_| cfg!(target_arch = "wasm32")) {
            Some(p) => viewer.to_window.push((p.id, None)),
            None => frame.detach(a),
        }
    }
}

/// 表の区画を 2 つに割る・1 つに戻すボタン（字のフォントに依らないよう、割った形を線で描く）
fn split_button(ui: &mut Ui, areas: &mut Areas) {
    let height = (areas.table.main_surface().iter())
        .filter_map(|n| n.rect())
        .fold(0.0_f32, |h, r| h.max(r.height()));
    let side = ui.ctx().content_rect().width() >= SPLIT_SIDE_W || height / 2.0 < SPLIT_MIN_H;
    let split = areas.table_split();
    let can = split || areas.panes(Area::Table).nth(1).is_some();
    let name = if split {
        tr("Put the tables back in one row of tabs")
    } else {
        tr("Split the tables in two")
    };
    let b = ui
        .add_enabled(
            can,
            egui::Button::new("")
                .frame(false)
                .min_size(egui::vec2(18.0, 16.0)),
        )
        .accessible_name(name)
        .on_hover_text(name)
        .on_disabled_hover_text(tr("Add another table first"));
    let r = egui::Rect::from_center_size(b.rect.center(), egui::vec2(11.0, 9.0));
    let line = egui::Stroke::new(1.0_f32, ui.style().interact(&b).fg_stroke.color);
    let p = ui.painter();
    p.rect_stroke(r, 1.0, line, egui::StrokeKind::Inside);
    if !split && side {
        p.vline(r.center().x, r.y_range(), line);
    } else if !split {
        p.hline(r.x_range(), r.center().y, line);
    }
    if b.clicked() {
        if split {
            areas.join_table();
        } else {
            areas.split_table(side);
        }
    }
}

/// 見出しの右端のボタン（右から並べる）。`win` は別の窓の中
fn head_buttons(
    ui: &mut Ui,
    a: Area,
    areas: &mut Areas,
    frame: &mut Frame,
    st: &mut AreasUi,
    viewer: &mut Viewer<'_>,
    win: bool,
) {
    if !win && st.tier != Tier::One {
        if st.zoomed == Some(a) {
            let name = trf("Restore {}", &[&area_title(a, viewer.c.s.space)]);
            if head_icon(ui, UNZOOM, name, tr("Restore (Esc)")).clicked() {
                st.zoomed = None;
            }
        } else if frame.can_fold(a) {
            // 中央を埋めている表（図を別の窓に出したとき）はたたまない
            let name = trf("Collapse {}", &[&area_title(a, viewer.c.s.space)]);
            if head_icon(ui, fold_icon(a), name, tr("Collapse")).clicked() {
                if st.tier == Tier::Mid && a == Area::Results {
                    frame.set_view(View::Figure);
                } else {
                    frame.fold(a, true);
                }
            }
        }
    }
    to_window_button(ui, a, areas, frame, viewer);
    // 図と結果の切り替え: 図の見出し（図が隠れていれば結果の見出し）
    let has_switch = match a {
        Area::Figure => true,
        Area::Results => frame.mid_view() == View::Results || frame.is_away(Area::Figure),
        _ => false,
    };
    if !win && has_switch && st.tier == Tier::Mid && st.zoomed.is_none() {
        narrow::view_switch(ui, frame);
    }
    if a == Area::Table {
        split_button(ui, areas);
    }
}

/// 見出しの行の地（表の区画のタブの行と同じ色と下の線）
pub(super) fn head_fill(ui: &Ui, rect: egui::Rect) {
    let bar = egui_dock::Style::from_egui(ui.style()).tab_bar;
    let p = ui.painter();
    p.rect_filled(rect, 0.0, bar.bg_fill);
    p.hline(rect.x_range(), rect.bottom() - 0.5, (1.0, bar.hline_color));
}

/// 本体で開いた区画: 見出しの 1 行（名前・別の窓へ・たたむ。表はタブ）と中身
fn open_area(
    ui: &mut Ui,
    a: Area,
    areas: &mut Areas,
    frame: &mut Frame,
    st: &mut AreasUi,
    viewer: &mut Viewer<'_>,
) {
    if a == Area::Table {
        return area_body(ui, a, areas, frame, st, viewer, false);
    }
    let size = egui::vec2(ui.available_width(), HEAD);
    let (head, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    head_fill(ui, head);
    // 地のダブルクリックで広げる（ボタンは後に描くので、上にある）
    let resp = head_click(ui, a, head, 0);
    if resp.double_clicked() && st.tier != Tier::One {
        st.toggle_zoom(a);
    }
    let mut hu = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("head")
            .max_rect(head.shrink2(egui::vec2(6.0, 1.0)))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    // タッチの画面で大きくした部品の高さのままだと、見出しの行の下へはみ出す
    hu.spacing_mut().interact_size.y = HEAD - 2.0;
    head_buttons(&mut hu, a, areas, frame, st, viewer, false);
    hu.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        let name = area_title(a, viewer.c.s.space);
        ui.add(egui::Label::new(name).truncate().selectable(false));
    });
    area_body(ui, a, areas, frame, st, viewer, false);
}

/// 見出しの地の応答（ダブルクリックで広げる・戻す）
fn head_click(ui: &Ui, a: Area, rect: egui::Rect, k: usize) -> egui::Response {
    ui.interact(
        rect,
        egui::Id::unique(("area-head", a, k)),
        egui::Sense::click(),
    )
    .on_hover_text(tr(
        "Double-click to enlarge this area, again or Esc to restore",
    ))
}

/// 区画の中身: 構造は木と部品、図・設定はパネル、表はタブ（見出しを兼ねる）、結果はボードの格子。`win` は別の窓の中
pub(super) fn area_body(
    ui: &mut Ui,
    a: Area,
    areas: &mut Areas,
    frame: &mut Frame,
    st: &mut AreasUi,
    viewer: &mut Viewer<'_>,
    win: bool,
) {
    let rect = ui.available_rect_before_wrap();
    if ui.input(|i| i.pointer.any_pressed())
        && ui
            .ctx()
            .pointer_interact_pos()
            .is_some_and(|p| rect.contains(p))
    {
        st.last = Some(a);
    }
    let keyed = key_stop(ui, a, rect, st);
    // 広げても・別の窓に出しても同じ id（スクロールの位置などを保つ）
    let at = egui::UiBuilder::new()
        .scope_id(egui::Id::unique(("area-body", a)))
        .max_rect(rect);
    ui.scope_builder(at, |ui| match a {
        Area::Structure if viewer.c.s.space != Space::Build => {
            space_ui::list_ui(ui, &st.list, viewer.c);
        }
        Area::Structure => {
            // 上に構造の木、下に部品の検索（カタログ）。境はドラッグで動かす
            // 木の既定の高さは行の全部が入る分（閉じても変えない）で、区画の 4 割まで
            let want = viewer.c.tree_height() / ui.available_height().max(1.0);
            let (mut tree, mut rest) =
                crate::split::two(ui, "structure", (want.min(0.4), 0.4), 120.0);
            viewer.c.tree_ui(&mut tree);
            parts_head(&mut rest, areas, viewer);
            pane_body(&mut rest, a, areas, viewer);
        }
        Area::Figure | Area::Settings => pane_body(ui, a, areas, viewer),
        Area::Results => board_ui::board_ui(ui, areas, viewer),
        Area::Table => table_ui(ui, areas, frame, st, viewer, win),
    });
    // 中身の地に隠れないよう、中身の後に描く
    if keyed {
        let line = egui::Stroke::new(2.0_f32, ui.visuals().selection.stroke.color);
        let p = ui.painter().with_clip_rect(rect);
        p.rect_stroke(rect, 0.0, line, egui::StrokeKind::Inside);
    }
}

/// キー（F6）で区画に入る所: フォーカスがあれば true（区画を線で囲む）。Tab で中の最初の欄へ
fn key_stop(ui: &Ui, a: Area, rect: egui::Rect, st: &mut AreasUi) -> bool {
    if st.keyed != Some(a) {
        return false;
    }
    let id = egui::Id::unique(("area-key", a));
    let r = ui.interact(rect, id, egui::Sense::focusable_noninteractive());
    if std::mem::take(&mut st.key_to) {
        r.request_focus();
    } else if !r.has_focus() {
        st.keyed = None;
        return false;
    }
    true
}

/// 構造の区画の下半分（部品）の見出し: 名前と、部品だけを別の窓に出すボタン
fn parts_head(ui: &mut Ui, areas: &Areas, viewer: &mut Viewer<'_>) {
    let Some(p) = areas.fixed(Area::Structure) else {
        return;
    };
    let size = egui::vec2(ui.available_width(), HEAD);
    let (head, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    head_fill(ui, head);
    let mut hu = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("head")
            .max_rect(head.shrink2(egui::vec2(6.0, 1.0)))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    let name = trf("Open {} in a separate window", &[&p.title()]);
    let tip = tr("Open in a separate window");
    if head_icon(&mut hu, TO_WINDOW, name, tip).clicked() {
        viewer.to_window.push((p.id, None));
    }
    hu.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.add(egui::Label::new(p.title()).truncate().selectable(false));
    });
}

/// 決まったパネル 1 枚の区画の中身（入らなければ縦に送る）。パネルを別の窓に出している間は、その窓を出すボタン
fn pane_body(ui: &mut Ui, a: Area, areas: &mut Areas, viewer: &mut Viewer<'_>) {
    let rect = ui.available_rect_before_wrap();
    ui.painter()
        .rect_filled(rect, 0.0, ui.visuals().window_fill());
    let Some(pane) = areas.fixed_mut(a).and_then(|p| p.as_mut()) else {
        ui.vertical_centered(|ui| {
            ui.add_space(12.0);
            ui.weak(tr("This panel is in a separate window"));
            if ui.button(tr("Show the window")).clicked() {
                let own = layout::TOOLS.iter().find(|t| t.panel.area() == a);
                viewer.added.extend(own.map(|t| (None, t.panel.into())));
            }
        });
        return;
    };
    ui.push_id(("pane", pane.id), |ui| {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new().inner_margin(PANE_MARGIN).show(ui, |ui| {
                    // 残りの高さを使う図は、区画の高さいっぱいに
                    ui.expand_to_include_rect(ui.available_rect_before_wrap());
                    viewer.c.pane_ui(ui, pane);
                });
            });
    });
}

/// 表の区画: タブ（見出しを兼ねる。右端に割る・別の窓へ・たたむの印）と表。空なら足す一覧
fn table_ui(
    ui: &mut Ui,
    areas: &mut Areas,
    frame: &mut Frame,
    st: &mut AreasUi,
    viewer: &mut Viewer<'_>,
    win: bool,
) {
    let a = Area::Table;
    let rect = ui.available_rect_before_wrap();
    let head = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), HEAD));
    let empty = areas.panes(a).next().is_none();
    if empty {
        head_fill(ui, head);
    }
    // 見出しの地（割っているときは両側のタブの行）。タブとボタンは後に描くので、上にある
    let mut bars: Vec<egui::Rect> = (areas.table.main_surface().iter())
        .filter(|n| n.is_leaf())
        .filter_map(|n| n.rect())
        .map(|r| egui::Rect::from_min_size(r.min, egui::vec2(r.width(), HEAD)))
        .filter(|r| r.is_positive() && rect.contains_rect(*r))
        .collect();
    if empty {
        bars = vec![head];
    }
    let mut zoom = false;
    if !win {
        for (k, r) in bars.into_iter().enumerate() {
            zoom |= head_click(ui, a, r, k).double_clicked();
        }
    }
    // ボタンの幅は前のフレームで測ったもの（egui_dock はタブの行の左右の余白を先に決める）
    let key = egui::Id::unique("table-head-buttons");
    let w = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or(72.0);
    if empty {
        ui.vertical_centered(|ui| {
            ui.add_space(HEAD + 12.0);
            ui.weak(tr("No panel"));
            let b = ui.button(tr("＋ Add a panel"));
            egui::Popup::menu(&b).show(|ui| {
                if let Some(k) = menus::add_list(ui, a) {
                    viewer.added.push((None, k));
                }
            });
        });
    } else {
        let mut style = egui_dock::Style::from_egui(ui.ctx().global_style().as_ref());
        style.tab_bar.corner_radius = egui::CornerRadius::ZERO;
        style.tab_bar.height = HEAD;
        style.tab_bar.inner_margin.right = (w + 6.0).clamp(0.0, 127.0) as i8;
        style.tab.tab_body.inner_margin = PANE_MARGIN;
        // タブを端へ引くとその側に割れる（真ん中の小さな印を狙わせない）
        style.overlay.overlay_type = egui_dock::OverlayType::HighlightedAreas;
        DockArea::new(&mut areas.table)
            .id(egui::Id::unique(("dock", a)))
            .style(style)
            .show_add_buttons(true)
            .show_add_popup(true)
            .show_leaf_collapse_buttons(false)
            .show_leaf_close_all_buttons(false)
            // フロートの窓を本体の外まで動かせるように（外に置くと別の OS の窓にする）
            .window_bounds(egui::Rect::EVERYTHING)
            .show_inside(ui, viewer);
    }
    let mut hu = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("head")
            .max_rect(head.shrink2(egui::vec2(6.0, 1.0)))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    head_buttons(&mut hu, a, areas, frame, st, viewer, win);
    let now = hu.min_rect().width();
    if (now - w).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(key, now));
        ui.ctx().request_repaint();
    }
    if (zoom | std::mem::take(&mut viewer.head_twice)) && !win && st.tier != Tier::One {
        st.toggle_zoom(a);
    }
}

/// たたんだ区画の帯（中身の名前 shown。押すと開く。たたんでいる間に選んだ・足したパネルがあれば印）
fn strip(
    ui: &mut Ui,
    a: Area,
    auto: bool,
    (name, shown): (&str, String),
    frame: &mut Frame,
    st: &mut AreasUi,
) {
    let rect = ui.available_rect_before_wrap();
    let resp = ui
        .interact(
            rect,
            egui::Id::unique(("area-strip", a)),
            egui::Sense::click(),
        )
        .accessible_name(trf("Open {}", &[&name]))
        .on_hover_text(trf("Open {}", &[&name]));
    let v = ui.visuals();
    let fill = if resp.hovered() {
        v.widgets.hovered.weak_bg_fill
    } else {
        v.faint_bg_color
    };
    let p = ui.painter();
    p.rect_filled(rect, 0.0, fill);
    let mark = st.marks.contains(&a);
    let text = if mark { format!("● {shown}") } else { shown };
    let color = if mark {
        v.selection.stroke.color
    } else {
        theme::weak_text(v)
    };
    let galley = p.layout_no_wrap(text, egui::FontId::proportional(12.0), color);
    if a.side() == Side::Bottom {
        let at = egui::pos2(rect.left() + 8.0, rect.center().y - galley.size().y / 2.0);
        p.galley(at, galley, color);
    } else {
        // 縦の帯は上から下へ読む向きに回す
        let at = egui::pos2(rect.center().x + galley.size().y / 2.0, rect.top() + 8.0);
        p.add(
            egui::epaint::TextShape::new(at, galley, color).with_angle(std::f32::consts::FRAC_PI_2),
        );
    }
    if resp.clicked() {
        if st.tier == Tier::Mid && a == Area::Results {
            frame.set_view(View::Both);
            st.marks.remove(&a);
        } else if auto {
            st.drawer = Some(a);
        } else {
            frame.fold(a, false);
            st.marks.remove(&a);
        }
    }
}

/// 開いた区画の内側の縁のつかむ所: ドラッグで大きさ、ダブルクリックで既定。境の線を返す（隣の区画を塗った後に描く）
fn grip(
    ui: &mut Ui,
    (a, name): (Area, &str),
    rect: egui::Rect,
    v: f32,
    placed: &Placed,
    frame: &mut Frame,
    full: egui::Rect,
) -> egui::Shape {
    let g = match a.side() {
        Side::Left => egui::Rect::from_x_y_ranges(
            rect.right() - GRIP / 2.0..=rect.right() + GRIP / 2.0,
            rect.y_range(),
        ),
        Side::Right => egui::Rect::from_x_y_ranges(
            rect.left() - GRIP / 2.0..=rect.left() + GRIP / 2.0,
            rect.y_range(),
        ),
        _ => egui::Rect::from_x_y_ranges(
            rect.x_range(),
            rect.top() - GRIP / 2.0..=rect.top() + GRIP / 2.0,
        ),
    };
    let horizontal = a.side() != Side::Bottom;
    let resp = ui
        .interact(
            g,
            egui::Id::unique(("area-grip", a)),
            egui::Sense::click_and_drag(),
        )
        .accessible_name(trf("Resize {}", &[&name]));
    // 動かしたときだけ覚える（押しただけで既定の大きさを固めない）
    if resp.dragged() && resp.drag_delta() != egui::Vec2::ZERO {
        let d = resp.drag_delta();
        let dv = match a.side() {
            Side::Left => d.x,
            Side::Right => -d.x,
            _ => -d.y,
        };
        frame.drag(a, v + dv, placed, full.width(), full.height());
    }
    if resp.double_clicked() {
        frame.undrag(a, placed.tier);
    }
    let resp = resp.on_hover_text(tr("Drag to resize (double-click to reset)"));
    let active = resp.hovered() || resp.dragged();
    if active {
        ui.ctx().set_cursor_icon(if horizontal {
            egui::CursorIcon::ResizeHorizontal
        } else {
            egui::CursorIcon::ResizeVertical
        });
    }
    let vis = ui.visuals();
    let stroke = if active {
        vis.widgets.active.fg_stroke
    } else {
        vis.widgets.noninteractive.bg_stroke
    };
    if horizontal {
        egui::Shape::vline(g.center().x, g.y_range(), stroke)
    } else {
        egui::Shape::hline(g.x_range(), g.center().y, stroke)
    }
}

/// その場だけ帯にした区画を重ねる所（帯の横、図の上）
fn drawer_rect(a: Area, full: egui::Rect, placed: &Placed) -> egui::Rect {
    let w = a.min();
    if placed.tier == Tier::One {
        // 指でも使える幅にし、図を少し残す（外を押すと閉じる）
        let w = DRAWER_W.min(full.width() - 40.0);
        return egui::Rect::from_min_size(full.min, egui::vec2(w, full.height()));
    }
    match a.side() {
        Side::Left => egui::Rect::from_min_size(
            egui::pos2(full.left() + STRIP, full.top()),
            egui::vec2(w, full.height()),
        ),
        Side::Right => {
            // 右は右端から結果・設定の順。開いている方の区画にかぶせず、図の上に
            let off = placed.results.extent() + placed.settings.extent();
            egui::Rect::from_min_size(
                egui::pos2(full.right() - off - w, full.top()),
                egui::vec2(w, full.height()),
            )
        }
        _ => {
            let h = 240f32.min(full.height() - STRIP).max(0.0);
            egui::Rect::from_min_size(
                egui::pos2(full.left(), full.bottom() - STRIP - h),
                egui::vec2(full.width(), h),
            )
        }
    }
}

/// その場だけ帯にした区画を、帯の横から図の上に重ねて開く
fn drawer(
    ui: &mut Ui,
    a: Area,
    areas: &mut Areas,
    frame: &mut Frame,
    st: &mut AreasUi,
    viewer: &mut Viewer<'_>,
    rect: egui::Rect,
) {
    let r = egui::Area::new(egui::Id::unique(("area-drawer", a)))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(egui::Margin::ZERO)
                .show(ui, |ui| {
                    ui.set_min_size(rect.size());
                    ui.set_max_size(rect.size());
                    open_area(ui, a, areas, frame, st, viewer);
                });
        });
    // 外を押したら閉じる。重ねた区画の中から開いたメニュー・一覧（区画の外へはみ出す）を押したときは閉じない
    let ctx = ui.ctx();
    widgets::outside::not_menu(ctx, r.response.layer_id);
    let outside = ui.input(|i| i.pointer.any_pressed())
        && !egui::Popup::is_any_open(ctx)
        && !widgets::outside::used(ctx)
        && ctx.pointer_interact_pos().is_some_and(|p| {
            // 下のタブは自分で開け閉めする
            !r.response.rect.contains(p)
                && !st.bar.is_some_and(|b| b.contains(p))
                && ctx.layer_id_at(p) != Some(r.response.layer_id)
        });
    if outside || frame.is_folded(a) || st.zoomed.is_some() {
        st.drawer = None;
    }
    st.marks.remove(&a);
}
