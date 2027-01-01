//! 数の変え方の egui の当て板。決まり（キーの刻み・ドラッグの量）は [`lensbench_gui_base::num`]
//!
//! - パネルの数の欄は [`Num`]（egui の DragValue を包む。ドラッグは [`Pull`] で自分で数え、書き換え中の Alt+↑↓・
//!   PageUp/PageDown を足す）。字を変えずに決めたら値は変えず、0 でない値を 0 と見せない
//! - 打った字は、決めたとき（Enter・Tab・ほかを押す）に値へ書く。Esc でやめると何も書かない。数でない字・範囲の外は、
//!   別の数に直さずに断る（Enter なら欄に残して理由を出し、欄を離れたら元の値に戻して [`super::refuse`] で知らせる）

use std::cell::{Cell, RefCell};
use std::ops::RangeInclusive;

use egui::{Key, Modifiers, Response, Ui, Widget};
use lensbench_gui_base::num::{self, nudge, Pull, Step, PAGE};

/// キーで数を増減する刻み（[`num::key_step`]。Ctrl は ⌘ でも）
pub fn key_step(m: Modifiers, step: Step) -> f64 {
    num::key_step(m.shift, m.ctrl || m.command, step)
}

/// 引いた量 dx [点] を、今の修飾キーで足す
pub fn pull_by(ui: &Ui, pull: &mut Pull, dx: f32) {
    let m = ui.input(|i| i.modifiers);
    pull.by(dx, m.shift, m.ctrl || m.command);
}

/// 押された Alt+↑↓（1）・PageUp/PageDown（[`PAGE`]）を足した数（↑ が +）と、そのときの修飾キー。
/// 押されていなければ None。キーは取る
pub fn take_alt_arrows(ui: &Ui) -> Option<(f64, Modifiers)> {
    ui.input_mut(|i| {
        let mut n = 0.0;
        let mut mods = None;
        i.events.retain(|e| match e {
            egui::Event::Key {
                key: k @ (Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown),
                pressed: true,
                modifiers,
                ..
            } if modifiers.alt || matches!(k, Key::PageUp | Key::PageDown) => {
                let up = if matches!(k, Key::ArrowUp | Key::PageUp) {
                    1.0
                } else {
                    -1.0
                };
                n += up
                    * if matches!(k, Key::PageUp | Key::PageDown) {
                        PAGE
                    } else {
                        1.0
                    };
                mods = Some(*modifiers);
                false
            }
            _ => true,
        });
        mods.map(|m| (n, m))
    })
}

type Fmt<'a> = Box<dyn 'a + Fn(f64, RangeInclusive<usize>) -> String>;
type Parse<'a> = Box<dyn 'a + Fn(&str) -> Option<f64>>;

/// パネルの数の欄。egui の DragValue と同じ書き方で、ドラッグの速さ・Alt+↑↓ をどこでも同じにする
///
/// egui の DragValue は、打っている途中の字も、押して離れただけの字（小数を丸めた字）も値に書き、範囲の外は端に丸める。ここでは
/// 字は控えに取るだけにして（[`Draft`]）、打った字を決めたときに、読めた数だけを書く
pub struct Num<'a> {
    get_set: Box<dyn 'a + FnMut(Option<f64>) -> f64>,
    step: Step,
    range: RangeInclusive<f64>,
    prefix: String,
    suffix: String,
    max_decimals: Option<usize>,
    fmt: Option<Fmt<'a>>,
    parse: Option<Parse<'a>>,
}

/// 書き換え中の欄の覚え
#[derive(Clone, Default)]
struct Draft {
    /// 打った字（開いてから字を変えていなければ無し）
    text: Option<String>,
    /// 決められなかった理由
    error: Option<String>,
    /// そのときの値（外から値が変われば字は入れ直しになる）
    value: f64,
}

/// 0 でない値の字 t が 0 と読めるなら、指数の字に（非球面係数のような小さい値が、入っていないように見える）
fn nonzero(x: f64, t: String) -> String {
    if x != 0.0 && t.parse::<f64>() == Ok(0.0) {
        lensbench_core::text::fmt_num(x)
    } else {
        t
    }
}

