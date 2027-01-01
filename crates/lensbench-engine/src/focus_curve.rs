//! フォーカスカーブ: 物体距離ごとに、像が一番よくなるフォーカス群の位置を解いて、動き（プロジェクトの `motions`、
//! [`lensbench_project::motions`]）の表と、点ごとの性能の表にする（CLI の `focus-curve`・serve の `focus_curve`・Python）。
//!
//! 物体距離は、遠い方から近い方へ逆数で等間隔（薄いレンズなら群の移動がほぼ等間隔になる）。点ごとに、前の 2 点を延ばした
//! 所から解き始める。文書にズームの動きがあれば、ズームの位置ごとに解き、ズームの今の値に足す量の表（`over` と `add`）に
//! する。作った表は文書に入れず、返すだけ

use std::collections::BTreeMap;

use lensbench_analysis::illum;
use lensbench_core::error::Error;
use lensbench_core::param::{Kind, Param};
use lensbench_core::system::{ApertureKind, FieldSel};
use lensbench_core::System;
use lensbench_design::dls_spec::{ImageMerit, Reference, VarDef, VarSpec};
use lensbench_design::views::{FocusCurve, FocusPoint, FocusView};
use lensbench_optim::gap_hold::{GapHold, Next, GAP_TOL, GAP_TRIES};
use lensbench_optim::{DlsOpts, Link, ParaxQ, Problem, Var};
use lensbench_project::motions::{
    Motion, MotionAdd, MotionAxis, MotionOver, MotionPos, MotionRole,
};
use lensbench_project::open::Source;
use lensbench_project::state_picks::value_of;
use lensbench_project::value_at::ValueAt;
use lensbench_project::{Block, Project};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::load::SysSpec;
use crate::motion::{
    bad, crossed, middle, small, text, tidy, with_ranges, Image, Movers, FOCUS_TOL,
};

/// 近軸のピントの残りの許し [mm]
const PARAXIAL_TOL: f64 = 1e-9;

/// ピントを合わせる反復の上限
const FOCUS_ITERS: usize = 100;

/// ピントのずれが跳ぶ所とみなす、動きの幅の比（[`focused`]）
const JUMP_WIDTH: f64 = 1e-10;

/// 表の点の間で許す、スポットの RMS の悪化 [mm]（波面では [`small`] だけを使う）
const BETWEEN: f64 = 1e-3;

/// 表の点の間で間隔が下限を割っても、注意しない量 [mm]
const GAP_NOTE: f64 = 1e-3;

/// 間隔が下限に触れているとみる余り [mm]
const GAP_NEAR: f64 = 1e-4;

/// 間隔の動きを見る刻み [mm]
const GAP_STEP: f64 = 1e-3;

/// ピントの合わせ方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FocusBy {
    /// 像の評価関数（全部の視野・波長）が一番よくなる所
    #[default]
    Image,
    /// 近軸の像が像面に来る所
    Paraxial,
}

/// 決まった比で一緒に動かす量
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Linked {
    /// 量（"G3.shift"）
    pub name: String,
    /// 1 つ目の `vars` の動きに対する比
    pub ratio: f64,
}

/// フォーカスカーブの設定
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct FocusParams {
    /// 動きの名前（省くと、文書にあるフォーカスの動きの名前か `focus`）
    pub name: Option<String>,
    /// もとにする状態（省くと基本）
    pub state: Option<String>,
    /// 動かす量（"G2.shift"、範囲は "G2.shift=-5:20" か {"name", "lo", "hi"}）。1 つ以上。2 つ以上なら別々に解く
    pub vars: Vec<VarSpec>,
    /// 1 つ目の `vars` と決まった比で一緒に動かす量
    pub linked: Vec<Linked>,
    /// 一番近い物体距離 [mm]（`distances` を書かなければ要る）
    pub near: Option<f64>,
    /// 一番遠い物体距離 [mm]（null は無限遠）
    pub far: Option<f64>,
    /// 物体距離の数（両端を入れる）
    #[schemars(extend("x-min" = 2))]
    pub points: usize,
    /// 物体距離 [mm] の並び（null は無限遠）。書けば `near`・`far`・`points` は使わない
    pub distances: Vec<Option<f64>>,
    /// 解くズームの位置（省くとズームの表の点の全部）。範囲の両端はいつも足す
    pub zoom: Vec<f64>,
    /// 別々に解く量が 2 つ以上のとき、動く要素の間隔の下限 [mm]（縁まで見たいちばん狭い所。像面の前は光軸の上）。動かす前に
    /// 割っている間隔は、そこより狭くしない。量が 1 つなら解は 1 つに決まるので効かない
    #[schemars(extend("x-min" = 0))]
    pub min_gap: f64,
    /// ピントの合わせ方
    pub focus: FocusBy,
    /// 像の評価関数
    pub merit: ImageMerit,
    /// 基準
    pub reference: Reference,
    /// 瞳のガウス求積のリング数
    #[schemars(extend("x-min" = 1))]
    pub rings: usize,
    /// 止まった光線（全反射・面に届かない）をけられた光線と同じく除いて評価する
    pub stopped_as_vignetted: bool,
}

impl Default for FocusParams {
    fn default() -> Self {
        let m = crate::motion::MotionParams::default();
        FocusParams {
            name: None,
            state: None,
            vars: Vec::new(),
            linked: Vec::new(),
            near: None,
            far: None,
            points: 11,
            distances: Vec::new(),
            zoom: Vec::new(),
            min_gap: m.min_gap,
            focus: FocusBy::Image,
            merit: m.merit,
            reference: m.reference,
            rings: m.rings,
            stopped_as_vignetted: m.stopped_as_vignetted,
        }
    }
}

