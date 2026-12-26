//! 選んだだけのセルから打ち始める字を、1 つも落とさず・IME の変換も切らずに入力欄に渡す。
//!
//! 入力欄は開いた次のフレームからしか字を受けず、OS は egui が字の入る所を伝えている間だけ IME をつなぐ。そのまま
//! だと、IME を ON にして打った 1 文字目は素の英字で届き、描画が遅いと 2 文字目が抜ける。そこで、
//! - 打ち込めるセルを選んでいる間は、そのセルを字の入る所として伝えておく（[`wait`]）
//! - 書き換えに入るフレームと、入力欄を開いたフレームの字・キーは取っておき、フォーカスを持った入力欄に渡す
//!   （[`opened`]・[`replay`]）
//! - egui はフォーカスが移ると変換を打ち切るので、選んだセルから書き換えに入るときは止める（[`CellIme`]）

use egui::output::IMEOutput;
use egui::text::{CCursor, CCursorRange};
use egui::{Event, ImeEvent, Rect, Ui};

/// 入力欄に渡すのを待つ字・キーと、変換を打ち切らせない印
#[derive(Default)]
struct CellIme {
    waiting: Vec<Event>,
    /// waiting は、次のフレームの [`wait`] で読み直す字（同じフレームで表のキーが先に届いた）
    later: bool,
    /// 最後に [`wait`] を呼んだ画面の番号
    waited: Option<u64>,
    keep: bool,
}

impl egui::Plugin for CellIme {
    fn debug_name(&self) -> &'static str {
        "lensbench cell ime"
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        if std::mem::take(&mut self.keep) {
            if let Some(ime) = &mut output.platform_output.ime {
                ime.should_interrupt_composition = false;
            }
        }
    }
}

fn with<R>(ui: &Ui, f: impl FnOnce(&mut CellIme) -> R) -> R {
    // 同じ型は二度目以降は足されない
    if ui.ctx().with_plugin(|_: &mut CellIme| ()).is_none() {
        ui.ctx().add_plugin(CellIme::default());
    }
    (ui.ctx().with_plugin(f)).expect("the plugin was just added")
}

/// 変換の途中の字が届いた
pub(super) fn composing(ui: &Ui) -> bool {
    let preedit =
        |e: &Event| matches!(e, Event::Ime(ImeEvent::Preedit { text, .. }) if !text.is_empty());
    ui.input(|i| i.events.iter().any(preedit))
}

/// rect に字が入ると OS に伝える（入力欄が伝えていれば、そのまま）
pub(super) fn tell(ui: &Ui, rect: Rect) {
    // Web 版では、伝えるとタッチの端末でソフトキーボードが開く
    if cfg!(target_arch = "wasm32") {
        return;
    }
    ui.output_mut(|o| {
        o.ime.get_or_insert(IMEOutput {
            purpose: egui::IMEPurpose::Normal,
            rect,
            cursor_rect: Rect::from_min_max(rect.min, egui::pos2(rect.min.x + 1.0, rect.max.y)),
            should_interrupt_composition: false,
        });
    });
}

/// 打った字（ふつうの字・IME の変換中か確定の字）。space でなければ空白 1 つは字とみなさない（セルを開くキー）
fn is_char(e: &Event, space: bool) -> bool {
    match e {
        Event::Text(t) => !t.is_empty() && (space || t != " "),
        Event::Ime(ImeEvent::Preedit { text, .. } | ImeEvent::Commit(text)) => !text.is_empty(),
        _ => false,
    }
}

/// 入力欄に渡す字・キー
fn for_editor(e: &Event) -> bool {
    match e {
        Event::Text(_) | Event::Ime(_) => true,
        Event::Key { modifiers, .. } => !modifiers.command && !modifiers.alt,
        _ => false,
    }
}

/// 表のキー（字の前に届いたら、先に表が使う）
fn is_table_key(e: &Event) -> bool {
    use egui::Key::*;
    let Event::Key { key, pressed, .. } = e else {
        return false;
    };
    *pressed
        && matches!(
            key,
            ArrowUp
                | ArrowDown
                | ArrowLeft
                | ArrowRight
                | Tab
                | Enter
                | Home
                | End
                | PageUp
                | PageDown
                | F2
                | Escape
                | Delete
                | Insert
        )
}

