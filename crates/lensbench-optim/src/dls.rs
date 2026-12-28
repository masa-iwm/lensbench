//! 減衰最小二乗の本体（項・変数・問題・ヤコビアン・反復）。説明はクレートの頭（lib.rs）
use crate::pupil::apodized_gauss;
use lensbench_analysis::analysis::{mtf_only, ref_opl, to_ref, zernike, MtfMethod, ZernKind};
use lensbench_analysis::fiber::{fiber_coupling, FiberOpts};
use lensbench_analysis::sweep::RmsRef;
use lensbench_core::error::{Error, Result};
use lensbench_core::landing::Sel;
use lensbench_core::math::*;
use lensbench_core::par;
use lensbench_core::param::{Kind, Param};
use lensbench_core::pupil::{exit_pupil_near, RefSurface};
use lensbench_core::surface::SurfType;
use lensbench_core::system::{Cols, FieldSel, System};
use lensbench_core::units::UnitKind;
use lensbench_core::{invalid, Waves};
use std::sync::Arc;

/// 最適化の変数
#[derive(Debug, Clone, PartialEq)]
pub struct Var {
    pub param: Param,
    /// 変数の値から名前の指す物（要素の面・空気）だけの値を読む (符号, 引く分): 光の進む向きで書いた値にし、同じ面の厚さに
    /// 入っているほかの間隔を除く
    pub own: (f64, f64),
    /// 効く構成の番号（None ならすべて）
    pub configs: Option<Vec<usize>>,
    /// 範囲（既定は ±∞）
    pub lo: f64,
    pub hi: f64,
    /// 一緒に動かすほかの所。光束ごとの系で同じブロックの面が別の番号になるとき・往復で 2 面になるとき・構成で光の向きか
    /// 間隔の中身が違うとき。つないだ列の微分は差分
    pub links: Vec<Link>,
}

/// 変数につないだ、ほかの所（[`Var::links`]）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Link {
    /// 構成の番号
    pub config: usize,
    pub param: Param,
    /// 変数の値に掛ける倍率（鏡の後で符号が逆になる所は −1）
    pub scale: f64,
    /// 変数の動いた分だけを今の値に足すか（要素を外して 1 つに合わさった間隔。ほかの変数と同じ所を分けて動かせる）。
    /// false なら変数の値 × scale を当てる
    pub part: bool,
}

impl Var {
    pub fn new(param: Param) -> Var {
        Var {
            param,
            own: (1.0, 0.0),
            configs: None,
            lo: f64::NEG_INFINITY,
            hi: f64::INFINITY,
            links: Vec::new(),
        }
    }
    /// 構成 c のパラメータ p にも同じ値を当てる（[`Var::links`]）
    pub fn linked(self, c: usize, p: Param) -> Var {
        self.link(Link {
            config: c,
            param: p,
            scale: 1.0,
            part: false,
        })
    }
    /// ほかの所を l の決まりでつなぐ（[`Var::links`]）
    pub fn link(mut self, l: Link) -> Var {
        self.links.push(l);
        self
    }
    /// 名前の指す物だけの値を、変数の値 x から sign·x − rest で読む（[`Var::own`]）
    pub fn owns(mut self, sign: f64, rest: f64) -> Var {
        self.own = (sign, rest);
        self
    }
    /// 変数の値 x の、名前の指す物だけの値（[`Var::own`]）
    pub fn own_value(&self, x: f64) -> f64 {
        self.own.0 * x - self.own.1
    }
    pub fn bounds(mut self, lo: f64, hi: f64) -> Var {
        self.lo = lo;
        self.hi = hi;
        self
    }
    pub fn in_configs(mut self, c: Vec<usize>) -> Var {
        self.configs = Some(c);
        self
    }
    fn applies(&self, c: usize) -> bool {
        self.configs.as_ref().is_none_or(|v| v.contains(&c))
    }
    /// 構成が n 個のとき、初期値（[`Problem::x0`]）を読む (構成, パラメータ, 掛ける倍率)
    pub fn source(&self, n: usize) -> (usize, Param, f64) {
        match (0..n).find(|&c| self.applies(c)) {
            Some(c) => (c, self.param, 1.0),
            None => match self.links.first() {
                Some(l) => (l.config, l.param, l.scale),
                None => (0, self.param, 1.0),
            },
        }
    }
    /// 構成 c のつないだ所
    fn links_in(&self, c: usize) -> impl Iterator<Item = &Link> {
        self.links.iter().filter(move |l| l.config == c)
    }
    /// 構成 c で動かすパラメータ（param と links）と、今の値に足すだけの所か（[`Link::part`]）
    pub fn params_in(&self, c: usize) -> Vec<(Param, bool)> {
        let own = self.applies(c).then_some((self.param, false));
        own.into_iter()
            .chain(self.links_in(c).map(|l| (l.param, l.part)))
            .collect()
    }
    /// 変数の値 x で構成 c に当てる (パラメータ, 値)。今の値に足すだけの所（[`Link::part`]）は除く
    pub fn values_in(&self, c: usize, x: f64) -> Vec<(Param, f64)> {
        let own = self.applies(c).then_some((self.param, x));
        let links = self.links_in(c).filter(|l| !l.part);
        own.into_iter()
            .chain(links.map(|l| (l.param, l.scale * x)))
            .collect()
    }
    /// 構成 c に効くか
    pub fn acts(&self, c: usize) -> bool {
        self.applies(c) || self.links_in(c).next().is_some()
    }
    /// 構成 c で param 1 つだけに当てるか（解析的な微分を使える）
    fn plain_in(&self, c: usize) -> bool {
        self.applies(c) && self.links_in(c).next().is_none()
    }
}

#[path = "dls_terms.rs"]
mod terms;
pub use terms::*;

#[path = "dls_lm.rs"]
mod lm;
pub use lm::*;

#[path = "dls_jac.rs"]
mod jac;
use jac::{pupil_d, typical, JacCache, PupilCache};

#[path = "dls_spot.rs"]
mod spot;
use spot::{centroid_term, spot_term};

#[path = "dls_ray.rs"]
mod ray;

#[path = "dls_image.rs"]
mod image;

#[path = "dls_card.rs"]
mod card;
pub use card::CardQ;

#[path = "dls_disp.rs"]
mod disp;
pub use disp::DispQ;

#[path = "dls_seidel.rs"]
mod seidel;
pub use seidel::SeidelQ;

#[path = "dls_surf.rs"]
mod surf;
#[path = "dls_vol.rs"]
mod vol;
use surf::reads_semi;
pub use surf::SurfQ;

#[path = "dls_cross.rs"]
mod cross;
#[path = "dls_fd.rs"]
mod fd;
#[path = "dls_launch.rs"]
mod launch;
#[path = "dls_trace.rs"]
mod trace;
#[path = "dls_wfe.rs"]
mod wfe;
use launch::Dp;
use trace::{launch_of, trace_ok, trace_pupil_cols, trace_pupil_rec};
use wfe::{flat_image, ray_d, to_ref_d, wfe_term};

/// 種類ごとの変数の目安の大きさ（大域の探索の振り幅・同じ解の判定）
pub(crate) fn typical_of(k: Kind) -> f64 {
    typical(k)
}

/// 差分の +h・−h の系（前進差分では −h はなし。境界の外に出る・作れない側は None）
type FdSystems = (Option<System>, Option<System>);

