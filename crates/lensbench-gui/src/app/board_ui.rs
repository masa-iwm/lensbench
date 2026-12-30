//! 結果のボードの画面: 解析と実行のカードを格子に並べる（置き方は egui に依らない [`lensbench_docedit::board::place`]）。
//! カードは図が主で、設定はカードを選ぶと右の設定に出る（[`Core::card_settings_ui`]）。題をつまんで並べ替え、
//! ダブルクリックでボードいっぱいに広げる。比べる相手はボード全体で 1 つ（[`super::compare`]）

use super::*;
use crate::layout::Areas;
use egui::emath::GuiRounding as _;
use lensbench_docedit::board::{place, CardSize, Placed, CARD_GAP};
use lensbench_docedit::selection::{Pick, Selection};

/// ボードの画面の様子（文書ごと。保存しない）
#[derive(Default)]
pub(super) struct BoardUi {
    /// ボードいっぱいに広げているカード
    pub(super) big: Option<u64>,
    /// 次に描くとき見える所まで送るカード（足した・選んだ・端が切れているのを押した）
    pub(super) goto: Option<u64>,
    /// 右の設定が直すカードの写し（描く前に写し、直していれば描いた後に戻す）
    pub(super) editing: Option<(u64, AnaCfg)>,
    /// 右の設定が写しを直した（まだカードに戻していない）
    pub(super) edited: bool,
}

impl BoardUi {
    /// カードを見える所へ送る（ほかのカードを広げていれば戻す）
    pub(super) fn show(&mut self, id: u64) {
        self.big = self.big.filter(|&b| b == id);
        self.goto = Some(id);
    }
}

/// カードの操作（格子を描いた後に当てる）
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum CardAct {
    Close(u64),
    /// 別の窓に出す（窓の番号があればその窓のタブに足す）
    Window(u64, Option<u64>),
    /// ボードいっぱいに広げる・戻す
    Big(u64),
    /// カード to の前（after なら後ろ）へ動かす
    Move {
        id: u64,
        to: u64,
        after: bool,
    },
}

/// カードの「…」に足す項目（カードの並びの中の前後と、選んだ操作）
pub(super) struct CardMenu {
    pub(super) prev: Option<u64>,
    pub(super) next: Option<u64>,
    pub(super) big: bool,
    /// 開いている別の窓（番号と名前。タブとして足せる）
    pub(super) wins: std::rc::Rc<[(u64, String)]>,
    pub(super) act: Option<CardAct>,
    /// 題の上にポインタがある（このフレームで離したときも）
    pub(super) on_title: bool,
    /// 題の下の、中身を置いた所
    body: egui::Rect,
}

/// 引きずっているカード
struct CardDrag(u64);

/// カードの内側の余白
const PAD: f32 = 6.0;

impl CardMenu {
    /// 大きさ・広げる・動かす・別の窓・閉じる
    pub(super) fn ui(&mut self, ui: &mut Ui, id: u64, size: &mut CardSize) {
        ui.horizontal(|ui| {
            ui.label(tr("Card size"));
            for (s, name) in [
                (CardSize::One, "1×1"),
                (CardSize::Wide, "2×1"),
                (CardSize::Large, "2×2"),
            ] {
                if ui.selectable_value(size, s, name).clicked() {
                    ui.close();
                }
            }
        });
        let mut item = |ui: &mut Ui, on: bool, label: &str, act: Option<CardAct>| {
            if ui.add_enabled(on, egui::Button::new(label)).clicked() {
                self.act = act;
                ui.close();
            }
        };
        let fill = if self.big {
            tr("Back to the board")
        } else {
            tr("Fill the board")
        };
        item(ui, true, fill, Some(CardAct::Big(id)));
        let mv = |to: Option<u64>, after| to.map(|to| CardAct::Move { id, to, after });
        let (prev, next) = (self.prev, self.next);
        item(ui, prev.is_some(), tr("Move earlier"), mv(prev, false));
        item(ui, next.is_some(), tr("Move later"), mv(next, true));
        item(
            ui,
            true,
            menus::detach_label(cfg!(target_arch = "wasm32")),
            Some(CardAct::Window(id, None)),
        );
        if let Some(w) = windows::join_menu(ui, &self.wins) {
            self.act = Some(CardAct::Window(id, Some(w)));
        }
        ui.separator();
    }
}

