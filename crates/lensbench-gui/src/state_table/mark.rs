//! プロパティの値の横の「状態ごとに変える」の印。押すと状態の表にその値の行を足し、行のある値はその行を見せる。
//!
//! 印を置く欄は要素・系・光源に散らばるので、描く間だけこのスレッドに置く机（[`begin`]〜[`end`]）から文書と持ち主を
//! 読む。机の無い所（カタログの下見など）では何も出さない

use std::cell::RefCell;
use std::rc::Rc;

use egui::{Rect, Sense, Ui};

use super::{Face, Id, Item, McDoc, McRead, SysQ};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;

/// プロパティを描く間の、印の読む物と押された値
struct Desk {
    mc: Rc<McDoc>,
    pinned: Vec<Item>,
    /// 欄の持ち主の要素
    elem: Option<Id>,
    /// 選んだ面（要素と要素の面の番号）
    face: Option<(Id, usize)>,
    ask: Option<Item>,
}

thread_local! {
    static DESK: RefCell<Option<Desk>> = const { RefCell::new(None) };
}

/// 印を出す欄を描き始める。`pinned` は表に足してある行
pub(crate) fn begin(mc: Rc<McDoc>, pinned: &[Item], elem: Option<Id>, face: Option<(Id, usize)>) {
    let desk = Desk {
        mc,
        pinned: pinned.to_vec(),
        elem,
        face,
        ask: None,
    };
    DESK.with_borrow_mut(|d| *d = Some(desk));
}

/// 描き終わり。押した印の値を返す
pub(crate) fn end() -> Option<Item> {
    DESK.with_borrow_mut(Option::take).and_then(|d| d.ask)
}

/// 値 it の印の読み上げの名前と、もう状態の表に行があるか。印を出さない値（机が無い・文書に無い要素・ロックした
/// 要素の面）は None
fn look(it: &Item) -> Option<(String, bool)> {
    DESK.with_borrow(|d| {
        let d = d.as_ref()?;
        let c: &dyn McRead = &*d.mc;
        if it.id().is_some_and(|id| !c.has(id)) || !super::row_addable(c, it) {
            return None;
        }
        // 状態が無ければ表に行は無い（足したのを元に戻した後）
        let states = c.states();
        let on = states.iter().any(|n| c.own(it, n)) || !states.is_empty() && d.pinned.contains(it);
        Some((it.label(c), on))
    })
}

fn ask(it: Item) {
    DESK.with_borrow_mut(|d| {
        if let Some(d) = d {
            d.ask = Some(it);
        }
    });
}

fn hint(on: bool) -> &'static str {
    if on {
        tr("This value has a row in the States table. Click to go to it")
    } else {
        tr("Change this value per state: adds it as a row of the States table (with no states yet, two are added)")
    }
}

/// 値 it の印（重ねた 2 枚の札。行のある値は塗る）
pub(crate) fn mark(ui: &mut Ui, it: Item) {
    let Some((label, on)) = look(&it) else { return };
    let size = egui::vec2(14.0, ui.spacing().interact_size.y);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let color = if on {
        theme::state(ui.visuals())
    } else if r.hovered() {
        ui.visuals().strong_text_color()
    } else {
        theme::weak_text(ui.visuals()).gamma_multiply(0.7)
    };
    let c = rect.center();
    let back = Rect::from_center_size(c + egui::vec2(1.5, -1.5), egui::vec2(7.0, 7.0));
    let front = Rect::from_center_size(c + egui::vec2(-1.5, 1.5), egui::vec2(7.0, 7.0));
    let p = ui.painter();
    let line = egui::Stroke::new(1.0_f32, color);
    p.rect_stroke(back, 1.0, line, egui::StrokeKind::Middle);
    let fill = if on { color } else { ui.visuals().panel_fill };
    p.rect(front, 1.0, fill, line, egui::StrokeKind::Middle);
    let enabled = ui.is_enabled();
    let name = trf("Change per state: {}", &[&label]);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name.as_str()));
    if r.on_hover_text(hint(on)).clicked() {
        ask(it);
    }
}

/// 欄の持ち主の要素の値の印
pub(crate) fn elem(ui: &mut Ui, make: impl FnOnce(Id) -> Item) {
    let id = DESK.with_borrow(|d| d.as_ref().and_then(|d| d.elem.clone()));
    if let Some(id) = id {
        mark(ui, make(id));
    }
}

/// 選んだ面の値 field の印
pub(crate) fn face(ui: &mut Ui, field: &str) {
    let at = DESK.with_borrow(|d| d.as_ref().and_then(|d| d.face.clone()));
    if let Some((id, surf)) = at {
        let field = field.to_string();
        let idx = None;
        mark(
            ui,
            Item::Face(Face {
                id,
                surf,
                field,
                idx,
            }),
        );
    }
}

/// 名前 name の群の移動の印
pub(crate) fn group(ui: &mut Ui, name: &str) {
    let g = DESK.with_borrow(|d| {
        let gs = d.as_ref()?.mc.groups();
        gs.iter().position(|x| x == name)
    });
    if let Some(g) = g {
        mark(ui, Item::Shift(g));
    }
}

/// 検出器 id のセンサ（カメラの型番）の印。センサの値を持たない検出器には出さない
pub(crate) fn sensor(ui: &mut Ui, id: &str) {
    let has = DESK.with_borrow(|d| {
        let ds = d.as_ref().map(|d| d.mc.detectors());
        ds.is_some_and(|ds| ds.iter().any(|x| x.0 == id))
    });
    if has {
        mark(ui, Item::Sensor(id.to_string()));
    }
}

/// 系の値の印
pub(crate) fn sys(ui: &mut Ui, q: SysQ) {
    mark(ui, Item::Sys(q));
}

/// 表のセルの右クリックの欄の項目（視野・波長の表）
pub(crate) fn menu(ui: &mut Ui, q: SysQ) {
    let it = Item::Sys(q);
    let Some((_, on)) = look(&it) else { return };
    if (ui.button(tr("Change per state")))
        .on_hover_text(hint(on))
        .clicked()
    {
        ask(it);
        ui.close();
    }
    ui.separator();
}