/// 遠い方からの物体距離
fn distances(a: &FocusParams) -> lensbench_core::Result<Vec<Option<f64>>> {
    let inv = |v: &Option<f64>| v.map_or(0.0, |x| 1.0 / x);
    let mut at = a.distances.clone();
    if at.is_empty() {
        let near =
            (a.near).ok_or_else(|| bad("write the nearest object distance (near)".into()))?;
        if a.points < 2 {
            return Err(bad("points must be 2 or more".into()));
        }
        let n = a.points - 1;
        at = (0..=n)
            .map(|k| match k {
                0 => a.far,
                k if k == n => Some(near),
                k => middle(
                    MotionAxis::ObjectDistance,
                    a.far,
                    Some(near),
                    k as f64 / n as f64,
                )
                .map(tidy),
            })
            .collect();
    }
    if (at.iter().flatten()).any(|x| !(x.is_finite() && *x > 0.0)) {
        return Err(bad("the object distances must be positive".into()));
    }
    at.sort_by(|a, b| inv(a).total_cmp(&inv(b)));
    if at.len() < 2 || at.windows(2).any(|w| w[0] == w[1]) {
        return Err(bad(
            "write 2 or more object distances, without repeats".into()
        ));
    }
    Ok(at)
}

/// 解く設定（どの点でも同じ物）
struct Solver<'a> {
    a: &'a FocusParams,
    image: Image,
    /// 別々に解く量
    free: Vec<VarDef>,
    /// 比で動かす量（`ranges` の範囲つき。[`FocusParams::linked`] の順）
    tied: Vec<VarDef>,
    /// 動かす量の名前（free と linked）
    names: Vec<String>,
}

