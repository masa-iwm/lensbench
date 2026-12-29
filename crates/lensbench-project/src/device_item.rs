//! カタログのカメラと光源の品（ユーザーカタログの形の一部）。
//!
//! - カメラ（[`CameraItem`]、品の欄 `camera`）: センサ（[`SensorSpec`]。カタログ全体の `sensors` を型番
//!   `sensor_model` で引くか、品に書く）と、測った条件ごとの値の組 `modes`（[`CameraMode`]、EMVA 1288 の値）、
//!   マウント・フランジバック・カバーガラス・筐体
//! - 光源（[`LightItem`]、品の欄 `light`）: スペクトル（プロジェクトの光源と同じ形）とその出どころ、最大のパワー、出方
//!
//! 品の値は「品の性質」だけで、露光・モード・出すパワーは置いたプロジェクトの側が持つ。品からプロジェクトの
//! センサの形（[`crate::light::Sensor`]）を作るのは [`crate::UserCatalog::camera_sensor`]。

use crate::light::{
    check_table, Channel, Emission, PixelFilter, PixelPitch, PixelPolarizer, Qe, RgbQe, Sensor,
    SensorQe, Spectrum,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// センサ（カタログ全体の `sensors` の値、または品の `camera.sensor`）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SensorSpec {
    /// 画素の大きさ [µm]（数か [x, y]）
    pub pixel_um: PixelPitch,
    /// 画素の数 [x, y]
    pub pixels: [u32; 2],
    /// 画素の上の色・偏光のフィルタ（省略でモノクロ）
    #[serde(default, skip_serializing_if = "SensorFilter::is_mono")]
    pub filter: SensorFilter,
    /// 量子効率: 数（`qe_from` が `single_point` のときだけ）か `[[波長 µm, QE], …]`。カラー（`filter` に bayer か xtrans）は
    /// `{"r": 表, "g": 表, "b": 表}`。偏光（`filter` に polarizer）は、画素の偏光子の透過軸に沿った直線偏光の光での QE
    /// （偏光していない光ではおよそ半分。EMVA 1288 は偏光していない光で測るので、`modes` の `qe_at` はおよそ半分の値になる）。
    /// カラーの偏光（bayer と polarizer の両方）は、色ごとの透過軸に沿った直線偏光での QE。
    /// 省略は QE の資料が無い品（QE を読む解析は QE = 1 として計算し、注意を出す。偽の曲線は書かない）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qe: Option<SensorQe>,
    /// 量子効率の出どころ（`qe` があるときだけ、`qe` と組で）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qe_from: Option<QeFrom>,
}

/// 画素の上のフィルタ（[`SensorSpec::filter`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SensorFilter {
    /// フィルタなし（`"mono"`）
    Plain(PlainFilter),
    /// 色（ベイヤー・X-Trans）と偏光子の格子
    Grid(PixelFilter),
}

impl Default for SensorFilter {
    fn default() -> Self {
        SensorFilter::Plain(PlainFilter::Mono)
    }
}

impl SensorFilter {
    pub fn is_mono(&self) -> bool {
        matches!(self, SensorFilter::Plain(PlainFilter::Mono))
    }
    /// 一覧・検索での名前（`mono`・`bayer`・`xtrans`・`polarizer`・`bayer_polarizer`）
    pub fn name(&self) -> &'static str {
        match self {
            SensorFilter::Plain(PlainFilter::Mono) => "mono",
            SensorFilter::Grid(g) if g.xtrans => "xtrans",
            SensorFilter::Grid(g) => match (g.bayer.is_some(), g.polarizer.is_some()) {
                (true, true) => "bayer_polarizer",
                (true, false) => "bayer",
                (false, true) => "polarizer",
                (false, false) => "none",
            },
        }
    }
    /// 色の並び（ベイヤーか X-Trans）があるか
    pub fn is_color(&self) -> bool {
        matches!(self, SensorFilter::Grid(g) if g.is_color())
    }
    /// 偏光子（偏光センサでなければ None）
    pub fn polarizer(&self) -> Option<&PixelPolarizer> {
        match self {
            SensorFilter::Grid(g) => g.polarizer.as_ref(),
            SensorFilter::Plain(_) => None,
        }
    }
}

/// フィルタなし
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlainFilter {
    Mono,
}

/// 量子効率の出どころ（[`SensorSpec::qe_from`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum QeFrom {
    /// メーカーが数で出している曲線
    VendorTable {
        /// 数を取った所
        url: String,
    },
    /// 同じセンサの別の品の曲線を形に使い、この品の EMVA 1288 の 1 点で縦に合わせた（測った点が無ければそのまま写した）
    SameSensor {
        /// 形を写した元のメーカー
        vendor: String,
        /// 形を写した元のセンサ（そのカタログの `sensors` の名前）
        sensor: String,
        /// 合わせた波長 [µm]。無ければ縦に合わせずにそのまま写した
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scaled_at_um: Option<f64>,
    },
    /// グラフを読み取った
    Digitized {
        /// 元の図
        url: String,
        /// 読み取りの見込みの誤差（量子効率の絶対値、例 0.02）
        error: f64,
    },
    /// 1 つの波長の値だけ（`qe` は数）
    SinglePoint {
        /// 測った波長 [µm]
        um: f64,
    },
    /// 測った相対の分光感度の形を、見積もった高さに合わせた（色どうしの比と波長の形は測った値、絶対値は推定）
    Estimated {
        /// 形を測ったカメラ（この品と別の機種や、何機種かの中央値のことがある）
        shape: String,
        /// 形を測った人
        author: String,
        /// 形の値を取った所
        url: String,
        /// 実際の一番高い量子効率がありそうな範囲（`qe` の一番高い値を含む）
        peak: [f64; 2],
    },
}

