//! 左の構造の区画の上に出す構造の木（要素・状態・光束・光源・機構部品）。行と開閉・キーで動く今の行は
//! [`lensbench_docedit::tree`]、選んだ物は文書の選択（[`lensbench_docedit::selection`]）が持ち、ここは見える行を描いて
//! 押した行の操作を当てるだけ

pub(super) mod rename;

use super::*;
use crate::combo::FigAct;
use egui::emath::GuiRounding as _;
use lensbench_docedit::doc_edit::ungroup_ops;
use lensbench_docedit::fig_edit::{duplicate_edits, FigEdit};
use lensbench_docedit::selection::{Pick, Place};
use lensbench_docedit::tree::{is_end_detector, reach, Act, Node, Tree, What};
use lensbench_docedit::tree_move::{self, handle, Lift};
use lensbench_gui_kit::fonts::middle;
use lensbench_gui_kit::widgets::mark::{triangle, Dir};
use lensbench_gui_model::node::{self, NodeAct, NodeItem};

/// 右上の「＋」に空ける幅
const ADD: f32 = 40.0;
/// 行の高さ
const ROW: f32 = 20.0;
/// 1 段の字下げと、開閉の印の幅
const INDENT: f32 = 12.0;
const ARROW: f32 = 16.0;

/// 行への操作
#[derive(Clone, Copy)]
pub(super) enum Do {
    /// 選ぶ（クリック・矢印）
    Pick(usize),
    /// 開く（ダブルクリック・Enter）: 要素は面を表で、光束は計算に使う、経路の外の要素は通る光束・状態に替える
    Open(usize),
    /// 開閉
    Toggle(usize),
    /// 選び集めに出し入れする（Ctrl+クリック）
    Mark(usize),
    /// 選び始めた行からここまでを集める（Shift+クリック・Shift+↑↓）
    MarkTo(usize),
    /// 引き始める
    Lift(usize),
    /// 物への操作
    Node(NodeAct, usize),
}

impl Core {
    /// 行の全部を出すのに要る高さ
    pub(super) fn tree_height(&self) -> f32 {
        ROW * (self.d.doc.tree().nodes.len() as f32 + 0.5)
    }

