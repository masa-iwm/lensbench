//! カメラ・光源・ステージの品の一覧の行: 品の中身から仕様（`pixel_um`・`qe_peak`・`wavelength_nm` など）を作り、
//! 波長ごとの量子効率で絞る（`qe@633>0.5`）ための量子効率の表を行に載せる。

use lensbench_project::device_item::{CameraItem, LightItem, QeFrom, SensorSpec, StageItem};
use lensbench_project::light::SensorQe;
use lensbench_project::light::{PixelPitch, Qe};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// カメラの品の、品の中身から作る仕様（名前 → 値）。センサが引けなければ空。長方形の画素の `pixel_um` は [x, y] で、
/// 範囲の仕様として比べる（`pixel_um<=3` は小さい方の辺が 3 µm 以下）
pub fn camera_specs(c: &CameraItem, sensors: &BTreeMap<String, SensorSpec>) -> Map<String, Value> {
    let mut m = Map::new();
    let Ok(s) = c.sensor_spec(sensors) else {
        return m;
    };
    m.insert(
        "pixel_um".into(),
        match s.pixel_um {
            PixelPitch::Square(p) => json!(p),
            PixelPitch::Rect(r) => json!(r),
        },
    );
    m.insert("pixels_x".into(), json!(s.pixels[0]));
    m.insert("pixels_y".into(), json!(s.pixels[1]));
    let mp = s.pixels[0] as f64 * s.pixels[1] as f64 * 1e-6;
    m.insert("megapixels".into(), json!((mp * 100.0).round() / 100.0));
    if !c.sensor_model.is_empty() {
        m.insert("sensor_model".into(), json!(c.sensor_model));
    }
    m.insert("filter".into(), json!(s.filter.name()));
    m.insert(
        "sensor_diag_mm".into(),
        json!((s.diagonal_mm() * 1000.0).round() / 1000.0),
    );
    if let Some(q) = &s.qe {
        let (peak, _) = q.peak();
        if peak.is_finite() {
            m.insert("qe_peak".into(), json!(peak));
        }
    }
    // QE の資料が無い品は none（一覧の「QE なし」の印）
    m.insert(
        "qe_from".into(),
        json!(s.qe_from.as_ref().map_or("none", QeFrom::name)),
    );
    if let Ok(Some((_, md))) = c.mode_of(None) {
        m.insert("full_well".into(), json!(md.full_well));
        m.insert("read_noise".into(), json!(md.read_noise));
    }
    if let Some(b) = c.modes.values().map(|x| x.bits).max() {
        m.insert("bits".into(), json!(b));
    }
    if !c.mount.is_empty() {
        m.insert("mount".into(), json!(c.mount));
    }
    if let Some(sh) = c.shutter {
        m.insert("shutter".into(), json!(sh));
    }
    m
}

/// 行に載せる量子効率（色の名前 → 表。モノクロ・偏光は名前が空）。`qe@…` の絞り込みが読む。1 点だけの量子効率
/// （`single_point`）は測った波長の 1 行の表にする（ほかの波長の `qe@` には当たらない）
pub fn qe_row(c: &CameraItem, sensors: &BTreeMap<String, SensorSpec>) -> Option<Value> {
    let s = c.sensor_spec(sensors).ok()?;
    Some(match s.qe.as_ref()? {
        SensorQe::One(Qe::Flat(q)) => match s.qe_from {
            Some(QeFrom::SinglePoint { um }) => json!({ "": [[um, q]] }),
            // 検査で single_point だけに限っている
            _ => return None,
        },
        SensorQe::One(Qe::Table(t)) => json!({ "": t }),
        SensorQe::Rgb(t) => json!({ "r": t.r, "g": t.g, "b": t.b }),
    })
}

/// 光源の品の、品の中身から作る仕様
pub fn light_specs(l: &LightItem) -> Map<String, Value> {
    let mut m = Map::new();
    let (c, w) = l.center_fwhm_um();
    let r = |x: f64| (x * 1e3 * 100.0).round() / 100.0;
    if c.is_finite() {
        m.insert("wavelength_nm".into(), json!(r(c)));
    }
    // 幅は有効 4 桁（0.01 nm に丸めると狭い線幅のレーザーが 0 になる）。幅 0（半値を横切らない表）は 0 のまま
    if w.is_finite() {
        m.insert("fwhm_nm".into(), json!(sig4(w * 1e3)));
    }
    if let Some(p) = l.power_max_w {
        m.insert("power_mw".into(), json!(p * 1e3));
    }
    m.insert("class".into(), json!(l.class.as_str()));
    if !l.fiber.is_empty() {
        m.insert("fiber".into(), json!(l.fiber));
    }
    m.insert("spectrum_from".into(), json!(l.spectrum_from.name()));
    m
}

/// ステージの品の、品の中身から作る仕様（`motion`・`travel`・`resolution`。直動は mm、回転は度）
pub fn stage_specs(st: &StageItem) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("motion".into(), json!(st.motion.name()));
    if let Some(t) = st.travel {
        m.insert("travel".into(), json!(t));
    }
    if let Some(r) = st.resolution {
        m.insert("resolution".into(), json!(r));
    }
    m
}

/// 有効 4 桁に丸める（0 はそのまま）。10 の負の冪を掛けないので 12350.000000000002 のような端数が出ない
fn sig4(x: f64) -> f64 {
    if x == 0.0 {
        return 0.0;
    }
    let e = 3 - x.abs().log10().floor() as i32;
    if e >= 0 {
        let k = 10f64.powi(e);
        (x * k).round() / k
    } else {
        let k = 10f64.powi(-e);
        (x / k).round() * k
    }
}

/// 行の量子効率 `qe`（[`qe_row`]）の、色 ch（空はモノクロ・偏光）・波長 l [µm] の値。表の外は None
pub fn qe_at(qe: &Value, ch: &str, l: f64) -> Option<f64> {
    let v = qe.get(ch)?;
    let t: Vec<[f64; 2]> = serde_json::from_value(v.clone()).ok()?;
    // nm から µm への換算の丸め（350 nm → 0.35000000000000003 など）で、表の端の一致が外れないよう、
    // 端から 1e-9 µm までは端の値にする
    const EDGE: f64 = 1e-9;
    let l = match (t.first(), t.last()) {
        (Some(a), _) if l < a[0] && a[0] - l <= EDGE => a[0],
        (_, Some(b)) if l > b[0] && l - b[0] <= EDGE => b[0],
        _ => l,
    };
    lensbench_project::light::interp(&t, l)
}

/// 仕様の名前 `qe@633`・`qe_g@633`（波長 [nm] の量子効率）を (色, 波長 µm) に。ほかの名前は None
pub fn parse_qe_name(name: &str) -> Option<(String, f64)> {
    let (head, nm) = name.split_once('@')?;
    let ch = match head.trim() {
        "qe" => "",
        "qe_r" => "r",
        "qe_g" => "g",
        "qe_b" => "b",
        _ => return None,
    };
    let nm: f64 = nm.trim().parse().ok()?;
    (nm > 0.0 && nm.is_finite()).then(|| (ch.to_string(), nm * 1e-3))
}
