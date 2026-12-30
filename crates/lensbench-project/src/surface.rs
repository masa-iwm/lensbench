//! 面 1 つの書き方（版 2）。玉の面・面の並び・鏡・システムファイルの行が同じ型 [`SurfSpec`] を使う。
//!
//! 曲率は `radius`（0・無しは平面）か `c` の一方。形の多項式の係数は `asph`（偶数次非球面は r²・r⁴…、
//! Odd Asphere は r¹・r²…、トロイダル・円柱は y²・y⁴…、Zernike・Grid Sag は土台の偶数次非球面）。面の種類は
//! `shape`（無しは標準面、`asph` があれば偶数次非球面）で、種類だけの値は同じ名前の欄（`toroid`・`zernike`・
//! `grid`・`tilted`・`irregular`・`user`・`biconic`・`xy`）。働き（反射・Jones・偏光子など）は `action`、媒質は `medium`。
//!
//! 光線追跡の面（[`lensbench_core::surface::Surface`]）へは、システムファイルの行の値（[`Row`]）を経て変える。

use lensbench_core::biconic::{XSection, XyPoly};
use lensbench_core::freeform::{GridSag, ZernSag};
use lensbench_core::plugin::Config;
use lensbench_core::surface::{Binary2, CylFresnel};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::defaults::is_default;
use crate::model::{PolarizerSpec, Semi, SurfAperture, WaveplateSpec};
use crate::sysfile_v2::{self as sf, After, Row, Tilt};

/// 面 1 つと、その後の間隔（光の進む向きで書く）
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SurfSpec {
    /// コメント
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
    /// 曲率半径 [mm]（0 は平面）。`c` と一方だけ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// 曲率 [1/mm]。`radius` と一方だけ（システムファイル・書き戻しはこちら。往復で値が変わらない）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub c: Option<f64>,
    /// 円錐係数（省略は 0）
    #[serde(default, skip_serializing_if = "crate::defaults::is_pos_zero")]
    pub conic: f64,
    /// 形の多項式の係数（種類ごとの意味はモジュールの説明）
    #[serde(default, skip_serializing_if = "crate::defaults::is_empty")]
    pub asph: Vec<f64>,
    /// 面の種類（無しは標準面・偶数次非球面）
    #[serde(default, skip_serializing_if = "is_default")]
    pub shape: ShapeKind,
    /// トロイダル面の回転の曲率（`shape: "toroid"`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toroid: Option<ToroidSpec>,
    /// Zernike の項（`zernike_standard`・`zernike_fringe`・`grid_sag`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zernike: Option<ZernSag>,
    /// Grid Sag の格子（`grid_sag`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<GridSpec>,
    /// Tilted の傾き（`tilted`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tilted: Option<TiltedSpec>,
    /// Irregular の値（`irregular`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub irregular: Option<IrregularSpec>,
    /// 利用者定義の形（`user`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<UserShapeSpec>,
    /// x の向きの曲率と円錐係数（`biconic_xy`。無しは y の向きの `radius`・`conic` と同じ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub biconic: Option<BiconicSpec>,
    /// XY 多項式の項 Σ a (x/N)^i (y/N)^j（`biconic_xy`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xy: Option<XyPoly>,
    /// 座標ブレーク（形・働き・媒質は持たない）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinate_break: Option<Tilt>,
    /// 面の前の傾き・偏心（面だけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Tilt>,
    /// 面の後の傾き・偏心（"reverse" は前の変換を戻す）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<After>,
    /// 面の働き（無しは屈折）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<SurfAction>,
    /// 面の開口（無しは開口なし）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aperture: Option<SurfAperture>,
    /// 膜（膜ファイル・LBCM の名前）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub coating: String,
    /// 半直径 [mm] か "auto"（無しは auto）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semi: Option<Semi>,
    /// 散乱（非順次の追跡だけ。光学面では反射と透過の光、空気中の板では開口の外の板で反射した光）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scatter: Option<lensbench_core::scatter::Scatter>,
    /// 光を通さない所の反射率（0〜1、残りは吸収。空気中の絞り・遮光板の、開口の外の板だけ。非順次の追跡だけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflectance: Option<f64>,
    /// 機械半径 [mm] か "auto"（無しは auto）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mech: Option<Semi>,
    /// チップ域の幅 [mm]
    #[serde(default, skip_serializing_if = "crate::defaults::is_pos_zero")]
    pub chip: f64,
    /// 半径で変わる光学濃度: 点 [半径 [mm], OD] の並び（アポダイズ ND など。透過を数える偏光追跡で光線の振幅に
    /// 10^(−OD/2) を掛ける。点の間は線形、表の外は端の値）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density: Option<lensbench_core::density::RadialOd>,
    /// 面の誤差: 面の種類によらず、面の矢高に足す Zernike の項・格子（測ったデータ）。大きさは PV・RMS（`size`）か
    /// 倍率（`scale`）で決める。実光線には全部入り、近軸の量（焦点距離・ソルブ・瞳）には入らない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub figure_error: Option<std::sync::Arc<lensbench_core::figure::FigureError>>,
    /// 次の面までの厚さ [mm]
    #[serde(default, skip_serializing_if = "crate::defaults::is_pos_zero")]
    pub t: f64,
    /// 次の面までの媒質（無しは空気）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub medium: Option<MediumSpec>,
    /// 屈折率・分散・nd・vd のずれ（公差）
    #[serde(default, skip_serializing_if = "crate::defaults::is_pos_zero")]
    pub dn: f64,
    /// 媒質の分散の相対変化（公差）: n = n0(λ) + dn + disp·(n0(λ) − n0(主波長))
    #[serde(default, skip_serializing_if = "crate::defaults::is_pos_zero")]
    pub disp: f64,
    /// ガラスの d 線の屈折率のずれ（公差。モデルガラスの式で波長ごとの差を足す）
    #[serde(default, skip_serializing_if = "crate::defaults::is_pos_zero")]
    pub dnd: f64,
    /// ガラスのアッベ数のずれ（公差。モデルガラスの式で波長ごとの差を足す）
    #[serde(default, skip_serializing_if = "crate::defaults::is_pos_zero")]
    pub dvd: f64,
    /// 間隔の材料の熱膨張係数 [1e-6/K]
    #[serde(default, skip_serializing_if = "crate::defaults::is_pos_zero")]
    pub tce: f64,
    /// 光線追跡で通り抜ける
    #[serde(default, skip_serializing_if = "is_default")]
    pub ignore: bool,
    /// 系の絞り（システムファイルの行だけ。プロジェクトはブロックの `stop`）
    #[serde(default, skip_serializing_if = "is_default")]
    pub stop: bool,
    /// 物体面・像面（システムファイルの行だけ）
    #[serde(default, skip_serializing_if = "is_default")]
    pub object: bool,
    /// 像面（システムファイルの行だけ）
    #[serde(default, skip_serializing_if = "is_default")]
    pub image: bool,
}