impl QeFrom {
    /// 一覧・検索での名前
    pub fn name(&self) -> &'static str {
        match self {
            QeFrom::VendorTable { .. } => "vendor_table",
            QeFrom::SameSensor { .. } => "same_sensor",
            QeFrom::Digitized { .. } => "digitized",
            QeFrom::SinglePoint { .. } => "single_point",
            QeFrom::Estimated { .. } => "estimated",
        }
    }

    /// 解析に出す注意（メーカーの数の曲線でないとき）
    pub fn note(&self) -> Option<String> {
        match self {
            QeFrom::VendorTable { .. } => None,
            QeFrom::SameSensor {
                vendor,
                sensor,
                scaled_at_um: Some(scaled_at_um),
            } => Some(format!(
                "the QE curve is the shape of {vendor} {sensor} scaled at {scaled_at_um} µm"
            )),
            QeFrom::SameSensor {
                vendor,
                sensor,
                scaled_at_um: None,
            } => Some(format!(
                "the QE curve is copied from {vendor} {sensor} (not measured on this camera)"
            )),
            QeFrom::Digitized { error, .. } => Some(format!(
                "the QE curve is read from a graph (about ±{error} in QE)"
            )),
            QeFrom::SinglePoint { um } => Some(format!(
                "the QE is a single value measured at {um} µm (taken as flat)"
            )),
            QeFrom::Estimated {
                shape,
                author,
                peak: [a, b],
                ..
            } => Some(format!(
                "the QE is an estimate: the relative curve of {shape} measured by {author}, scaled to an assumed peak (likely {a} to {b})"
            )),
        }
    }
}

