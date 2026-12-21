//! モンテカルロ公差シミュレーション。
//!
//! 公差（[`Tol`]）は系のパラメータ（[`lensbench_core::param`] の [`Param`]: 厚さ・曲率半径・面の傾き偏心・屈折率のずれ・
//! 玉や群の偏心・傾き・移動など）のずれの範囲 [lo, hi] と分布。1 つの公差が複数のパラメータを同じ乱数で
//! 動かしてもよい（例: 玉の焦点距離 ±1% を、玉のすべての曲率半径を同じ比で変えて表す）。`relative` なら
//! ずれは今の値に対する比（r → r (1 + δ)）。
//!
//! 試行ごとに、すべての公差のずれを引いて系を作り、補償子（[`lensbench_optim::Var`]: ピント・群の位置など）を
//! 評価関数（[`Problem`] の項）で DLS により合わせ直して（[`McSpec::comp`]）、評価関数と項の値を記録する。
//! 評価量は最適化と同じ項（RMS 波面・RMS スポット・MTF・近軸量・利用者の項 など）で表す。
//! 項の値（[`Problem::term_values`]）は、目標のある項（MTF など）ではその量そのもの、スポット・波面では RMS。
//!
//! 分布（[`Dist`]）:
//! - `Uniform`: [lo, hi] の一様分布
//! - `Normal`: 中心 (lo + hi)/2、標準偏差 (hi − lo)/(2 cut) の正規分布を [lo, hi] で切ったもの（既定 cut = 2、
//!   範囲の端が ±2σ）
//! - `End`: lo か hi を半々（最悪側の組合せを見る）
//!
//! 抽選: 公差の分布は一括実行の枠組みの抽選（[`lensbench_runs::Draws`]、パラメータの掃引の [`lensbench_runs::Sampler`] と同じ
//! 乱数・分布・円の中の組）で引く（[`McSpec::draws`]）。試行 i のずれは種と i だけで決まり、並列に回しても、スレッド数に
//! よらず結果は同じになる。感度と試行の評価も一括実行の枠組み（[`lensbench_runs::run`]）で回す。
//! 複数の構成（マルチコンフィグ・ズームの各状態）は、同じずれをすべての構成に与える（同じ部品なので）。構成の間で
//! 面の番号が同じであること（玉・群のパラメータは名前で付けた番号なので、玉・群の並びが同じであること）。
//!
//! 感度（[`McSpec::sensitivity`]）: 公差ごとに、その公差だけを lo・hi にした系を（補償して）評価し、
//! 公称との差を出す（OpticStudio の感度解析の「最悪の項目」に当たる）。モンテカルロの結果からは、
//! 評価関数とずれ δ・|δ| の相関（[`McResult::correlation`]）も出す。
//!
//! 補償のしかた（[`CompMode`]、OpticStudio の公差解析の Comp）: `Optimize` は補償子を評価関数で DLS により合わせ直す
//! （Optimize All (DLS)）。`Paraxial` は補償子を使わず、像面の前の厚さを置き直して公称の近軸の焦点からのずれを保つ
//! （Paraxial Focus。像面の前の厚さの公差も打ち消す）。`None` は補償しない。
//!
//! 逆感度（[`McSpec::inverse`]、OpticStudio の Inverse Limit・Inverse Increment）: 感度の lo・hi で評価関数が上限
//! （Limit: 評価関数の値、Increment: 公称からの変化）を超える側だけ、その公差の範囲を上限ちょうどになるまで締める
//! （広げない。lo・hi は別々に解く）。試行（モンテカルロ）・感度の表・RSS の見積りは締めた範囲で求める（[`InverseTol`]）。
//!
//! 簡易設定（[`simple`]）: 玉ごとの公差の組（[`LensTol`]、既定の組 [`LensTol::preset`]）から公差の並びを作る。

use lensbench_core::error::Result;
use lensbench_core::invalid;
use lensbench_core::par;
use lensbench_core::param::{Kind, Param};
use lensbench_core::system::System;
use lensbench_core::units::UnitKind;
use lensbench_core::LockExt;
use lensbench_optim::{DlsOpts, Problem};
use lensbench_runs::{self as runs, Draws, Joint};
use std::sync::Mutex;

mod inverse;
mod surrogate;
pub use crate::tol_report::{SurrogateCheck, SurrogateInfo};
use inverse::run_inverse;
pub use inverse::{GlassShift, Inverse, InverseTarget, InverseTol};

/// 分布。設定の JSON では名前の文字列（"uniform"・"normal"・"normal:σの数"・"end"・"disc_x"・"disc_y:normal" など）
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize, schemars::JsonSchema)]
#[serde(try_from = "String")]
pub enum Dist {
    Uniform,
    /// 範囲の半分が cut σ の正規分布を範囲で切ったもの
    Normal {
        cut: f64,
    },
    /// lo か hi を半々
    End,
    /// 隣り合う 2 つの公差（x・y の組。[`pair_disc`]）を、中心 (lo+hi)/2・半径 (hi−lo)/2 の円（楕円）の中で引く
    /// 組の x。次の公差は同じ `normal` の [`Dist::DiscY`]。偏心・傾きの大きさが公差以下になる（x・y 別々の一様分布は角で √2 倍まで）。
    /// `normal` が None なら円の中で一様、Some(cut) なら半径が cut σ の等方の 2 次元正規分布を円で切ったもの
    DiscX {
        normal: Option<f64>,
    },
    /// [`Dist::DiscX`] の組の y
    DiscY {
        normal: Option<f64>,
    },
    /// 前の公差の向きの角度 [deg]（0〜360 の一様。モンテカルロの試行だけで引き、感度には出さない）。パラメータが無ければ前の
    /// 公差（パラメータ 2 つ）を、大きさ |ずれ|・向き（cos, sin）の組で与える（OpticStudio の TSDR・TEDR の向き）。
    /// パラメータがあれば、その値を角度だけ変える（TIRR の非点収差の向き）。.zmx の公差の表から作る
    DirAngle,
    /// 前の公差（パラメータ n 個）の向きの成分（−1〜1 の一様。直前の公差の後に n 個並べる。モンテカルロの試行だけで引き、
    /// 感度には出さない）。試行では n 個のパラメータを、成分を大きさ 1 にした向きに、大きさ max(|lo|, |hi|)·√n
    /// （各パラメータが範囲の端のときの √Σ²）で与える（OpticStudio の TEZI。RMS がいつも上限）。.zmx の公差の表から作る
    DirComp,
}

impl serde::Serialize for Dist {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.name())
    }
}

impl TryFrom<String> for Dist {
    type Error = String;
    fn try_from(s: String) -> std::result::Result<Dist, String> {
        Dist::parse(&s).map_err(|e| e.to_string())
    }
}