/// 面の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShapeKind {
    /// 標準面（`asph` があれば偶数次非球面）
    #[default]
    Standard,
    /// 奇数次非球面
    OddAsphere,
    /// トロイダル面（`toroid` の回転の曲率 0 は円柱面）
    Toroid,
    /// Zernike Standard の矢高の面（`zernike`）
    ZernikeStandard,
    /// Zernike Fringe の矢高の面（`zernike`）
    ZernikeFringe,
    /// Grid Sag（`grid`）
    GridSag,
    /// 平面 z = x tan α + y tan β
    Tilted,
    /// Irregular（`irregular`）
    Irregular,
    /// y だけの偶数次非球面（Cylinder Fresnel の基板）
    Cylinder,
    /// 利用者定義の形（二次曲面に登録したモデルの矢高を足す）
    User,
    /// バイコーニック（y の向きは `radius`・`conic`、x の向きは `biconic`）+ XY 多項式（`xy`）
    BiconicXy,
}

/// バイコーニックの x の向きの断面: 曲率は `radius_x` か `cx` の一方（0 は x の向きが平ら）
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BiconicSpec {
    /// x の向きの曲率半径 [mm]（0 は平ら）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_x: Option<f64>,
    /// x の向きの曲率 [1/mm]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cx: Option<f64>,
    /// x の向きの円錐係数（省略は 0）
    #[serde(default, skip_serializing_if = "crate::defaults::is_pos_zero")]
    pub conic_x: f64,
}

/// x の向きの曲率（key の `radius_x` か `cx` の一方。どちらも無ければ None）
pub(crate) fn curv_x(
    key: &str,
    radius_x: Option<f64>,
    cx: Option<f64>,
) -> Result<Option<f64>, String> {
    match (radius_x, cx) {
        (Some(_), Some(_)) => Err(format!("{key} has both radius_x and cx (write one)")),
        (Some(r), None) if r != 0.0 && r.is_finite() => Ok(Some(1.0 / r)),
        (Some(_), None) => Ok(Some(0.0)),
        (None, cx) => Ok(cx),
    }
}

/// トロイダル面の回転の曲率: `radius_x` か `cx` の一方（無しは 0 = 円柱面）
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ToroidSpec {
    /// 回転の曲率半径 [mm]（0 は曲率 0）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_x: Option<f64>,
    /// 回転の曲率 [1/mm]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cx: Option<f64>,
}

/// Grid Sag の格子
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GridSpec {
    /// 格子の点の値
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<GridSag>,
    /// 格子の .DAT のファイル名（書き出し用）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TiltedSpec {
    /// tan α・tan β
    pub tan: [f64; 2],
}