impl SensorSpec {
    /// 値の誤り
    pub fn check(&self) -> Result<(), String> {
        let p = match self.pixel_um {
            PixelPitch::Square(p) => [p; 2],
            PixelPitch::Rect(r) => r,
        };
        if !p.iter().all(|x| *x > 0.0 && x.is_finite()) {
            return Err("sensor pixel_um must be more than 0".into());
        }
        if self.pixels[0] == 0 || self.pixels[1] == 0 {
            return Err("sensor pixels must be 1 or more".into());
        }
        let qe_table = |t: &[[f64; 2]], what: &str| -> Result<(), String> {
            check_table(t, what)?;
            match t.iter().find(|r| r[1] > 1.0) {
                Some(r) => Err(format!("{what}: the QE {} at {} µm is above 1", r[1], r[0])),
                None => Ok(()),
            }
        };
        if let SensorFilter::Grid(g) = &self.filter {
            g.check()?;
        }
        let color = self.filter.is_color();
        let (qe, qe_from) = match (&self.qe, &self.qe_from) {
            (Some(q), Some(f)) => (q, f),
            (None, None) => return Ok(()),
            (Some(_), None) => return Err("sensor qe needs qe_from".into()),
            (None, Some(_)) => return Err("qe_from is only with qe".into()),
        };
        match (qe, color) {
            (SensorQe::One(Qe::Flat(q)), _) => {
                if !(*q >= 0.0 && *q <= 1.0) {
                    return Err(format!("sensor qe {q} (0 to 1)"));
                }
                if !matches!(qe_from, QeFrom::SinglePoint { .. }) {
                    return Err("a single qe value needs qe_from single_point".into());
                }
            }
            (SensorQe::One(Qe::Table(t)), _) => qe_table(t, "sensor qe table")?,
            (SensorQe::Rgb(t), true) => {
                qe_table(&t.r, "sensor qe r")?;
                qe_table(&t.g, "sensor qe g")?;
                qe_table(&t.b, "sensor qe b")?;
            }
            (SensorQe::Rgb(_), false) => return Err("qe r, g and b are for a color sensor".into()),
        }
        if color && !matches!(qe, SensorQe::Rgb(_)) {
            return Err("a color sensor needs qe r, g and b".into());
        }
        if matches!(qe_from, QeFrom::SinglePoint { .. })
            && !matches!(qe, SensorQe::One(Qe::Flat(_)))
        {
            return Err("qe_from single_point needs a single qe value".into());
        }
        match qe_from {
            QeFrom::SameSensor {
                scaled_at_um: Some(l),
                ..
            }
            | QeFrom::SinglePoint { um: l }
                if !(*l > 0.0 && l.is_finite()) =>
            {
                return Err(format!("qe_from wavelength {l} µm (more than 0)"));
            }
            QeFrom::Digitized { error, .. } if !(*error >= 0.0 && error.is_finite()) => {
                return Err(format!("qe_from digitized error {error} (0 or more)"));
            }
            QeFrom::Estimated {
                shape,
                author,
                url,
                peak,
            } => {
                blank("shape", shape)?;
                blank("author", author)?;
                blank("url", url)?;
                if peak[1] > 1.0 {
                    return Err(format!("qe_from estimated peak {} (0 to 1)", peak[1]));
                }
                holds("qe_from: peak", *peak, qe.peak().0)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// センサの面の対角 [mm]
    pub fn diagonal_mm(&self) -> f64 {
        let p = match self.pixel_um {
            PixelPitch::Square(p) => [p; 2],
            PixelPitch::Rect(r) => r,
        };
        let w = p[0] * 1e-3 * self.pixels[0] as f64;
        let h = p[1] * 1e-3 * self.pixels[1] as f64;
        w.hypot(h)
    }
}

/// カメラの測った条件ごとの値の組（[`CameraItem::modes`] の値）。`full_well`・`read_noise`・`bits` は選んだモードから
/// プロジェクトのセンサにそのまま入る。ほかは品の性質として持つだけ（雑音の計算には今は入れない）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CameraMode {
    /// AD 変換のビット数（画素の形式）
    pub bits: u32,
    /// ゲインの設定（データシートの書き方の文字。省略可）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub gain: String,
    /// 値の出どころ
    pub from: ModeFrom,
    /// 飽和の電子数 [e⁻]（EMVA 1288 の飽和容量）
    pub full_well: f64,
    /// 読み出し雑音 [e⁻ rms]（EMVA 1288 の暗時の時間雑音）
    pub read_noise: f64,
    /// カメラが生データにノイズリダクションを掛けている（読み出し雑音が画素の本来の値より低い。使うと注意を出す）
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub noise_reduced: bool,
    /// 系のゲイン K [DN/e⁻]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub k_dn_per_e: Option<f64>,
    /// 暗電流 [e⁻/s]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark_current_e_s: Option<f64>,
    /// 暗時の固定パターン雑音 DSNU [e⁻]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dsnu_e: Option<f64>,
    /// 感度の不均一 PRNU [%]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prnu_pct: Option<f64>,
    /// EMVA 1288 の量子効率の 1 点 [波長 µm, QE]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qe_at: Option<[f64; 2]>,
    /// 最大の SN 比 [dB]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snr_max_db: Option<f64>,
    /// ダイナミックレンジ [dB]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic_range_db: Option<f64>,
    /// 感度の閾値 [e⁻]（EMVA 1288 の absolute sensitivity threshold）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold_e: Option<f64>,
    /// 測ったときの温度 [°C]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature_c: Option<f64>,
}

/// モードの値の出どころ（[`CameraMode::from`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ModeFrom {
    /// EMVA 1288 のデータシート
    Emva1288,
    /// 仕様の表（EMVA 1288 でない）
    SpecSheet,
    /// メーカーでない人が測って公開している値
    ThirdParty {
        /// 測った人
        author: String,
        /// 値を取った所
        url: String,
    },
    /// 同じセンサとみられる別の品の値を写した
    SameSensor {
        /// 写した元のメーカー
        vendor: String,
        /// 写した元の品の型番
        part: String,
    },
    /// 測った値が無く、計算や同じ世代の品から見積もった
    Estimated {
        /// 見積もり方
        method: String,
        /// 実際の飽和がありそうな範囲 [e⁻]（`full_well` を含む）
        full_well: [f64; 2],
        /// 実際の読み出し雑音がありそうな範囲 [e⁻ rms]（`read_noise` を含む）
        read_noise: [f64; 2],
    },
}

impl ModeFrom {
    /// 解析に出す注意（メーカーの測った値・仕様の表でないとき）
    pub fn note(&self) -> Option<String> {
        match self {
            ModeFrom::Emva1288 | ModeFrom::SpecSheet => None,
            ModeFrom::ThirdParty { author, .. } => Some(format!(
                "the full well and read noise were measured by {author}, not by the maker"
            )),
            ModeFrom::SameSensor { vendor, part } => Some(format!(
                "the full well and read noise are copied from {vendor} {part} (not measured on this camera)"
            )),
            ModeFrom::Estimated {
                full_well: [fa, fb],
                read_noise: [ra, rb],
                ..
            } => Some(format!(
                "the full well and read noise are estimates (likely {fa} to {fb} e- and {ra} to {rb} e-)"
            )),
        }
    }

