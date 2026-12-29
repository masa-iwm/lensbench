//! 1 フレームの画面の段（[`App::update`] から分けた）: 入力、窓の題と枠、パネル、小窓

use super::*;
use lensbench_gui_kit::widgets::menu;

impl App {
    /// 窓に落としたファイルとキーを操作にして当てる。欄に書いている途中の操作は、欄が値を決めてから当てる
    /// （返した操作を、パネルを描いた後に [`App::handle_held_input`] へ）
    pub(super) fn handle_input(&mut self, ctx: &egui::Context) -> Vec<Msg> {
        let mut new = input_msgs(ctx);
        // Ctrl+W: 今の文書を閉じる（Ctrl+Shift+W は上の input_msgs が先に取る）
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::W)) {
            new.push(Msg::Doc(super::doc::DocAct::Close(self.c.d.id)));
        }
        // 上の帯へ。F10 は書いている値を決めてから、Alt は書いている間は受けない（IME の切り替え・数の増減に使う）
        let f10 =
            ctx.input_mut(|i| i.modifiers.is_none() && i.consume_key(Modifiers::NONE, Key::F10));
        if menu::alt_alone(ctx) && !typing(ctx) || f10 {
            new.push(Msg::MenuBar);
        }
        let typing = self.typing(ctx);
        // 閉じ直したときは待たせない（決められない字が残る欄はフォーカスを持ったままで、止めるのを繰り返してしまう）
        #[cfg(not(target_arch = "wasm32"))]
        if self.close_held || ctx.input(|i| i.viewport().close_requested()) {
            let again = std::mem::take(&mut self.quit_again);
            if typing && !again && !self.unattended() {
                new.push(Msg::Quit);
                self.quit_again = true;
            }
        }
        let (now, later) = self.held_keys.pass(ctx, typing, new);
        // 別の窓の欄も、待たせた操作を当てる前に決めさせる
        self.wins.settle = !later.is_empty();
        for m in now {
            self.dispatch(ctx, m);
        }
        later
    }

    /// 値を決める欄に書いている途中か（パレットの欄は値を決める欄でない）
    pub(super) fn typing(&self, ctx: &egui::Context) -> bool {
        typing(ctx) && !self.palette.open || self.wins.was_typing
    }

    /// 欄が値を決めた後に、待たせていた操作を当てる（欄が頼んだ操作の後に並べる）
    pub(super) fn handle_held_input(&mut self, held: Vec<Msg>) {
        self.c.msgs.extend(held);
    }

    /// パネルを描いた後のキー: パネルが使わなかったものだけ。Ctrl+A・Ctrl+Shift+A はマルチコンフィグの次・前の構成
    /// （入力欄にフォーカスがあるときは全選択、面の表を使っているときは表の全部の行の選択に、パネルが先に取る）
    pub(super) fn handle_late_input(&mut self, ctx: &egui::Context) {
        if let Some(m) = late_input_msg(ctx) {
            self.dispatch(ctx, m);
        }
        self.unzoom_on_esc(ctx);
    }

    /// 窓の題（開いている文書と変更の印）と、OS の枠を使うか
    pub(super) fn sync_window_chrome(&mut self, ctx: &egui::Context) {
        // 組合せの系は保存したプロジェクトの名前（一時ファイルの名前は出さない）。タブと同じく、同じファイル名の
        // ほかの文書があれば親のフォルダの名前も
        let shown = self.c.d.loc.shown().filter(|f| f.file_name().is_some());
        let name = shown.and(self.c.doc_label(self.c.d.id)).map(|l| l.0);
        let title = docs::window_title(name.as_deref(), self.c.dirty());
        // 変わったときだけ送る（送ると次のフレームを描くので、毎フレーム送ると何もしていなくても描き続ける）
        let changed = ctx.data_mut(|d| {
            let k = egui::Id::unique("lensbench-title");
            let same = d.get_temp::<String>(k).is_some_and(|t| t == title);
            if !same {
                d.insert_temp(k, title.clone());
            }
            !same
        });
        if changed {
            // Web 版はブラウザのタブの題にする（起動確認 scripts/web_smoke.mjs が開いたファイルの名前を見る）
            #[cfg(target_arch = "wasm32")]
            crate::web_tabs::set_title(&title);
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let os = self.c.s.os_titlebar || self.tour.is_some();
            if self.decorations != Some(os) {
                self.decorations = Some(os);
                ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(os));
                // 枠を付け外しすると、Windows は窓の外形を保って中身の大きさを変える。起動のたびに枠を外すと、終わりに
                // 保存する中身の大きさが枠の分（幅 16 px など）ずつ大きくなっていた。中身の大きさを保つ（最大化・全画面は
                // 大きさを送ると元に戻るので、元に戻した最初のフレームで保存の大きさを送る。下の restore_normal_size）
                if let Some(r) = ctx
                    .input(|i| i.viewport().inner_rect)
                    .filter(|_| !maximized(ctx))
                {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(r.size()));
                    ctx.data_mut(|d| d.remove_temp::<egui::Vec2>(normal_size_id()));
                }
            } else {
                restore_normal_size(ctx);
            }
            if !os {
                crate::chrome::resize_edges(ctx);
            }
        }
    }

    /// 上の帯・下の行・区画の枠・別の窓のパネル
    pub(super) fn show_panels(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        egui::Panel::top("header")
            .frame(
                egui::Frame::side_top_panel(&ctx.global_style())
                    .inner_margin(egui::Margin::symmetric(10, 6)),
            )
            .show(ui, |ui| self.header(ctx, ui));
        egui::Panel::top("doc-tabs")
            .frame(
                egui::Frame::side_top_panel(&ctx.global_style())
                    .inner_margin(egui::Margin::symmetric(10, 2)),
            )
            .show(ui, |ui| {
                let custom = crate::chrome::custom(self.c.s.os_titlebar);
                crate::chrome::title_row(ui, custom, |ui| {
                    // 文書のタブと同じ行の右に条件の帯（高さを取らない。帯の幅を残してタブを並べる）
                    ui.horizontal(|ui| {
                        let bar = self.cond_bar_width(ui);
                        let w = (ui.available_width() - bar).max(120.0);
                        let h = ui.available_height();
                        ui.allocate_ui(egui::vec2(w, h), |ui| self.doc_tabs(ui));
                        self.cond_bar(ui);
                    });
                });
            });
        if self.c.motions_shown() {
            egui::Panel::top("motions")
                .frame(
                    egui::Frame::side_top_panel(&ctx.global_style())
                        .inner_margin(egui::Margin::symmetric(10, 2)),
                )
                .show(ui, |ui| self.motion_bar(ui));
        }
        if self.c.iris_shown() {
            egui::Panel::top("iris")
                .frame(
                    egui::Frame::side_top_panel(&ctx.global_style())
                        .inner_margin(egui::Margin::symmetric(10, 2)),
                )
                .show(ui, |ui| self.iris_bar(ui));
        }
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        lensbench_gui_kit::theme::follow_screen(ctx, &self.c.s.look);
        // パネルは今の文書が持つ。描く間だけ取り出す（パネルは同じ文書の欄を Viewer から借りる）
        let frame_ui::ViewerOut {
            to_window,
            added,
            dragging,
        } = self.show_areas(ui);
        self.drag_out(ctx, dragging);
        // カタログ・ツリーの行を引きずっている間は、ポインタの横に名前（落とせない所では理由も）を出す
        let part = egui::DragAndDrop::payload::<combo::DropPart>(ctx);
        let lift = self.c.d.p.tree.lift.as_ref();
        let label = part.map(|p| (format!("{} {}", p.0.vendor, p.0.part), None));
        let label = label.or_else(|| lift.map(|l| (l.label(), l.shown().and_then(|s| s.no))));
        if let (Some((name, no)), Some(q)) = (label, ctx.pointer_latest_pos()) {
            ctx.set_cursor_icon(match no {
                Some(_) => egui::CursorIcon::NoDrop,
                None => egui::CursorIcon::Grabbing,
            });
            egui::Area::new(egui::Id::unique("lensbench-drop-pick"))
                .order(egui::Order::Tooltip)
                .fixed_pos(q + egui::vec2(14.0, 10.0))
                .interactable(false)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_max_width(280.0);
                        ui.label(name);
                        if let Some(why) = no {
                            ui.colored_label(ui.visuals().error_fg_color, why);
                        }
                    });
                });
        }
        self.push_added(added);
        for (id, win) in to_window {
            self.detach(id, win);
        }
        self.float_out(ctx);
        #[cfg(target_arch = "wasm32")]
        self.web_tabs(ctx);
        self.os_windows(ctx);
    }

    /// 「＋」で足したパネルを区画に入れて選ぶ（1 枚だけのパネルがもうあれば、2 枚目を作らず表に出す）。
    /// 表の区画の「＋」はその葉に、ほかは種類の区画に
    fn push_added(&mut self, added: Vec<(Option<egui_dock::NodePath>, Kind)>) {
        for (at, k) in added {
            if k.single() {
                if let Some(id) = self.c.d.lay.areas.single_of(&k) {
                    self.focus(id);
                    continue;
                }
                if self.raise_single(&k) {
                    continue;
                }
            }
            let id = self.c.new_id();
            let a = k.area();
            let areas = &mut self.c.d.lay.areas;
            let pane = Pane { id, kind: k };
            match at.filter(|_| a == layout::Area::Table) {
                Some(path) => {
                    areas.table.set_focused_node_and_surface(path);
                    areas.table.push_to_focused_leaf(pane);
                }
                None => areas.push(pane),
            }
            self.mark_if_folded(a);
        }
    }

    /// パレット・頼まれた操作・小窓・確かめ
    pub(super) fn show_dialogs(&mut self, ctx: &egui::Context) {
        // 項目はパレットを開いているときだけ作る。別の窓で開いたパレットはその窓が描く
        self.palette_window_gone();
        if self.palette.open && self.wins.palette.is_none() {
            let items = self.palette_items();
            if let Some(m) = self.palette.ui(ctx, &items) {
                self.dispatch(ctx, m);
            }
        }
        self.dispatch_queued(ctx);
        if self.c.folders_open {
            self.c.folders_window(ctx);
        }
        self.close_guard(ctx);
        self.doc_close_guard(ctx);
        self.close_docs_window(ctx);
        self.take_shot(ctx);
        self.c.missing_glass_window(ctx);
        self.c.missing_files_window(ctx);
        self.c.table_window(ctx);
        self.c.swaps_window(ctx);
        if self.c.help_open {
            self.c.help_window(ctx);
        }
        if self.c.p.cat_save.open {
            self.c.cat_save_window(ctx);
        }
        self.c.fill_window(ctx);
        self.c.export_window(ctx);
        self.c.name_window(ctx);
        self.c.rename_window(ctx);
        // 別の窓で出た確かめはその窓に出す（窓が閉じていれば本体に）
        #[cfg(target_arch = "wasm32")]
        let elsewhere = self.c.ask_from().is_some_and(|id| {
            self.c.d.lay.away().any(|p| p.id == id)
                && self.tabs.as_ref().is_some_and(|t| t.is_open(id))
        });
        #[cfg(not(target_arch = "wasm32"))]
        let elsewhere = false;
        if !elsewhere {
            self.c.ask_ui(ctx);
        }
    }
}