/// Irregular: 偏心・傾けた標準面に Zs ρ⁴ + Za ρ_y² + Zc ρ² ρ_y（ρ は半直径で正規化）
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IrregularSpec {
    /// 偏心 x・y [mm]
    #[serde(default, skip_serializing_if = "is_default")]
    pub decenter: [f64; 2],
    /// 傾き x・y [deg]
    #[serde(default, skip_serializing_if = "is_default")]
    pub tilt: [f64; 2],
    /// 球面収差の項 Zs [mm]
    #[serde(default, skip_serializing_if = "is_default")]
    pub zs: f64,
    /// 非点収差の項 Za [mm]
    #[serde(default, skip_serializing_if = "is_default")]
    pub za: f64,
    /// コマ収差の項 Zc [mm]
    #[serde(default, skip_serializing_if = "is_default")]
    pub zc: f64,
    /// 項を回す角度 [deg]
    #[serde(default, skip_serializing_if = "is_default")]
    pub angle: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UserShapeSpec {
    /// モデルの名前（空は未設定）
    pub model: String,
    /// モデルの設定（数・文字列・数の並び）
    #[serde(default, skip_serializing_if = "is_default")]
    pub config: Config,
    /// z について裏返した（矢高の符号が逆）
    #[serde(default, skip_serializing_if = "is_default")]
    pub flip_z: bool,
    /// x について映した
    #[serde(default, skip_serializing_if = "is_default")]
    pub mirror_x: bool,
}

/// 面の働き（無しは屈折）。mirror は反射してから位相・傾きを加える
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum SurfAction {
    /// 反射（鏡）
    Reflect,
    /// 屈折面での反射（ゴーストの経路の写し）。medium は光が入らない側の媒質
    GhostReflect {
        /// 光が入らない側の媒質の名前（空気は "AIR"）
        medium: String,
    },
    /// 理想レンズ（焦点距離 f）
    Paraxial {
        /// 焦点距離 [mm]
        f: f64,
        /// OPD の求め方（OpticStudio の Paraxial の OPD Mode の番号。省略は 0）
        #[serde(default, skip_serializing_if = "is_default")]
        opd_mode: i32,
        /// 反射してから働く
        #[serde(default, skip_serializing_if = "is_default")]
        mirror: bool,
    },
    /// Jones 行列 [Ar, Ai, Br, Bi, Cr, Ci, Dr, Di]（波長ごとに作る遅延板は retarder）
    Jones {
        /// Jones 行列の実部・虚部の並び（省略は単位行列）
        #[serde(default = "identity", skip_serializing_if = "is_identity")]
        matrix: [f64; 8],
        /// 波長ごとの行列を作る元の遅延板（matrix は設計波長の行列）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        retarder: Option<sf::Retarder>,
        /// 反射してから働く
        #[serde(default, skip_serializing_if = "is_default")]
        mirror: bool,
    },
    /// 直線偏光子（理想）
    Polarizer(PolarizerSpec),
    /// 波長板
    Waveplate(WaveplateSpec),
    /// Binary 2 の位相（形は偶数次非球面）
    Binary2 {
        /// 位相の係数
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase: Option<Binary2>,
        /// 反射してから働く
        #[serde(default, skip_serializing_if = "is_default")]
        mirror: bool,
    },
    /// Binary 1 の位相（形は偶数次非球面）
    Binary1 {
        /// 位相の多項式（省略は回折しない）
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase: Option<sf::Binary1Phase>,
        /// 反射してから働く
        #[serde(default, skip_serializing_if = "is_default")]
        mirror: bool,
    },
    /// 回折格子（形は標準面。溝は面の局所 x に平行）
    Grating {
        /// 溝の密度 [本/mm]（面が曲がっていても、頂点の接平面に投影した密度）
        lines_per_mm: f64,
        /// 回折次数（+1 は光線を +y へ曲げる）。省略は 1
        #[serde(default = "sf::first_order")]
        order: f64,
        /// 反射の格子
        #[serde(default, skip_serializing_if = "is_default")]
        mirror: bool,
    },
    /// Fresnel: 交点は頂点の平面、屈折は面の曲率・円錐係数・`asph` の傾きで
    Fresnel {
        /// 反射してから働く
        #[serde(default, skip_serializing_if = "is_default")]
        mirror: bool,
    },
    /// Cylinder Fresnel: 交点は形（`cylinder`）、屈折は bend の面の傾きで
    CylinderFresnel {
        /// 屈折に使う面
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bend: Option<CylFresnel>,
        /// 反射してから働く
        #[serde(default, skip_serializing_if = "is_default")]
        mirror: bool,
    },
    /// 複屈折材の板の入口（媒質は常光の材料）。mode 2: 波長板、0: 常光の成分だけ、1: 異常光の道で異常光の成分
    /// だけ、3: 異常光の道で両方の位相。axis は結晶軸（面の局所座標）
    BirefringentIn {
        /// 扱う成分（省略は 2）
        #[serde(default = "crate::model::two_u8")]
        mode: u8,
        /// 結晶軸の向き [x, y, z]（面の局所座標）
        axis: [f64; 3],
    },
    /// 複屈折材の板の出口
    BirefringentOut,
    /// 利用者定義の面（登録のモデルの名前と設定）
    User {
        /// 登録のモデルの名前
        model: String,
        /// モデルの設定（数・文字列・数の並び）
        #[serde(default, skip_serializing_if = "is_default")]
        config: Config,
        /// 反射してから働く
        #[serde(default, skip_serializing_if = "is_default")]
        mirror: bool,
    },
}

fn identity() -> [f64; 8] {
    [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]
}

fn is_identity(m: &[f64; 8]) -> bool {
    *m == identity()
}

/// 媒質: ガラスの名前（"AIR" は空気）、屈折率の数（分散なし）、モデルガラス `{n, v, dpgf}`、屈折率分布 `{grin}`。
/// 数を文字列で書いた名前（`"1.5"`・`"1.5,60"`）は誤り（数か `{n, v}` で書く）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, try_from = "MediumRepr")]
pub enum MediumSpec {
    /// ガラスの名前（"AIR" は空気）
    Name(String),
    /// 屈折率（分散なし）
    Index(f64),
    /// モデルガラス
    Model(ModelGlass),
    /// 屈折率分布
    Grin(GrinSpec),
}

/// [`MediumSpec`] の読み（名前の検査の前）
#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
enum MediumRepr {
    /// ガラスの名前（"AIR" は空気）
    Name(String),
    /// 屈折率（分散なし）
    Index(f64),
    /// モデルガラス
    Model(ModelGlass),
    /// 屈折率分布
    Grin(GrinSpec),
}

impl TryFrom<MediumRepr> for MediumSpec {
    type Error = String;
    fn try_from(r: MediumRepr) -> Result<Self, String> {
        Ok(match r {
            MediumRepr::Name(n) => {
                if matches!(
                    lensbench_core::material::Material::parse(&n),
                    lensbench_core::material::Material::Index(_)
                        | lensbench_core::material::Material::Model { .. }
                ) || n.trim().parse::<f64>().is_ok()
                {
                    return Err(format!(
                        "medium {n:?}: write a number (index) or {{\"n\": …, \"v\": …}} (a model glass), not a string"
                    ));
                }
                MediumSpec::Name(n)
            }
            MediumRepr::Index(n) => MediumSpec::Index(n),
            MediumRepr::Model(m) => MediumSpec::Model(m),
            MediumRepr::Grin(g) => MediumSpec::Grin(g),
        })
    }
}

/// モデルガラス（n は d 線の屈折率、v はアッベ数、0 は分散なし）
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelGlass {
    /// d 線の屈折率
    pub n: f64,
    /// アッベ数（省略・0 は分散なし）
    #[serde(default, skip_serializing_if = "is_default")]
    pub v: f64,
    /// 部分分散比のずれ ΔPgF（省略は 0）
    #[serde(default, skip_serializing_if = "is_default")]
    pub dpgf: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GrinSpec {
    /// 屈折率分布
    pub grin: Box<sf::Grin>,
}

impl MediumSpec {
    /// ガラスの名前（名前でなければ None）
    pub fn name(&self) -> Option<&str> {
        match self {
            MediumSpec::Name(n) => Some(n),
            _ => None,
        }
    }

    /// 空気か（名前 "AIR"・空、屈折率 1 の分散なし）
    pub fn is_air(&self) -> bool {
        match self {
            MediumSpec::Name(n) => crate::blocks::is_air_name(n),
            _ => false,
        }
    }

    fn row(&self) -> sf::Medium {
        match self {
            MediumSpec::Name(n) => sf::Medium::Glass(n.clone()),
            MediumSpec::Index(n) => sf::Medium::Data(sf::MediumData::Model {
                nd: *n,
                vd: 0.0,
                dpgf: 0.0,
            }),
            MediumSpec::Model(m) => sf::Medium::Data(sf::MediumData::Model {
                nd: m.n,
                vd: m.v,
                dpgf: m.dpgf,
            }),
            MediumSpec::Grin(g) => sf::Medium::Data(sf::MediumData::Grin(g.grin.clone())),
        }
    }

    fn of_row(m: &sf::Medium) -> MediumSpec {
        match m {
            sf::Medium::Glass(n) => MediumSpec::Name(n.clone()),
            sf::Medium::Data(sf::MediumData::Model { nd, vd, dpgf })
                if *vd == 0.0 && *dpgf == 0.0 =>
            {
                MediumSpec::Index(*nd)
            }
            sf::Medium::Data(sf::MediumData::Model { nd, vd, dpgf }) => {
                MediumSpec::Model(ModelGlass {
                    n: *nd,
                    v: *vd,
                    dpgf: *dpgf,
                })
            }
            sf::Medium::Data(sf::MediumData::Grin(g)) => {
                MediumSpec::Grin(GrinSpec { grin: g.clone() })
            }
        }
    }
}

impl MediumSpec {
    /// 名前が MIRROR なら誤り。反射は媒質ではなく面の働きで、媒質だけを替えると後ろの面が反射した向きに並ばない
    fn not_mirror(&self) -> Result<(), String> {
        match self {
            MediumSpec::Name(n) if n.trim().eq_ignore_ascii_case("MIRROR") => Err(
                "MIRROR is not a medium (remove it and use a mirror block, or \"action\": \"reflect\" on a surface inside a lens)".into(),
            ),
            _ => Ok(()),
        }
    }

    /// 空気の間隔などを満たす媒質（屈折率分布は使えない）
    pub fn material(&self) -> lensbench_core::Result<lensbench_core::material::Material> {
        use lensbench_core::material::Material;
        self.not_mirror()?;
        Ok(match self {
            MediumSpec::Name(n) => Material::parse(n),
            MediumSpec::Index(n) => Material::Index(*n),
            MediumSpec::Model(m) if m.v == 0.0 => Material::Index(m.n),
            MediumSpec::Model(m) => Material::Model {
                nd: m.n,
                vd: m.v,
                dpgf: m.dpgf,
            },
            MediumSpec::Grin(_) => {
                return Err("a gradient index medium only goes on a surface".into())
            }
        })
    }

    /// 組合せ・GUI の欄の文字（名前、数、`n,v[,dpgf]`）から。[`MediumSpec::text`] の逆
    pub fn from_text(t: &str) -> MediumSpec {
        use lensbench_core::material::Material;
        match Material::parse(t) {
            Material::Index(n) => MediumSpec::Index(n),
            Material::Model { nd, vd, dpgf } => {
                MediumSpec::Model(ModelGlass { n: nd, v: vd, dpgf })
            }
            _ => match t.trim().parse::<f64>() {
                Ok(n) => MediumSpec::Index(n),
                Err(_) => MediumSpec::Name(t.trim().to_string()),
            },
        }
    }

    /// 組合せ・GUI の欄の文字（名前、数、`n,v[,dpgf]`）
    pub fn text(&self) -> String {
        match self {
            MediumSpec::Name(n) => n.clone(),
            MediumSpec::Index(n) => n.to_string(),
            MediumSpec::Model(m) if m.dpgf == 0.0 => format!("{},{}", m.n, m.v),
            MediumSpec::Model(m) => format!("{},{},{}", m.n, m.v, m.dpgf),
            MediumSpec::Grin(_) => "GRIN".into(),
        }
    }
}

/// 組合せ・GUI の欄の文字の媒質を、プロジェクトの JSON の値に（空は None）
pub fn medium_json(t: &str) -> Option<serde_json::Value> {
    let t = t.trim();
    (!t.is_empty()).then(|| serde_json::to_value(MediumSpec::from_text(t)).unwrap_or_default())
}

/// プロジェクトの JSON の媒質の値を、組合せ・GUI の欄の文字に（無ければ空）
pub fn medium_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => String::new(),
        x => serde_json::from_value::<MediumSpec>(x.clone())
            .map(|m| m.text())
            .unwrap_or_default(),
    }
}