    /// 値の誤り（full_well・read_noise はモードの値）
    fn check(&self, full_well: f64, read_noise: f64) -> Result<(), String> {
        match self {
            ModeFrom::Emva1288 | ModeFrom::SpecSheet => Ok(()),
            ModeFrom::ThirdParty { author, url } => {
                blank("author", author)?;
                blank("url", url)
            }
            ModeFrom::SameSensor { vendor, part } => {
                blank("vendor", vendor)?;
                blank("part", part)
            }
            ModeFrom::Estimated {
                method,
                full_well: f,
                read_noise: r,
            } => {
                blank("method", method)?;
                holds("from: full_well", *f, full_well)?;
                holds("from: read_noise", *r, read_noise)
            }
        }
    }
}

/// 出どころの文字が空なら誤り
fn blank(what: &str, v: &str) -> Result<(), String> {
    match v.trim().is_empty() {
        true => Err(format!("from: {what} is empty")),
        false => Ok(()),
    }
}

/// 範囲 r（下限, 上限）が 0 以上で値 v を含むか
fn holds(what: &str, r: [f64; 2], v: f64) -> Result<(), String> {
    if r[0] >= 0.0 && r[1].is_finite() && (r[0]..=r[1]).contains(&v) {
        return Ok(());
    }
    Err(format!(
        "{what} [{}, {}] (0 or more, and the range must hold the value {v})",
        r[0], r[1]
    ))
}

impl CameraMode {
    fn check(&self) -> Result<(), String> {
        if self.bits == 0 || self.bits > 32 {
            return Err(format!("bits {} (1 to 32)", self.bits));
        }
        if !(self.full_well > 0.0 && self.full_well.is_finite()) {
            return Err(format!("full_well {} (more than 0)", self.full_well));
        }
        if !(self.read_noise >= 0.0 && self.read_noise.is_finite()) {
            return Err(format!("read_noise {} (0 or more)", self.read_noise));
        }
        self.from.check(self.full_well, self.read_noise)?;
        let nonneg = [
            ("k_dn_per_e", self.k_dn_per_e),
            ("dark_current_e_s", self.dark_current_e_s),
            ("dsnu_e", self.dsnu_e),
            ("prnu_pct", self.prnu_pct),
            ("threshold_e", self.threshold_e),
        ];
        for (k, v) in nonneg {
            if let Some(v) = v {
                if !(v >= 0.0 && v.is_finite()) {
                    return Err(format!("{k} {v} (0 or more)"));
                }
            }
        }
        if let Some([l, q]) = self.qe_at {
            if !(l > 0.0 && l.is_finite()) || !(0.0..=1.0).contains(&q) {
                return Err(format!(
                    "qe_at [{l}, {q}] (a wavelength more than 0 and a QE of 0 to 1)"
                ));
            }
        }
        Ok(())
    }
}

/// シャッターの方式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Shutter {
    Global,
    Rolling,
}

/// センサの前の板の種類（[`WindowPlate::kind`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlateKind {
    /// センサ（イメージャー）のカバーガラス
    Cover,
    /// 赤外カットフィルタ（IRCF）
    Ircf,
    /// 光学ローパスフィルタ
    Olpf,
    /// 保護ガラス（窓）
    Protect,
}

impl PlateKind {
    /// 名前（品の書き方と同じ。足すブロックの id の後ろ）
    pub fn name(self) -> &'static str {
        match self {
            PlateKind::Cover => "cover",
            PlateKind::Ircf => "ircf",
            PlateKind::Olpf => "olpf",
            PlateKind::Protect => "protect",
        }
    }
}

/// センサの前の平らな板 1 枚（[`CameraItem::window`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WindowPlate {
    /// 板の種類
    pub kind: PlateKind,
    /// 厚さ [mm]
    pub thickness_mm: f64,
    /// ガラス（ガラスのカタログの名前。分からなければ空）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub glass: String,
    /// 板の後ろ（センサの側）の空気 [mm]（次の板か、最後の板ならセンサの面まで）。省略で 0（分からないときも 0:
    /// 近軸の像の位置は板の位置によらない）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub air_after_mm: f64,
    /// 利用者が外せる板（保護ガラスなど）
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removable: bool,
    /// 板の面の膜（プロジェクトの膜の名前か `I.99` などの膜の書き方）。前の面と、`coating_back` が無ければ後ろの面にも。
    /// 省略で、系に足すときは損失の無い理想膜（板の透過は QE か `transmission` だけで数える）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub coating: String,
    /// 後ろの面（センサの側）の膜（省略で `coating`）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub coating_back: String,
    /// 透過率 `[[波長 µm, 透過率], …]`（膜を含む板の値。波長は昇順）。省略で分からない
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transmission: Vec<[f64; 2]>,
    /// 厚さの出どころ（省略はメーカーの値で、出どころは品の `source`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<PlateFrom>,
}

/// センサの前の板の厚さの出どころ（[`WindowPlate::from`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum PlateFrom {
    /// メーカーの資料
    Vendor {
        /// 値を取った所
        url: String,
    },
    /// 同じマウントのレンズの特許の実施例に入っている、像面の前の平らな板からの推定
    Patent {
        /// 公報の番号（例 "US 10168507"）
        numbers: Vec<String>,
        /// 実施例による厚さの幅 [mm]（`thickness_mm` を含む。省略で、どの実施例も同じ）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        range_mm: Option<[f64; 2]>,
    },
}

impl WindowPlate {
    /// 解析に出す注意（厚さが推定のとき）
    pub fn note(&self) -> Option<String> {
        let Some(PlateFrom::Patent { range_mm, .. }) = &self.from else {
            return None;
        };
        let (kind, t) = (self.kind.name(), self.thickness_mm);
        Some(match range_mm {
            Some([a, b]) => format!(
                "the {kind} plate's thickness {t} mm is an estimate from lens patents ({a} to {b} mm), not the maker's value"
            ),
            None => format!(
                "the {kind} plate's thickness {t} mm is an estimate from lens patents, not the maker's value"
            ),
        })
    }

