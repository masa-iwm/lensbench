//! 表の部品を egui の 1 フレームずつ回して確かめる（キー・クリック・ドラッグ）

use super::*;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect};
use lensbench_gui_base::choices::completion;

/// 表の行の間隔（行の高さ＋上下のセルの余白。試験は既定の見た目で回す）
const PITCH: f32 = ROW_H + 2.0 * 2.0;
/// セルの左右の余白（既定の見た目）
const MX: f32 = 4.0;

/// 2 列（文字・数）の表。名前が keep の行は消せない。.1 なら最後の空の行を出し、列を見出しのドラッグで動かせる
#[derive(Default)]
struct Rows(Vec<[String; 2]>, bool);

impl Sheet for Rows {
    fn rows(&self) -> usize {
        self.0.len()
    }
    fn cols(&self) -> usize {
        2
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        ["Name", "Value"][col].into()
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let t = self.0[row][col].clone();
        if col == 1 {
            Cell::num(t)
        } else {
            Cell::text(t)
        }
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        if col == 1 && !text.is_empty() && text.parse::<f64>().is_err() {
            return Err("not a number".into());
        }
        self.0[row][col] = text.into();
        Ok(())
    }
    fn insert(&mut self, at: usize) -> bool {
        self.0.insert(at, Default::default());
        true
    }
    fn remove(&mut self, rows: RangeInclusive<usize>) -> Result<(), String> {
        if self.0[rows.clone()].iter().any(|r| r[0] == "keep") {
            return Err("kept".into());
        }
        self.0.drain(rows);
        Ok(())
    }
    fn swap(&mut self, a: usize) -> bool {
        self.0.swap(a, a + 1);
        true
    }
    fn new_row(&self, _full: bool) -> Option<Cell> {
        self.1.then(|| Cell::text(""))
    }
    fn key_col(&self) -> Option<usize> {
        Some(0)
    }
    fn can_move_col(&self, _col: usize) -> bool {
        self.1
    }
    fn move_col(&mut self, from: usize, to: usize) -> bool {
        for r in &mut self.0 {
            r.swap(from, to);
        }
        from != to
    }
}

#[path = "sheet_mods_tests.rs"]
mod mods_tests;

struct Bench {
    ctx: egui::Context,
    t: f64,
    st: SheetState,
    rows: Rows,
    changed: bool,
    /// 表を縦のスクロールの中に置く（パネルの中の表）。Some ならその縦のずれ
    scroll: Option<f32>,
    /// 最後にクリップボードへ写した字
    copied: Option<String>,
    /// 窓の幅
    width: f32,
    /// 最後のフレームで見える所に描いた字
    seen: Vec<String>,
}

impl Bench {
    fn new(n: usize) -> Bench {
        Bench {
            ctx: egui::Context::default(),
            t: 0.0,
            st: SheetState::default(),
            rows: Rows(
                (0..n)
                    .map(|i| [format!("v{i}"), format!("{}", i as f64 + 0.5)])
                    .collect(),
                false,
            ),
            changed: false,
            scroll: None,
            copied: None,
            width: 600.0,
            seen: Vec::new(),
        }
    }