impl From<&str> for MediumSpec {
    fn from(n: &str) -> Self {
        MediumSpec::Name(n.to_string())
    }
}

/// 曲率の書き方（[`SurfSpec::from_row`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurvWord {
    /// `radius`（手で書く所・GUI）
    Radius,
    /// `c`（システムファイル・書き戻し。往復で値が変わらない）
    C,
}

impl SurfSpec {
    /// 曲率 [1/mm]（`radius` と `c` を両方書いたら誤り）
    pub fn curv(&self) -> Result<f64, String> {
        match (self.radius, self.c) {
            (Some(_), Some(_)) => Err("a surface has both radius and c (write one)".into()),
            (Some(r), None) => Ok(if r == 0.0 || r.is_infinite() {
                0.0
            } else {
                1.0 / r
            }),
            (None, Some(c)) => Ok(c),
            (None, None) => Ok(0.0),
        }
    }

    /// 曲率を書く（書き方 w で。0 は書かない）
    pub fn set_curv(&mut self, c: f64, w: CurvWord) {
        (self.radius, self.c) = match w {
            CurvWord::Radius if c == 0.0 => (None, None),
            CurvWord::Radius => (Some(1.0 / c), None),
            // −0 は書く（読み直して符号までビット一致させる）
            CurvWord::C if c.to_bits() == 0 => (None, None),
            CurvWord::C => (None, Some(c)),
        };
    }

    /// 半直径を自動にするか
    pub fn semi_auto(&self) -> bool {
        self.semi.is_none_or(Semi::is_auto)
    }

    /// 媒質の名前（空気・名前でない媒質は None）
    pub fn medium_name(&self) -> Option<&str> {
        self.medium.as_ref().and_then(MediumSpec::name)
    }