/// セルを選んでいて入力欄を開いていない間、毎フレーム、表のキーを読む前に呼ぶ。字が届いたら true: 空の入力欄で
/// 書き換えを始める（字は、続きの字・キーと一緒に届いた順で入力欄に渡る）。ime は字の入る所（打ち込めないセルは
/// None）、space は空白 1 つでも書き換えを始めるか
pub fn wait(ui: &Ui, ime: Option<Rect>, space: bool) -> bool {
    if let Some(rect) = ime {
        tell(ui, rect);
    }
    let now = ui.ctx().cumulative_pass_nr();
    let held = with(ui, |k| {
        k.waited = Some(now);
        let evs = std::mem::take(&mut k.waiting);
        // 書き換えを始めなかった字は捨てる（書き換えられないセル）
        if std::mem::take(&mut k.later) {
            evs
        } else {
            Vec::new()
        }
    });
    let (rest, typed) = ui.input_mut(|i| {
        i.events.splice(0..0, held);
        let m = i.modifiers;
        let at = i.events.iter().position(|e| is_char(e, space));
        let Some(at) = at.filter(|_| !(m.command || m.ctrl || m.alt)) else {
            return (Vec::new(), false);
        };
        // 字より前に表のキー（矢印・Enter など）があれば、字は次のフレームで。同じフレームに届いた順を守る
        let after_key = i.events[..at].iter().any(is_table_key);
        let mut rest = i.events.split_off(at);
        i.events.extend(rest.extract_if(.., |e| !for_editor(e)));
        (rest, !after_key)
    });
    if !rest.is_empty() {
        with(ui, |k| {
            k.waiting = rest;
            k.later = !typed;
        });
        ui.ctx().request_repaint();
    }
    typed
}

/// 入力欄を開いた最初のフレーム: まだ字を受けないので、このフレームの字・キーを次に渡す。選んだセルから始めたなら、
/// 変換を続けさせる
pub(super) fn opened(ui: &Ui, rect: Rect) {
    let evs: Vec<Event> = ui.input(|i| {
        let evs = i.events.iter().filter(|e| for_editor(e));
        evs.cloned().collect()
    });
    let now = ui.ctx().cumulative_pass_nr();
    let from_cell = with(ui, |k| {
        // 直前の画面でセルを選んでいた（ほかの欄の変換の途中ではない）
        k.keep = k.waited.is_some_and(|n| now.saturating_sub(n) <= 1);
        if !k.keep {
            k.waiting.clear();
        }
        k.later = false;
        k.waiting.extend(evs);
        k.keep
    });
    if from_cell {
        tell(ui, rect);
    }
    ui.ctx().request_repaint();
}

/// 入力欄を描く前に、取っておいた字・キーをこのフレームの入力の先頭に入れる。入れたものを返す（[`unread`]）
pub(super) fn replay(ui: &Ui) -> Vec<Event> {
    let evs = with(ui, |k| std::mem::take(&mut k.waiting));
    if !evs.is_empty() {
        ui.input_mut(|i| drop(i.events.splice(0..0, evs.iter().cloned())));
    }
    evs
}

/// 入力欄が [`replay`] の字を受ける前にフォーカスを失ったとき（すぐほかを押した）: 字を順に中身へ足す。何もしないと、
/// 空のまま決めて元の値が消える。変換の途中の字は、変換中にほかを押したときと同じく、そのまま残す
pub(super) fn unread(text: &mut String, evs: &[Event]) {
    // 変換の途中の字の始まり
    let mut from = None;
    for e in evs {
        match e {
            Event::Text(t) => {
                from = None;
                *text += t;
            }
            Event::Ime(ImeEvent::Preedit { text: t, .. } | ImeEvent::Commit(t)) => {
                if let Some(n) = from.take() {
                    text.truncate(n);
                }
                if matches!(e, Event::Ime(ImeEvent::Preedit { .. })) {
                    from = Some(text.len());
                }
                *text += t;
            }
            Event::Key {
                key: egui::Key::Backspace,
                pressed: true,
                ..
            } => {
                text.pop();
            }
            _ => {}
        }
    }
}