/// ヤコビアンの求め方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JacMode {
    /// 解析的に求められる列は解析的に、ほかは中心差分。ただし項ごとに、解析的に求められる列が
    /// [`Problem::analytic_min`] 個より少なければ中心差分（解析的な微分は列の数によらない手間があり、
    /// 列が 1 つなら差分の方が速い）
    #[default]
    Auto,
    /// すべて中心差分
    FiniteDiff,
    /// すべて前進差分（中心差分の半分の追跡で済むが、誤差は刻みの 1 次）。射出瞳の揺れのため刻みを大きく取る
    /// 波面の項（回転対称でない系など）は中心差分のまま
    Forward,
}

impl JacMode {
    /// 名前（"auto"・"fd"・"forward"、大文字小文字は問わない）から
    pub fn parse(s: &str) -> Option<JacMode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(JacMode::Auto),
            "fd" => Some(JacMode::FiniteDiff),
            "forward" => Some(JacMode::Forward),
            _ => None,
        }
    }

    /// 名前
    pub fn name(self) -> &'static str {
        match self {
            JacMode::Auto => "auto",
            JacMode::FiniteDiff => "fd",
            JacMode::Forward => "forward",
        }
    }

    /// 選べる名前（エラーの表示用）
    pub const NAMES: &'static str = "auto・fd・forward";
}

/// 既定の評価関数の種類（[`Problem::add_default`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefaultMerit {
    Spot,
    Wavefront,
}

/// 最適化の問題
#[derive(Debug, Clone)]
pub struct Problem {
    /// 構成（マルチコンフィグ・ズームの各状態）。1 つなら単一の系
    pub configs: Vec<System>,
    pub vars: Vec<Var>,
    pub terms: Vec<Term>,
    pub jac: JacMode,
    /// 差分の刻みの相対値（刻み = rel × max(|値|, 種類ごとの目安)）
    pub fd_rel: f64,
    /// 回転対称でない系の波面の項の差分の刻みの相対値。射出瞳を実光線の外挿で求める（OpticStudio と同じ）ので
    /// 評価関数に 1e-8 程度の揺れがあり、小さい刻みでは差分が揺れに負ける
    pub fd_rel_noisy: f64,
    /// [`JacMode::Auto`] で解析的に求める列の最少の数（項ごと。これより少なければ中心差分）。
    /// 既定は 2（列が 1 つなら差分の方が速い）。面の多い系（200 面以上）では 3 より少なければ中心差分。0 なら常に解析的
    pub analytic_min: usize,
    /// 瞳の光線を並べる項（スポット・波面・重心）で、追跡が止まった光線（全反射・面に届かない）を、けられた光線と
    /// 同じく除く（既定 false: 項が評価できない誤り）。除いた数は [`Problem::ray_counts`]
    pub stopped_as_vignetted: bool,
    /// 評価関数 √(Σ重み × 残差² / Σ重み) の分母にする重みの和（None なら全部の項の和）。項の数が系によって違う罰金の項を足して、
    /// 系どうしの値を比べるときに、罰金の項を除いた和を入れる（満たした条件の項の数で値が変わらない）。最適化の道筋には効かない
    pub norm: Option<f64>,
}

/// Zernike の項を当てはめる項の数の下限（[`TermKind::Zernike`]）
const ZERN_MIN_TERMS: usize = 37;

/// 面がこの数以上の系では、[`JacMode::Auto`] で解析的に求める列が 3 個より少ない項も中心差分にする
/// （[`Problem::analytic_min`] が 0 のときを除く）。逆に運ぶ随伴の手間と置き場は面の数に比例し、249 面・列 2 つでは
/// 中心差分より 1 割（1 スレッド）〜2 割半（4 スレッド）遅い。列 3 つで並び、11 面・129 面の系では列 2 つでも並ぶか解析的が速い
const ANALYTIC_LARGE_SURFACES: usize = 200;

/// 項の残差（重みを掛ける前）と、解析的に求めた列のヤコビアン（行優先 [行][params]）
type TermOut = (Vec<f64>, Option<Vec<f64>>);

impl Problem {
    pub fn new(configs: Vec<System>) -> Problem {
        Problem {
            configs,
            vars: Vec::new(),
            terms: Vec::new(),
            jac: JacMode::Auto,
            fd_rel: 1e-6,
            fd_rel_noisy: 1e-3,
            analytic_min: 2,
            stopped_as_vignetted: false,
            norm: None,
        }
    }

    /// 構成だけ configs に替えた問題（今の構成は写さない）
    pub fn with_configs(&self, configs: Vec<System>) -> Problem {
        Problem {
            configs,
            vars: self.vars.clone(),
            terms: self.terms.clone(),
            jac: self.jac,
            fd_rel: self.fd_rel,
            fd_rel_noisy: self.fd_rel_noisy,
            analytic_min: self.analytic_min,
            stopped_as_vignetted: self.stopped_as_vignetted,
            norm: self.norm,
        }
    }

    /// 単一の系
    pub fn single(s: System) -> Problem {
        Problem::new(vec![s])
    }

    /// 文字列で変数を足す（[`System::param`] の書き方。最初の構成で解釈する）
    pub fn add_var(&mut self, spec: &str) -> Result<&mut Var> {
        let p = self.configs.first().map(|s| s.param(spec));
        let Some(p) = p else {
            invalid!("no configurations");
        };
        self.vars.push(Var::new(p?));
        Ok(self.vars.last_mut().expect("just pushed"))
    }

    /// 既定の評価関数: 構成ごと・定義済みの視野ごとに、重みのある全波長の RMS の項を足す（重みは視野の重み、
    /// 重み 0 の視野は除く）
    pub fn add_default(&mut self, kind: DefaultMerit, rings: usize, reference: RmsRef) {
        for (c, s) in self.configs.iter().enumerate() {
            for (i, f) in s.fields.iter().enumerate() {
                if !(f.w > 0.0) {
                    continue;
                }
                let field = FieldSel::Index(i);
                let k = match kind {
                    DefaultMerit::Spot => TermKind::Spot {
                        field,
                        wave: None,
                        rings,
                        reference,
                        quad: Quad::Lensbench,
                        axis: SpotAxis::Both,
                    },
                    DefaultMerit::Wavefront => TermKind::Wavefront {
                        field,
                        wave: None,
                        rings,
                        reference,
                        quad: Quad::Lensbench,
                    },
                };
                self.terms.push(Term {
                    side: Default::default(),
                    config: c,
                    weight: f.w,
                    kind: k,
                });
            }
        }
    }