impl Dist {
    pub fn parse(s: &str) -> Result<Dist> {
        let l = s.trim().to_ascii_lowercase();
        Ok(match l.as_str() {
            "uniform" | "u" => Dist::Uniform,
            "normal" | "gauss" | "n" => Dist::Normal { cut: 2.0 },
            "end" | "ends" | "e" => Dist::End,
            "disc_x" => Dist::DiscX { normal: None },
            "disc_y" => Dist::DiscY { normal: None },
            "dir_angle" => Dist::DirAngle,
            "dir_comp" => Dist::DirComp,
            _ => {
                // disc_x:normal・disc_x:normal:3（y も）
                for (pre, y) in [("disc_x:", false), ("disc_y:", true)] {
                    if let Some(r) = l.strip_prefix(pre) {
                        let normal = match Dist::parse(r) {
                            Ok(Dist::Normal { cut }) => Some(cut),
                            Ok(Dist::Uniform) => None,
                            _ => invalid!(
                                "distribution {s} (disc_x, disc_x:normal, disc_x:normal:<number of σ>, and the same for y)"
                            ),
                        };
                        return Ok(if y {
                            Dist::DiscY { normal }
                        } else {
                            Dist::DiscX { normal }
                        });
                    }
                }
                // normal:3 のように σ の数を付けられる
                if let Some(c) = l
                    .strip_prefix("normal:")
                    .and_then(|v| v.parse::<f64>().ok())
                {
                    if c > 0.0 {
                        return Ok(Dist::Normal { cut: c });
                    }
                }
                invalid!("distribution {s} (uniform, normal, normal:<number of σ>, end, or a disc_x and disc_y pair)")
            }
        })
    }
    pub fn name(&self) -> String {
        match self {
            Dist::Uniform => "uniform".into(),
            Dist::Normal { cut } if *cut == 2.0 => "normal".into(),
            Dist::Normal { cut } => format!("normal:{cut}"),
            Dist::End => "end".into(),
            Dist::DirAngle => "dir_angle".into(),
            Dist::DirComp => "dir_comp".into(),
            Dist::DiscX { normal } | Dist::DiscY { normal } => {
                let xy = if matches!(self, Dist::DiscX { .. }) {
                    "x"
                } else {
                    "y"
                };
                match normal {
                    None => format!("disc_{xy}"),
                    Some(cut) => format!("disc_{xy}:{}", Dist::Normal { cut: *cut }.name()),
                }
            }
        }
    }
}

/// 公差 1 つ
#[derive(Debug, Clone, PartialEq)]
pub struct Tol {
    /// 表示の名前（"lens1 dx" など）
    pub label: String,
    /// 同じずれを与えるパラメータ（1 つ以上）
    pub params: Vec<Param>,
    pub lo: f64,
    pub hi: f64,
    /// ずれを今の値に対する比で与える
    pub relative: bool,
    pub dist: Dist,
    /// パラメータごとにずれに掛ける数（空はすべて 1）。鏡で折り返して往復する玉の厚さのように、往きと戻りで同じずれを
    /// 逆の符号で与えるときに -1
    pub scale: Vec<f64>,
    /// ガラスの nd・vd のずれ（params は面の [dn] で、確かめと表示の面の番号だけに使う。ずれは面の dnd・dvd に足す。
    /// scale・relative は使わない）
    pub glass: Option<GlassShift>,
}

impl Tol {
    /// ±pm の一様分布
    pub fn pm(label: impl Into<String>, param: Param, pm: f64) -> Tol {
        Tol {
            label: label.into(),
            params: vec![param],
            lo: -pm,
            hi: pm,
            relative: false,
            dist: Dist::Uniform,
            scale: Vec::new(),
            glass: None,
        }
    }

    /// パラメータ k のずれに掛ける数
    pub fn scale_of(&self, k: usize) -> f64 {
        self.scale.get(k).copied().unwrap_or(1.0)
    }

    /// 前の公差の向きを決める補助の公差（[`Dist::DirAngle`]・[`Dist::DirComp`]。感度・逆感度には出さない）
    pub fn is_aux(&self) -> bool {
        matches!(self.dist, Dist::DirAngle | Dist::DirComp)
    }
}

/// 公差 k の後ろに続く向きの補助の公差（パラメータの無いもの）: (角度の 1 つか, 成分の数)
fn aux_after(tols: &[Tol], k: usize) -> (bool, usize) {
    let rest = &tols[k + 1..];
    match rest.first() {
        Some(t) if t.dist == Dist::DirAngle && t.params.is_empty() => (true, 1),
        _ => (
            false,
            rest.iter()
                .take_while(|t| t.dist == Dist::DirComp && t.params.is_empty())
                .count(),
        ),
    }
}

/// モンテカルロの設定
#[derive(Debug, Clone)]
pub struct McSpec {
    /// 評価関数（構成と項）。変数（[`Problem::vars`]）は補償子
    pub problem: Problem,
    pub tols: Vec<Tol>,
    /// 試行の数（0 なら感度だけ）
    pub trials: usize,
    pub seed: u64,
    /// 補償子の DLS の設定（反復は少なめでよい）
    pub comp: DlsOpts,
    /// 公差ごとの感度も求める
    pub sensitivity: bool,
    /// 補償のしかた
    pub comp_mode: CompMode,
    /// 逆感度（None ならしない）。感度も求める
    pub inverse: Option<Inverse>,
    /// 試行と感度の評価のしかた
    pub method: McMethod,
    /// 代理モデルの確かめで許す差（[`SurrogateInfo::max_err`]）。超えたら全追跡で回し直す
    pub surrogate_tol: f64,
}

/// モンテカルロの試行・感度の評価のしかた
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum McMethod {
    /// 公称の系の感度（残差の 1 次の微分）の代理モデルで評価し、抜き取りと最も悪いものを全追跡で確かめる
    /// （[`SurrogateInfo`]）。差が許容を超えたら全追跡に戻す。逆感度・一括実行のファイル・近軸の焦点の補償では全追跡
    #[default]
    Surrogate,
    /// すべて全追跡（試行ごとに系を作り直し、補償子を DLS で合わせる）
    Full,
}

/// 補償のしかた（OpticStudio の公差解析の Comp）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompMode {
    /// 補償子（[`Problem::vars`]）を評価関数で DLS により合わせ直す（Optimize All (DLS)）
    #[default]
    Optimize,
    /// 補償子は使わず、構成ごとに像面の前の面の厚さを、近軸マージナル光線の焦点の動きだけ動かす（公称の焦点のずれを保つ。
    /// Paraxial Focus）
    Paraxial,
    /// 補償しない
    None,
}

impl McSpec {
    pub fn new(problem: Problem, tols: Vec<Tol>) -> McSpec {
        McSpec {
            problem,
            tols,
            trials: 100,
            seed: 1,
            comp: DlsOpts {
                max_iter: 10,
                ..Default::default()
            },
            sensitivity: true,
            comp_mode: CompMode::Optimize,
            inverse: None,
            method: McMethod::Surrogate,
            surrogate_tol: 0.2,
        }
    }

