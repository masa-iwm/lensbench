//! 欄に書いている途中に届いたキーの操作（タブ・文書・作業の場を替える、保存、計算など）を、欄が値を決めるまで待たせる。
//! 欄は、描かれているフレームでフォーカスを失ったときに値を決める。先に操作を当てると、欄が描かれなくなって書いた値が
//! 消えたり、書く前の値で保存・計算したりする

use super::*;

/// 待たせている操作（窓ごとに 1 つ）
#[derive(Default)]
pub(super) struct HeldKeys(Vec<Msg>);

impl HeldKeys {
    /// パネルを描く前に、届いた操作 `new` を渡す。`typing` は値を決める欄に書いている途中か。描く前に当てる操作と、
    /// 描いた後に当てる操作を返す。
    /// 書いている途中なら、このフレームの字まで欄が受け、次のフレームでフォーカスを外して欄が決めた後に当てる
    pub(super) fn pass(
        &mut self,
        ctx: &egui::Context,
        typing: bool,
        new: Vec<Msg>,
    ) -> (Vec<Msg>, Vec<Msg>) {
        if !self.0.is_empty() {
            ctx.memory_mut(|m| m.stop_text_input());
            ctx.request_repaint();
            let mut due = std::mem::take(&mut self.0);
            due.extend(new);
            return (Vec::new(), due);
        }
        if typing && !new.is_empty() {
            ctx.request_repaint();
            self.0 = new;
            return Default::default();
        }
        (new, Vec::new())
    }

    /// 待たせている操作があるか
    pub(super) fn waiting(&self) -> bool {
        !self.0.is_empty()
    }
}