    /// 問題の確かめ（構成・変数・項の番号と値）
    pub fn check(&self) -> Result<()> {
        if self.configs.is_empty() {
            invalid!("no configurations");
        }
        if self.terms.is_empty() {
            invalid!("no merit function terms");
        }
        // 項が使う構成が追跡できるか（複屈折材の板の Mode 1・3）。どの構成かを文に入れる
        for (c, s) in self.configs.iter().enumerate() {
            if self.terms.iter().any(|t| t.config == c) {
                s.check_traceable()
                    .map_err(|e| e.at(format!("configuration {}", c + 1)))?;
            }
        }
        // 文に出す変数・項の番号は 1 から（画面の表の行の番号と同じ）
        for (at, v) in self.vars.iter().enumerate() {
            let (q, before) = (at + 1, &self.vars[..at]);
            if v.param.kind.is_object() {
                invalid!("variable {q}: moving the object point is not system data");
            }
            if v.param.kind.is_system_value() || v.param.kind.is_table_only() {
                invalid!("variable {q}: {} is not a variable", v.param.name());
            }
            if !(v.lo <= v.hi) {
                invalid!("variable {q}: range [{}, {}]", v.lo, v.hi);
            }
            let mut any = false;
            for (c, s) in self.configs.iter().enumerate() {
                for (p, _) in v.params_in(c) {
                    if p.kind.is_object() || p.kind.is_system_value() || p.kind.is_table_only() {
                        invalid!("variable {q}: {} is not a variable", p.name());
                    }
                    s.check_param(p)?;
                    if p.kind.is_model_glass() {
                        s.get_param(p)?;
                        let j = p.index();
                        if s.pickups.iter().any(|q| q.dst == j && q.what == Kind::Dn) {
                            invalid!("variable {q}: the material of surface {j} is a pickup (use the source surface)");
                        }
                    }
                    any = true;
                }
            }
            if v.links.iter().any(|l| l.config >= self.configs.len()) {
                invalid!("variable {q}: a link to a configuration out of range");
            }
            if !any {
                invalid!("variable {q}: no configuration it acts on");
            }
            // どちらも今の値に動いた分を足すだけなら、同じ所を分けて動かせる
            let twice = (0..self.configs.len()).any(|c| {
                let own = v.params_in(c);
                (before.iter().flat_map(|u| u.params_in(c)))
                    .any(|(p, part)| own.iter().any(|x| x.0 == p && !(x.1 && part)))
            });
            if twice {
                invalid!("variable {q}: the same parameter twice in overlapping configurations");
            }
            // 群の移動は前後の間隔の厚さを今の値から動かすので、その厚さも変数だと片方の値が消える
            for (c, s) in self.configs.iter().enumerate() {
                for (a, _) in v.params_in(c) {
                    for (b, _) in before.iter().flat_map(|u| u.params_in(c)) {
                        let (Some(u), Some(j)) = (shifted(a).or(shifted(b)), gap(a).or(gap(b)))
                        else {
                            continue;
                        };
                        let unit = &s.units[u];
                        if unit.spans.iter().any(|r| r[0] == j + 1 || r[1] == j) {
                            invalid!(
                                "variable {q}: the shift of {} also moves the thickness of surface {j}; vary either the shift or the thicknesses on both sides",
                                unit.name
                            );
                        }
                    }
                }
            }
        }
        for (i, t) in (1..).zip(&self.terms) {
            cross::check(i, t, &self.configs)?;
        }
        Ok(())
    }

    /// 変数の初期値（効く最初の構成の値）
    pub fn x0(&self) -> Result<Vec<f64>> {
        self.vars.iter().map(|v| self.start(v)).collect()
    }

    /// 変数 v の初期値（効く最初の構成の値）
    fn start(&self, v: &Var) -> Result<f64> {
        let (c, p, scale) = v.source(self.configs.len());
        Ok(self.configs[c].get_param(p)? * scale)
    }

    /// 変数の値 x で構成 c の系に当てるパラメータの値
    pub fn values_in(&self, c: usize, x: &[f64]) -> Result<Vec<(Param, f64)>> {
        if x.len() != self.vars.len() {
            invalid!("{} values for {} variables", x.len(), self.vars.len());
        }
        let mut ch: Vec<(Param, f64)> = Vec::new();
        for (v, &xv) in self.vars.iter().zip(x) {
            ch.extend(v.values_in(c, xv));
        }
        for (v, &xv) in self.vars.iter().zip(x) {
            for l in v.links_in(c).filter(|l| l.part) {
                let d = l.scale * (xv - self.start(v)?);
                match ch.iter_mut().find(|x| x.0 == l.param) {
                    Some(x) => x.1 += d,
                    None => ch.push((l.param, self.configs[c].get_param(l.param)? + d)),
                }
            }
        }
        Ok(ch)
    }

    /// 変数の値 x での各構成の系
    pub fn systems(&self, x: &[f64]) -> Result<Vec<System>> {
        (0..self.configs.len()).map(|c| self.system(c, x)).collect()
    }

    /// 結果として返す系（自動の半直径を求め直す）
    fn final_systems(&self, x: &[f64]) -> Result<Vec<System>> {
        let mut v = self.systems(x)?;
        v.iter_mut().for_each(System::update_semi);
        Ok(v)
    }

    fn system(&self, c: usize, x: &[f64]) -> Result<System> {
        let ch: Vec<(Param, f64)> = self
            .values_in(c, x)?
            .into_iter()
            // 今の値と同じものは変えない（傾き偏心のない面に偏心 0 を与えると、回転対称でない系の扱いになり
            // 射出瞳の求め方が変わるため。初期値の系を元の系と同じにする）
            .filter(|&(p, xv)| self.configs[c].get_param(p).ok() != Some(xv))
            .collect();
        if ch.is_empty() {
            return Ok(self.configs[c].clone());
        }
        let mut s = self.configs[c].with_params_fast(&ch)?;
        // 半直径を読む項があれば、自動の半直径を評価のたびに求め直す（OpticStudio と同じ）
        if self.terms.iter().any(|t| reads_semi(&t.kind)) {
            s.update_semi();
        }
        Ok(s)
    }

    /// 項ごとの残差の行数（系の形と項で決まり、変数の値によらない）
    pub fn term_rows(&self) -> Vec<usize> {
        self.terms
            .iter()
            .map(|t| term_rows(&self.configs[t.config], &t.kind))
            .collect()
    }

    /// 残差の数
    pub fn n_residuals(&self) -> usize {
        self.term_rows().iter().sum()
    }

    /// 項 t の残差（重みを掛ける前）。構成をまたぐ項（[`TermKind::Spread`]）はすべての構成の系 sys で
    fn eval_plain(&self, sys: &[System], t: &Term) -> Result<Vec<f64>> {
        if let Some(r) = cross::value(sys, &t.kind, self.stopped_as_vignetted) {
            return r;
        }
        let keep = self.stopped_as_vignetted;
        Ok(eval_term(&sys[t.config], &t.kind, None, None, keep)?.0)
    }

    /// 残差（重みの平方根を掛けたもの、項の順に並べる）
    pub fn residuals(&self, x: &[f64]) -> Result<Vec<f64>> {
        let sys = self.systems(x)?;
        let parts = map_maybe_par(&self.terms, |t| {
            let mut r = self.eval_plain(&sys, t)?;
            t.clamp(&mut r, None);
            let a = t.weight.sqrt();
            r.iter_mut().for_each(|v| *v *= a);
            Ok(r)
        })?;
        Ok(parts.concat())
    }

    /// 重みを掛けず、不等式の項も切らない残差（項の順に並べる）。[`Self::values_from_raw`] で評価関数と項の値に
    pub fn raw_residuals(&self, x: &[f64]) -> Result<Vec<f64>> {
        let sys = self.systems(x)?;
        Ok(map_maybe_par(&self.terms, |t| self.eval_plain(&sys, t))?.concat())
    }