    fn frame_mods(&mut self, events: Vec<Event>, mods: Modifiers) {
        self.t += 0.05;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(self.width, 400.0),
            )),
            time: Some(self.t),
            // egui 0.37 から修飾キーは RawInput の欄でなく出来事で渡す
            events: std::iter::once(egui::Event::ModifiersChanged(mods))
                .chain(events)
                .collect(),
            ..Default::default()
        };
        let (st, rows, ch) = (&mut self.st, &mut self.rows, &mut self.changed);
        let scroll = &mut self.scroll;
        let full = self.ctx.run_ui(raw, |root| {
            egui::CentralPanel::default().show(root, |ui| match scroll {
                None => *ch |= show(ui, "t", st, rows),
                Some(y) => {
                    let out =
                        egui::ScrollArea::vertical().show(ui, |ui| *ch |= show(ui, "t", st, rows));
                    *y = out.state.clamped_offset().y;
                }
            });
        });
        self.seen = (full.shapes.iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if s.clip_rect.contains(t.pos) => {
                    Some(t.galley.text().to_string())
                }
                _ => None,
            })
            .collect();
        for c in full.platform_output.commands {
            if let egui::OutputCommand::CopyText(t) = c {
                self.copied = Some(t);
            }
        }
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.frame_mods(events, Modifiers::NONE);
    }

    /// セルを AccessKit の名前で探した中心
    fn cell_pos(&self, r: usize, col: &str) -> Pos2 {
        // 列の位置: 番号の列 26 と各列の初めの幅 70（間の余白は小さいので真ん中を狙う）
        let x = 8.0 + 26.0 + if col == "Name" { 35.0 } else { 70.0 + 45.0 };
        let y = 8.0 + PITCH * (r as f32 + 1.5);
        Pos2::new(x, y)
    }

    fn click(&mut self, p: Pos2) {
        self.t += 1.0;
        self.frame(vec![Event::PointerMoved(p)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.frame(vec![]);
    }

    fn key_mods(&mut self, k: Key, mods: Modifiers) {
        self.frame_mods(
            vec![Event::Key {
                key: k,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: mods,
            }],
            mods,
        );
        self.frame(vec![]);
    }

    fn key(&mut self, k: Key) {
        self.key_mods(k, Modifiers::NONE);
    }

    fn text(&mut self, t: &str) {
        self.frame(vec![Event::Text(t.into())]);
        self.frame(vec![]);
    }
}

/// クリックで選び、矢印で移る
#[test]
fn click_and_arrows() {
    let mut b = Bench::new(3);
    b.frame(vec![]);
    b.click(b.cell_pos(0, "Name"));
    assert_eq!(b.st.cur(), Some((0, 0)));
    b.key(Key::ArrowDown);
    b.key(Key::ArrowRight);
    assert_eq!(b.st.cur(), Some((1, 1)));
    // Tab は行の端で次の行へ
    b.key(Key::Tab);
    assert_eq!(b.st.cur(), Some((2, 0)));
}

/// パネルのスクロールの中の長い表で、矢印・Ctrl+End で動いた先のセルが見える所までスクロールする
#[test]
fn arrows_scroll_to_the_current_cell() {
    let mut b = Bench::new(60);
    b.scroll = Some(0.0);
    b.frame(vec![]);
    b.click(b.cell_pos(0, "Name"));
    for _ in 0..30 {
        b.key(Key::ArrowDown);
    }
    for _ in 0..100 {
        b.frame(vec![]);
    }
    assert_eq!(b.st.cur(), Some((30, 0)));
    let y = b.scroll.unwrap();
    // 行 30 の下端（見出しを含む）が 400 の窓に入るだけ動いている
    let bottom = 8.0 + PITCH * 32.0;
    assert!(y >= bottom - 400.0 && y < bottom, "offset {y}");
    b.key_mods(Key::End, Modifiers::COMMAND);
    assert_eq!(b.st.cur(), Some((59, 1)));
    b.frame(vec![]);
    assert!(b.scroll.unwrap() > y, "Ctrl+End did not scroll");
    b.key_mods(Key::Home, Modifiers::COMMAND);
    for _ in 0..100 {
        b.frame(vec![]);
    }
    assert!(
        b.scroll.unwrap() < 8.0 + PITCH * 2.0,
        "Ctrl+Home: offset {:?}",
        b.scroll
    );
}

/// 列が窓に入りきらない表で、矢印で動いた先の列が見える所まで横へ送る
#[test]
fn arrows_scroll_sideways_to_the_current_cell() {
    let mut b = Bench::new(3);
    b.width = 110.0;
    b.frame(vec![]);
    b.click(b.cell_pos(0, "Name"));
    let sees = |b: &Bench, t: &str| b.seen.iter().any(|s| s == t);
    assert!(sees(&b, "v0") && !sees(&b, "0.5"), "{:?}", b.seen);
    b.key(Key::ArrowRight);
    for _ in 0..3 {
        b.frame(vec![]);
    }
    assert_eq!(b.st.cur(), Some((0, 1)));
    assert!(sees(&b, "0.5"), "{:?}", b.seen);
    b.key(Key::ArrowLeft);
    for _ in 0..3 {
        b.frame(vec![]);
    }
    assert!(sees(&b, "v0"), "{:?}", b.seen);
}

/// 右の列まで送って行の名前の列が隠れても、名前は左端に見えたまま。押すとその行の名前のセルへ戻る
#[test]
fn row_names_stay_when_scrolled_sideways() {
    let mut b = Bench::new(3);
    b.width = 110.0;
    b.frame(vec![]);
    b.click(b.cell_pos(0, "Name"));
    b.key(Key::ArrowRight);
    for _ in 0..3 {
        b.frame(vec![]);
    }
    assert_eq!(b.st.cur(), Some((0, 1)));
    for t in ["0.5", "v0", "v1", "v2", "Name"] {
        assert!(b.seen.iter().any(|s| s == t), "{t}: {:?}", b.seen);
    }
}

/// 打った文字から書き始め、Enter で確定（数でなければ理由を出して書き換えを続ける）
#[test]
fn type_and_commit() {
    let mut b = Bench::new(2);
    b.frame(vec![]);
    b.click(b.cell_pos(1, "Value"));
    b.text("7");
    assert!(b.st.editing());
    b.text(".25");
    b.key(Key::Enter);
    assert!(!b.st.editing());
    assert_eq!(b.rows.0[1][1], "7.25");
    assert!(b.changed);
    // 誤り
    b.text("x");
    b.key(Key::Enter);
    assert!(b.st.editing());
    assert_eq!(b.rows.0[1][1], "7.25");
    b.key(Key::Escape);
    assert!(!b.st.editing());
}

/// ↓ で確定して下のセルへ
#[test]
fn arrow_commits_and_moves() {
    let mut b = Bench::new(3);
    b.frame(vec![]);
    b.click(b.cell_pos(0, "Name"));
    b.key(Key::F2);
    assert!(b.st.editing());
    b.text("z");
    b.key(Key::ArrowDown);
    assert!(!b.st.editing());
    assert_eq!(b.st.cur(), Some((1, 0)));
}

/// Backspace は空の入力欄を開く: Enter で空に、Esc で元のまま、続けて打てばその字に
#[test]
fn backspace_starts_from_an_empty_cell() {
    let mut b = Bench::new(3);
    b.frame(vec![]);
    let was = b.rows.0[1][1].clone();
    assert!(!was.is_empty());
    b.click(b.cell_pos(1, "Value"));
    b.key_mods(Key::A, Modifiers::COMMAND);
    b.key(Key::Backspace);
    assert!(b.st.editing());
    b.key(Key::Escape);
    assert_eq!(b.rows.0[1][1], was);
    b.key(Key::Backspace);
    b.key(Key::Enter);
    assert!(!b.st.editing());
    assert_eq!(b.rows.0[1][1], "");
    b.click(b.cell_pos(2, "Value"));
    b.key(Key::Backspace);
    b.frame(vec![]);
    b.text("7");
    b.key(Key::Enter);
    assert_eq!(b.rows.0[2][1], "7");
}

/// Delete で空に、Insert で行を足し、Ctrl+Delete で消す
#[test]
fn delete_insert_remove() {
    let mut b = Bench::new(3);
    b.frame(vec![]);
    b.click(b.cell_pos(1, "Name"));
    b.key(Key::Delete);
    assert_eq!(b.rows.0[1][0], "");
    b.key(Key::Insert);
    assert_eq!(b.rows.0.len(), 4);
    assert_eq!(b.rows.0[1], [String::new(), String::new()]);
    b.key_mods(Key::Delete, Modifiers::COMMAND);
    assert_eq!(b.rows.0.len(), 3);
    assert_eq!(b.rows.0[2][0], "v2");
}

/// Alt+↑↓ で数を 0.1 ずつ（Shift で 1）、PageUp/PageDown はその 10 倍
#[test]
fn alt_arrows_nudge() {
    let mut b = Bench::new(2);
    b.frame(vec![]);
    b.click(b.cell_pos(0, "Value"));
    b.key_mods(Key::ArrowUp, Modifiers::ALT);
    assert_eq!(b.rows.0[0][1], "0.6");
    b.key_mods(
        Key::ArrowDown,
        Modifiers {
            alt: true,
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(b.rows.0[0][1], "-0.4");
    b.key_mods(Key::PageUp, Modifiers::NONE);
    assert_eq!(b.rows.0[0][1], "0.6");
    b.key_mods(Key::PageDown, Modifiers::COMMAND);
    assert_eq!(b.rows.0[0][1], "0.5");
    // Ctrl+Shift+PageUp は行の移動にならず、Shift が勝って 10
    b.key_mods(
        Key::PageUp,
        Modifiers {
            command: true,
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(b.rows.0[0][1], "10.5");
    assert_eq!(b.st.cur(), Some((0, 1)));
}

/// 貼り付けはタブ区切りで右下へ、足りない行は足す
#[test]
fn paste_grows() {
    let mut b = Bench::new(1);
    b.frame(vec![]);
    b.click(b.cell_pos(0, "Name"));
    b.frame(vec![Event::Paste("a\t1\nb\t2\n".into())]);
    b.frame(vec![]);
    assert_eq!(b.rows.0.len(), 2);
    assert_eq!(b.rows.0[1], ["b".to_string(), "2".to_string()]);
}

/// Alt+ドラッグで数が変わる
#[test]
fn alt_drag_changes_number() {
    let mut b = Bench::new(1);
    b.frame(vec![]);
    let p = b.cell_pos(0, "Value");
    let alt = Modifiers::ALT;
    b.frame_mods(vec![Event::PointerMoved(p)], alt);
    b.frame_mods(
        vec![Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: alt,
        }],
        alt,
    );
    for k in 1..=5 {
        b.frame_mods(
            vec![Event::PointerMoved(p + egui::vec2(10.0 * k as f32, 0.0))],
            alt,
        );
    }
    b.frame_mods(
        vec![Event::PointerButton {
            pos: p + egui::vec2(50.0, 0.0),
            button: PointerButton::Primary,
            pressed: false,
            modifiers: alt,
        }],
        alt,
    );
    let v: f64 = b.rows.0[0][1].parse().unwrap();
    assert!(v > 0.5, "{v}");
}

/// Ctrl+D で今の行の写しを下に挿入する
#[test]
fn duplicate_row() {
    let mut b = Bench::new(2);
    b.frame(vec![]);
    b.click(b.cell_pos(0, "Value"));
    b.key_mods(Key::D, Modifiers::COMMAND);
    assert_eq!(b.rows.0.len(), 3);
    assert_eq!(b.rows.0[1], b.rows.0[0]);
    assert_eq!(b.rows.0[2][0], "v1");
    assert_eq!(b.st.cur(), Some((1, 1)));
}

/// Ctrl+Shift+↑↓ で今の行を上下へ動かす（今のセルも付いていく）
#[test]
fn move_rows() {
    let mut b = Bench::new(3);
    b.frame(vec![]);
    b.click(b.cell_pos(0, "Name"));
    let cs = Modifiers {
        command: true,
        ctrl: true,
        shift: true,
        ..Default::default()
    };
    b.key_mods(Key::ArrowDown, cs);
    assert_eq!(b.rows.0[1][0], "v0");
    assert_eq!(b.st.cur(), Some((1, 0)));
    b.key_mods(Key::ArrowDown, cs);
    assert_eq!(b.rows.0[2][0], "v0");
    // 最後の行はそれ以上動かない
    b.key_mods(Key::ArrowDown, cs);
    assert_eq!(b.rows.0[2][0], "v0");
    b.key_mods(Key::ArrowUp, cs);
    assert_eq!(b.rows.0[1][0], "v0");
}

/// Shift+矢印で四角に広げ、コピーは範囲、Delete は範囲を空に
#[test]
fn range_select_copy_delete() {
    let mut b = Bench::new(3);
    b.frame(vec![]);
    b.click(b.cell_pos(0, "Name"));
    let sh = Modifiers::SHIFT;
    b.key_mods(Key::ArrowDown, sh);
    b.key_mods(Key::ArrowRight, sh);
    assert_eq!(b.st.selection(), Some((0..=1, 0..=1)));
    b.key(Key::Delete);
    assert_eq!(b.rows.0[0], [String::new(), String::new()]);
    assert_eq!(b.rows.0[1], [String::new(), String::new()]);
    assert_eq!(b.rows.0[2][0], "v2");
}

/// 1 つの値を範囲に貼ると範囲を埋める
#[test]
fn paste_fills_range() {
    let mut b = Bench::new(3);
    b.frame(vec![]);
    b.click(b.cell_pos(0, "Value"));
    b.key_mods(Key::ArrowDown, Modifiers::SHIFT);
    b.key_mods(Key::ArrowDown, Modifiers::SHIFT);
    b.frame(vec![Event::Paste("9\n".into())]);
    b.frame(vec![]);
    for r in 0..3 {
        assert_eq!(b.rows.0[r][1], "9");
    }
    assert_eq!(b.rows.0[1][0], "v1");
}

/// 行の番号で行全体、列の見出しで列全体、Ctrl+A で表全体
#[test]
fn select_rows_cols_all() {
    let mut b = Bench::new(3);
    b.frame(vec![]);
    let num = |r: usize| Pos2::new(8.0 + 10.0, 8.0 + PITCH * (r as f32 + 1.5));
    b.click(num(1));
    assert_eq!(b.st.selection(), Some((1..=1, 0..=1)));
    let head = Pos2::new(8.0 + 26.0 + 70.0 + 45.0, 8.0 + PITCH * 0.5);
    b.click(head);
    assert_eq!(b.st.selection(), Some((0..=2, 1..=1)));
    b.key_mods(Key::A, Modifiers::COMMAND);
    assert_eq!(b.st.selection(), Some((0..=2, 0..=1)));
    // 表全体を選んで Ctrl+Delete で全部の行を消す
    b.key_mods(Key::Delete, Modifiers::COMMAND);
    assert!(b.rows.0.is_empty());
}

#[test]
fn completion_is_prefix() {
    let items: Vec<(String, String)> = ["trax", "tray", "x"]
        .iter()
        .map(|s| (s.to_string(), String::new()))
        .collect();
    assert_eq!(completion(&items, "TR").as_deref(), Some("trax"));
    assert_eq!(completion(&items, "x"), None);
    assert_eq!(completion(&items, ""), None);
    // 同じ名前の候補があれば伸ばさない
    let items: Vec<(String, String)> = ["lens10", "lens1"]
        .iter()
        .map(|s| (s.to_string(), String::new()))
        .collect();
    assert_eq!(completion(&items, "LENS1"), None);
    assert_eq!(completion(&items, "len").as_deref(), Some("lens10"));
}

/// 候補の 1 列の表
struct Pick(Vec<String>);

impl Sheet for Pick {
    fn rows(&self) -> usize {
        self.0.len()
    }
    fn cols(&self) -> usize {
        1
    }
    fn header(&self, _col: usize, _cur: Option<usize>) -> String {
        "Lens".into()
    }
    fn cell(&self, row: usize, _col: usize) -> Cell {
        let items = ["lens10", "lens1", "trax"]
            .iter()
            .map(|s| (s.to_string(), String::new()))
            .collect();
        Cell::list(self.0[row].clone(), items, true)
    }
    fn set(&mut self, row: usize, _col: usize, text: &str) -> Result<(), String> {
        self.0[row] = text.into();
        Ok(())
    }
}

/// 打つたびに補い（1 文字おきにならない）、同じ名前の候補があれば長い候補に伸ばさない
#[test]
fn typing_completes_each_char() {
    let ctx = egui::Context::default();
    let mut st = SheetState::default();
    let mut sh = Pick(vec![String::new()]);
    st.select(0, 0);
    let mut t = 0.0;
    let mut run = |st: &mut SheetState, sh: &mut Pick, events: Vec<Event>| {
        t += 0.05;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(600.0, 400.0))),
            time: Some(t),
            events,
            ..Default::default()
        };
        let _ = ctx.run_ui(raw, |root| {
            egui::CentralPanel::default().show(root, |ui| {
                show(ui, "p", st, sh);
            });
        });
    };
    let key = |k: Key| Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    run(&mut st, &mut sh, vec![]);
    for (typed, want) in [("t", "trax"), ("r", "trax")] {
        run(&mut st, &mut sh, vec![Event::Text(typed.into())]);
        // 入力欄を開くフレームの次に字が入る
        run(&mut st, &mut sh, vec![]);
        run(&mut st, &mut sh, vec![]);
        assert_eq!(st.edit.as_ref().unwrap().text, want, "{typed}");
    }
    run(&mut st, &mut sh, vec![key(Key::Escape)]);
    run(&mut st, &mut sh, vec![]);
    for c in ["l", "e", "n", "s", "1"] {
        run(&mut st, &mut sh, vec![Event::Text(c.into())]);
        run(&mut st, &mut sh, vec![]);
    }
    run(&mut st, &mut sh, vec![key(Key::Enter)]);
    run(&mut st, &mut sh, vec![]);
    assert_eq!(sh.0[0], "lens1");
}

/// Alt なしのドラッグは範囲を選ぶ（数は変えない）
#[test]
fn drag_selects_range() {
    let mut b = Bench::new(3);
    b.frame(vec![]);
    let (p, q) = (b.cell_pos(0, "Name"), b.cell_pos(2, "Value"));
    b.frame(vec![Event::PointerMoved(p)]);
    b.frame(vec![Event::PointerButton {
        pos: p,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    }]);
    for k in 1..=6 {
        let t = k as f32 / 6.0;
        b.frame(vec![Event::PointerMoved(p + (q - p) * t)]);
    }
    b.frame(vec![Event::PointerButton {
        pos: q,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    }]);
    b.frame(vec![]);
    assert_eq!(b.st.selection(), Some((0..=2, 0..=1)));
    assert_eq!(b.rows.0[2][1], "2.5");
    assert!(!b.changed);
}

/// 速いドラッグ: 押下か離したのが動きと同じフレームに届いても、押した所から離した所までを選ぶ（向きによらない）
#[test]
fn fast_drag_keeps_both_ends() {
    let num = |r: usize| Pos2::new(20.0, 8.0 + PITCH * (r as f32 + 1.5));
    for up in [false, true] {
        for numbers in [false, true] {
            // 1 つのフレームに入れる出来事の数
            for split in [&[1, 2, 1][..], &[2, 1, 1], &[1, 1, 2], &[1, 1, 1, 1]] {
                let mut b = Bench::new(4);
                b.frame(vec![]);
                let (mut p, mut q) = match numbers {
                    true => (num(0), num(3)),
                    false => (b.cell_pos(0, "Name"), b.cell_pos(3, "Value")),
                };
                if up {
                    std::mem::swap(&mut p, &mut q);
                }
                let button = |pos, pressed| Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                let half = p + (q - p) * 0.5;
                let mut events = vec![
                    button(p, true),
                    Event::PointerMoved(half),
                    Event::PointerMoved(q),
                    button(q, false),
                ]
                .into_iter();
                b.frame(vec![Event::PointerMoved(p)]);
                for n in split {
                    b.frame(events.by_ref().take(*n).collect());
                }
                b.frame(vec![]);
                let what = format!("up {up}, numbers {numbers}, {split:?}");
                assert_eq!(b.st.selection(), Some((0..=3, 0..=1)), "{what}");
                assert!(!b.changed);
                // 離した後の動きでは変わらない
                b.frame(vec![Event::PointerMoved(half)]);
                assert_eq!(b.st.selection(), Some((0..=3, 0..=1)), "{what}");
            }
        }
    }
}

/// 範囲を選んで離したすぐ次のフレームに、表の外を押して表の上へ引いても、範囲は変わらない
#[test]
fn a_press_right_after_a_drag_starts_over() {
    let num = |r: usize| Pos2::new(20.0, 8.0 + PITCH * (r as f32 + 1.5));
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for numbers in [false, true] {
        let mut b = Bench::new(4);
        b.frame(vec![]);
        let at: Vec<Pos2> = (0..4)
            .map(|r| match numbers {
                true => num(r),
                false => b.cell_pos(r, "Name"),
            })
            .collect();
        b.frame(vec![Event::PointerMoved(at[0])]);
        b.frame(vec![button(at[0], true)]);
        b.frame(vec![Event::PointerMoved(at[0] + (at[1] - at[0]) * 0.5)]);
        b.frame(vec![Event::PointerMoved(at[1])]);
        b.frame(vec![button(at[1], false)]);
        let was = b.st.selection();
        assert_eq!(was.as_ref().map(|s| s.0.clone()), Some(0..=1));
        let out = Pos2::new(400.0, 300.0);
        b.frame(vec![Event::PointerMoved(out), button(out, true)]);
        b.frame(vec![Event::PointerMoved(at[3])]);
        b.frame(vec![button(at[3], false)]);
        b.frame(vec![]);
        assert_eq!(b.st.selection(), was, "numbers {numbers}");
    }
}

/// 候補のあるセルの右の ▼ を押すと候補の一覧で書き始める
#[test]
fn arrow_opens_choices() {
    let ctx = egui::Context::default();
    let mut st = SheetState::default();
    let mut sh = Pick(vec!["trax".into()]);
    let mut t = 0.0;
    let mut run = |st: &mut SheetState, sh: &mut Pick, events: Vec<Event>| {
        t += 0.3;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(600.0, 400.0))),
            time: Some(t),
            events,
            ..Default::default()
        };
        let _ = ctx.run_ui(raw, |root| {
            egui::CentralPanel::default().show(root, |ui| {
                show(ui, "p", st, sh);
            });
        });
    };
    run(&mut st, &mut sh, vec![]);
    // ▼ の真ん中: 番号の列（26＋左右の余白。表の左の縁の余白は表の外）の後の列の中身（幅 70）の右端から ARROW_W の半分
    let p = Pos2::new(
        8.0 + (26.0 + 2.0 * MX) + 70.0 - ARROW_W / 2.0,
        8.0 + PITCH * 1.5,
    );
    run(&mut st, &mut sh, vec![Event::PointerMoved(p)]);
    for pressed in [true, false] {
        run(
            &mut st,
            &mut sh,
            vec![Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }],
        );
    }
    run(&mut st, &mut sh, vec![]);
    assert!(st.editing());
    assert_eq!(st.edit.as_ref().unwrap().text, "trax");
}

