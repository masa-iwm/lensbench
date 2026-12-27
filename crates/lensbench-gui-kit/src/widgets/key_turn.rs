//! 表がキーを受ける番。画面に表がいくつあっても、番を持つのは最後に取った 1 つだけ（ほかの表から移ってきたとき、
//! 元の表が同じキーを受けて別の値を書き換えないように）

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use egui::{FocusDirection, LayerId, Order, Popup, Ui, ViewportId};

thread_local! {
    /// 最後に渡した番号
    static LAST: Cell<u64> = const { Cell::new(0) };
    /// 今持っている表の番号（0 は誰も持たない）
    static HOLDER: Cell<u64> = const { Cell::new(0) };
}

/// 1 つの表の番
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyTurn(u64);

impl KeyTurn {
    /// 番を取った状態
    pub fn taken() -> KeyTurn {
        let mut t = KeyTurn::default();
        t.take();
        t
    }

    /// 番を取る（前に持っていた表は受けなくなる）
    pub fn take(&mut self) {
        if !self.held() {
            self.0 = LAST.get() + 1;
            LAST.set(self.0);
            HOLDER.set(self.0);
        }
    }

    /// ほかの表が持っていなければ番を取る。打ちかけの値の確定・取り消しの後に使う（ほかの表のセルを押して確定した
    /// ときは、押した表の番のまま）
    pub fn take_if_free(&mut self) {
        if HOLDER.get() == 0 {
            self.take();
        }
    }

    /// 番を手放す（番号は残す。[`Held::give_back`] で戻る）
    pub fn release(&mut self) {
        if self.held() {
            HOLDER.set(0);
        }
    }

    /// 番を持っている
    pub fn held(&self) -> bool {
        self.0 != 0 && self.0 == HOLDER.get()
    }
}

/// 表のキーと、ほかの部品のキーの仲立ち（窓ごと）
///
/// - 何にもフォーカスが無いときの Tab は、egui がフレームの初めに描く部品（上の帯のメニュー）へフォーカスを移すのに使い、
///   後に描く表には届かない。番を持つ表がセルを選んでいれば、描く前に egui の移動をやめて表に残す
/// - 確かめなどの窓（`egui::Window`）が表の上に出たら、表の番を預かる。窓が消えたら返す。窓を出したまま表を押せば、
///   表がまた番を取る
#[derive(Default)]
struct TableKeys(HashMap<ViewportId, Keys>);

#[derive(Default)]
struct Keys {
    /// 次のフレームの Tab を表で使う
    tab: bool,
    /// 前のフレームに出ていた窓（まだ見ていなければ None）
    windows: Option<HashSet<LayerId>>,
    /// 預かった番と、そのとき出た窓
    lent: Option<(Held, HashSet<LayerId>)>,
}

impl egui::Plugin for TableKeys {
    fn debug_name(&self) -> &'static str {
        "lensbench table keys"
    }

    fn on_begin_pass(&mut self, ui: &mut Ui) {
        let Some(k) = self.0.get_mut(&ui.ctx().viewport_id()) else {
            return;
        };
        // 表を描かなくなったら続けない（次のフレームも要るなら、表が描いた後にまた頼む）
        if std::mem::take(&mut k.tab) && HOLDER.get() != 0 && free(ui) {
            ui.memory_mut(|m| m.move_focus(FocusDirection::None));
        }
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        let Some(k) = self.0.get_mut(&ui.ctx().viewport_id()) else {
            return;
        };
        let now: HashSet<LayerId> = ui.memory(|m| {
            m.layer_ids()
                .filter(|l| l.order == Order::Middle && m.areas().is_visible(l))
                .collect()
        });
        if let Some(was) = k.windows.replace(now.clone()) {
            let new: HashSet<LayerId> = now.difference(&was).copied().collect();
            if !new.is_empty() && HOLDER.get() != 0 {
                k.lent = Some((Held::now(), new));
                HOLDER.set(0);
            }
        }
        if let Some((held, _)) = k.lent.take_if(|(_, over)| over.is_disjoint(&now)) {
            held.give_back();
        }
    }
}

/// 番を持つ表がキーを使えるか: どの部品にもフォーカスが無く、答えを待つ窓（モーダル）・メニュー・候補の一覧も出ていない
pub fn free(ui: &Ui) -> bool {
    ui.memory(|m| m.focused().is_none() && m.top_modal_layer().is_none())
        && !Popup::is_any_open(ui.ctx())
}

/// 次のフレームの Tab・Shift+Tab を表で使う。番を持ち、セルを選んでいる表が、描くたびに呼ぶ
pub fn keep_tab(ui: &Ui) {
    let ctx = ui.ctx();
    // 同じ型は二度目以降は足されない
    if ctx.with_plugin(|_: &mut TableKeys| ()).is_none() {
        ctx.add_plugin(TableKeys::default());
    }
    let win = ctx.viewport_id();
    ctx.with_plugin(|p: &mut TableKeys| p.0.entry(win).or_default().tab = true);
}

/// 今の番の控え。表の上に浮かせた欄が開くときに取り、閉じるときに戻す
#[derive(Debug, Clone, Copy, Default)]
pub struct Held(u64);

impl Held {
    pub fn now() -> Held {
        Held(HOLDER.get())
    }

    /// 控えた表に番を戻す（ほかの表が持っていれば、そのまま）
    pub fn give_back(self) {
        if HOLDER.get() == 0 {
            HOLDER.set(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Held, KeyTurn};

    #[test]
    fn the_turn_comes_back() {
        let (mut a, mut b) = (KeyTurn::taken(), KeyTurn::default());
        let was = Held::now();
        a.release();
        assert!(!a.held());
        was.give_back();
        assert!(a.held());
        a.release();
        b.take();
        was.give_back();
        assert!(b.held() && !a.held());
    }

    #[test]
    fn only_the_last_taker_holds() {
        let (mut a, mut b) = (KeyTurn::default(), KeyTurn::default());
        assert!(!a.held() && !b.held());
        a.take();
        assert!(a.held());
        b.take();
        assert!(b.held() && !a.held());
        a.release();
        assert!(b.held());
        a.take();
        assert!(a.held() && !b.held());
        b.take_if_free();
        assert!(a.held() && !b.held());
        a.release();
        assert!(!a.held() && !b.held());
        b.take_if_free();
        assert!(b.held());
    }
}
