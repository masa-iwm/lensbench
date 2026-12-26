//! OS の別の窓のキー: 入力もフォーカスも窓ごとに分かれるので、本体と同じキーを窓の中で取る。パレットはその窓の中に
//! 出し、結果が本体に出る操作は本体を前に出し、Ctrl+W は文書でなく窓を閉じる。窓を描く側（eframe に当たる）をここで持ち、窓だけに入力を送る

use super::*;
use crate::app::windows::WinKey;
use crate::combo::FigAct;
use crate::layout::Area;
use egui::{ViewportCommand, ViewportId};
use lensbench_docedit::fig_edit::FigEdit;
use std::cell::RefCell;
use std::rc::Rc;

const P5: &str = "examples/projects/P5_triplet_blocks.json";
const P17: &str = "examples/projects/P17_zoom_three_groups.json";
const SHIFT: Modifiers = Modifiers::SHIFT;
const CTRL: Modifiers = Modifiers::COMMAND;

/// 窓を描く側の様子
#[derive(Default)]
struct Host {
    /// 次に描く窓のフレームに入れる入力
    send: Vec<egui::Event>,
    /// 描いた窓と、名前のある部品の位置
    nodes: Vec<(String, egui::Rect)>,
    /// 前に出すよう頼まれた窓
    raised: Vec<ViewportId>,
    /// 窓の題
    title: String,
    drawn: usize,
    /// 本体の窓が前に出ている
    main_front: bool,
}

/// 窓が 1 つだけ出ている間の入力の送り口
pub(super) struct Win(Rc<RefCell<Host>>);

fn raised(out: &egui::FullOutput) -> Vec<ViewportId> {
    (out.viewport_output.iter())
        .filter(|(_, v)| v.commands.contains(&ViewportCommand::Focus))
        .map(|(id, _)| *id)
        .collect()
}

impl Win {
    /// 別の窓を OS の窓として描き始める
    pub(super) fn host(d: &mut Drive) -> Win {
        let host = Rc::new(RefCell::new(Host::default()));
        let s = host.clone();
        egui::Context::set_immediate_viewport_renderer(move |ctx, mut v| {
            let mut raw = egui::RawInput {
                viewport_id: v.ids.this,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 800.0),
                )),
                events: std::mem::take(&mut s.borrow_mut().send),
                ..Default::default()
            };
            raw.viewports.insert(v.ids.this, Default::default());
            let main = egui::ViewportInfo {
                focused: Some(s.borrow().main_front),
                ..Default::default()
            };
            raw.viewports.insert(ViewportId::ROOT, main);
            let out = ctx.run_ui(raw, |ui| (v.viewport_ui_cb)(ui));
            let mut s = s.borrow_mut();
            s.raised.extend(raised(&out));
            s.drawn += 1;
            s.title = v.builder.title.take().unwrap_or_default();
            if let Some(t) = out.platform_output.accesskit_update {
                s.nodes = (t.nodes.iter())
                    .filter_map(|(_, n)| {
                        let b = n.bounds()?;
                        let r = egui::Rect::from_min_max(
                            egui::pos2(b.x0 as f32, b.y0 as f32),
                            egui::pos2(b.x1 as f32, b.y1 as f32),
                        );
                        Some((n.label()?.to_string(), r))
                    })
                    .collect();
            }
        });
        d.h.ctx.set_embed_viewports(false);
        d.settle();
        assert!(host.borrow().drawn > 0, "the window was not drawn");
        Win(host)
    }

    /// 窓にキーを 1 つ送って落ち着くまで回す。前に出すよう頼まれた窓と、計算を頼んだかを返す
    pub(super) fn key(
        &self,
        d: &mut Drive,
        modifiers: Modifiers,
        key: Key,
    ) -> (Vec<ViewportId>, bool) {
        self.0.borrow_mut().raised.clear();
        self.0.borrow_mut().send.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
        let (mut front, mut busy) = (Vec::new(), false);
        for _ in 0..5 {
            d.h.step();
            front.extend(raised(d.h.output()));
            busy |= d.app().c.busy();
        }
        d.settle();
        assert!(self.0.borrow().send.is_empty(), "the window was not drawn");
        front.append(&mut self.0.borrow_mut().raised);
        (front, busy)
    }

    /// 本体の窓が前に出た・後ろに回った
    pub(super) fn main_in_front(&self, on: bool) {
        self.0.borrow_mut().main_front = on;
    }

    /// 窓に字を打つ（決めない）
    pub(super) fn text(&self, d: &mut Drive, text: &str) {
        self.0
            .borrow_mut()
            .send
            .push(egui::Event::Text(text.into()));
        d.h.run_steps(3);
    }

    /// 窓の中の部品を押す
    pub(super) fn press(&self, d: &mut Drive, label: &str) {
        self.click(d, label, |_| {});
    }

    /// [`Win::press`] と同じ。1 コマごとに `each` を呼ぶ
    fn click(&self, d: &mut Drive, label: &str, each: impl FnMut(&mut Drive)) {
        let at = (self.0.borrow().nodes.iter())
            .find(|n| n.0 == label)
            .unwrap_or_else(|| panic!("no {label} in the window: {:?}", self.0.borrow().nodes))
            .1
            .center();
        self.click_at(d, at, each);
    }

    /// 窓の中の `at` を押す。1 コマごとに `each` を呼ぶ
    fn click_at(&self, d: &mut Drive, at: egui::Pos2, mut each: impl FnMut(&mut Drive)) {
        self.0.borrow_mut().send.push(egui::Event::PointerMoved(at));
        d.h.step();
        for pressed in [true, false] {
            self.0.borrow_mut().send.push(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            d.h.step();
            each(d);
        }
        for _ in 0..4 {
            d.h.step();
            each(d);
        }
        d.settle();
    }
}