    pub fn check(&self) -> Result<()> {
        self.problem.check()?;
        if let Some(inv) = &self.inverse {
            match inv.target {
                InverseTarget::Limit(x) if !x.is_finite() => {
                    invalid!("inverse limit {x} is not finite")
                }
                InverseTarget::Increment(x) if !(x.is_finite() && x > 0.0) => {
                    invalid!("inverse increment {x} must be positive")
                }
                _ => {}
            }
            if !(inv.rtol.is_finite() && inv.rtol > 0.0) {
                invalid!("inverse rtol {} must be positive", inv.rtol);
            }
            if let Some(&k) = inv.skip.iter().find(|&&k| k >= self.tols.len()) {
                invalid!("inverse skip: no tolerance {k}");
            }
        }
        if self.comp_mode == CompMode::Paraxial {
            for s in &self.problem.configs {
                let m = s.image().checked_sub(1).filter(|&m| m >= 1);
                if m.is_none_or(|m| s.check_param(Param::new(m, Kind::Thick)).is_err()) {
                    invalid!(
                        "paraxial focus compensation needs a thickness before the image surface"
                    );
                }
            }
        }
        for (i, t) in self.tols.iter().enumerate() {
            if t.params.is_empty() && !t.is_aux() {
                invalid!("tolerance {i} ({}): no parameter", t.label);
            }
            if t.is_aux() && t.params.is_empty() {
                // 向きの補助: 前の公差（補助でない）の後ろに、角度 1 つか、パラメータの数だけの成分
                let p = (0..i).rev().find(|&j| !self.tols[j].is_aux());
                let ok = p.is_some_and(|j| {
                    let (angle, n) = aux_after(&self.tols, j);
                    let np = self.tols[j].params.len();
                    i <= j + n && if angle { np == 2 } else { n == np }
                });
                if !ok {
                    invalid!(
                        "tolerance {i} ({}): a direction ({}) follows a tolerance of two parameters (dir_angle) or as many components as its parameters (dir_comp)",
                        t.label,
                        t.dist.name()
                    );
                }
            }
            if !t.scale.is_empty() && t.scale.len() != t.params.len() {
                invalid!(
                    "tolerance {i} ({}): scale has {} values (the parameters are {})",
                    t.label,
                    t.scale.len(),
                    t.params.len()
                );
            }
            if !(t.lo.is_finite() && t.hi.is_finite() && t.lo <= t.hi) {
                invalid!("tolerance {i} ({}): range [{}, {}]", t.label, t.lo, t.hi);
            }
            let prev = i.checked_sub(1).map(|j| self.tols[j].dist);
            let next = self.tols.get(i + 1).map(|u| u.dist);
            let bad = match t.dist {
                Dist::DiscX { normal } => next != Some(Dist::DiscY { normal }),
                Dist::DiscY { normal } => prev != Some(Dist::DiscX { normal }),
                _ => false,
            };
            if bad {
                invalid!(
                    "tolerance {i} ({}): a distribution in a circle puts y (disc_y) of the same distribution right after x (disc_x)",
                    t.label
                );
            }
            if let Dist::Normal { cut }
            | Dist::DiscX { normal: Some(cut) }
            | Dist::DiscY { normal: Some(cut) } = t.dist
            {
                if !(cut > 0.0) {
                    invalid!(
                        "tolerance {i} ({}): number of σ of the normal distribution {cut}",
                        t.label
                    );
                }
            }
            for p in &t.params {
                if p.kind.is_object() {
                    invalid!(
                        "tolerance {i} ({}): moving the object point is not system data",
                        t.label
                    );
                }
                for s in &self.problem.configs {
                    s.check_param(*p)?;
                    if s.pickup_of(*p).is_some() {
                        invalid!(
                            "tolerance {i} ({}): {} is set by a pickup (give it to the source surface)",
                            t.label,
                            s.param_name(*p)
                        );
                    }
                }
            }
        }
        Ok(())
    }
}

/// 評価の結果（公称・試行・感度で共通）。一括実行のファイル（[`run_to`]）にも書く（有限でない値は null）
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Eval {
    /// 評価関数の値（補償の後。有限でなければ null）
    #[serde(deserialize_with = "nan_null::one")]
    pub merit: f64,
    /// 項ごとの値（[`Problem::term_values`]）
    #[serde(with = "nan_null")]
    pub terms: Vec<f64>,
    /// 補償子の値（補償の後、変数の順）
    #[serde(with = "nan_null")]
    pub comp: Vec<f64>,
}

/// 有限でない値を null で書き、null を NaN で読む（JSON に NaN は書けない）
mod nan_null {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(super) fn serialize<S: Serializer>(v: &[f64], s: S) -> Result<S::Ok, S::Error> {
        v.iter()
            .map(|x| x.is_finite().then_some(*x))
            .collect::<Vec<_>>()
            .serialize(s)
    }

    /// 1 つの値（null は NaN）
    pub(super) fn one<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
        Ok(Option::<f64>::deserialize(d)?.unwrap_or(f64::NAN))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<f64>, D::Error> {
        Ok(Vec::<Option<f64>>::deserialize(d)?
            .into_iter()
            .map(|x| x.unwrap_or(f64::NAN))
            .collect())
    }
}

/// 一括実行のファイルの 1 行の結果（評価 1 つ）
#[derive(serde::Serialize, serde::Deserialize)]
struct Row {
    #[serde(with = "nan_null")]
    deltas: Vec<f64>,
    eval: Option<Eval>,
    error: Option<String>,
}

/// 試行 1 回
#[derive(Debug, Clone, PartialEq)]
pub struct Trial {
    /// 公差ごとのずれ（relative なら比）
    pub deltas: Vec<f64>,
    /// 評価（追跡できなかった試行は None で、理由は error）
    pub eval: Option<Eval>,
    pub error: Option<String>,
}

/// 公差 1 つの感度
#[derive(Debug, Clone, PartialEq)]
pub struct Sens {
    pub tol: usize,
    /// lo・hi にしたときの評価（追跡できなければ None）
    pub lo: Option<Eval>,
    pub hi: Option<Eval>,
}

impl Sens {
    /// 公称からの評価関数の変化の大きい方（追跡できなければ ∞）
    pub fn worst(&self, nominal: f64) -> f64 {
        let d = |e: &Option<Eval>| {
            e.as_ref()
                .map_or(f64::INFINITY, |e| (e.merit - nominal).abs())
        };
        d(&self.lo).max(d(&self.hi))
    }
}

/// 統計
#[derive(Debug, Clone, PartialEq)]
pub struct Stats {
    pub n: usize,
    pub mean: f64,
    pub std: f64,
    pub min: f64,
    pub max: f64,
    /// (百分位, 値)
    pub percentiles: Vec<(f64, f64)>,
}

/// 値の統計（有限の値だけ）。百分位は線形補間
pub fn stats(values: &[f64], pcts: &[f64]) -> Stats {
    let mut v: Vec<f64> = values.iter().copied().filter(|x| x.is_finite()).collect();
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n == 0 {
        return Stats {
            n,
            mean: f64::NAN,
            std: f64::NAN,
            min: f64::NAN,
            max: f64::NAN,
            percentiles: pcts.iter().map(|&p| (p, f64::NAN)).collect(),
        };
    }
    let mean = v.iter().sum::<f64>() / n as f64;
    let var = if n > 1 {
        v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1) as f64
    } else {
        0.0
    };
    let pct = |p: f64| {
        let q = (p / 100.0).clamp(0.0, 1.0) * (n - 1) as f64;
        let i = q.floor() as usize;
        let f = q - i as f64;
        if i + 1 < n {
            v[i] + f * (v[i + 1] - v[i])
        } else {
            v[n - 1]
        }
    };
    Stats {
        n,
        mean,
        std: var.sqrt(),
        min: v[0],
        max: v[n - 1],
        percentiles: pcts.iter().map(|&p| (p, pct(p))).collect(),
    }
}