/// 列だけを選んだときの行の操作は今の行だけ（全部の行を消さない）
#[test]
fn column_selection_row_ops_use_current_row() {
    let mut b = Bench::new(3);
    b.frame(vec![]);
    let head = Pos2::new(8.0 + 26.0 + 70.0 + 45.0, 8.0 + PITCH * 0.5);
    b.click(head);
    assert_eq!(b.st.selection(), Some((0..=2, 1..=1)));
    b.key_mods(Key::Delete, Modifiers::COMMAND);
    assert_eq!(b.rows.0.len(), 2);
    assert_eq!(b.rows.0[0][0], "v1");
}

/// 押して q まで動かして放す
fn drag(b: &mut Bench, p: Pos2, q: Pos2) {
    b.frame(vec![Event::PointerMoved(p)]);
    b.frame(vec![Event::PointerButton {
        pos: p,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    }]);
    for k in 1..=6 {
        let t = k as f32 / 6.0;
        b.frame(vec![Event::PointerMoved(p + (q - p) * t)]);
    }
    b.frame(vec![Event::PointerButton {
        pos: q,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    }]);
    b.frame(vec![]);
}

/// 最後の行から ↓ で空の行へ、打って Enter でその値の行を足す（空のままの Enter は足さない）
#[test]
fn ghost_row_adds() {
    let mut b = Bench::new(2);
    b.rows.1 = true;
    b.frame(vec![]);
    b.click(b.cell_pos(1, "Name"));
    b.key(Key::ArrowDown);
    assert_eq!(b.st.cur(), Some((2, 0)));
    b.key(Key::ArrowRight);
    assert_eq!(b.st.cur(), Some((2, 0)));
    b.key(Key::Enter);
    assert!(b.st.editing());
    b.key(Key::Enter);
    assert!(!b.st.editing());
    assert_eq!(b.rows.0.len(), 2);
    b.text("w");
    b.key(Key::Enter);
    assert_eq!(b.rows.0.len(), 3);
    assert_eq!(b.rows.0[2][0], "w");
    assert!(b.changed);
    // 空の行はクリックでも選べ、↑ で表へ
    let mut b = Bench::new(1);
    b.rows.1 = true;
    b.frame(vec![]);
    b.click(b.cell_pos(1, "Name"));
    assert_eq!(b.st.cur(), Some((1, 0)));
    b.key(Key::ArrowUp);
    assert_eq!(b.st.cur(), Some((0, 0)));
}

