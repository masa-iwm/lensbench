//! 像面を近軸の焦点（軸上の物点の近軸像）へ動かすところの決まり

use serde_json::Value;

/// 像面を近軸の焦点へ動かす頼み
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refocus {
    /// 要素を足した続き: 像が近くに実像としてできるときだけ動かす（[`FocusPoint::near`]）
    Added,
    /// メニューで選んだ: どこにあっても動かす。無ければ誤り
    Asked,
}

/// 像面の前の面から見た、軸上の物点の近軸像
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FocusPoint {
    /// 面の局所の z（面の表の厚みと同じ向き。鏡が奇数枚なら光の進む向きと逆）
    pub z: f64,
    /// 光の進む向きに正の距離（空気のブロックの厚み）
    pub gap: f64,
    /// 焦点距離（アフォーカルなら無い）
    efl: Option<f64>,
}

/// 要素を足した続きで像面を動かす距離の上限（焦点距離の倍数。物体が焦点のすぐ近くにあると、像ははるか遠くになる）
const NEAR: f64 = 100.0;

impl FocusPoint {
    /// 像面の前の面までの cardinal の結果 v から。光が軸に平行なら（像が無限遠なら）None
    pub fn of(v: &Value) -> Option<FocusPoint> {
        let z = v.get("paraxial_image")?.as_f64()?;
        // 像の空間の屈折率は、鏡が奇数枚なら負
        let n = v.pointer("/index/image")?.as_f64()?;
        let efl = v.get("efl").and_then(Value::as_f64);
        (z.is_finite() && n != 0.0).then(|| FocusPoint {
            z,
            gap: if n < 0.0 { -z } else { z },
            efl: efl.filter(|f| f.is_finite()),
        })
    }

    /// 頼み how で動かしてよいか
    pub fn allows(&self, how: Refocus) -> bool {
        how == Refocus::Asked || self.near()
    }

    /// 近くの実像か
    fn near(&self) -> bool {
        self.gap > 0.0 && self.efl.is_none_or(|f| self.gap <= NEAR * f.abs())
    }
}