/// モンテカルロの結果
#[derive(Debug, Clone, PartialEq)]
pub struct McResult {
    /// 公称の系の評価（補償子も合わせた後。試行の評価と同じ条件）
    pub nominal: Eval,
    pub trials: Vec<Trial>,
    /// 公差の順（感度を求めなければ空）
    pub sensitivity: Vec<Sens>,
    /// 止めた（progress が false を返した）なら true。trials は終わった分だけ（試行の番号の順）
    pub cancelled: bool,
    /// 逆感度で締めた範囲（逆感度をしたときだけ、公差の順）。sensitivity の lo・hi の評価は締めた範囲の端のもの
    pub inverse: Option<Vec<InverseTol>>,
    /// 代理モデルで回したときの確かめ（[`McMethod::Surrogate`]）
    pub surrogate: Option<SurrogateInfo>,
}

impl McResult {
    /// 追跡できた試行の評価関数の値
    pub fn merits(&self) -> Vec<f64> {
        self.trials
            .iter()
            .filter_map(|t| t.eval.as_ref().map(|e| e.merit))
            .collect()
    }

    /// 項 k の値（追跡できた試行）
    pub fn term(&self, k: usize) -> Vec<f64> {
        self.trials
            .iter()
            .filter_map(|t| t.eval.as_ref().and_then(|e| e.terms.get(k).copied()))
            .collect()
    }

    /// 公差ごとの、評価関数とずれの相関係数（Pearson）: (ずれ δ との相関, |δ − 範囲の中心| との相関)。
    /// 1 次の効き（ピントのずれなど、符号で良くも悪くもなる）は前、2 次の効き（偏心など、どちらに動いても悪くなる）は
    /// 後に出る。試行が 3 回未満か、ずれが変わらない公差は NaN
    pub fn correlation(&self, tols: &[Tol]) -> Vec<(f64, f64)> {
        let ok: Vec<&Trial> = self.trials.iter().filter(|t| t.eval.is_some()).collect();
        let m: Vec<f64> = ok
            .iter()
            .map(|t| {
                t.eval
                    .as_ref()
                    .expect("only trials with an evaluation")
                    .merit
            })
            .collect();
        tols.iter()
            .enumerate()
            .map(|(i, t)| {
                let c = 0.5 * (t.lo + t.hi);
                let d: Vec<f64> = ok.iter().map(|x| x.deltas[i]).collect();
                let a: Vec<f64> = d.iter().map(|x| (x - c).abs()).collect();
                (pearson(&d, &m), pearson(&a, &m))
            })
            .collect()
    }
}

fn pearson(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len();
    if n < 3 {
        return f64::NAN;
    }
    let ma = a.iter().sum::<f64>() / n as f64;
    let mb = b.iter().sum::<f64>() / n as f64;
    let (mut sab, mut saa, mut sbb) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let (x, y) = (a[i] - ma, b[i] - mb);
        sab += x * y;
        saa += x * x;
        sbb += y * y;
    }
    if saa > 0.0 && sbb > 0.0 {
        sab / (saa * sbb).sqrt()
    } else {
        f64::NAN
    }
}

// ------------------------------------------------------------------------------------------ 抽選

impl Tol {
    /// 抽選の分布（[`lensbench_runs::Dist`]。範囲 [lo, hi] の中心と半幅で表し直す）。円の中の分布は組の 1 成分
    pub fn sample_dist(&self) -> runs::Dist {
        let (c, h) = (0.5 * (self.lo + self.hi), 0.5 * (self.hi - self.lo));
        match self.dist {
            Dist::Uniform => runs::Dist::Uniform {
                lo: self.lo,
                hi: self.hi,
            },
            Dist::Normal { cut } => runs::Dist::TruncNormal {
                mean: c,
                sigma: h / cut,
                cut,
            },
            Dist::End => runs::Dist::End {
                lo: self.lo,
                hi: self.hi,
            },
            Dist::DirAngle => runs::Dist::Uniform { lo: 0.0, hi: 360.0 },
            Dist::DirComp => runs::Dist::Uniform { lo: -1.0, hi: 1.0 },
            Dist::DiscX { normal } | Dist::DiscY { normal } => runs::Dist::Disc {
                center: c,
                radius: h,
                normal,
            },
        }
    }
}

impl McSpec {
    /// 試行のずれの抽選（[`lensbench_runs::Draws`]）。隣り合う [`Dist::DiscX`]・[`Dist::DiscY`] を組にする
    pub fn draws(&self) -> Result<Draws> {
        let mut joints = Vec::new();
        let mut k = 0;
        while k < self.tols.len() {
            if let (Dist::DiscX { normal }, Some(u)) = (self.tols[k].dist, self.tols.get(k + 1)) {
                if u.dist == (Dist::DiscY { normal }) {
                    joints.push(Joint::Disc { x: k, y: k + 1 });
                    k += 2;
                    continue;
                }
            }
            k += 1;
        }
        let mut dists: Vec<runs::Dist> = self.tols.iter().map(Tol::sample_dist).collect();
        // 向きを角度で引く公差（TSDR・TEDR）の大きさは 0 を中心に ±max(|lo|, |hi|) の範囲の分布（向きが一様なので符号は
        // 効かない。OpticStudio のモンテカルロと同じく 0 寄りに多い）
        for (k, t) in self.tols.iter().enumerate() {
            if !t.is_aux() && aux_after(&self.tols, k).0 {
                let m = t.lo.abs().max(t.hi.abs());
                dists[k] = Tol {
                    lo: -m,
                    hi: m,
                    ..t.clone()
                }
                .sample_dist();
            }
        }
        Draws::new(dists, None, joints, self.seed)
    }
}

// ------------------------------------------------------------------------------------------ 実行

/// パラメータのずれ（パラメータ, ずれ）
pub(crate) type ParamChange = (Param, f64);

/// ガラスの nd・vd のずれ（面, nd, vd）
pub(crate) type GlassChange = (usize, f64, f64);

/// 構成 s にずれ deltas を与えるときの、パラメータのずれ（公差の順。同じパラメータが何度も出ることがある）と、
/// ガラスの nd・vd のずれ（面, nd, vd）
pub(crate) fn changes(
    spec: &McSpec,
    s: &System,
    deltas: &[f64],
) -> Result<(Vec<ParamChange>, Vec<GlassChange>)> {
    let mut ch: Vec<(Param, f64)> = Vec::new();
    let mut gl: Vec<(usize, f64, f64)> = Vec::new();
    for (i, (t, &d)) in spec.tols.iter().zip(deltas).enumerate() {
        if d == 0.0 || (t.is_aux() && t.params.is_empty()) {
            continue;
        }
        if let Some(g) = &t.glass {
            let (a, b) = if g.abbe { (0.0, d) } else { (d, 0.0) };
            match gl.iter_mut().find(|x| x.0 == g.surf) {
                Some(x) => (x.1, x.2) = (x.1 + a, x.2 + b),
                None => gl.push((g.surf, a, b)),
            }
            continue;
        }
        let dir = direction(spec, i, deltas);
        for (k, &p) in t.params.iter().enumerate() {
            let dv = match &dir {
                Some(u) => u[k],
                None => t.scale_of(k) * if t.relative { s.get_param(p)? * d } else { d },
            };
            ch.push((p, dv));
        }
    }
    Ok((ch, gl))
}

