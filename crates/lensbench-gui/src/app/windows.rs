//! 別の窓: 区画（表は全部のタブ）か、文書のパネルを何枚か（タブ）。どちらも同じ作りで、題は「中身 — 文書 — lensbench」、
//! 中は 1 行目から中身（パネルが 2 枚以上のときだけタブの行）。窓の × か Ctrl+W で中身を本体に戻す。入力は窓ごとに
//! 分かれるので、キーは窓の中で見る（[`window_keys`]）。窓を作れない環境（Web 版・試験）では本体の中の窓に出す

use super::frame_ui::{area_body, head_fill, AreasUi, HEAD, PANE_MARGIN};
use super::held_keys::HeldKeys;
use super::*;
use crate::layout::{Area, Areas, OsWin, WinPlace, WinTab};
use lensbench_gui_base::frame::{Frame, WINDOW_MIN};
use lensbench_gui_base::on_screen::Keeper;
use lensbench_gui_model::menu::area_title;

/// 引きずったタブを足せる所: 窓の上の縁からの高さ（題の帯とタブの行）
const DROP_H: f32 = 64.0;

/// 別の窓の見分け: 今の文書の区画か、パネルの窓の番号
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum WinKey {
    Area(Area),
    Panes(u64),
}

/// 窓の中に出すパレットと、その行
pub(super) type Pal<'a> = (&'a mut Palette, &'a [Item<Msg>]);

/// 別の窓の画面の様子（保存しない）
#[derive(Default)]
pub(super) struct Wins {
    /// 窓を開いたときの位置と大きさ（毎フレーム同じ値を渡す。今の値を渡し直すと、DPI の違うモニターへ移したときに
    /// 大きさの変換が往復して窓が暴れる）
    init: HashMap<WinKey, WinPlace>,
    /// 前に出す窓
    raise: Option<WinKey>,
    /// パレットを中に出している窓（None は本体）
    pub(super) palette: Option<WinKey>,
    /// 引きずっているタブ
    drag: Option<TabDrag>,
    /// 引きずっているタブを今離すと足される窓
    drop: Option<u64>,
    /// 窓の欄に書いている途中に届いた操作
    held: HashMap<WinKey, HeldKeys>,
    /// 窓の欄に書いている途中か（このフレームに描いた分と、前のフレーム）
    typing: bool,
    pub(super) was_typing: bool,
    /// このフレームで、窓の欄に値を決めさせる
    pub(super) settle: bool,
    /// つながっているモニタ（`[左, 上, 右, 下]`、論理座標）と、本体の窓の左上
    screens: Vec<[f32; 4]>,
    main: Option<egui::Pos2>,
    /// 画面からはみ出さないように見張る（None は本体の窓）
    keepers: HashMap<Option<WinKey>, Keeper>,
    /// 前のフレームで、フロートのパネルを引いていた
    float_held: bool,
    /// 起動のときに開き直した窓と、描いた回数。本体の窓は後から出て重なるので、出た後に前に出す
    reopened: std::collections::HashMap<WinKey, u8>,
}

/// 引きずっているタブ（カードなら題）
struct TabDrag {
    /// パネル
    id: u64,
    /// 押した窓（None は本体）
    from: Option<u64>,
    /// 最後のポインターの位置（画面の座標）
    at: egui::Pos2,
    /// 押した窓の外まで来ている
    outside: bool,
    /// Esc でやめた（ボタンを離すまで、押したままの所から始め直さない）
    stopped: bool,
}

/// 窓 1 つの、このフレームのポインターとキー
struct Seen {
    pos: Option<egui::Pos2>,
    /// 窓の中身の範囲（窓の座標）と、その左上の画面の座標
    rect: egui::Rect,
    base: egui::Vec2,
    down: bool,
    esc: bool,
}

impl Seen {
    fn of(ctx: &egui::Context) -> Seen {
        // カードを引きずっている間の Esc は egui が先に取るので、届いた出来事を見る
        let esc = |e: &egui::Event| {
            let egui::Event::Key { key, pressed, .. } = e else {
                return false;
            };
            *key == Key::Escape && *pressed
        };
        ctx.input(|i| Seen {
            pos: i.pointer.latest_pos(),
            rect: i.content_rect(),
            base: (i.viewport().inner_rect).map_or(egui::Vec2::ZERO, |o| o.min.to_vec2()),
            down: i.pointer.any_down(),
            esc: i.raw.events.iter().any(esc),
        })
    }
}