    /// システムファイルの行の値に（種類に合わない欄は誤り）
    pub fn to_row(&self) -> Result<Row, String> {
        self.medium
            .as_ref()
            .map_or(Ok(()), MediumSpec::not_mirror)?;
        let c = self.curv()?;
        let k = self.conic;
        let a = self.asph.clone();
        let kind = self.shape;
        let wrong = |what: &str, ok: bool| -> Result<(), String> {
            if ok {
                Ok(())
            } else {
                Err(format!(
                    "{what} doesn't go with shape {:?}",
                    kind_name(kind)
                ))
            }
        };
        wrong("toroid", self.toroid.is_none() || kind == ShapeKind::Toroid)?;
        wrong(
            "zernike",
            self.zernike.is_none()
                || matches!(
                    kind,
                    ShapeKind::ZernikeStandard | ShapeKind::ZernikeFringe | ShapeKind::GridSag
                ),
        )?;
        wrong("grid", self.grid.is_none() || kind == ShapeKind::GridSag)?;
        wrong("tilted", self.tilted.is_none() || kind == ShapeKind::Tilted)?;
        wrong(
            "irregular",
            self.irregular.is_none() || kind == ShapeKind::Irregular,
        )?;
        wrong("user", self.user.is_none() || kind == ShapeKind::User)?;
        let biconic = kind == ShapeKind::BiconicXy;
        wrong("biconic", self.biconic.is_none() || biconic)?;
        wrong("xy", self.xy.is_none() || biconic)?;
        let no_asph = |what: &str| -> Result<(), String> {
            if a.iter().any(|x| *x != 0.0) {
                Err(format!("a {what} surface has no asph"))
            } else {
                Ok(())
            }
        };
        let fresnel = matches!(self.action, Some(SurfAction::Fresnel { .. }));
        let shape = match kind {
            _ if fresnel => {
                if kind != ShapeKind::Standard {
                    return Err(
                        "a Fresnel surface has no shape (its profile is radius, conic and asph)"
                            .into(),
                    );
                }
                None
            }
            ShapeKind::Standard if !a.is_empty() => {
                Some(sf::Shape::EvenAsphere { c, k, a: a.clone() })
            }
            ShapeKind::Standard if c.to_bits() != 0 || k.to_bits() != 0 => {
                Some(sf::Shape::Conic { c, k })
            }
            ShapeKind::Standard => None,
            ShapeKind::OddAsphere => Some(sf::Shape::OddAsphere { c, k, b: a.clone() }),
            ShapeKind::Toroid => {
                let t = self.toroid.unwrap_or_default();
                let cx = curv_x("toroid", t.radius_x, t.cx)?.unwrap_or(0.0);
                Some(sf::Shape::Toroid {
                    c,
                    k,
                    a: a.clone(),
                    cx,
                })
            }
            ShapeKind::ZernikeStandard | ShapeKind::ZernikeFringe => {
                let z = sf::ZernikeShape {
                    c,
                    k,
                    a: a.clone(),
                    terms: self.zernike.clone(),
                };
                Some(if kind == ShapeKind::ZernikeStandard {
                    sf::Shape::ZernikeStandard(z)
                } else {
                    sf::Shape::ZernikeFringe(z)
                })
            }
            ShapeKind::GridSag => {
                let g = self.grid.clone().unwrap_or_default();
                Some(sf::Shape::GridSag {
                    c,
                    k,
                    a: a.clone(),
                    terms: self.zernike.clone(),
                    grid: g.data,
                    grid_file: g.file,
                })
            }
            ShapeKind::Tilted => {
                no_asph("tilted")?;
                Some(sf::Shape::Tilted {
                    tan: self.tilted.unwrap_or_default().tan,
                    c,
                    k,
                })
            }
            ShapeKind::Irregular => {
                no_asph("irregular")?;
                let i = self.irregular.unwrap_or_default();
                Some(sf::Shape::Irregular {
                    c,
                    k,
                    decenter: i.decenter,
                    tilt: i.tilt,
                    zs: i.zs,
                    za: i.za,
                    zc: i.zc,
                    angle: i.angle,
                })
            }
            ShapeKind::Cylinder => Some(sf::Shape::Cylinder { c, k, a: a.clone() }),
            ShapeKind::User => {
                no_asph("user")?;
                let u = self.user.clone().unwrap_or_default();
                Some(sf::Shape::User {
                    c,
                    k,
                    model: u.model,
                    config: u.config,
                    flip_z: u.flip_z,
                    mirror_x: u.mirror_x,
                })
            }
            ShapeKind::BiconicXy => {
                no_asph("biconic_xy")?;
                let x = match self.biconic {
                    None => None,
                    Some(b) => Some(XSection {
                        c: curv_x("biconic", b.radius_x, b.cx)?
                            .ok_or("biconic: write radius_x or cx (0 is flat along x)")?,
                        k: b.conic_x,
                    }),
                };
                Some(sf::Shape::BiconicXy {
                    c,
                    k,
                    x,
                    xy: self.xy.clone(),
                })
            }
        };
        let action = match &self.action {
            None => None,
            Some(SurfAction::Reflect) => Some(sf::Action::Reflect),
            Some(SurfAction::GhostReflect { medium }) => Some(sf::Action::GhostReflect {
                medium: medium.clone(),
            }),
            Some(SurfAction::Paraxial {
                f,
                opd_mode,
                mirror,
            }) => Some(sf::Action::Paraxial {
                f: *f,
                opd_mode: *opd_mode,
                mirror: *mirror,
            }),
            Some(SurfAction::Jones {
                matrix,
                retarder,
                mirror,
            }) => Some(sf::Action::Jones {
                matrix: *matrix,
                retarder: retarder.clone(),
                mirror: *mirror,
            }),
            Some(SurfAction::Polarizer(p)) => {
                Some(jones_of(p.retarder().map_err(|e| e.to_string())?))
            }
            Some(SurfAction::Waveplate(w)) => {
                Some(jones_of(w.retarder().map_err(|e| e.to_string())?))
            }
            Some(SurfAction::Binary2 { phase, mirror }) => Some(sf::Action::Binary2 {
                phase: phase.clone(),
                mirror: *mirror,
            }),
            Some(SurfAction::Binary1 { phase, mirror }) => Some(sf::Action::Binary1 {
                phase: phase.clone(),
                mirror: *mirror,
            }),
            Some(SurfAction::Grating {
                lines_per_mm,
                order,
                mirror,
            }) => Some(sf::Action::Grating {
                lines_per_mm: *lines_per_mm,
                order: *order,
                mirror: *mirror,
            }),
            Some(SurfAction::Fresnel { mirror }) => Some(sf::Action::Fresnel {
                c,
                k,
                a: self.asph.clone(),
                mirror: *mirror,
            }),
            Some(SurfAction::CylinderFresnel { bend, mirror }) => {
                Some(sf::Action::CylinderFresnel {
                    bend: bend.clone(),
                    mirror: *mirror,
                })
            }
            Some(SurfAction::BirefringentIn { mode, axis }) => {
                if self.medium.as_ref().is_none_or(MediumSpec::is_air) {
                    return Err(
                        "write medium (the ordinary material) on the entrance surface of a birefringent plate"
                            .into(),
                    );
                }
                if *mode > 3 {
                    return Err(format!("birefringent plate mode {mode} (0 to 3)"));
                }
                if !(axis.iter().all(|v| v.is_finite()) && axis.iter().any(|v| *v != 0.0)) {
                    return Err(
                        "the crystal axis of the birefringent plate is 0 or not a number".into(),
                    );
                }
                Some(sf::Action::BirefringentIn {
                    mode: *mode,
                    axis: *axis,
                })
            }
            Some(SurfAction::BirefringentOut) => Some(sf::Action::BirefringentOut),
            Some(SurfAction::User {
                model,
                config,
                mirror,
            }) => Some(sf::Action::User {
                model: model.clone(),
                config: config.clone(),
                mirror: *mirror,
            }),
        };
        for (what, t) in [
            ("coordinate break", &self.coordinate_break),
            ("before", &self.before),
        ] {
            if t.is_some_and(|t| t.order > 1) {
                return Err(format!(
                    "{what} order {} (0 or 1)",
                    t.map_or(0, |t| t.order)
                ));
            }
        }
        if self.coordinate_break.is_some()
            && (c != 0.0 || k != 0.0 || !a.is_empty() || kind != ShapeKind::Standard)
        {
            return Err("a coordinate break has no shape".into());
        }
        Ok(Row {
            object: self.object,
            image: self.image,
            comment: self.comment.clone(),
            coordinate_break: self.coordinate_break,
            shape,
            action,
            aperture: self.aperture.map(|ap| ap.row()),
            coating: self.coating.clone(),
            stop: self.stop,
            semi: Some(match self.semi {
                None | Some(Semi::Auto(_)) => sf::Semi::Auto(sf::Auto::Auto),
                Some(Semi::Value(v)) => sf::Semi::Value(v),
            }),
            before: self.before,
            after: self.after,
            ignore: self.ignore,
            t: self.t,
            medium: self.medium.as_ref().map(MediumSpec::row),
            dn: self.dn,
            disp: self.disp,
            dnd: self.dnd,
            dvd: self.dvd,
            tce: self.tce,
            mech: match self.mech {
                Some(Semi::Value(v)) => Some(v),
                _ => None,
            },
            chip: self.chip,
            density: self.density.clone(),
            figure_error: self.figure_error.clone(),
        })
    }