/// 結果のボード: 頭の行（カードを足す・比べる相手）とカードの格子
pub(super) fn board_ui(ui: &mut Ui, areas: &mut Areas, viewer: &mut Viewer<'_>) {
    // ほかの区画のパネルの中身と同じ地の色
    ui.painter().rect_filled(
        ui.available_rect_before_wrap(),
        0.0,
        ui.visuals().panel_fill,
    );
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.add_space(PAD);
        let b = ui
            .button(tr("＋ Add card"))
            .on_hover_text(tr("Add an analysis to the board"));
        egui::Popup::menu(&b)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                if let Some(k) = menus::add_card_list(ui) {
                    viewer.c.msgs.push(Msg::Add(k));
                }
            });
        viewer.c.sets_ui(ui);
        viewer.c.compare_ui(ui, 0);
        viewer.c.window_conds(ui, true);
        let cards = areas.cards.iter().filter_map(|p| match &p.kind {
            Kind::Analysis(a) => Some((p.id, a.cmd.as_str())),
            _ => None,
        });
        viewer.c.window_marks(ui, cards);
    });
    if areas.cards.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(12.0);
            ui.weak(tr("No cards on the board"));
        });
        return;
    }
    let shot = viewer.c.sel_in(ui.ctx());
    let ids: Vec<u64> = areas.cards.iter().map(|p| p.id).collect();
    let st = &mut viewer.c.d.p.board_ui;
    st.big = st.big.filter(|b| ids.contains(b));
    let (big, goto) = (st.big, st.goto.take());
    let room = ui
        .available_rect_before_wrap()
        .shrink2(egui::vec2(4.0, 2.0));
    let placed = match big {
        Some(_) => Placed {
            rects: Vec::new(),
            height: room.height(),
        },
        None => {
            let sizes: Vec<CardSize> = areas
                .cards
                .iter()
                .map(|p| match &p.kind {
                    Kind::Analysis(a) => a.size,
                    Kind::Run(k) => viewer.c.d.p.run_size.get(k).copied().unwrap_or_default(),
                    _ => CardSize::One,
                })
                .collect();
            let p = place(&sizes, room.width(), room.height());
            if p.height > room.height() + 0.5 {
                // 縦に送るときは送り棒の分を空ける
                let bar = ui.spacing().scroll.allocated_width().max(CARD_GAP);
                place(&sizes, room.width() - bar, room.height())
            } else {
                p
            }
        }
    };
    let wins: std::rc::Rc<[(u64, String)]> = viewer.c.window_names().into();
    let mut act = None;
    let mut inner = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("board")
            .max_rect(room)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    egui::ScrollArea::vertical()
        .id_salt("board-cards")
        .auto_shrink([false, false])
        .show(&mut inner, |ui| {
            let (all, _) = ui.allocate_exact_size(
                egui::vec2(room.width(), placed.height),
                egui::Sense::hover(),
            );
            for (k, pane) in areas.cards.iter_mut().enumerate() {
                let id = pane.id;
                let title = match pane.kind {
                    Kind::Run(k) => viewer.c.run_title(k),
                    _ => pane.title(),
                };
                let r = match (big, placed.rects.get(k)) {
                    (Some(b), _) if b == id => all,
                    (None, Some(r)) => egui::Rect::from_min_size(
                        all.min + egui::vec2(r[0], r[1]),
                        egui::vec2(r[2], r[3]),
                    ),
                    _ => continue,
                };
                if goto == Some(id) {
                    ui.scroll_to_rect(r, None);
                }
                // （`is_rect_visible` は、描き直すと決まったフレームの残りも false になる。そこでカードを描かないと、その
                // フレームに届いた押しが失われる）
                if !ui.clip_rect().intersects(r) {
                    // 送った先のカードは描かない（読み上げと試験が探して送れるように名前だけ置く）
                    // `accessible_name` だけでは位置が付かず、そこまで送れない
                    let off = egui::Id::unique(("card-off", id));
                    ui.interact(r, off, egui::Sense::hover())
                        .widget_info(move || {
                            egui::WidgetInfo::labeled(egui::Role::Group, true, title.clone())
                        });
                    continue;
                }
                let mut menu = CardMenu {
                    prev: k.checked_sub(1).map(|k| ids[k]),
                    next: ids.get(k + 1).copied(),
                    big: big.is_some(),
                    wins: wins.clone(),
                    act: None,
                    on_title: false,
                    body: egui::Rect::NOTHING,
                };
                let before = (viewer.c.d.p.sel.clone(), viewer.c.msgs.len());
                match &mut pane.kind {
                    Kind::Analysis(cfg) => {
                        card_ui(ui, r, (id, &title), cfg, &mut menu, viewer);
                    }
                    Kind::Run(k) => run_card(ui, r, (id, &title), *k, &mut menu, viewer),
                    _ => {}
                }
                let run = match pane.kind {
                    Kind::Run(k) => Some(k),
                    _ => None,
                };
                pick_by_body(ui, (id, run), menu.body, before, viewer.c);
                // 題では送らない（1 回目の押しで動くと、ダブルクリックの 2 回目が題から外れる）
                let on_title = menu.on_title;
                act = act
                    .or(menu.act)
                    .or_else(|| drop_on(ui, r, id, room.width()));
                // 端の切れたカードを押したら、全部が見える所まで送る（図の写し・印刷が切れない）
                let view = ui.clip_rect().y_range().expand(1.0);
                let whole = view.contains(r.top()) && view.contains(r.bottom());
                if big.is_none()
                    && !whole
                    && !on_title
                    && r.height() <= view.span()
                    && ui.input(|i| i.pointer.any_released())
                    && ui.rect_contains_pointer(r)
                {
                    viewer.c.d.p.board_ui.goto = Some(id);
                    ui.ctx().request_repaint();
                }
            }
        });
    viewer.c.sel_out(ui.ctx(), shot);
    match act {
        Some(CardAct::Close(id)) => {
            areas.cards.retain(|p| p.id != id);
            viewer.c.forget_card(id);
        }
        Some(CardAct::Window(id, w)) => viewer.to_window.push((id, w)),
        Some(CardAct::Big(id)) => {
            let b = &mut viewer.c.d.p.board_ui;
            b.big = if b.big == Some(id) { None } else { Some(id) };
            b.goto = Some(id);
        }
        Some(CardAct::Move { id, to, after }) => {
            areas.move_card(id, to, after);
            viewer.c.d.p.board_ui.goto = Some(id);
        }
        None => {}
    }
}