    /// 重みを掛けない残差（[`Self::raw_residuals`] の並び）から、評価関数の値と項ごとの値（[`Self::merit_and_terms`]
    /// と同じ）
    pub fn values_from_raw(&self, raw: &[f64]) -> Result<(f64, Vec<TermValue>)> {
        let rows = self.term_rows();
        if rows.iter().sum::<usize>() != raw.len() {
            invalid!(
                "{} residuals (the terms have {})",
                raw.len(),
                rows.iter().sum::<usize>()
            );
        }
        let mut r = Vec::with_capacity(raw.len());
        let mut vals = Vec::with_capacity(rows.len());
        let mut i0 = 0;
        for (t, &n) in self.terms.iter().zip(&rows) {
            let r0 = &raw[i0..i0 + n];
            i0 += n;
            vals.push(term_value(&t.kind, r0));
            let mut rr = r0.to_vec();
            t.clamp(&mut rr, None);
            let a = t.weight.sqrt();
            r.extend(rr.iter().map(|v| v * a));
        }
        Ok((self.merit_of(&r), vals))
    }

    /// 評価関数の値 √(Σ r² / Σ 重み)
    pub fn merit(&self, x: &[f64]) -> Result<f64> {
        let r = self.residuals(x)?;
        Ok(self.merit_of(&r))
    }

    /// 項ごとの値: 目標のある項は量そのもの（[`TermValue::Quantity`]）、ない項は残差の √Σr²（[`TermValue::Rms`]。
    /// スポット・波面の項では RMS そのもの）
    pub fn term_values(&self, x: &[f64]) -> Result<Vec<TermValue>> {
        let sys = self.systems(x)?;
        map_maybe_par(&self.terms, |t| {
            let r = self.eval_plain(&sys, t)?;
            Ok(term_value(&t.kind, &r))
        })
    }

    /// [`Self::merit`] と [`Self::term_values`]（系を 1 回作り、項を 1 回ずつ評価する。値はそれぞれと同じ）
    pub fn merit_and_terms(&self, x: &[f64]) -> Result<(f64, Vec<TermValue>)> {
        let sys = self.systems(x)?;
        let parts = map_maybe_par(&self.terms, |t| {
            let r0 = self.eval_plain(&sys, t)?;
            let v = term_value(&t.kind, &r0);
            let mut r = r0;
            t.clamp(&mut r, None);
            let a = t.weight.sqrt();
            r.iter_mut().for_each(|v| *v *= a);
            Ok((r, v))
        })?;
        let r: Vec<f64> = parts.iter().flat_map(|p| p.0.iter().copied()).collect();
        Ok((self.merit_of(&r), parts.into_iter().map(|p| p.1).collect()))
    }

    /// [`Self::term_values`] と、項ごとの評価関数への寄与 [%]（重みを掛けた残差の 2 乗の和の、全体に対する割合。
    /// OpticStudio の評価関数エディタの % Contrib と同じ。全体が 0 なら 0）
    pub fn term_values_contrib(&self, x: &[f64]) -> Result<(Vec<TermValue>, Vec<f64>)> {
        let sys = self.systems(x)?;
        let parts = map_maybe_par(&self.terms, |t| {
            let r0 = self.eval_plain(&sys, t)?;
            let v = term_value(&t.kind, &r0);
            let mut r = r0;
            t.clamp(&mut r, None);
            let ss: f64 = r.iter().map(|v| v * v).sum::<f64>() * t.weight;
            Ok((v, ss))
        })?;
        let total: f64 = parts.iter().map(|p| p.1).sum();
        let pct = |ss: f64| {
            if total > 0.0 && total.is_finite() {
                100.0 * ss / total
            } else {
                0.0
            }
        };
        Ok(parts.into_iter().map(|(v, ss)| (v, pct(ss))).unzip())
    }

    /// 残差とヤコビアン（行優先 [残差][変数]）
    pub fn jacobian(&self, x: &[f64]) -> Result<(Vec<f64>, Vec<f64>)> {
        self.check()?;
        let j = self.jacobian_checked(x, Vec::new())?;
        Ok((j.r, j.j))
    }

    /// [`Self::jacobian`] で、[`Self::check`] を済ませた問題（[`dls`] は入口で 1 回だけ確かめる）。0 でありうる
    /// 列（項ごと）も返す。buf は J の置き場の使い回し（前の J。大きさが同じなら 0 で埋め直す確保をしない）
    pub(crate) fn jacobian_checked(&self, x: &[f64], buf: Vec<f64>) -> Result<Jac> {
        self.jacobian_opt(x, buf, false)
    }

    /// 重みを掛けず、不等式の項も切らない残差（項ごとの [`Self::raw_residuals`]）とそのヤコビアン（行優先
    /// [残差][変数]）。公差の代理モデルの材料
    pub fn jacobian_raw(&self, x: &[f64]) -> Result<(Vec<f64>, Vec<f64>)> {
        self.check()?;
        let j = self.jacobian_opt(x, Vec::new(), true)?;
        Ok((j.r, j.j))
    }

    /// [`JacMode::Auto`] で解析的な微分を使う最小の列数（面の多い系では 3）
    fn analytic_min_cols(&self, s: &System) -> usize {
        if self.analytic_min > 0 && s.surfaces.len() >= ANALYTIC_LARGE_SURFACES {
            self.analytic_min.max(3)
        } else {
            self.analytic_min
        }
    }