    fn check(&self) -> Result<(), String> {
        let k = self.kind.name();
        if !(self.thickness_mm > 0.0 && self.thickness_mm.is_finite()) {
            return Err(format!(
                "window {k}: thickness_mm {} (more than 0)",
                self.thickness_mm
            ));
        }
        if !(self.air_after_mm >= 0.0 && self.air_after_mm.is_finite()) {
            return Err(format!(
                "window {k}: air_after_mm {} (0 or more)",
                self.air_after_mm
            ));
        }
        match &self.from {
            Some(PlateFrom::Vendor { url }) if url.trim().is_empty() => {
                return Err(format!("window {k}: from: url is empty"));
            }
            Some(PlateFrom::Patent { numbers, range_mm }) => {
                if numbers.is_empty() || numbers.iter().any(|n| n.trim().is_empty()) {
                    return Err(format!("window {k}: from: give the patent numbers"));
                }
                if let Some(r) = range_mm {
                    holds(
                        &format!("window {k}: from: range_mm"),
                        *r,
                        self.thickness_mm,
                    )?;
                }
            }
            _ => {}
        }
        let t = &self.transmission;
        if t.iter()
            .any(|[l, v]| !(*l > 0.0 && l.is_finite()) || !(0.0..=1.0).contains(v))
            || t.windows(2).any(|w| w[1][0] <= w[0][0])
        {
            return Err(format!(
                "window {k}: transmission (wavelengths more than 0 in increasing order, values of 0 to 1)"
            ));
        }
        Ok(())
    }
}

/// 規格のあるマウントの名前とフランジバック [mm]。レンズ交換式カメラのマウントは、同じ文字の別のマウント（富士フイルム X と
/// ハッセルブラッド X など）があるので、メーカーの名前を付ける
pub const MOUNTS: &[(&str, f64)] = &[
    ("C", 17.526),
    ("CS", 12.526),
    ("TFL", 17.526),
    ("Canon EF", 44.0),
    ("Canon EF-M", 18.0),
    ("Canon RF", 20.0),
    ("Four Thirds", 38.67),
    ("Fujifilm G", 26.7),
    ("Fujifilm X", 17.7),
    ("Hasselblad H", 61.63),
    ("Hasselblad V", 74.9),
    ("Hasselblad X", 18.14),
    ("L-Mount", 20.0),
    ("Leica M", 27.8),
    ("Leica S", 53.0),
    ("Mamiya 645", 63.3),
    ("Micro Four Thirds", 19.25),
    ("Nikon 1", 17.0),
    ("Nikon F", 46.5),
    ("Nikon Z", 16.0),
    ("Pentax 645", 70.87),
    ("Pentax K", 45.46),
    ("Sigma SA", 44.0),
    ("Sony A", 44.5),
    ("Sony E", 18.0),
];

/// マウントの規格のフランジバック [mm]（空気換算、[`MOUNTS`]。大小は区別しない）。規格で決まらないマウント（M12 など）は None
pub fn standard_flange_back(mount: &str) -> Option<f64> {
    MOUNTS
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(mount.trim()))
        .map(|(_, f)| *f)
}

/// カメラの品（品の欄 `camera`）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct CameraItem {
    /// センサの型番（カタログ全体の `sensors` の名前）。`sensor` とどちらか 1 つ
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sensor_model: String,
    /// センサ（カタログの `sensors` に無いときに品に書く）。`sensor_model` とどちらか 1 つ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensor: Option<Box<SensorSpec>>,
    /// 測った条件ごとの値の組（名前 → 値。名前は自由、例 "12bit"）。省略でセンサの雑音・飽和は分からない
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub modes: BTreeMap<String, CameraMode>,
    /// 既定のモード（`modes` が 2 つ以上なら要る）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    /// EMVA 1288 のデータシートの URL
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub datasheet: String,
    /// レンズのマウント（例 "C"、"M12"、"Nikon Z"。規格のある名前は [`MOUNTS`]）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mount: String,
    /// フランジバック [mm]: マウントの面からセンサの面までの空気換算の長さ（間の板の厚さ t は t/n で数える。
    /// 規格のフランジバックの意味。センサの面までの機械の長さは、板の分 Σ t(1 − 1/n) だけ長い）。省略で `mount` の
    /// 規格の値（[`standard_flange_back`]）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flange_back_mm: Option<f64>,
    /// センサの前の平らな板（カバーガラス・IRCF・ローパスフィルタ・保護ガラス）。光の進む順（レンズの側から）。
    /// 空の並び `[]` は板が無い品、省略は板があるか分からない品（カメラに合わせると注意を出す）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<Vec<WindowPlate>>,
    /// センサの QE の表が IRCF の透過率を含むか（省略で分からない）。false で IRCF の `transmission` があれば、
    /// センサの QE に掛ける
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qe_includes_ircf: Option<bool>,
    /// 筐体の外形 [幅, 高さ, 奥行き] [mm]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub housing_mm: Option<[f64; 3]>,
    /// シャッターの方式
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shutter: Option<Shutter>,
}

impl CameraItem {
    /// 値の誤り（センサは sensors で引いたもの）
    pub fn check(&self, sensors: &BTreeMap<String, SensorSpec>) -> Result<(), String> {
        let s = self.sensor_spec(sensors)?;
        s.check()?;
        for (k, m) in &self.modes {
            m.check().map_err(|e| format!("mode {k}: {e}"))?;
        }
        if !self.mode.is_empty() && !self.modes.contains_key(&self.mode) {
            return Err(format!("mode {}: no such mode in modes", self.mode));
        }
        if self.mode.is_empty() && self.modes.len() > 1 {
            return Err("give the default mode (two or more modes)".into());
        }
        if let Some(f) = self.flange_back_mm {
            if !(f > 0.0 && f.is_finite()) {
                return Err(format!("flange_back_mm {f} (more than 0)"));
            }
        }
        for w in self.window.iter().flatten() {
            w.check()?;
        }
        if let Some(h) = self.housing_mm {
            if !h.iter().all(|x| *x > 0.0 && x.is_finite()) {
                return Err("housing_mm must be more than 0".into());
            }
        }
        Ok(())
    }