/// タブを足せる窓の番号・位置・大きさ（後に出した方が後ろ）
type Places = Vec<(u64, WinPlace)>;

/// 起動のときに開き直した窓を前に出すまでに描くフレーム数
const REOPEN_RAISE_AFTER: u8 = 3;

/// 窓を 1 フレーム描いた結果
struct Shown {
    /// 閉じた（中身を本体に戻す）
    back: bool,
    /// 今の位置と大きさ（OS の窓だけ）
    place: Option<WinPlace>,
}

impl Wins {
    /// モニタと本体の窓の場所を見る（覚えた窓がもう無いモニタにあるときの置き場に使う）。framed は、本体の窓の OS の枠を
    /// 付ける・外すを決めた後か。起こした最初のフレームはまだ枠があり、その大きさで収めると枠の分だけ余分に動く
    pub(super) fn look(&mut self, ctx: &egui::Context, frame: &eframe::Frame, framed: bool) {
        if framed {
            on_screen::keep(ctx, self.keepers.entry(None).or_default());
        }
        self.main = ctx.input(|i| i.viewport().outer_rect).map(|r| r.min);
        self.was_typing = std::mem::take(&mut self.typing);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(w) = frame.winit_window() {
            let ppp = ctx.pixels_per_point();
            self.screens = (w.available_monitors())
                .map(|m| {
                    let (p, s) = (m.position(), m.size());
                    let (x, y) = (p.x as f32, p.y as f32);
                    [x, y, x + s.width as f32, y + s.height as f32].map(|v| v / ppp)
                })
                .collect();
        }
        #[cfg(target_arch = "wasm32")]
        let _ = frame;
    }