/// 書き換え中の欄が描かれなかったフレーム: 欄がまだ受けていない字・キーを取り出す（渡すのを待つものと、このフレームに
/// 届いたもの）。typed は欄がもう字を受けているか（変換の途中の字は中身に入っているので、続きの変換は足さない）
pub(super) fn missed(ui: &Ui, typed: bool) -> Vec<Event> {
    let mut evs = with(ui, |k| std::mem::take(&mut k.waiting));
    ui.input(|i| {
        let now = i.events.iter().filter(|e| for_editor(e));
        evs.extend(
            now.filter(|e| !(typed && matches!(e, Event::Ime(_))))
                .cloned(),
        );
    });
    evs
}

/// 入力欄の変換。始まる前の字に戻すために、始まったときの字を覚えておく
#[derive(Clone, Default)]
struct Composing {
    /// 変換が始まったときに選んでいた範囲（カーソル）
    cursor: Option<CCursorRange>,
    /// 変換が始まったときの字。None は書き換える前の字
    base: Option<String>,
    /// 同じフレームに打った字の後から始まり、始まる前の字が分からない
    unknown: bool,
}

fn composing_of(id: egui::Id) -> egui::Id {
    egui::Id::unique(("lensbench-composing", id))
}

/// 入力欄 id の書き換えを始めた: 前の書き換えの変換は忘れる（変換中に欄が無くなると残る）
pub(super) fn forget(ctx: &egui::Context, id: egui::Id) {
    ctx.data_mut(|d| d.remove::<Composing>(composing_of(id)));
}

/// [`before`] が見つけた、このフレームの変換のとりやめ
pub struct Dropped {
    /// 戻す字。None は書き換える前の字
    base: Option<String>,
    cursor: Option<CCursorRange>,
    undoer: egui::util::undoer::Undoer<(CCursorRange, String)>,
}

/// 欄を変換の前の字に戻すために [`before`] が入力に足す Ctrl+Z。[`after`] が、打たれた Ctrl+Z と見分けて取り除く
/// （欄が描く間に入力から出来事を抜くことがあり、足した番号では探せない）ので、キーボードに無い物理キーを印にする
const UNDO: Event = Event::Key {
    key: egui::Key::Z,
    physical_key: Some(egui::Key::F35),
    pressed: true,
    repeat: false,
    modifiers: egui::Modifiers::COMMAND,
};

/// 変換をとりやめる出来事（字の無い変換・確定）の番号。続けて字が届くもの（確定の前の片付け）は数えない
fn dropped_at(evs: &[Event], mut composing: bool) -> (Option<usize>, bool) {
    let mut at = None;
    for (k, e) in evs.iter().enumerate() {
        match e {
            Event::Ime(ImeEvent::Preedit { text, .. } | ImeEvent::Commit(text)) => {
                if !text.is_empty() {
                    at = None;
                    composing = matches!(e, Event::Ime(ImeEvent::Preedit { .. }));
                } else if composing {
                    at = Some(k);
                    composing = false;
                }
            }
            // とりやめた後に中身を変えた
            _ if edits(e) => at = None,
            _ => {}
        }
    }
    (at, composing)
}

/// 変換のほかに、欄の中身を変える出来事
fn edits(e: &Event) -> bool {
    use egui::Key::{Backspace, Delete, Y, Z};
    match e {
        Event::Text(t) => !t.is_empty(),
        Event::Paste(_) | Event::Cut => true,
        Event::Key { key, pressed, .. } => *pressed && matches!(key, Backspace | Delete | Y | Z),
        _ => false,
    }
}