/// カードの中身 `body` のどこかを押した（引いたのでない）: 題を押したのと同じにこのカードを選ぶ。中の物を押してほかの物を
/// 選んだなら（`before` はカードを描く前の選びと知らせの数）、その選びを残す。右の設定をたたんでいれば、たたんだまま
fn pick_by_body(
    ui: &Ui,
    (id, run): (u64, Option<RunKind>),
    body: egui::Rect,
    (sel, sent): (Selection, usize),
    c: &mut Core,
) {
    if !ui.input(|i| i.pointer.primary_clicked()) || !ui.rect_contains_pointer(body) {
        return;
    }
    let picks = |m: &Msg| matches!(m, Msg::Pick(_) | Msg::Select(_) | Msg::SurfaceSettings);
    let p = &mut c.d.p;
    if c.msgs.iter().skip(sent).any(picks) || p.sel != sel || p.combo_view.picked || p.ld.picked {
        return;
    }
    if let Some(k) = run {
        p.run_kind = k;
    }
    p.sel.choose(run.map_or(Pick::Card(id), |_| Pick::Run));
}

/// カードを引きずってこのカード（r）の上に来ている: 入る側に線を引き、離したら動かす
fn drop_on(ui: &Ui, r: egui::Rect, to: u64, width: f32) -> Option<CardAct> {
    let from = egui::DragAndDrop::payload::<CardDrag>(ui.ctx())?.0;
    let p = ui.ctx().pointer_interact_pos()?;
    if from == to || !r.intersect(ui.clip_rect()).contains(p) {
        return None;
    }
    // 幅いっぱいのカードは上下、横に並ぶカードは左右のどちらに近いか
    let column = r.width() > width * 0.75;
    let after = if column {
        p.y > r.center().y
    } else {
        p.x > r.center().x
    };
    let stroke = egui::Stroke::new(3.0, ui.visuals().selection.stroke.color);
    let at = |lo: f32, hi: f32| if after { hi } else { lo };
    if column {
        ui.painter()
            .hline(r.x_range(), at(r.top(), r.bottom()), stroke);
    } else {
        ui.painter()
            .vline(at(r.left(), r.right()), r.y_range(), stroke);
    }
    ui.input(|i| i.pointer.primary_released())
        .then_some(CardAct::Move {
            id: from,
            to,
            after,
        })
}

