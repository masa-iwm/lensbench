//! 解析を選ぶ一覧: 絞り込みの欄と、横に開く解析の群（上のメニューの「解析」と同じ 2 段）。「＋ カードを足す」とカードの解析の
//! 選びで共通。欄から ↓ で群へ、→ で群の中へ入る。打つと、群をまたいで絞った 1 枚の一覧になり、↑↓ で選んで Enter で決める

use super::*;
use lensbench_gui_base::analyses::{first_hit, Group};

/// 一覧の幅（欄が使える幅いっぱいに広がらないように決めておく）
const WIDTH: f32 = 260.0;

/// 開いている間の、打った字と選んでいる行
#[derive(Clone, Default)]
struct State {
    q: String,
    at: usize,
    /// 最後に描いたパス（間が空いていれば開き直した）
    pass: u64,
}

/// 一覧を描く。`groups` は打った字で絞った群、now は今の解析（群と行に印を付ける）。選んだ解析
pub(super) fn show(
    ui: &mut Ui,
    groups: impl Fn(&str) -> Vec<Group>,
    now: Option<&str>,
) -> Option<&'static str> {
    let id = ui.scope_id().with("ana-list");
    let pass = ui.ctx().cumulative_pass_nr();
    let old: Option<State> = ui.data(|d| d.get_temp(id));
    let old = old.filter(|s| pass <= s.pass + 1);
    let opened = old.is_none();
    let mut s = old.unwrap_or_default();
    s.pass = pass;
    ui.set_width(WIDTH);
    // 打ってあれば ↑↓ は欄が取る前に読む。空なら ↑↓ はメニューに任せる（欄と群を行き来する）
    let typed = !s.q.trim().is_empty();
    let key = |ui: &Ui, k: Key| match typed {
        true => ui.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, k)),
        false => 0,
    };
    let (down, up) = (key(ui, Key::ArrowDown), key(ui, Key::ArrowUp));
    let te = ui.add(
        egui::TextEdit::singleline(&mut s.q)
            .hint_text(tr("Filter…"))
            // メニューの中は余白が無く、字が枠の左上に寄る
            .margin(egui::Margin::symmetric(6, 3))
            .align(egui::Align2::LEFT_CENTER)
            .event_filter(egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: typed,
                ..Default::default()
            })
            .desired_width(ui.available_width()),
    );
    widgets::name_field(&te, tr("Filter…"), &s.q);
    if opened {
        te.request_focus();
    }
    let list = groups(&s.q);
    if s.q.trim().is_empty() {
        s.at = 0;
        let mut picked = None;
        // 空の欄の Enter では何も選ばない。続けて打てるように欄に残る
        if te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            te.request_focus();
        }
        ui.scope(|ui| {
            widgets::menu::dropdown(ui, |ui| {
                for (g, rows) in &list {
                    let name = RichText::new(tr(g));
                    let has = rows.iter().any(|a| now == Some(a.0));
                    let name = if has { name.strong() } else { name };
                    widgets::menu::menu_button(ui, name, |ui| {
                        for &(cmd, label) in rows {
                            if row(ui, now == Some(cmd), cmd, label).clicked() {
                                picked = Some(cmd);
                                ui.close();
                            }
                        }
                    });
                }
            })
        });
        ui.data_mut(|d| d.insert_temp(id, s));
        return picked;
    }
    let n: usize = list.iter().map(|g| g.1.len()).sum();
    if te.changed() {
        s.at = first_hit(&list, &s.q);
    }
    if n > 0 {
        s.at = (s.at.min(n - 1) + n + down % n - up % n) % n;
    }
    let enter = te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let mut picked = None;
    let weak = theme::weak_text(ui.visuals());
    let rows = |ui: &mut Ui| {
        let mut k = 0;
        for (g, rows) in &list {
            ui.label(RichText::new(tr(g)).small().color(weak));
            for &(cmd, label) in rows {
                let r = row(ui, s.at == k, cmd, label);
                if s.at == k && (down + up > 0 || te.changed()) {
                    r.scroll_to_me(None);
                }
                if r.clicked() || enter && s.at == k {
                    picked = Some(cmd);
                }
                k += 1;
            }
        }
        if n == 0 {
            ui.weak(tr("No matching analysis"));
        }
    };
    // 高さの上限は枠の上端から置き直すので、欄の下に自分の枠を作ってから送る
    ui.scope(|ui| widgets::menu::dropdown(ui, rows));
    ui.data_mut(|d| d.insert_temp(id, s));
    if picked.is_some() {
        ui.close();
    }
    picked
}

/// 解析の 1 行（説明はポインタを載せると出る）
fn row(ui: &mut Ui, on: bool, cmd: &str, label: &'static str) -> egui::Response {
    let r = ui.selectable_label(on, tr(label));
    match analyses::help(cmd) {
        Some(h) => r.on_hover_text(tr(h)),
        None => r,
    }
}