impl<'a> Num<'a> {
    pub fn new<N: egui::emath::Numeric>(v: &'a mut N) -> Self {
        Self {
            get_set: Box::new(move |x| {
                if let Some(x) = x {
                    *v = N::from_f64(x);
                }
                v.to_f64()
            }),
            step: Step::of(N::INTEGRAL),
            range: N::MIN.to_f64()..=N::MAX.to_f64(),
            prefix: String::new(),
            suffix: String::new(),
            max_decimals: None,
            fmt: None,
            parse: None,
        }
    }

    pub fn range<N: egui::emath::Numeric>(mut self, r: RangeInclusive<N>) -> Self {
        self.range = r.start().to_f64()..=r.end().to_f64();
        self
    }

    /// 刻みの種類（決めなければ、整数か桁の幅が広い数）
    pub fn step(mut self, step: Step) -> Self {
        self.step = step;
        self
    }

    pub fn prefix(mut self, s: impl ToString) -> Self {
        self.prefix = s.to_string();
        self
    }

    pub fn suffix(mut self, s: impl ToString) -> Self {
        self.suffix = s.to_string();
        self
    }

    pub fn max_decimals(mut self, n: usize) -> Self {
        self.max_decimals = Some(n);
        self
    }

    pub fn custom_formatter(
        mut self,
        f: impl 'a + Fn(f64, RangeInclusive<usize>) -> String,
    ) -> Self {
        self.fmt = Some(Box::new(f));
        self
    }

    pub fn custom_parser(mut self, f: impl 'a + Fn(&str) -> Option<f64>) -> Self {
        self.parse = Some(Box::new(f));
        self
    }
}

