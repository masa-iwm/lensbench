//! 表の部品（[`super`]）のキー操作（表を押した後、書き換え中でないとき）

use egui::{Key, Ui};

use lensbench_gui_base::num::nudge;

use super::super::mods::of_key;
use super::{paste, step, Out, SheetState};
use lensbench_gui_base::sheet::{deleting, Deleting, Kind, Sheet};

/// キー（表をクリックした後、書き換え中でないとき）。Tab を使ったら true
pub(super) fn keys(ui: &mut Ui, st: &mut SheetState, sh: &dyn Sheet, out: &mut Out) -> bool {
    let tab = keys_inner(ui, st, sh, out);
    tab && st.cur.is_some()
}

fn keys_inner(ui: &mut Ui, st: &mut SheetState, sh: &dyn Sheet, out: &mut Out) -> bool {
    let (n, m) = (sh.rows(), sh.cols());
    // Ctrl+A は取る（どのパネルでも効く「次の状態」に渡さない）
    // （Ctrl+Shift+A は「前の状態」なので取らない）
    let all = ui.input_mut(|i| {
        !of_key(i, &[Key::A]).shift && i.consume_key(egui::Modifiers::COMMAND, Key::A)
    });
    // 打ち込めるセルを選んでいる間は IME をつないでおく。打った字は空の入力欄に渡す
    let types = |(r, c): (usize, usize)| {
        if r < n {
            c < m && !matches!(sh.cell(r, c).kind, Kind::Bool)
        } else {
            sh.new_row(false).is_some()
        }
    };
    let at = out.cur_rect.or(out.view).unwrap_or(ui.max_rect());
    let at = st.cur.is_some_and(types).then_some(at);
    let typed = super::super::cell_ime::wait(ui, at, false).then(String::new);
    let ev = ui.input(|i| {
        // 下で読むキーを足したら、ここにも足す（抜けると、押したときの Shift・Ctrl が見えない）
        let mods = of_key(
            i,
            &[
                Key::ArrowUp,
                Key::ArrowDown,
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::PageUp,
                Key::PageDown,
                Key::Tab,
                Key::Home,
                Key::End,
                Key::Delete,
                Key::Space,
            ],
        );
        let copy = i
            .events
            .iter()
            .any(|e| matches!(e, egui::Event::Copy | egui::Event::Cut));
        let paste = i.events.iter().find_map(|e| match e {
            egui::Event::Paste(t) => Some(t.clone()),
            _ => None,
        });
        let insert = i.events.iter().any(|e| {
            matches!(e, egui::Event::Key { key: Key::Insert, pressed: true, modifiers, .. } if !modifiers.shift)
        });
        // PageUp/PageDown は Alt+↑↓ の 10 倍（数を増減する）
        let (pg_up, pg_dn) = (i.key_pressed(Key::PageUp), i.key_pressed(Key::PageDown));
        Keys {
            up: i.key_pressed(Key::ArrowUp) || pg_up,
            down: i.key_pressed(Key::ArrowDown) || pg_dn,
            left: i.key_pressed(Key::ArrowLeft),
            right: i.key_pressed(Key::ArrowRight),
            tab: i.key_pressed(Key::Tab),
            home: i.key_pressed(Key::Home),
            end: i.key_pressed(Key::End),
            enter: i.key_pressed(Key::Enter),
            f2: i.key_pressed(Key::F2),
            del: i.key_pressed(Key::Delete),
            back: i.key_pressed(Key::Backspace),
            space: i.key_pressed(Key::Space),
            dup: of_key(i, &[Key::D]).command && i.key_pressed(Key::D),
            all: false,
            esc: i.key_pressed(Key::Escape),
            shift: mods.shift,
            command: mods.command,
            alt: mods.alt || pg_up || pg_dn,
            page: pg_up || pg_dn,
            ctrl: mods.ctrl,
            typed,
            copy,
            paste,
            insert,
        }
    });
    let ev = Keys { all, ..ev };
    out.copy |= ev.copy;
    if ev.esc {
        st.anchor = None;
        st.active.release();
        return ev.tab;
    }
    if ev.insert {
        out.insert = Some(st.cur.map_or(n, |x| x.0.min(n)));
        return ev.tab;
    }
    let ghost = sh.new_row(false).is_some();
    if let Some((r, _)) = st.cur.filter(|x| x.0 >= n) {
        // 最後の空の行: ↑ で表へ、打つ・Enter・F2 で書き始める（書いた値の行を足す）
        if ev.up && n > 0 {
            st.cur = Some((n - 1, 0));
            st.reveal = true;
        } else if ev.enter || ev.f2 || ev.typed.is_some() || ev.space {
            out.start = Some((r, 0, ev.typed));
        }
        return ev.tab;
    }
    if n == 0 || m == 0 {
        return ev.tab;
    }
    let (r, c) = st.cur.unwrap_or((0, 0));
    if st.cur.is_none() {
        if ev.up || ev.down || ev.left || ev.right || ev.tab {
            st.cur = Some((0, 0));
        }
        return ev.tab;
    }
    // 最後の行から ↓ で空の行へ
    if ev.down && !ev.shift && !ev.alt && !ev.command && r + 1 == n && ghost {
        st.anchor = None;
        st.cur = Some((n, 0));
        st.reveal = true;
        return ev.tab;
    }
    if ev.all {
        st.select_all(n, m);
        return ev.tab;
    }
    // Shift+Space: 選んだセルの行の全体を選ぶ
    if ev.space && ev.shift {
        st.select_rows(st.origin().map(|a| a.0), r, m);
        return ev.tab;
    }
    // Ctrl+Shift+↑↓: 選んだ行を上下へ動かす
    if ev.command && ev.shift && !ev.page && (ev.up || ev.down) {
        out.shift = st.op_rows(n, m).map(|s| (s, if ev.up { -1 } else { 1 }));
        return ev.tab;
    }
    if ev.dup {
        out.duplicate = st.op_rows(n, m);
        return ev.tab;
    }
    if ev.del && ev.command {
        out.remove = st.op_rows(n, m);
        return ev.tab;
    }
    // Alt+↑↓・PageUp/PageDown: 数を増減（刻みは widgets::num::key_step）
    if ev.alt && (ev.up || ev.down) {
        let cell = sh.cell(r, c);
        if let (Kind::Num { int }, None) = (&cell.kind, &cell.ro) {
            let d = crate::widgets::num::key_step(
                egui::Modifiers {
                    shift: ev.shift,
                    ctrl: ev.ctrl || ev.command,
                    ..Default::default()
                },
                sh.step(r, c),
            );
            let d = if ev.page {
                d * lensbench_gui_base::num::PAGE
            } else {
                d
            };
            let x = cell.text.trim().parse::<f64>().unwrap_or(0.0);
            let v = nudge(x, if ev.up { d } else { -d }, *int);
            out.set.push((r, c, lensbench_core::text::fmt_num(v)));
        }
        return ev.tab;
    }
    let mut to = None;
    if ev.up && r > 0 {
        to = Some((r - 1, c));
    } else if ev.down && r + 1 < n {
        to = Some((r + 1, c));
    } else if ev.left && c > 0 {
        to = Some((r, c - 1));
    } else if ev.right && c + 1 < m {
        to = Some((r, c + 1));
    } else if ev.tab {
        to = Some(step(r, c, if ev.shift { -1 } else { 1 }, n, m));
    } else if ev.home {
        to = Some((if ev.command { 0 } else { r }, 0));
    } else if ev.end {
        to = Some((if ev.command { n - 1 } else { r }, m - 1));
    }
    if let Some(t) = to {
        // Shift+矢印で範囲を広げる（Shift+Tab は前のセルへ移るだけ）
        if ev.shift && (ev.up || ev.down || ev.left || ev.right) {
            st.anchor = st.origin();
        } else {
            st.anchor = None;
        }
        st.cur = Some(t);
        st.reveal = true;
        return ev.tab;
    }
    if let Some(t) = ev.paste {
        paste(st, sh, out, t);
        return ev.tab;
    }
    let cell = sh.cell(r, c);
    if ev.del {
        // 行の全体を選んでいれば行を、でなければ中身を消す
        let what = st.sel().map(|sel| deleting(sh, sel, st.whole_rows(m)));
        match what {
            Some(Deleting::Rows(rows)) => out.remove = Some(rows),
            Some(Deleting::Cells(v)) => {
                let empty = v.into_iter().map(|(r, c)| (r, c, String::new()));
                out.set.extend(empty);
            }
            None => {}
        }
        return ev.tab;
    }
    if ev.space && cell.kind == Kind::Bool && cell.ro.is_none() {
        // 範囲を選んでいれば、範囲のチェックを全部同じに
        out.tick = Some((r, c, cell.text != "true"));
        return ev.tab;
    }
    let back = ev.back && cell.kind != Kind::Bool;
    if ev.enter || ev.f2 || ev.typed.is_some() || ev.space || back {
        // Backspace は空の入力欄から（表計算と同じ。Enter で決めると空になる）
        let text = ev.typed.or(back.then(String::new));
        out.start = Some((r, c, text));
    }
    ev.tab
}

struct Keys {
    /// PageUp/PageDown（up・down・alt も立てる）
    page: bool,
    up: bool,
    down: bool,
    left: bool,
    right: bool,
    tab: bool,
    home: bool,
    end: bool,
    enter: bool,
    f2: bool,
    del: bool,
    back: bool,
    space: bool,
    dup: bool,
    all: bool,
    esc: bool,
    shift: bool,
    command: bool,
    alt: bool,
    ctrl: bool,
    typed: Option<String>,
    copy: bool,
    paste: Option<String>,
    insert: bool,
}
