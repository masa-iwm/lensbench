//! どの面を非球面にするかの探索（OpticStudio の Find Best Asphere に当たる）: 面ごとに偶数次非球面にして、円錐係数と
//! 偶数次の係数（r⁴・r⁶ …）を段ごとに変数に足して最適化し、評価関数の下がり方で並べる。
//!
//! - 候補の面（[`AsphereOpts::surfaces`]、空なら自動）: 面 1 から像面の手前の、標準面か偶数次非球面で、屈折するか反射する面
//!   （前後の媒質の主波長の屈折率が違うか鏡）。座標ブレーク・無視する面は除く
//! - 段（level）: [`AsphereOpts::conic`] なら段 0 は円錐係数だけ、段 L は円錐係数と r⁴ から r^(2L+2) までの L 個の係数。
//!   conic でなければ段 1 から（係数だけ）。最大は [`AsphereOpts::terms`]（1〜7）
//! - (面, 段) ごとに、今の変数（問題の変数）に足した変数で、今の値から局所の最適化をする（並列）。元の問題の変数の値は
//!   [`AsphereOpts::local`] の最適化の後の値（呼ぶ側が先に最適化した値）から始める
//! - 既に変数の係数（円錐係数など）はその面の段で足さない
//! - [`Problem::stopped_as_vignetted`] でも、球面のままの系で止まる光線が無ければ、(面, 段) の最適化は止まった光線を誤りとして
//!   回す（大きな円錐係数で面に届かない光線を作り、けられたとみなして評価関数を下げる解を選ばないため）
//!
//! 結果は (面, 段) ごとの評価関数（良い順、同じ値なら面・段の順）と、面ごとの最良。並列の数によらず同じ結果。

use crate::{dls_inner, DlsOpts, Problem, Var};
use lensbench_core::error::Result;
use lensbench_core::invalid;
use lensbench_core::par;
use lensbench_core::param::Kind;
use lensbench_core::surface::SurfType;
use lensbench_core::System;

/// 探索の設定
#[derive(Debug, Clone)]
pub struct AsphereOpts {
    /// 候補の面（空なら自動）
    pub surfaces: Vec<usize>,
    /// 偶数次の係数の数の最大（1〜7。r⁴ から r^(2 terms + 2) まで）
    pub terms: usize,
    /// 円錐係数も変数にする（段 0 は円錐係数だけ）
    pub conic: bool,
    /// (面, 段) ごとの局所の最適化
    pub local: DlsOpts,
}

impl Default for AsphereOpts {
    fn default() -> Self {
        AsphereOpts {
            surfaces: Vec::new(),
            terms: 2,
            conic: true,
            local: DlsOpts::default(),
        }
    }
}

/// (面, 段) の結果
#[derive(Debug, Clone)]
pub struct AsphereTry {
    pub surface: usize,
    /// 段（0 は円錐係数だけ、L は L 個の偶数次の係数まで）
    pub level: usize,
    /// 局所の最適化の後の評価関数（追跡できなければ NaN で note に理由）
    pub merit: f64,
    /// 足した変数の名前（"5.k"・"5.a4" …）と最適化の後の値
    pub added: Vec<(String, f64)>,
    /// 元の問題の変数の最適化の後の値
    pub x: Vec<f64>,
    pub note: Option<String>,
}

/// 探索の結果
#[derive(Debug, Clone)]
pub struct AsphereResult {
    /// 球面のままの評価関数（与えた値）
    pub base_merit: f64,
    /// 候補の面
    pub surfaces: Vec<usize>,
    /// (面, 段) ごとの結果（評価関数の良い順。追跡できなかったものは後ろ）
    pub tries: Vec<AsphereTry>,
}

impl AsphereResult {
    /// 面ごとの最良（評価関数の良い順）
    pub fn best_per_surface(&self) -> Vec<&AsphereTry> {
        let mut out: Vec<&AsphereTry> = Vec::new();
        for t in &self.tries {
            if t.merit.is_finite() && !out.iter().any(|u| u.surface == t.surface) {
                out.push(t);
            }
        }
        out
    }
}

/// 自動の候補の面: 標準面か偶数次非球面で、屈折するか反射する面
pub fn auto_surfaces(s: &System) -> Vec<usize> {
    let w = s.primary;
    (1..s.image())
        .filter(|&j| {
            let d = &s.surfaces[j];
            matches!(d.typ(), SurfType::Standard | SurfType::EvenAsph)
                && !d.ignore
                && !d.is_coord_break()
                && (d.is_mirror() || (s.n(j)[w] - s.index_before(j, w)).abs() > 1e-9)
        })
        .collect()
}