    /// システムファイルの行の値から（曲率は書き方 w で）。偏光子・波長板で書ける Jones の面はその書き方で
    pub fn from_row(r: &Row, w: CurvWord) -> SurfSpec {
        let mut s = SurfSpec {
            comment: r.comment.clone(),
            coordinate_break: r.coordinate_break,
            before: r.before,
            after: r.after,
            aperture: r.aperture.map(SurfAperture::of_row),
            coating: r.coating.clone(),
            semi: match r.semi {
                Some(sf::Semi::Auto(_)) => None,
                Some(sf::Semi::Value(v)) => Some(Semi::Value(v)),
                // 行の省略は自動（座標ブレークは 0 の固定）
                None if r.coordinate_break.is_some() => Some(Semi::Value(0.0)),
                None => None,
            },
            mech: r.mech.map(Semi::Value),
            chip: r.chip,
            density: r.density.clone(),
            figure_error: r.figure_error.clone(),
            t: r.t,
            medium: r.medium.as_ref().map(MediumSpec::of_row),
            dn: r.dn,
            disp: r.disp,
            dnd: r.dnd,
            dvd: r.dvd,
            tce: r.tce,
            ignore: r.ignore,
            stop: r.stop,
            object: r.object,
            image: r.image,
            ..Default::default()
        };
        let (c, k) = match &r.shape {
            None => (0.0, 0.0),
            Some(sf::Shape::Conic { c, k }) => (*c, *k),
            Some(sf::Shape::EvenAsphere { c, k, a }) => {
                s.asph = a.clone();
                (*c, *k)
            }
            Some(sf::Shape::OddAsphere { c, k, b }) => {
                s.shape = ShapeKind::OddAsphere;
                s.asph = b.clone();
                (*c, *k)
            }
            Some(sf::Shape::Toroid { c, k, a, cx }) => {
                s.shape = ShapeKind::Toroid;
                s.asph = a.clone();
                s.toroid = (*cx != 0.0).then(|| match w {
                    CurvWord::Radius => ToroidSpec {
                        radius_x: Some(1.0 / cx),
                        cx: None,
                    },
                    CurvWord::C => ToroidSpec {
                        radius_x: None,
                        cx: Some(*cx),
                    },
                });
                (*c, *k)
            }
            Some(sf::Shape::ZernikeStandard(z)) | Some(sf::Shape::ZernikeFringe(z)) => {
                s.shape = if matches!(r.shape, Some(sf::Shape::ZernikeStandard(_))) {
                    ShapeKind::ZernikeStandard
                } else {
                    ShapeKind::ZernikeFringe
                };
                s.asph = z.a.clone();
                s.zernike = z.terms.clone();
                (z.c, z.k)
            }
            Some(sf::Shape::GridSag {
                c,
                k,
                a,
                terms,
                grid,
                grid_file,
            }) => {
                s.shape = ShapeKind::GridSag;
                s.asph = a.clone();
                s.zernike = terms.clone();
                s.grid = (grid.is_some() || !grid_file.is_empty()).then(|| GridSpec {
                    data: grid.clone(),
                    file: grid_file.clone(),
                });
                (*c, *k)
            }
            Some(sf::Shape::Tilted { tan, c, k }) => {
                s.shape = ShapeKind::Tilted;
                s.tilted = Some(TiltedSpec { tan: *tan });
                (*c, *k)
            }
            Some(sf::Shape::Irregular {
                c,
                k,
                decenter,
                tilt,
                zs,
                za,
                zc,
                angle,
            }) => {
                s.shape = ShapeKind::Irregular;
                s.irregular = Some(IrregularSpec {
                    decenter: *decenter,
                    tilt: *tilt,
                    zs: *zs,
                    za: *za,
                    zc: *zc,
                    angle: *angle,
                });
                (*c, *k)
            }
            Some(sf::Shape::Cylinder { c, k, a }) => {
                s.shape = ShapeKind::Cylinder;
                s.asph = a.clone();
                (*c, *k)
            }
            Some(sf::Shape::User {
                c,
                k,
                model,
                config,
                flip_z,
                mirror_x,
            }) => {
                s.shape = ShapeKind::User;
                s.user = Some(UserShapeSpec {
                    model: model.clone(),
                    config: config.clone(),
                    flip_z: *flip_z,
                    mirror_x: *mirror_x,
                });
                (*c, *k)
            }
            Some(sf::Shape::BiconicXy { c, k, x, xy }) => {
                s.shape = ShapeKind::BiconicXy;
                s.biconic = x.map(|x| {
                    let (radius_x, cx) = match w {
                        CurvWord::Radius if x.c == 0.0 => (Some(0.0), None),
                        CurvWord::Radius => (Some(1.0 / x.c), None),
                        CurvWord::C => (None, Some(x.c)),
                    };
                    BiconicSpec {
                        radius_x,
                        cx,
                        conic_x: x.k,
                    }
                });
                s.xy = xy.clone();
                (*c, *k)
            }
        };
        s.action = r.action.as_ref().map(|a| match a {
            sf::Action::Reflect => SurfAction::Reflect,
            sf::Action::GhostReflect { medium } => SurfAction::GhostReflect {
                medium: medium.clone(),
            },
            sf::Action::Paraxial {
                f,
                opd_mode,
                mirror,
            } => SurfAction::Paraxial {
                f: *f,
                opd_mode: *opd_mode,
                mirror: *mirror,
            },
            sf::Action::Jones {
                matrix,
                retarder,
                mirror,
            } => match retarder
                .as_ref()
                .filter(|_| !mirror)
                .and_then(|r| friendly(r, *matrix))
            {
                Some(f) => f,
                None => SurfAction::Jones {
                    matrix: *matrix,
                    retarder: retarder.clone(),
                    mirror: *mirror,
                },
            },
            sf::Action::Binary2 { phase, mirror } => SurfAction::Binary2 {
                phase: phase.clone(),
                mirror: *mirror,
            },
            sf::Action::Binary1 { phase, mirror } => SurfAction::Binary1 {
                phase: phase.clone(),
                mirror: *mirror,
            },
            sf::Action::Grating {
                lines_per_mm,
                order,
                mirror,
            } => SurfAction::Grating {
                lines_per_mm: *lines_per_mm,
                order: *order,
                mirror: *mirror,
            },
            sf::Action::Fresnel { mirror, .. } => SurfAction::Fresnel { mirror: *mirror },
            sf::Action::CylinderFresnel { bend, mirror } => SurfAction::CylinderFresnel {
                bend: bend.clone(),
                mirror: *mirror,
            },
            sf::Action::BirefringentIn { mode, axis } => SurfAction::BirefringentIn {
                mode: *mode,
                axis: *axis,
            },
            sf::Action::BirefringentOut => SurfAction::BirefringentOut,
            sf::Action::User {
                model,
                config,
                mirror,
            } => SurfAction::User {
                model: model.clone(),
                config: config.clone(),
                mirror: *mirror,
            },
        });
        let (c, k) = match &r.action {
            Some(sf::Action::Fresnel { c, k, a, .. }) => {
                s.asph = a.clone();
                (*c, *k)
            }
            _ => (c, k),
        };
        s.set_curv(c, w);
        s.conic = k;
        s
    }
}