/// 入力欄 id を描く前に毎フレーム呼ぶ。変換をとりやめたら（変換中の Ctrl+Z・Esc は IME が受け、欄には「変換の字が無くなった」
/// としか届かない）、欄を変換が始まる前の字に戻す。egui は変換の字を消すだけなので、選んであった字や、打ち始めたセルの
/// 元の値が消えたままになり、離れると平面・空気が入る。text は今の中身で、書き換える前のままなら None。
/// 描いた後に、返したものを [`after`] に渡す
pub fn before(ui: &Ui, id: egui::Id, text: Option<&str>) -> Option<Dropped> {
    let key = composing_of(id);
    let was = ui.data_mut(|d| d.remove_temp::<Composing>(key));
    let mut state = egui::TextEdit::load_state(ui.ctx(), id)?;
    if !ui.memory(|m| m.has_focus(id) || m.had_focus_last_frame(id)) {
        return None;
    }
    let cell = ui.ctx().read_response(id).map(|r| r.rect);
    let press = press_outside(ui, cell);
    let evs: Vec<Event> = ui.input(|i| i.events[..press.unwrap_or(i.events.len())].to_vec());
    let (at, composing) = dropped_at(&evs, was.is_some());
    let now = was.unwrap_or_else(|| Composing {
        cursor: state.cursor.char_range(),
        base: text.map(str::to_string),
        unknown: (evs.iter())
            .take_while(
                |e| !matches!(e, Event::Ime(ImeEvent::Preedit { text, .. }) if !text.is_empty()),
            )
            .any(|e| edits(e) || matches!(e, Event::Ime(ImeEvent::Commit(t)) if !t.is_empty())),
    });
    if composing {
        ui.data_mut(|d| d.insert_temp(key, now));
        return None;
    }
    let at = at.filter(|_| !now.unknown)? + 1;
    let undoer = state.undoer();
    let dropped = Dropped {
        base: now.base,
        cursor: now.cursor,
        undoer: undoer.clone(),
    };
    if let Some(t) = &dropped.base {
        let end = CCursorRange::one(CCursor::new(t.chars().count()));
        let cursor = dropped.cursor.unwrap_or(end);
        // 何も選ばずに始めた変換は、字が消えれば始まる前と同じ。ここで取り消すと、その 1 つ前まで戻る
        if cursor.is_empty() {
            return Some(dropped);
        }
        let mut u = undoer;
        u.add_undo(&(cursor, t.clone()));
        state.set_undoer(u);
        state.store(ui.ctx(), id);
    }
    // 欄の中身は egui が持つことがある（数の欄）ので、欄の取り消しで戻す
    ui.input_mut(|i| i.events.insert(at, UNDO));
    Some(dropped)
}

/// 入力欄を描いた後に [`before`] の返したものを渡す。変換をとりやめていれば、欄が戻った字（中の None は書き換える前の字）。
/// 欄がこのフレームにフォーカスを失って入力を読まなかったときのために、呼んだ側もこの字にする
pub fn after(ui: &Ui, id: egui::Id, dropped: Option<Dropped>) -> Option<Option<String>> {
    let d = dropped?;
    ui.input_mut(|i| i.events.retain(|e| *e != UNDO));
    // Ctrl+Y で、変換の字を消した後の中身に進まないように
    if let Some(mut s) = egui::TextEdit::load_state(ui.ctx(), id) {
        s.set_undoer(d.undoer);
        // 書き換える前の字への取り消しは全体を選ぶので、変換が始まったときのカーソルに戻す
        if d.cursor.is_some() {
            s.cursor.set_char_range(d.cursor);
        }
        s.store(ui.ctx(), id);
    }
    ui.ctx().request_repaint();
    Some(d.base)
}

/// このフレームで、セル cell（前に描いた所）の外を押した出来事の番号
fn press_outside(ui: &Ui, cell: Option<Rect>) -> Option<usize> {
    ui.input(|i| {
        let press = |e: &Event| match e {
            Event::PointerButton {
                pos, pressed: true, ..
            } => !cell.is_some_and(|r| r.contains(*pos)),
            _ => false,
        };
        i.events.iter().position(press)
    })
}