/// 段 level で足す係数の種類
fn kinds(o: &AsphereOpts, level: usize) -> Vec<Kind> {
    let mut v = Vec::new();
    if o.conic {
        v.push(Kind::Conic);
    }
    v.extend((1..=level).map(|i| Kind::Asph(i as u8)));
    v
}

/// 探索。p は問題、x はその変数の値（先に最適化した値）。説明はモジュールの頭
pub fn best_asphere(p: &Problem, x: &[f64], o: &AsphereOpts) -> Result<AsphereResult> {
    p.check()?;
    o.local.check()?;
    if !(1..=7).contains(&o.terms) {
        invalid!("asphere terms must be 1 to 7 ({})", o.terms);
    }
    let s0 = &p.configs[0];
    let surfaces = if o.surfaces.is_empty() {
        auto_surfaces(s0)
    } else {
        for &j in &o.surfaces {
            if j == 0 || j >= s0.image() {
                invalid!("asphere surface {j} (1 to {})", s0.image() - 1);
            }
            if !matches!(
                s0.surfaces[j].typ(),
                SurfType::Standard | SurfType::EvenAsph
            ) {
                invalid!("asphere surface {j} is not a standard or even asphere surface");
            }
        }
        o.surfaces.clone()
    };
    if surfaces.is_empty() {
        invalid!("no surface to make aspheric");
    }
    let base_merit = p.merit(x)?;
    // 球面のままで止まる光線が無ければ、非球面にした試しでも止まる光線を許さない。
    // 球面の系の評価関数が止まる光線以外の理由で誤りのときも strict でなくなるが、害は無い（その誤りで試しも誤りになり、捨てられる）
    let strict = !p.stopped_as_vignetted || {
        let mut ps = p.with_configs(p.configs.clone());
        ps.stopped_as_vignetted = false;
        ps.merit(x).is_ok()
    };
    let first = if o.conic { 0 } else { 1 };
    let jobs: Vec<(usize, usize)> = surfaces
        .iter()
        .flat_map(|&j| (first..=o.terms).map(move |l| (j, l)))
        .collect();
    let systems = p.systems(x)?;
    let n0 = p.vars.len();
    let mut tries: Vec<AsphereTry> = par::map(&jobs, |&(j, level)| {
        let run = || -> Result<AsphereTry> {
            par::check_cancel()?;
            let mut cs = Vec::with_capacity(systems.len());
            for s in &systems {
                let mut s = s.clone();
                if s.surfaces[j].typ() != SurfType::EvenAsph {
                    s.set_surface_type(j, SurfType::EvenAsph)?;
                }
                cs.push(s);
            }
            let mut q = p.with_configs(cs);
            if strict {
                q.stopped_as_vignetted = false;
            }
            let mut names = Vec::new();
            for k in kinds(o, level) {
                let name = format!("{j}.{}", k.name());
                let param = q.configs[0].param(&name)?;
                if q.vars.iter().any(|v| v.param == param) {
                    continue;
                }
                q.vars.push(Var::new(param));
                names.push(name);
            }
            let d = dls_inner(&q, &o.local)?;
            Ok(AsphereTry {
                surface: j,
                level,
                merit: d.merit,
                added: names.into_iter().zip(d.x[n0..].iter().copied()).collect(),
                x: d.x[..n0].to_vec(),
                note: None,
            })
        };
        run().unwrap_or_else(|e| AsphereTry {
            surface: j,
            level,
            merit: f64::NAN,
            added: Vec::new(),
            x: Vec::new(),
            note: Some(String::from(e)),
        })
    });
    if par::cancelled() {
        return Err(lensbench_core::Error::Cancelled);
    }
    let key = |t: &AsphereTry| {
        if t.merit.is_finite() {
            t.merit
        } else {
            f64::INFINITY
        }
    };
    tries.sort_by(|a, b| {
        key(a)
            .total_cmp(&key(b))
            .then(a.surface.cmp(&b.surface))
            .then(a.level.cmp(&b.level))
    });
    Ok(AsphereResult {
        base_merit,
        surfaces,
        tries,
    })
}
