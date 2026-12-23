//! 解析を選ぶ一覧: 絞り込みの欄と、群の見出しの下に並べた解析。「＋ カードを足す」とカードの解析の選びで共通。
//! 打つと群をまたいで絞り、↑↓ で選んで Enter で決める

use super::*;
use lensbench_gui_base::analyses::{first_hit, grouped};

/// 一覧の幅（欄が使える幅いっぱいに広がらないように決めておく）
const WIDTH: f32 = 280.0;

/// 開いている間の、打った字と選んでいる行
#[derive(Clone, Default)]
struct State {
    q: String,
    at: usize,
    /// 最後に描いたパス（間が空いていれば開き直した）
    pass: u64,
}

/// 一覧を描く。now は今の解析（開いたときに選んでおく）。選んだ解析
pub(super) fn show(
    ui: &mut Ui,
    all: &[(&'static str, &'static str, bool)],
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
    // ↑↓ は欄が取る前に読む
    let key = |ui: &Ui, k: Key| ui.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, k));
    let (down, up) = (key(ui, Key::ArrowDown), key(ui, Key::ArrowUp));
    let te = ui.add(
        egui::TextEdit::singleline(&mut s.q)
            .hint_text(tr("Filter…"))
            .desired_width(ui.available_width()),
    );
    widgets::name_field(&te, tr("Filter…"), &s.q);
    if opened {
        te.request_focus();
    }
    let list = grouped(all, &s.q);
    let n: usize = list.iter().map(|g| g.1.len()).sum();
    if te.changed() {
        s.at = first_hit(&list, &s.q);
    } else if opened {
        let mut rows = list.iter().flat_map(|g| &g.1);
        s.at = rows.position(|a| now == Some(a.0)).unwrap_or(0);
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
                let r = ui.selectable_label(s.at == k, tr(label));
                if s.at == k && (down + up > 0 || te.changed() || opened) {
                    r.scroll_to_me(None);
                }
                if r.clicked() || enter && s.at == k {
                    picked = Some(cmd);
                }
                if let Some(h) = analyses::help(cmd) {
                    r.on_hover_text(tr(h));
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