    fn jacobian_opt(&self, x: &[f64], buf: Vec<f64>, raw: bool) -> Result<Jac> {
        let nv = self.vars.len();
        if x.len() != nv {
            invalid!("{} values for {nv} variables", x.len());
        }
        let sys = self.systems(x)?;
        let rows = self.term_rows();
        let steps: Vec<f64> = self
            .vars
            .iter()
            .zip(x)
            .map(|(v, &xv)| self.fd_rel * xv.abs().max(typical(v.param.kind)))
            .collect();
        let mut cache = JacCache::new(self.configs.len(), nv);
        let acts: Vec<Vec<usize>> = self
            .terms
            .iter()
            .map(|t| {
                let s = &sys[t.config];
                // 構成で無視している面だけを動かす変数は効かない（列は 0。追い直さない）
                (0..nv)
                    .filter(|&q| {
                        let v = &self.vars[q];
                        v.acts(t.config)
                            && !(traced_only(&t.kind)
                                && v.plain_in(t.config)
                                && jac::inert(s, v.param))
                    })
                    .collect()
            })
            .collect();
        let eligible: Vec<bool> = self
            .terms
            .iter()
            .enumerate()
            .map(|(ti, t)| {
                let s = &sys[t.config];
                self.jac == JacMode::Auto
                    && !matches!(
                        t.kind,
                        TermKind::Spread { .. } | TermKind::Diff { .. } | TermKind::User(_)
                    )
                    && acts[ti].len() >= self.analytic_min_cols(s)
                    && supports_analytic(s, &t.kind)
            })
            .collect();
        cache.prepare(&sys, &self.vars, x, &steps, &self.terms, &acts, &eligible);
        // 項ごと: 残差・0 でありうる列 cols（昇順）とその列だけの J（[残差][cols]）・差分が要る変数
        struct Part {
            r: Vec<f64>,
            cols: Vec<usize>,
            j: Vec<f64>,
            fd: Vec<usize>,
        }
        impl Part {
            fn set(&mut self, i: usize, q: usize, v: f64) {
                let c = self
                    .cols
                    .binary_search(&q)
                    .expect("a column the term can move");
                self.j[i * self.cols.len() + c] = v;
            }
        }
        let term_idx: Vec<usize> = (0..self.terms.len()).collect();
        let parts: Vec<Part> = map_maybe_par(&term_idx, |&ti| {
            let t = &self.terms[ti];
            let s = &sys[t.config];
            let act = acts[ti].clone();
            if let Some(r) = cross::value(&sys, &t.kind, self.stopped_as_vignetted) {
                let r = r?;
                let fd: Vec<usize> = (0..nv).filter(|&q| cross::moves(self, q)).collect();
                return Ok(Part {
                    j: vec![0.0; r.len() * fd.len()],
                    r,
                    cols: fd.clone(),
                    fd,
                });
            }
            if let TermKind::User(u) = &t.kind {
                let r = u.eval_checked(&[s])?.remove(0);
                let m = r.len();
                let mut j = vec![0.0; m * act.len()];
                let ps: Vec<Param> = act.iter().map(|&q| self.vars[q].param).collect();
                let plain = act.iter().all(|&q| self.vars[q].plain_in(t.config));
                let g = if self.jac == JacMode::Auto && !ps.is_empty() && plain {
                    u.0.grad(s, &ps)?
                } else {
                    None
                };
                let fd = match g {
                    Some(g) => {
                        if g.len() != m * ps.len() {
                            invalid!(
                                "user term {}: {} derivatives (expected {m}×{})",
                                u.0.name(),
                                g.len(),
                                ps.len()
                            );
                        }
                        j.copy_from_slice(&g);
                        // 有限でない微分は差分で求め直す
                        let na = act.len();
                        (0..na)
                            .filter(|&c| !finite_col(&j, na, c))
                            .map(|c| act[c])
                            .collect()
                    }
                    None => act.clone(),
                };
                return Ok(Part {
                    r,
                    cols: act,
                    j,
                    fd,
                });
            }
            // 光線の始め方（入射瞳・エイミング）を動かす変数は、始め方の動きを連鎖律で足す（launch::Dp）。
            // 足せない変数（物点を動かすものなど・ずらした系が作れないもの）は差分に
            let min_cols = self.analytic_min_cols(s);
            let mut analytic: Vec<(usize, Option<Shift>)> = if eligible[ti] {
                act.iter()
                    .copied()
                    .filter(|&q| self.vars[q].plain_in(t.config))
                    .filter_map(|q| {
                        let p = self.vars[q].param;
                        if !cache.launch_moves(t.config, s, &t.kind, q, p, x[q], steps[q]) {
                            return Some((q, None));
                        }
                        if !launch::chainable(p) {
                            return None;
                        }
                        let (a, b) = cache.pair(t.config, s, q, p, x[q], steps[q])?;
                        Some((q, Some((a, b, steps[q]))))
                    })
                    .collect()
            } else {
                Vec::new()
            };
            if analytic.len() < min_cols {
                analytic.clear();
            }
            let ps: Vec<Param> = analytic.iter().map(|&(q, _)| self.vars[q].param).collect();
            let dp = Dp {
                ps: &ps,
                shift: analytic.iter().map(|a| a.1).collect(),
            };
            let analytic: Vec<usize> = analytic.iter().map(|a| a.0).collect();
            let (r, ja, ok) = if ps.is_empty() {
                (
                    eval_term(s, &t.kind, None, None, self.stopped_as_vignetted)?.0,
                    None,
                    false,
                )
            } else {
                match eval_term(
                    s,
                    &t.kind,
                    Some(&dp),
                    Some(&cache.pupil[t.config]),
                    self.stopped_as_vignetted,
                ) {
                    Ok((r, j)) => (r, j, true),
                    // 解析的な微分に対応しない面など: すべて差分に
                    Err(_) => (
                        eval_term(s, &t.kind, None, None, self.stopped_as_vignetted)?.0,
                        None,
                        false,
                    ),
                }
            };
            let m = r.len();
            let na = act.len();
            let mut j = vec![0.0; m * na];
            let mut fd: Vec<usize> = act.clone();
            if ok {
                let ja = ja.expect("ok means the analytic Jacobian was computed");
                // 有限でない微分（面の形の定義の端など）は差分で求め直す: NaN の列は効かない変数とみなされて動かなくなる
                let bad: Vec<usize> = (0..ps.len())
                    .filter(|&k| !finite_col(&ja, ps.len(), k))
                    .map(|k| analytic[k])
                    .collect();
                for (k, &q) in analytic.iter().enumerate() {
                    let c = act
                        .binary_search(&q)
                        .expect("analytic variables are active");
                    for i in 0..m {
                        j[i * na + c] = ja[i * ps.len() + k];
                    }
                }
                fd.retain(|q| !analytic.contains(q) || bad.contains(q));
            }
            Ok(Part {
                r,
                cols: act,
                j,
                fd,
            })
        })?;
        // 差分の列: 変数ごとに ±h の系を作り、その変数を差分で求める項をまとめて評価
        let fd_vars: Vec<usize> = (0..nv)
            .filter(|q| parts.iter().any(|p| p.fd.contains(q)))
            .collect();
        let fds: Vec<&[usize]> = parts.iter().map(|p| p.fd.as_slice()).collect();
        let r0s: Vec<&[f64]> = parts.iter().map(|p| p.r.as_slice()).collect();
        let cols = fd::columns(self, x, &sys, &steps, &fds, &r0s, &fd_vars)?;
        let forward = self.jac == JacMode::Forward;
        let mut parts = parts;
        for (k, &q) in fd_vars.iter().enumerate() {
            for (ti, d) in &cols[k] {
                for (i, v) in d.iter().enumerate() {
                    parts[*ti].set(i, q, *v);
                }
            }
        }
        // 構成をまたぐ項の差分: 変数ごとにすべての構成の ±h の系で
        for (ti, t) in self.terms.iter().enumerate() {
            if matches!(t.kind, TermKind::Spread { .. } | TermKind::Diff { .. }) {
                for (q, d) in cross::columns(self, x, &steps, t, &parts[ti].fd)? {
                    d.iter()
                        .enumerate()
                        .for_each(|(i, v)| parts[ti].set(i, q, *v));
                }
            }
        }
        // 利用者の項の差分: ずらした系をすべて作り、項ごとに 1 回でまとめて評価する
        for (ti, t) in self.terms.iter().enumerate() {
            let TermKind::User(u) = &t.kind else {
                continue;
            };
            let fd = parts[ti].fd.clone();
            if fd.is_empty() {
                continue;
            }
            if forward {
                let ps: Vec<System> = map_maybe_par(&fd, |&q| {
                    let mut xp = x.to_vec();
                    xp[q] += steps[q];
                    self.system(t.config, &xp)
                })?;
                let refs: Vec<&System> = ps.iter().collect();
                let v = u.eval_checked(&refs)?;
                for (k, &q) in fd.iter().enumerate() {
                    for i in 0..v[k].len() {
                        let d = (v[k][i] - parts[ti].r[i]) / steps[q];
                        parts[ti].set(i, q, d);
                    }
                }
                continue;
            }
            let pm: Vec<(System, System)> = map_maybe_par(&fd, |&q| {
                let mut xp = x.to_vec();
                let mut xm = x.to_vec();
                xp[q] += steps[q];
                xm[q] -= steps[q];
                Ok((self.system(t.config, &xp)?, self.system(t.config, &xm)?))
            })?;
            let refs: Vec<&System> = pm.iter().flat_map(|(a, b)| [a, b]).collect();
            let v = u.eval_checked(&refs)?;
            for (k, &q) in fd.iter().enumerate() {
                let (rp, rm) = (&v[2 * k], &v[2 * k + 1]);
                for i in 0..rp.len() {
                    parts[ti].set(i, q, (rp[i] - rm[i]) / (2.0 * steps[q]));
                }
            }
        }
        // 密な J に並べる（行の塊ごとに並列。置き場は使い回し、行ごとに 0 で埋めてから書く）
        let mut r = Vec::with_capacity(rows.iter().sum());
        let mut row_of: Vec<(u32, u32)> = Vec::with_capacity(r.capacity());
        for (ti, (p, t)) in parts.iter_mut().zip(&self.terms).enumerate() {
            let a = if raw {
                1.0
            } else {
                t.clamp(&mut p.r, Some(&mut p.j));
                t.weight.sqrt()
            };
            r.extend(p.r.iter().map(|v| v * a));
            row_of.extend((0..p.r.len() as u32).map(|i| (ti as u32, i)));
        }
        let m = r.len();
        let mut j = buf;
        j.resize(m * nv, 0.0);
        if let Some(per) = 16384usize.checked_div(nv) {
            let per = per.max(1);
            let fill = |b: usize, rows: &mut [f64]| {
                for (k, row) in rows.chunks_mut(nv).enumerate() {
                    let (ti, k) = row_of[b * per + k];
                    let (ti, k) = (ti as usize, k as usize);
                    let p = &parts[ti];
                    let a = if raw {
                        1.0
                    } else {
                        self.terms[ti].weight.sqrt()
                    };
                    let nc = p.cols.len();
                    row.fill(0.0);
                    for (c, &q) in p.cols.iter().enumerate() {
                        row[q] = p.j[k * nc + c] * a;
                    }
                }
            };
            if m * nv >= 1 << 16 {
                par::for_each_chunk_mut(&mut j, per * nv, fill);
            } else {
                j.chunks_mut(per * nv)
                    .enumerate()
                    .for_each(|(b, rows)| fill(b, rows));
            }
        }
        let term_of: Vec<u32> = row_of.iter().map(|x| x.0).collect();
        let cols = parts.into_iter().map(|p| p.cols).collect();
        Ok(Jac {
            r,
            j,
            term_of,
            cols,
        })
    }
}

