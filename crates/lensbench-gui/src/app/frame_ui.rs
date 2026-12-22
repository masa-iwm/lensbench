//! 区画の枠を描く: 左に構造、右端に結果、右に設定、中央の下に表、残りに図。境はドラッグで動かし（ダブルクリックで
//! 既定）、図のほかはたためる（端の帯。押すと開く）。大きさとたたみはアプリの設定（[`Frame`]）が覚え、どこまで
//! 入るかの決め方は egui に依らない [`Frame::place`]。どの区画も別の窓に出せる（閉じると本体に戻す。窓の位置と大きさも
//! 設定が覚える）。
//!
//! 見出しは 1 行。表の区画はタブの行が見出しを兼ね（タブは分割でき、1 枚ずつ別の窓に出せる）、ほかは区画の名前。右端に
//! 別の窓へ・たたむの印。見出しのダブルクリックでその区画だけを枠いっぱいに広げ、もう一度か Esc で戻す（覚えない）

use super::*;
use crate::layout::Areas;
use lensbench_gui_base::frame::{Area, Frame, Placed, Shown, Side, WinPlace, STRIP};

/// 区画の見出しの高さ（表の区画のタブの行も同じ）
pub(super) const HEAD: f32 = 24.0;
/// 境のつかむ所の太さ
const GRIP: f32 = 6.0;
/// 表の区画を割る向き: 窓の幅（論理ピクセル）がこれ以上なら左右、狭ければ上下
const SPLIT_SIDE_W: f32 = 1600.0;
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
const PANE_MARGIN: egui::Margin = egui::Margin::same(10);

/// 枠の画面の様子（保存しない）
#[derive(Default)]
pub(super) struct AreasUi {
    /// 最後に触った区画（パネルの順送り・狭い画面で出すパネル）
    pub(super) last: Option<Area>,
    /// たたんでいる間にパネルを足した・選んだ区画（帯に印。開くと消す）
    pub(super) marks: std::collections::BTreeSet<Area>,
    /// 窓が狭くてその場だけ帯にした区画を、図の上に重ねて開いている
    pub(super) drawer: Option<Area>,
    /// 一時的に枠いっぱいに広げている区画
    pub(super) zoomed: Option<Area>,
    /// Esc で広げた区画を戻さないか: 前のフレームの終わりに欄・メニュー・窓が開いていた（Esc はそれを閉じる）
    esc_busy: bool,
    /// 前のフレームの終わりの選択の版（Esc で選択が外れたフレームでは広げた区画を戻さない）
    sel_rev: u64,
    /// 前のフレームの区画の見え方（試験の口が見る）
    pub(super) placed: Option<Placed>,
    /// 別の窓を作ったときの位置と大きさ（窓を作り直さないよう、出している間は変えない）
    win_init: std::collections::BTreeMap<Area, WinPlace>,
    /// 前に出す別の窓（パネルを足した・選んだ）
    raise: Option<Area>,
}

/// 区画の見出しの文字
fn area_title(a: Area) -> &'static str {
    tr(a.name())
}

impl AreasUi {
    /// 区画を枠いっぱいに広げる・戻す
    fn toggle_zoom(&mut self, a: Area) {
        self.zoomed = (self.zoomed != Some(a)).then_some(a);
        self.drawer = None;
        self.marks.remove(&a);
    }
}

impl App {
    /// 区画の枠と中のパネル。狭い画面（Web 版）はパネルを 1 枚ずつ。選び直したパネルを返す
    pub(super) fn show_areas(&mut self, ui: &mut Ui) -> (Option<u64>, ViewerOut) {
        self.card_edit_in();
        let ctx = ui.ctx().clone();
        let mut areas = std::mem::take(&mut self.c.d.lay.areas);
        let mut frame = self.c.s.frame.clone();
        let mut st = std::mem::take(&mut self.areas_ui);
        let mut viewer = Viewer {
            c: &mut self.c,
            to_window: Vec::new(),
            added: Vec::new(),
            dragging: None,
            head_twice: false,
        };
        let pick = if narrow::narrow(&ctx) {
            narrow::show(ui, &mut areas, st.last, &mut viewer)
        } else {
            frame_ui(ui, &mut areas, &mut frame, &mut st, &mut viewer);
            // 別の窓の中のドックのタブは、本体の外へ引きずっても別の窓にしない（座標が本体の窓のものでない）
            let dragging = viewer.dragging.take();
            away_windows(&ctx, &mut areas, &mut frame, &mut st, &mut viewer);
            viewer.dragging = dragging;
            None
        };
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
        (pick, out)
    }

