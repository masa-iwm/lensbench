//! 要素の欄の、状態で変わる値（ON/OFF・置き方・取り込みの構成）を組合せから読み、欄で変えたら書き戻す

use super::Combo;

/// 要素の欄の、状態で変わる値（欄の前に組合せから読み、欄で変わったら [`ElemState::write`] で書く）
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ElemState {
    /// 今の状態の ON/OFF
    pub(crate) on: bool,
    /// 今の状態の偏心・傾き
    pub(crate) place: crate::combo::StatePlace,
    /// 今の状態の .zmx の取り込みの構成の番号
    pub(crate) config: usize,
    /// 今の状態で変えた値があるか
    pub(crate) own: bool,
    /// 「基本の値に従う」を押した
    pub(crate) clear: bool,
}

impl ElemState {
    pub(crate) fn read(c: &Combo, l: &[usize], st: Option<&str>) -> Self {
        ElemState {
            on: c.on_in(l, st),
            place: c.place_in(l, st),
            config: c.config_in(l, st),
            own: st.is_some_and(|n| c.has_state_values(l, n)),
            clear: false,
        }
    }

    /// before から変わった値を組合せに書く（状態 st を選んでいればその状態の値）
    pub(crate) fn write(&self, before: &Self, c: &mut Combo, l: &[usize], st: Option<&str>) {
        if self.on != before.on {
            match st {
                Some(n) => c.set_state_on(l, n, Some(self.on)),
                None => {
                    if let Some(p) = c.get_mut(l) {
                        p.set_on(self.on);
                    }
                }
            }
        }
        if self.place != before.place {
            c.set_place(l, st, self.place);
        }
        if self.config != before.config {
            match st {
                Some(n) => c.set_state_config(l, n, Some(self.config)),
                None => {
                    if let Some(p) = c.get_mut(l) {
                        p.set_zmx_config(self.config);
                    }
                }
            }
        }
        if let Some(n) = st.filter(|_| self.clear) {
            c.clear_state(l, n);
        }
    }
}
