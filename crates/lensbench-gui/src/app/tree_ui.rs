//! 左の構造の区画の上に出す構造の木（要素・状態・光束・光源・機構部品）。行と開閉・キーで動く今の行は
//! [`lensbench_docedit::tree`]、選んだ物は文書の選択（[`lensbench_docedit::selection`]）が持ち、ここは見える行を描いて
//! 押した行の操作を当てるだけ

use super::*;
use crate::combo::FigAct;
use lensbench_docedit::fig_edit::{duplicate_edits, FigEdit};
use lensbench_docedit::selection::{Pick, Place};
use lensbench_docedit::tree::{reach, Act, Node, Tree, What};

/// 右上の「＋」に空ける幅
const ADD: f32 = 40.0;
/// 行の高さ
const ROW: f32 = 20.0;
/// 1 段の字下げと、開閉の印の幅
const INDENT: f32 = 12.0;
const ARROW: f32 = 16.0;

/// 物への操作（木の右クリック・プロパティの「…」・「編集」のメニュー・木のキー）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NodeAct {
    /// 面をレンズデータの表に出す
    Surfaces,
    Lock,
    Reverse,
    /// 同じ並びの前（-1）・後（1）の要素と入れ替える
    Move(i32),
    /// ユーザーカタログに保存する
    Save,
    /// カタログの品と差し替える（部品のパネルを出す）
    Swap,
    /// 写しを後ろに足す
    Duplicate,
    Remove,
}

/// 物への操作の一覧の 1 行
pub(super) struct NodeItem {
    pub(super) act: NodeAct,
    pub(super) label: &'static str,
    /// 説明（無ければ空）
    pub(super) tip: &'static str,
    pub(super) on: bool,
    /// 印（ロック）
    pub(super) check: Option<bool>,
    /// 前に区切り
    pub(super) sep: bool,
}

impl NodeItem {
    fn new(act: NodeAct, label: &'static str, on: bool) -> NodeItem {
        NodeItem {
            act,
            label,
            tip: "",
            on,
            check: None,
            sep: false,
        }
    }

    fn tip(self, tip: &'static str) -> NodeItem {
        NodeItem { tip, ..self }
    }

    fn sep(self) -> NodeItem {
        NodeItem { sep: true, ..self }
    }
}

/// 並びの要素に今できる操作
struct ElementCan {
    locked: bool,
    reverse: bool,
    earlier: bool,
    later: bool,
    swap: bool,
    duplicate: bool,
    remove: bool,
}

fn swap_item(on: bool) -> NodeItem {
    let name = tr("Replace from the catalog…");
    NodeItem::new(NodeAct::Swap, name, on).tip(tr(
        "Shows the Parts panel: choose a part there and press Replace",
    ))
}

/// 要素への操作の一覧（要素を選んでいなければ全部押せない）
fn element_acts(can: Option<ElementCan>) -> Vec<NodeItem> {
    let on = |f: fn(&ElementCan) -> bool| can.as_ref().is_some_and(f);
    let mut lock = NodeItem::new(NodeAct::Lock, tr("Lock"), can.is_some()).sep();
    lock.check = can.as_ref().map(|c| c.locked);
    vec![
        NodeItem::new(
            NodeAct::Surfaces,
            tr("Show the surfaces in the lens data"),
            can.is_some(),
        ),
        lock,
        NodeItem::new(NodeAct::Reverse, tr("Reverse"), on(|c| c.reverse)),
        NodeItem::new(NodeAct::Move(-1), tr("Earlier"), on(|c| c.earlier)),
        NodeItem::new(NodeAct::Move(1), tr("Later"), on(|c| c.later)),
        NodeItem::new(NodeAct::Save, tr("Save to catalog…"), can.is_some())
            .tip(tr(
                "Save this element (or a range) as an item of a user catalog",
            ))
            .sep(),
        swap_item(on(|c| c.swap)),
        NodeItem::new(NodeAct::Duplicate, tr("Duplicate"), on(|c| c.duplicate)),
        NodeItem::new(NodeAct::Remove, tr("Remove"), on(|c| c.remove)),
    ]
}