impl Solver<'_> {
    /// free の動き x から、動かす量全部の動き
    fn all(&self, x: &[f64]) -> Vec<f64> {
        let tied = self.a.linked.iter().map(|l| l.ratio * x[0]);
        x.iter().copied().chain(tied).collect()
    }

    /// 系 s（動きが 0）で、from から解き始めた free の動き
    fn solve(
        &self,
        s: &System,
        hold: &GapHold,
        from: &[f64],
        now: &[f64],
    ) -> lensbench_core::Result<Vec<f64>> {
        lensbench_core::par::check_cancel()?;
        let movers = Movers::new(s, &self.names)?;
        // 文書の値の範囲を、動きの範囲に。間隔は、範囲を書かなければ 0 より縮めない
        let all: Vec<(f64, f64)> = (self.free.iter().chain(&self.tied).zip(now))
            .map(|(d, x)| {
                let gap = matches!(d.name.parse(), Ok(ValueAt::Item(i)) if i.item == "t");
                let lo = if d.lo.is_infinite() && gap && *x >= 0.0 {
                    0.0
                } else {
                    d.lo
                };
                (lo - x, d.hi - x)
            })
            .collect();
        // 比で動かす量の範囲は、1 つ目の量の範囲に直す
        let mut lim = all[..self.free.len()].to_vec();
        for (l, (lo, hi)) in self.a.linked.iter().zip(&all[self.free.len()..]) {
            let (a, b) = match l.ratio {
                0.0 => continue,
                r if r > 0.0 => (lo / r, hi / r),
                r => (hi / r, lo / r),
            };
            lim[0] = (lim[0].0.max(a), lim[0].1.min(b));
        }
        let from: Vec<f64> = (from.iter().zip(&lim))
            .map(|(x, l)| x.max(l.0).min(l.1))
            .collect();
        // 範囲を出る量（比で動かす量も、その量の範囲で見る）
        let beyond =
            |x: &[f64]| (self.all(x).iter().zip(&all)).position(|(x, l)| *x < l.0 || *x > l.1);
        let mut x = from;
        let several = self.free.len() > 1;
        let mut hold = hold.clone();
        if several {
            x = self.best(&movers, &x, &lim, &mut hold)?;
        }
        // 像がよくなる組み合わせを選んだ後で、1 つの量でピントを合わせきる。範囲の端なら、ほかの量で
        let mut end = None;
        // 動かし方: 1 つの量の値か、下限に触れている間隔を変えない向き（動かす前の点, 向き, 始めの値）
        let mut ways: Vec<(Vec<f64>, Vec<f64>, f64)> = (0..self.free.len())
            .map(|i| {
                let mut base = x.clone();
                let from = std::mem::take(&mut base[i]);
                (base, self.one(i, 1.0), from)
            })
            .collect();
        if several {
            let along = self.along(&movers, &x, &hold)?;
            ways.extend(along.into_iter().map(|d| (x.clone(), d, 0.0)));
        }
        for (base, way, from) in &ways {
            let at =
                |v: f64| -> Vec<f64> { base.iter().zip(way).map(|(x, d)| x + v * d).collect() };
            let v = focused(
                |v| self.rest(&movers.moved(&self.all(&at(v)))?),
                *from,
                self.tol(),
                |v| self.sharp(&movers.moved(&self.all(&at(v)))?),
            )?;
            match beyond(&at(v)) {
                None => match hold.short(&movers.moved(&self.all(&at(v)))?, GAP_TOL) {
                    None => return Ok(at(v)),
                    Some(g) => end = Some(Err(g)),
                },
                Some(k) => end = Some(Ok(k)),
            }
        }
        Err(Error::Invalid(match end {
            Some(Err((from, t))) => format!(
                "the gap after surface {from} is {t:.4} mm at its narrowest, less than the limit {} mm",
                self.a.min_gap
            ),
            Some(Ok(k)) => format!("{} reaches the end of its range", self.names[k]),
            None => "the image can't be brought to the image plane".into(),
        }))
    }

    /// free の i 番だけを x にした動き
    fn one(&self, i: usize, x: f64) -> Vec<f64> {
        (0..self.free.len())
            .map(|j| if i == j { x } else { 0.0 })
            .collect()
    }

    /// 動かす前の系 s で決まる、間隔の下限。縁は系 wide の一番大きい半直径まで見る。別々に解く量が 1 つなら、下限は付けない
    fn hold(&self, s: &System, wide: &[System]) -> lensbench_core::Result<GapHold> {
        if self.free.len() < 2 {
            return Ok(GapHold::default());
        }
        let m = Movers::new(s, &self.names)?;
        let moved = (0..self.free.len())
            .map(|i| m.moved(&self.all(&self.one(i, GAP_STEP))))
            .collect::<lensbench_core::Result<Vec<_>>>()?;
        let mut hold = GapHold::new(s, &moved, wide, self.a.min_gap);
        for (d, &p) in self.free.iter().zip(&m.ps) {
            // 負の下限が書いてあるときだけ。書いていない下限は、0 で止める（上の solve と同じ）
            if d.lo.is_finite() && d.lo < 0.0 {
                hold.let_behind(s, p);
            }
        }
        hold.relax(s);
        Ok(hold)
    }

    /// 動き x で下限に触れている間隔を変えずに、量を 1 つずつ動かす向き（触れている間隔が無ければ空）
    fn along(
        &self,
        m: &Movers<'_>,
        x: &[f64],
        hold: &GapHold,
    ) -> lensbench_core::Result<Vec<Vec<f64>>> {
        let n = self.free.len();
        let moved = (0..n)
            .map(|i| {
                let mut y = x.to_vec();
                y[i] += GAP_STEP;
                m.moved(&self.all(&y))
            })
            .collect::<lensbench_core::Result<Vec<_>>>()?;
        let now = m.moved(&self.all(x))?;
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
        // v から、互いに直交する長さ 1 の行 basis の分を除く
        let less = |v: &mut Vec<f64>, basis: &[Vec<f64>]| {
            for b in basis {
                let c = dot(v, b);
                v.iter_mut().zip(b).for_each(|(v, b)| *v -= c * b);
            }
            dot(v, v).sqrt()
        };
        let mut basis: Vec<Vec<f64>> = Vec::new();
        for mut row in hold.touching(&now, GAP_NEAR, &moved, GAP_STEP) {
            let len = less(&mut row, &basis);
            if len > 1e-6 {
                basis.push(row.iter().map(|v| v / len).collect());
            }
        }
        if basis.is_empty() {
            return Ok(Vec::new());
        }
        Ok((0..n)
            .map(|i| self.one(i, 1.0))
            .filter_map(|mut d| (less(&mut d, &basis) > 1e-3).then_some(d))
            .collect())
    }

    /// 系 s の、像面からピントの合う面までのずれ [mm]
    fn rest(&self, s: &System) -> lensbench_core::Result<f64> {
        let z = match self.a.focus {
            FocusBy::Image => self.image.focus(s)?.map_or(f64::NAN, |f| f.shift),
            FocusBy::Paraxial => {
                let img = s.image();
                let (y, u) = &s.paraxial().marginal;
                -y[img] / u[img - 1]
            }
        };
        match z.is_finite() {
            true => Ok(z),
            false => Err(Error::Invalid("the focus can't be measured".into())),
        }
    }

    /// 系 s の像が、一番よい像面での像とほとんど同じか（近軸のピントは値だけで決まるので、いつも偽）
    fn sharp(&self, s: &System) -> lensbench_core::Result<bool> {
        Ok(match self.a.focus {
            FocusBy::Image => {
                (self.image.focus(s)?).is_some_and(|f| f.merit - f.best <= small(self.image.merit))
            }
            FocusBy::Paraxial => false,
        })
    }

    /// ピントの残りの許し [mm]
    fn tol(&self) -> f64 {
        match self.a.focus {
            FocusBy::Image => FOCUS_TOL,
            FocusBy::Paraxial => PARAXIAL_TOL,
        }
    }

    /// 像の評価関数が一番小さくなる free の動き。hold の間隔の下限を守る
    fn best(
        &self,
        m: &Movers<'_>,
        from: &[f64],
        lim: &[(f64, f64)],
        hold: &mut GapHold,
    ) -> lensbench_core::Result<Vec<f64>> {
        let s = m.moved(&self.all(from))?;
        let mut p: Problem = self.image.problem(&s);
        let mut start = Vec::new();
        for i in 0..self.free.len() {
            let x = s.get_param(m.ps[i])?;
            let ends = lim[i];
            let ends = [ends.0, ends.1].map(|e| x + m.sign[i] * (e - from[i]));
            let mut v = Var::new(m.ps[i]).bounds(ends[0].min(ends[1]), ends[0].max(ends[1]));
            if i == 0 {
                for (k, l) in self.a.linked.iter().enumerate() {
                    let k = self.free.len() + k;
                    v = v.link(Link {
                        config: 0,
                        param: m.ps[k],
                        scale: l.ratio * m.sign[k] * m.sign[0],
                        part: true,
                    });
                }
            }
            p.vars.push(v);
            start.push(x);
        }
        // 間隔の下限を守るまで解き直す
        let image = p;
        let mut tries = 0;
        let mut now = image.clone();
        let r = loop {
            let mut p = now.clone();
            hold.add(&mut p)?;
            p.check()?;
            let r = lensbench_optim::dls_inner(&p, &DlsOpts::default())?;
            // 止められると、その前の値を返す
            lensbench_core::par::check_cancel()?;
            tries += 1;
            match hold.update(&r.systems[0]) {
                Next::Again if tries < GAP_TRIES => now = image.with_configs(r.systems),
                Next::Restart if tries < GAP_TRIES => now = image.clone(),
                _ => break r,
            }
        };
        Ok((0..start.len())
            .map(|i| from[i] + m.sign[i] * (r.x[i] - start[i]))
            .collect())
    }
}