fn kind_name(k: ShapeKind) -> String {
    serde_json::to_value(k)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// 遅延板の Jones の面（行列は設計波長の値。偏光の追跡は波長ごとに遅延板から）
fn jones_of(r: lensbench_core::surface::Retarder) -> sf::Action {
    sf::Action::Jones {
        matrix: r.jones8(r.wl0),
        retarder: Some(sf::Retarder {
            axis_deg: r.axis_deg,
            tx: r.tx,
            ty: r.ty,
            retardance: r.retardance,
            order: r.order,
            wl0: r.wl0,
            plates: r
                .plates
                .iter()
                .map(|p| sf::Plate {
                    material: p.material.clone(),
                    thickness: p.thickness,
                    axis_deg: p.axis_deg,
                })
                .collect(),
        }),
        mirror: false,
    }
}

/// 遅延板を偏光子・波長板の書き方で（書けない・読み直して同じ値に戻らなければ None）。tx = ty は波長板、
/// tx > ty の遅延なしは偏光子
fn friendly(r: &sf::Retarder, matrix: [f64; 8]) -> Option<SurfAction> {
    let a = friendly_spec(r)?;
    let back = SurfSpec {
        action: Some(a.clone()),
        ..Default::default()
    }
    .to_row()
    .ok()?;
    let same = matches!(&back.action, Some(sf::Action::Jones { matrix: m, retarder: Some(q), .. }) if *m == matrix && q == r);
    same.then_some(a)
}

fn friendly_spec(r: &sf::Retarder) -> Option<SurfAction> {
    if r.retardance == 0.0 && r.order == 0 && r.tx > r.ty && r.plates.is_empty() && r.wl0 == 1.0 {
        let t = r.tx * r.tx;
        return Some(SurfAction::Polarizer(PolarizerSpec {
            axis_deg: r.axis_deg,
            extinction_ratio: if r.ty == 0.0 {
                f64::INFINITY
            } else {
                t / (r.ty * r.ty)
            },
            transmittance: t,
        }));
    }
    if r.tx != r.ty {
        return None;
    }
    // 板は厚さを書いて戻す（1 枚で軸 0 は material の書き方）
    let (material, thickness_mm, plates) = match r.plates.as_slice() {
        [] => (None, None, Vec::new()),
        [p] if p.axis_deg == 0.0 => (
            Some(p.material.clone()),
            (p.thickness > 0.0).then_some(p.thickness),
            Vec::new(),
        ),
        ps => (
            None,
            None,
            ps.iter()
                .map(|p| crate::model::PlateSpec {
                    material: p.material.clone(),
                    thickness_mm: p.thickness,
                    axis_deg: p.axis_deg,
                })
                .collect(),
        ),
    };
    Some(SurfAction::Waveplate(WaveplateSpec {
        retardance: r.retardance,
        wavelength_um: r.wl0,
        axis_deg: r.axis_deg,
        order: r.order,
        transmittance: r.tx * r.tx,
        material,
        thickness_mm,
        plates,
    }))
}

impl SurfAperture {
    fn row(self) -> sf::Aperture {
        match self {
            SurfAperture::Circular {
                min,
                max,
                dx,
                dy,
                hole_dx,
                hole_dy,
            } => sf::Aperture::Circular {
                min,
                max,
                dx,
                dy,
                hole_dx,
                hole_dy,
            },
            SurfAperture::Rect { hx, hy, dx, dy } => sf::Aperture::Rect { hx, hy, dx, dy },
            SurfAperture::Ellipse { hx, hy, dx, dy } => sf::Aperture::Ellipse { hx, hy, dx, dy },
            SurfAperture::Obscuration { min, max, dx, dy } => {
                sf::Aperture::Obscuration { min, max, dx, dy }
            }
            SurfAperture::Spider {
                width,
                arms,
                dx,
                dy,
            } => sf::Aperture::Spider {
                width,
                arms,
                dx,
                dy,
            },
            SurfAperture::Floating { semi } => sf::Aperture::Floating { semi },
        }
    }

    pub(crate) fn of_row(a: sf::Aperture) -> SurfAperture {
        match a {
            sf::Aperture::Circular {
                min,
                max,
                dx,
                dy,
                hole_dx,
                hole_dy,
            } => SurfAperture::Circular {
                min,
                max,
                dx,
                dy,
                hole_dx,
                hole_dy,
            },
            sf::Aperture::Rect { hx, hy, dx, dy } => SurfAperture::Rect { hx, hy, dx, dy },
            sf::Aperture::Ellipse { hx, hy, dx, dy } => SurfAperture::Ellipse { hx, hy, dx, dy },
            sf::Aperture::Obscuration { min, max, dx, dy } => {
                SurfAperture::Obscuration { min, max, dx, dy }
            }
            sf::Aperture::Spider {
                width,
                arms,
                dx,
                dy,
            } => SurfAperture::Spider {
                width,
                arms,
                dx,
                dy,
            },
            sf::Aperture::Floating { semi } => SurfAperture::Floating { semi },
        }
    }
}

impl From<Row> for SurfSpec {
    fn from(r: Row) -> Self {
        SurfSpec::from_row(&r, CurvWord::C)
    }
}

/// システムファイルの行（仕上げは行に書かず、システムの `finishes` に面の番号で書く）
impl TryFrom<SurfSpec> for Row {
    type Error = String;
    fn try_from(s: SurfSpec) -> Result<Self, String> {
        if s.scatter.is_some() || s.reflectance.is_some() {
            return Err(
                "a system file surface has no scatter or reflectance (write them in finishes)"
                    .into(),
            );
        }
        s.to_row()
    }
}

// ファイルでは SurfSpec と同じ書き方なので、スキーマも同じ定義を指す（id も同じにしないと別の名前の定義が増える）
impl JsonSchema for Row {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        SurfSpec::schema_name()
    }
    fn schema_id() -> std::borrow::Cow<'static, str> {
        SurfSpec::schema_id()
    }
    fn json_schema(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
        SurfSpec::json_schema(g)
    }
}

