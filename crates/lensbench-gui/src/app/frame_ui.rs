//! 区画の枠を描く: 左に構造、右端に結果、右に設定、中央の下に表、残りに図。境はドラッグで動かし（ダブルクリックで
//! 既定）、図のほかはたためる（端の帯。押すと開く）。大きさとたたみはアプリの設定（[`Frame`]）が覚え、どこまで
//! 入るかの決め方は egui に依らない [`Frame::place`]。区画の中はドック（タブ・分割）。どの区画も別の窓に出せる
//! （閉じると本体に戻す。窓の位置と大きさも設定が覚える）

use super::*;
use crate::layout::Areas;
use lensbench_gui_base::frame::{Area, Frame, Placed, Shown, Side, WinPlace, STRIP};

/// 区画の見出しの高さ
const HEAD: f32 = 20.0;
/// 境のつかむ所の太さ
const GRIP: f32 = 6.0;
/// egui_dock のタブの並びの右端の閉じるボタンの幅（向こうの Style::TAB_CLOSE_ALL_BUTTON_SIZE、非公開）
pub(super) const DOCK_CLOSE: f32 = 24.0;
/// 別の窓へのボタンの字（egui のフォントにある字。OS のフォントにしか無い字は四角になることがある）
pub(super) const TO_WINDOW: &str = "🗗";

/// たたむボタンの字（区画の寄る向き。[`TO_WINDOW`] と同じく egui のフォントにある字）
pub(super) fn fold_icon(a: Area) -> &'static str {
    match a.side() {
        Side::Left => "⏴",
        Side::Right => "⏵",
        _ => "⏷",
    }
}

/// 枠の画面の様子（保存しない）
#[derive(Default)]
pub(super) struct AreasUi {
    /// 最後に触った区画（パネルの順送り・狭い画面で出すパネル）
    pub(super) last: Option<Area>,
    /// たたんでいる間にパネルを足した・選んだ区画（帯に印。開くと消す）
    pub(super) marks: std::collections::BTreeSet<Area>,
    /// 窓が狭くてその場だけ帯にした区画を、図の上に重ねて開いている
    pub(super) drawer: Option<Area>,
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
            area: None,
            to_window: Vec::new(),
            added: Vec::new(),
            dragging: None,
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
        self.c.s.frame.fold(a, on);
        if !on {
            self.areas_ui.marks.remove(&a);
            self.areas_ui.drawer = None;
        }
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
    pub(super) added: Vec<(Option<(Area, egui_dock::NodePath)>, Kind)>,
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
    let placed = frame.place(full.width(), full.height());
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
            Some(Area::Figure) => {
                let rect = ui.available_rect_before_wrap();
                dock_ui(ui, Area::Figure, areas, st, viewer);
                // 図には見出しが無いので、タブの並びの右端（egui_dock の閉じるボタンの左）に別の窓へのボタン
                let at = egui::Rect::from_min_size(
                    egui::pos2(rect.right() - DOCK_CLOSE - 26.0, rect.top() + 2.0),
                    egui::vec2(24.0, 20.0),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
                    to_window_button(ui, Area::Figure, frame);
                });
            }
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

/// 区画を別の窓に出すボタン
fn to_window_button(ui: &mut Ui, a: Area, frame: &mut Frame) {
    let b = ui
        .add(egui::Button::new(RichText::new(TO_WINDOW).small()).frame(false))
        .accessible_name(trf("Open {} in a separate window", &[&area_title(a)]))
        .on_hover_text(tr("Open in a separate window"));
    if b.clicked() {
        frame.detach(a);
    }
}

/// 開いた区画: 見出し（名前・別の窓へ・たたむ）と中のドック
fn open_area(
    ui: &mut Ui,
    a: Area,
    areas: &mut Areas,
    frame: &mut Frame,
    st: &mut AreasUi,
    viewer: &mut Viewer<'_>,
) {
    let weak = theme::weak_text(ui.visuals());
    let (head, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), HEAD), egui::Sense::hover());
    let mut hu = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(head.shrink2(egui::vec2(6.0, 1.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    hu.label(RichText::new(area_title(a)).small().color(weak));
    hu.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        // 中央を埋めている表（図を別の窓に出したとき）はたたまない
        if frame.can_fold(a) {
            let b = ui
                .add(egui::Button::new(RichText::new(fold_icon(a)).small()).frame(false))
                .accessible_name(trf("Collapse {}", &[&area_title(a)]))
                .on_hover_text(tr("Collapse"));
            if b.clicked() {
                frame.fold(a, true);
            }
        }
        to_window_button(ui, a, frame);
    });
    dock_ui(ui, a, areas, st, viewer);
}