/// ピントのずれ rest が 0 になる動き（from から割線法で。符号の違う 2 点が見つかったら、その間から出ない）。
/// 動かすと光線がけられたり戻ったりする系では、その所で rest が跳ぶ。0 をまたいで跳ぶ所に行き着いたら、像が一番よい
/// 像面とほとんど変わらない（sharp）ときだけ、そこを答えにする
fn focused(
    rest: impl Fn(f64) -> lensbench_core::Result<f64>,
    from: f64,
    tol: f64,
    sharp: impl Fn(f64) -> lensbench_core::Result<bool>,
) -> lensbench_core::Result<f64> {
    let (mut a, mut fa) = (from, rest(from)?);
    if fa.abs() <= tol {
        return Ok(a);
    }
    let mut b = from + 1e-3;
    let mut fb = rest(b)?;
    // 符号の違う 2 点（a と b がそうなってから）と、間を半分にする番か
    let mut span: Option<[(f64, f64); 2]> = None;
    let mut halve = false;
    for _ in 0..FOCUS_ITERS {
        if fb.abs() <= tol {
            return Ok(b);
        }
        let old = span.map(|[p, q]| (p.0 - q.0).abs());
        span = match span {
            Some([p, _]) if p.1 * fb < 0.0 => Some([p, (b, fb)]),
            Some([_, q]) => Some([(b, fb), q]),
            None if fa * fb < 0.0 => Some([(a, fa), (b, fb)]),
            None => None,
        };
        let c = match span {
            Some([p, q]) => {
                let width = (p.0 - q.0).abs();
                if width <= JUMP_WIDTH * p.0.abs().max(1.0) {
                    let near = if p.1.abs() < q.1.abs() { p.0 } else { q.0 };
                    if sharp(near)? {
                        return Ok(near);
                    }
                    break;
                }
                // 前の一歩で半分までに縮まなければ、真ん中を
                halve = !halve && old.is_some_and(|w| width > 0.5 * w);
                let (lo, hi) = (p.0.min(q.0), p.0.max(q.0));
                let c = b - fb * (b - a) / (fb - fa);
                if halve || !(c > lo && c < hi) {
                    0.5 * (lo + hi)
                } else {
                    c
                }
            }
            None if fa == fb => break,
            None => {
                // 遠くへとばないように、一歩は前の一歩の 100 倍まで
                let most = 100.0 * (b - a).abs();
                b - (fb * (b - a) / (fb - fa)).clamp(-most, most)
            }
        };
        (a, fa) = (b, fb);
        (b, fb) = (c, rest(c)?);
    }
    Err(Error::Invalid(
        "the image can't be brought to the image plane".into(),
    ))
}