    /// フランジバック [mm]（空気換算）と、それが規格の値か（品に値が無く `mount` の規格から引いたとき true）
    pub fn flange_back(&self) -> Option<(f64, bool)> {
        match self.flange_back_mm {
            Some(f) => Some((f, false)),
            None => standard_flange_back(&self.mount).map(|f| (f, true)),
        }
    }

    /// センサ（`sensor_model` なら sensors から、無ければ品の `sensor`）
    pub fn sensor_spec<'a>(
        &'a self,
        sensors: &'a BTreeMap<String, SensorSpec>,
    ) -> Result<&'a SensorSpec, String> {
        match (self.sensor_model.is_empty(), &self.sensor) {
            (false, Some(_)) => Err("give one of sensor_model and sensor".into()),
            (true, None) => Err("a camera needs sensor_model or sensor".into()),
            (true, Some(s)) => Ok(s),
            (false, None) => sensors.get(&self.sensor_model).ok_or_else(|| {
                format!(
                    "sensor_model {}: no such sensor in the catalog's sensors",
                    self.sensor_model
                )
            }),
        }
    }

    /// モード（name、省略で既定のモード）。モードが無ければ None
    pub fn mode_of(&self, name: Option<&str>) -> Result<Option<(&str, &CameraMode)>, String> {
        let name = match name {
            Some(n) => n,
            None if !self.mode.is_empty() => self.mode.as_str(),
            None => match self.modes.keys().next() {
                Some(k) => k.as_str(),
                None => return Ok(None),
            },
        };
        match self.modes.get_key_value(name) {
            Some((k, m)) => Ok(Some((k.as_str(), m))),
            None => Err(format!("mode {name}: no such mode (modes: {})", {
                let ks: Vec<&str> = self.modes.keys().map(String::as_str).collect();
                if ks.is_empty() {
                    "none".to_string()
                } else {
                    ks.join(", ")
                }
            })),
        }
    }

    /// プロジェクトのセンサの形（モード mode、色 channel）と注意
    pub fn sensor(
        &self,
        sensors: &BTreeMap<String, SensorSpec>,
        mode: Option<&str>,
        channel: Option<Channel>,
    ) -> Result<(Sensor, Vec<String>), String> {
        let s = self.sensor_spec(sensors)?;
        let mut notes: Vec<String> = s
            .qe_from
            .as_ref()
            .and_then(QeFrom::note)
            .into_iter()
            .collect();
        // 色と偏光子の格子のまま写し（組は Sensor::cells）、色を選べばその色だけのセンサ（Sensor::channel_sensor）にする。
        // 偏光センサの qe は透過軸に沿った直線偏光での値のまま（偏光していない光の QE は Sensor::qe_at が直す）
        if channel.is_some() && !s.filter.is_color() {
            return Err("channel is only for a color sensor".into());
        }
        let qe = match &s.qe {
            None => None,
            Some(SensorQe::One(q)) => {
                Some(SensorQe::One(self.qe_through_ircf(q.clone(), &mut notes)?))
            }
            Some(SensorQe::Rgb(t)) => {
                let mut each = |t: &Vec<[f64; 2]>| -> Result<Vec<[f64; 2]>, String> {
                    match self.qe_through_ircf(Qe::Table(t.clone()), &mut notes)? {
                        Qe::Table(t) => Ok(t),
                        Qe::Flat(_) => unreachable!("a table times a table is a table"),
                    }
                };
                Some(SensorQe::Rgb(RgbQe {
                    r: each(&t.r)?,
                    g: each(&t.g)?,
                    b: each(&t.b)?,
                }))
            }
        };
        let filter = match &s.filter {
            SensorFilter::Grid(g) => Some(g.clone()),
            SensorFilter::Plain(_) => None,
        };
        // 色ごとに IRCF を掛けると同じ注意が並ぶ
        notes.dedup();
        let mut out = Sensor {
            pixel_um: s.pixel_um,
            pixels: s.pixels,
            qe,
            full_well: 0.0,
            read_noise: 0.0,
            bits: 0,
            filter,
        };
        if let Some(ch) = channel {
            out = out.channel_sensor(ch)?;
        }
        match self.mode_of(mode)? {
            Some((_, m)) => {
                out.full_well = m.full_well;
                out.read_noise = m.read_noise;
                out.bits = m.bits;
                notes.extend(m.from.note());
                if m.noise_reduced {
                    notes.push("the camera reduces noise in the raw data at this mode: the read noise is lower than that of the pixels".into());
                }
                notes.extend(qe_at_note(&out, m));
            }
            None => notes.push(
                "the camera has no modes: the sensor has no full well, read noise or AD conversion"
                    .into(),
            ),
        }
        out.check()?;
        Ok((out, notes))
    }
}

