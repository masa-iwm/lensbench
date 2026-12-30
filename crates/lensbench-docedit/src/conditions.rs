//! 計算の条件（視野・波長・像面を置く所）: 文書に 1 つの「条件の帯」と、解析のカードごとに留めた値。画面に依らない。
//!
//! カードは留めていなければ帯に従い（[`effective`]）、留めると自分の値を持つ。番号は 1 始まりで、0 は全視野・多色
//! （serve の `analyze` に `field`・`wave` を渡さない）。状態は文書の見え方（`gui.view` の `state`）が全体で 1 つ持つ

use lensbench_core::system::ImageAt;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// 視野と波長と、像面を置く所の選び
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Conds {
    /// 視野の番号（1 始まり、0 は全視野）
    pub field: usize,
    /// 波長の番号（1 始まり、0 は多色）
    pub wave: usize,
    /// 途中の面に置いた像面（None は像面のまま）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageAt>,
}

/// 解析が条件のうちどれで変わるか
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Takes {
    /// 視野・波長を選べる
    pub sel: bool,
    /// 像面で決まる（`image_at` を受ける）
    pub image: bool,
}

impl Takes {
    /// 帯に従う物があるか（留めるボタンを出すか）
    pub fn any(self) -> bool {
        self.sel || self.image
    }
}

/// 解析の設定の、像面を置く所の鍵（serve の `analyze` と同じ）
pub const IMAGE_KEY: &str = "image_at";

impl Conds {
    /// 系の視野 nf 個・波長 nw 個の外の番号は全部（0）に戻す（視野・波長を消した後も計算できるように）
    pub fn within(self, nf: usize, nw: usize) -> Conds {
        Conds {
            field: if self.field <= nf { self.field } else { 0 },
            wave: if self.wave <= nw { self.wave } else { 0 },
            image: self.image,
        }
    }

    /// 解析 takes が受けない条件を外した値
    pub fn only(self, takes: Takes) -> Conds {
        Conds {
            field: if takes.sel { self.field } else { 0 },
            wave: if takes.sel { self.wave } else { 0 },
            image: self.image.filter(|_| takes.image),
        }
    }

    /// 解析の設定 m に入れる（全部・像面のままのものは入れない）
    pub fn put(&self, m: &mut Map<String, Value>) {
        for (k, n) in [("field", self.field), ("wave", self.wave)] {
            if n > 0 {
                m.insert(k.into(), Value::from(n));
            }
        }
        if let Some(v) = self
            .image
            .as_ref()
            .and_then(|a| serde_json::to_value(a).ok())
        {
            m.insert(IMAGE_KEY.into(), v);
        }
    }

    /// 解析の設定 m から、解析 takes の条件を取り出す（読めない値は m に残す）。1 つも無ければ None
    pub fn take(m: &mut Map<String, Value>, takes: Takes) -> Option<Conds> {
        let mut c = Conds::default();
        let mut any = false;
        for (k, to) in [("field", &mut c.field), ("wave", &mut c.wave)] {
            let n = m.get(k).and_then(Value::as_u64).filter(|_| takes.sel);
            if let Some(n) = n {
                *to = n as usize;
                m.shift_remove(k);
                any = true;
            }
        }
        let v = m.get(IMAGE_KEY).filter(|_| takes.image);
        if let Some(a) = v.and_then(|v| serde_json::from_value(v.clone()).ok()) {
            c.image = Some(a);
            m.shift_remove(IMAGE_KEY);
            any = true;
        }
        any.then_some(c)
    }
}

/// カードが使う条件: 留めた値があればそれ、無ければ帯の値
pub fn effective(band: &Conds, pin: Option<&Conds>) -> Conds {
    pin.unwrap_or(band).clone()
}