    /// タブを引きずっている（Esc は引きずるのをやめるのに使う）
    pub(super) fn dragging(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| !d.stopped)
    }

    /// 窓 from（None は本体）の中で押しているタブ started を追う。押した窓の外で離したら、そのタブと画面の位置
    fn pull(
        &mut self,
        ctx: &egui::Context,
        (from, s): (Option<u64>, &Seen),
        started: Option<u64>,
        wins: &Places,
    ) -> Option<(u64, egui::Pos2)> {
        let new = started.filter(|id| self.drag.as_ref().is_none_or(|d| d.id != *id));
        if let Some((id, p)) = new.zip(s.pos) {
            self.drag = Some(TabDrag {
                id,
                from,
                at: p + s.base,
                outside: false,
                stopped: false,
            });
        }
        let d = self.drag.as_mut().filter(|d| d.from == from)?;
        d.stopped |= s.esc;
        if let Some(p) = s.pos.filter(|_| s.down) {
            // 外へ出たときの位置が届かない環境もあるので、縁まで来ていれば外とみなす
            (d.at, d.outside) = (p + s.base, !s.rect.shrink(4.0).contains(p));
        }
        let out = d.outside && !d.stopped;
        self.drop = (out.then(|| drop_target(wins, from, d.at))).flatten();
        if s.down {
            if out {
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            return None;
        }
        self.drag.take().filter(|_| out).map(|d| (d.id, d.at))
    }

    /// 次に描くとき前に出す
    pub(super) fn raise(&mut self, k: WinKey) {
        self.raise = Some(k);
    }

    /// パネルの窓 id は、引きずって今離した所に出す
    fn dropped(&mut self, id: u64) {
        let k = Some(WinKey::Panes(id));
        self.keepers.insert(k, on_screen::dropped());
    }

    /// 閉じた窓の様子を捨てる
    pub(super) fn forget(&mut self, k: WinKey) {
        self.init.remove(&k);
        self.keepers.remove(&Some(k));
        self.held.remove(&k);
    }

    /// 窓を 1 つ描く。`place` は覚えている位置と大きさ
    fn show(
        &mut self,
        ctx: &egui::Context,
        key: WinKey,
        (title, place): (String, WinPlace),
        (palette, items): &mut Pal<'_>,
        msgs: &mut Vec<Msg>,
        mut body: impl FnMut(&mut Ui, &mut Vec<Msg>),
    ) -> Shown {
        let (screens, main) = (&self.screens, self.main);
        if !self.init.contains_key(&key) && ctx.cumulative_pass_nr() < 5 {
            self.reopened.insert(key, 0);
        }
        let init = *self.init.entry(key).or_insert_with(|| {
            let pos = place.start(screens, main.map(Into::into));
            WinPlace { pos, ..place }
        });
        if ctx.embed_viewports() {
            let id = egui::Id::unique(("window", key));
            let back = !inner_window(ctx, id, title, init.size, |ui| body(ui, msgs));
            return Shown { back, place: None };
        }
        let vid = egui::ViewportId::from_hash_of(("lensbench-window", key));
        let mut b = egui::ViewportBuilder::default()
            .with_title(title)
            .with_icon(icon())
            .with_inner_size(init.size)
            .with_min_inner_size(WINDOW_MIN);
        if let Some(p) = init.pos {
            b = b.with_position(p);
        }
        if self.raise == Some(key) {
            self.raise = None;
            for c in [
                egui::ViewportCommand::Minimized(false),
                egui::ViewportCommand::Focus,
            ] {
                ctx.send_viewport_cmd_to(vid, c);
            }
        }
        if let Some(n) = self.reopened.get_mut(&key) {
            *n += 1;
            if *n > REOPEN_RAISE_AFTER {
                self.reopened.remove(&key);
                ctx.send_viewport_cmd_to(vid, egui::ViewportCommand::Focus);
            } else {
                ctx.request_repaint();
            }
        }
        let own = self.palette == Some(key);
        let mut out = Shown {
            back: false,
            place: None,
        };
        let held = self.held.entry(key).or_default();
        let keeper = self.keepers.entry(Some(key)).or_default();
        let (settle, any_typing) = (self.settle, &mut self.typing);
        ctx.show_viewport_immediate(vid, b, |ui, _| {
            let ctx = &ui.ctx().clone();
            on_screen::keep(ctx, keeper);
            let typing = super::frame::typing(ctx) && !(own && palette.open);
            let closes = ctx.input(|i| i.viewport().close_requested());
            let mut new = window_keys(ctx, key);
            // 書いている途中の欄が値を決めてから閉じる
            if closes && typing {
                new.push(Msg::CloseWindow(Some(key)));
            }
            let (now, later) = held.pass(ctx, typing, new);
            if settle && typing {
                ctx.memory_mut(|m| m.stop_text_input());
            }
            msgs.extend(now);
            let fill =
                egui::Frame::central_panel(&ctx.global_style()).inner_margin(egui::Margin::ZERO);
            egui::CentralPanel::default()
                .frame(fill)
                .show(ui, |ui| body(ui, msgs));
            msgs.extend(later);
            if own && palette.open {
                // 本体の「探す」の場所には寄せない
                let anchor = palette.anchor.take();
                let pick = palette.ui(ctx, items);
                palette.anchor = anchor;
                msgs.extend(pick.map(|m| from_window(key, m)));
            }
            msgs.extend(super::frame::late_input_msg(ctx));
            lensbench_gui_kit::image_util::shoot_window(ctx);
            let (outer, inner) = ctx.input(|i| {
                let v = i.viewport();
                (v.outer_rect, v.inner_rect)
            });
            out.back |= closes && !typing;
            *any_typing |= super::frame::typing(ctx) && !(own && palette.open);
            out.place = inner.map(|r| WinPlace {
                pos: outer.map(|o| [o.min.x, o.min.y]),
                size: [r.width(), r.height()],
            });
        });
        out
    }
}

/// 窓に来たキーの操作（Ctrl+W は窓を閉じる。本体では文書を閉じるキー）
fn window_keys(ctx: &egui::Context, key: WinKey) -> Vec<Msg> {
    // Ctrl+W は Shift を足しても合うので、Ctrl+Shift+W（すべて閉じる）を先に見る
    let msgs = super::frame::key_msgs(ctx);
    let close = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::W));
    let msgs = msgs.into_iter().map(|m| from_window(key, m));
    msgs.chain(close.then_some(Msg::CloseWindow(Some(key))))
        .collect()
}