/// 読んだプロジェクト src のフォーカスカーブを解く。c は系の読み方（状態の指定は使わない）。文書は変えない
pub fn focus_curve(
    src: &Source,
    c: &SysSpec,
    a: &FocusParams,
) -> lensbench_core::Result<FocusView> {
    let p = (src.project()).ok_or_else(|| bad("motions are only for project files".into()))?;
    if !(a.min_gap >= 0.0 && a.min_gap.is_finite()) {
        return Err(bad(format!("min_gap {} (0 or more)", a.min_gap)));
    }
    if a.rings == 0 {
        return Err(bad("rings must be 1 or more".into()));
    }
    let at = distances(a)?;
    let mut spec = c.open_spec();
    (spec.state, spec.at) = (None, &[]);
    let open = |d: &Project| -> lensbench_core::Result<System> {
        let s = (src.with_project(d.clone())).ok_or_else(|| bad("not a project file".into()))?;
        lensbench_core::par::check_cancel()?;
        Ok(s.open(&spec)?.system)
    };
    let mut notes = Vec::new();
    let mut vars = a.vars.clone();
    let states = [a.state.clone()];
    notes.extend(with_ranges(p, c, &mut vars, &states)?);
    let free = (vars.iter().map(|v| v.resolve(1))).collect::<lensbench_core::Result<Vec<_>>>()?;
    let names = moved_names(p, a, &free)?;
    // 比で動かす量も、プロジェクトの範囲で止める
    let mut tied: Vec<VarSpec> = (a.linked.iter())
        .map(|l| VarSpec::Name(l.name.clone()))
        .collect();
    notes.extend(with_ranges(p, c, &mut tied, &states)?);
    let tied = (tied.iter().map(|v| v.resolve(1))).collect::<lensbench_core::Result<Vec<_>>>()?;

    // もとの文書（状態を当てたもの）と、解くズームの位置
    let name = a.name.clone().unwrap_or_else(|| {
        let old = p.motions.iter().find(|m| m.role == MotionRole::Focus);
        old.map_or("focus".into(), |m| m.name.clone())
    });
    if (p.motions.iter()).any(|m| m.name == name && m.role != MotionRole::Focus) {
        return Err(bad(format!(
            "motion {name} is a zoom motion; choose another name for the focus motion"
        )));
    }
    let mut base = match &a.state {
        Some(s) => p.with_state(s)?,
        None => p.clone(),
    };
    base.motions.retain(|m| m.name != name);
    let zoom = (base.motions.iter())
        .find(|m| m.role == MotionRole::Zoom)
        .cloned();
    let zooms: Vec<Option<f64>> = match &zoom {
        Some(z) => zoom_places(z, &a.zoom)?,
        None if !a.zoom.is_empty() => return Err(bad("the project has no zoom motion".into())),
        None => vec![None],
    };
    let state = a.state.as_deref();
    let zoomed = |d: &Project, z: Option<f64>| match &zoom {
        Some(m) => {
            let name = m.name.clone();
            d.with_motions(&[MotionPos { name, at: z }], state)
        }
        None => Ok(d.clone()),
    };
    // 動かす前の系
    let start = |z: Option<f64>, at: Option<f64>| -> lensbench_core::Result<(Project, System)> {
        let mut d = zoomed(&base, z)?;
        d.object_distance = at;
        let s = open(&d)?;
        Ok((d, s))
    };

    // 入れられる動きかを、解く前に確かめる
    let mut motion = Motion {
        name,
        role: MotionRole::Focus,
        axis: MotionAxis::ObjectDistance,
        at: at.clone(),
        values: BTreeMap::new(),
        add: BTreeMap::new(),
        over: None,
        marks: Vec::new(),
    };
    fill(&mut motion, &names, &zoom, &zooms, &|_, _, _| 0.0);
    let with = |m: &Motion| -> Project {
        let mut d = base.clone();
        d.motions.push(m.clone());
        d
    };
    with(&motion).check_motions()?;

    let firsts = (zooms.iter())
        .map(|z| Ok(start(*z, at[0])?.1))
        .collect::<lensbench_core::Result<Vec<_>>>()?;
    let follows = |s: &System| {
        let p = Param::new(s.surfaces.len().saturating_sub(2), Kind::Thick);
        !(s.get_param(p)).is_ok_and(|t| s.with_params(&[(p, t)]).is_ok())
    };
    if firsts.iter().any(follows) {
        return Err(Error::Invalid(
            "the gap before the image plane is set by a solve or a pickup, so the image plane follows the focus; make it a fixed value".into(),
        ));
    }
    let mut image = Image {
        merit: a.merit,
        reference: a.reference,
        rings: a.rings,
        stopped_as_vignetted: a.stopped_as_vignetted,
        fields: None,
    };
    let place = |k: usize| match zooms[k] {
        Some(z) => format!("the zoom position {z}"),
        None => "the farthest object distance".to_string(),
    };
    notes.extend(image.keep_traced(&firsts, &place)?);
    if a.focus == FocusBy::Image && image.fields.as_ref().is_some_and(Vec::is_empty) {
        return Err(Error::Invalid(notes.pop().unwrap_or_default()));
    }
    let solver = Solver {
        a,
        image,
        free,
        tied,
        names,
    };

    // 動かす前の系（ズームの位置・物体距離ごと）と、ズームの位置ごとの間隔の下限
    let spots: Vec<(Option<f64>, Option<f64>)> = (zooms.iter())
        .flat_map(|z| at.iter().map(move |d| (*z, *d)))
        .collect();
    let starts = lensbench_core::par::map(&spots, |&(z, d)| start(z, d));
    lensbench_core::par::check_cancel()?;
    let wide: Vec<System> = match solver.free.len() {
        0 | 1 => Vec::new(),
        _ => (starts.iter().flatten()).map(|x| x.1.clone()).collect(),
    };
    let holds = (firsts.iter())
        .map(|s| solver.hold(s, &wide))
        .collect::<lensbench_core::Result<Vec<_>>>()?;

    // ズームの位置ごとに、遠い方から順に解く
    type Solved = (Vec<f64>, Vec<f64>, Vec<f64>);
    let rows: Vec<usize> = (0..zooms.len()).collect();
    let solve_row = |&j: &usize| -> lensbench_core::Result<Vec<Result<Solved, Error>>> {
        let mut out: Vec<Result<Solved, Error>> = Vec::new();
        // 解けた点の、横軸の数（物体距離の逆数）と動き
        let mut done: Vec<(f64, Vec<f64>)> = Vec::new();
        for (k, d) in at.iter().enumerate() {
            let x = d.map_or(0.0, |d| 1.0 / d);
            let from: Vec<f64> = match done.as_slice() {
                [] => vec![0.0; solver.free.len()],
                [(_, y)] => y.clone(),
                [.., (x0, y0), (x1, y1)] => (y0.iter().zip(y1))
                    .map(|(a, b)| b + (b - a) * (x - x1) / (x1 - x0))
                    .collect(),
            };
            let one = || -> lensbench_core::Result<Solved> {
                let (doc, s) = (starts[j * at.len() + k].as_ref()).map_err(Error::clone)?;
                let now = values(doc, &solver.names)?;
                let add = solver.all(&solver.solve(s, &holds[j], &from, &now)?);
                let movers = Movers::new(s, &solver.names)?;
                let t = movers.moved(&add)?;
                let want = (movers.ps.iter().map(|&p| t.get_param(p)))
                    .collect::<lensbench_core::Result<Vec<_>>>()?;
                Ok((add, now, want))
            };
            let r = one();
            lensbench_core::par::check_cancel()?;
            if let Ok((add, ..)) = &r {
                done.push((x, add[..solver.free.len()].to_vec()));
            }
            out.push(r);
        }
        Ok(out)
    };
    let rows = lensbench_core::par::map(&rows, solve_row)
        .into_iter()
        .collect::<lensbench_core::Result<Vec<_>>>()?;
    lensbench_core::par::check_cancel()?;

    // どれかのズームの位置で解けない物体距離は、表に入れない
    let good: Vec<usize> = (0..at.len())
        .filter(|&k| rows.iter().all(|r| r[k].is_ok()))
        .collect();
    let lost = (0..at.len()).find_map(|k| {
        (rows.iter().enumerate()).find_map(|(j, r)| Some((k, j, r[k].as_ref().err()?)))
    });
    if let Some((k, j, e)) = lost {
        let mut place = format!("object distance {}", text(at[k]));
        if let Some(z) = zooms[j] {
            place = format!("{place}, zoom position {z}");
        }
        if good.len() < 2 {
            return Err(e
                .clone()
                .map_message(|e| format!("not solved at {place}: {e}")));
        }
        notes.push(format!(
            "{} of {} object distances were not solved and were left out (the first at {place}: {e})",
            at.len() - good.len(),
            at.len(),
        ));
    }
    let skipped = at.len() - good.len();
    let at: Vec<Option<f64>> = good.iter().map(|&k| at[k]).collect();
    let rows: Vec<Vec<Solved>> = (rows.into_iter())
        .map(|r| {
            let r = r.into_iter().enumerate();
            r.filter(|(k, _)| good.contains(k))
                .filter_map(|(_, r)| r.ok())
                .collect()
        })
        .collect();
    motion.at = at.clone();
    let by_add = zoom.is_some();
    fill(&mut motion, &solver.names, &zoom, &zooms, &|n, j, k| {
        let (add, now, _) = &rows[j][k];
        tidy(if by_add { add[n] } else { now[n] + add[n] })
    });

    let doc = with(&motion);
    doc.check_motions()?;
    let system = |z: Option<f64>, d: Option<f64>| -> lensbench_core::Result<(Project, System)> {
        let mut pos = vec![MotionPos {
            name: motion.name.clone(),
            at: d,
        }];
        if let Some(m) = &zoom {
            pos.push(MotionPos {
                name: m.name.clone(),
                at: z,
            });
        }
        let d = doc.with_motions(&pos, state)?;
        let s = open(&d)?;
        Ok((d, s))
    };

    // カーブの点と、物体距離の真ん中・ズームの真ん中（後の方は注意だけ）
    let mut places: Vec<(usize, Option<f64>, Option<f64>, bool)> = Vec::new();
    for (j, z) in zooms.iter().enumerate() {
        for (k, d) in at.iter().enumerate() {
            places.push((j, *z, *d, true));
            if let Some(b) = at.get(k + 1) {
                let mid = middle(MotionAxis::ObjectDistance, *d, *b, 0.5);
                places.push((j, *z, mid, false));
            }
        }
    }
    let on_curve = places.len();
    // 位置ごとの、間隔の下限（ズームの真ん中では、両隣のどちらでも割っている分まで下げる）
    let mut limits: Vec<GapHold> = places.iter().map(|p| holds[p.0].clone()).collect();
    if let Some(m) = &zoom {
        for (j, w) in zooms.windows(2).enumerate() {
            let mut low = holds[j].clone();
            low.relax(&firsts[j + 1]);
            limits.extend(at.iter().map(|_| low.clone()));
            let z = middle(m.axis, w[0], w[1], 0.5);
            places.extend(at.iter().map(|d| (usize::MAX, z, *d, false)));
        }
    }
    let all: Vec<_> = places.iter().zip(&limits).collect();
    let seen = lensbench_core::par::map(&all, |&(&(_, z, d, in_table), low)| {
        let (doc, s) = system(z, d)?;
        let v = values(&doc, &solver.names)?;
        let short = low.short(&s, GAP_NOTE);
        let seen = Seen::new(&s, d, in_table, v, &solver.image, &firsts);
        Ok(Seen { short, ..seen })
    })
    .into_iter()
    .collect::<lensbench_core::Result<Vec<_>>>()?;
    lensbench_core::par::check_cancel()?;

    // 解いた値が、表から組んだ系で同じ所に入るか（1 つの間隔を分け合う量など）
    for (z, r) in zooms.iter().zip(&rows) {
        for (d, (_, _, want)) in at.iter().zip(r) {
            let (_, s) = system(*z, *d)?;
            for (n, want) in solver.names.iter().zip(want) {
                let x = s.get_param(s.param(n)?)?;
                if (x - want).abs() > 1e-6 * want.abs().max(1.0) {
                    return Err(Error::Invalid(format!(
                        "{n} can't be solved together with the other quantities (they decide one value together)"
                    )));
                }
            }
        }
    }

    notes.extend(remarks(&places, &seen, a, &firsts[0]));
    let mut curves: Vec<FocusCurve> = (zooms.iter())
        .map(|z| FocusCurve {
            zoom: *z,
            points: Vec::new(),
        })
        .collect();
    let mut first: Option<(f64, f64)> = None;
    for ((j, ..), s) in places.iter().zip(seen).take(on_curve) {
        let list = &mut curves[*j].points;
        if list.is_empty() {
            first = s.scale.zip(s.height);
        }
        let mut p = s.point;
        if let (Some((s0, h)), Some(s)) = (first, s.scale) {
            // 射影方式は状態で変わらない
            p.half_angle = (h > 0.0)
                .then(|| firsts[0].projection.angle(h / s))
                .flatten()
                .map(f64::to_degrees);
            p.breathing = Some(s / s0 - 1.0);
        }
        list.push(p);
    }
    let zoom_spread = match by_add {
        true => (solver.names.iter().enumerate())
            .map(|(n, name)| {
                let most = (0..at.len())
                    .map(|k| {
                        let v = rows.iter().map(|r| r[k].0[n]);
                        let (lo, hi) =
                            v.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
                        hi - lo
                    })
                    .fold(0.0, f64::max);
                (name.clone(), most)
            })
            .collect(),
        false => BTreeMap::new(),
    };
    Ok(FocusView {
        motion,
        moved: solver.names,
        zoom: zoom.map(|z| z.name),
        curves,
        spot_unit: System::common_image_unit(&firsts),
        zoom_spread,
        notes,
        skipped,
    })
}

