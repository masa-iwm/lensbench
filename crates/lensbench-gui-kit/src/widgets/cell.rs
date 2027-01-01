//! 表のセルのその場の入力欄（レンズデータ・マルチコンフィグ・組合せの寸法で共通）。
//! 開いた最初のフレームでフォーカスを取り、Enter・F2・ダブルクリックで始めたら全部を選び、打った文字から始めたら
//! 後ろにカーソルを置く。Tab・↑↓ は欄の外へフォーカスを移さず、呼んだ側が決めて隣のセルへ移る

use egui::{Key, Response, Ui};

use super::mods;
use lensbench_gui_base::i18n::trf;

/// 入力欄が受けたキー（このフレーム）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CellKeys {
    pub tab: bool,
    /// Tab を Shift と押した
    pub shift: bool,
    pub up: bool,
    pub down: bool,
    pub enter: bool,
    pub esc: bool,
    /// Enter を Ctrl（⌘）と押した
    pub command: bool,
}

impl CellKeys {
    pub fn read(ui: &Ui) -> CellKeys {
        ui.input(|i| CellKeys {
            tab: i.key_pressed(Key::Tab),
            shift: mods::of_key(i, &[Key::Tab]).shift,
            up: i.key_pressed(Key::ArrowUp),
            down: i.key_pressed(Key::ArrowDown),
            enter: i.key_pressed(Key::Enter),
            esc: i.key_pressed(Key::Escape),
            command: mods::of_key(i, &[Key::Enter]).command,
        })
    }

    /// 決めて移る先（行・列の差）。Tab は横（Shift で前）、arrows なら ↑↓ で縦
    pub fn nav(&self, arrows: bool) -> Option<(i32, i32)> {
        if self.tab {
            Some((0, if self.shift { -1 } else { 1 }))
        } else if arrows && self.up {
            Some((-1, 0))
        } else if arrows && self.down {
            Some((1, 0))
        } else {
            None
        }
    }
}

/// 欄 id の Ctrl+Z の戻り先を、書き換えを始める前の字 was の 1 つだけにする（Ctrl+Y で打った字に進む）。egui の既定は、
/// 打つ速さで決まる途中の字と、前に同じ欄で打った字にも戻る。打った字から始めた欄では空に戻り、離れると平面・空気になった。
/// was が None なら、次に欄が描かれるときの字
pub fn undo_to(ctx: &egui::Context, id: egui::Id, was: Option<&str>) {
    let mut s = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let mut u = egui::util::undoer::Undoer::with_settings(egui::util::undoer::Settings {
        stable_time: f32::INFINITY,
        auto_save_interval: f32::INFINITY,
        ..Default::default()
    });
    if let Some(t) = was {
        let all = egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(t.chars().count()),
        );
        u.add_undo(&(all, t.to_string()));
    }
    s.set_undoer(u);
    s.store(ctx, id);
    super::cell_ime::forget(ctx, id);
}

/// このフレームに Ctrl+Z を押した（[`undo_to`] の欄の字が変わっていれば、書き換える前の字に戻った）
pub fn undone(ui: &Ui) -> bool {
    // Ctrl を離したのが同じフレームに届くことがあるので、出来事ごとの修飾キーを見る（欄も同じ）
    let undo = |e: &egui::Event| {
        matches!(e, egui::Event::Key { key: Key::Z, pressed: true, modifiers: m, .. }
            if m.command && !m.shift)
    };
    ui.input(|i| i.events.iter().any(undo))
}

/// 入力欄を開いた最初のフレーム: フォーカスを取り、select_all なら全部を選ぶ（でなければ後ろにカーソル）。Ctrl+Z は
/// 書き換える前の字 was に戻す
pub fn start(ui: &Ui, resp: &Response, text: &str, was: &str, select_all: bool) {
    resp.request_focus();
    let n = text.chars().count();
    select(ui, resp.id, if select_all { 0 } else { n }, n);
    undo_to(ui.ctx(), resp.id, Some(was));
}

/// 欄 id の from から to までの字を選ぶ
pub(super) fn select(ui: &Ui, id: egui::Id, from: usize, to: usize) {
    if let Some(mut s) = egui::TextEdit::load_state(ui.ctx(), id) {
        s.cursor.set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(from),
            egui::text::CCursor::new(to),
        )));
        s.store(ui.ctx(), id);
    }
}

/// 欄 id の字が 1 つ以上選ばれているか
pub(super) fn selects(ui: &Ui, id: egui::Id) -> bool {
    let range = egui::TextEdit::load_state(ui.ctx(), id).and_then(|s| s.cursor.char_range());
    range.is_some_and(|r| !r.is_empty())
}

/// 決められなかった理由を、欄の赤枠と下の吹き出しで出す（Esc でやめる）
pub fn show_error(ui: &Ui, resp: &Response, why: &str) {
    ui.painter().rect_stroke(
        resp.rect.expand(1.0),
        2.0,
        egui::Stroke::new(1.5_f32, ui.visuals().error_fg_color),
        egui::StrokeKind::Outside,
    );
    egui::Area::new(resp.id.with("why"))
        .order(egui::Order::Tooltip)
        .fixed_pos(resp.rect.left_bottom() + egui::vec2(0.0, 2.0))
        .interactable(false)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    trf("⚠ {} (Esc to cancel)", &[&why]),
                );
            });
        });
}

/// 書き換え中の行が見える所の外へ送られたときに決める字。行は描かれず、欄はフォーカスを失ったことに気づけない
#[derive(Debug, Clone, Default)]
pub struct Leave {
    /// 欄のフォーカスが外れたら決める字（最後に描いたとき）
    text: Option<String>,
    /// 欄が字を受けた
    typed: bool,
}