/// 窓で頼んだ操作の当て方。窓の文書に当たるだけの操作はそのまま（窓は前に出したまま）、パレットはその窓の中に、
/// 結果や確かめが本体に出る操作は本体を前に出す
fn from_window(key: WinKey, m: Msg) -> Msg {
    match m {
        Msg::TogglePalette => Msg::PaletteIn(key),
        m @ (Msg::Save(_)
        | Msg::New
        | Msg::Open
        | Msg::RunAll
        | Msg::Run(_)
        | Msg::Reload
        | Msg::Undo(..)
        | Msg::CycleConfig(_)
        | Msg::FocusImage(_)
        | Msg::Theme(_)
        | Msg::Accent(_)
        | Msg::Lang(_)
        | Msg::ToWindow(..)
        | Msg::AreaWindow(..)
        | Msg::RaiseWindow(_)
        | Msg::CloseWindow(_)) => m,
        m => Msg::InMain(Box::new(m)),
    }
}

/// 窓を作れない環境（Web 版・試験）で、別の窓の代わりに本体の中に出す窓。置き場は本体の真ん中のあたり（区画の見出しや
/// メニューにかぶせない）。× で閉じたら false
fn inner_window(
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
        .min_size(egui::Vec2::from(WINDOW_MIN).min(size))
        .open(&mut open)
        .show(ctx, |ui| {
            // 中身が高さを言わない区画（結果のボードなど）でも、窓を縮めない
            let full = ui.available_rect_before_wrap();
            body(ui);
            ui.expand_to_include_rect(full);
        });
    open
}

/// 窓の題
fn window_title(what: &str, doc: &str) -> String {
    format!("{what} — {doc} — lensbench")
}

/// 別の窓に出した区画を描く。閉じると本体の枠に戻す
pub(super) fn area_windows(
    ctx: &egui::Context,
    (areas, frame, st): (&mut Areas, &mut Frame, &mut AreasUi),
    (wins, pal, doc): (&mut Wins, &mut Pal<'_>, &str),
    viewer: &mut Viewer<'_>,
) {
    let away: Vec<Area> = frame.away.iter().copied().collect();
    for a in away {
        let key = WinKey::Area(a);
        let spec = (
            window_title(area_title(a, viewer.c.s.space), doc),
            frame.window(a),
        );
        let mut msgs = Vec::new();
        let out = wins.show(ctx, key, spec, pal, &mut msgs, |ui, _| {
            viewer.c.in_window = true;
            area_body(ui, a, areas, frame, st, viewer, true);
            viewer.c.in_window = false;
        });
        viewer.c.msgs.extend(msgs);
        if let Some(w) = out.place.filter(|w| *w != frame.window(a)) {
            frame.set_window(a, w);
        }
        if out.back {
            frame.attach(a);
            wins.forget(key);
        }
    }
}

/// パネルの窓の中身: 2 枚以上ならタブの行、その下に表のパネル。押しているタブを返す
fn panes_body(c: &mut Core, w: &mut OsWin, ui: &mut Ui, msgs: &mut Vec<Msg>) -> Option<u64> {
    let mut held = None;
    if w.tabs.len() > 1 {
        held = tab_row(w, ui, msgs);
    }
    w.shown = w.shown.min(w.tabs.len().saturating_sub(1));
    let Some(t) = w.tabs.get_mut(w.shown) else {
        return held;
    };
    let pane = &mut t.pane;
    c.in_window = true;
    ui.push_id(("pane", pane.id), |ui| {
        let frame = egui::Frame::new().inner_margin(PANE_MARGIN);
        if matches!(pane.kind, Kind::Analysis(_)) {
            // 結果は窓の残りいっぱいに（長い表は結果の側が送る）
            frame.show(ui, |ui| c.pane_ui(ui, pane));
            return;
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                frame.show(ui, |ui| {
                    ui.expand_to_include_rect(ui.available_rect_before_wrap());
                    c.pane_ui(ui, pane);
                });
            });
    });
    c.in_window = false;
    held
}