/// 行優先の行列 j（列の数 n）の列 c がすべて有限か
fn finite_col(j: &[f64], n: usize, c: usize) -> bool {
    j.iter().skip(c).step_by(n.max(1)).all(|v| v.is_finite())
}

/// 変数を ±h ずらした系と h（光線の始め方の連鎖律）
type Shift<'a> = (&'a System, &'a System, f64);

/// 残差とヤコビアン（[`Problem::jacobian_checked`]）
pub(crate) struct Jac {
    pub(crate) r: Vec<f64>,
    /// 行優先 [残差][変数]
    pub(crate) j: Vec<f64>,
    /// 行ごとの項の番号
    pub(crate) term_of: Vec<u32>,
    /// 項ごとの 0 でありうる列（昇順。ほかの列は 0）
    pub(crate) cols: Vec<Vec<usize>>,
}

/// p が玉・群の移動なら、その玉・群の番号
fn shifted(p: Param) -> Option<usize> {
    (p.kind == Kind::Unit(UnitKind::Shift)).then(|| p.index())
}

/// p が面の後の厚さなら、その面の番号
fn gap(p: Param) -> Option<usize> {
    (p.kind == Kind::Thick).then(|| p.index())
}

/// 差分が射出瞳の揺れに負ける組（回転対称でない系か、対称を崩す変数での波面の項）
fn noisy_fd(s: &System, k: &TermKind, v: Kind) -> bool {
    if let TermKind::Calc { args, .. } = k {
        return args
            .iter()
            .any(|a| matches!(a, CalcArg::Term(k) if noisy_fd(s, k, v)));
    }
    matches!(
        k,
        TermKind::Wavefront { .. } | TermKind::Opd { .. } | TermKind::Zernike { .. }
    ) && (!s.symmetric()
        || matches!(v, Kind::Dx | Kind::Dy | Kind::Tx | Kind::Ty | Kind::Tz)
        || v.is_unit_motion())
}

/// v のそれぞれに f をかける（[`par::try_map`]。誤りが出たら残りは始めない）
fn map_maybe_par<T: Sync, R: Send>(
    v: &[T],
    f: impl Fn(&T) -> Result<R> + Sync + Send,
) -> Result<Vec<R>> {
    par::try_map(v, f)
}

/// 項で使う波長（単色はその波長、多色は重みのある波長）
fn waves(s: &System, w: Option<usize>) -> Vec<usize> {
    match w {
        Some(w) => vec![w],
        None => (0..s.wavelengths.len())
            .filter(|&i| s.weights[i] > 0.0)
            .collect(),
    }
}

/// 項 i の OPD の基準（参照球）がこの系で決まるか
fn check_opd(i: usize, s: &System) -> Result<()> {
    lensbench_core::pupil::check_opd_reference(s).map_err(|e| e.at(format!("term {i}")))
}

