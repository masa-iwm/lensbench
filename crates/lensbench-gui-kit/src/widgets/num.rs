//! 数の変え方の egui の当て板。決まり（キーの刻み・ドラッグの量）は [`lensbench_gui_base::num`]
//!
//! - パネルの数の欄は [`Num`]（egui の DragValue を包む。ドラッグの速さを上と同じにし、書き換え中の Alt+↑↓・
//!   PageUp/PageDown を足す）。字を変えずに決めたら値は変えず、0 でない値を 0 と見せない

use std::cell::Cell;
use std::ops::RangeInclusive;

use egui::{Key, Modifiers, Response, Ui, Widget};
use lensbench_gui_base::num::{self, drag_speed, nudge, PAGE};

/// キーで数を増減する刻み（[`num::key_step`]。Ctrl は ⌘ でも）
pub fn key_step(m: Modifiers, int: bool) -> f64 {
    num::key_step(m.shift, m.ctrl || m.command, int)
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
/// egui の DragValue は、押して離れるだけで、見せている字（小数を丸めた字）を読み直して値に書く。ここでは字を変えていなければ
/// 書かない（[`Draft`]）
pub struct Num<'a> {
    get_set: Box<dyn 'a + FnMut(Option<f64>) -> f64>,
    int: bool,
    range: RangeInclusive<f64>,
    prefix: String,
    suffix: String,
    max_decimals: Option<usize>,
    fmt: Option<Fmt<'a>>,
    parse: Option<Parse<'a>>,
}

/// 書き換え中の欄の覚え: 開いてから字を変えたかと、そのときの値（外から値が変われば字は入れ直しになる）
#[derive(Clone, Copy, Default)]
struct Draft {
    typed: bool,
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
            int: N::INTEGRAL,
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
            int,
            range,
            prefix,
            suffix,
            max_decimals,
            fmt,
            parse,
        } = self;
        // DragValue の id（次に置く部品の id）。キーは書き換え中（フォーカスがある）だけ取る。ポインタが上にあるだけで
        // 取ると、動いている表・図と両方に効くか、見ていない欄だけが変わる（キーの行き先は 1 つ）
        let id = ui.next_auto_id();
        let active = ui.memory(|m| m.has_focus(id));
        if active {
            super::soft_kbd::want_numeric(ui.ctx());
        }
        // 字を変えたか（前のフレームまで）。値が外から変わったら、字は新しい値から入れ直される
        let draft = egui::Id::unique(("num-draft", id));
        let now = get_set(None);
        let typed = ui
            .data_mut(|d| d.remove_temp::<Draft>(draft))
            .is_some_and(|d| d.typed && d.value == now);
        let typed = Cell::new(typed);
        let mut keyed = false;
        if active && ui.is_enabled() {
            if let Some((n, m)) = take_alt_arrows(ui) {
                let x = get_set(None);
                let d = key_step(m, int) * n;
                let v = if int {
                    (x + d).round()
                } else {
                    nudge(x, d, false)
                };
                get_set(Some(v.clamp(*range.start(), *range.end())));
                // 打ち込み中の文字は捨てて、新しい値を出す
                ui.data_mut(|d| d.remove::<String>(id));
                typed.set(false);
                keyed = true;
            }
        }
        let x = get_set(None);
        let speed = if int { 0.1 } else { drag_speed(x) };
        // 範囲は利用者が変えた値（ドラッグ・打ち込み）だけに効かせる。egui の既定は描くだけで今の値を範囲に丸めて書き戻し、
        // 欄を見せただけで文書が変わって元に戻すの段が積まれる（半直径 0 の要素の詳細で 0 → 0.001）
        // 字を変えずに離れたときの書き込みは、元の値のまま（範囲の外の値もそのまま）
        let keep = Cell::new(false);
        let last = Cell::new(x);
        let get_set = |v: Option<f64>| {
            let y = get_set(v.filter(|_| !keep.take()));
            last.set(y);
            y
        };
        let plain = ui.style().number_formatter.clone();
        // このフレームで書き換え中か。Tab で離れるときは DragValue の中でフォーカスが外れるので、上の active では分からない
        // （字を作るのは、その後・字を読む前）
        let editing = Cell::new(false);
        let ctx = ui.ctx().clone();
        let mut dv = egui::DragValue::from_get_set(get_set)
            .speed(speed)
            .range(range)
            .clamp_existing_to_range(false)
            .prefix(prefix)
            .suffix(suffix);
        if let Some(n) = max_decimals.or(int.then_some(0)) {
            dv = dv.max_decimals(n);
        }
        dv = dv.custom_formatter(|x, d| {
            editing.set(ctx.memory(|m| m.has_focus(id)));
            nonzero(
                x,
                match &fmt {
                    Some(f) => f(x, d),
                    None => plain.format(x, d),
                },
            )
        });
        // DragValue が字を読むのは、書き換え中に字が変わったときと、欄を離れたとき
        dv = dv.custom_parser(|t| {
            if editing.get() {
                typed.set(true);
            } else if !typed.get() {
                keep.set(true);
                return Some(x);
            }
            match &parse {
                Some(f) => f(t),
                // 空白（桁の区切り）とマイナスの記号は egui の既定と同じに読む
                None => {
                    let t: String = num::half_width(t)
                        .chars()
                        .filter(|c| !c.is_whitespace())
                        .map(|c| if c == '−' { '-' } else { c })
                        .collect();
                    t.parse().ok()
                }
            }
        });
        let mut r = dv.ui(ui);
        if editing.get() {
            let d = Draft {
                typed: typed.get(),
                value: last.get(),
            };
            ui.data_mut(|m| m.insert_temp(draft, d));
        }
        if keyed {
            r.mark_changed();
        }
        r
    }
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

    fn open(h: &mut Harness<'static, f64>) {
        h.get_by_role(Role::SpinButton).click();
        h.run_steps(3);
    }

    fn shown(h: &Harness<'static, f64>) -> String {
        let n = h.get_by_role(Role::SpinButton);
        n.accesskit_node().value().unwrap_or_default()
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

    #[test]
    fn typed_text_is_written_even_when_it_reads_the_same() {
        let mut h = field(400.123456789, Some(3));
        open(&mut h);
        h.event(egui::Event::Text("4".into()));
        h.run_steps(2);
        assert_eq!(*h.state(), 4.0);
        h.event(egui::Event::Text("00.123".into()));
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(3);
        assert_eq!(*h.state(), 400.123);
        // 範囲は打った値に効く。桁の区切りの空白も読む
        for (t, want) in [("-5", 0.0), ("2.5e-7", 2.5e-7), ("1 000.5", 1000.5)] {
            open(&mut h);
            // 打った字と Enter が同じフレームに届いても読む
            h.event(egui::Event::Text(t.into()));
            h.key_press(Key::Enter);
            h.run_steps(3);
            assert_eq!(*h.state(), want, "{t}");
        }
    }

    #[test]
    fn small_values_do_not_look_like_zero() {
        for dec in [Some(3), Some(8)] {
            assert_eq!(shown(&field(5.608e-10, dec)), "5.60800e-10 mm", "{dec:?}");
        }
        assert_eq!(shown(&field(-6.2e-18, None)), "-6.20000e-18 mm");
        assert!(shown(&field(0.0, Some(3))).starts_with('0'));
    }
}