/// 行への操作
#[derive(Clone, Copy)]
enum Do {
    /// 選ぶ（クリック・矢印）
    Pick(usize),
    /// 開く（ダブルクリック・Enter）: 要素は面を表で、光束は計算に使う、経路の外の要素は通る光束・状態に替える
    Open(usize),
    /// 開閉
    Toggle(usize),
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
            .accessible_name(tr("Structure tree"));
        let mut todo = Vec::new();
        let mut show = moved;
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
            if ui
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
                            let line = part.0.kind != catalog::RowKind::Mech && at != Place::End;
                            drop_mark(ui, row(i), line);
                        }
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
            let row = row.filter(|&k| has_menu(&tree.nodes[k]));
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
        let (weak, selected) = (theme::weak_text(v), n.selected(&self.d.p.sel));
        let id = ui.scope_id().with(("structure-row", k));
        // 行はキーのフォーカスを取らない（木が 1 つのフォーカスを持ち、矢印で行を動く）
        let resp = ui.interact(rect, id, egui::Sense::CLICK);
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
            ui.painter().text(
                at.center(),
                egui::Align2::CENTER_CENTER,
                if open { "⏷" } else { "⏵" },
                egui::FontId::proportional(11.0),
                weak,
            );
            if b.clicked() {
                todo.push(Do::Toggle(k));
            }
        }
        // 名前と、横に弱く説明。入りきらなければ端で切る（全部はホバーで）
        let text = |s: &str, size: f32, c: egui::Color32| {
            (
                s.to_string(),
                egui::TextFormat::simple(egui::FontId::proportional(size), c),
            )
        };
        if n.current(self.d.doc.gui_view()) {
            let at = egui::pos2(x + ARROW / 2.0, rect.center().y);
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
        let y = rect.center().y - g.size().y / 2.0;
        ui.painter().galley(egui::pos2(at, y), g, color);

        let name = row_name(n);
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::TreeItem, true, selected, &name)
        });
        if resp.double_clicked() {
            todo.push(Do::Open(k));
        } else if resp.clicked() || (resp.secondary_clicked() && n.act().is_some()) {
            todo.push(Do::Pick(k));
        }
        if has_menu(n) {
            lensbench_gui_kit::widgets::menu::context_menu(&resp, |ui| {
                if let Some(a) = self.tree_menu(ui, n, k) {
                    todo.push(a);
                    ui.close();
                }
            });
        }
        resp.on_hover_ui(|ui| {
            ui.label(&name);
            if n.locked {
                ui.weak(trf("{} is locked", &[&n.name]));
            }
            if let Some(h) = hint(n) {
                ui.weak(h);
            }
        })
    }

    /// 木で選んでいる、操作のある物
    fn picked_node(&self, tree: &Tree) -> Option<usize> {
        let sel = &self.d.p.sel;
        (tree.nodes.iter()).position(|n| has_menu(n) && n.selected(sel))
    }

    /// 選んだ物の「…」（プロパティの見出し）: 木の右クリックと同じ操作。木に無い・操作の無い物なら何も出さない
    pub(super) fn picked_menu(&mut self, ui: &mut Ui) {
        let tree = self.d.doc.tree();
        let Some(k) = self.picked_node(&tree) else {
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

    /// 選んでいる物への操作（「編集」のメニュー・パレット）。選んでいなければ要素の操作を押せない形で
    pub(super) fn picked_acts(&self) -> Vec<NodeItem> {
        let tree = self.d.doc.tree();
        match self.picked_node(&tree) {
            Some(k) => self.node_acts(&tree.nodes[k]),
            None => element_acts(None),
        }
    }

    /// 選んでいる物に操作を当てる
    pub(super) fn on_picked(&mut self, a: NodeAct) {
        let tree = self.d.doc.tree();
        if let Some(k) = self.picked_node(&tree) {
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

    /// 物への操作の一覧（木の右クリック・プロパティの「…」・「編集」のメニュー）
    fn node_acts(&self, n: &Node) -> Vec<NodeItem> {
        match &n.what {
            What::Element(id) => {
                let rows = self.d.doc.view();
                let Some(at) = rows.rows.iter().position(|r| r.id == *id) else {
                    return Vec::new();
                };
                let locked = rows.locked(at);
                element_acts(Some(ElementCan {
                    locked,
                    reverse: !locked && crate::combo::can_reverse(self.d.doc.win(&rows), at),
                    earlier: rows.can_swap(at, -1),
                    later: rows.can_swap(at, 1),
                    swap: rows.lens_like(at),
                    duplicate: duplicate_edits(self.d.doc.truth_ref(), &rows, at).is_some(),
                    remove: !rows.fixed(at),
                }))
            }
            What::Mech(_) => vec![
                NodeItem::new(NodeAct::Reverse, tr("Reverse"), true),
                swap_item(true),
                NodeItem::new(NodeAct::Remove, tr("Remove"), true),
            ],
            What::Beam(_) | What::Source(_) | What::Finish(_) => {
                vec![NodeItem::new(NodeAct::Remove, tr("Remove"), true)]
            }
            _ => Vec::new(),
        }
    }

    /// 行の右クリックの欄
    fn tree_menu(&self, ui: &mut Ui, n: &Node, k: usize) -> Option<Do> {
        let mut out = None;
        for it in self.node_acts(n) {
            if it.sep {
                ui.separator();
            }
            let r = match it.check {
                Some(mut on) => ui.checkbox(&mut on, it.label),
                None => ui.add_enabled(it.on, egui::Button::new(it.label)),
            };
            let r = match it.tip {
                "" => r,
                t => r.on_hover_text(t),
            };
            if r.clicked() {
                out = Some(Do::Node(it.act, k));
            }
        }
        out
    }

    /// 木のキー: ↑↓・Home・End・PageUp・PageDown で行を動く（選べる物なら選ぶ）、← → で閉じる・開く、Enter で開く、
    /// Esc で選択を外す。Delete・Ctrl+L・R は図のキーと同じ、Ctrl+D で複製、Alt+↑↓ で前後の要素と入れ替え。行を動いたら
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
    fn tree_do(&mut self, tree: &Tree, a: Do) {
        let (Do::Pick(k) | Do::Open(k) | Do::Toggle(k) | Do::Node(_, k)) = a;
        let n = &tree.nodes[k];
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
                What::Beam(b) => self.apply_fig(FigAct::Beam(b.clone())),
                _ if n.kids && n.act().is_none() => {
                    let open = self.d.p.tree.is_open(k);
                    self.d.p.tree.set_open(k, !open);
                }
                _ => self.tree_pick(n),
            },
            (Do::Node(NodeAct::Lock, _), Some(at)) => self.apply_fig(FigAct::Lock(at)),
            (Do::Node(NodeAct::Reverse, _), Some(at)) => {
                if !rows.locked(at) && crate::combo::can_reverse(self.d.doc.win(&rows), at) {
                    self.apply_fig(FigAct::Edit(FigEdit::Reverse(at)));
                }
            }
            (Do::Node(NodeAct::Duplicate, _), Some(at)) => self.duplicate_elem(at, &n.name),
            (Do::Node(NodeAct::Move(dir), _), Some(at)) if rows.can_swap(at, dir) => {
                self.apply_fig(FigAct::Edit(FigEdit::Swap { k: at, dir }));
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
            (Do::Node(NodeAct::Swap, _), _) => self.msgs.push(Msg::FocusKind(Kind::Catalog)),
            (Do::Node(NodeAct::Reverse, _), None) => {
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

    /// 今の経路の要素 at（名前 name）の写しを後ろに足す（木・レンズデータの表から）
    pub(super) fn duplicate_elem(&mut self, at: usize, name: &str) {
        let rows = self.d.doc.view();
        match duplicate_edits(self.d.doc.truth_ref(), &rows, at) {
            Some((edits, refocus)) => {
                self.apply_cat(crate::combo_doc::CatEdit::Fig { edits, refocus });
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
            _ => {}
        }
    }

    /// ブロック id を選ぶ: システムの検出器はシステムの設定に、今の経路の外の要素は通る光束・状態に替えて
    pub(super) fn show_block(&mut self, id: &str) {
        let main = |b: &lensbench_project::Block| matches!(b, lensbench_project::Block::Detector(d) if d.id == id);
        if self.d.doc.truth_ref().blocks.last().is_some_and(main) {
            self.msgs.push(Msg::SystemSettings);
        } else if self.d.doc.view().ids().iter().any(|i| i == id) {
            self.choose(Pick::Element(id.to_string()));
            self.msgs.push(Msg::FocusKind(Kind::Settings));
        } else {
            self.reach_element(id);
        }
    }

    /// 今の経路の外の要素を、通る光束・状態に替えて選ぶ
    fn reach_element(&mut self, id: &str) {
        let p = self.d.doc.truth_ref();
        match reach(p, self.d.doc.gui_view(), id) {
            Some(v) => match self.apply_doc_view(&[], v) {
                Ok(()) => self.choose(Pick::Element(id.to_string())),
                Err(e) => self.fail(e),
            },
            None => self.info(trf(
                "No beam or state passes {}: change the BS path to select it",
                &[&id],
            )),
        }
    }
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

/// 右クリック・Shift+F10 の欄のある行
fn has_menu(n: &Node) -> bool {
    match n.what {
        What::Element(_) | What::Mech(_) => n.on_path,
        What::Beam(_) | What::Source(_) | What::Finish(_) => true,
        _ => false,
    }
}

/// 行の名前（読み上げ・ホバー）
fn row_name(n: &Node) -> String {
    match &n.what {
        What::State(_) => trf("State {}", &[&n.name]),
        What::Beam(b) => trf("Beam {}", &[b]),
        What::Source(s) => trf("Light source {}", &[s]),
        What::Finish(at) => trf("Finish on {}", &[&at.label()]),
        _ if n.note.is_empty() => n.name.clone(),
        _ => format!("{} — {}", n.name, n.note),
    }
}

/// ホバーの案内
fn hint(n: &Node) -> Option<&'static str> {
    Some(match &n.what {
        What::Element(_) if !n.on_path => {
            tr("Not on the current path. Double-click to choose a beam or state that passes it")
        }
        What::Element(_) => tr("Double-click to show its surfaces in the lens data"),
        What::State(_) => tr("Click to compute this state"),
        What::Beam(_) => tr("Double-click to compute this beam"),
        _ => return None,
    })
}