/// 選んだ行の番号のドラッグで行を動かし、列の見出しのドラッグで列を動かす
#[test]
fn drag_headers_move() {
    let mut b = Bench::new(3);
    b.rows.1 = true;
    b.frame(vec![]);
    // 選んだ行の番号から
    b.click(num(0));
    drag(&mut b, num(0), num(2));
    let names: Vec<&str> = b.rows.0.iter().map(|r| r[0].as_str()).collect();
    assert_eq!(names, ["v1", "v2", "v0"]);
    assert_eq!(b.st.cur(), Some((2, 0)));
    // 上へ
    drag(&mut b, num(2), num(1));
    let names: Vec<&str> = b.rows.0.iter().map(|r| r[0].as_str()).collect();
    assert_eq!(names, ["v1", "v0", "v2"]);
    let head = |c: &str| Pos2::new(b.cell_pos(0, c).x, 8.0 + PITCH * 0.5);
    let (h0, h1) = (head("Name"), head("Value"));
    drag(&mut b, h0, h1);
    assert_eq!(b.rows.0[0][1], "v1");
    assert_eq!(b.st.selection(), Some((0..=2, 1..=1)));
}

/// 行の番号のセルの真ん中
fn num(r: usize) -> Pos2 {
    Pos2::new(8.0 + 13.0, 8.0 + PITCH * (r as f32 + 1.5))
}