/// 窓のタブの行。押すと表に、× で 1 枚だけ本体に戻す。窓の外へ引きずれるように、押しているタブを返す
fn tab_row(w: &mut OsWin, ui: &mut Ui, msgs: &mut Vec<Msg>) -> Option<u64> {
    let mut held = None;
    let size = egui::vec2(ui.available_width(), HEAD);
    let (row, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    head_fill(ui, row);
    let mut ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("tabs")
            .max_rect(row.shrink2(egui::vec2(6.0, 1.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    egui::ScrollArea::horizontal().show(&mut ui, |ui| {
        ui.horizontal_centered(|ui| {
            for (k, t) in w.tabs.iter().enumerate() {
                let name = t.pane.title();
                let tab = ui.selectable_label(k == w.shown, &name);
                if tab.clicked() {
                    w.shown = k;
                }
                if tab.is_pointer_button_down_on() {
                    held = Some(t.pane.id);
                }
                let tip = trf("Move {} back to the main window", &[&name]);
                let x = ui.add(egui::Button::new("✖").small().frame(false));
                if x.on_hover_text(&tip).accessible_name(tip).clicked() {
                    msgs.push(Msg::TabBack(t.pane.id));
                }
                ui.add_space(4.0);
            }
        });
    });
    held
}

/// 開いている窓 `wins` にタブとして足す項目（無ければ何も出さない）。選んだ窓の番号を返す
pub(super) fn join_menu(ui: &mut Ui, wins: &[(u64, String)]) -> Option<u64> {
    let mut to = None;
    for (id, name) in wins {
        if ui.button(trf("Add to window: {}", &[name])).clicked() {
            to = Some(*id);
            ui.close();
        }
    }
    to
}

/// 画面の点 p で、窓 from のタブを離すと足される窓（題の帯かタブの行の上。重なっていれば後に出した方）
fn drop_target(wins: &Places, from: Option<u64>, p: egui::Pos2) -> Option<u64> {
    let hit = |(id, w): &&(u64, WinPlace)| {
        w.pos.is_some_and(|[x, y]| {
            let size = egui::vec2(w.size[0], DROP_H);
            Some(*id) != from && egui::Rect::from_min_size(egui::pos2(x, y), size).contains(p)
        })
    };
    wins.iter().rev().find(hit).map(|w| w.0)
}

impl Core {
    /// 今の文書のパネルの窓の番号と名前（タブを足す先）。Web 版は窓がブラウザの窓で、タブを足せないので空
    pub(super) fn window_names(&self) -> Vec<(u64, String)> {
        if cfg!(target_arch = "wasm32") {
            return Vec::new();
        }
        (self.d.lay.wins.iter())
            .map(|w| (w.id, w.title()))
            .collect()
    }
}

impl App {
    /// パレットを開く（at の窓の中、None は本体）
    pub(super) fn open_palette(&mut self, at: Option<WinKey>) {
        if at.is_none() {
            self.c.fx.push(super::msg::Effect::LeaveMenus);
        }
        self.wins.palette = at;
        self.palette.show();
    }

    /// パレットを出していた窓がもう無ければ閉じる
    pub(super) fn palette_window_gone(&mut self) {
        let gone = |k| !self.window_list().iter().any(|w| w.0 == k);
        if self.wins.palette.is_some_and(gone) {
            self.wins.palette = None;
            self.palette.open = false;
        }
    }

    /// 中にパレットを出している窓が `mine` に当たれば、パレットの行（そうでなければ空）
    pub(super) fn window_palette(&mut self, mine: impl Fn(WinKey) -> bool) -> Vec<Item<Msg>> {
        if self.palette.open && self.wins.palette.is_some_and(mine) {
            self.palette_items()
        } else {
            Vec::new()
        }
    }

    /// 窓の題に出す今の文書の名前
    pub(super) fn window_doc(&self) -> String {
        let name = self.c.doc_label(self.c.d.id).map(|l| l.0);
        name.unwrap_or_default()
    }

    /// 出している別の窓と名前（区画の窓、全部の文書のパネルの窓の順）
    pub(super) fn window_list(&self) -> Vec<(WinKey, String)> {
        let areas = (self.c.s.frame.away.iter())
            .map(|&a| (WinKey::Area(a), area_title(a, self.c.s.space).to_string()));
        let many = self.c.doc_count() > 1;
        let panes = self.c.order.iter().flat_map(|&id| {
            let doc = self.c.doc_label(id).filter(|_| many);
            let wins = self.c.doc_by_id(id).map(|d| &d.lay.wins[..]);
            wins.unwrap_or_default().iter().map(move |w| {
                let name = match &doc {
                    Some((d, _)) => format!("{} — {d}", w.title()),
                    None => w.title(),
                };
                (WinKey::Panes(w.id), name)
            })
        });
        areas.chain(panes).collect()
    }

    /// 「表示」のメニューの別の窓の一覧: 名前で前に出す、× で戻す、全部戻す
    pub(super) fn windows_menu(&self, ui: &mut Ui, cmd: &mut Option<Msg>) {
        let list = self.window_list();
        if list.is_empty() {
            return;
        }
        let weak = theme::weak_text(ui.visuals());
        ui.label(RichText::new(tr("Separate windows")).small().color(weak));
        for (k, name) in &list {
            ui.horizontal(|ui| {
                if ui.button(name).clicked() {
                    ui.close();
                    *cmd = Some(Msg::RaiseWindow(*k));
                }
                let tip = trf("Move {} back to the main window", &[name]);
                let x = ui.add(egui::Button::new("✖").small().frame(false));
                if x.on_hover_text(&tip).accessible_name(tip).clicked() {
                    ui.close();
                    *cmd = Some(Msg::CloseWindow(Some(*k)));
                }
            });
        }
        if ui.button(tr("Move all back to the main window")).clicked() {
            ui.close();
            *cmd = Some(Msg::CloseWindow(None));
        }
        ui.separator();
    }

    /// 別の窓を閉じて中身を本体に戻す（None は全部の文書の全部の窓）
    pub(super) fn close_windows(&mut self, key: Option<WinKey>) {
        let keys = match key {
            Some(k) => vec![k],
            None => self.window_list().into_iter().map(|w| w.0).collect(),
        };
        for k in keys {
            match k {
                WinKey::Area(a) => self.area_window(a, false),
                WinKey::Panes(id) => {
                    for doc in self.c.order.clone() {
                        self.c.with_doc(doc, |c| c.d.lay.close_window(id));
                    }
                    self.wins.forget(k);
                }
            }
        }
    }

    /// 今の文書のパネルの窓の場所
    fn places(&self) -> Places {
        let wins = self.c.d.lay.wins.iter();
        wins.map(|w| (w.id, w.place)).collect()
    }

    /// タブを本体の窓の外まで引きずって離したら、別の窓に出す。Esc でやめる
    pub(super) fn drag_out(&mut self, ctx: &egui::Context, started: Option<u64>) {
        let (s, places) = (Seen::of(ctx), self.places());
        // 引いている間に、押した窓が閉じたか、文書が替わって隠れた
        let gone = |d: &mut TabDrag| d.from.is_some_and(|w| places.iter().all(|p| p.0 != w));
        if self.wins.drag.take_if(gone).is_some() {
            self.wins.drop = None;
        }
        if let Some((id, p)) = self.wins.pull(ctx, (None, &s), started, &places) {
            self.drop_tab(id, p);
        }
    }

    /// 引きずったタブを画面の点 p で離した: 別の窓のタブの行の上ならその窓に足し、ほかは離した所の新しい窓に
    fn drop_tab(&mut self, id: u64, p: egui::Pos2) {
        match self.wins.drop.take() {
            Some(w) => self.detach(id, Some(w)),
            None => self.detach_at(id, Some((p - egui::vec2(40.0, 12.0)).into())),
        }
    }

    /// パネルを別の窓に出す（win の窓のタブに足す。None は新しい窓）
    pub(super) fn detach(&mut self, id: u64, win: Option<u64>) {
        let lay = &self.c.d.lay;
        let Some(to) = win.filter(|w| lay.wins.iter().any(|x| x.id == *w)) else {
            return self.detach_at(id, None);
        };
        if lay.wins.iter().any(|w| w.id == to && w.has(id)) {
            return;
        }
        let Some(t) = self.take_out(id) else {
            return;
        };
        if let Some(w) = self.c.d.lay.wins.iter_mut().find(|w| w.id == to) {
            w.push(t);
            self.wins.raise(WinKey::Panes(to));
        }
    }

    /// パネルを、本体か別の窓から取り出す（空いた窓は閉じる）
    fn take_out(&mut self, id: u64) -> Option<WinTab> {
        let lay = &mut self.c.d.lay;
        let from = lay.wins.iter().find(|w| w.has(id)).map(|w| w.id);
        let (pane, home) = lay.take(id)?;
        if let Some(w) = from.filter(|w| lay.wins.iter().all(|x| x.id != *w)) {
            self.wins.forget(WinKey::Panes(w));
        }
        Some(WinTab { pane, home })
    }

    /// パネルを新しい窓に出す。大きさは同じ種類の窓で最後に使ったもの、pos が無ければ位置も（もう窓があればずらす）
    fn detach_at(&mut self, id: u64, pos: Option<[f32; 2]>) {
        // 1 枚だけの窓のパネルは、もうその窓に出ている
        let alone = |w: &OsWin| w.has(id) && w.tabs.len() == 1;
        if self.c.d.lay.wins.iter().any(alone) {
            return;
        }
        let Some(tab) = self.take_out(id) else {
            return;
        };
        let k = &tab.pane.kind;
        let mut place = (self.c.s.frame).pane_window(k.window_key(), k.window_size());
        place.pos = pos.or(place.pos);
        while let Some(p) = place.pos.as_mut().filter(|p| {
            (self.c.d.lay.wins.iter())
                .filter_map(|w| w.place.pos)
                .any(|q| (p[0] - q[0]).abs() + (p[1] - q[1]).abs() < 16.0)
        }) {
            *p = [p[0] + 28.0, p[1] + 28.0];
        }
        let id = self.add_window(vec![tab], place);
        if pos.is_some() {
            self.wins.dropped(id);
        }
    }

    /// 新しい窓。画面の端で離して窓が画面からはみ出すときは、出した後に中へ収める（[`on_screen::keep`]）
    fn add_window(&mut self, tabs: Vec<WinTab>, place: WinPlace) -> u64 {
        let id = self.c.new_id();
        self.c.d.lay.wins.push(OsWin {
            id,
            tabs,
            shown: 0,
            place,
        });
        id
    }

    /// 本体の窓の外へ引きずって離したフロートのパネルを、その場所の別の窓にする（タブはまとめて 1 つの窓に）
    pub(super) fn float_out(&mut self, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        let outer = ctx.input(|i| i.viewport().inner_rect);
        let dragging = ctx.input(|i| i.pointer.any_down());
        // 別の窓に出した表の区画のフロートは、その窓の座標なので見ない
        if self.c.s.frame.is_away(Area::Table) {
            return;
        }
        let dock = &mut self.c.d.lay.areas.table;
        let mut held = dragging;
        let mut out = Vec::new();
        for k in 1..dock.surfaces_count() {
            let si = egui_dock::SurfaceIndex(k);
            let Some(ws) = dock.get_window_state(si) else {
                continue;
            };
            held |= ws.dragged();
            let r = ws.rect();
            if dragging || ws.dragged() || !r.is_finite() || screen.contains(r.center()) {
                continue;
            }
            out.push((si, r));
        }
        // 本体の窓を縮めて外に出たフロートは、引いて離したのではない
        let released = std::mem::replace(&mut self.wins.float_held, held) && !held;
        for (si, r) in out.into_iter().rev() {
            let surface = self.c.d.lay.areas.table.remove_surface(si);
            let Some(egui_dock::Surface::Window(tree, _)) = surface else {
                continue;
            };
            let tabs: Vec<WinTab> = (tree.tabs().cloned())
                .map(|pane| WinTab { pane, home: None })
                .collect();
            if tabs.is_empty() {
                continue;
            }
            // 本体の窓の中の座標を画面の座標に
            let base = outer.map_or(egui::Vec2::ZERO, |o| o.min.to_vec2());
            let place = WinPlace {
                pos: Some((r.min + base).into()),
                size: [r.width().max(WINDOW_MIN[0]), r.height().max(280.0)],
            };
            let id = self.add_window(tabs, place);
            if released {
                self.wins.dropped(id);
            }
        }
    }

    /// 今の文書のパネルの窓を描く。閉じると中身を本体に戻す
    pub(super) fn os_windows(&mut self, ctx: &egui::Context) {
        if self.c.d.lay.wins.is_empty() {
            return;
        }
        let ids: Vec<u64> = self.c.d.lay.wins.iter().map(|w| w.id).collect();
        let items = self.window_palette(|k| ids.iter().any(|&id| k == WinKey::Panes(id)));
        let doc = self.window_doc();
        let places = self.places();
        let mut pal = (&mut self.palette, &items[..]);
        let mut wins = std::mem::take(&mut self.c.d.lay.wins);
        let (mut back, mut dropped) = (Vec::new(), None);
        for w in &mut wins {
            // Web 版: 別のタブに出したパネルは描かない
            #[cfg(target_arch = "wasm32")]
            if (self.tabs.as_ref()).is_some_and(|t| w.tabs.iter().any(|p| t.is_open(p.pane.id))) {
                continue;
            }
            let key = WinKey::Panes(w.id);
            let spec = (window_title(&w.title(), &doc), w.place);
            let over = self.wins.drop == Some(w.id);
            let c = &mut self.c;
            let mut msgs = Vec::new();
            let mut held = None;
            let out = (self.wins).show(ctx, key, spec, &mut pal, &mut msgs, |ui, msgs| {
                let tab = panes_body(c, w, ui, msgs);
                held = Some((Seen::of(ui.ctx()), tab));
                if over {
                    // 今離すとこの窓のタブになる
                    let r = ui.ctx().content_rect();
                    let line = egui::Stroke::new(4.0, ui.visuals().selection.stroke.color);
                    ui.painter().hline(r.x_range(), r.top() + 2.0, line);
                }
            });
            self.c.msgs.extend(msgs);
            if let Some((s, tab)) = held {
                let end = self.wins.pull(ctx, (Some(w.id), &s), tab, &places);
                dropped = dropped.or(end);
            }
            if let Some(p) = out.place.filter(|p| *p != w.place) {
                w.place = p;
                if let Some(k) = w.tabs.first().map(|t| t.pane.kind.window_key()) {
                    let mem = &mut self.c.s.frame.pane_windows;
                    mem.insert(k.into(), p);
                }
            }
            if out.back {
                back.push(w.id);
            }
        }
        // 窓を出している間に足された窓（パネルの右クリックなど）
        wins.append(&mut self.c.d.lay.wins);
        self.c.d.lay.wins = wins;
        for id in back {
            self.c.d.lay.close_window(id);
            self.wins.forget(WinKey::Panes(id));
        }
        if let Some((id, p)) = dropped {
            self.drop_tab(id, p);
        }
        board_ui::card_edit_out(&mut self.c.d.p.board_ui, &mut self.c.d.lay.areas);
    }

    /// 別の窓に出しているパネルなら、そのタブを表に出して窓を前に出す
    pub(super) fn raise_pane(&mut self, id: u64) -> bool {
        let Some(w) = self.c.d.lay.wins.iter_mut().find(|w| w.has(id)) else {
            return false;
        };
        w.shown = w.tabs.iter().position(|t| t.pane.id == id).unwrap_or(0);
        self.wins.raise(WinKey::Panes(w.id));
        true
    }

    /// 1 枚だけのパネル k を別の窓に出していれば、その窓を前に出す（本体に 2 枚目を足さない）。Web 版の別の窓も
    /// 元のタブの選択に従うので同じ（ブラウザが前に出すのを断ることはある）
    pub(super) fn raise_single(&mut self, k: &Kind) -> bool {
        let id = (self.c.d.lay.away())
            .find(|p| k.single() && k.same(&p.kind))
            .map(|p| p.id);
        #[cfg(target_arch = "wasm32")]
        if let Some((id, t)) = id.zip(self.tabs.as_ref()) {
            if t.focus(id) {
                return true;
            }
        }
        id.is_some_and(|id| self.raise_pane(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 引きずったタブは、窓の題とタブの行の上で離したときだけその窓に足す（中身の上や外なら新しい窓）
    #[test]
    fn a_tab_joins_the_window_under_its_heading() {
        let win = |id: u64, x: f32| {
            let place = WinPlace {
                pos: Some([x, 100.0]),
                size: [400.0, 300.0],
            };
            (id, place)
        };
        let wins = vec![win(1, 0.0), win(2, 300.0)];
        let at = |x: f32, y: f32| drop_target(&wins, None, egui::pos2(x, y));
        assert_eq!(at(50.0, 120.0), Some(1));
        assert_eq!(at(350.0, 120.0), Some(2), "the later window is on top");
        assert_eq!(at(50.0, 300.0), None, "over the contents");
        assert_eq!(at(50.0, 90.0), None);
        let own = drop_target(&wins, Some(2), egui::pos2(350.0, 120.0));
        assert_eq!(own, Some(1), "the window the tab comes from");
    }
}