/// 系 s にパラメータのずれ ch とガラスのずれ gl を与えた系
pub(crate) fn apply_changes(
    s: &System,
    ch: &[(Param, f64)],
    gl: &[(usize, f64, f64)],
) -> Result<System> {
    let mut s = s.clone();
    if !gl.is_empty() {
        s.edit(|rx| {
            for &(j, a, b) in gl {
                let d = &mut rx.surfaces[j];
                d.dnd += a;
                d.dvd += b;
            }
            Ok(())
        })?;
    }
    if ch.is_empty() {
        return Ok(s);
    }
    // 同じパラメータの公差は今の値に順に足す
    let mut abs: Vec<(Param, f64)> = Vec::new();
    for &(p, dv) in ch {
        match abs.iter_mut().find(|x| x.0 == p) {
            Some(x) => x.1 += dv,
            None => abs.push((p, s.get_param(p)? + dv)),
        }
    }
    s.with_params_fast(&abs)
}

/// ずれ deltas を与えた構成
pub fn perturbed(spec: &McSpec, deltas: &[f64]) -> Result<Vec<System>> {
    if deltas.len() != spec.tols.len() {
        invalid!(
            "{} offsets (the tolerances are {})",
            deltas.len(),
            spec.tols.len()
        );
    }
    spec.problem
        .configs
        .iter()
        .map(|s| {
            let (ch, gl) = changes(spec, s, deltas)?;
            apply_changes(s, &ch, &gl)
        })
        .collect()
}

/// 公差 i の向きの補助（[`Dist::DirAngle`]・[`Dist::DirComp`]）が引かれていれば（試行）、パラメータごとのずれ。
/// 感度（補助のずれが 0）なら None で、ずれは `scale` で与える
fn direction(spec: &McSpec, i: usize, deltas: &[f64]) -> Option<Vec<f64>> {
    let t = &spec.tols[i];
    if t.is_aux() {
        return None;
    }
    let (angle, n) = aux_after(&spec.tols, i);
    let a = &deltas[i + 1..i + 1 + n];
    if n == 0 || a.iter().all(|&x| x == 0.0) {
        return None;
    }
    let d = deltas[i];
    if angle {
        let th = a[0].to_radians();
        return Some(vec![d * th.cos(), d * th.sin()]);
    }
    let norm = a.iter().map(|x| x * x).sum::<f64>().sqrt();
    // 大きさは各パラメータが範囲の端 max(|lo|, |hi|) のときの √Σ²（TEZI の RMS の上限）
    let m = t.lo.abs().max(t.hi.abs()) * (n as f64).sqrt();
    Some(a.iter().map(|x| m * x / norm).collect())
}

/// ずれ deltas の系を補償して評価する
pub fn evaluate(spec: &McSpec, deltas: &[f64]) -> Result<Eval> {
    let mut configs = perturbed(spec, deltas)?;
    match spec.comp_mode {
        CompMode::Optimize => {
            let p = spec.problem.with_configs(configs);
            eval_problem(&p, &spec.comp, true)
        }
        CompMode::Paraxial => {
            for (c, s0) in configs.iter_mut().zip(&spec.problem.configs) {
                *c = paraxial_focus(c, s0)?;
            }
            eval_fixed(&spec.problem.with_configs(configs))
        }
        CompMode::None => eval_fixed(&spec.problem.with_configs(configs)),
    }
}

/// 補償しない評価（補償子の値は今の値）
fn eval_fixed(p: &Problem) -> Result<Eval> {
    eval_problem(p, &DlsOpts::default(), false)
}

/// 像面の前の面 m から近軸マージナル光線の焦点までの距離（主波長、鏡の向きも込み）
fn paraxial_focus_distance(s: &System) -> Result<f64> {
    let m = s.image() - 1;
    let (y, u) = &s.paraxial().marginal;
    let mirrors = s.surfaces[1..=m]
        .iter()
        .filter(|d| !d.ignore && d.is_mirror())
        .count();
    let sgn = if mirrors % 2 == 1 { -1.0 } else { 1.0 };
    let z = -y[m] / (sgn * u[m]);
    if !z.is_finite() {
        invalid!("paraxial focus compensation: the marginal ray is parallel to the axis after surface {m}");
    }
    Ok(z)
}

/// ずらした系 s の像面の前の厚さを、近軸の焦点からのずれ（厚さ − 焦点までの距離）が公称の系 s0 と同じになるように
/// 置いた系（OpticStudio の Paraxial Focus）。像面の前の厚さそのものの公差も打ち消す（OpticStudio 2026 R1.01 で
/// その行の変化が 0 になることを確かめた）
fn paraxial_focus(s: &System, s0: &System) -> Result<System> {
    let m = s.image() - 1;
    let p = Param::new(m, Kind::Thick);
    let defocus0 = s0.get_param(p)? - paraxial_focus_distance(s0)?;
    let t = paraxial_focus_distance(s)? + defocus0;
    if t == s.get_param(p)? {
        return Ok(s.clone());
    }
    s.with_params_fast(&[(p, t)])
}

fn eval_problem(p: &Problem, o: &DlsOpts, compensate: bool) -> Result<Eval> {
    let x = if compensate && !p.vars.is_empty() {
        lensbench_optim::dls_inner(p, o)?.x
    } else {
        p.x0()?
    };
    let (merit, terms) = p.merit_and_terms(&x)?;
    let terms = terms.into_iter().map(|t| t.value()).collect();
    Ok(Eval {
        merit,
        terms,
        comp: x,
    })
}

/// 評価の結果（追跡できなければ理由）
type Outcome = std::result::Result<Eval, String>;

/// 評価 1 つの結果の置き場（評価しなかったものは None）
type Slot = Mutex<Option<(Vec<f64>, Outcome)>>;

/// 試行 i のずれ（[`McSpec::draws`] の i 番目。種と i だけで決まる）
pub fn draw_trial(spec: &McSpec, i: usize) -> Result<Vec<f64>> {
    Ok(spec.draws()?.draw(i))
}

/// 隣り合う x・y の公差の組（同じ面・玉・群の dx と dy、tx と ty。パラメータの数が同じもの）を、円の中の
/// 分布（[`Dist::DiscX`]・[`Dist::DiscY`]、normal が None で一様・Some(cut) で 2 次元正規）にする。偏心・傾き・くさびの
/// 大きさを公差以下にしたいときに。組にした数を返す
pub fn pair_disc(tols: &mut [Tol], normal: Option<f64>) -> usize {
    use lensbench_core::param::Kind as K;
    use lensbench_core::units::UnitKind as U;
    let partner = |a: K| -> Option<K> {
        Some(match a {
            K::Dx => K::Dy,
            K::Tx => K::Ty,
            K::Unit(U::Dx) => K::Unit(U::Dy),
            K::Unit(U::Tx) => K::Unit(U::Ty),
            _ => return None,
        })
    };
    let is_pair = |a: &Tol, b: &Tol| {
        !a.relative
            && !b.relative
            && a.params.len() == b.params.len()
            && a.scale == b.scale
            && a.params
                .iter()
                .zip(&b.params)
                .all(|(p, q)| p.index() == q.index() && partner(p.kind) == Some(q.kind))
    };
    let mut n = 0;
    let mut k = 0;
    while k + 1 < tols.len() {
        if is_pair(&tols[k], &tols[k + 1]) {
            tols[k].dist = Dist::DiscX { normal };
            tols[k + 1].dist = Dist::DiscY { normal };
            n += 1;
            k += 2;
        } else {
            k += 1;
        }
    }
    n
}