fn away(d: &Drive, a: Area) -> bool {
    d.app().c.s.frame.is_away(a)
}

fn state(d: &Drive) -> Option<String> {
    d.app().c.d.doc.gui_view().state.clone()
}

fn remove_first(d: &mut Drive) {
    d.h.state_mut()
        .c
        .apply_fig(FigAct::Edit(FigEdit::Remove(0)));
    d.settle();
}

/// 区画の窓: 元に戻す・保存・計算・状態はそのまま当たり、窓は前に出したまま
#[test]
fn flow_os_window_keys_act_on_the_document() {
    let dir = std::env::temp_dir().join(format!("lb-os-window-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("p17.json");
    std::fs::copy(root().join(P17), &file).unwrap();
    let mut args = open(P17);
    args.open = Some(file.clone());
    let mut d = Drive::new("os window keys", args);
    d.press("Open Tree in a separate window");
    let w = Win::host(&mut d);
    let ids = d.app().c.d.doc.view().ids();

    remove_first(&mut d);
    let removed = d.app().c.d.doc.view().ids();
    assert_ne!(removed, ids);
    w.key(&mut d, CTRL, Key::Z);
    assert_eq!(d.app().c.d.doc.view().ids(), ids, "Ctrl+Z");
    w.key(&mut d, CTRL, Key::Y);
    assert_eq!(d.app().c.d.doc.view().ids(), removed, "Ctrl+Y");

    let before = std::fs::read(&file).unwrap();
    assert!(d.app().c.dirty());
    let (front, _) = w.key(&mut d, CTRL, Key::S);
    assert!(!d.app().c.dirty(), "Ctrl+S did not save");
    assert_ne!(std::fs::read(&file).unwrap(), before);
    assert_eq!(front, [], "saving moved a window to the front");

    d.settle_rest();
    let (_, busy) = w.key(&mut d, Modifiers::NONE, Key::F5);
    assert!(busy, "F5 did not compute");

    assert_eq!(state(&d), None);
    w.key(&mut d, CTRL, Key::A);
    assert_eq!(state(&d).as_deref(), Some("mid"), "Ctrl+A");
    w.key(&mut d, CTRL | SHIFT, Key::A);
    assert_ne!(state(&d).as_deref(), Some("mid"), "Ctrl+Shift+A");
    assert!(away(&d, Area::Structure));
    let _ = std::fs::remove_dir_all(&dir);
}

/// パレットは押した窓の中に出て、本体を前に出さない。結果が本体に出るキー（キーの一覧・次のパネル・新しいタブ）は、
/// 本体を前に出す。Ctrl+W は窓だけを閉じる
#[test]
fn flow_os_window_keys_bring_the_main_window() {
    let mut d = Drive::quiet("os window front", open(P5));
    d.press("Open Tree in a separate window");
    let w = Win::host(&mut d);
    let main = [ViewportId::ROOT];
    let inside = Some(WinKey::Area(Area::Structure));
    let (front, _) = w.key(&mut d, CTRL, Key::K);
    assert!(d.app().palette.open, "Ctrl+K");
    assert_eq!((front, d.app().wins.palette), (vec![], inside));
    let (front, _) = w.key(&mut d, Modifiers::NONE, Key::Escape);
    assert!(!d.app().palette.open);
    assert_eq!(front, []);
    // ポインタでも閉じる: ✖、窓の中の外側、本体
    for k in 0..3 {
        w.key(&mut d, CTRL, Key::K);
        assert!(d.app().palette.open);
        match k {
            0 => w.press(&mut d, "Close"),
            1 => w.click_at(&mut d, egui::pos2(20.0, 780.0), |_| {}),
            _ => {
                // 本体の右下の隅（どの幅でも部品が無い所。上の帯は幅によって検索の欄などが来る）
                let size = start_size();
                d.click_at(egui::pos2(size.x - 8.0, size.y - 8.0))
            }
        }
        d.settle();
        assert!(!d.app().palette.open, "click {k}");
    }
    // 窓の文書に当たるだけの操作は窓のまま、結果が本体に出る操作は本体が前に出る
    for (typed, brings) in [("Reload", false), ("Areas: Results", true)] {
        w.key(&mut d, CTRL, Key::K);
        let text = egui::Event::Text(typed.into());
        w.0.borrow_mut().send.push(text);
        d.h.run_steps(2);
        let (front, _) = w.key(&mut d, Modifiers::NONE, Key::Enter);
        assert!(!d.app().palette.open, "{typed} ran");
        assert_eq!(front.contains(&ViewportId::ROOT), brings, "{typed}");
    }
    for again in [false, true] {
        let (front, _) = w.key(&mut d, Modifiers::NONE, Key::F1);
        assert!(d.app().c.help_open, "F1 (again: {again})");
        assert_eq!(front, main);
    }

    // 次のパネルは窓の区画から数える。本体の区画へ移れば本体、別の窓の区画へ戻ればその窓が前に出る
    d.h.state_mut().areas_ui.last = Some(Area::Results);
    let (front, _) = w.key(&mut d, CTRL, Key::Tab);
    let next = d.app().areas_ui.last;
    assert!(next.is_some_and(|a| a != Area::Structure && a != Area::Results));
    assert_eq!(front, main);
    d.h.key_press_modifiers(CTRL | SHIFT, Key::Tab);
    d.settle();
    assert_eq!(d.app().areas_ui.last, Some(Area::Structure));

    // すべて閉じる: 窓は閉じず、本体を前に出してそこで聞く（ヘルプは、低い画面では表にかぶる）
    d.h.state_mut().c.help_open = false;
    d.add_state();
    let (front, _) = w.key(&mut d, CTRL | SHIFT, Key::W);
    assert!(away(&d, Area::Structure), "Ctrl+Shift+W closed the window");
    assert_eq!(front, main);
    d.press("Cancel");
    assert_eq!(d.app().c.doc_count(), 1);

    // 窓を閉じるだけで、文書は閉じない
    let id = d.app().c.d.id;
    w.key(&mut d, CTRL, Key::W);
    assert!(!away(&d, Area::Structure), "Ctrl+W left the window open");
    assert_eq!((d.app().c.d.id, d.app().c.doc_count()), (id, 1));
    assert!(!d.app().c.d.doc.view().is_empty());
}

/// 面の表の窓: 表を使っている間の Ctrl+A は表の行の選択で、状態は変えない
#[test]
fn flow_os_window_table_takes_select_all() {
    let mut d = Drive::quiet("os window table", open(P17));
    d.press("Open Tables in a separate window");
    d.press("All tables");
    let w = Win::host(&mut d);
    w.press(&mut d, "Surface 1 Thickness");
    let first = d.app().c.d.p.ld.cur;
    assert!(first.is_some());
    w.key(&mut d, CTRL, Key::A);
    assert_eq!(state(&d), None, "Ctrl+A in the table changed the state");
    assert_ne!(d.app().c.d.p.ld.cur, first, "Ctrl+A selected no rows");
}

/// パネル 1 枚の窓: キーはその窓の文書に当たる。裏の文書の窓から本体に出る操作を頼むと、その文書のタブになる
#[test]
fn flow_os_window_of_a_background_document() {
    let mut d = Drive::quiet("os window panel", open(P5));
    let first = d.app().c.d.id;
    let pane = (d.app().c.d.lay.areas.tabs())
        .find(|p| matches!(p.kind, Kind::LensData))
        .map(|p| p.id)
        .unwrap();
    d.h.state_mut().c.msgs.push(Msg::ToWindow(pane, None));
    d.settle();
    let w = Win::host(&mut d);
    let ids = d.app().c.d.doc.view().ids();
    remove_first(&mut d);

    let (front, _) = w.key(&mut d, CTRL, Key::T);
    let second = d.app().c.d.id;
    assert_ne!(second, first, "Ctrl+T");
    assert_eq!(front, [ViewportId::ROOT]);

    w.key(&mut d, CTRL, Key::Z);
    assert_eq!(d.app().c.d.id, second, "Ctrl+Z switched the tab");
    let back = d.app().c.doc_by_id(first).unwrap().doc.view().ids();
    assert_eq!(back, ids, "Ctrl+Z in the window of the other document");

    // どの文書の窓かは題で分かる
    let name = d.app().c.doc_label(first).unwrap().0;
    let title = format!("Lens Data — {name} — lensbench");
    assert_eq!(w.0.borrow().title, title);

    let (front, _) = w.key(&mut d, CTRL, Key::K);
    assert!(d.app().palette.open);
    assert_eq!(front, []);
    assert_eq!(d.app().c.d.id, second, "the palette switched the tab");

    w.key(&mut d, CTRL, Key::W);
    assert!(!d.app().palette.open, "the palette stayed without a window");
    let lay = &d.app().c.doc_by_id(first).unwrap().lay;
    assert!(lay.wins.is_empty());
    assert!(lay.areas.tabs().any(|p| p.id == pane));
    assert_eq!(d.app().c.doc_count(), 2);
}

/// 別の窓から、光束が使っている光源を消す（ツリーの Delete、プロパティの「…」）: 確かめは本体に出るので、本体を前に出す
#[test]
fn flow_os_window_asks_in_front() {
    for area in ["Tree", "Properties"] {
        let mut d = Drive::quiet("os window ask", open(P5));
        let mut p = d.app().c.d.doc.truth_ref().clone();
        p.sources = vec![lensbench_docedit::beam_doc::new_source(&[])];
        p.beams = lensbench_gui_model::beams::added(&p).1;
        p.beams[0].source = Some(p.sources[0].id.clone());
        let ops = lensbench_project::doc_ops::diff(d.app().c.d.doc.truth_ref(), &p);
        d.h.state_mut().c.apply_fig(FigAct::Doc(ops));
        d.settle_rest();
        let source = lensbench_docedit::selection::Pick::Source(p.sources[0].id.clone());
        d.h.state_mut().c.msgs.push(Msg::Pick(source));
        d.settle();
        d.press(&format!("Open {area} in a separate window"));
        let w = Win::host(&mut d);
        w.0.borrow_mut().raised.clear();
        let front = if area == "Tree" {
            w.press(&mut d, &format!("Light source {}", p.sources[0].id));
            w.key(&mut d, Modifiers::NONE, Key::Delete).0
        } else {
            w.press(&mut d, "More for the selected item");
            let mut front = Vec::new();
            w.click(&mut d, "Remove", |d| front.extend(raised(d.h.output())));
            front
        };
        assert!(front.contains(&ViewportId::ROOT), "{area}: {front:?}");
        assert_eq!(d.app().c.d.doc.truth_ref().sources.len(), 1);
        d.press("yes");
        d.settle_rest();
        assert!(d.app().c.d.doc.truth_ref().sources.is_empty(), "{area}");
    }
}