fn names(b: &Bench) -> Vec<&str> {
    b.rows.0.iter().map(|r| r[0].as_str()).collect()
}

/// 選んでいない行の番号のドラッグは、Shift+クリックと同じく続く行を選び、Delete でその行が消える（下から上へも）
#[test]
fn drag_row_numbers_selects_rows() {
    for (from, to) in [(1, 2), (2, 1)] {
        let mut b = Bench::new(4);
        b.frame(vec![]);
        drag(&mut b, num(from), num(to));
        let dragged = (b.st.selection(), b.st.cur());
        assert_eq!(dragged.0, Some((1..=2, 0..=1)));
        assert_eq!(names(&b), ["v0", "v1", "v2", "v3"]);
        b.key(Key::Delete);
        assert_eq!(names(&b), ["v0", "v3"]);
        assert!(b.changed);

        let mut c = Bench::new(4);
        c.frame(vec![]);
        c.click(num(from));
        let press = |pressed| Event::PointerButton {
            pos: num(to),
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::SHIFT,
        };
        c.t += 1.0;
        c.frame_mods(vec![Event::PointerMoved(num(to))], Modifiers::SHIFT);
        c.frame_mods(vec![press(true)], Modifiers::SHIFT);
        c.frame_mods(vec![press(false)], Modifiers::SHIFT);
        assert_eq!((c.st.selection(), c.st.cur()), dragged);
    }
}

/// Shift+Space で行の全体を選ぶと Delete は行を消す（Shift+↓ で広げても）。全部の列に渡るだけのセルの範囲・Ctrl+A なら
/// 中身だけ
#[test]
fn delete_removes_whole_rows_only() {
    let mut b = Bench::new(4);
    b.frame(vec![]);
    b.click(b.cell_pos(1, "Value"));
    b.key_mods(Key::Space, Modifiers::SHIFT);
    b.key_mods(Key::ArrowDown, Modifiers::SHIFT);
    assert_eq!(b.st.selection(), Some((1..=2, 0..=1)));
    b.key(Key::Delete);
    assert_eq!(names(&b), ["v0", "v3"]);

    let mut b = Bench::new(3);
    b.frame(vec![]);
    let (p, q) = (b.cell_pos(0, "Name"), b.cell_pos(1, "Value"));
    drag(&mut b, p, q);
    assert_eq!(b.st.selection(), Some((0..=1, 0..=1)));
    b.key(Key::Delete);
    assert_eq!(names(&b), ["", "", "v2"]);

    // 行の全体を選んだ後にセルを選び直したら、中身だけ
    b.click(num(2));
    let (p, q) = (b.cell_pos(2, "Name"), b.cell_pos(2, "Value"));
    drag(&mut b, p, q);
    b.key(Key::Delete);
    assert_eq!(names(&b), ["", "", ""]);

    let mut b = Bench::new(2);
    b.frame(vec![]);
    b.click(b.cell_pos(0, "Name"));
    b.key_mods(Key::A, Modifiers::COMMAND);
    b.key(Key::Delete);
    assert_eq!(names(&b), ["", ""]);
}

/// 消せない行は、消さずに理由を表の下に出す
#[test]
fn refused_rows_stay_with_the_reason() {
    let mut b = Bench::new(2);
    b.rows.0[1][0] = "keep".into();
    b.frame(vec![]);
    b.click(num(1));
    b.key(Key::Delete);
    assert_eq!(names(&b), ["v0", "keep"]);
    assert_eq!(b.st.note.as_deref(), Some("kept"));
    assert!(!b.changed);
}

/// 行の無い表で最後の空の行を書き始め、何も打たずに ↓・↑・Tab で確定しても落ちない
#[test]
fn empty_table_ghost_keys() {
    for k in [Key::ArrowDown, Key::ArrowUp, Key::Tab] {
        let mut b = Bench::new(0);
        b.rows.1 = true;
        b.frame(vec![]);
        b.click(b.cell_pos(0, "Name"));
        assert_eq!(b.st.cur(), Some((0, 0)));
        b.key(Key::Enter);
        assert!(b.st.editing());
        b.key(k);
        assert!(!b.st.editing(), "{k:?}");
        assert_eq!(b.rows.0.len(), 0);
    }
}