/// 表を描く前に呼ぶ: キー・字と、今のセル cell の外を押した出来事が 1 フレームに重なっていれば、押すより前に届いた分だけを
/// f（表のキーを読む）に渡して true。描いた後に読むと、押した先のセルのキーになる。f が読まなかった分は入力に戻す
pub fn before_press(ui: &mut Ui, cell: Option<Rect>, mut f: impl FnMut(&mut Ui)) -> bool {
    let Some(k) = press_outside(ui, cell) else {
        return false;
    };
    let is_key = |e: &Event| {
        for_editor(e)
            || matches!(
                e,
                Event::Key { .. } | Event::Copy | Event::Cut | Event::Paste(_)
            )
    };
    if !ui.input(|i| i.events[..k].iter().any(is_key)) {
        return false;
    }
    let rest = ui.input_mut(|i| i.events.split_off(k));
    f(ui);
    // 表のキーの後に届いた字（[`wait`] が次に回した分）
    if with(ui, |k| k.later) {
        let left = ui.input_mut(|i| std::mem::take(&mut i.events));
        f(ui);
        ui.input_mut(|i| drop(i.events.splice(0..0, left)));
    }
    ui.input_mut(|i| i.events.extend(rest));
    true
}

/// 表を描いた後に呼ぶ: 今のセル cell の外を押したフレームなら、押した後に届いたキー・字だけを f に渡す
pub fn after_press(ui: &mut Ui, cell: Option<Rect>, f: impl FnOnce(&mut Ui)) {
    let mut head = match press_outside(ui, cell) {
        Some(k) => ui.input_mut(|i| i.events.drain(..k).collect()),
        None => Vec::new(),
    };
    f(ui);
    ui.input_mut(|i| {
        head.append(&mut i.events);
        i.events = head;
    });
}

/// 入力欄を開かずに決める字（[`before_press`] で書き換えが始まったとき）: 決めるキー（Enter・Tab・↑↓）までの字。
/// Esc でやめていれば・変換をとりやめて何も残らなければ None
pub fn typed_at_once(ui: &Ui) -> Option<String> {
    let mut evs = with(ui, |k| {
        k.later = false;
        std::mem::take(&mut k.waiting)
    });
    let key = |e: &Event, keys: &[egui::Key]| matches!(e, Event::Key { key, pressed: true, .. } if keys.contains(key));
    use egui::Key::{ArrowDown, ArrowUp, Enter, Escape, Tab};
    let end = |e: &Event| key(e, &[Enter, Tab, ArrowUp, ArrowDown, Escape]);
    if let Some(n) = evs.iter().position(end) {
        if key(&evs[n], &[Escape]) {
            return None;
        }
        evs.truncate(n);
    }
    let mut text = String::new();
    unread(&mut text, &evs);
    (!text.is_empty() || dropped_at(&evs, false).0.is_none()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::{dropped_at, unread};
    use egui::{Event, ImeEvent};

    #[test]
    fn letters_the_editor_did_not_take() {
        let pre = |t: &str| {
            Event::Ime(ImeEvent::Preedit {
                text: t.into(),
                active_range_chars: None,
            })
        };
        let run = |evs: &[Event]| {
            let mut s = String::new();
            unread(&mut s, evs);
            s
        };
        let (t, c) = (
            |t: &str| Event::Text(t.into()),
            |t: &str| Event::Ime(ImeEvent::Commit(t.into())),
        );
        assert_eq!(run(&[t("1"), c("2"), t(".5")]), "12.5");
        assert_eq!(run(&[pre("に"), pre("にほ"), pre(""), c("日本")]), "日本");
        assert_eq!(run(&[t("a"), pre("に"), pre("にほ")]), "aにほ");
    }
    #[test]
    fn a_composition_is_dropped_only_when_no_text_follows() {
        let pre = |t: &str| {
            Event::Ime(ImeEvent::Preedit {
                text: t.into(),
                active_range_chars: None,
            })
        };
        let c = |t: &str| Event::Ime(ImeEvent::Commit(t.into()));
        assert_eq!(dropped_at(&[pre("２"), pre("")], false), (Some(1), false));
        assert_eq!(dropped_at(&[c("")], true), (Some(0), false));
        assert_eq!(dropped_at(&[pre(""), pre("２")], true), (None, true));
        assert_eq!(dropped_at(&[pre(""), c("２")], true), (None, false));
        assert_eq!(dropped_at(&[pre("")], false), (None, false));
        let typed = [pre(""), Event::Text("2".into())];
        assert_eq!(dropped_at(&typed, true), (None, false));
    }
}