impl Leave {
    /// 欄を描いた後に毎フレーム呼ぶ。text はフォーカスが外れたら決める字
    pub fn drawn(&mut self, resp: &Response, text: String) {
        self.typed |= resp.changed();
        self.text = Some(text);
    }

    /// 欄が描かれなかった: 決める字。まだ欄に届いていない字は raw（欄の中身）に足す。開いた直後の空の欄は決めない
    pub fn take(&mut self, ui: &Ui, raw: &str, select_all: bool) -> Option<String> {
        let text = self.text.take()?;
        // 全部を選んで開いた欄は、最初の字で中身が替わる
        let mut now = match select_all && !self.typed {
            true => String::new(),
            false => raw.to_string(),
        };
        let before = now.clone();
        super::cell_ime::unread(&mut now, &super::cell_ime::missed(ui, self.typed));
        if now != before {
            return Some(now);
        }
        (self.typed || select_all).then_some(text)
    }
}

/// 表のセルの入力欄（セルの幅いっぱい、right なら右寄せ）。started は開いた後の最初のフレームを済ませたか、
/// error は前に決められなかった理由。name は読み上げの名前（列の見出し）、was は書き換える前の字（Ctrl+Z で戻る）。キーは欄を描く前に読む
pub fn input(
    ui: &mut Ui,
    (name, was): (&str, &str),
    text: &mut String,
    started: &mut bool,
    select_all: bool,
    right: bool,
    error: Option<&str>,
) -> (Response, CellKeys) {
    // 開いたフレームの字・キーは、フォーカスを持つ次のフレームに回す
    let (keys, late) = if *started {
        let late = super::cell_ime::replay(ui);
        (
            CellKeys::read(ui),
            (!late.is_empty()).then(|| (late, text.clone())),
        )
    } else {
        (CellKeys::default(), None)
    };
    let id = ui.next_auto_id();
    let typed_id = id.with("typed");
    // 打った字から始めた欄は、欄が字を受けるまで空でも、書き換える前と同じ（now は None）
    let typed = *started && ui.data(|d| d.get_temp::<bool>(typed_id).unwrap_or(false));
    let now = (typed || *text == was).then(|| text.clone());
    let dropped = (*started).then(|| super::cell_ime::before(ui, id, now.as_deref()));
    let te = egui::TextEdit::singleline(text)
        .id(id)
        .desired_width(f32::INFINITY)
        .lock_focus(true);
    let te = if right {
        te.align(egui::Align2::RIGHT_TOP)
    } else {
        te
    };
    let resp = ui.add(te).accessible_name(name);
    if let Some((evs, before)) = late {
        if !resp.has_focus() && *text == before {
            super::cell_ime::unread(text, &evs);
        }
    }
    let mut typed = typed || resp.changed();
    if let Some(back) = super::cell_ime::after(ui, id, dropped.flatten()) {
        typed = back.is_some();
        if back.is_none() {
            select(ui, id, 0, was.chars().count());
        }
        *text = back.unwrap_or_else(|| was.to_string());
    }
    ui.data_mut(|d| d.insert_temp(typed_id, typed));
    // 数の入ったセル（書き換えを始めたときの中身が数）は数字のソフトキーボード（ガラスの名前などは普通の）
    let num_id = resp.id.with("numeric");
    if !*started {
        let n = text.trim().parse::<f64>().is_ok();
        ui.data_mut(|d| d.insert_temp(num_id, n));
    }
    if resp.has_focus() && ui.data(|d| d.get_temp::<bool>(num_id).unwrap_or(false)) {
        super::soft_kbd::want_numeric(ui.ctx());
    }
    if let Some(why) = error {
        show_error(ui, &resp, why);
    }
    if !*started {
        start(ui, &resp, text, was, select_all);
        super::cell_ime::opened(ui, resp.rect);
        *started = true;
    } else if resp.lost_focus() && (keys.enter || keys.tab) {
        // 決めて次のセルへ移るフレームも IME をつないだままに（切れると、すぐ打った字が抜ける）
        super::cell_ime::tell(ui, resp.rect);
    }
    (resp, keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_follows_keys() {
        let k = |tab, shift, up, down| CellKeys {
            tab,
            shift,
            up,
            down,
            ..Default::default()
        };
        assert_eq!(k(true, false, false, false).nav(true), Some((0, 1)));
        assert_eq!(k(true, true, false, false).nav(false), Some((0, -1)));
        assert_eq!(k(false, false, true, false).nav(true), Some((-1, 0)));
        assert_eq!(k(false, false, true, false).nav(false), None);
        assert_eq!(k(false, false, false, true).nav(true), Some((1, 0)));
    }

    /// 開いた最初のフレームで全部を選ぶ・後ろにカーソルを置く
    #[test]
    fn start_selects() {
        let ctx = egui::Context::default();
        for all in [true, false] {
            let mut text = "12.5".to_string();
            let mut started = false;
            let mut id = None;
            for _ in 0..2 {
                let _ = ctx.run_ui(Default::default(), |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        let (r, _) =
                            input(ui, ("cell", ""), &mut text, &mut started, all, true, None);
                        id = Some(r.id);
                    });
                });
            }
            let s = egui::TextEdit::load_state(&ctx, id.unwrap()).unwrap();
            let r = s.cursor.char_range().unwrap();
            let (a, b) = (
                r.primary.index.0.min(r.secondary.index.0),
                r.primary.index.0.max(r.secondary.index.0),
            );
            assert_eq!((a, b), if all { (0, 4) } else { (4, 4) });
            assert!(started);
        }
    }
}