/// 試験の PITCH・MX が egui の既定の表の余白と合っている
#[test]
fn test_geometry_matches_default_table_style() {
    let m = egui::style::TableStyle::default().cell_margin;
    assert_eq!(PITCH, ROW_H + f32::from(m.top) + f32::from(m.bottom));
    assert_eq!(MX, f32::from(m.left));
}

/// 表の中身は表の周りと左を揃える（外の縁の余白は表の外へ出す）。縁にも余白を取ると中身が右へずれ、右端の列が欠ける
#[test]
fn table_contents_line_up_with_the_content_around() {
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    let mut h = egui_kittest::Harness::builder()
        .allow_missing_glyphs()
        .with_size(egui::vec2(400.0, 200.0))
        .build_ui_state(
            |ui, (st, rows): &mut (SheetState, Rows)| {
                ui.label("above");
                show(ui, "t", st, rows);
            },
            (SheetState::default(), Bench::new(2).rows),
        );
    h.run_steps(2);
    let x0 = |n: &str| {
        h.get_by_label(n)
            .accesskit_node()
            .bounding_box()
            .unwrap()
            .x0
    };
    assert!(
        (x0("#") - x0("above")).abs() < 0.5,
        "{} {}",
        x0("#"),
        x0("above")
    );
}

/// Ctrl+A・Ctrl+C は見出しつきで全桁を写し、表計算で並べ替えて貼り戻すと行を名前で合わせる
#[test]
fn copy_table_and_paste_back_by_name() {
    let mut b = Bench::new(3);
    b.rows.0[1][1] = "0.30000000000000004".into();
    b.frame(vec![]);
    b.click(b.cell_pos(0, "Name"));
    b.key_mods(Key::A, Modifiers::COMMAND);
    b.frame(vec![Event::Copy]);
    let t = b.copied.clone().expect("copied");
    assert_eq!(t, "Name\tValue\nv0\t0.5\nv1\t0.30000000000000004\nv2\t2.5");
    // そのまま貼り戻しても何も変えない
    b.changed = false;
    b.click(b.cell_pos(2, "Value"));
    b.frame(vec![Event::Paste(t)]);
    b.frame(vec![]);
    assert!(!b.changed);
    assert!(b.st.pending().is_none());
    // 列と行の並びを変えて直した表を貼ると、名前の行に書く
    b.frame(vec![Event::Paste(
        "Value\tName\r\n7\tv2\r\n0.5\tv0\r\n".into(),
    )]);
    b.frame(vec![]);
    assert_eq!(b.rows.0[2][1], "7");
    assert_eq!(b.rows.0[0][1], "0.5");
    assert_eq!(b.rows.0[2][0], "v2");
}

/// 読めない値があると貼る前に一覧を出し、「残りを貼る」で残りだけ書く
#[test]
fn paste_lists_problems_first() {
    use egui_kittest::kittest::Queryable as _;
    let mut st = SheetState::default();
    st.select(0, 1);
    let mut h = egui_kittest::Harness::builder()
        .allow_missing_glyphs()
        .with_size(egui::vec2(500.0, 300.0))
        .build_ui_state(
            |ui, (st, rows): &mut (SheetState, Rows)| {
                show(ui, "t", st, rows);
            },
            (st, Bench::new(2).rows),
        );
    h.run_steps(2);
    h.event(Event::Paste("x\n9\n".into()));
    h.run_steps(2);
    {
        let (st, rows) = h.state();
        let p = st.pending().expect("pending");
        assert_eq!(p.problems.len(), 1);
        assert_eq!(p.problems[0].value, "x");
        assert_eq!(p.writes, vec![(1, 1, "9".to_string())]);
        assert_eq!(rows.0[1][1], "1.5");
    }
    h.get_by_label("Paste the other 1").click();
    h.run_steps(2);
    let (st, rows) = h.state();
    assert!(st.pending().is_none());
    assert_eq!(rows.0[1][1], "9");
    assert_eq!(rows.0[0][1], "0.5");
}

/// 行の名前の列が無い見出しつきの字で行の数が違えば、何も書かずに理由を表の下に出す
#[test]
fn a_shorter_table_tells_why() {
    let mut b = Bench::new(3);
    b.click(b.cell_pos(1, "Value"));
    b.frame(vec![Event::Paste("Value\r\n8\r\n9\r\n".into())]);
    b.changed = false;
    b.frame(vec![]);
    assert!(!b.changed && b.st.pending().is_none());
    let note = b.st.note.as_deref().unwrap_or_default();
    assert!(note.contains("nothing was pasted"), "{note}");
}

/// 開いた CSV を表に渡すと、見出しつきの貼り付けと同じに名前の行へ書く
#[test]
fn delivered_csv_pastes_by_name() {
    let mut b = Bench::new(2);
    b.frame(vec![]);
    deliver_csv(
        egui::Id::unique("t"),
        "\u{feff}Name,Value\r\nv1,\"7\"\r\n".into(),
    );
    b.frame(vec![]);
    b.frame(vec![]);
    assert_eq!(b.rows.0[1][1], "7");
    assert_eq!(b.rows.0[0][1], "0.5");
    assert!(take_file_requests().is_empty());
}

/// 左端が数の表。.0 が値
struct Nums(Vec<String>);

impl Sheet for Nums {
    fn rows(&self) -> usize {
        self.0.len()
    }
    fn cols(&self) -> usize {
        1
    }
    fn header(&self, _col: usize, _cur: Option<usize>) -> String {
        "Value".into()
    }
    fn cell(&self, row: usize, _col: usize) -> Cell {
        Cell::num(&self.0[row])
    }
    fn set(&mut self, row: usize, _col: usize, text: &str) -> Result<(), String> {
        self.0[row] = text.into();
        Ok(())
    }
    fn insert(&mut self, at: usize) -> bool {
        self.0.insert(at, String::new());
        true
    }
    fn new_row(&self, _full: bool) -> Option<Cell> {
        Some(Cell::num(""))
    }
}

/// IME を ON にしたまま打った数は、最後の空の行に書いて行を足すときも半角で入る
#[test]
fn numbers_typed_with_the_ime_add_a_row() {
    let mut sh = Nums(Vec::new());
    let ctx = egui::Context::default();
    let _ = ctx.run_ui(Default::default(), |ui| {
        // 1 フレームに 2 度呼ばれることがある
        sh.0 = vec!["1".into()];
        for (r, t) in [(0, "２"), (sh.rows(), "ー１２。５")] {
            let out = Out {
                commit: Some((r, 0, t.into())),
                ..Default::default()
            };
            assert!(apply(ui, &mut SheetState::default(), &mut sh, out));
        }
    });
    assert_eq!(sh.0, ["2", "-12.5"]);
}