    /// 最後に触った区画（無ければ図）で選んでいるパネル（試験の口）
    #[cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]
    pub(crate) fn focused_pane(&self) -> Option<&Pane> {
        let id = narrow::shown_id(&self.c.d.lay.areas, self.areas_ui.last)?;
        self.c.d.lay.areas.tabs().find(|p| p.id == id)
    }

    /// 区画をたたむ・開く（メニュー・パレット・帯から）。開いたら印を消す
    pub(super) fn fold_area(&mut self, a: Area, on: bool) {
        self.areas_ui.zoomed = None;
        self.c.s.frame.fold(a, on);
        if !on {
            self.areas_ui.marks.remove(&a);
            self.areas_ui.drawer = None;
        }
    }

    /// 区画を枠いっぱいに広げる・戻す（パレットから）
    pub(super) fn zoom_area(&mut self, a: Area) {
        self.areas_ui.toggle_zoom(a);
    }

    /// Esc: 広げた区画を戻す。欄・メニュー・窓を閉じる Esc と、選択を外す Esc では戻さない（もう一度押すと戻る）
    pub(super) fn unzoom_on_esc(&mut self, ctx: &egui::Context) {
        let esc = ctx.input(|i| i.key_pressed(Key::Escape));
        let rev = self.c.d.p.sel.rev();
        let st = &mut self.areas_ui;
        if esc && !st.esc_busy && st.sel_rev == rev {
            st.zoomed = None;
        }
        st.sel_rev = rev;
        st.esc_busy = self.palette.open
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
            self.areas_ui.win_init.remove(&a);
        }
    }

    /// パネルを選んだ・足した区画がたたんであれば帯に印（勝手には開かない）。別の窓なら前に出す
    pub(super) fn mark_if_folded(&mut self, a: Area) {
        self.areas_ui.last = Some(a);
        // ほかの区画を広げていれば戻す（選んだパネルが見えるように）
        if self.areas_ui.zoomed.is_some_and(|z| z != a) {
            self.areas_ui.zoomed = None;
            if !self.c.s.frame.is_away(a) && !self.c.s.frame.is_folded(a) {
                return;
            }
        }
        if self.c.s.frame.is_away(a) {
            self.areas_ui.raise = Some(a);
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
    pub(super) to_window: Vec<u64>,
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
    let placed = match st.zoomed {
        Some(a) => Placed::only(a),
        None => frame.place(full.width(), full.height()),
    };
    let panel_frame = egui::Frame::central_panel(&ui.ctx().global_style())
        .inner_margin(egui::Margin::ZERO)
        .fill(egui::Color32::TRANSPARENT);
    // 外側から: 左・右端・右・下、残りに図
    for a in [Area::Structure, Area::Results, Area::Settings, Area::Table] {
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
                Shown::Strip { auto } => strip(ui, a, auto, frame, st),
                Shown::Away => {}
            });
        if let Shown::Open(v) = shown {
            grip(ui, a, r.response.rect, v, &placed, frame, full);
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
    // その場だけ帯にした区画を図の上に重ねる（外を押すか Esc で閉じる）
    if let Some(a) = st
        .drawer
        .filter(|&a| matches!(placed.get(a), Shown::Strip { .. }))
    {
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
    let name = trf("Open {} in a separate window", &[&area_title(a)]);
    let b = head_icon(ui, TO_WINDOW, name, tr("Open in a separate window"));
    if a == Area::Table {
        egui::Popup::menu(&b).show(|ui| {
            for p in areas.panes(a) {
                if ui.button(p.title()).clicked() {
                    viewer.to_window.push(p.id);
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
            Some(p) => viewer.to_window.push(p.id),
            None => frame.detach(a),
        }
    }
}

/// 表の区画を 2 つに割る・1 つに戻すボタン（字のフォントに依らないよう、割った形を線で描く）
fn split_button(ui: &mut Ui, areas: &mut Areas) {
    let side = ui.ctx().content_rect().width() >= SPLIT_SIDE_W;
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
    if !win {
        if st.zoomed == Some(a) {
            let name = trf("Restore {}", &[&area_title(a)]);
            if head_icon(ui, UNZOOM, name, tr("Restore (Esc)")).clicked() {
                st.zoomed = None;
            }
        } else if frame.can_fold(a) {
            // 中央を埋めている表（図を別の窓に出したとき）はたたまない
            let name = trf("Collapse {}", &[&area_title(a)]);
            if head_icon(ui, fold_icon(a), name, tr("Collapse")).clicked() {
                frame.fold(a, true);
            }
        }
    }
    to_window_button(ui, a, areas, frame, viewer);
    if a == Area::Table {
        split_button(ui, areas);
    }
}

/// 見出しの行の地（表の区画のタブの行と同じ色と下の線）
fn head_fill(ui: &Ui, rect: egui::Rect) {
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
    if resp.double_clicked() {
        st.toggle_zoom(a);
    }
    let mut hu = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("head")
            .max_rect(head.shrink2(egui::vec2(6.0, 1.0)))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    head_buttons(&mut hu, a, areas, frame, st, viewer, false);
    hu.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.add(egui::Label::new(area_title(a)).truncate().selectable(false));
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

/// 窓を作れない環境（Web 版・試験）で、別の窓の代わりに本体の中に出す窓。置き場は本体の真ん中のあたり（区画の見出しや
/// メニューにかぶせない）。× で閉じたら false
pub(super) fn inner_window(
    ctx: &egui::Context,
    id: egui::Id,
    title: String,
    size: [f32; 2],
    body: impl FnOnce(&mut Ui),
) -> bool {
    let screen = ctx.content_rect();
    let size = egui::Vec2::from(size).min(screen.size() * 0.6);
    let mut open = true;
    egui::Window::new(title)
        .id(id)
        .collapsible(false)
        .default_pos(screen.center() - size / 2.0)
        .default_size(size)
        .open(&mut open)
        .show(ctx, body);
    open
}

/// 別の窓に出した区画。中身だけを出し（名前は窓の題）、窓を閉じると本体の枠に戻す。窓を作れない環境（Web 版・試験）
/// では本体の中の窓（[`inner_window`]）
fn away_windows(
    ctx: &egui::Context,
    areas: &mut Areas,
    frame: &mut Frame,
    st: &mut AreasUi,
    viewer: &mut Viewer<'_>,
) {
    let away: Vec<Area> = frame.away.iter().copied().collect();
    for a in away {
        let vid = egui::ViewportId::from_hash_of(("lensbench-area", a));
        let init = *st.win_init.entry(a).or_insert_with(|| frame.window(a));
        let name = area_title(a);
        let mut b = egui::ViewportBuilder::default()
            .with_title(format!("lensbench — {name}"))
            .with_icon(icon())
            .with_inner_size(init.size);
        if let Some(p) = init.pos {
            b = b.with_position(p);
        }
        if st.raise == Some(a) {
            st.raise = None;
            ctx.send_viewport_cmd_to(vid, egui::ViewportCommand::Focus);
        }
        let mut back = false;
        let mut place = None;
        let mut keys = Vec::new();
        let body = |ui: &mut Ui| area_body(ui, a, areas, frame, st, viewer, true);
        if ctx.embed_viewports() {
            let id = egui::Id::unique(("area-window", a));
            back = !inner_window(ctx, id, format!("lensbench — {name}"), init.size, body);
        } else {
            let mut body = body;
            ctx.show_viewport_immediate(vid, b, |ui, _| {
                let ctx = ui.ctx().clone();
                let (msgs, shut) = super::frame::os_window(ui, Some(a), &mut body);
                keys = msgs;
                let (close, outer, inner) = ctx.input(|i| {
                    let v = i.viewport();
                    (v.close_requested(), v.outer_rect, v.inner_rect)
                });
                back |= close || shut;
                if let Some(r) = inner {
                    place = Some(WinPlace {
                        pos: outer.map(|o| [o.min.x, o.min.y]),
                        size: [r.width(), r.height()],
                    });
                }
            });
        }
        viewer.c.msgs.extend(keys);
        if let Some(w) = place.filter(|w| *w != frame.window(a)) {
            frame.set_window(a, w);
        }
        if back {
            frame.attach(a);
            st.win_init.remove(&a);
        }
    }
}

/// 区画の中身: 構造は木と部品、図・設定はパネル、表はタブ（見出しを兼ねる）、結果はボードの格子。`win` は別の窓の中
fn area_body(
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
    // 広げても・別の窓に出しても同じ id（スクロールの位置などを保つ）
    let at = egui::UiBuilder::new()
        .scope_id(egui::Id::unique(("area-body", a)))
        .max_rect(rect);
    ui.scope_builder(at, |ui| match a {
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
        viewer.to_window.push(p.id);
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
                let own = layout::TOOLS.iter().find(|t| t.kind.area() == a);
                viewer.added.extend(own.map(|t| (None, t.kind.clone())));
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
                if let Some(k) = menus::add_list(ui, Some(a)) {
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
    if (zoom | std::mem::take(&mut viewer.head_twice)) && !win {
        st.toggle_zoom(a);
    }
}

/// たたんだ区画の帯（名前。押すと開く。たたんでいる間に選んだ・足したパネルがあれば印）
fn strip(ui: &mut Ui, a: Area, auto: bool, frame: &mut Frame, st: &mut AreasUi) {
    let rect = ui.available_rect_before_wrap();
    let name = area_title(a);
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
    let text = if mark {
        format!("● {name}")
    } else {
        name.to_string()
    };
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
        if auto {
            st.drawer = Some(a);
        } else {
            frame.fold(a, false);
            st.marks.remove(&a);
        }
    }
}

/// 開いた区画の内側の縁のつかむ所: ドラッグで大きさ、ダブルクリックで既定
fn grip(
    ui: &mut Ui,
    a: Area,
    rect: egui::Rect,
    v: f32,
    placed: &Placed,
    frame: &mut Frame,
    full: egui::Rect,
) {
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
        .accessible_name(trf("Resize {}", &[&area_title(a)]));
    // 動かしたときだけ覚える（押しただけで既定の大きさを固めない）
    if resp.dragged() && resp.drag_delta() != egui::Vec2::ZERO {
        let d = resp.drag_delta();
        let dv = match a.side() {
            Side::Left => d.x,
            Side::Right => -d.x,
            _ => -d.y,
        };
        let max = frame.max_for(a, placed, full.width(), full.height());
        frame.set(a, (v + dv).clamp(a.min(), max));
    }
    if resp.double_clicked() {
        frame.reset(a);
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
    let p = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::unique("area-grips"),
    ));
    if horizontal {
        p.vline(g.center().x, g.y_range(), stroke);
    } else {
        p.hline(g.x_range(), g.center().y, stroke);
    }
}

/// その場だけ帯にした区画を重ねる所（帯の横、図の上）
fn drawer_rect(a: Area, full: egui::Rect, placed: &Placed) -> egui::Rect {
    let w = a.min();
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
    let outside = ui.input(|i| i.pointer.any_pressed())
        && !egui::Popup::is_any_open(ctx)
        && ctx.pointer_interact_pos().is_some_and(|p| {
            !r.response.rect.contains(p) && ctx.layer_id_at(p) != Some(r.response.layer_id)
        });
    if outside
        || ui.input(|i| i.key_pressed(egui::Key::Escape))
        || frame.is_folded(a)
        || st.zoomed.is_some()
    {
        st.drawer = None;
    }
    st.marks.remove(&a);
}