impl Widget for Num<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let Num {
            mut get_set,
            step,
            range,
            prefix,
            suffix,
            max_decimals,
            fmt,
            parse,
        } = self;
        let int = step == Step::Int;
        // DragValue の id（次に置く部品の id）。キーは書き換え中（フォーカスがある）だけ取る。ポインタが上にあるだけで
        // 取ると、動いている表・図と両方に効くか、見ていない欄だけが変わる（キーの行き先は 1 つ）
        let id = ui.next_auto_id();
        let active = ui.memory(|m| m.has_focus(id));
        if active {
            super::soft_kbd::want_numeric(ui.ctx());
        }
        let read = |t: &str| {
            let x = match &parse {
                Some(f) => f(t),
                None => plain_number(t),
            };
            num::accept(t, x, int, *range.start(), *range.end())
        };
        let draft_id = egui::Id::unique(("num-draft", id));
        let now = get_set(None);
        let mut draft = ui
            .data_mut(|d| d.remove_temp::<Draft>(draft_id))
            .filter(|d| d.value == now)
            .unwrap_or_default();
        let mut wrote = false;
        if active && ui.is_enabled() {
            // 打った字から増減する。読めない字のままでは増減しない
            let typed = draft.text.as_deref().map(&read).transpose();
            match typed {
                Ok(x) => {
                    let keys = take_alt_arrows(ui);
                    let plain = [Key::ArrowUp, Key::ArrowDown];
                    let plain = ui.input(|i| plain.iter().any(|k| i.key_pressed(*k)));
                    if let Some(x) = x.filter(|_| keys.is_some() || plain) {
                        get_set(Some(x));
                        draft = Draft::default();
                        wrote = true;
                    }
                    if let Some((n, m)) = keys {
                        let x = get_set(None);
                        let d = key_step(m, step) * n;
                        let v = if int {
                            (x + d).round()
                        } else {
                            nudge(x, d, false)
                        };
                        get_set(Some(v.clamp(*range.start(), *range.end())));
                        wrote = true;
                    }
                }
                Err(e) => {
                    let mut hit = take_alt_arrows(ui).is_some();
                    for k in [Key::ArrowUp, Key::ArrowDown] {
                        hit |= ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
                    }
                    if hit {
                        draft.error = Some(e);
                    }
                }
            }
        }
        // ドラッグ: 引き始めの値から数える（DragValue の数え方は、1 点の量が途中で変わり、修飾キーの向きも違う）
        let pull_id = egui::Id::unique(("num-pull", id));
        let drag = ui
            .ctx()
            .read_response(id)
            .filter(|r| r.dragged() && ui.is_enabled() && !active)
            .map(|r| r.drag_delta());
        if let Some(d) = drag {
            let mut pull = ui
                .data(|x| x.get_temp::<Pull>(pull_id))
                .unwrap_or_else(|| Pull::new(get_set(None), step));
            let was = pull.value();
            pull_by(ui, &mut pull, d.x - d.y);
            let v = pull.value();
            if v != was {
                get_set(Some(v.clamp(*range.start(), *range.end())));
                wrote = true;
            }
            ui.data_mut(|x| x.insert_temp(pull_id, pull));
        } else {
            ui.data_mut(|x| x.remove::<Pull>(pull_id));
        }
        // DragValue には、見せる桁を決めるのにだけ使わせる
        let speed = step.drag(get_set(None));
        let plain = ui.style().number_formatter.clone();
        // このフレームで書き換え中か。Tab で離れるときは DragValue の中でフォーカスが外れるので、上の active では分からない
        // （字を作るのは、その後・字を読む前）
        let editing = Cell::new(false);
        // このフレームに変わった字
        let changed = RefCell::new(None);
        // 値を見せる字の長さ
        let shown = Cell::new(0);
        let ctx = ui.ctx().clone();
        // 範囲は利用者が変えた値だけに効かせる。egui の既定は描くだけで今の値を範囲に丸めて書き戻し、欄を見せただけで文書が
        // 変わって元に戻すの段が積まれる（半直径 0 の要素の詳細で 0 → 0.001）
        let mut dv = egui::DragValue::from_get_set(|v| {
            get_set(v.filter(|x| x.is_finite() && drag.is_none()))
        })
        .speed(speed)
        .range(range.clone())
        .clamp_existing_to_range(false)
        .prefix(prefix)
        .suffix(suffix);
        if let Some(n) = max_decimals.or(int.then_some(0)) {
            dv = dv.max_decimals(n);
        }
        dv = dv.custom_formatter(|x, d| {
            editing.set(ctx.memory(|m| m.has_focus(id)));
            let t = nonzero(
                x,
                match &fmt {
                    Some(f) => f(x, d),
                    None => plain.format(x, d),
                },
            );
            shown.set(t.chars().count());
            t
        });
        // DragValue が字を読ませるのは、書き換え中に字が変わったときと、欄を離れたとき。どちらも DragValue には書かせない
        dv = dv.custom_parser(|t| {
            if editing.get() {
                changed.replace(Some(t.to_string()));
            }
            None
        });
        // 書き換え中も、書き換える前と同じ幅にする。DragValue の書き換えの欄は前後の字（単位など）の分だけ狭く、押したとたんに
        // 右の物が寄って、ダブルクリックの 2 回目が隣のボタンに当たる
        let width_id = egui::Id::unique(("num-width", id));
        let usual = ui.spacing().interact_size.x;
        if let Some(w) = ui.data(|d| d.get_temp::<f32>(width_id)).filter(|_| active) {
            ui.spacing_mut().interact_size.x = w.max(usual);
        }
        let dropped = super::cell_ime::before(ui, id, draft.text.as_deref());
        let mut r = dv.ui(ui);
        let back = super::cell_ime::after(ui, id, dropped);
        ui.spacing_mut().interact_size.x = usual;
        if !active {
            let w = r.rect.width();
            ui.data_mut(|d| d.insert_temp(width_id, w));
        }
        if r.gained_focus() {
            super::cell::undo_to(ui.ctx(), id, None);
        }
        if let Some(t) = changed.take() {
            // Ctrl+Z で戻るのは、欄に入ったときの字だけ（[`super::cell::undo_to`]）。見せている丸めた字なので、値は書かない
            draft.text = (!super::cell::undone(ui)).then_some(t);
            draft.error = None;
        }
        if let Some(t) = back {
            draft.text = t;
        }
        // 続けて 2 回・3 回押しても、全部を選ぶ。egui は単語を選ぶので、3.20 の小数点の後ろだけが選ばれ、続けて打った 12 が
        // 3.12 になる。egui は押したときに何回目かを数えて単語を選び、離したときにもう一度数えて double_clicked にする。
        // ゆっくり押すと 2 つの数が違うので、離したときに字が選ばれているかでも見る（1 回のクリックはカーソルを置くだけ）
        let again = r.double_clicked() || r.triple_clicked();
        let word = r.clicked() && !ui.input(|i| i.modifiers.shift) && super::cell::selects(ui, id);
        if active && (again || word) {
            let n = draft.text.as_ref().map(|t| t.chars().count());
            super::cell::select(ui, id, 0, n.unwrap_or(shown.get()));
        }
        let esc = ui.input(|i| i.key_pressed(Key::Escape));
        let mut open = ui.memory(|m| m.has_focus(id));
        // 欄を離れた: 打った字を決める
        if let Some(t) = draft.text.as_deref().filter(|_| !open && !esc) {
            match read(t) {
                Ok(x) => {
                    get_set(Some(x));
                    wrote = true;
                    // 新しい値の字で描き直す
                    ui.ctx().request_repaint();
                }
                Err(e) if editing.get() && ui.input(|i| i.key_pressed(Key::Enter)) => {
                    draft.error = Some(e);
                    r.request_focus();
                    open = true;
                }
                Err(e) => super::refuse(ui.ctx(), e),
            }
        }
        if open {
            if let Some(why) = &draft.error {
                super::cell::show_error(ui, &r, why);
            }
            draft.value = get_set(None);
            ui.data_mut(|d| d.insert_temp(draft_id, draft));
        }
        if wrote {
            r.mark_changed();
        }
        r
    }
}

