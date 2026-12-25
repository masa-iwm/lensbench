//! 操作の履歴: 上の帯の元に戻す・やり直すのボタンと、その横の引き出し（編集メニューの「履歴」も同じ一覧）。元に戻す・
//! やり直す段を 1 本の時間の並びで見せ、行のクリックでその段まで一度に戻す・進める

use super::super::*;
use super::Step;
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::menu;

/// 元に戻す・やり直す・履歴のボタンの並びの幅
pub(in crate::app) const UNDO_W: f32 = 96.0;

impl App {
    /// 元に戻す・やり直すと、履歴の引き出しのボタン。押すと何を戻すかをホバーで
    pub(in crate::app) fn undo_buttons(&mut self, ui: &mut Ui, h: f32, cmd: &mut Option<Msg>) {
        let step = |c: &Core, ui: &mut Ui, back: bool, cmd: &mut Option<Msg>| {
            let next = c.undo_list(back).into_iter().next();
            let tip = match (&next, back) {
                (Some(n), true) => trf("Undo ({}): {}", &[&"Ctrl+Z", &n.tip()]),
                (Some(n), false) => trf("Redo ({}): {}", &[&"Ctrl+Y", &n.tip()]),
                (None, true) => tr("Nothing to undo").to_string(),
                (None, false) => tr("Nothing to redo").to_string(),
            };
            if arrow_button(ui, back, c.can_undo(back), h)
                .on_hover_text(&tip)
                .on_disabled_hover_text(&tip)
                .clicked()
            {
                *cmd = Some(Msg::Undo(back, 1));
            }
        };
        let list = |a: &mut App, ui: &mut Ui| {
            let b = ui
                .add(egui::Button::new(RichText::new("▼").small()).min_size(egui::vec2(18.0, h)))
                .on_hover_text(tr("History: go back or forward several steps at once"))
                .accessible_name(tr("History"));
            if b.clicked() {
                a.history_open = !a.history_open;
            }
            a.history_at = Some(b.rect);
        };
        // 右から並べる帯でも、元に戻す・やり直す・履歴の順に見えるように
        if ui.layout().prefer_right_to_left() {
            list(self, ui);
            step(&self.c, ui, false, cmd);
            step(&self.c, ui, true, cmd);
        } else {
            step(&self.c, ui, true, cmd);
            step(&self.c, ui, false, cmd);
            list(self, ui);
        }
    }

    /// 履歴の引き出し。ボタンの下（ボタンを出せない狭い帯では帯の右下）に開き、外を押すか Esc まで開いたまま
    pub(in crate::app) fn history_drawer(&mut self, ui: &Ui, cmd: &mut Option<Msg>) {
        if !self.history_open {
            return;
        }
        widgets::outside::watch_menu(ui.ctx());
        let bar = ui.min_rect();
        let at = self
            .history_at
            .unwrap_or_else(|| egui::Rect::from_min_max(bar.right_top(), bar.right_bottom()));
        let list = &self.c;
        egui::Popup::new(
            egui::Id::unique("history-drawer"),
            ui.ctx().clone(),
            at,
            ui.layer_id(),
        )
        .kind(egui::PopupKind::Menu)
        .layout(egui::Layout::top_down_justified(egui::Align::Min))
        .open_bool(&mut self.history_open)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            // 狭い窓では窓の幅に収める（右が切れて段の時刻が見えなくなる）
            let room = (ui.ctx().content_rect().width() - 16.0).max(120.0);
            ui.set_max_width(460.0_f32.min(room));
            ui.set_min_width(300.0_f32.min(room));
            // 段が多くても「▼」に重ねない（重なると、閉じるつもりの押し直しが段の行に当たる）
            menu::dropdown(ui, |ui| {
                if let Some(m) = list.history_list(ui) {
                    *cmd = Some(m);
                }
            });
        });
    }
}

impl Core {
    /// 段の一覧。押した段まで戻す・進める操作を返す
    pub(in crate::app) fn history_list(&self, ui: &mut Ui) -> Option<Msg> {
        let weak = theme::weak_text(ui.visuals());
        let undo = self.undo_list(true);
        let redo = self.undo_list(false);
        let mut out = None;
        if undo.is_empty() && redo.is_empty() {
            ui.label(RichText::new(tr("No steps yet")).color(weak));
            return None;
        }
        // やり直す段（先のものほど上）。行を押すとその段まで進める
        for (i, l) in redo.iter().enumerate().rev() {
            if let Some(n) = step_row(ui, l, i, false, weak) {
                out = Some(Msg::Undo(false, n));
            }
        }
        ui.label(RichText::new(tr("▶ Now")).strong()).on_hover_text(tr(
            "Click a step to go back (or forward) to just before it. Newest at the top; redo steps above Now",
        ));
        // 元に戻す段（新しい順）。行を押すとその段を戻す（その段の前へ）
        for (i, l) in undo.iter().enumerate() {
            if let Some(n) = step_row(ui, l, i, true, weak) {
                out = Some(Msg::Undo(true, n));
            }
        }
        out
    }
}

/// 元に戻す（左へ曲がる矢印）・やり直す（右へ）のボタン。同梱のフォントに矢印の字が無いので線で描く
fn arrow_button(ui: &mut Ui, back: bool, on: bool, h: f32) -> egui::Response {
    let name = if back { tr("Undo") } else { tr("Redo") };
    let b = ui
        .add_enabled(
            on,
            egui::Button::new("").min_size(egui::vec2(28.0, h.max(20.0))),
        )
        .accessible_name(name);
    let color = if on {
        ui.style().interact(&b).fg_stroke.color
    } else {
        ui.visuals().weak_text_color().gamma_multiply(0.6)
    };
    let line = egui::Stroke::new(1.6_f32, color);
    // 左向きで書き、やり直すは左右を返す
    let c = b.rect.center();
    let at = |x: f32, y: f32| c + egui::vec2(if back { x } else { -x }, y);
    // 矢印の軸: 左上の矢の先から右へ進み、半円で下へ回って左へ戻る
    let mut path = vec![at(-6.0, -2.5), at(2.0, -2.5)];
    path.extend((1..=12).map(|k| {
        let t = std::f32::consts::PI * (k as f32 / 12.0 - 0.5);
        at(2.0 + 4.0 * t.cos(), 1.5 + 4.0 * t.sin())
    }));
    path.push(at(-3.0, 5.5));
    let p = ui.painter();
    p.line(path, line);
    p.line(vec![at(-2.5, -6.0), at(-6.0, -2.5), at(-2.5, 1.0)], line);
    b
}

/// 段の 1 行（やり直す段は薄く）。押したら戻す・進める段の数
fn step_row(ui: &mut Ui, l: &Step, i: usize, back: bool, weak: Color32) -> Option<usize> {
    // 文書を替えた段（新規・開く）の前で区切る（その先は前の文書）
    if back && l.doc && i > 0 {
        ui.separator();
    }
    let mut t = RichText::new(format!("{}   {}", l.title, l.age()));
    if !back {
        t = t.color(weak).italics();
    }
    let r = ui.selectable_label(false, t);
    let r = if l.details.len() > 1 {
        r.on_hover_text(l.tip())
    } else {
        r
    };
    if !back && l.doc && i > 0 {
        ui.separator();
    }
    r.clicked().then_some(i + 1)
}
