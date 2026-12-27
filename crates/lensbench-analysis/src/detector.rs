//! 見ている系の像面に置いた検出器のセンサ（[`Source::detector_block`] の検出器の `sensor`）。
//!
//! 結果の読み方だけを変える解析（MTF のナイキストの印、スポット図の画素の升、イメージシミュレーションの画素など）が暗黙に読む。
//! 追跡は変えない。検出器が無い・センサを持たない種類・.zmx・系だけを渡したときは None で、解析は今のまま。
//! 暗黙に読むものなので、センサが読めないとき（カタログのカメラの参照でカタログを渡していないなど）も解析は止めない
//! （[`DetectorPixels::of`] は理由を注意にして None）。

use crate::registry::{Cx, Variant};
use lensbench_core::{Error, Result};
use serde_json::Value;

/// 検出器のセンサの画素
#[derive(Debug, Clone, PartialEq)]
pub struct DetectorPixels {
    /// 検出器のブロックの id
    pub id: String,
    /// 画素の大きさ [µm]（x, y）
    pub pixel_um: [f64; 2],
    /// 画素の数（x, y）
    pub pixels: [u32; 2],
}

impl DetectorPixels {
    /// 画素の大きさ [mm]（x, y）
    pub fn pixel_mm(&self) -> [f64; 2] {
        [self.pixel_um[0] * 1e-3, self.pixel_um[1] * 1e-3]
    }

    /// センサの面の大きさ [mm]（x, y）
    pub fn size_mm(&self) -> [f64; 2] {
        let p = self.pixel_mm();
        [p[0] * self.pixels[0] as f64, p[1] * self.pixels[1] as f64]
    }

    /// ナイキスト周波数 [cycles/mm]（x, y）: 1 / (2 × 画素)
    pub fn nyquist_cycles_mm(&self) -> [f64; 2] {
        let p = self.pixel_mm();
        [0.5 / p[0], 0.5 / p[1]]
    }

    /// 検出器のブロックの JSON（`sensor` は値に置き換えたもの）から。`sensor` の無い種類は None
    pub fn from_block(d: &Value) -> Result<Option<DetectorPixels>> {
        let Some(s) = d.get("sensor") else {
            return Ok(None);
        };
        let id = d
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let bad = |what: &str| Error::Invalid(format!("detector {id}: sensor {what}"));
        let pixel_um = match s.get("pixel_um") {
            Some(Value::Number(n)) => {
                let p = n.as_f64().ok_or_else(|| bad("pixel_um"))?;
                [p, p]
            }
            Some(Value::Array(a)) if a.len() == 2 => [
                a[0].as_f64().ok_or_else(|| bad("pixel_um"))?,
                a[1].as_f64().ok_or_else(|| bad("pixel_um"))?,
            ],
            _ => return Err(bad("pixel_um")),
        };
        let pixels = match s.get("pixels").and_then(Value::as_array) {
            Some(a) if a.len() == 2 => {
                let n = |v: &Value| {
                    v.as_u64()
                        .and_then(|x| u32::try_from(x).ok())
                        .ok_or_else(|| bad("pixels"))
                };
                [n(&a[0])?, n(&a[1])?]
            }
            _ => return Err(bad("pixels")),
        };
        if !pixel_um.iter().all(|p| *p > 0.0 && p.is_finite()) {
            return Err(bad("pixel_um"));
        }
        Ok(Some(DetectorPixels {
            id,
            pixel_um,
            pixels,
        }))
    }

    /// [`DetectorPixels::try_of`] の、読めなければ理由を notes に足して None。読めればカタログのカメラの品の値の
    /// 出どころの注意を notes に
    pub fn of(cx: &Cx<'_>, notes: &mut Vec<String>) -> Option<DetectorPixels> {
        match Self::try_of_noted(cx, notes) {
            Ok(d) => d,
            Err(e) => {
                notes.push(format!("the sensor of the detector is not used: {e}"));
                None
            }
        }
    }

    /// 解析する系（読み込んだ光束・状態・経路）の像面の検出器のセンサ。系だけを渡したとき・.zmx・検出器が無いときは None
    pub fn try_of(cx: &Cx<'_>) -> Result<Option<DetectorPixels>> {
        Self::try_of_noted(cx, &mut Vec::new())
    }

    /// [`DetectorPixels::try_of`] の、センサを読めたらカタログの品の注意を notes に
    fn try_of_noted(cx: &Cx<'_>, notes: &mut Vec<String>) -> Result<Option<DetectorPixels>> {
        let Some(src) = cx.source else {
            return Ok(None);
        };
        let Some((det, det_notes)) = src.detector_block(&Variant::default())? else {
            return Ok(None);
        };
        let d = match &det {
            Some(d) => Self::from_block(d)?,
            None => None,
        };
        if d.is_some() {
            notes.extend(det_notes);
        }
        Ok(d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_square_and_rect_pixels() {
        let d = json!({"type": "camera", "id": "cam", "sensor": {"pixel_um": 3.45, "pixels": [2448, 2048], "qe": 0.7}});
        let p = DetectorPixels::from_block(&d).unwrap().unwrap();
        assert_eq!(p.id, "cam");
        assert_eq!(p.pixel_um, [3.45, 3.45]);
        assert_eq!(p.pixels, [2448, 2048]);
        let n = p.nyquist_cycles_mm();
        assert!((n[0] - 1.0 / (2.0 * 3.45e-3)).abs() < 1e-9);
        let d = json!({"id": "c", "sensor": {"pixel_um": [2.0, 4.0], "pixels": [10, 20], "qe": 1}});
        let p = DetectorPixels::from_block(&d).unwrap().unwrap();
        assert_eq!(p.size_mm(), [0.02, 0.08]);
    }

    #[test]
    fn no_sensor_is_none() {
        assert!(
            DetectorPixels::from_block(&json!({"type": "other", "id": "x"}))
                .unwrap()
                .is_none()
        );
    }
}
