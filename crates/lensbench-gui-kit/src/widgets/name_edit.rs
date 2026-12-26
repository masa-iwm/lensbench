//! 名前の欄の補完（ガラス・膜・群など）: 候補を打った文字で絞って出し（名前の完全一致・前方一致・部分一致の順）、
//! ↑↓ で選び、Tab・クリック（↑↓ で選んだ後は Enter も）で入れる。打っても選んでもいない欄は、Tab で通り過ぎるだけ。字は決めたとき（Enter・Tab・ほかを押す）に値へ書き、
//! Esc でやめると元のまま。受けない名前（カタログに無いガラスなど）は、打っている間は欄の横に ⚠ を出し、決めても書かずに断る。ガラスの名前の欄は `crate::glass_edit`

use std::sync::Arc;

use egui::{Key, Response, RichText, Ui};
use lensbench_gui_base::choices::{by_name, Named};

/// 打っている欄の補完の様子
#[derive(Clone, Default)]
struct Comp {
    /// 絞った文字と候補の数（変わったら絞り直す）
    key: Option<(String, usize)>,
    list: Arc<Vec<(String, String)>>,
    pick: usize,
    /// ↑↓ で候補を選んだ（Enter で入れるのはこのときだけ。新しい名前も書ける欄で、打った名前を候補に置き換えない）
    moved: bool,
    /// 欄に入ってから字を打った（Tab で入れるのは、打つか ↑↓ で選んだときだけ。Tab で通り過ぎた欄に最初の候補を入れない）
    typed: bool,
    refocus: bool,
    /// 前のフレームでポインタが候補の一覧の上にあった。実際のマウスでは押したフレームで欄がフォーカスを失い、
    /// 離したフレーム（クリックが立つ）では has_focus も lost_focus も立たないので、その間も一覧を出し続ける
    over: bool,
    /// 打っている途中の字と、打ち始めたときの値
    draft: Option<(String, String)>,
    /// 決められなかった理由
    error: Option<String>,
}

/// 補完つきの名前の欄。check は名前（空も）を受けるか、受けない理由。決めた値を書いたときだけ changed
pub fn name_edit<T: Named>(
    ui: &mut Ui,
    s: &mut String,
    width: f32,
    hint: &str,
    items: &[T],
    check: impl Fn(&str) -> Result<(), String>,
) -> Response {
    let id = ui.next_auto_id();
    let sid = id.with("name_comp");
    let mut st: Comp = ui.data(|d| d.get_temp(sid)).unwrap_or_default();
    let mut text = (st.draft.take().filter(|d| d.1 == *s)).map_or_else(|| s.clone(), |d| d.0);
    let now = (text != *s).then(|| text.clone());
    let dropped = crate::widgets::cell_ime::before(ui, id, now.as_deref());
    let mut resp = ui.add(
        egui::TextEdit::singleline(&mut text)
            .id(id)
            .hint_text(hint)
            .desired_width(width),
    );
    if let Some(back) = crate::widgets::cell_ime::after(ui, id, dropped) {
        text = back.unwrap_or_else(|| s.clone());
    }
    crate::widgets::name_field(&resp, hint, &text);
    let typed = resp.changed();
    resp.flags.remove(egui::response::Flags::CHANGED);
    if std::mem::take(&mut st.refocus) {
        resp.request_focus();
    }
    if resp.gained_focus() {
        st.typed = false;
        st.moved = false;
        crate::widgets::cell::undo_to(ui.ctx(), id, Some(s));
    }
    // Ctrl+Z で元の名前に戻ったら、打つ前と同じ
    st.typed = (st.typed || typed) && !(typed && text == *s);
    if typed {
        st.error = None;
    }
    let enter = resp.lost_focus() && ui.input(|x| x.key_pressed(Key::Enter));
    // Tab・候補のクリックでは欄が先にフォーカスを失うので、失ったフレームと、ポインタが一覧の上にある間も見る
    let over = std::mem::take(&mut st.over);
    let mut chosen = false;
    if resp.has_focus() || resp.lost_focus() || over {
        let key = (text.clone(), items.len());
        if st.key.as_ref() != Some(&key) {
            st.list = Arc::new(by_name(items, &text));
            st.key = Some(key);
            st.pick = 0;
            st.moved = false;
        }
        let m = st.list.clone();
        let exact = m.iter().any(|x| x.0.eq_ignore_ascii_case(text.trim()));
        let (up, down, tab) = ui.input(|x| {
            (
                x.key_pressed(Key::ArrowUp),
                x.key_pressed(Key::ArrowDown),
                x.key_pressed(Key::Tab),
            )
        });
        let tab = tab && (st.typed || st.moved);
        if up && st.pick > 0 {
            st.pick -= 1;
            st.moved = true;
        }
        if down && st.pick + 1 < m.len() {
            st.pick += 1;
            st.moved = true;
        }
        if st.error.is_none() && !m.is_empty() && !(exact && m.len() == 1) {
            let shown = crate::widgets::choices::Choices {
                scroll_to: (up || down).then_some(st.pick),
                max_height: 240.0,
                ..crate::widgets::choices::Choices::new(&m, st.pick)
            }
            .show(ui, resp.id.with("comp"), resp.rect);
            // クリックで入れたら一覧を閉じる（欄のフォーカスは戻さない）
            // （Enter・Tab で決めたときは、ポインタが一覧の上にあっても閉じる）
            let decided = resp.lost_focus() && !ui.input(|x| x.pointer.any_down());
            st.over = shown.hovered && shown.clicked.is_none() && !decided;
            let set = if let Some(k) = shown.clicked {
                m.get(k)
            } else if tab || (enter && st.moved) {
                st.refocus = tab;
                m.get(st.pick)
            } else {
                None
            };
            if let Some(n) = set {
                text = n.0.clone();
                // 選んだ候補は、続けて打てるように欄に残るときも、すぐ書く
                chosen = true;
            }
        }
    } else {
        st.key = None;
    }
    let esc = ui.input(|i| i.key_pressed(Key::Escape));
    let why = check(&text).err().filter(|_| text != *s);
    let mut open = resp.has_focus() || st.refocus || st.over;
    if (chosen || !open) && !esc && text != *s {
        match &why {
            None => {
                s.clone_from(&text);
                resp.mark_changed();
            }
            Some(e) if enter => {
                st.error = Some(e.clone());
                st.refocus = true;
                open = true;
            }
            Some(e) => crate::widgets::refuse(ui.ctx(), e.clone()),
        }
    }
    if open && !esc {
        if let Some(e) = &st.error {
            crate::widgets::cell::show_error(ui, &resp, e);
        }
        st.draft = Some((text, s.clone()));
    } else {
        st.error = None;
    }
    ui.data_mut(|d| d.insert_temp(sid, st));
    // 今の値が受けない名前なら、打っていなくても
    if let Some(e) = why.or_else(|| check(s).err()) {
        let c = ui.visuals().warn_fg_color;
        ui.label(RichText::new("⚠").color(c)).on_hover_text(e);
    }
    resp
}
