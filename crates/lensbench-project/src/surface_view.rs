//! 面の表の値の型（serve の `surface` の答え）。書く側（engine）と読む側（GUI の面の表）が同じ型を使い、鍵の綴りを
//! コンパイラが見る。JSON の鍵の並びはフィールドの並び

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// 玉・群（surface の結果の units の 1 つ）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UnitView {
    pub name: String,
    /// 面の範囲 (最初, 最後) の並び
    pub spans: Vec<[usize; 2]>,
    /// 読込で作った玉（lens1 …）
    pub auto: bool,
    /// 剛体の動き dx dy tx ty tz [mm, deg]（NaN は JSON の null）
    #[serde(deserialize_with = "nan_for_null_5")]
    pub motion: [f64; 5],
    /// 群の移動 [mm]
    #[serde(deserialize_with = "nan_for_null_1")]
    pub shift: f64,
    /// 範囲の中の媒質の dn・disp（媒質が無いか面ごとに違えば None）
    pub dn: Option<f64>,
    pub disp: Option<f64>,
    /// 公差の玉（`tolerance` の `lenses` に書く名前の玉）なら、その形とメーカー
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lens: Option<LensView>,
}

/// 公差の玉の形とメーカー（メーカーの公差の条件に使う）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LensView {
    /// 外径 [mm]・焦点距離 [mm]（分からなければ null）
    pub dia: Option<f64>,
    pub efl: Option<f64>,
    /// ガラスの枚数
    pub glasses: usize,
    /// カタログの玉のメーカー
    pub vendor: Option<String>,
    /// 公差の設定で、この玉を指すほかの名前（lens1 …。往復する玉は範囲ごとに 1 つ）
    pub aliases: Vec<String>,
}

fn nan_for_null_5<'de, D: Deserializer<'de>>(d: D) -> Result<[f64; 5], D::Error> {
    let v = <[Option<f64>; 5]>::deserialize(d)?;
    Ok(v.map(|x| x.unwrap_or(f64::NAN)))
}

fn nan_for_null_1<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.unwrap_or(f64::NAN))
}

/// 面の値（surface の結果の surfaces の 1 つ）。鍵と並びは `edit_ops::surf_fields_json` と同じで、面のソルブ・ピックアップを
/// 続けて持つ。inf・NaN は `{"$f": "inf"}` の形（系ファイルと同じ）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceView {
    /// 面タイプの名前（STANDARD・COORDBRK など）
    #[serde(rename = "type")]
    pub typ: String,
    pub comment: String,
    /// プロジェクトのブロックの面の名前（`L1:0`・`L1:0:back`・`L1:cb0` など。無ければ書かない）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(with = "fnum")]
    pub t: f64,
    #[serde(with = "fnum")]
    pub c: f64,
    /// 曲率半径（平面は inf）
    #[serde(with = "fnum")]
    pub r: f64,
    #[serde(with = "fnum")]
    pub k: f64,
    /// 非球面の係数（面タイプのパラメータ）
    #[serde(with = "fnums")]
    pub asph: Vec<f64>,
    /// Zernike の項の係数 [mm]・正規化半径・その外にも項を使うか・項の中心の偏心（Zernike の項のある面だけ。鍵は 5 つとも
    /// あるか、1 つも無い）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zern_coef: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zern_norm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zern_extrapolate: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zern_dx: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zern_dy: Option<f64>,
    /// バイコーニック + XY 多項式の面の、x の向きの断面を別に持つか・その曲率・円錐係数（持たなければ y の向きの値。
    /// この種類の面だけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bic_free: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bic_cx: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bic_kx: Option<f64>,
    /// XY 多項式の正規化半径 [mm] と係数 [mm]（次数の順、同じ次数の中は x の次数の大きい順。項のある面だけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xy_norm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xy_coef: Option<Vec<f64>>,
    /// 回折格子の溝の密度 [本/mm] と次数（この種類の面だけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grating_lines: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grating_order: Option<f64>,
    /// Binary 1 の位相の次数・正規化半径 [mm]・係数 [rad]（並びは `xy_coef` と同じ。この種類の面だけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary1_order: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary1_norm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary1_coef: Option<Vec<f64>>,
    /// Binary 2 の次数（この種類の面だけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary2_order: Option<f64>,
    /// 面の誤差が効くか・大きさ・倍率・角度 [deg]・そのまま足す項の係数 [mm]（誤差のある面だけ。大きさと倍率は一方だけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub err_on: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub err_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub err_scale: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub err_angle: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub err_added: Option<Vec<f64>>,
    /// x の曲率（Toroidal）
    #[serde(with = "fnum")]
    pub cx: f64,
    pub material: String,
    pub mirror: bool,
    pub coating: String,
    #[serde(with = "fnum")]
    pub semi: f64,
    pub semi_auto: bool,
    /// 玉の半径（自動なら求めた値）と、自動か・チップゾーン
    #[serde(with = "fnum")]
    pub mech: f64,
    pub mech_auto: bool,
    #[serde(with = "fnum")]
    pub chip: f64,
    pub stop: bool,
    pub ignore: bool,
    /// 開口（無ければ null、ある時は {"type": "circular", ...}）
    pub aperture: Value,
    /// 座標ブレークの偏心 x y・傾き x y z
    #[serde(with = "fnums")]
    pub cb: Vec<f64>,
    #[serde(with = "fnum")]
    pub cb_order: f64,
    /// 座標の戻り [戻し方 0〜3, 戻り先の面]（0 は戻さない）
    #[serde(with = "fnums")]
    pub cb_return: Vec<f64>,
    /// 焦点距離（Paraxial）
    #[serde(with = "fnum")]
    pub focal: f64,
    /// Jones 行列（実・虚 ×4）
    #[serde(with = "fnums")]
    pub jones: Vec<f64>,
    #[serde(with = "fnum")]
    pub dn: f64,
    #[serde(with = "fnum")]
    pub disp: f64,
    /// 波長ごとの屈折率
    #[serde(with = "fnums")]
    pub n: Vec<f64>,
    pub solves: Vec<SolveView>,
    pub pickups: Vec<PickupView>,
    /// 厚さ `t` のうち、傾けた範囲の後ろで元の光軸に戻る分（[`lensbench_core::place_return`]。0 なら書かない）。パラメータ
    /// `7.t` の値は `t` からこれを引いた後ろの間隔
    #[serde(default, skip_serializing_if = "is_zero")]
    pub t_return: f64,
    /// 選んだ動きの位置が決める値（鍵 `t`・`c` など → 位置での値。文書のこの値を変えても、位置を選んでいる間は効かない）
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub moved: Map<String, Value>,
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// 面のソルブ（surface_data・surface の solves の 1 つ。有限でない値は null）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SolveView {
    /// 解く量（c か t。マクロのソルブは k・semi・mech・p1 … も）
    pub what: String,
    /// ソルブの種類の名前（marginal_height など）
    pub kind: String,
    #[serde(deserialize_with = "nan_for_null_1")]
    pub value: f64,
    #[serde(deserialize_with = "nan_for_null_1")]
    pub param: f64,
    /// 参照する面
    pub other: Option<usize>,
    /// 円錐係数・半直径・パラメータのマクロのソルブ（kind は macro）のマクロの名前
    #[serde(default, rename = "macro", skip_serializing_if = "Option::is_none")]
    pub macro_name: Option<String>,
}