/// モンテカルロを回す。試行は並列に回す（[`lensbench_core::par::with_threads`] に従う）。
/// 試行・感度の評価が 1 つ終わるごとに、文脈の受け手（[`par::with_progress`]）へ [`par::Event::Count`] を別のスレッドから知らせる。
/// 文脈の中断の印（[`par::with_cancel`]）が倒れたら新しい評価を始めず、そこまでの結果を返す（`cancelled`）
/// 感度と試行は一括実行の枠組み（[`lensbench_runs::run`]、ファイルには書かない）で回す
pub fn run(spec: &McSpec) -> Result<McResult> {
    run_to(spec, &runs::RunOpts::default())
}

/// [`run`] と同じ。o.out があれば評価（感度の lo・hi、試行）を 1 つずつ一括実行の JSONL に書き、o.resume なら
/// 同じ頭（o.header）のファイルの続きから回す（書いた評価は飛ばす）。タスク k は k < 2×公差の数（感度があるとき）が感度、
/// ほかは試行 k − 感度の数で、試行のずれは種と番号だけで決まるので、頭に試行の数を入れなければ試行を足して続きから回せる。
/// o.threads は使う（None なら外の指定）、o.stage は使わない
pub fn run_to(spec: &McSpec, o: &runs::RunOpts) -> Result<McResult> {
    spec.check()?;
    if spec.inverse.is_some() {
        return run_inverse(spec, o);
    }
    if spec.method == McMethod::Surrogate
        && o.out.is_none()
        && spec.comp_mode != CompMode::Paraxial
        && spec.trials + usize::from(spec.sensitivity) > 0
    {
        return surrogate::run_surrogate(spec, o);
    }
    run_full(spec, o)
}

/// すべて全追跡で回す（[`McMethod::Full`]）
fn run_full(spec: &McSpec, o: &runs::RunOpts) -> Result<McResult> {
    let draws = spec.draws()?;
    let nominal = match spec.comp_mode {
        CompMode::Optimize => eval_problem(&spec.problem, &spec.comp, true)?,
        _ => eval_fixed(&spec.problem)?,
    };
    let nt = spec.tols.len();
    // 感度を求める公差（向きの補助は除く）
    let sens_tols: Vec<usize> = (0..nt).filter(|&i| !spec.tols[i].is_aux()).collect();
    let ns = if spec.sensitivity {
        2 * sens_tols.len()
    } else {
        0
    };
    let total = ns + spec.trials;
    // タスク k: k < ns は感度（公差 sens_tols[k/2] の lo・hi）、ほかは試行 k − ns
    let deltas_of = |k: usize| -> Vec<f64> {
        if k < ns {
            let (i, hi) = (sens_tols[k / 2], k % 2 == 1);
            let mut d = vec![0.0; nt];
            d[i] = if hi { spec.tols[i].hi } else { spec.tols[i].lo };
            d
        } else {
            draws.draw(k - ns)
        }
    };
    // 止めた後の評価は None のまま（結果に出さない。追跡できなかった評価とは別）。評価の途中で止めたもの
    // （補償が途中）も出さない
    let out: Vec<Slot> = (0..total).map(|_| Mutex::new(None)).collect();
    let ro = runs::RunOpts {
        threads: o.threads,
        out: o.out,
        header: o.header.clone(),
        resume: o.resume,
        stage: "",
        keep_going: false,
    };
    runs::run(total, spec.seed, &ro, |k, _| {
        let deltas = deltas_of(k);
        let r = evaluate(spec, &deltas);
        if par::cancelled() {
            // 空の結果はファイルに書かない（続きから回すときに評価し直す）
            return Ok(String::new());
        }
        let r = match r {
            Ok(e) if e.merit.is_finite() => Ok(e),
            Ok(_) => Err("the merit function is not finite".into()),
            Err(e) => Err(e.to_string()),
        };
        let line = match (o.out, &r) {
            (None, _) => "0".to_string(),
            (Some(_), r) => serde_json::to_string(&Row {
                deltas: deltas.clone(),
                eval: r.as_ref().ok().cloned(),
                error: r.as_ref().err().cloned(),
            })
            .map_err(|e| lensbench_core::Error::Invalid(e.to_string()))?,
        };
        *out[k].lock_ok() = Some((deltas, r));
        Ok(line)
    })?;
    let mut out: Vec<Option<(Vec<f64>, Outcome)>> = out
        .into_iter()
        .map(|m| m.into_inner().unwrap_or_else(|e| e.into_inner()))
        .collect();
    if let Some(path) = o.out {
        // 続きから回して飛ばした評価はファイルから
        let (_, rows) = runs::read_results(path)?;
        for (k, _, txt) in rows {
            if k < total && out[k].is_none() {
                let r: Row = serde_json::from_str(&txt)
                    .map_err(|e| format!("{}: evaluation {k}: {e}", path.display()))?;
                let res = match (r.eval, r.error) {
                    (Some(e), _) => Ok(e),
                    (None, e) => Err(e.unwrap_or_default()),
                };
                out[k] = Some((r.deltas, res));
            }
        }
    }
    let trials_out = out.split_off(ns);
    // 止めて lo・hi のどちらかを評価しなかった公差は感度に出さない
    let sensitivity: Vec<Sens> = (0..ns / 2)
        .filter_map(|i| match (&out[2 * i], &out[2 * i + 1]) {
            (Some(lo), Some(hi)) => Some(Sens {
                tol: sens_tols[i],
                lo: lo.1.as_ref().ok().cloned(),
                hi: hi.1.as_ref().ok().cloned(),
            }),
            _ => None,
        })
        .collect();
    let trials = trials_out
        .into_iter()
        .flatten()
        .map(|(deltas, r)| {
            let (eval, error) = match r {
                Ok(e) => (Some(e), None),
                Err(e) => (None, Some(e)),
            };
            Trial {
                deltas,
                eval,
                error,
            }
        })
        .collect();
    Ok(McResult {
        nominal,
        trials,
        sensitivity,
        cancelled: par::cancelled(),
        inverse: None,
        surrogate: None,
    })
}

/// 玉ごとの公差の組（各値は ±、0 なら作らない）
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LensTol {
    /// 曲率半径の比（面ごとに独立、0.002 = ±0.2%）
    pub radius_rel: f64,
    /// 焦点距離の比（玉の曲率半径をすべて同じ比で変える。カタログの公差）
    pub focal_rel: f64,
    /// 中心厚 [mm]（玉の中のガラスの厚さごと）
    pub thickness: f64,
    /// 面の傾き（くさび、玉の後ろの面の x・y の傾き）[deg]
    pub wedge: f64,
    /// 屈折率のずれ（ガラスごと）
    pub dn: f64,
    /// 分散の相対変化（アッベ数の比に当たる、ガラスごと）
    pub disp: f64,
    /// 玉の偏心 x・y [mm]
    pub decenter: f64,
    /// 玉の傾き x・y [deg]
    pub tilt: f64,
    /// 玉の後の空気の間隔 [mm]（次に玉がある場合）
    pub space: f64,
    /// くさびを玉の前の面に入れる（false は後ろの面）。前・後ろは玉のもとの向きで、裏返して置いた玉（[`lensbench_core::units::Unit::flipped`]）
    /// では系の中で光の通る順の逆（往復する玉は往きの範囲の順）
    pub wedge_first: bool,
}