    /// 構造の木
    pub(super) fn tree_ui(&mut self, ui: &mut Ui) {
        let tree = self.d.doc.tree();
        // 名前の付け替えに従い、消えた物の選びを外してから読む（この区画はほかのパネルより先に描く）
        self.settle_selection();
        let moved = self.d.p.tree.sync(&tree, &self.d.p.sel);
        let rect = ui.available_rect_before_wrap();
        let id = ui.scope_id().with("structure-tree");
        let focus = ui
            .interact(rect, id, egui::Sense::click())
            .accessible_name(tr("System tree"));
        let mut todo = Vec::new();
        let mut show = moved;
        // 行を引いている間（Esc でやめたら、印を消すだけで選びは残す）
        let lifted = self.d.p.tree.lift.is_some();
        if egui::DragAndDrop::payload::<TreeRow>(ui.ctx()).is_none() {
            self.d.p.tree.lift = None;
        }
        if focus.has_focus() {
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
            // 欄を出している間のキーは欄のもの（Esc で選択まで外さない）
            if !lifted
                && ui
                    .data(|d| d.get_temp::<egui::Pos2>(id.with("menu")))
                    .is_none()
            {
                show |= self.tree_keys(ui, &tree, &mut todo);
            }
        }
        // キーで開いた欄: 今の行の下に出し、選ぶ・Esc・外のクリックまで残す（行と場所は egui の一時の記憶に）
        let menu_id = id.with("menu");
        let fresh = focus.has_focus() && lensbench_gui_kit::widgets::menu::menu_key(ui);
        let mut menu_at = None;
        // カタログの行を引きずっている間は、ポインタの下の行に足す所の印を出す
        let part = egui::DragAndDrop::payload::<crate::combo::DropPart>(ui.ctx());
        let mut drop = None;
        let mut on_row = false;
        // 行の右端の「＋」がバーの下にならないよう、バーの分の幅を空ける
        let bar = &mut ui.spacing_mut().scroll;
        bar.floating_allocated_width = bar.bar_width;
        egui::ScrollArea::vertical()
            .id_salt("structure-tree-scroll")
            .auto_shrink([false, false])
            .show_viewport(ui, |ui, view| {
                let n = self.d.p.tree.rows().len();
                ui.set_height(ROW * n as f32);
                let top = ui.min_rect().left_top();
                let width = ui.available_width();
                let row = |i: usize| {
                    egui::Rect::from_min_size(
                        top + egui::vec2(0.0, ROW * i as f32),
                        egui::vec2(width, ROW),
                    )
                };
                let cur = self.d.p.tree.cursor();
                if show {
                    let at = cur.and_then(|c| self.d.p.tree.rows().iter().position(|&k| k == c));
                    if let Some(i) = at {
                        ui.scroll_to_rect(row(i), None);
                    }
                }
                let lift = self.d.p.tree.lift.is_some();
                let pointer = ui.input(|i| i.pointer.latest_pos());
                if let Some(q) = pointer.filter(|_| lift) {
                    // 端まで引いたら送る
                    let r = ui.clip_rect();
                    let by = (r.top() + ROW - q.y).max(0.0) - (q.y - r.bottom() + ROW).max(0.0);
                    if by != 0.0 && r.x_range().contains(q.x) {
                        ui.scroll_with_delta(egui::vec2(0.0, by.clamp(-ROW, ROW) * 0.4));
                        ui.ctx().request_repaint();
                    }
                    let at = r.contains(q).then(|| {
                        let y = (q.y - top.y) / ROW;
                        let k = self.d.p.tree.rows().get(y.max(0.0) as usize);
                        k.map(|&k| (k, y.fract()))
                    });
                    self.lift_over(at);
                }
                // 見える行だけ描く（要素の多い系でも 1 フレームが重くならない）
                let first = (view.min.y / ROW).floor().max(0.0) as usize;
                let last = ((view.max.y / ROW).ceil().max(0.0) as usize).min(n);
                for i in first..last {
                    let k = self.d.p.tree.rows()[i];
                    // 右上の「＋」（行より少し高い）にかかる行は、字をその手前で切る
                    let text = if row(i).top() < rect.top() + ROW + 6.0 {
                        width - ADD
                    } else {
                        width
                    };
                    let r = self.tree_row(ui, (row(i), text), k, &tree.nodes[k], &mut todo);
                    if r.clicked() || r.secondary_clicked() {
                        focus.request_focus();
                    }
                    if fresh && cur == Some(k) {
                        menu_at = Some(r.rect.left_bottom() + egui::vec2(24.0, 0.0));
                    }
                    if let Some(part) = part.as_ref().filter(|_| ui.rect_contains_pointer(row(i))) {
                        on_row = true;
                        let v = self.d.doc.view();
                        drop = tree.nodes[k].drop_place(&v, self.d.doc.truth_ref());
                        if let Some(at) = drop {
                            // 並びに入る品は行の下の線、機構部品・並びの最後は行の枠
                            let line = part.0.kind != lensbench_gui_model::catalog::RowKind::Mech
                                && at != Place::End;
                            drop_mark(ui, row(i), line);
                        }
                    }
                    let shown = self.d.p.tree.lift.as_ref().and_then(|l| l.shown());
                    if let Some(s) = shown.filter(|s| s.row == Some(k)) {
                        let deep = tree.nodes[k].depth + usize::from(s.deep);
                        lift_mark(ui, row(i), INDENT * deep as f32, &s);
                    }
                    if focus.has_focus() && cur == Some(k) {
                        ui.painter().rect_stroke(
                            row(i).shrink(1.0),
                            3.0,
                            ui.visuals().widgets.active.bg_stroke,
                            egui::StrokeKind::Inside,
                        );
                    }
                }
            });
        // 行の下の空いた所は並びの最後
        let shown = self.d.p.tree.lift.as_ref().and_then(|l| l.shown());
        if let Some(s) = shown.filter(|s| s.row.is_none()) {
            lift_mark(ui, rect, 0.0, &s);
        }
        // 足すボタンは右上に浮かせる（送っても残る）
        let at = egui::Rect::from_min_size(
            egui::pos2(rect.right() - ADD, rect.top()),
            egui::vec2(28.0, ROW),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
            self.add_button(ui, "＋");
        });
        if let Some(at) = menu_at {
            ui.data_mut(|d| d.insert_temp(menu_id, at));
        }
        if let Some(at) = ui.data(|d| d.get_temp::<egui::Pos2>(menu_id)) {
            let row = (self.d.p.tree.cursor()).filter(|&k| tree.nodes[k].on_path);
            let row = row.filter(|&k| node::has_menu(&tree.nodes[k]));
            let close = row.is_none_or(|k| {
                lensbench_gui_kit::widgets::menu::float_menu(ui, menu_id, at, 320.0, fresh, |ui| {
                    let a = self.tree_menu(ui, &tree.nodes[k], k);
                    todo.extend(a);
                    a.is_some()
                })
            });
            if close {
                ui.data_mut(|d| d.remove::<egui::Pos2>(menu_id));
            }
        }
        for a in todo {
            self.tree_do(&tree, a);
        }
        if lifted && ui.input(|i| i.pointer.any_released()) {
            egui::DragAndDrop::clear_payload(ui.ctx());
            self.drop_lift();
        }
        if let Some(part) = part {
            // 行の下の空いた所は並びの最後
            if !on_row && ui.rect_contains_pointer(rect) {
                drop = Some(Place::End);
                drop_mark(ui, rect, false);
            }
            if let Some(at) = drop.filter(|_| ui.input(|i| i.pointer.any_released())) {
                egui::DragAndDrop::clear_payload(ui.ctx());
                self.add_part(at, &part.0);
            }
        }
    }

    /// 1 行を描く
    fn tree_row(
        &self,
        ui: &mut Ui,
        (rect, text_width): (egui::Rect, f32),
        k: usize,
        n: &Node,
        todo: &mut Vec<Do>,
    ) -> egui::Response {
        let v = ui.visuals();
        let marked = self.d.p.tree.is_marked(k);
        let (weak, selected) = (theme::weak_text(v), marked || n.selected(&self.d.p.sel));
        let id = ui.scope_id().with(("structure-row", k));
        // 行はキーのフォーカスを取らない（木が 1 つのフォーカスを持ち、矢印で行を動く）
        let sense = match handle(n) {
            Some(_) => egui::Sense::CLICK | egui::Sense::DRAG,
            None => egui::Sense::CLICK,
        };
        let resp = ui.interact(rect, id, sense);
        let bg = if selected {
            v.selection.bg_fill
        } else if resp.hovered() {
            v.widgets.hovered.weak_bg_fill
        } else {
            egui::Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, 3.0, bg);
        let x = rect.left() + 2.0 + INDENT * n.depth as f32;
        let color = match n.what {
            _ if selected => v.selection.stroke.color,
            What::Section(_) | What::Port(..) => weak,
            _ if !n.on || !n.on_path => weak,
            _ => v.text_color(),
        };
        // 字は行の箱でなく見える部分を行の真ん中に置き、印はその字の真ん中に合わせる（別々に置くと、画素への丸めで離れる）
        let mid = middle(ui, &egui::FontId::proportional(13.0));
        let top = (rect.center().y - mid).round_to_pixels(ui.pixels_per_point());
        let line = top + mid;
        if n.kids {
            let open = self.d.p.tree.is_open(k);
            let at = egui::Rect::from_min_size(
                egui::pos2(x, rect.top()),
                egui::vec2(ARROW, rect.height()),
            );
            let name = if open {
                trf("Collapse {}", &[&n.name])
            } else {
                trf("Open {}", &[&n.name])
            };
            let b = ui.interact(at, id.with("open"), egui::Sense::CLICK);
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
            let dir = if open { Dir::Down } else { Dir::Right };
            triangle(
                ui.painter(),
                egui::pos2(at.center().x, line),
                7.0,
                dir,
                weak,
            );
            if b.clicked() {
                todo.push(Do::Toggle(k));
            }
        }
        // 名前と、横に弱く説明。入りきらなければ端で切る（全部はホバーで）
        let text = |s: &str, size: f32, c: egui::Color32| {
            // 大きさの違う字は縦の真ん中をそろえる（既定は行の下にそろえ、小さい字が下がって見える）
            let mut f = egui::TextFormat::simple(egui::FontId::proportional(size), c);
            f.valign = egui::Align::Center;
            (s.to_string(), f)
        };
        if n.current(self.d.doc.gui_view()) {
            let at = egui::pos2(x + ARROW / 2.0, line);
            ui.painter().circle_filled(at, 3.5, color);
        }
        let mut parts = vec![text(&n.name, 13.0, color)];
        if !n.on {
            parts.push(text(&format!("  {}", tr("OFF")), 11.0, weak));
        }
        if !n.note.is_empty() {
            let c = if selected { color } else { weak };
            parts.push(text(&format!("  {}", n.note), 11.0, c));
        }
        let mut job = egui::text::LayoutJob::default();
        for (s, f) in parts {
            job.append(&s, 0.0, f);
        }
        let at = x + ARROW + 2.0;
        job.wrap = egui::text::TextWrapping::truncate_at_width(
            (rect.left() + text_width - at - 2.0).max(8.0),
        );
        let g = ui.painter().layout_job(job);
        ui.painter().galley(egui::pos2(at, top), g, color);

        let name = row_name(n);
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::TreeItem, true, selected, &name)
        });
        let (keys, touch) = ui.input(|i| (i.modifiers, i.any_touches()));
        if resp.dragged() && touch {
            // 指では送る（引いて動かすのはマウスとペンだけ）
            ui.scroll_with_delta(egui::vec2(0.0, resp.drag_delta().y));
        } else if resp.drag_started_by(egui::PointerButton::Primary) {
            egui::DragAndDrop::set_payload(ui.ctx(), TreeRow);
            todo.push(Do::Lift(k));
        }
        if resp.clicked() && keys.command {
            todo.push(Do::Mark(k));
        } else if resp.clicked() && keys.shift {
            todo.push(Do::MarkTo(k));
        } else if resp.double_clicked() {
            todo.push(Do::Open(k));
        } else if resp.clicked() || (resp.secondary_clicked() && n.act().is_some() && !marked) {
            todo.push(Do::Pick(k));
        }
        if node::has_menu(n) {
            lensbench_gui_kit::widgets::menu::context_menu(&resp, |ui| {
                if let Some(a) = self.tree_menu(ui, n, k) {
                    todo.push(a);
                    ui.close();
                }
            });
        }
        resp.on_hover_ui(|ui| {
            ui.label(&name);
            for t in node::lock_tip(n) {
                ui.weak(t);
            }
            if let Some(h) = node::hint(n) {
                ui.weak(h);
            }
        })
    }

    /// 選んだ物の「…」（プロパティの見出し）: 木の右クリックと同じ操作。木に無い・操作の無い物なら何も出さない
    pub(super) fn picked_menu(&mut self, ui: &mut Ui) {
        let tree = self.d.doc.tree();
        let Some(k) = node::picked(&tree, &self.d.p.sel) else {
            return;
        };
        let todo = lensbench_gui_kit::widgets::menu::menu_button(ui, "…", |ui| {
            let a = self.tree_menu(ui, &tree.nodes[k], k);
            if a.is_some() {
                ui.close();
            }
            a
        });
        let name = tr("More for the selected item");
        (todo.response.accessible_name(name)).on_hover_text(tr(
            "Save, replace, duplicate, remove and other actions (the right-click menu of the tree)",
        ));
        if let Some(a) = todo.inner.flatten() {
            self.tree_do(&tree, a);
        }
    }

    /// 選んでいる物に操作を当てる
    pub(super) fn on_picked(&mut self, a: NodeAct) {
        let tree = self.d.doc.tree();
        if let Some(k) = node::picked(&tree, &self.d.p.sel) {
            self.tree_do(&tree, Do::Node(a, k));
        }
    }

    /// 物 w を選ぶ（状態は替える。今の経路の外の要素は、通る光束・状態に替えて）
    pub(super) fn reveal(&mut self, w: &What) {
        let tree = self.d.doc.tree();
        let Some(k) = tree.nodes.iter().position(|n| n.what == *w) else {
            return;
        };
        let on_path = tree.nodes[k].on_path;
        self.tree_do(&tree, if on_path { Do::Pick(k) } else { Do::Open(k) });
    }

    /// 引いている行の、ポインタの下の所を決める（at は木の番号と行の中の高さ。Some(None) は行の下、None は木の外）
    fn lift_over(&mut self, at: Option<Option<(usize, f32)>>) {
        let Some(mut l) = self.d.p.tree.lift.take() else {
            return;
        };
        match at {
            Some(row) => {
                let d = &self.d.doc;
                l.over((d.truth_ref(), d.gui_view()), &self.d.p.tree, row);
            }
            None => l.leave(),
        }
        self.d.p.tree.lift = Some(l);
    }

    /// 引いてきた行を離した
    fn drop_lift(&mut self) {
        let Some(l) = self.d.p.tree.lift.take() else {
            return;
        };
        let ops = l.drop(self.d.doc.truth_ref(), self.d.doc.gui_view());
        self.put_ops(ops);
    }

    /// 木の操作を文書に当てる（できなければ理由を出して false）
    fn put_ops(&mut self, ops: Result<Vec<lensbench_project::doc_ops::DocOp>, String>) -> bool {
        let done = ops.and_then(|ops| match ops.is_empty() {
            true => Ok(false),
            false => self.apply_doc_ops(&ops).map(|()| true),
        });
        match done {
            Err(e) => self.fail(e),
            Ok(true) if !self.s.auto_build => {
                let p = self.d.doc.project();
                self.build_combo(p);
            }
            Ok(_) => {}
        }
        !self.d.status.error
    }

    /// 選び集めた要素に操作 a を当てる
    fn act_marked(&mut self, ids: &[String], a: NodeAct) {
        let (p, v) = (self.d.doc.truth_ref(), self.d.doc.gui_view());
        match node::marked_ops(p, v, ids, a) {
            Ok((ops, group)) => {
                if self.put_ops(Ok(ops)) {
                    if let Some(g) = group {
                        self.choose(Pick::Group(g));
                    }
                }
            }
            Err(e) => self.fail(e),
        }
    }

    /// 物への操作の一覧（木の右クリック・プロパティの「…」・「編集」のメニュー）。選び集めた物なら、まとめての操作
    pub(super) fn node_acts(&self, n: &Node) -> Vec<NodeItem> {
        let d = &self.d.doc;
        let ids = self.d.p.tree.marked();
        if handle(n).is_some_and(|id| ids.iter().any(|x| x == id)) {
            return node::marked_acts(d.truth_ref(), d.gui_view(), &ids);
        }
        node::acts(d.truth_ref(), &d.view(), d.gui_view().state.as_deref(), n)
    }

    /// 行の右クリックの欄
    pub(super) fn tree_menu(&self, ui: &mut Ui, n: &Node, k: usize) -> Option<Do> {
        let mut out = None;
        for it in self.node_acts(n) {
            if it.sep {
                ui.separator();
            }
            let r = match it.check {
                Some(mut on) => ui.checkbox(&mut on, it.label),
                None => ui.add_enabled(it.on, egui::Button::new(it.label)),
            };
            let r = match &*it.tip {
                "" => r,
                t if it.on => r.on_hover_text(t),
                t => r.on_disabled_hover_text(t),
            };
            if r.clicked() {
                out = Some(Do::Node(it.act, k));
            }
        }
        out
    }

    /// 木のキー: ↑↓・Home・End・PageUp・PageDown で行を動く（選べる物なら選ぶ）、← → で閉じる・開く、Enter で開く、
    /// Esc で選択を外す。Delete・Ctrl+L・R は図のキーと同じ、Ctrl+D で複製、Alt+↑↓ で前後の物と入れ替え。行を動いたら
    /// true
    fn tree_keys(&mut self, ui: &Ui, tree: &Tree, todo: &mut Vec<Do>) -> bool {
        let ev: Vec<(egui::Key, egui::Modifiers)> = ui.input(|i| {
            (i.events.iter())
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
        let mut moved = false;
        for (key, m) in ev {
            let t = &mut self.d.p.tree;
            let cur = t.cursor();
            let to = match key {
                egui::Key::L if m.command => {
                    todo.extend(cur.map(|k| Do::Node(NodeAct::Lock, k)));
                    None
                }
                egui::Key::D if m.command => {
                    todo.extend(cur.map(|k| Do::Node(NodeAct::Duplicate, k)));
                    None
                }
                egui::Key::G if m.command => {
                    let a = match m.shift {
                        true => NodeAct::Ungroup,
                        false => NodeAct::Group,
                    };
                    todo.extend(cur.map(|k| Do::Node(a, k)));
                    None
                }
                egui::Key::ArrowUp | egui::Key::ArrowDown if m.shift_only() => {
                    let by = if key == egui::Key::ArrowUp { -1 } else { 1 };
                    if let Some(from) = cur {
                        let to = t.step(by);
                        t.set_cursor(from);
                        todo.extend(to.map(Do::MarkTo));
                    }
                    moved = true;
                    None
                }
                egui::Key::ArrowUp if m.alt => {
                    todo.extend(cur.map(|k| Do::Node(NodeAct::Move(-1), k)));
                    None
                }
                egui::Key::ArrowDown if m.alt => {
                    todo.extend(cur.map(|k| Do::Node(NodeAct::Move(1), k)));
                    None
                }
                _ if !m.is_none() => None,
                egui::Key::ArrowUp => t.step(-1),
                egui::Key::ArrowDown => t.step(1),
                egui::Key::PageUp => t.step(-10),
                egui::Key::PageDown => t.step(10),
                egui::Key::Home => t.step(isize::MIN),
                egui::Key::End => t.step(isize::MAX),
                egui::Key::ArrowLeft => t.left(),
                egui::Key::ArrowRight => t.right(),
                egui::Key::Enter => {
                    todo.extend(cur.map(Do::Open));
                    None
                }
                egui::Key::F2 => {
                    todo.extend(cur.map(|k| Do::Node(NodeAct::Rename, k)));
                    None
                }
                egui::Key::R => {
                    todo.extend(cur.map(|k| Do::Node(NodeAct::Reverse, k)));
                    None
                }
                egui::Key::Delete => {
                    todo.extend(cur.map(|k| Do::Node(NodeAct::Remove, k)));
                    None
                }
                egui::Key::Escape => {
                    self.d.p.sel.clear();
                    None
                }
                _ => None,
            };
            if let Some(k) = to {
                moved = true;
                // 状態・システムの行は通るだけでは選ばない（計算し直し・選択の解除が走る。Enter で）
                if matches!(tree.nodes[k].act(), Some(Act::Pick(_) | Act::Mech(_))) {
                    todo.push(Do::Pick(k));
                }
            }
        }
        moved
    }

    /// 行への操作を当てる
    pub(super) fn tree_do(&mut self, tree: &Tree, a: Do) {
        let (Do::Pick(k)
        | Do::Open(k)
        | Do::Toggle(k)
        | Do::Mark(k)
        | Do::MarkTo(k)
        | Do::Lift(k)
        | Do::Node(_, k)) = a;
        let n = &tree.nodes[k];
        match a {
            Do::Mark(_) | Do::MarkTo(_) => {
                let t = &mut self.d.p.tree;
                let to = match a {
                    Do::Mark(_) => t.mark(k),
                    _ => t.mark_to(k),
                };
                if let Some(to) = to {
                    self.tree_pick(&tree.nodes[to]);
                }
                return;
            }
            Do::Lift(_) => {
                self.d.p.tree.lift = Lift::start(&self.d.p.tree, k);
                return;
            }
            Do::Node(act, _) => {
                let ids = self.d.p.tree.marked();
                if handle(n).is_some_and(|id| ids.iter().any(|x| x == id)) {
                    return self.act_marked(&ids, act);
                }
            }
            Do::Pick(_) => self.d.p.tree.unmark(),
            Do::Open(_) | Do::Toggle(_) => {}
        }
        self.d.p.tree.set_cursor(k);
        // 今の経路の上の番号（要素のほか・経路の外は None）
        let rows = self.d.doc.view();
        let at = match &n.what {
            What::Element(id) => rows.rows.iter().position(|r| r.id == *id),
            _ => None,
        };
        match (a, at) {
            (Do::Toggle(_), _) => {
                let open = self.d.p.tree.is_open(k);
                self.d.p.tree.set_open(k, !open);
            }
            (Do::Pick(_), _) => self.tree_pick(n),
            (Do::Open(_) | Do::Node(NodeAct::Surfaces, _), Some(at)) => {
                self.msgs.push(Msg::Combo(combo::Act::Open(at)))
            }
            (Do::Open(_), None) => match &n.what {
                What::Element(id) => self.reach_element(id),
                What::Detector(id, false) => self.reach_element(id),
                What::Beam(b) => self.apply_fig(FigAct::Beam(b.clone())),
                _ if n.kids && n.act().is_none() => {
                    let open = self.d.p.tree.is_open(k);
                    self.d.p.tree.set_open(k, !open);
                }
                _ => self.tree_pick(n),
            },
            (Do::Node(NodeAct::Rename, _), _) => {
                if let What::Element(id) | What::Group(id) = &n.what {
                    self.ask_rename(id);
                }
            }
            (Do::Node(NodeAct::Lock, _), Some(at)) => self.apply_fig(FigAct::Lock(at)),
            (Do::Node(NodeAct::Reverse, _), Some(at)) => {
                if !rows.fixed(at) {
                    if let Some(a) = crate::combo::reverse_act(self.d.doc.win(&rows), at) {
                        self.apply_fig(a);
                    }
                }
            }
            (Do::Node(NodeAct::Duplicate, _), Some(at)) => self.duplicate_elem(at, &n.name),
            (Do::Node(NodeAct::Move(dir), _), Some(at))
                if rows.can_swap(at, dir) && !rows.fixed(at) =>
            {
                self.apply_fig(FigAct::Edit(FigEdit::Swap { k: at, dir }));
            }
            (Do::Node(NodeAct::Duplicate, _), None) => self.copy_light(&n.what),
            (Do::Node(NodeAct::Move(dir), _), None) => self.move_light(&n.what, dir),
            (Do::Node(NodeAct::Group, _), _) => {
                if let Some(id) = handle(n) {
                    self.act_marked(&[id.to_string()], NodeAct::Group);
                }
            }
            (Do::Node(NodeAct::Ungroup, _), _) => {
                if let What::Group(id) = &n.what {
                    let ops = ungroup_ops(self.d.doc.truth_ref(), id);
                    self.put_ops(Ok(ops.unwrap_or_default()));
                }
            }
            // 外すのは中身だけのロックでもできる（図の Delete と同じ）
            (Do::Node(NodeAct::Remove, _), Some(at)) => self.remove_elem(at),
            (Do::Node(NodeAct::Remove, _), None) => match &n.what {
                What::Mech(m) => self.edit_mech(m, |_| false),
                What::Beam(b) => self.remove_beam(b),
                What::Source(s) => self.remove_source(s),
                What::Finish(at) => self.remove_finish(at),
                _ => {}
            },
            (Do::Node(NodeAct::Save, _), Some(at)) => {
                self.msgs.push(Msg::Combo(combo::Act::SaveToCatalog(at)))
            }
            (Do::Node(NodeAct::Swap, _), _) => {
                self.msgs.push(Msg::FocusKind(Kind::Catalog));
                // 部品の区画がもう出ていると何も変わって見えないので、次にすることを出す
                self.info(tr("Choose a part in the Parts panel and press Replace"));
            }
            (Do::Node(NodeAct::Reverse, _), None) => {
                if let What::Group(id) = &n.what {
                    self.reverse_group(n, id);
                }
                if let What::Mech(m) = &n.what {
                    self.edit_mech(m, |m| {
                        m.reversed = !m.reversed;
                        true
                    });
                }
            }
            _ => {}
        }
    }

    /// 群 id（木の行 n）を反転する（できなければ理由を出す）
    fn reverse_group(&mut self, n: &Node, id: &str) {
        let acts = self.node_acts(n);
        if let Some(i) = acts.iter().find(|i| i.act == NodeAct::Reverse && !i.on) {
            return self.fail(i.tip.to_string());
        }
        let r = self
            .with_env(|p, env| {
                lensbench_project::reverse_group_op(p, env, id).map_err(|e| e.to_string())
            })
            .and_then(|op| self.apply_doc_ops(&[op]));
        match r {
            Err(e) => self.fail(e),
            Ok(()) if !self.s.auto_build => {
                let p = self.d.doc.project();
                self.build_combo(p);
            }
            Ok(()) => {}
        }
    }

    /// 今の経路の要素 at（名前 name）の写しを後ろに足す（木・レンズデータの表から）
    pub(super) fn duplicate_elem(&mut self, at: usize, name: &str) {
        let rows = self.d.doc.view();
        match duplicate_edits(self.d.doc.truth_ref(), &rows, at) {
            Some((edits, refocus)) => {
                self.apply_cat(lensbench_gui_model::catalog::CatEdit::Fig { edits, refocus });
            }
            None => self.info(trf("{} cannot be duplicated", &[&name])),
        }
    }

    /// 今の経路の要素 at を外す（位置をロックした要素は外さず、理由を出す）
    pub(super) fn remove_elem(&mut self, at: usize) {
        let rows = self.d.doc.view();
        if rows.fixed(at) {
            return self.fail(trf("{} is locked", &[&rows.label(at)]));
        }
        self.apply_fig(FigAct::Edit(FigEdit::Remove(at)));
    }

    /// 行の物を選ぶ
    fn tree_pick(&mut self, n: &Node) {
        match n.act() {
            Some(Act::System) => {
                self.msgs.push(Msg::SystemSettings);
            }
            Some(Act::Pick(p @ (Pick::Beam(_) | Pick::Source(_) | Pick::Finish(_)))) => {
                self.msgs.push(Msg::Select(p))
            }
            Some(Act::Pick(p)) => self.choose(p),
            Some(Act::Mech(m)) => self.choose_mech(&m),
            Some(Act::State(s)) if !n.current(self.d.doc.gui_view()) => {
                self.apply_fig(FigAct::State(s));
            }
            Some(_) => {}
            None => {
                let d = &self.d.doc;
                if let Some(t) = node::off_path(d.truth_ref(), d.gui_view(), n) {
                    self.info(t);
                }
            }
        }
    }

    /// ブロック id を選ぶ: 今の経路の終わりの検出器はシステムの設定に、今の経路の外の要素は通る光束・状態に替えて
    pub(super) fn show_block(&mut self, id: &str) {
        if is_end_detector(self.d.doc.truth_ref(), self.d.doc.gui_view(), id) {
            self.msgs.push(Msg::SystemSettings);
        } else if self.d.doc.view().ids().iter().any(|i| i == id) {
            self.choose(Pick::Element(id.to_string()));
            self.msgs.push(Msg::FocusKind(Kind::Settings));
        } else {
            self.reach_element(id);
        }
    }

    /// 今の経路の外の要素・検出器を、通る光束・状態に替えて選ぶ
    fn reach_element(&mut self, id: &str) {
        let p = self.d.doc.truth_ref();
        match reach(p, self.d.doc.gui_view(), id) {
            Some(v) => match self.apply_doc_view(&[], v) {
                Ok(()) if is_end_detector(self.d.doc.truth_ref(), self.d.doc.gui_view(), id) => {
                    self.msgs.push(Msg::SystemSettings)
                }
                Ok(()) => self.choose(Pick::Element(id.to_string())),
                Err(e) => self.fail(e),
            },
            None => self.info(node::no_reach(id)),
        }
    }
}

/// 木の行を引いている印（[`egui::DragAndDrop`] に載せる。引いている物は [`TreeView::lift`]。Esc で消える）
///
/// [`TreeView::lift`]: lensbench_docedit::tree::TreeView::lift
pub(super) struct TreeRow;

/// 引いてきた行を落とす所の印: 入る段から始まる線か、行の枠。落とせない所は赤く
fn lift_mark(ui: &Ui, r: egui::Rect, indent: f32, s: &tree_move::Shown) {
    let color = match s.no {
        Some(_) => ui.visuals().error_fg_color,
        None => ui.visuals().selection.stroke.color,
    };
    let line = egui::Stroke::new(2.5_f32, color);
    let x = egui::Rangef::new(r.left() + indent, r.right());
    match s.mark {
        tree_move::Mark::Above => ui.painter().hline(x, r.top() + 1.0, line),
        tree_move::Mark::Below => ui.painter().hline(x, r.bottom() - 1.0, line),
        tree_move::Mark::Frame => {
            let kind = egui::StrokeKind::Inside;
            ui.painter().rect_stroke(r.shrink(1.0), 3.0, line, kind)
        }
    };
}

/// カタログの行を落とす所の印: 行の下の線か、行の枠
fn drop_mark(ui: &Ui, r: egui::Rect, line: bool) {
    let s = egui::Stroke::new(2.5_f32, ui.visuals().selection.stroke.color);
    if line {
        ui.painter().hline(r.x_range(), r.bottom() - 1.0, s);
    } else {
        let kind = egui::StrokeKind::Inside;
        ui.painter().rect_stroke(r.shrink(1.0), 3.0, s, kind);
    }
}

/// 行の名前（読み上げ・ホバー）
fn row_name(n: &Node) -> String {
    let name = node::name(n);
    match &n.what {
        What::State(_) | What::Beam(_) | What::Source(_) | What::Finish(_) => name,
        _ if n.note.is_empty() => name,
        _ => format!("{name} — {}", n.note),
    }
}