/// 面のピックアップ（surface_data・surface の pickups の 1 つ。有限でない値は null）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PickupView {
    /// 写す先の量（c r t k pN semi …）
    pub what: String,
    /// 写す元の面
    pub src: usize,
    #[serde(deserialize_with = "nan_for_null_1")]
    pub scale: f64,
    #[serde(deserialize_with = "nan_for_null_1")]
    pub offset: f64,
    /// 写す元の量（None は what と同じ）
    pub from: Option<String>,
}

/// surface の結果（面の番号を省いたとき）: 全部の面・玉・群・機構部品
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SurfacesView {
    pub surfaces: Vec<SurfaceView>,
    pub units: Vec<UnitView>,
    /// 機構部品（系ファイルの mechanics と同じ形）
    pub mechanics: Value,
}

/// inf・NaN を `{"$f": "inf"}` で読み書きする実数
mod fnum {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    #[serde(untagged)]
    pub(super) enum F {
        Num(f64),
        Tag {
            #[serde(rename = "$f")]
            f: String,
        },
    }

    pub(super) fn to(x: f64) -> F {
        if x.is_finite() {
            F::Num(x)
        } else {
            let f = if x.is_nan() {
                "nan"
            } else if x > 0.0 {
                "inf"
            } else {
                "-inf"
            };
            F::Tag { f: f.into() }
        }
    }

    pub(super) fn from<E: serde::de::Error>(v: F) -> Result<f64, E> {
        match v {
            F::Num(x) => Ok(x),
            F::Tag { f } => match f.as_str() {
                "inf" => Ok(f64::INFINITY),
                "-inf" => Ok(f64::NEG_INFINITY),
                "nan" => Ok(f64::NAN),
                _ => Err(E::custom(format!("unknown number {f}"))),
            },
        }
    }

    pub(super) fn serialize<S: Serializer>(x: &f64, s: S) -> Result<S::Ok, S::Error> {
        to(*x).serialize(s)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
        from(F::deserialize(d)?)
    }
}

/// [`fnum`] の並び
mod fnums {
    use super::fnum::{from, to, F};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(super) fn serialize<S: Serializer>(x: &[f64], s: S) -> Result<S::Ok, S::Error> {
        x.iter().map(|&v| to(v)).collect::<Vec<_>>().serialize(s)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<f64>, D::Error> {
        Vec::<F>::deserialize(d)?.into_iter().map(from).collect()
    }
}