/// 範囲を選んで打ち、Ctrl+Enter で決めると範囲の全部に同じ値（範囲は残る）。ただの Enter は今のセルだけ
#[test]
fn ctrl_enter_fills_range() {
    let mut b = Bench::new(4);
    b.frame(vec![]);
    b.click(b.cell_pos(1, "Value"));
    b.key_mods(Key::ArrowDown, Modifiers::SHIFT);
    b.key_mods(Key::ArrowDown, Modifiers::SHIFT);
    b.text("0.1");
    b.key_mods(Key::Enter, Modifiers::COMMAND);
    b.frame(vec![]);
    let vals = |b: &Bench| b.rows.0.iter().map(|r| r[1].clone()).collect::<Vec<_>>();
    assert_eq!(vals(&b), ["0.5", "0.1", "0.1", "0.1"]);
    assert_eq!(b.st.selection(), Some((1..=3, 1..=1)));
    // 続けて別の値を（全角の数も）
    b.text("２");
    b.key_mods(Key::Enter, Modifiers::COMMAND);
    b.frame(vec![]);
    assert_eq!(vals(&b), ["0.5", "2", "2", "2"]);
    // 読めない値はどこにも書かない
    b.text("x");
    b.key_mods(Key::Enter, Modifiers::COMMAND);
    b.frame(vec![]);
    assert!(b.st.editing());
    b.key(Key::Escape);
    assert_eq!(vals(&b), ["0.5", "2", "2", "2"]);
    b.text("7");
    b.key(Key::Enter);
    b.frame(vec![]);
    assert_eq!(vals(&b), ["0.5", "2", "2", "7"]);
    // 列の見出しで列全体を選んでから
    b.click(b.cell_pos(0, "Value") - egui::vec2(0.0, PITCH));
    b.text("3");
    b.key_mods(Key::Enter, Modifiers::COMMAND);
    b.frame(vec![]);
    assert_eq!(vals(&b), ["3"; 4]);
    assert_eq!(b.rows.0[0][0], "v0");
}

/// 候補だけの列（Set）とチェックの列（On）
struct Sets(Vec<[String; 2]>);

impl Sheet for Sets {
    fn rows(&self) -> usize {
        self.0.len()
    }
    fn cols(&self) -> usize {
        2
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        ["Set", "On"][col].into()
    }
    fn cell(&self, r: usize, c: usize) -> Cell {
        let t = self.0[r][c].clone();
        if c == 1 {
            return Cell::boolean(t == "true");
        }
        let items = ["coarse", "fine", "precise", "exact"].map(|x| (x.into(), String::new()));
        Cell::list(t, items.to_vec(), false).ro((r == 3).then(|| "locked".into()))
    }
    fn set(&mut self, r: usize, c: usize, text: &str) -> Result<(), String> {
        self.0[r][c] = text.into();
        Ok(())
    }
}

/// 範囲の中の ▼ で開いて候補を押すと、範囲の全部に入る（範囲は残り、変えられない行は飛ばして知らせる）。↑↓ と Enter でも、
/// 打って絞って Enter でも同じ。開いただけの Enter と、範囲の外のセルは 1 つだけ。チェックも範囲の 1 つを押せば全部
#[test]
fn a_choice_fills_the_range() {
    use egui_kittest::kittest::Queryable;
    let sets = Sets(vec![["coarse".to_string(), "false".to_string()]; 5]);
    let mut h = egui_kittest::Harness::builder()
        .allow_missing_glyphs()
        .build_ui_state(
            |ui, (st, sh): &mut (SheetState, Sets)| {
                show(ui, "sets", st, sh);
            },
            (SheetState::default(), sets),
        );
    h.run_steps(2);
    type H<'a> = egui_kittest::Harness<'a, (SheetState, Sets)>;
    let col = |h: &H, c: usize| {
        let v = h.state().1 .0.iter().map(|r| r[c].clone());
        v.collect::<Vec<_>>().join(" ")
    };
    let press = |h: &mut H, p: Pos2, modifiers: Modifiers| {
        h.hover_at(p);
        h.run_steps(1);
        for pressed in [true, false] {
            h.event(Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers,
            });
        }
        // ダブルクリックにしない
        h.run_steps(30);
    };
    let at = |h: &H, name: &str| h.get_by_label(name).rect();
    let range = |h: &mut H, a: usize, b: usize| {
        h.state_mut().0.select(a, 0);
        h.state_mut().0.anchor = None;
        for _ in a..b {
            h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
            h.run_steps(1);
        }
    };
    // 行 2〜4 を選び、間の行 3 の ▼ を押して選ぶ
    range(&mut h, 1, 3);
    let r = at(&h, "Row 3 Set");
    press(
        &mut h,
        Pos2::new(r.right() - ARROW_W / 2.0, r.center().y),
        Modifiers::NONE,
    );
    assert!(h.state().0.editing());
    assert_eq!(h.state().0.selection(), Some((1..=3, 0..=0)));
    h.get_by_label(tr(lensbench_gui_base::sheet::RANGE));
    let p = at(&h, "fine").center();
    press(&mut h, p, Modifiers::NONE);
    assert_eq!(col(&h, 0), "coarse fine fine coarse coarse");
    assert_eq!(h.state().0.selection(), Some((1..=3, 0..=0)));
    assert!(h
        .state()
        .0
        .note
        .as_ref()
        .is_some_and(|t| t.contains("locked")));
    // ↓ と Enter、打って Enter、開いただけの Enter
    range(&mut h, 0, 2);
    let key = |h: &mut H, k: Key| {
        h.key_press(k);
        h.run_steps(3);
    };
    for k in [Key::F2, Key::ArrowDown, Key::Enter] {
        key(&mut h, k);
    }
    assert_eq!(col(&h, 0), "precise precise precise coarse coarse");
    range(&mut h, 0, 1);
    h.event(Event::Text("fi".into()));
    h.run_steps(3);
    key(&mut h, Key::Enter);
    assert_eq!(col(&h, 0), "fine fine precise coarse coarse");
    range(&mut h, 0, 2);
    key(&mut h, Key::F2);
    key(&mut h, Key::Enter);
    assert_eq!(col(&h, 0), "fine fine precise coarse coarse");
    // 範囲の外の ▼ は、そのセルだけ
    range(&mut h, 0, 1);
    let r = at(&h, "Row 5 Set");
    press(
        &mut h,
        Pos2::new(r.right() - ARROW_W / 2.0, r.center().y),
        Modifiers::NONE,
    );
    let p = at(&h, "exact").center();
    press(&mut h, p, Modifiers::NONE);
    assert_eq!(col(&h, 0), "fine fine precise coarse exact");
    // チェック
    h.state_mut().0.select(0, 1);
    h.state_mut().0.anchor = Some((2, 1));
    let p = at(&h, "Row 2 On").center();
    press(&mut h, p, Modifiers::NONE);
    assert_eq!(col(&h, 1), "true true true false false");
    let p = at(&h, "Row 5 On").center();
    press(&mut h, p, Modifiers::NONE);
    assert_eq!(col(&h, 1), "true true true false true");
}

/// 1 フレームに、events と p を押して放す出来事を重ねる
fn with_click(b: &mut Bench, mut events: Vec<Event>, p: Pos2) {
    b.t += 1.0;
    b.frame(vec![Event::PointerMoved(p)]);
    events.extend([true, false].map(|pressed| Event::PointerButton {
        pos: p,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }));
    b.frame(events);
    b.frame(vec![]);
    b.frame(vec![]);
}

