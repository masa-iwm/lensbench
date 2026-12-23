//! 表がキーを受ける番。画面に表がいくつあっても、番を持つのは最後に取った 1 つだけ（ほかの表から移ってきたとき、
//! 元の表が同じキーを受けて別の値を書き換えないように）

use std::cell::Cell;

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
