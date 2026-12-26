//! パネルの字の欄。打った字は、決めたとき（Enter・Tab・ほかを押す）に値へ書き、Esc でやめると元の字のまま（数の欄
//! [`super::Num`]・表のセルと同じ）。打っている途中の字で文書を変えない

use egui::{Key, Response, TextEdit, Ui};

/// 打っている途中の字
#[derive(Clone, Default)]
struct Draft {
    text: String,
    /// 打ち始めたときの値（外から値が変われば字は入れ直しになる）
    of: String,
}

/// 値 s の 1 行の字の欄。`build` で幅・薄い字などを付ける。値を書いたときだけ changed
pub fn word(
    ui: &mut Ui,
    s: &mut String,
    build: impl for<'t> FnOnce(TextEdit<'t>) -> TextEdit<'t>,
) -> Response {
    let id = ui.next_auto_id();
    word_at(ui, id, s, build)
}

fn draft_of(id: egui::Id) -> egui::Id {
    egui::Id::unique(("word-draft", id))
}

/// 欄 id に打っている途中の字（値と同じか、書き換え中でなければ None）
pub fn typed(ui: &Ui, id: egui::Id, s: &str) -> Option<String> {
    let d = ui.data(|d| d.get_temp::<Draft>(draft_of(id)))?;
    (d.of == s && d.text != s).then_some(d.text)
}

/// [`word`] の、欄の id を自分で決めるもの（書いた後に上の行が増減しても、次の欄のフォーカスが外れない）
pub fn word_at(
    ui: &mut Ui,
    id: egui::Id,
    s: &mut String,
    build: impl for<'t> FnOnce(TextEdit<'t>) -> TextEdit<'t>,
) -> Response {
    let draft_id = draft_of(id);
    let draft = ui.data_mut(|d| d.remove_temp::<Draft>(draft_id));
    let mut text = draft
        .filter(|d| d.of == *s)
        .map_or_else(|| s.clone(), |d| d.text);
    let mut r = ui.add(build(TextEdit::singleline(&mut text).id(id)));
    r.flags.remove(egui::response::Flags::CHANGED);
    if r.gained_focus() {
        super::cell::undo_to(ui.ctx(), id, Some(s));
    }
    if r.has_focus() {
        let of = s.clone();
        ui.data_mut(|d| d.insert_temp(draft_id, Draft { text, of }));
    } else if text != *s && !ui.input(|i| i.key_pressed(Key::Escape)) {
        *s = text;
        r.mark_changed();
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    #[test]
    fn text_is_written_when_it_is_decided() {
        for key in [Some(Key::Enter), Some(Key::Tab), None, Some(Key::Escape)] {
            let mut h = Harness::new_ui_state(
                |ui, s: &mut (String, usize)| {
                    let r = word(ui, &mut s.0, |t| t.desired_width(80.0)).accessible_name("name");
                    s.1 += usize::from(r.changed());
                    let _ = ui.button("other");
                },
                ("ab".to_string(), 0),
            );
            h.run_steps(2);
            h.get_by_role(Role::TextInput).click();
            h.run_steps(2);
            h.key_press(Key::End);
            for t in ["c", "d"] {
                h.event(egui::Event::Text(t.into()));
                h.run_steps(2);
            }
            assert_eq!(*h.state(), ("ab".to_string(), 0));
            match key {
                Some(k) => h.key_press(k),
                None => h.get_by_label("other").click(),
            }
            h.run_steps(4);
            let want = match key {
                Some(Key::Escape) => ("ab", 0),
                _ => ("abcd", 1),
            };
            assert_eq!((h.state().0.as_str(), h.state().1), want, "{key:?}");
        }
    }

    #[test]
    fn undo_while_typing_goes_back_to_the_value() {
        let mut h = Harness::new_ui_state(
            |ui, s: &mut String| {
                word(ui, s, |t| t.desired_width(80.0)).accessible_name("name");
                let _ = ui.button("other");
            },
            "ab".to_string(),
        );
        h.run_steps(2);
        for (typed, undo, want) in [("cd", false, "abcd"), ("ef", true, "abcd")] {
            h.get_by_role(Role::TextInput).click();
            h.run_steps(2);
            h.key_press(Key::End);
            for c in typed.chars() {
                h.event(egui::Event::Text(c.into()));
                h.run_steps(90);
            }
            if undo {
                h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
                h.run_steps(2);
            }
            h.get_by_label("other").click();
            h.run_steps(3);
            assert_eq!(h.state(), want, "{typed}");
        }
    }
}