/// 窓に落としたファイルとキーの操作（パネルを描く前）
pub(super) fn input_msgs(ctx: &egui::Context) -> Vec<Msg> {
    let mut out = Vec::new();
    let files = crate::files::dropped(ctx.input(|i| i.raw.dropped_files.clone()));
    out.extend(super::open_doc::open_msg(files));
    out.extend(key_msgs(ctx));
    out
}

/// ワークスペースのキー（Ctrl と一緒に。[`Space::ALL`] の順）
const SPACE_KEYS: [Key; 6] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
];

/// キーの操作（パネルを描く前）
pub(super) fn key_msgs(ctx: &egui::Context) -> Vec<Msg> {
    let mut out = Vec::new();
    let keys = [
        (
            Modifiers::COMMAND | Modifiers::SHIFT,
            Key::S,
            Msg::Save(true),
        ),
        (Modifiers::COMMAND, Key::S, Msg::Save(false)),
        (Modifiers::COMMAND, Key::N, Msg::New),
        (Modifiers::COMMAND, Key::O, Msg::Open),
        (Modifiers::COMMAND, Key::K, Msg::TogglePalette),
        (Modifiers::NONE, Key::F5, Msg::RunAll),
        (
            Modifiers::NONE,
            Key::F9,
            Msg::Run(crate::run_data::RunAct::Toggle),
        ),
        (
            Modifiers::NONE,
            Key::F11,
            Msg::ZoomArea(layout::Area::Figure),
        ),
        (Modifiers::SHIFT, Key::F6, Msg::NextArea(true)),
        (Modifiers::NONE, Key::F6, Msg::NextArea(false)),
        (Modifiers::NONE, Key::F8, Msg::NextView),
        (Modifiers::ALT, Key::Enter, Msg::Properties),
        (Modifiers::COMMAND, Key::R, Msg::Reload),
        (Modifiers::NONE, Key::F1, Msg::ToggleHelp),
        (
            Modifiers::COMMAND | Modifiers::SHIFT,
            Key::Tab,
            Msg::Doc(super::doc::DocAct::Cycle(true)),
        ),
        (
            Modifiers::COMMAND,
            Key::Tab,
            Msg::Doc(super::doc::DocAct::Cycle(false)),
        ),
        (
            Modifiers::COMMAND,
            Key::T,
            Msg::Doc(super::doc::DocAct::New),
        ),
        (
            Modifiers::COMMAND | Modifiers::SHIFT,
            Key::W,
            Msg::Doc(super::doc::DocAct::CloseAll),
        ),
    ];
    ctx.input_mut(|i| {
        for (s, k) in Space::ALL.into_iter().zip(SPACE_KEYS) {
            if i.consume_key(Modifiers::COMMAND, k) {
                out.push(Msg::Space(s));
            }
        }
        for (m, k, msg) in keys {
            if i.consume_key(m, k) {
                out.push(msg);
            }
        }
    });
    out.extend(undo_msg(ctx));
    out
}