/// カードの枠（選んでいれば色の線）を描き、中身を置く所を返す
fn card_frame(ui: &mut Ui, r: egui::Rect, id: u64, selected: bool) -> Ui {
    let v = ui.visuals();
    let stroke = if selected {
        egui::Stroke::new(1.5, v.selection.stroke.color)
    } else {
        v.widgets.noninteractive.bg_stroke
    };
    ui.painter()
        .rect_stroke(r, 6.0, stroke, egui::StrokeKind::Inside);
    let mut ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("card", id))
            .max_rect(r.shrink(PAD))
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    ui.shrink_clip_rect(r.shrink(1.0));
    ui
}

/// 題の行の閉じるボタン
fn close_button(ui: &mut Ui, id: u64, title: &str, menu: &mut CardMenu) {
    let b = ui
        .add(egui::Button::new("✖").small().frame(false))
        .on_hover_text(tr("Close the card"))
        .accessible_name(trf("Close {}", &[&title]));
    if b.clicked() {
        menu.act = Some(CardAct::Close(id));
    }
}

/// 題（右のボタンの手前までの空いた所も）: 押すと設定（true を返す）・つまんで動かす・ダブルクリックで広げる。既定から変えた
/// 設定（n 個）があれば印
fn card_title(
    ui: &mut Ui,
    id: u64,
    (title, n): (&str, usize),
    menu: &mut CardMenu,
    viewer: &mut Viewer<'_>,
) -> bool {
    let tip = tr("Click to show the settings of this card on the right, drag to move the card, double-click to fill the board and back");
    let (text, tip) = match n {
        0 => (title.to_string(), tip.to_string()),
        _ => (
            format!("{title} ●"),
            format!("{tip} ({})", trf("{} changed", &[&n])),
        ),
    };
    let size = ui.available_size_before_wrap();
    let (rect, t) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let text = egui::WidgetText::from(RichText::new(text).strong()).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        rect.width(),
        egui::TextStyle::Body,
    );
    let at = egui::pos2(rect.left(), rect.center().y - text.size().y / 2.0);
    ui.painter().galley(at, text, ui.visuals().text_color());
    t.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, title));
    let t = t
        .on_hover_cursor(egui::CursorIcon::Grab)
        .on_hover_text(tip)
        .accessible_name(title);
    menu.on_title = ui.rect_contains_pointer(t.rect);
    if t.is_pointer_button_down_on() {
        // 本体の窓の外で離したら別の窓に出す
        viewer.dragging = Some(id);
    }
    if t.drag_started() {
        egui::DragAndDrop::set_payload(ui.ctx(), CardDrag(id));
    }
    if t.double_clicked() {
        menu.act = Some(CardAct::Big(id));
        return false;
    }
    t.clicked()
}

/// カードの題の下。幅の広い表（部品表など）は横に送る。残りの高さを使う図と表は、入る間は送りが出ない
fn card_body(ui: &mut Ui, id: u64, menu: &mut CardMenu, add: impl FnOnce(&mut Ui)) {
    // 中の送る欄は画素に合わせて置かれる。外に端数があると中が 1 画素に満たないだけ長くなり、その分を送るのに
    // ホイールの 1 フレーム分を使ってしまって、ボードが少ししか動かない
    let rect = ui
        .available_rect_before_wrap()
        .round_to_pixels(ui.pixels_per_point());
    menu.body = rect;
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    egui::ScrollArea::both()
        .id_salt(("card-body", id))
        .auto_shrink([false, false])
        .show(&mut ui, |ui| add(ui));
}

/// 実行のカード: 題の行（題・道具・「…」・閉じる）と、進み・結果
fn run_card(
    ui: &mut Ui,
    r: egui::Rect,
    (id, title): (u64, &str),
    k: RunKind,
    menu: &mut CardMenu,
    viewer: &mut Viewer<'_>,
) {
    let selected = *viewer.c.d.p.sel.pick() == Pick::Run && viewer.c.d.p.run_kind == k;
    let mut ui = card_frame(ui, r, id, selected);
    let ui = &mut ui;
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close_button(ui, id, title, menu);
            viewer.c.run_tools(ui, id, k, Some(menu));
            let mut show = false;
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                show = card_title(ui, id, (title, 0), menu, viewer);
            });
            if show {
                viewer.c.d.p.run_kind = k;
                viewer.c.msgs.push(Msg::Pick(Pick::Run));
            }
        });
    });
    card_body(ui, id, menu, |ui| viewer.c.run_card_ui(ui, id, k));
}