/// 数の字を読む。空白（桁の区切り）とマイナスの記号は egui の既定と同じ
pub fn plain_number(t: &str) -> Option<f64> {
    let t: String = num::half_width(t)
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c == '−' { '-' } else { c })
        .collect();
    t.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use egui_kittest::Harness;

    /// 小数の桁を dec に限った、0〜1e9 だけ受ける欄と、離れる先のボタン
    fn field(x: f64, dec: Option<usize>) -> Harness<'static, f64> {
        let mut h = Harness::new_ui_state(
            move |ui, x: &mut f64| {
                let mut n = Num::new(x).range(0.0..=1e9).suffix(" mm");
                if let Some(d) = dec {
                    n = n.max_decimals(d);
                }
                ui.add(n);
                let _ = ui.button("other");
            },
            x,
        );
        h.run_steps(3);
        h
    }

    /// 押して書き換えを始めても、右の物は動かない（ダブルクリックの 2 回目が隣に当たらない）。ダブルクリックしてから打った値が入る
    #[test]
    fn opening_the_field_moves_nothing_beside_it() {
        let mut h = Harness::new_ui_state(
            |ui, (x, gone): &mut (f64, bool)| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(Num::new(x).range(0.0..=1e5).prefix("air ").suffix(" mm"));
                    *gone |= ui.small_button("remove").clicked();
                });
            },
            (123.4567, false),
        );
        h.run_steps(3);
        let beside = |h: &Harness<'_, (f64, bool)>| h.get_by_label("remove").rect();
        let was = beside(&h);
        // 単位のある、欄の右の端を押す
        let field = h.get_by_role(Role::SpinButton).rect();
        let at = field.right_center() - egui::vec2(6.0, 0.0);
        for _ in 0..2 {
            for pressed in [true, false] {
                h.event(egui::Event::PointerMoved(at));
                h.event(egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
                h.run_steps(1);
            }
            assert_eq!(beside(&h), was);
        }
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        h.event(egui::Event::Text("7.5".into()));
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(3);
        assert_eq!(*h.state(), (7.5, false));
    }

    fn open(h: &mut Harness<'static, f64>) {
        h.get_by_role(Role::SpinButton).click();
        h.run_steps(3);
    }

    fn shown(h: &Harness<'static, f64>) -> String {
        let n = h.get_by_role(Role::SpinButton);
        n.accesskit_node().value().unwrap_or_default()
    }

    /// 続けて押したと数えられる境目（0.3 秒）の前後のどの間隔でも、単語だけを選ばない。押したときは 2 回目、離したときは
    /// 1 回目と数えられる間隔（前に離してから押すまでは 0.3 秒以内、離すまでは 0.3 秒を超える）では、3.25 に 12 と打つと
    /// 12.25・3.12 になっていた。別々の 2 回と数えたときは、2 回目はカーソルを置くだけ
    #[test]
    fn slow_double_clicks_never_select_a_part_of_the_number() {
        const DT: f32 = 0.02;
        for hold in [1, 3, 5, 9] {
            for apart in 1..=20 {
                for along in [0.1, 0.5] {
                    let mut h = Harness::builder().with_step_dt(DT).build_ui_state(
                        |ui, x: &mut f64| {
                            ui.add(Num::new(x).range(0.0..=1e9).max_decimals(2).suffix(" mm"));
                        },
                        3.25,
                    );
                    h.run_steps(3);
                    let r = h.get_by_role(Role::SpinButton).rect();
                    let at = egui::pos2(r.left() + along * r.width(), r.center().y);
                    for steps in [hold, apart, hold, 1].chunks(2) {
                        for (pressed, n) in [(true, steps[0]), (false, steps[1])] {
                            h.event(egui::Event::PointerMoved(at));
                            h.event(egui::Event::PointerButton {
                                pos: at,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            });
                            h.run_steps(n);
                        }
                    }
                    for c in ["1", "2"] {
                        h.event(egui::Event::Text(c.into()));
                        h.run_steps(1);
                    }
                    h.key_press(Key::Enter);
                    h.run_steps(3);
                    let x = *h.state();
                    // 押すまでが 0.3 秒以内なら続けて押した
                    if apart < 15 {
                        assert_eq!(x, 12.0, "{hold} {apart} {along}");
                    } else {
                        let whole = [12.0, 123.25, 3.1225, 3.2512, 312.25, 3.2125];
                        assert!(whole.contains(&x), "{hold} {apart} {along}: {x}");
                    }
                }
            }
        }
    }

    /// 欄を続けて何回押しても、次に打った字は数の全部と替わる（小数点の後ろだけでなく）。欄のどこを押しても、打ちかけの字でも
    #[test]
    fn clicking_again_keeps_the_whole_number_selected() {
        let click = |h: &mut Harness<'static, f64>, at: egui::Pos2| {
            for pressed in [true, false] {
                h.event(egui::Event::PointerMoved(at));
                h.event(egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
                h.run_steps(1);
            }
        };
        for clicks in 1..=3 {
            for along in [0.1, 0.3, 0.5, 0.7, 0.9] {
                for typing in [false, true] {
                    // 続けて押したと数えられる速さのフレーム
                    let mut h = Harness::builder().with_step_dt(0.02).build_ui_state(
                        |ui, x: &mut f64| {
                            ui.add(Num::new(x).range(0.0..=1e9).max_decimals(2).suffix(" mm"));
                        },
                        3.25,
                    );
                    h.run_steps(3);
                    if typing {
                        typed(&mut h, "47.625");
                        h.run_steps(60);
                    }
                    let r = h.get_by_role(Role::SpinButton).rect();
                    let at = egui::pos2(r.left() + along * r.width(), r.center().y);
                    for _ in 0..clicks {
                        click(&mut h, at);
                    }
                    if typing && clicks == 1 {
                        continue; // 書き換え中の 1 回はカーソルを置くだけ
                    }
                    for c in ["1", "2"] {
                        h.event(egui::Event::Text(c.into()));
                        h.run_steps(1);
                    }
                    h.key_press(Key::Enter);
                    h.run_steps(3);
                    assert_eq!(*h.state(), 12.0, "{clicks} {along} {typing}");
                }
            }
        }
    }

    const VALS: [f64; 7] = [
        5.608e-8,
        1.234567890123,
        400.123456789,
        -6.2e-18,
        -12.3456789,
        1234567.891,
        3e12,
    ];

    #[test]
    fn leaving_without_typing_keeps_every_digit() {
        for x in VALS {
            for dec in [None, Some(3), Some(8)] {
                for key in [Some(Key::Enter), Some(Key::Tab), None] {
                    let mut h = field(x, dec);
                    open(&mut h);
                    match key {
                        Some(k) => h.key_press(k),
                        None => h.get_by_label("other").click(),
                    }
                    h.run_steps(3);
                    assert_eq!(*h.state(), x, "{dec:?} {key:?}");
                }
            }
        }
    }

    /// 開いた欄（全部を選んである）に t を打つ
    fn typed(h: &mut Harness<'static, f64>, t: &str) {
        open(h);
        h.event(egui::Event::Text(t.into()));
        h.run_steps(2);
    }

    #[test]
    fn typed_text_is_written_when_it_is_decided() {
        for key in [Some(Key::Enter), Some(Key::Tab), None] {
            let mut h = field(400.123456789, Some(3));
            typed(&mut h, "4");
            h.event(egui::Event::Text("00.123".into()));
            h.run_steps(2);
            // 打っている途中の値は書かない
            assert_eq!(*h.state(), 400.123456789);
            match key {
                Some(k) => h.key_press(k),
                None => h.get_by_label("other").click(),
            }
            h.run_steps(3);
            assert_eq!(*h.state(), 400.123, "{key:?}");
        }
        // 桁の区切りの空白も読む。打った字と Enter が同じフレームに届いても読む
        let mut h = field(1.0, None);
        for (t, want) in [("2.5e-7", 2.5e-7), ("1 000.5", 1000.5)] {
            open(&mut h);
            h.event(egui::Event::Text(t.into()));
            h.key_press(Key::Enter);
            h.run_steps(3);
            assert_eq!(*h.state(), want, "{t}");
        }
    }

    #[test]
    fn escape_keeps_the_value() {
        let mut h = field(12.5, None);
        for t in ["7.5", "1,5", "abc"] {
            typed(&mut h, t);
            h.key_press(Key::Escape);
            h.run_steps(4);
            assert_eq!(*h.state(), 12.5, "{t}");
            assert!(super::super::take_refused(&h.ctx).is_none(), "{t}");
            // やめた字は、次に開いたときに残っていない
            open(&mut h);
            h.key_press(Key::Enter);
            h.run_steps(3);
            assert_eq!(*h.state(), 12.5, "{t}");
        }
    }

    #[test]
    fn text_that_is_not_a_value_of_the_field_is_refused() {
        for t in ["1,5", "2*3", "nan", "inf", "1e999", "-5", "2e9", "abc", ""] {
            // Enter: 欄に残り、理由が出る。直して決められる
            let mut h = field(12.5, None);
            typed(&mut h, "x");
            h.key_press(Key::Backspace);
            h.event(egui::Event::Text(t.into()));
            h.run_steps(2);
            h.key_press(Key::Enter);
            h.run_steps(3);
            assert_eq!(*h.state(), 12.5, "{t}");
            assert!(h.ctx.text_edit_focused(), "{t}");
            assert!(h.query_by_label_contains("Esc to cancel").is_some(), "{t}");
            h.key_press_modifiers(Modifiers::COMMAND, Key::A);
            h.event(egui::Event::Text("3".into()));
            h.run_steps(2);
            assert!(h.query_by_label_contains("Esc to cancel").is_none(), "{t}");
            h.key_press(Key::Enter);
            h.run_steps(3);
            assert_eq!(*h.state(), 3.0, "{t}");
            // 欄を離れる: 元の値のまま、理由を 1 度だけ知らせる
            for tab in [true, false] {
                typed(&mut h, "x");
                h.key_press(Key::Backspace);
                h.event(egui::Event::Text(t.into()));
                h.run_steps(2);
                match tab {
                    true => h.key_press(Key::Tab),
                    false => h.get_by_label("other").click(),
                }
                h.run_steps(4);
                assert_eq!(*h.state(), 3.0, "{t}");
                assert!(super::super::take_refused(&h.ctx).is_some(), "{t}");
                h.run_steps(2);
                assert!(super::super::take_refused(&h.ctx).is_none(), "{t}");
            }
        }
    }

    #[test]
    fn arrows_step_from_the_typed_number() {
        let alt = Modifiers::ALT;
        let mut h = field(12.5, None);
        typed(&mut h, "7.5");
        h.key_press_modifiers(alt, Key::ArrowUp);
        h.run_steps(3);
        assert_eq!(*h.state(), 7.6);
        h.key_press(Key::Enter);
        h.run_steps(3);
        assert_eq!(*h.state(), 7.6);
        // 読めない字は増減しない
        typed(&mut h, "1,5");
        for m in [alt, Modifiers::NONE] {
            h.key_press_modifiers(m, Key::ArrowUp);
            h.run_steps(3);
            assert_eq!(*h.state(), 7.6);
        }
        assert!(h.query_by_label_contains("Esc to cancel").is_some());
    }

    #[test]
    fn small_values_do_not_look_like_zero() {
        for dec in [Some(3), Some(8)] {
            assert_eq!(shown(&field(5.608e-10, dec)), "5.60800e-10 mm", "{dec:?}");
        }
        assert_eq!(shown(&field(-6.2e-18, None)), "-6.20000e-18 mm");
        assert!(shown(&field(0.0, Some(3))).starts_with('0'));
    }

    /// 打ちかけの Ctrl+Z は、打つ速さによらず元の値の字に戻り、離れても何も書かない（見せている丸めた字も書かない）。
    /// 前に同じ欄で打った字には戻らない
    #[test]
    fn undo_while_typing_goes_back_to_the_value() {
        for frames in [1, 90] {
            let mut h = field(1.0 / 3.0, Some(3));
            for (typed, x) in [("8", 8.0), ("27.5", 27.5)] {
                open(&mut h);
                let was = *h.state();
                for c in typed.chars() {
                    h.event(egui::Event::Text(c.into()));
                    h.run_steps(frames);
                }
                h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
                h.run_steps(2);
                h.get_by_label("other").click();
                h.run_steps(3);
                assert_eq!(*h.state(), was, "{typed} {frames}");
                // 戻した後も、打ち直せば書く
                open(&mut h);
                for c in typed.chars() {
                    h.event(egui::Event::Text(c.into()));
                    h.run_steps(frames);
                }
                h.key_press(Key::Enter);
                h.run_steps(3);
                assert_eq!(*h.state(), x, "{typed} {frames}");
            }
        }
    }
    /// 変換をとりやめる（IME が Ctrl+Z・Esc を取る）と、変換の前の字に戻り、離れても打っていない値は入らない
    #[test]
    fn dropped_composition_goes_back_to_the_text_before_it() {
        use egui::{Event, ImeEvent};
        let pre = |t: &str| {
            Event::Ime(ImeEvent::Preedit {
                text: t.into(),
                active_range_chars: None,
            })
        };
        // 変換の前に打つ字と、残る値（None は元の値）
        for (first, x) in [("", None), ("8", Some(8.0))] {
            for click_at_once in [false, true] {
                let mut h = field(1.0 / 3.0, Some(3));
                let was = *h.state();
                open(&mut h);
                if !first.is_empty() {
                    h.event(Event::Text(first.into()));
                    h.run_steps(2);
                }
                for e in [pre("２"), pre("２７")] {
                    h.event(e);
                    h.run_steps(2);
                }
                h.input_mut().events.push(pre(""));
                if !click_at_once {
                    h.run_steps(2);
                }
                h.get_by_label("other").click();
                h.run_steps(3);
                assert_eq!(*h.state(), x.unwrap_or(was), "{first} {click_at_once}");
            }
        }
    }

    fn pre(t: &str) -> egui::Event {
        egui::Event::Ime(egui::ImeEvent::Preedit {
            text: t.into(),
            active_range_chars: None,
        })
    }

    /// 欄 v を開いて frames の出来事を順に届け、ほかの所を押して離れた後の値
    fn after_events(v: f64, frames: &[Vec<egui::Event>]) -> f64 {
        let mut h = field(v, Some(3));
        open(&mut h);
        for f in frames {
            h.input_mut().events.extend(f.clone());
            h.run_steps(2);
        }
        h.get_by_label("other").click();
        h.run_steps(3);
        *h.state()
    }

    fn key(key: Key, modifiers: Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// 変換をとりやめた後に続けて打った字は、変換の前の字とカーソルの続きに入る。Ctrl+Z は元の値まで戻る
    #[test]
    fn typing_goes_on_after_a_dropped_composition() {
        let t = |t: &str| vec![egui::Event::Text(t.into())];
        let drop = || [vec![pre("２")], vec![pre("")]].concat();
        let v = 1.0 / 3.0;
        assert_eq!(after_events(v, &[t("8"), drop(), t("5")]), 85.0);
        let two = [t("8"), vec![pre("２")], vec![pre("")], t("5")];
        assert_eq!(after_events(v, &two), 85.0);
        // 値の字（0.333）のまま、後ろにカーソルを置いて
        let end = vec![key(Key::End, Modifiers::NONE)];
        let shown = after_events(0.5, &[end.clone(), t("5")]);
        assert_ne!(shown, 5.0);
        let dropped = [end, vec![pre("２")], vec![pre("")], t("5")];
        assert_eq!(after_events(0.5, &dropped), shown);
        // 全部を選んだままなら、値の字と置き換わる
        assert_eq!(after_events(v, &[drop(), t("5")]), 5.0);
        let undo = vec![key(Key::Z, Modifiers::COMMAND)];
        for first in [vec![], t("8")] {
            let frames = [first, vec![pre("２")], vec![pre("")], undo.clone()];
            assert_eq!(after_events(v, &frames), v, "{frames:?}");
        }
    }

    /// 同じフレームに ↑・↓ があっても（数の欄が描く間に入力から抜く）、とりやめで落ちない
    #[test]
    fn a_composition_dropped_with_an_arrow_key() {
        for k in [Key::ArrowUp, Key::ArrowDown] {
            let k = key(k, Modifiers::NONE);
            after_events(0.5, &[vec![k.clone(), pre("２"), pre("")]]);
            after_events(0.5, &[vec![pre("２")], vec![k, pre("")]]);
        }
    }

    /// 引く量は、引き始めの値で決まり、値が桁をまたいでも変わらない。間隔・偏心は値によらず 1 点で 0.01、Shift で 10 倍、
    /// Ctrl で 1/10
    #[test]
    fn dragging_moves_by_a_steady_amount() {
        // 引き始めの値・刻み・修飾キー・1 点の量
        let cases = [
            (16.25, Step::Gap, Modifiers::NONE, 0.01),
            (4.7, Step::Gap, Modifiers::NONE, 0.01),
            (0.0, Step::Offset, Modifiers::NONE, 0.01),
            (0.0, Step::Offset, Modifiers::SHIFT, 0.1),
            (0.0, Step::Offset, Modifiers::COMMAND, 0.001),
            (9.0, Step::Digits, Modifiers::NONE, 0.01),
            (95.0, Step::Digits, Modifiers::NONE, 0.1),
        ];
        for (x, step, m, unit) in cases {
            let mut h = Harness::new_ui_state(
                move |ui, x: &mut f64| {
                    ui.add_space(300.0);
                    let label = ui.label("x").id;
                    ui.add(Num::new(x).range(-1e5..=1e5).step(step))
                        .labelled_by(label);
                },
                x,
            );
            h.run_steps(3);
            let at = h.get_by_role(Role::SpinButton).rect().center();
            h.event(egui::Event::ModifiersChanged(m));
            h.event(egui::Event::PointerMoved(at));
            h.run_steps(1);
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: m,
            });
            h.run_steps(1);
            for k in 1..=30 {
                let dx = 10.0 * k as f32;
                h.event(egui::Event::PointerMoved(at + egui::vec2(dx, 0.0)));
                h.run_steps(1);
                let want = x + unit * dx as f64;
                let got = *h.state();
                assert!(
                    (got - want).abs() < 1e-9,
                    "{x} {step:?} {m:?}: {got} {want}"
                );
            }
        }
    }
}
