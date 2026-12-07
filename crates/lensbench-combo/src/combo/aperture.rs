//! 開口・遮蔽の要素（[`ElemKind::Aperture`]）: 開口を 1 つ持つ面のブロック（`surfaces` の面 1 つ）をそのまま持つ
//! （文書モデル 3 段目）。形と寸法はブロックの面の `aperture` から読み、欄はそこへ書く

use serde_json::{json, Value};

use super::{ApData, ApShape, ElemKind, Pick};

impl Pick {
    /// 開口の面の `aperture`
    fn ap_json(&self) -> &Value {
        &self.extra["surfaces"][0]["aperture"]
    }

    fn ap_f(&self, k: &str) -> f64 {
        self.ap_json()[k].as_f64().unwrap_or(0.0)
    }

    /// 開口の形と寸法（開口の要素でなければ既定）
    pub fn ap(&self) -> ApData {
        let a = self.ap_json();
        let d = ApData::DEFAULT;
        match a["type"].as_str() {
            Some(t @ ("circular" | "obscuration")) => ApData {
                shape: if t == "circular" {
                    ApShape::Circle
                } else {
                    ApShape::Obscuration
                },
                min: self.ap_f("min"),
                ..d
            },
            Some(t @ ("rect" | "ellipse")) => ApData {
                shape: if t == "rect" {
                    ApShape::Rect
                } else {
                    ApShape::Ellipse
                },
                half: [self.ap_f("hx"), self.ap_f("hy")],
                ..d
            },
            Some("spider") => ApData {
                shape: ApShape::Spider,
                spider_width: self.ap_f("width"),
                spider_arms: a["arms"].as_u64().unwrap_or(1) as u32,
                ..d
            },
            _ => d,
        }
    }

    /// 開口の偏心（`aperture` の dx・dy）
    pub fn ap_dec(&self) -> [f64; 2] {
        [self.ap_f("dx"), self.ap_f("dy")]
    }

    /// 円の開口・遮蔽の外径、スパイダーの図の半径（面の semi から偏心を引いたもの）
    pub fn ap_semi(&self) -> f64 {
        match self.ap().shape {
            ApShape::Circle | ApShape::Obscuration => self.ap_f("max"),
            ApShape::Spider => {
                let [dx, dy] = self.ap_dec();
                self.extra["surfaces"][0]["semi"].as_f64().unwrap_or(0.0) - dx.hypot(dy)
            }
            ApShape::Rect | ApShape::Ellipse => 0.0,
        }
    }

    /// 開口の形・寸法・外径 semi・偏心 dec を面の `aperture` に書き、面の semi を図の縦の広がりにする
    /// （面のほかの項目は残す）
    pub fn set_ap(&mut self, ap: ApData, semi: f64, dec: [f64; 2]) {
        let [dx, dy] = dec;
        let a = match ap.shape {
            ApShape::Circle => json!({
                "type": "circular", "min": ap.min.max(0.0), "max": semi, "dx": dx, "dy": dy,
            }),
            ApShape::Rect => {
                json!({ "type": "rect", "hx": ap.half[0], "hy": ap.half[1], "dx": dx, "dy": dy })
            }
            ApShape::Ellipse => json!({
                "type": "ellipse", "hx": ap.half[0], "hy": ap.half[1], "dx": dx, "dy": dy,
            }),
            ApShape::Obscuration => json!({
                "type": "obscuration", "min": ap.min.max(0.0), "max": semi, "dx": dx, "dy": dy,
            }),
            ApShape::Spider => json!({
                "type": "spider", "width": ap.spider_width.max(0.0), "arms": ap.spider_arms.max(1),
                "dx": dx, "dy": dy,
            }),
        };
        if !self.extra["surfaces"][0].is_object() {
            self.extra = json!({ "type": "surfaces", "surfaces": [{ "t": 0.0 }] });
        }
        let sf = &mut self.extra["surfaces"][0];
        sf["aperture"] = a;
        sf["semi"] = json!(extent(ap, semi, dec));
    }

    /// 開口・遮蔽の、図の縦の広がり（光軸から）。外の縁
    pub fn ap_extent(&self) -> f64 {
        extent(self.ap(), self.ap_semi(), self.ap_dec())
    }
}

fn extent(ap: ApData, semi: f64, dec: [f64; 2]) -> f64 {
    let h = match ap.shape {
        ApShape::Rect | ApShape::Ellipse => ap.half[0].hypot(ap.half[1]),
        // スパイダーの腕は無限に伸びるので、図では半径（semi）まで
        ApShape::Circle | ApShape::Obscuration | ApShape::Spider => semi,
    };
    h + dec[0].hypot(dec[1])
}

/// ブロックが開口の要素で持てる面のブロックか（面 1 つ、厚さ 0、知っている形の開口）
pub fn is_aperture_block(b: &Value) -> bool {
    let Some([sf]) = b["surfaces"].as_array().map(Vec::as_slice) else {
        return false;
    };
    b["type"] == "surfaces"
        && sf["t"].as_f64().unwrap_or(0.0) == 0.0
        && matches!(
            sf["aperture"]["type"].as_str(),
            Some("circular" | "obscuration" | "rect" | "ellipse" | "spider")
        )
}

/// 新しい開口の要素（円、外径 5 mm）
pub(super) fn new_aperture(p: &mut Pick) {
    debug_assert_eq!(p.kind, ElemKind::Aperture);
    p.set_ap(ApData::DEFAULT, 5.0, [0.0; 2]);
}