/// 文字を書いている間か（文字の欄・書き換え中の数の欄と表のセル）。`egui_wants_keyboard_input` は図・木・表など、キーを
/// 受けるだけの部品のフォーカスでも true になるので使わない
pub(super) fn typing(ctx: &egui::Context) -> bool {
    ctx.text_edit_focused()
}

/// 文字を書いている欄（元に戻す段は、この欄を離れるまでを 1 段にする。押した木の行・ボタンもフォーカスを持ったままに
/// なるが、続けた操作を 1 段にまとめない）
pub(super) fn typing_in(ctx: &egui::Context) -> Option<egui::Id> {
    ctx.memory(|m| m.focused()).filter(|_| typing(ctx))
}

/// 本体の窓を前に出す
pub(super) fn to_front(ctx: &egui::Context) {
    for c in [
        egui::ViewportCommand::Minimized(false),
        egui::ViewportCommand::Visible(true),
        egui::ViewportCommand::Focus,
    ] {
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, c);
    }
}

/// Ctrl+Z・Ctrl+Y（Ctrl+Shift+Z）: 系の変更を元に戻す・やり直す（文字を書いている間は欄の文字の取り消し）。ポインタを
/// 押している間は受けない（ドラッグの途中で戻すと、そのドラッグが 2 段に分かれる）
fn undo_msg(ctx: &egui::Context) -> Option<Msg> {
    if typing(ctx) {
        return None;
    }
    let (redo, undo) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::COMMAND, Key::Y)
                || i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z),
            i.consume_key(Modifiers::COMMAND, Key::Z),
        )
    });
    let held = ctx.input(|i| i.pointer.any_down());
    ((undo || redo) && !held).then_some(Msg::Undo(undo, 1))
}

