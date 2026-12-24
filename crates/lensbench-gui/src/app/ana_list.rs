//! 解析を選ぶ一覧: 絞り込みの欄と、横に開く解析の群（上のメニューの「解析」と同じ 2 段）。「＋ カードを足す」とカードの解析の
//! 選びで共通。横に開く幅の無い窓では、群を押すと同じ枠の中が群の中の一覧に替わる（上の「‹ 群の名前」で戻る）。欄から ↓ で群へ、→ で群の中へ入る。打つと、群をまたいで絞った 1 枚の一覧になり、↑↓ で選んで Enter で決める

use super::*;
use lensbench_gui_base::analyses::{first_hit, Group};

/// 一覧の幅（欄が使える幅いっぱいに広がらないように決めておく）
const WIDTH: f32 = 260.0;

/// 開いている間の、打った字と選んでいる行
#[derive(Clone, Default)]
struct State {
    q: String,
    at: usize,
    /// 同じ枠の中に開いた群（[`inside`]）
    group: Option<&'static str>,
    /// 最後に開いた群（戻ったときにフォーカスを置く）
    at_group: Option<&'static str>,
    /// 群を開いた・群から戻った次の画面で、フォーカスを置く
    enter: bool,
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
        let inside = inside(ui);
        // 空の欄の Enter では何も選ばない。続けて打てるように欄に残る
        if te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            te.request_focus();
        }
        ui.scope(|ui| {
            widgets::menu::dropdown(ui, |ui| {
                if inside {
                    picked = nested(ui, &list, now, &mut s);
                    return;
                }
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
    s.group = None;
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

/// 群の中を同じ枠に出すか: 窓が狭く、一覧の横に群の中の一覧が入らない（重なって下の行が押せない）
fn inside(ui: &Ui) -> bool {
    ui.ctx().content_rect().width() < 2.0 * WIDTH + 40.0
}

/// 群の一覧か、開いた群の中の一覧（1 枚の枠の中で替わる）。→ と Enter で群に入り、← と Esc で戻る
fn nested(ui: &mut Ui, list: &[Group], now: Option<&str>, s: &mut State) -> Option<&'static str> {
    let enter = std::mem::take(&mut s.enter);
    // 並びの向きに行が動くので、フォーカスの移動は egui の ↑↓ に任せ、← → だけここで読む
    let hit = |ui: &Ui, r: &egui::Response, k: Key| {
        r.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, k))
    };
    let Some((g, rows)) = list.iter().find(|x| s.group == Some(x.0)) else {
        for (g, rows) in list {
            let has = rows.iter().any(|a| now == Some(a.0));
            let name = RichText::new(tr(g));
            let name = if has { name.strong() } else { name };
            let b = egui::Button::new(name)
                .right_text("⏵")
                .min_size(egui::vec2(ui.available_width(), 0.0));
            let r = ui.add(b);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr(g)));
            // 戻ったときは、開いていた群に置く
            if enter && s.at_group == Some(*g) {
                r.request_focus();
            }
            if r.clicked() || hit(ui, &r, Key::ArrowRight) {
                (s.group, s.at_group, s.enter) = (Some(*g), Some(*g), true);
                ui.ctx().request_repaint();
            }
        }
        return None;
    };
    let mut picked = None;
    let r = ui.button(format!("‹ {}", tr(g)));
    r.widget_info(|| {
        let name = trf("Back to the groups from {}", &[&tr(g)]);
        egui::WidgetInfo::labeled(egui::Role::Button, true, name)
    });
    let mut back = r.clicked() || hit(ui, &r, Key::ArrowLeft);
    ui.separator();
    for (k, &(cmd, label)) in rows.iter().enumerate() {
        let r = row(ui, now == Some(cmd), cmd, label);
        if enter && k == 0 {
            r.request_focus();
        }
        back |= hit(ui, &r, Key::ArrowLeft);
        if r.clicked() {
            picked = Some(cmd);
        }
    }
    back |= ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    if back {
        (s.group, s.enter) = (None, true);
        ui.ctx().request_repaint();
    }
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