impl CameraItem {
    /// センサの QE に IRCF の透過率を掛ける（品に QE が IRCF を含まない `qe_includes_ircf: false` と書いてあり、
    /// IRCF の透過率があるとき）。含むか分からない・透過率が無いときは QE のままで注意。`fit_camera` が系に足す板は
    /// 両面が損失の無い理想膜なので、ここで掛けても二重にならない
    fn qe_through_ircf(&self, qe: Qe, notes: &mut Vec<String>) -> Result<Qe, String> {
        let mut out = qe;
        for w in (self.window.iter().flatten()).filter(|w| w.kind == PlateKind::Ircf) {
            match self.qe_includes_ircf {
                Some(true) => {}
                None => notes.push(
                    "it is unknown whether the QE includes the IR cut filter (the QE is used as it is)"
                        .into(),
                ),
                Some(false) if w.transmission.is_empty() => notes.push(
                    "the IR cut filter's transmission is unknown (the QE is used without it)"
                        .into(),
                ),
                Some(false) => out = qe_times(out, &w.transmission, notes)?,
            }
        }
        Ok(out)
    }
}

/// QE に透過率の表 t を掛ける。表どうしなら両方の波長の点で、両方のある範囲だけ（狭まれば注意）
fn qe_times(qe: Qe, t: &[[f64; 2]], notes: &mut Vec<String>) -> Result<Qe, String> {
    use crate::light::interp;
    let q = match qe {
        Qe::Flat(q) => {
            if let (Some(a), Some(b)) = (t.first(), t.last()) {
                notes.push(format!(
                    "the QE is cut to the IR cut filter's transmission range {} to {} µm",
                    a[0], b[0]
                ));
            }
            return Ok(Qe::Table(t.iter().map(|&[l, v]| [l, q * v]).collect()));
        }
        Qe::Table(q) => q,
    };
    let (Some(qa), Some(qb), Some(ta), Some(tb)) = (q.first(), q.last(), t.first(), t.last())
    else {
        return Ok(Qe::Table(q));
    };
    let (lo, hi) = (qa[0].max(ta[0]), qb[0].min(tb[0]));
    if lo > hi {
        return Err(
            "the IR cut filter's transmission and the QE have no wavelength in common".into(),
        );
    }
    if lo > qa[0] || hi < qb[0] {
        notes.push(format!(
            "the QE is cut to the IR cut filter's transmission range {lo} to {hi} µm"
        ));
    }
    let mut xs: Vec<f64> = q
        .iter()
        .chain(t)
        .map(|p| p[0])
        .filter(|x| (lo..=hi).contains(x))
        .collect();
    xs.sort_by(f64::total_cmp);
    xs.dedup();
    Ok(Qe::Table(
        xs.into_iter()
            .filter_map(|x| Some([x, interp(&q, x)? * interp(t, x)?]))
            .collect(),
    ))
}

/// EMVA 1288 の量子効率の 1 点と、表のその波長の値が 0.05 より離れていれば注意（写し間違いの見つけ。曲線と 1 点は
/// 測り方が違うので誤りにはしない）
fn qe_at_note(s: &Sensor, m: &CameraMode) -> Option<String> {
    let [l, q] = m.qe_at?;
    let Some(SensorQe::One(Qe::Table(_))) = &s.qe else {
        return None;
    };
    // EMVA 1288 は偏光していない光で測るので、偏光センサは偏光していない光の QE と比べる
    match s.qe_at(l).ok() {
        Some(v) if (v - q).abs() > 0.05 => Some(format!(
            "the QE curve gives {v:.3} at {l} µm, while the EMVA 1288 value is {q}"
        )),
        Some(_) => None,
        None => Some(format!(
            "the EMVA 1288 QE wavelength {l} µm is outside the QE curve"
        )),
    }
}

/// 光源の種類（[`LightItem::class`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LightClass {
    /// スーパールミネッセントダイオード
    Sld,
    /// LED
    Led,
    /// レーザー（半導体・ガス・固体）
    Laser,
    /// ファイバーレーザー・ファイバー出力の広帯域光源
    FiberLaser,
    /// ランプ（ハロゲン・キセノンなど）
    Lamp,
    Other,
}

impl LightClass {
    pub fn as_str(self) -> &'static str {
        match self {
            LightClass::Sld => "sld",
            LightClass::Led => "led",
            LightClass::Laser => "laser",
            LightClass::FiberLaser => "fiber_laser",
            LightClass::Lamp => "lamp",
            LightClass::Other => "other",
        }
    }
}

/// スペクトルの出どころ（[`LightItem::spectrum_from`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum SpectrumFrom {
    /// メーカーが数で出しているスペクトル
    VendorTable {
        /// 数を取った所
        url: String,
    },
    /// グラフを読み取った
    Digitized {
        /// 元の図
        url: String,
        /// 読み取りの見込みの誤差（ピークを 1 とした相対の値）
        error: f64,
    },
    /// 仕様の中心と幅からのガウス近似（`spectrum` はガウス形）
    GaussianApprox,
    /// 仕様に公称の波長しか無い（`spectrum` は `nominal`。幅は推定しない）
    Nominal,
}

impl SpectrumFrom {
    pub fn name(&self) -> &'static str {
        match self {
            SpectrumFrom::VendorTable { .. } => "vendor_table",
            SpectrumFrom::Digitized { .. } => "digitized",
            SpectrumFrom::GaussianApprox => "gaussian_approx",
            SpectrumFrom::Nominal => "nominal",
        }
    }
}