/// 動かす量の名前（別々に解く量、比で動かす量の順）
fn moved_names(
    p: &Project,
    a: &FocusParams,
    free: &[VarDef],
) -> lensbench_core::Result<Vec<String>> {
    if free.is_empty() {
        let mut groups = Vec::new();
        group_shifts(&p.blocks, &mut groups);
        return Err(bad(match groups.is_empty() {
            true => "write what moves for focusing (vars, such as A3.t)".into(),
            false => format!(
                "write what moves for focusing (vars): {}",
                groups.join(", ")
            ),
        }));
    }
    if a.focus == FocusBy::Paraxial && free.len() > 1 {
        return Err(bad(
            "the paraxial focus decides only one value; link the others to the first by a ratio, or focus by the image".into(),
        ));
    }
    let names: Vec<String> = (free.iter().map(|d| d.name.clone()))
        .chain(a.linked.iter().map(|l| l.name.clone()))
        .collect();
    if let Some(n) = (0..names.len()).find(|&i| names[..i].contains(&names[i])) {
        return Err(bad(format!("{} is written twice", names[n])));
    }
    if a.linked.iter().any(|l| !l.ratio.is_finite()) {
        return Err(bad("the ratio must be a finite number".into()));
    }
    Ok(names)
}

/// 名前のある群の移動の住所を out に足す
fn group_shifts(blocks: &[Block], out: &mut Vec<String>) {
    for b in blocks {
        if let Block::Group { id, blocks, .. } = b {
            if !id.is_empty() {
                out.push(format!("{id}.shift"));
            }
            group_shifts(blocks, out);
        }
    }
}

