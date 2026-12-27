//! 特許などの処方の表（面の表・非球面係数・可変間隔）の文字を、状態つきの文書にする。表計算・PDF から貼った文字と、
//! Optical Bench のテキスト形式（タブ区切り、同じ 3 つの表）を同じ読み手で読む。
//!
//! 読む所は 2 段: 文字から表へ（[`read`]、単位や列の並びの推し量り）と、表から文書へ（[`build`]、要素・状態・絞り径）。
//! 読めなかった行は黙って捨てず [`LensTable::unread`] に残し、作った系の近軸の値は表に書いてある値と並べて返す
//! （[`Check`]。写し間違いはここに出る）

pub mod build;
pub mod read;
mod text;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use build::{build, Built, Check, Item, Options};
pub use read::read;

/// 表の数と、書いてある桁の最後の 1（`51.60` なら 0.01。表の値と計算した値を比べる許容差に使う）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Num {
    pub v: f64,
    pub unit: f64,
}

/// 円錐係数の列の意味
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConicMeaning {
    /// 円錐係数 K（球面は 0）。ただし、書いてある値が全部ちょうど 1 なら 1 + K
    #[default]
    Auto,
    /// 円錐係数 K（球面は 0）
    K,
    /// 1 + K（球面は 1。式が 1 − κ(y/r)² の特許の κ）
    OnePlusK,
}

/// 面の後ろの間隔
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gap {
    Fixed(f64),
    /// 可変間隔 `d<番号>`
    Var(u32),
    /// バックフォーカス
    Back,
    /// 書いていない
    Blank,
}

/// 面の表の 1 行
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// 面の番号（書いていない絞りの行などは None）
    pub no: Option<u32>,
    /// 曲率半径（0 は平面）
    pub radius: f64,
    pub gap: Gap,
    /// d 線の屈折率（空気は None）
    pub nd: Option<f64>,
    /// アッベ数（書いていなければ 0 = 分散なし）
    pub vd: f64,
    /// 部分分散比 θgF
    pub pgf: Option<f64>,
    /// 有効径（直径）
    pub diameter: Option<f64>,
    pub stop: bool,
    /// 非球面の印（`*` など）がある
    pub marked: bool,
}

/// 非球面 1 面の係数
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Asphere {
    pub conic: Option<f64>,
    /// 次数 → 係数
    pub terms: BTreeMap<u32, f64>,
}

/// 状態（無限遠・近距離、広角・望遠など）ごとの値の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Quantity {
    FocalLength,
    FNumber,
    /// 半画角 [deg]
    HalfAngle,
    /// 像高（軸からの高さ）
    ImageHeight,
    /// 面 1 から像面まで
    TotalLength,
    BackFocus,
    Magnification,
    /// 物体から面 1 まで（無限遠は無限大）
    ObjectDistance,
    /// 物体から像面まで（撮影距離）
    ObjectToImage,
    /// 絞りの直径
    StopDiameter,
}

/// 状態 1 つの値
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Position {
    /// 表の列の題（無ければ空）
    pub title: String,
    pub values: BTreeMap<Quantity, Num>,
    /// 可変間隔 `d<番号>` の値
    pub gaps: BTreeMap<u32, f64>,
}

/// 読んだ表
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LensTable {
    pub title: String,
    pub rows: Vec<Row>,
    pub aspheres: BTreeMap<u32, Asphere>,
    /// 円錐係数の列の題が κ か（意味が文献で違う）
    pub kappa: bool,
    /// 状態ごとの値（いつも 1 つ以上）
    pub positions: Vec<Position>,
    /// 物体の行に書いてある物体距離
    pub object: Option<f64>,
    /// 表の中にあって読まなかった行（行の番号、1 始まりと文字）
    pub unread: Vec<(usize, String)>,
}