/// パネルを描いた後のキーの操作
pub(super) fn late_input_msg(ctx: &egui::Context) -> Option<Msg> {
    if typing(ctx) {
        return None;
    }
    let (back, fwd) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::A),
            i.consume_key(Modifiers::COMMAND, Key::A),
        )
    });
    (back || fwd).then_some(Msg::CycleConfig(back))
}

/// 最大化か全画面か
#[cfg(not(target_arch = "wasm32"))]
fn maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized == Some(true) || i.viewport().fullscreen == Some(true))
}

/// 前の終わりに保存した、最大化していないときの中身の大きさ（egui のメモリ。最大化で始まったときだけ使う）
#[cfg(not(target_arch = "wasm32"))]
fn normal_size_id() -> egui::Id {
    egui::Id::unique("lensbench-normal-size")
}

/// 保存の大きさ（eframe の "window"）を覚える。起動で App を作る前に呼ぶ
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn remember_normal_size(cc: &eframe::CreationContext<'_>) {
    let v = cc.storage.and_then(|st| st.get_string("window"));
    if let Some(v) = v.as_deref().and_then(normal_size) {
        cc.egui_ctx.data_mut(|d| d.insert_temp(normal_size_id(), v));
    }
}

/// eframe の "window"（egui-winit の WindowSettings の RON）の、最大化していないときの中身の大きさ
#[cfg(not(target_arch = "wasm32"))]
fn normal_size(ron_text: &str) -> Option<egui::Vec2> {
    #[derive(serde::Deserialize)]
    struct Geometry {
        inner_size_points: egui::Vec2,
    }
    #[derive(serde::Deserialize)]
    struct Window {
        normal_geometry: Geometry,
    }
    let w: Window = ron::from_str(ron_text).ok()?;
    Some(w.normal_geometry.inner_size_points)
}

/// 最大化（全画面）で始まり枠を外したとき、Windows が持つ「元に戻したときの大きさ」は枠の分ずれている。
/// 元に戻した最初のフレームで保存の大きさを送る（最大化の往復のたびに広がっていた）
#[cfg(not(target_arch = "wasm32"))]
fn restore_normal_size(ctx: &egui::Context) {
    if maximized(ctx) {
        return;
    }
    if let Some(v) = ctx.data_mut(|d| d.remove_temp::<egui::Vec2>(normal_size_id())) {
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(v));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    /// eframe 0.37 が保存する形から、最大化していないときの大きさを読む（読めない形は None）
    #[test]
    fn reads_normal_size_from_saved_window() {
        let s = "(normal_geometry:(outer_position_pixels:Some((x:0.0,y:0.0)),scale_factor:1.0,inner_size_points:(x:1280.0,y:820.0)),fullscreen:false,maximized:true)";
        assert_eq!(super::normal_size(s), Some(egui::vec2(1280.0, 820.0)));
        assert_eq!(
            super::normal_size("(inner_size_points:(x:1.0,y:2.0))"),
            None
        );
    }
}