/// 文書 d の量 names の値
fn values(d: &Project, names: &[String]) -> lensbench_core::Result<Vec<f64>> {
    (names.iter())
        .map(|n| {
            let at: ValueAt = n.parse().map_err(Error::Invalid)?;
            (value_of(d, &at).ok().flatten())
                .and_then(|v| v.as_f64())
                .ok_or_else(|| {
                    bad(format!(
                        "{n} is not a value of the project that can be solved"
                    ))
                })
        })
        .collect()
}

/// 解くズームの位置（表の順）: 書いた位置と、範囲の両端
fn zoom_places(z: &Motion, given: &[f64]) -> lensbench_core::Result<Vec<Option<f64>>> {
    if given.is_empty() {
        return Ok(z.at.clone());
    }
    let ends = z.ends();
    let mut out: Vec<Option<f64>> = given.iter().map(|x| Some(*x)).collect();
    for x in &out {
        z.values_at(*x)
            .map_err(|e| bad(format!("motion {}: {e}", z.name)))?;
    }
    for e in ends {
        if !out.contains(&e) {
            out.push(e);
        }
    }
    let key = |v: &Option<f64>| crate::motion::order(z.axis, *v);
    out.sort_by(|a, b| key(a).total_cmp(&key(b)));
    out.dedup();
    if key(&ends[0]) > key(&ends[1]) {
        out.reverse();
    }
    Ok(out)
}

/// 動き m の表を、量 n・ズームの位置 j・物体距離 k の値 value で埋める。ズームがあれば足す量の表、無ければ値の表
fn fill(
    m: &mut Motion,
    names: &[String],
    zoom: &Option<Motion>,
    zooms: &[Option<f64>],
    value: &dyn Fn(usize, usize, usize) -> f64,
) {
    let n = m.at.len();
    match zoom {
        Some(z) => {
            m.over = Some(MotionOver {
                motion: z.name.clone(),
                at: zooms.to_vec(),
            });
            m.add = (names.iter().enumerate())
                .map(|(i, name)| {
                    let row = |j| (0..n).map(|k| value(i, j, k)).collect();
                    let rows = (0..zooms.len()).map(row).collect();
                    (name.clone(), MotionAdd::Table(rows))
                })
                .collect();
        }
        None => {
            m.values = (names.iter().enumerate())
                .map(|(i, name)| (name.clone(), (0..n).map(|k| Some(value(i, 0, k))).collect()))
                .collect();
        }
    }
}

/// 1 つの位置の系から読んだ物
struct Seen {
    point: FocusPoint,
    /// 同じ評価関数の、一番よい像面での値
    best: Option<f64>,
    /// 物体側の画角の正接 1 あたりの近軸像高 [mm]（無限遠なら焦点距離）
    scale: Option<f64>,
    /// 最大の視野の近軸像高 [mm]
    height: Option<f64>,
    /// 近軸の絞りの半径 [mm]
    stop: f64,
    /// 負になった厚み
    crossed: Option<(usize, f64)>,
    /// 下限より狭い間隔（前の面, 間隔）
    short: Option<(usize, f64)>,
}