fn press_key(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

/// 描画が遅く、打った字とほかのセルのクリックが 1 フレームに重なっても、字は元のセルに入り、押したセルが今のセルになる
#[test]
fn typing_and_clicking_in_one_frame() {
    let text = |t: &str| Event::Text(t.into());
    let mut b = Bench::new(4);
    let (a, to) = (b.cell_pos(0, "Name"), b.cell_pos(2, "Name"));
    b.click(a);
    with_click(&mut b, vec![text("x"), text("y")], to);
    assert_eq!(names(&b), ["xy", "v1", "v2", "v3"]);
    assert_eq!((b.st.cur, b.st.edit.is_some()), (Some((2, 0)), false));
    // 表の外を押しても同じ
    b.click(a);
    with_click(&mut b, vec![text("z")], Pos2::new(500.0, 350.0));
    assert_eq!(names(&b), ["z", "v1", "v2", "v3"]);
    assert!(b.st.edit.is_none());
    // 字の前の矢印は、元のセルから動く。Delete も元のセルに
    b.click(a);
    with_click(&mut b, vec![press_key(Key::ArrowDown), text("w")], to);
    assert_eq!(names(&b), ["z", "w", "v2", "v3"]);
    assert_eq!(b.st.cur, Some((2, 0)));
    with_click(&mut b, vec![press_key(Key::Delete)], a);
    assert_eq!(names(&b), ["z", "w", "", "v3"]);
    assert_eq!(b.st.cur, Some((0, 0)));
    // 押した後の字は押したセルに
    b.t += 1.0;
    b.frame(vec![Event::PointerMoved(to)]);
    let mut evs: Vec<Event> = vec![text("p")];
    evs.extend([true, false].map(|pressed| Event::PointerButton {
        pos: to,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }));
    evs.push(text("q"));
    b.frame(evs);
    b.frame(vec![]);
    b.key(Key::Enter);
    assert_eq!(names(&b), ["p", "w", "q", "v3"]);
    // 今のセルそのものを押したときは、そのセルの書き換えが続く
    b.click(a);
    with_click(&mut b, vec![text("k")], a);
    b.key(Key::Enter);
    assert_eq!(names(&b), ["k", "w", "q", "v3"]);
}

/// 字の前の Delete・Insert・行の削除も、届いた順に効いてから、字が今のセルに入る（ほかの行を書き換えない）
#[test]
fn table_keys_before_the_letters_work_in_order() {
    let text = |t: &str| Event::Text(t.into());
    let run = |row: bool, keys: Vec<Event>, click: bool| {
        let mut b = Bench::new(4);
        let (a, to) = (b.cell_pos(0, "Name"), b.cell_pos(2, "Name"));
        b.click(a);
        if row {
            b.key_mods(Key::Space, Modifiers::SHIFT);
        }
        match click {
            true => with_click(&mut b, keys, to),
            false => {
                b.frame(keys);
                b.frame(vec![]);
                b.frame(vec![]);
                b.key(Key::Enter);
            }
        }
        assert!(b.st.edit.is_none());
        names(&b).iter().map(|x| x.to_string()).collect::<Vec<_>>()
    };
    let (del, ins) = (press_key(Key::Delete), press_key(Key::Insert));
    for (row, key, want) in [
        (false, &del, vec!["x", "v1", "v2", "v3"]),
        (false, &ins, vec!["x", "v0", "v1", "v2", "v3"]),
        (true, &del, vec!["x", "v2", "v3"]),
    ] {
        for click in [false, true] {
            let got = run(row, vec![key.clone(), text("x")], click);
            assert_eq!(got, want, "{row} {key:?} {click}");
        }
    }
}

/// 書けない字と、ほかのセルのクリックが重なったら、元のセルの欄を開いたまま理由を出す（打った字を黙って捨てない）
#[test]
fn a_refused_value_stays_open_when_clicking_away() {
    let mut b = Bench::new(3);
    let (a, to) = (b.cell_pos(0, "Value"), b.cell_pos(2, "Name"));
    b.click(a);
    with_click(&mut b, vec![Event::Text("abc".into())], to);
    let e = b.st.edit.as_ref().expect("still editing");
    assert_eq!((e.row, e.col, e.text.as_str()), (0, 1, "abc"));
    assert!(e.error.is_some());
    b.key(Key::Escape);
    assert_eq!(b.rows.0[0][1], "0.5");
}

/// 貼る前の確かめの一覧: Esc で何も書かずに閉じ、Enter で残りを書く
#[test]
fn keys_answer_the_paste_question() {
    let mut b = Bench::new(3);
    let paste = || vec![Event::Paste("n0\t9.5\nn1\tx\n".into())];
    b.click(b.cell_pos(0, "Name"));
    b.frame(paste());
    assert!(b.st.pending().is_some());
    b.key(Key::Escape);
    assert!(b.st.pending().is_none());
    assert_eq!(names(&b), ["v0", "v1", "v2"]);
    // 表の番は残る（続けて貼れる）
    b.frame(paste());
    assert!(b.st.pending().is_some());
    b.key(Key::Enter);
    assert!(b.st.pending().is_none() && b.st.edit.is_none());
    assert_eq!(names(&b), ["n0", "n1", "v2"]);
    assert_eq!(b.rows.0[0][1], "9.5");
    // 書ける値が無ければ Enter では閉じない
    b.click(b.cell_pos(0, "Value"));
    b.frame(vec![Event::Paste("x\ny\n".into())]);
    b.key(Key::Enter);
    assert!(b.st.pending().is_some() && b.st.edit.is_none());
}

/// Ctrl+A は今のセルを動かさない: 続けて打った字は押したセルに入り、Shift+矢印は今のセルから広げる
#[test]
fn select_all_keeps_the_cell() {
    let mut b = Bench::new(3);
    b.frame(vec![]);
    let all = Some((0..=2, 0..=1));
    b.click(b.cell_pos(2, "Value"));
    b.key_mods(Key::A, Modifiers::COMMAND);
    assert_eq!((b.st.selection(), b.st.cur()), (all.clone(), Some((2, 1))));
    b.text("17");
    b.key(Key::Enter);
    assert_eq!(b.rows.0[2], ["v2", "17"]);
    assert_eq!(b.rows.0[0], ["v0", "0.5"]);
    b.click(b.cell_pos(1, "Name"));
    b.key_mods(Key::A, Modifiers::COMMAND);
    b.key_mods(Key::ArrowDown, Modifiers::SHIFT);
    assert_eq!(b.st.selection(), Some((1..=2, 0..=0)));
    // 移った後に同じセルへ戻っても、全部の選びには戻らない
    b.key_mods(Key::A, Modifiers::COMMAND);
    assert_eq!(b.st.selection(), all);
    b.key(Key::ArrowUp);
    b.key(Key::ArrowDown);
    assert_eq!(b.st.selection(), Some((2..=2, 0..=0)));
}