/// 往路を戻る面の並びの理想レンズは、両側が空気のものだけ（空気中なら向きを変えずに使える）
pub(crate) fn check_ideal_in_air(
    v: &[lensbench_core::surface::Surface],
) -> lensbench_core::Result<()> {
    let mut air = true;
    for s in v.iter().filter(|s| !s.is_coord_break()) {
        let after = s.mat.is_air();
        if s.typ() == lensbench_core::surface::SurfType::Paraxial && !(air && after) {
            return Err(
                "an ideal lens next to glass is not supported in a surface list on the return path"
                    .into(),
            );
        }
        air = after;
    }
    Ok(())
}

/// 面の並びのブロックの面の後の媒質: 並びの最後の面の後は空気。複屈折材の板の入口と出口は交互に並び、出口の後は
/// 空気か、貼り合わせた次の入口の結晶（厚さ 0）
pub(crate) fn check_crystal_order(
    v: &[lensbench_core::surface::Surface],
) -> lensbench_core::Result<()> {
    use lensbench_core::surface::Bire;
    let mut inside = false;
    for (i, s) in v.iter().enumerate() {
        match (&s.bire, inside) {
            (Some(Bire::In { .. }), false) => inside = true,
            (Some(Bire::Out), true) => {
                inside = false;
                if !crate::is_air(&s.mat) {
                    let next_in = matches!(
                        v.get(i + 1).and_then(|n| n.bire.as_ref()),
                        Some(Bire::In { .. })
                    );
                    if !next_in || s.t != 0.0 || v[i + 1].mat != s.mat {
                        return Err(
                            "the glass after the exit of a birefringent plate goes to the entrance of the next plate of the same material with thickness 0"
                                .into(),
                        );
                    }
                }
            }
            (Some(Bire::In { .. }), true) => {
                return Err("two birefringent plate entrances in a row (an exit is needed)".into())
            }
            (Some(Bire::Out), false) => {
                return Err("no entrance before the exit of a birefringent plate".into())
            }
            (None, true) => {
                return Err(
                    "no other surface can go between the entrance and exit of a birefringent plate"
                        .into(),
                )
            }
            (None, false) => {
                let last = v[i + 1..].iter().all(|n| n.is_coord_break());
                if last && !s.is_coord_break() && !crate::is_air(&s.mat) {
                    return Err("the last surface of a surface list is followed by air".into());
                }
            }
        }
    }
    if inside {
        return Err("a birefringent plate has no exit".into());
    }
    Ok(())
}