impl Seen {
    fn new(
        s: &System,
        at: Option<f64>,
        in_table: bool,
        values: Vec<f64>,
        image: &Image,
        firsts: &[System],
    ) -> Seen {
        let ok = |x: f64| x.is_finite().then_some(x);
        let p = s.paraxial();
        let focus = image.focus(s).ok().flatten();
        let per_unit = p.chief_parimage_per_unit;
        let (illumination, wfno) = match in_table {
            true => (corner(s), ok(ParaxQ::Wfno.value(s))),
            false => (None, None),
        };
        Seen {
            point: FocusPoint {
                at,
                in_table,
                values,
                pmag: at.and_then(|_| ok(p.pmag)),
                efl: if s.afocal { None } else { ok(p.efl) },
                half_angle: None,
                breathing: None,
                total_track: ok(ParaxQ::Totr.value(s)),
                wfno,
                illumination,
                merit: focus
                    .map(|f| f.merit)
                    .or_else(|| image.merit(s).ok())
                    .and_then(ok),
                defocus: focus.and_then(|f| ok(f.shift)),
            },
            best: focus.and_then(|f| ok(f.best)),
            scale: ok((per_unit / p.chief.1[0]).abs()).filter(|x| *x > 0.0),
            height: ok(if s.projection.is_tan() {
                (per_unit * lensbench_core::seidel::chief_scale(s)).abs()
            } else {
                lensbench_core::report::system_data(s).pimh
            }),
            stop: p.stop_radius,
            crossed: crossed(s, firsts),
            short: None,
        }
    }
}

/// 最大の視野の周辺光量（主波長。ケラレ係数は面の開口に置き換える）
fn corner(s: &System) -> Option<f64> {
    let size = |i: usize| s.fields[i].x.hypot(s.fields[i].y);
    let far = (0..s.fields.len()).max_by(|&a, &b| size(a).total_cmp(&size(b)))?;
    if size(far) <= 0.0 {
        return None;
    }
    let s = illum::replace_vignetting(s).ok()?;
    illum::relative_illumination(&s, FieldSel::Index(far), s.primary, illum::RIM_POINTS)
        .ok()
        .filter(|x| x.is_finite())
}

/// 点を見た注意
fn remarks(
    places: &[(usize, Option<f64>, Option<f64>, bool)],
    seen: &[Seen],
    a: &FocusParams,
    first: &System,
) -> Vec<String> {
    let (mut notes, merit) = (Vec::new(), a.merit);
    let place = |i: usize| {
        let (_, z, d, _) = places[i];
        let d = format!("object distance {}", text(d));
        match z {
            Some(z) => format!("{d}, zoom position {}", text(Some(z))),
            None => d,
        }
    };
    let deepest = (0..seen.len())
        .filter_map(|i| seen[i].crossed.map(|(k, t)| (i, k, t)))
        .min_by(|a, b| a.2.total_cmp(&b.2));
    if let Some((i, k, t)) = deepest {
        notes.push(format!(
            "at {}, the thickness after surface {k} is negative ({t:.4} mm), so the elements overlap (limit the range of the values, or stop at a farther object)",
            place(i)
        ));
    }
    // 重なる（負の）所は、上で知らせた
    let low = (0..seen.len())
        .filter_map(|i| Some((i, seen[i].short?)))
        .min_by(|a, b| a.1 .1.total_cmp(&b.1 .1));
    if let Some((i, (from, t))) = low.filter(|_| deepest.is_none()) {
        notes.push(format!(
            "at {}, the gap after surface {from} is {t:.4} mm at its narrowest, less than the limit {} mm (add more points to the table)",
            place(i),
            a.min_gap
        ));
    }
    // 点の間で、一番よい像面よりどれだけ悪いか
    let limit = match merit {
        ImageMerit::Spot => BETWEEN,
        _ => 10.0 * small(merit),
    };
    let worst = (0..seen.len())
        .filter(|&i| !places[i].3)
        .filter_map(|i| {
            let (m, b) = (seen[i].point.merit?, seen[i].best?);
            (m - b > limit).then_some((i, m, b))
        })
        .max_by(|a, b| (a.1 - a.2).total_cmp(&(b.1 - b.2)));
    if let Some((i, m, b)) = worst {
        let more = match places[i].0 == usize::MAX {
            true => "add more zoom positions",
            false => "add more object distances",
        };
        notes.push(format!(
            "at {}, between two points of the table: the {} is {m:.3e}, but {b:.3e} at the best focus ({more})",
            place(i),
            merit.as_str()
        ));
    }
    let lost: Vec<usize> = (0..seen.len())
        .filter(|&i| seen[i].point.merit.is_none())
        .collect();
    if let Some(i) = lost.first() {
        notes.push(format!(
            "the image can't be evaluated at {} positions (the first at {})",
            lost.len(),
            place(*i)
        ));
    }
    // 実物のフォーカスでは絞りの径は変わらない
    let stops = (seen.iter().zip(places))
        .filter(|(_, p)| p.0 == 0)
        .map(|(s, _)| s.stop);
    let (lo, hi) = stops.fold((f64::MAX, f64::MIN), |(a, b): (f64, f64), x| {
        (a.min(x), b.max(x))
    });
    if first.aperture.0 != ApertureKind::Float && hi > lo * (1.0 + 1e-3) {
        notes.push(format!(
            "the stop radius changes from {lo:.4} to {hi:.4} mm with the focus, because the aperture is not given by the stop size; choose the aperture type Float by stop size (float) to keep the stop as in a real lens"
        ));
    }
    notes
}