impl LensTol {
    /// 既定の組: commercial（一般）・precision（精密）・high（高精度）。一般的な加工・組立の目安の値
    /// （中心厚 ±0.15/0.05/0.025 mm、曲率半径 ±0.2/0.1/0.05%、くさび・傾き 3′/1′/0.5′、
    /// 屈折率 ±0.001/0.0005/0.0002、アッベ数 ±1/0.8/0.5%、偏心 ±0.1/0.05/0.02 mm、間隔 ±0.1/0.05/0.02 mm）
    pub fn preset(name: &str) -> Result<LensTol> {
        let am = 1.0 / 60.0; // 1 分 [deg]
        Ok(match name.trim().to_ascii_lowercase().as_str() {
            "commercial" | "一般" => LensTol {
                radius_rel: 0.002,
                focal_rel: 0.0,
                thickness: 0.15,
                wedge: 3.0 * am,
                dn: 0.001,
                disp: 0.01,
                decenter: 0.1,
                tilt: 3.0 * am,
                space: 0.1,
                wedge_first: false,
            },
            "precision" | "精密" => LensTol {
                radius_rel: 0.001,
                focal_rel: 0.0,
                thickness: 0.05,
                wedge: 1.0 * am,
                dn: 0.0005,
                disp: 0.008,
                decenter: 0.05,
                tilt: 1.0 * am,
                space: 0.05,
                wedge_first: false,
            },
            "high" | "高精度" => LensTol {
                radius_rel: 0.0005,
                focal_rel: 0.0,
                thickness: 0.025,
                wedge: 0.5 * am,
                dn: 0.0002,
                disp: 0.005,
                decenter: 0.02,
                tilt: 0.5 * am,
                space: 0.02,
                wedge_first: false,
            },
            "none" => LensTol::default(),
            n => invalid!("tolerance set {n} (commercial, precision, high, none)"),
        })
    }
}

/// 群・ブロック（玉でない玉・群）の公差（±、0 なら作らない）。設定の JSON の `groups` の値もこの型で読む（書かない項目は 0）
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct GroupTol {
    /// 偏心 [mm]
    pub decenter: f64,
    /// 傾き [deg]
    pub tilt: f64,
    /// 光軸方向のずれ [mm]
    pub shift: f64,
}

/// 簡易設定で公差の並びを作る。
///
/// - 玉（[`System::lens_units`] で作った lens1 …）ごとに lens(名前) の組。名前は、同じ範囲のブロック・群の玉・群が
///   あればその名前（ブロックの id）、なければ lens1 …。None の玉は公差を作らない
/// - 群・ブロックは group(名前) の組（None なら作らない）。玉 1 つのブロックでは、玉の組とは別に足す（組立の公差）
///
/// 分布はすべて dist。ピックアップで決まるパラメータ・変えられないパラメータは除く
pub fn simple(
    s: &System,
    lens: &dyn Fn(&str) -> Option<LensTol>,
    group: &dyn Fn(&str) -> Option<GroupTol>,
    dist: Dist,
) -> Vec<Tol> {
    let ok = |p: Param| s.check_param(p).is_ok() && s.pickup_of(p).is_none();
    let mut out: Vec<Tol> = Vec::new();
    // params は (パラメータ, ずれに掛ける数)
    let mut push = |label: String, params: Vec<(Param, f64)>, pm: f64, relative: bool| {
        let params: Vec<(Param, f64)> = params.into_iter().filter(|&(p, _)| ok(p)).collect();
        if pm > 0.0 && !params.is_empty() {
            let scale: Vec<f64> = if params.iter().all(|x| x.1 == 1.0) {
                Vec::new()
            } else {
                params.iter().map(|x| x.1).collect()
            };
            out.push(Tol {
                label,
                params: params.into_iter().map(|x| x.0).collect(),
                lo: -pm,
                hi: pm,
                relative,
                dist,
                scale,
                glass: None,
            });
        }
    };
    let one = |p: Param| vec![(p, 1.0)];
    let auto: Vec<usize> = (0..s.units.len()).filter(|&u| s.units[u].auto).collect();
    let starts: Vec<usize> = auto.iter().map(|&u| s.units[u].spans[0][0]).collect();
    let links = lens_links(s);
    for (k, &u) in auto.iter().enumerate() {
        let unit = &s.units[u];
        // 往復する玉の 2 つ目からの範囲は、最初の範囲の玉にまとめる
        if links.iter().any(|l| l.others.iter().any(|o| o.auto == u)) {
            continue;
        }
        let link = links.iter().find(|l| l.first == u);
        // 同じ範囲のブロックの名前（往復する玉は範囲を全部持つブロック）
        let (name, mu) = match link {
            Some(l) => (s.units[l.unit].name.clone(), l.unit),
            None => s
                .units
                .iter()
                .position(|v| !v.auto && v.spans == unit.spans)
                .map_or((unit.name.clone(), u), |i| (s.units[i].name.clone(), i)),
        };
        let Some(t) = lens(&name) else { continue };
        let [a, b] = unit.spans[0];
        let others: Vec<LinkSpan> = link.map(|l| l.others.clone()).unwrap_or_default();
        // 面 j（最初の範囲）と、往復のほかの範囲の同じ面
        let surf = |j: usize, kind: Kind| -> Vec<(Param, f64)> {
            let mut v = vec![(Param::new(j, kind), 1.0)];
            for o in &others {
                v.push((Param::new(o.surf(a, j), kind), 1.0));
            }
            v
        };
        // 面 j の後の媒質（厚さ・屈折率）と、ほかの範囲の同じ媒質。厚さは逆向きの範囲では符号が逆
        let medium = |j: usize, kind: Kind, thick: bool| -> Vec<(Param, f64)> {
            let mut v = vec![(Param::new(j, kind), 1.0)];
            for o in &others {
                let f = if thick && o.reversed { -1.0 } else { 1.0 };
                v.push((Param::new(o.medium(a, j), kind), f));
            }
            v
        };
        let curved: Vec<usize> = (a..=b)
            .filter(|&j| {
                let d = &s.surfaces[j];
                d.c != 0.0 && ok(Param::new(j, Kind::Radius))
            })
            .collect();
        for &j in &curved {
            push(
                format!("{name} R{}", j - a + 1),
                surf(j, Kind::Radius),
                t.radius_rel,
                true,
            );
        }
        push(
            format!("{name} focal length"),
            curved.iter().flat_map(|&j| surf(j, Kind::Radius)).collect(),
            t.focal_rel,
            true,
        );
        let media: Vec<usize> = s
            .unit_media(u)
            .into_iter()
            .filter(|&j| (a..=b).contains(&j))
            .collect();
        for &j in &media {
            if j < b {
                push(
                    format!("{name} thickness {}", j - a + 1),
                    medium(j, Kind::Thick, true),
                    t.thickness,
                    false,
                );
            }
        }
        for &j in &media {
            push(
                format!("{name} index {}", j - a + 1),
                medium(j, Kind::Dn, false),
                t.dn,
                false,
            );
            push(
                format!("{name} dispersion {}", j - a + 1),
                medium(j, Kind::Disp, false),
                t.disp,
                false,
            );
        }
        // くさびは最後（wedge_first なら最初）の面の傾き。往復の同じ面に同じ符号（往復の範囲を持つ玉の剛体の傾きと同じ向き）
        let flipped = s.units[u].flipped || s.units[mu].flipped;
        let wf = if t.wedge_first != flipped { a } else { b };
        push(
            format!("{name} wedge x"),
            surf(wf, Kind::Tx),
            t.wedge,
            false,
        );
        push(
            format!("{name} wedge y"),
            surf(wf, Kind::Ty),
            t.wedge,
            false,
        );
        push(
            format!("{name} decenter x"),
            one(Param::unit(mu, UnitKind::Dx)),
            t.decenter,
            false,
        );
        push(
            format!("{name} decenter y"),
            one(Param::unit(mu, UnitKind::Dy)),
            t.decenter,
            false,
        );
        push(
            format!("{name} tilt x"),
            one(Param::unit(mu, UnitKind::Tx)),
            t.tilt,
            false,
        );
        push(
            format!("{name} tilt y"),
            one(Param::unit(mu, UnitKind::Ty)),
            t.tilt,
            false,
        );
        if k + 1 < starts.len() && b < starts[k + 1] {
            // 玉の後の間隔。逆向きの範囲では範囲の前の間隔（符号が逆）
            let mut v = vec![(Param::new(b, Kind::Thick), 1.0)];
            for o in &others {
                if let Some((j, f)) = o.space() {
                    v.push((Param::new(j, Kind::Thick), f));
                }
            }
            push(format!("{name} space after"), v, t.space, false);
        }
    }
    for u in 0..s.units.len() {
        let unit = &s.units[u];
        if unit.auto {
            continue;
        }
        let Some(g) = group(&unit.name) else { continue };
        // 玉 1 つのブロック（往復する玉も）は玉の公差の偏心・傾きと別に足す（組立の公差）。名前は「group」を付けて分ける
        let is_lens = s.units.iter().any(|v| v.auto && v.spans == unit.spans)
            || links.iter().any(|l| l.unit == u);
        let name = &unit.name;
        let lab = |g: String, b: String| if is_lens { g } else { b };
        push(
            lab(
                format!("{name} group decenter x"),
                format!("{name} decenter x"),
            ),
            one(Param::unit(u, UnitKind::Dx)),
            g.decenter,
            false,
        );
        push(
            lab(
                format!("{name} group decenter y"),
                format!("{name} decenter y"),
            ),
            one(Param::unit(u, UnitKind::Dy)),
            g.decenter,
            false,
        );
        push(
            lab(format!("{name} group tilt x"), format!("{name} tilt x")),
            one(Param::unit(u, UnitKind::Tx)),
            g.tilt,
            false,
        );
        push(
            lab(format!("{name} group tilt y"), format!("{name} tilt y")),
            one(Param::unit(u, UnitKind::Ty)),
            g.tilt,
            false,
        );
        push(
            lab(format!("{name} group shift"), format!("{name} shift")),
            one(Param::unit(u, UnitKind::Shift)),
            g.shift,
            false,
        );
    }
    out
}