/// 1 枚のカード: 題の行（題・留めた札・図の見方・図と表・コピー・「…」・閉じる）と結果
fn card_ui(
    ui: &mut Ui,
    r: egui::Rect,
    (id, title): (u64, &str),
    cfg: &mut AnaCfg,
    menu: &mut CardMenu,
    viewer: &mut Viewer<'_>,
) {
    let selected = viewer.c.d.p.sel.card() == Some(id);
    let mut ui = card_frame(ui, r, id, selected);
    let ui = &mut ui;
    let before = cfg.clone();
    let mut rerun = false;
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close_button(ui, id, title, menu);
            rerun |= viewer.c.card_tools(ui, id, cfg, Some(menu));
            let n = viewer.c.args_set(cfg);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if card_title(ui, id, (title, n), menu, viewer) {
                    viewer.c.msgs.push(Msg::Pick(Pick::Card(id)));
                }
            });
        });
    });
    card_body(ui, id, menu, |ui| viewer.c.analysis_body(ui, id, cfg));
    if rerun || needs_run(&before, cfg) {
        viewer.c.msgs.push(Msg::Analyze(id));
    }
}

/// 設定を before から変えたので計算し直すか（欄の変更は欄が知らせる）
pub(super) fn needs_run(before: &AnaCfg, cfg: &AnaCfg) -> bool {
    cfg.cmd != before.cmd
        || cfg.pin != before.pin
        || (cfg.view != before.view && crate::figures::needs_figure_params(&cfg.cmd))
}

impl App {
    /// 描く前: 選んだカードの設定を右の設定へ写す。ボードから消えた（閉じた・別の窓に出した）カードの選びは外す
    pub(super) fn card_edit_in(&mut self) {
        let d = &mut self.c.d;
        let Some(id) = d.p.sel.card() else {
            d.p.board_ui.editing = None;
            return;
        };
        let cfg = d.lay.areas.cards.iter().find(|p| p.id == id);
        d.p.board_ui.editing = match cfg.map(|p| &p.kind) {
            Some(Kind::Analysis(a)) => Some((id, a.clone())),
            _ => {
                d.p.sel.set_pick(Pick::None);
                None
            }
        };
    }
}

impl Core {
    /// 右の設定のカードの欄: 解析の種類、視野・波長（留める）、自動、計算、引数の欄
    pub(super) fn card_settings_ui(&mut self, ui: &mut Ui) {
        let Some((id, mut cfg)) = self.d.p.board_ui.editing.clone() else {
            return;
        };
        let before = cfg.clone();
        let mut rerun = false;
        Self::analysis_picker(ui, id, &mut cfg);
        if layout::takes(&cfg.cmd).any() {
            ui.horizontal_wrapped(|ui| rerun |= self.pin_ui(ui, id, &mut cfg));
        }
        ui.horizontal_wrapped(|ui| {
            rerun |= self.run_row(ui, &mut cfg);
            rerun |= self.args_reset(ui, &mut cfg);
        });
        ui.separator();
        self.figure_fields(ui, id, &mut cfg);
        rerun |= self.args_body(ui, id, &mut cfg);
        lensbench_gui_kit::widgets::scroll_gap(ui);
        if rerun || needs_run(&before, &cfg) {
            self.msgs.push(Msg::Analyze(id));
        }
        // 直した欄だけをカードに戻す
        if cfg != before {
            self.d.p.board_ui.editing = Some((id, cfg));
            self.d.p.board_ui.edited = true;
        }
    }
}

/// 右の設定で直した欄をカードに戻す（区画を描いた後と、別の窓を描いた後。設定のパネルは別の窓にも出せる）
pub(super) fn card_edit_out(b: &mut BoardUi, areas: &mut Areas) {
    if !std::mem::take(&mut b.edited) {
        return;
    }
    let Some((id, new)) = &b.editing else {
        return;
    };
    for p in &mut areas.cards {
        if let (true, Kind::Analysis(a)) = (p.id == *id, &mut p.kind) {
            // 図の見方は解析ごとに違う
            if a.cmd != new.cmd {
                a.fig.view = 0;
            }
            a.cmd = new.cmd.clone();
            a.pin = new.pin.clone();
            a.extra = new.extra.clone();
            a.args = new.args.clone();
            a.sensor = new.sensor.clone();
            a.live = new.live;
            // 図の見せ方は欄のあるものだけ（拡大・見方はカードの側が変える）
            a.fig.psf_log = new.fig.psf_log;
            a.fig.fringe = new.fig.fringe;
            a.fig.spot_bar = new.fig.spot_bar;
            a.fig.nsc = new.fig.nsc.clone();
        }
    }
}
