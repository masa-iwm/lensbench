//! 要素・空気の状態の値（ON/OFF・置き方・取り込みの構成・ブロックの項目・空気の厚さ）を、プロジェクトの
//! `states[].set` と同じ表に、要素・空気の id で持つ。
//!
//! 状態の値を書くとき、要素・空気の id を固める（[`Block::id`]・空気の id）。固めた id が無ければ状態の値も無い
//! （自動の id は要素を足す・消すと変わるので、値の鍵にしない）

use super::{place_fields, Block, ElemKind, StatePlace};
use crate::elem::prelude::*;
use serde_json::{json, Map, Value};

/// 状態の置き方の項目（鏡の傾きは fold、往路を戻る鏡・軸外の鏡は置き方の tilt。ほかは decenter・tilt）
pub(crate) fn place_keys(p: &Block) -> &'static [&'static str] {
    match p.kind() {
        ElemKind::Mirror => &["fold", "tilt"],
        _ => &["decenter", "tilt"],
    }
}

/// 状態の値の表 m から要素 p の偏心・傾きを読む（片方だけなら、もう片方は基本の値）
pub(crate) fn read_place(p: &Block, m: &Map<String, Value>) -> Option<StatePlace> {
    let arr = |v: &Value, i: usize| v.get(i).and_then(Value::as_f64).unwrap_or(0.0);
    if p.kind() == ElemKind::Mirror {
        // 往路を戻るかを後から変えても、持っている方を読む
        let t = m.get("fold").or_else(|| m.get("tilt"))?;
        return Some(StatePlace {
            decenter: [0.0; 2],
            tilt: [arr(t, 0), arr(t, 1), 0.0],
        });
    }
    let (dc, tl) = (m.get("decenter"), m.get("tilt"));
    if dc.is_none() && tl.is_none() {
        return None;
    }
    let base = p.base_place();
    Some(StatePlace {
        decenter: dc.map_or(base.decenter, |v| [arr(v, 0), arr(v, 1)]),
        tilt: tl.map_or(base.tilt, |v| [arr(v, 0), arr(v, 1), arr(v, 2)]),
    })
}

/// 要素 p の偏心・傾き pl を状態の値の項目にする（None はどの項目も外す）
pub(crate) fn place_items(
    p: &Block,
    pl: Option<&StatePlace>,
) -> Vec<(&'static str, Option<Value>)> {
    let keys = place_keys(p);
    let Some(pl) = pl else {
        return keys.iter().map(|k| (*k, None)).collect();
    };
    match p.kind() {
        ElemKind::Mirror if p.mirror().own_tilt() => vec![
            ("fold", None),
            ("tilt", Some(json!([pl.tilt[0], pl.tilt[1], 0.0]))),
        ],
        ElemKind::Mirror => vec![
            ("tilt", None),
            ("fold", Some(json!([pl.tilt[0], pl.tilt[1]]))),
        ],
        _ => vec![
            ("decenter", Some(json!(pl.decenter))),
            ("tilt", Some(json!(pl.tilt))),
        ],
    }
}

/// 状態の値（置き方・構成）の読み書き（要素のブロック [`lensbench_project::Block`] に）
pub trait StateEdit {
    /// 状態ごとに偏心・傾きを変えられる要素か（置き方を持つ要素と鏡）
    fn has_state_place(&self) -> bool;
    /// 状態によらない偏心・傾き（鏡はブロックの傾き）
    fn base_place(&self) -> StatePlace;
    /// 状態によらない偏心・傾きを pl に（鏡はブロックの傾き）
    fn set_base_place(&mut self, pl: StatePlace);
}

impl StateEdit for Block {
    fn has_state_place(&self) -> bool {
        place_fields(self.kind()) || self.kind() == ElemKind::Mirror
    }

    fn base_place(&self) -> StatePlace {
        if self.kind() == ElemKind::Mirror {
            let [x, y] = self.mirror_tilt();
            return StatePlace {
                decenter: [0.0; 2],
                tilt: [x, y, 0.0],
            };
        }
        StatePlace {
            decenter: self.decenter(),
            tilt: self.tilt(),
        }
    }

    fn set_base_place(&mut self, pl: StatePlace) {
        if self.kind() == ElemKind::Mirror {
            self.set_mirror_tilt([pl.tilt[0], pl.tilt[1]]);
        } else {
            self.set_decenter(pl.decenter);
            self.set_tilt(pl.tilt);
        }
    }
}

/// 状態の出どころ src が要素 p の出どころと構成の番号だけ違えば、その番号
pub(crate) fn config_of(p: &Block, src: &Value) -> Option<usize> {
    let mut f: lensbench_project::ImportFile = serde_json::from_value(src["file"].clone()).ok()?;
    let k = f.config;
    let base = p.import_file()?;
    f.config = base.config;
    (&f == base).then_some(k)
}
