//! 欄に書いている途中に届いたキーの操作（タブ・文書・ワークスペースを替える、保存、計算など）を、欄が値を決めるまで待たせる。
//! 欄は、描かれているフレームでフォーカスを失ったときに値を決める。先に操作を当てると、欄が描かれなくなって書いた値が
//! 消えたり、書く前の値で保存・計算したりする

use super::*;

/// 待たせている操作（窓ごとに 1 つ）
#[derive(Default)]
pub(super) struct HeldKeys {
    msgs: Vec<Msg>,
    /// 次のフレームで欄に値を決めさせる
    due: bool,
    /// 前のフレームで、ほかの窓が前に出ていた
    away: bool,
}

/// アプリのほかの窓が前に出ているか（ほかのアプリの窓が前にあるだけなら false。書きかけのまま見比べられるように）
fn other_window_in_front(ctx: &egui::Context) -> bool {
    let me = ctx.viewport_id();
    ctx.input(|i| {
        let mut all = i.raw.viewports.iter();
        all.any(|(id, v)| *id != me && v.focused == Some(true))
    })
}

impl HeldKeys {
    /// パネルを描く前に、届いた操作 `new` を渡す。`typing` は値を決める欄に書いている途中か。描く前に当てる操作と、
    /// 描いた後に当てる操作を返す。
    /// 書いている途中なら、このフレームの字まで欄が受け、次のフレームでフォーカスを外して欄が決めた後に当てる。
    /// アプリのほかの窓が前に出たときも、欄の外を押したときと同じに決めさせる
    pub(super) fn pass(
        &mut self,
        ctx: &egui::Context,
        typing: bool,
        new: Vec<Msg>,
    ) -> (Vec<Msg>, Vec<Msg>) {
        let was = std::mem::replace(&mut self.away, other_window_in_front(ctx));
        let left = self.away && !was;
        if std::mem::take(&mut self.due) {
            ctx.memory_mut(|m| m.stop_text_input());
            ctx.request_repaint();
            let mut due = std::mem::take(&mut self.msgs);
            due.extend(new);
            return (Vec::new(), due);
        }
        if typing && (left || !new.is_empty()) {
            ctx.request_repaint();
            self.due = true;
            self.msgs = new;
            return Default::default();
        }
        (new, Vec::new())
    }

    /// 待たせている操作があるか
    pub(super) fn waiting(&self) -> bool {
        !self.msgs.is_empty()
    }
}