/// 項の種類ごとの確かめ（i は 1 からの項の番号、計算の項の引数は同じ番号で）
fn check_kind(i: usize, k: &TermKind, side: Side, s: &System) -> Result<()> {
    let (field, wave) = match k {
        TermKind::Spot {
            field, wave, rings, ..
        }
        | TermKind::Wavefront {
            field, wave, rings, ..
        }
        | TermKind::Centroid {
            field, wave, rings, ..
        } => {
            if *rings == 0 {
                invalid!("term {i}: the number of rings must be 1 or more");
            }
            (*field, *wave)
        }
        TermKind::Mtf {
            field,
            wave,
            freq,
            kind,
            ..
        } => {
            if !(*freq >= 0.0) {
                invalid!("term {i}: frequency {freq}");
            }
            if !matches!(kind, MtfKind::Geometric { .. }) {
                check_opd(i, s)?;
            }
            (*field, *wave)
        }
        TermKind::Paraxial { q, wave, target } => {
            if !target.is_finite() {
                invalid!("term {i}: target {target} of {}", q.name());
            }
            if let Some(w) = wave {
                if !q.has_wave() {
                    invalid!(
                        "term {i}: wave goes with efl, pimh, amag, linv, petc, petz and wlen, not {}",
                        q.name()
                    );
                }
                if *w >= s.wavelengths.len() {
                    invalid!("term {i}: wavelength {w} (of {})", s.wavelengths.len());
                }
            }
            let mirror = match q {
                ParaxQ::Linv => mirror_in(s, 1, s.stop()),
                ParaxQ::Petc | ParaxQ::Petz => mirror_in(s, 1, s.image() - 1),
                _ => false,
            };
            if mirror {
                invalid!(
                    "term {i}: {} of systems with mirrors is not supported yet",
                    q.name()
                );
            }
            if !q.value_at(s, *wave).is_finite() {
                invalid!("term {i}: {} of the system is not finite", q.name());
            }
            return Ok(());
        }
        TermKind::Ray {
            field, wave, surf, ..
        } => {
            if let Some(j) = surf {
                if *j == 0 || *j > s.image() {
                    invalid!("term {i}: surface {j} (1 to {})", s.image());
                }
            }
            (*field, Some(wave.unwrap_or(s.primary)))
        }
        TermKind::ParaxRay {
            field, wave, surf, ..
        } => {
            if *surf == 0 || *surf > s.image() {
                invalid!("term {i}: surface {surf} (1 to {})", s.image());
            }
            ray::check_parax(s).map_err(|e| e.at(format!("term {i}")))?;
            (*field, Some(wave.unwrap_or(s.primary)))
        }
        TermKind::RayPath {
            field,
            wave,
            surf,
            to,
            q,
            upper,
            ..
        } => {
            ray::check_path(i, s, *surf, *to, *q, *upper)?;
            (*field, Some(wave.unwrap_or(s.primary)))
        }
        TermKind::Opd { field, wave, .. } | TermKind::FNum { field, wave, .. } => {
            if matches!(k, TermKind::Opd { .. }) {
                lensbench_core::pupil::check_ropd(s).map_err(|e| e.at(format!("term {i}")))?;
            }
            (*field, Some(wave.unwrap_or(s.primary)))
        }
        TermKind::Zernike {
            field,
            wave,
            kind,
            term,
            fit,
            n,
            ..
        } => {
            let max = if *kind == ZernKind::Fringe { 37 } else { 2016 };
            if *term == 0 || *term > max {
                invalid!("term {i}: Zernike term {term} (1 to {max})");
            }
            if let Some(f) = fit.filter(|f| *f < *term || *f > max) {
                invalid!("term {i}: Zernike terms to fit {f} ({term} to {max})");
            }
            if *n < 8 {
                invalid!("term {i}: Zernike grid {n}");
            }
            check_opd(i, s)?;
            (*field, Some(wave.unwrap_or(s.primary)))
        }
        TermKind::Energy { .. } | TermKind::Strehl { .. } | TermKind::Illum { .. } => {
            return image::check(i, k, s)
        }
        TermKind::Param { param, .. } => return surf::check_param(i, *param, s),
        TermKind::Spread { term, .. } if term.target().is_none() => {
            invalid!("term {i}: the term of a spread term must have a single value")
        }
        TermKind::Spread { term, .. } => return check_kind(i, term, Side::Eq, s),
        TermKind::Diff { term, .. } if term.target().is_none() => {
            invalid!("term {i}: the term of a difference term must have a single value")
        }
        TermKind::Diff { term, .. } => return check_kind(i, term, Side::Eq, s),
        TermKind::Coupling { wave, .. } => {
            if s.infinite() {
                invalid!("term {i}: fiber coupling is only for finite-object systems");
            }
            (FieldSel::Norm(0.0, 0.0), Some(wave.unwrap_or(s.primary)))
        }
        TermKind::Thickness { surf, to, .. } => {
            if *surf == 0 || surf > to || *to >= s.image() {
                invalid!(
                    "term {i}: thickness of surfaces {surf} to {to} (1 to {})",
                    s.image() - 1
                );
            }
            return Ok(());
        }
        TermKind::Surface { surf, q, wave, .. } => return surf::check(i, *surf, *q, *wave, s),
        TermKind::Cardinal { .. } => return card::check(i, k, s),
        TermKind::Dispersion { .. } => return disp::check(i, k, s),
        TermKind::SurfEach { .. } => return surf::semi_check(i, k, s),
        TermKind::Volume { .. } | TermKind::Shape { .. } => return vol::check(i, k, s),
        TermKind::Seidel { .. }
        | TermKind::Distortion { .. }
        | TermKind::Longitudinal { .. }
        | TermKind::LateralColor { .. } => return seidel::check(i, k, s),
        TermKind::Calc { op, args, .. } => {
            let (lo, hi) = op.arity();
            let n = args.len();
            if n < lo || n > hi {
                let op = op.name();
                if lo == hi {
                    invalid!("term {i}: {op} takes {lo} arguments ({n})");
                }
                invalid!("term {i}: {op} takes {lo} or more arguments ({n})");
            }
            for a in args {
                match a {
                    CalcArg::Term(k) if k.target().is_none() => {
                        invalid!("term {i}: an argument of a calc term must be a term with a single value");
                    }
                    CalcArg::Term(k) => check_kind(i, k, Side::Eq, s)?,
                    CalcArg::Const(c) if !c.is_finite() => invalid!("term {i}: constant {c}"),
                    CalcArg::Const(_) => {}
                }
            }
            (FieldSel::Norm(0.0, 0.0), Some(s.primary))
        }
        TermKind::User(u) => {
            if u.0.rows() == 0 {
                invalid!("term {i}: user term {} has 0 residuals", u.0.name());
            }
            return Ok(());
        }
    };
    if let Some(tg) = k.target() {
        if !tg.is_finite() {
            invalid!("term {i}: target {tg}");
        }
    } else if side != Side::Eq {
        invalid!("term {i}: min and max need a term with a target");
    }
    if let FieldSel::Index(f) = field {
        if f >= s.fields.len() {
            invalid!("term {i}: field {f} (of {})", s.fields.len());
        }
    }
    if let Some(w) = wave {
        if w >= s.wavelengths.len() {
            invalid!("term {i}: wavelength {w} (of {})", s.wavelengths.len());
        }
    }
    if wave.is_none() && waves(s, None).is_empty() {
        invalid!("term {i}: no weighted wavelength");
    }
    Ok(())
}

fn supports_analytic(s: &System, k: &TermKind) -> bool {
    match k {
        TermKind::Spot { .. } | TermKind::Centroid { .. } => true,
        TermKind::Wavefront { .. } | TermKind::Opd { .. } => {
            flat_image(s) && (s.ropd == 1 || s.ropd == 2)
        }
        TermKind::Ray { q, .. } => !q.by_diff(),
        _ => false,
    }
}

/// 光線を追うだけの項（無視した面は追跡に入らないので、その面だけを動かす変数は効かない）。面の量・パラメータを
/// そのまま読む項（surface・param など）は無視した面のパラメータも読むので含めない
fn traced_only(k: &TermKind) -> bool {
    matches!(
        k,
        TermKind::Spot { .. }
            | TermKind::Centroid { .. }
            | TermKind::Wavefront { .. }
            | TermKind::Opd { .. }
            | TermKind::Ray { .. }
    )
}

/// 開始の光線を比べる瞳の点
const PROBE: [(f64, f64); 4] = [(0.0, 0.0), (0.0, 1.0), (1.0, 0.0), (-0.7, -0.7)];

