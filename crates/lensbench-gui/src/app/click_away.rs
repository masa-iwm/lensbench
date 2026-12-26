//! 欄に書いている途中にほかを押したとき、欄が値を決めてから、押したことを当てる。
//! egui の欄は、押して離したフレームで、描かれて初めてフォーカスを失う。離したフレームでタブが替わるなどして欄が描かれなく
//! なると、書いた値が消える。そこで、離したことを 1 フレーム後に回し、その前に欄のフォーカスを外す

use egui::{Event, Order, RawInput, ViewportId};
use std::collections::HashMap;

/// 窓ごとの様子
#[derive(Default)]
struct Win {
    /// 前のフレームの終わりに、欄に書いている途中だった
    typing: bool,
    /// 次のフレームに回した入力
    held: Vec<Event>,
    /// 離したのを回した: このフレームで欄のフォーカスを外し、次は離したことを通す
    away: bool,
}

#[derive(Default)]
struct ClickAway(HashMap<ViewportId, Win>);

/// 次のフレームに回す入力の始まりと、それが前のフレームまでに押したものを離したところか。
/// 打った字の後に押したのも分ける（フォーカスを失う欄は、同じフレームの字を受けないことがある）
fn split_at(events: &[Event]) -> Option<(usize, bool)> {
    let (mut typed, mut down) = (false, false);
    for (k, e) in events.iter().enumerate() {
        match e {
            Event::Text(_) | Event::Ime(_) | Event::Key { pressed: true, .. } => typed = true,
            Event::PointerButton { .. } if typed => return Some((k, false)),
            Event::PointerButton { pressed: true, .. } => down = true,
            Event::PointerButton { pressed: false, .. } => return Some((k, !down)),
            _ => {}
        }
    }
    None
}

/// ほかを押して離すところなら、書いている欄のフォーカスを外す（吹き出しの中の欄でも。吹き出しは離したフレームで閉じ、欄が
/// 描かれなくなる）。欄の中を押したとき、欄より手前の候補の一覧のような物を押したとき、引きずったときは egui に任せる
fn leave_field(ctx: &egui::Context) {
    let field = ctx
        .memory(|m| m.focused())
        .and_then(|id| ctx.read_response(id));
    let at = ctx.input(|i| {
        let p = &i.pointer;
        p.press_origin().filter(|_| p.could_any_button_be_click())
    });
    let (Some(field), Some(at)) = (field, at) else {
        return;
    };
    let plain = |o: Order| matches!(o, Order::Background | Order::Middle);
    let over = (ctx.layer_id_at(at)).is_none_or(|l| plain(l.order) || l == field.layer_id);
    if over && !field.interact_rect.contains(at) {
        ctx.memory_mut(|m| m.stop_text_input());
    }
}

impl egui::Plugin for ClickAway {
    fn debug_name(&self) -> &'static str {
        "lensbench click away"
    }

    fn input_hook(&mut self, _ctx: &egui::Context, input: &mut RawInput) {
        let win = self.0.entry(input.viewport_id).or_default();
        let held = std::mem::take(&mut win.held);
        input.events.splice(0..0, held);
        let passes = std::mem::take(&mut win.away);
        if !win.typing || passes {
            return;
        }
        if let Some((k, away)) = split_at(&input.events) {
            win.held = input.events.split_off(k);
            win.away = away;
        }
    }

    fn on_begin_pass(&mut self, ui: &mut egui::Ui) {
        let win = self.0.entry(ui.ctx().viewport_id()).or_default();
        if win.away {
            leave_field(ui.ctx());
        }
    }

    fn on_end_pass(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx();
        let win = self.0.entry(ctx.viewport_id()).or_default();
        win.typing = ctx.text_edit_focused();
        if !win.held.is_empty() {
            ctx.request_repaint();
        }
    }
}

/// App の初めに一度呼ぶ（同じ型の plugin は二度目以降は足されない）
pub(super) fn install(ctx: &egui::Context) {
    ctx.add_plugin(ClickAway::default());
}