/// 別の窓に出した区画。窓を閉じるか「本体に戻す」で本体の枠に戻す。窓を作れない環境（Web 版・試験）では本体の
/// 中の窓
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
        let mut body = |ui: &mut Ui, back: &mut bool| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).strong());
                if ui.small_button(tr("Back to main window")).clicked() {
                    *back = true;
                }
            });
            dock_ui(ui, a, areas, st, viewer);
        };
        if ctx.embed_viewports() {
            // 窓を作れない環境（Web 版・試験）: 本体の中の窓。置き場は本体の真ん中のあたり（区画の見出しやメニューに
            // かぶせない）
            let screen = ctx.content_rect();
            let size = egui::vec2(init.size[0], init.size[1]).min(screen.size() * 0.6);
            let mut open = true;
            egui::Window::new(format!("lensbench — {name}"))
                .id(egui::Id::unique(("area-window", a)))
                .default_pos(screen.center() - size / 2.0)
                .default_size(size)
                .open(&mut open)
                .show(ctx, |ui| body(ui, &mut back));
            back |= !open;
        } else {
            ctx.show_viewport_immediate(vid, b, |ui, _| {
                let ctx = ui.ctx().clone();
                let (msgs, shut) = super::frame::os_window(ui, Some(a), |ui| body(ui, &mut back));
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

/// 区画の中身: パネルのドック（結果の区画はボードの格子）。構造の区画はその上に木
fn dock_ui(ui: &mut Ui, a: Area, areas: &mut Areas, st: &mut AreasUi, viewer: &mut Viewer<'_>) {
    let rect = ui.available_rect_before_wrap();
    if ui.input(|i| i.pointer.any_pressed())
        && ui
            .ctx()
            .pointer_interact_pos()
            .is_some_and(|p| rect.contains(p))
    {
        st.last = Some(a);
    }
    if a == Area::Structure {
        // 上に構造の木、下に部品の検索（カタログ）のドック。境はドラッグで動かす
        // 木の既定の高さは行の全部が入る分（閉じても変えない）で、区画の 4 割まで
        let want = viewer.c.tree_height() / ui.available_height().max(1.0);
        let (mut tree, mut rest) = crate::split::two(ui, "structure", (want.min(0.4), 0.4), 120.0);
        viewer.c.tree_ui(&mut tree);
        return tabs_ui(&mut rest, a, areas, viewer);
    }
    tabs_ui(ui, a, areas, viewer);
}

/// 区画のパネルのタブ。空なら足す一覧
fn tabs_ui(ui: &mut Ui, a: Area, areas: &mut Areas, viewer: &mut Viewer<'_>) {
    viewer.area = Some(a);
    let Some(dock) = areas.dock_mut(a) else {
        return board_ui::board_ui(ui, areas, viewer);
    };
    if dock.iter_all_tabs().next().is_none() {
        ui.vertical_centered(|ui| {
            ui.add_space(12.0);
            ui.weak(tr("No panel"));
            let b = ui.button(tr("＋ Add a panel"));
            egui::Popup::menu(&b).show(|ui| {
                if let Some(k) = menus::add_list(ui, Some(a)) {
                    viewer.added.push((None, k));
                }
            });
        });
        return;
    }
    let ctx = ui.ctx().clone();
    let mut style = egui_dock::Style::from_egui(ctx.global_style().as_ref());
    style.tab_bar.corner_radius = egui::CornerRadius::same(6);
    style.tab.tab_body.inner_margin = egui::Margin::same(10);
    DockArea::new(dock)
        .id(egui::Id::unique(("dock", a)))
        .style(style)
        .show_add_buttons(a != Area::Figure)
        .show_add_popup(true)
        .show_leaf_collapse_buttons(false)
        // フロートの窓を本体の外まで動かせるように（外に置くと別の OS の窓にする）
        .window_bounds(egui::Rect::EVERYTHING)
        .show_inside(ui, viewer);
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
    if outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) || frame.is_folded(a) {
        st.drawer = None;
    }
    st.marks.remove(&a);
}