/// 項の残差（重みを掛ける前）。ps を与えると、その列の解析的なヤコビアンも
fn eval_term(
    s: &System,
    k: &TermKind,
    ps: Option<&Dp>,
    pc: Option<&PupilCache>,
    keep: bool,
) -> Result<TermOut> {
    match k {
        TermKind::Spot {
            field,
            wave,
            rings,
            reference,
            quad,
            axis,
        } => spot_term(
            s,
            *field,
            *wave,
            (*rings, *quad, *axis),
            *reference,
            ps,
            keep,
        ),
        TermKind::Centroid {
            field,
            wave,
            rings,
            y,
            target,
        } => centroid_term(s, *field, *wave, *rings, *y, *target, ps, keep),
        TermKind::Wavefront {
            field,
            wave,
            rings,
            reference,
            quad,
        } => wfe_term(s, *field, *wave, (*rings, *quad), *reference, ps, pc, keep),
        TermKind::Mtf {
            field,
            wave,
            n,
            freq,
            dir,
            kind,
            target,
        } => Ok((
            image::mtf_term(s, *field, *wave, *n, *freq, *dir, *kind, *target)?,
            None,
        )),
        TermKind::Paraxial { q, wave, target } => {
            let v = q.value_at(s, *wave);
            if !v.is_finite() {
                invalid!("{} of the system is not finite", q.name());
            }
            Ok((vec![v - target], None))
        }
        TermKind::Ray {
            field,
            wave,
            px,
            py,
            surf,
            q,
            target,
        } => ray::ray_term(s, *field, *wave, *px, *py, *surf, *q, *target, ps),
        TermKind::RayPath { .. } => ray::path_term(s, k),
        TermKind::ParaxRay { .. } => ray::parax_term(s, k),
        TermKind::Opd {
            field,
            wave,
            px,
            py,
            target,
        } => opd_term(s, *field, *wave, *px, *py, *target, ps, pc),
        TermKind::Zernike {
            field,
            wave,
            kind,
            term,
            fit,
            n,
            target,
        } => {
            // 格子の上の最小二乗では、当てはめる項の数で低い次の係数が動く（Double Gauss 28 の視野 2 で Standard Z11 が
            // 11 項で 0.04221、37 項で 0.041004、231 項で 0.041002 波）。既定は項を多くとった値（直交射影）に寄せるため 37 項
            // 以上で当てはめる。OpticStudio 26.1 の ZERN は Fringe がいつも 37 項、Standard が求める項まで（.zmx から読んだ項は
            // fit をそれに合わせる）
            let nterms = fit.unwrap_or((*term).max(ZERN_MIN_TERMS));
            let z = zernike(s, *field, *wave, *kind, nterms, *n, false)?;
            let v = z.coef[term - 1];
            if !v.is_finite() {
                invalid!("can't compute the Zernike coefficients");
            }
            Ok((vec![v - target], None))
        }
        TermKind::Coupling { wave, opts, target } => {
            let c = fiber_coupling(s, wave.unwrap_or(s.primary), opts, None)?;
            if !c.eta.is_finite() {
                invalid!("can't compute the coupling efficiency");
            }
            Ok((vec![c.eta - target], None))
        }
        TermKind::Thickness { .. } => surf::thickness_term(s, k),
        TermKind::Volume { .. } | TermKind::Shape { .. } => vol::term(s, k),
        TermKind::Surface { .. } => surf::term(s, k),
        TermKind::Cardinal { .. } => card::term(s, k),
        TermKind::Dispersion { .. } => disp::term(s, k),
        TermKind::SurfEach { .. } => surf::semi_term(s, k),
        TermKind::Seidel { .. }
        | TermKind::Distortion { .. }
        | TermKind::Longitudinal { .. }
        | TermKind::LateralColor { .. } => seidel::term(s, k),
        TermKind::FNum { .. } => ray::fnum_term(s, k),
        TermKind::Param { param, target } => Ok((vec![s.get_param(*param)? - target], None)),
        TermKind::Energy { .. } | TermKind::Strehl { .. } | TermKind::Illum { .. } => {
            Ok((vec![image::term(s, k)?], None))
        }
        TermKind::Calc { op, args, target } => {
            let v: Vec<f64> = args
                .iter()
                .map(|a| match a {
                    CalcArg::Const(c) => Ok(*c),
                    CalcArg::Term(k) => {
                        let r = eval_term(s, k, None, None, keep)?.0;
                        Ok(r[0] + k.target().unwrap_or(0.0))
                    }
                })
                .collect::<Result<_>>()?;
            let x = op.apply(&v)?;
            if !x.is_finite() {
                invalid!("a calc term is not finite");
            }
            Ok((vec![x - target], None))
        }
        TermKind::User(u) => Ok((u.eval_checked(&[s])?.remove(0), None)),
        TermKind::Spread { .. } | TermKind::Diff { .. } => {
            invalid!("a spread term is evaluated over all the configurations")
        }
    }
}

/// 1 本の光線の OPD の項（[`lensbench_analysis::analysis::opd`] の ref_primary = true と同じ値）
#[allow(clippy::too_many_arguments)]
fn opd_term(
    s: &System,
    field: FieldSel,
    wave: Option<usize>,
    px: f64,
    py: f64,
    target: f64,
    dp: Option<&Dp>,
    pcache: Option<&PupilCache>,
) -> Result<TermOut> {
    lensbench_core::pupil::check_ropd(s)?;
    let ps = dp.map(|d| d.ps);
    let w = wave.unwrap_or(s.primary);
    let rec = ps.is_some();
    let t = trace_ok(s, field, &[px], &[py], w, rec)?;
    let tc = trace_ok(s, field, &[0.0], &[0.0], w, rec)?;
    let wr = s.primary;
    let tp = if wr == w {
        tc.clone()
    } else {
        trace_ok(s, field, &[0.0], &[0.0], wr, rec)?
    };
    let (pc, kc) = (tp.rays[0].xyz, tp.rays[0].lmn);
    let c = &tc.rays[0];
    let x = &t.rays[0];
    let wl = s.wave(w).mm();
    let lc = to_ref(s, w, pc, kc, c.xyz, c.lmn, c.opl) + c.lens_opd;
    let v = (lc - (to_ref(s, w, pc, kc, x.xyz, x.lmn, x.opl) + x.lens_opd)) / wl;
    if !v.is_finite() {
        invalid!("can't compute the OPD");
    }
    let (Some(ps), Some(dp)) = (ps, dp) else {
        return Ok((vec![v - target], None));
    };
    if [x, c, &tp.rays[0]].iter().any(|r| r.lens_opd != 0.0) {
        invalid!("a system with an ideal lens");
    }
    let ni = s.image_index(w);
    let nr = s.image_index(wr);
    let z: (&[f64], &[f64]) = (&[0.0], &[0.0]);
    let (gl, go) = dp.land_opl(s, &t, field, (&[px], &[py]), w, true, Sel::All)?;
    let (glc, goc) = dp.land_opl(s, &tc, field, z, w, true, Sel::All)?;
    let (glp, gop) = if wr == w {
        (glc.clone(), goc.clone())
    } else {
        dp.land_opl(s, &tp, field, z, wr, true, Sel::All)?
    };
    let mut d = Vec::with_capacity(ps.len());
    for (q, &p) in ps.iter().enumerate() {
        let pd = pupil_d(s, p, pcache)?;
        let (de, dn) = (pd.de, pd.dn(w));
        let (dpc, dkc, _) = ray_d(nr, kc, &glp[q * 4..q * 4 + 4], gop[q]);
        let (dqc, dkcw, doc) = ray_d(ni, c.lmn, &glc[q * 4..q * 4 + 4], goc[q]);
        let dlc = to_ref_d(
            s,
            ni,
            pc,
            kc,
            c.xyz,
            c.lmn,
            (dpc, dkc, dqc, dkcw, doc, dn, de),
        );
        let (dq, dk, dop) = ray_d(ni, x.lmn, &gl[q * 4..q * 4 + 4], go[q]);
        let dl = to_ref_d(s, ni, pc, kc, x.xyz, x.lmn, (dpc, dkc, dq, dk, dop, dn, de));
        d.push((dlc - dl) / wl);
    }
    if d.iter().any(|v| !v.is_finite()) {
        invalid!("can't find the OPD derivatives");
    }
    Ok((vec![v - target], Some(d)))
}