/// 往復する玉の 2 つ目からの範囲（自動の玉の番号と、最初の範囲に対する向き）
#[derive(Debug, Clone, Copy, PartialEq)]
struct LinkSpan {
    /// 自動の玉（lens1 …）の番号
    auto: usize,
    /// 範囲 [始め, 終わり]
    span: [usize; 2],
    /// 最初の範囲と逆向きにたどる（鏡で折り返した戻り）
    reversed: bool,
    /// 範囲の前の面（逆向きの範囲の前の間隔の面）
    before: Option<usize>,
}

impl LinkSpan {
    /// 最初の範囲が a から始まるときの、最初の範囲の面 j と同じ面
    fn surf(&self, a: usize, j: usize) -> usize {
        let k = j - a;
        if self.reversed {
            self.span[1] - k
        } else {
            self.span[0] + k
        }
    }
    /// 最初の範囲の面 j の後の媒質と同じ媒質の面（その面の後の媒質）
    fn medium(&self, a: usize, j: usize) -> usize {
        let k = j - a;
        if self.reversed {
            self.span[1] - k - 1
        } else {
            self.span[0] + k
        }
    }
    /// 最初の範囲の後の間隔と同じ間隔の面と、ずれに掛ける数
    fn space(&self) -> Option<(usize, f64)> {
        if self.reversed {
            self.before.map(|j| (j, -1.0))
        } else {
            Some((self.span[1], 1.0))
        }
    }
}

/// 鏡で折り返して同じ玉を往復する（範囲が 2 つ以上あり、どの範囲も自動の玉の範囲と同じ）ブロックの玉
#[derive(Debug, Clone)]
struct LensLink {
    /// 往復の範囲を持つ玉（ブロック）の番号
    unit: usize,
    /// 最初の範囲の自動の玉の番号
    first: usize,
    others: Vec<LinkSpan>,
}

fn lens_links(s: &System) -> Vec<LensLink> {
    // 置き方（偏心・傾き）つきのブロックの範囲は前後の座標ブレークを含むので、玉の面だけの範囲にする
    let trim = |sp: &[usize; 2]| {
        let cb = |j: usize| s.surfaces[j].typ() == lensbench_core::surface::SurfType::CoordBrk;
        let [mut a, mut b] = *sp;
        while a < b && cb(a) {
            a += 1;
        }
        while b > a && cb(b) {
            b -= 1;
        }
        [a, b]
    };
    let auto_of = |sp: &[usize; 2]| {
        s.units
            .iter()
            .position(|v| v.auto && v.spans.len() == 1 && v.spans[0] == *sp)
    };
    let mut out = Vec::new();
    for (i, u) in s.units.iter().enumerate() {
        if u.auto || u.spans.len() < 2 {
            continue;
        }
        let spans: Vec<[usize; 2]> = u.spans.iter().map(trim).collect();
        let Some(autos) = spans.iter().map(auto_of).collect::<Option<Vec<usize>>>() else {
            continue;
        };
        let [a, b] = spans[0];
        let n = b - a;
        let dir = |sp: &[usize; 2]| s.surfaces[sp[0]].t.signum();
        let mut others = Vec::new();
        let mut fine = true;
        for (k, sp) in spans.iter().enumerate().skip(1) {
            if sp[1] - sp[0] != n {
                fine = false;
                break;
            }
            others.push(LinkSpan {
                auto: autos[k],
                span: *sp,
                reversed: dir(sp) != dir(&spans[0]),
                before: sp[0].checked_sub(1),
            });
        }
        if fine {
            out.push(LensLink {
                unit: i,
                first: autos[0],
                others,
            });
        }
    }
    out
}