/// 光源の偏光
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LightPolarization {
    Unpolarized,
    Linear,
    Circular,
}

/// 光源の品（品の欄 `light`。`source` は品の出典の欄なので別の名前）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LightItem {
    /// 種類
    pub class: LightClass,
    /// スペクトル（プロジェクトの光源と同じ形: ガウスか表）
    pub spectrum: Spectrum,
    /// スペクトルの出どころ
    pub spectrum_from: SpectrumFrom,
    /// 最大の出力 [W]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power_max_w: Option<f64>,
    /// 出方（プロジェクトの光源と同じ形）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emission: Option<Emission>,
    /// 出力のファイバー（型の名前）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fiber: String,
    /// コネクタ（例 "FC/APC"）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub connector: String,
    /// 偏光
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polarization: Option<LightPolarization>,
}

impl LightItem {
    /// 値の誤り
    pub fn check(&self) -> Result<(), String> {
        self.spectrum.check()?;
        if matches!(self.spectrum_from, SpectrumFrom::GaussianApprox)
            && !matches!(self.spectrum, Spectrum::Gaussian { .. })
        {
            return Err("spectrum_from gaussian_approx needs a gaussian spectrum".into());
        }
        if matches!(self.spectrum_from, SpectrumFrom::Nominal)
            != matches!(self.spectrum, Spectrum::Nominal { .. })
        {
            return Err("a nominal spectrum goes with spectrum_from nominal".into());
        }
        if let SpectrumFrom::Digitized { error, .. } = self.spectrum_from {
            if !(error >= 0.0 && error.is_finite()) {
                return Err(format!("spectrum_from digitized error {error} (0 or more)"));
            }
        }
        if let Some(p) = self.power_max_w {
            if !(p > 0.0 && p.is_finite()) {
                return Err(format!("power_max_w {p} (more than 0)"));
            }
        }
        if let Some(e) = &self.emission {
            e.check()?;
        }
        Ok(())
    }

    /// 中心の波長と半値全幅 [µm]（表は重みの重心と、半分の値を超える範囲の幅。公称の波長だけなら幅は NaN）
    pub fn center_fwhm_um(&self) -> (f64, f64) {
        match &self.spectrum {
            Spectrum::Gaussian { center_um, fwhm_um } => (*center_um, *fwhm_um),
            Spectrum::Nominal { center_um, .. } => (*center_um, f64::NAN),
            Spectrum::Table(t) => {
                let (mut sw, mut sl) = (0.0, 0.0);
                for w in t.windows(2) {
                    let (dl, m) = (w[1][0] - w[0][0], 0.5 * (w[0][1] + w[1][1]));
                    sw += m * dl;
                    sl += m * dl * 0.5 * (w[0][0] + w[1][0]);
                }
                let center = if sw > 0.0 {
                    sl / sw
                } else {
                    t.first().map_or(f64::NAN, |r| r[0])
                };
                let peak = t.iter().map(|r| r[1]).fold(0.0, f64::max);
                let half = 0.5 * peak;
                // 半分の値を横切る点（線形の補間）の外側の 2 点の間
                let cross =
                    |a: [f64; 2], b: [f64; 2]| a[0] + (half - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
                let mut lo = f64::NAN;
                let mut hi = f64::NAN;
                for w in t.windows(2) {
                    let (a, b) = (w[0], w[1]);
                    if a[1] < half && b[1] >= half && lo.is_nan() {
                        lo = cross(a, b);
                    }
                    if a[1] >= half && b[1] < half {
                        hi = cross(a, b);
                    }
                }
                let first = t.first().map_or(f64::NAN, |r| r[0]);
                let last = t.last().map_or(f64::NAN, |r| r[0]);
                let lo = if lo.is_nan() { first } else { lo };
                let hi = if hi.is_nan() { last } else { hi };
                (center, hi - lo)
            }
        }
    }
}

/// ステージの品（品の欄 `stage`）: 動きの向きとストローク。プロジェクトの `ranges` が品を引くと、動かす量の範囲になる
/// （[`crate::ranges::Range::stage`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StageItem {
    /// 動き: `linear`（直動。ストロークと分解能は mm）か `rotary`（回転。度）
    pub motion: StageMotion,
    /// ストローク（端から端。直動は mm、回転は度）。省略で限りなし（回り続ける回転ステージ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub travel: Option<f64>,
    /// 分解能（最小の動き。直動は mm、回転は度）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<f64>,
}

/// ステージの動き
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum StageMotion {
    /// 直動（長さ。mm）
    Linear,
    /// 回転（角度。度）
    Rotary,
}

impl StageMotion {
    pub fn name(self) -> &'static str {
        match self {
            StageMotion::Linear => "linear",
            StageMotion::Rotary => "rotary",
        }
    }
}

impl StageItem {
    /// 値の誤り
    pub fn check(&self) -> Result<(), String> {
        for (k, v) in [("travel", self.travel), ("resolution", self.resolution)] {
            if let Some(x) = v {
                if !(x > 0.0 && x.is_finite()) {
                    return Err(format!("stage {k} {x} (more than 0)"));
                }
            }
        }
        Ok(())
    }
}
