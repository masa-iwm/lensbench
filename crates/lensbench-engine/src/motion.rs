//! 状態から動き（プロジェクトの `motions`、[`lensbench_project::motions`]）の表を作る（CLI の `motion`・serve の
//! `motion_from_states`・Python）。
//!
//! 状態の値をつなぐだけでは間でピントが外れるので、状態の間に点を足し、群の移動か間隔を直して表にする。点ごとに、状態の値を
//! 補間した値（表を当てるときと同じ補間）から始めて、次の 2 つを満たす一番小さい直し（量ごとに、状態の間で動く幅を単位にした
//! 二乗和が最小）を求める:
//!
//! - 焦点距離か近軸倍率が、点の位置の値になる（横軸がそれのとき）
//! - 像が一番よくなる像面までのずれ（[`Focus::shift`]）が、状態のずれを補間した値になる。状態でピントが合っていれば 0
//!
//! 直しは補間の値の近くに留まるので、動かす量が条件より多い系（3 群以上のズームなど）でも別の解へとばず、状態の点では
//! 状態の値そのものになる。解かない量は補間の値のまま。作った表は文書に入れず、返すだけ

use std::collections::BTreeMap;

use lensbench_core::error::{code, Error};
use lensbench_core::param::{Kind, Param};
use lensbench_core::pchip::Pchip;
use lensbench_core::text::fmt_sig;
use lensbench_core::System;
use lensbench_design::dls_spec::{fill_ranges, ImageMerit, Reference, VarSpec};
use lensbench_optim::{ParaxQ, Problem, Var};
use lensbench_project::motions::{Motion, MotionAxis, MotionMark, MotionPos, MotionRole};
use lensbench_project::open::Source;
use lensbench_project::value_at::ValueAt;
use lensbench_project::Project;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::load::SysSpec;

/// 状態の間に足す点の数の既定
pub const STEPS: usize = 10;

/// 像の評価関数がこの比を超えて悪ければ注意する
const WORSE: f64 = 1.2;

/// ピントの残りの許し [mm]
pub(crate) const FOCUS_TOL: f64 = 1e-6;

/// 焦点距離・倍率の残りの許し（比）
const SIZE_TOL: f64 = 1e-9;

/// 1 点の反復の上限
const ITERS: usize = 40;

/// 状態から動きを作る設定
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct MotionParams {
    /// 動きの名前（省くと役の名前 `zoom`・`focus`。文書に同じ名前の動きがあれば置き換える前提で作る）
    pub name: Option<String>,
    /// 役（省くと、物体距離が状態ごとに全部違えば focus、ほかは zoom）
    pub role: Option<MotionRole>,
    /// 位置の数の意味（省くと、focus は object_distance、zoom は物体が有限なら pmag、無限遠なら efl）
    pub axis: Option<MotionAxis>,
    /// 使う状態（2 つ以上。省くと全部）
    pub states: Vec<String>,
    /// 状態の間で解く量（"G2.shift"、範囲は "G2.shift=-5:20" か {"name", "lo", "hi"}）。省くと、状態で違う群の移動
    /// （無ければ間隔）
    pub vars: Vec<VarSpec>,
    /// 隣り合う状態の間に足す点の数
    pub steps: usize,
    /// 間の点を解く（false なら状態の値の補間だけ）
    pub solve: bool,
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

impl Default for MotionParams {
    fn default() -> Self {
        let z = lensbench_design::dls_spec::ZoomParams::default();
        MotionParams {
            name: None,
            role: None,
            axis: None,
            states: Vec::new(),
            vars: Vec::new(),
            steps: STEPS,
            solve: true,
            merit: z.merit,
            reference: z.reference,
            rings: z.rings,
            stopped_as_vignetted: z.stopped_as_vignetted,
        }
    }
}

/// 作った動きと、表の点ごとの像
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotionView {
    /// 作った動き（`motions` に入れる形）
    pub motion: Motion,
    /// 状態の間で解いた量の住所（解かなければ空）
    pub solved: Vec<String>,
    /// 表の点と、点の真ん中の像
    pub points: Vec<MotionPoint>,
    /// 注意（解けなかった点、状態の値のピント、点の間で悪くなる所など）
    pub notes: Vec<String>,
}

/// 表の点か、点の真ん中
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotionPoint {
    /// 位置（null は無限遠）
    pub at: Option<f64>,
    /// 状態の名前（状態の点だけ）
    pub state: Option<String>,
    /// 表の点（false は点の真ん中の、補間の確かめ）
    pub in_table: bool,
    /// 焦点距離 [mm]（決まらなければ null）
    pub efl: Option<f64>,
    /// 像の評価関数の値（評価できなければ null）
    pub merit: Option<f64>,
    /// 像が一番よくなる像面までのずれ [mm]（正は後ろ。測れなければ null）
    pub defocus: Option<f64>,
}

pub(crate) fn bad(m: String) -> Error {
    Error::Invalid(m).with_code(code::BAD_ARGUMENT)
}

/// 解く量にできるパラメータか（ソルブ・ピックアップで決まる間隔は、計算が断る）
pub(crate) fn movable(systems: &[System], name: &str) -> bool {
    systems.iter().all(|s| {
        let kept = |p| s.with_params(&[(p, s.get_param(p)?)]);
        s.param(name).and_then(kept).is_ok()
    })
}

/// 位置・値を、書いて読みやすい桁に（相対 1e-10）
pub(crate) fn tidy(x: f64) -> f64 {
    format!("{x:.10e}").parse().unwrap_or(x)
}

/// 状態の間の割合 f の位置（表の補間の横軸で等間隔）
pub(crate) fn middle(axis: MotionAxis, a: Option<f64>, b: Option<f64>, f: f64) -> Option<f64> {
    match axis {
        MotionAxis::ObjectDistance => {
            let inv = |v: Option<f64>| v.map_or(0.0, |x| 1.0 / x);
            let x = inv(a) + (inv(b) - inv(a)) * f;
            (x != 0.0).then(|| 1.0 / x)
        }
        MotionAxis::Free => Some(a? + (b? - a?) * f),
        MotionAxis::Efl | MotionAxis::Pmag => {
            let (a, b) = (a?, b?);
            Some(a * (b / a).powf(f))
        }
    }
}

/// 並べ替えに使う、位置の横軸の数
pub(crate) fn order(axis: MotionAxis, v: Option<f64>) -> f64 {
    match (axis, v) {
        (MotionAxis::ObjectDistance, v) => v.map_or(0.0, |x| 1.0 / x),
        (_, v) => v.unwrap_or(f64::NAN),
    }
}

/// 名前・役・横軸と、状態の位置
struct Plan {
    name: String,
    role: MotionRole,
    axis: MotionAxis,
}

/// 省いた名前・役・横軸を、状態を当てた文書 docs と系 systems から決める
fn plan(a: &MotionParams, docs: &[Project], systems: &[System]) -> Plan {
    let distance: Vec<f64> = (docs.iter())
        .map(|d| order(MotionAxis::ObjectDistance, d.object_distance))
        .collect();
    let all_differ = (0..distance.len()).all(|i| !distance[..i].contains(&distance[i]));
    let finite = (systems.iter()).all(|s| s.surfaces.first().is_some_and(|o| o.t.is_finite()));
    let role = a.role.unwrap_or(match a.axis {
        Some(MotionAxis::ObjectDistance) => MotionRole::Focus,
        None if all_differ => MotionRole::Focus,
        _ => MotionRole::Zoom,
    });
    let axis = a.axis.unwrap_or(match role {
        MotionRole::Focus => MotionAxis::ObjectDistance,
        MotionRole::Zoom if finite => MotionAxis::Pmag,
        MotionRole::Zoom => MotionAxis::Efl,
    });
    let name = a.name.clone().unwrap_or_else(|| {
        match role {
            MotionRole::Zoom => "zoom",
            MotionRole::Focus => "focus",
        }
        .into()
    });
    Plan { name, role, axis }
}

/// 状態の位置（系 s・文書 d、k は並びの番号）
fn position(axis: MotionAxis, k: usize, d: &Project, s: &System) -> Result<Option<f64>, String> {
    let q = match axis {
        MotionAxis::ObjectDistance => return Ok(d.object_distance),
        MotionAxis::Free => return Ok(Some(k as f64)),
        MotionAxis::Efl if s.afocal => {
            return Err("it is afocal, so it has no focal length (choose another axis)".into())
        }
        MotionAxis::Efl => ParaxQ::Efl,
        MotionAxis::Pmag => ParaxQ::Pmag,
    };
    let v = q.value(s);
    match v.is_finite() && v != 0.0 {
        true => Ok(Some(tidy(v))),
        false => Err(format!("the {} can't be a position: {v}", q.name())),
    }
}

/// 読んだプロジェクト src の状態から動きを作る。c は系の読み方（状態の指定は使わない）。文書は変えない
pub fn motion_from_states(
    src: &Source,
    c: &SysSpec,
    a: &MotionParams,
) -> lensbench_core::Result<MotionView> {
    let p = (src.project()).ok_or_else(|| bad("motions are only for project files".into()))?;
    let mut spec = c.open_spec();
    (spec.state, spec.at) = (None, &[]);
    let open = |d: &Project| -> lensbench_core::Result<System> {
        let s = (src.with_project(d.clone())).ok_or_else(|| bad("not a project file".into()))?;
        lensbench_core::par::check_cancel()?;
        Ok(s.open(&spec)?.system)
    };
    let mut names: Vec<String> = match a.states.is_empty() {
        true => p.states.iter().map(|s| s.name.clone()).collect(),
        false => a.states.clone(),
    };
    if names.len() < 2 {
        return Err(bad("a motion needs 2 or more states".into()));
    }
    if let Some(n) = (0..names.len()).find(|&i| names[..i].contains(&names[i])) {
        return Err(bad(format!("state {} is written twice", names[n])));
    }
    if a.rings == 0 {
        return Err(bad("rings must be 1 or more".into()));
    }
    let docs = (names.iter())
        .map(|n| p.with_state(n))
        .collect::<lensbench_core::Result<Vec<_>>>()?;
    let mut systems = (docs.iter().zip(&names))
        .map(|(d, n)| open(d).map_err(|e| e.map_message(|e| format!("state {n}: {e}"))))
        .collect::<lensbench_core::Result<Vec<_>>>()?;
    let plan = plan(a, &docs, &systems);
    let axis = plan.axis;
    let mut at = Vec::new();
    for (k, n) in names.iter().enumerate() {
        at.push(
            position(axis, k, &docs[k], &systems[k])
                .map_err(|e| Error::Invalid(format!("state {n}: {e}")))?,
        );
    }
    // 位置の順に並べる
    let mut by: Vec<usize> = (0..names.len()).collect();
    by.sort_by(|&i, &j| order(axis, at[i]).total_cmp(&order(axis, at[j])));
    if axis == MotionAxis::ObjectDistance {
        // 遠い方から
        by.sort_by(|&i, &j| {
            order(axis, at[i])
                .abs()
                .total_cmp(&order(axis, at[j]).abs())
        });
    }
    for w in by.windows(2) {
        let (i, j) = (w[0], w[1]);
        let (x, y) = (order(axis, at[i]), order(axis, at[j]));
        if (x - y).abs() <= 1e-9 * x.abs().max(y.abs()) {
            return Err(Error::Invalid(format!(
                "states {} and {} are at the same position ({}); choose the states or another axis",
                names[i],
                names[j],
                at[i].map_or("∞".into(), |x| x.to_string())
            )));
        }
    }
    names = by.iter().map(|&i| names[i].clone()).collect();
    systems = by.iter().map(|&i| systems[i].clone()).collect();
    at = by.iter().map(|&i| at[i]).collect();

    let mut notes = Vec::new();
    let mut diff = src.state_diff(&spec, &names)?;
    if axis == MotionAxis::ObjectDistance {
        diff.values.remove("object_distance");
    }
    // ほかの動きが持ち、使う状態の間で変わらない量は、その動きに任せる（基本とだけ違っても、この動きの量ではない）
    let others: Vec<&str> = (p.motions.iter())
        .filter(|m| m.name != plan.name && m.role != plan.role)
        .flat_map(|m| m.moves())
        .collect();
    let (kept, left) = (std::mem::take(&mut diff.values).into_iter())
        .partition(|(k, v)| !others.contains(&k.as_str()) || v.iter().any(|x| *x != v[0]));
    diff.values = kept;
    let left: BTreeMap<String, Vec<Option<f64>>> = left;
    diff.base_only.extend(left.into_keys());
    if !diff.stuck.is_empty() {
        return Err(Error::Invalid(format!(
            "{} differ between the states but can't change smoothly",
            diff.stuck.join(", ")
        )));
    }
    if !diff.base_only.is_empty() {
        notes.push(format!(
            "{} are the same in these states but not in the base: choose one of the states when using the motion",
            diff.base_only.join(", ")
        ));
    }
    // 状態だけを点にした動き。解かない量は、間でもこの補間の値にする
    let rough = Motion {
        name: plan.name,
        role: plan.role,
        axis,
        at: at.clone(),
        values: diff.values,
        add: BTreeMap::new(),
        over: None,
        marks: (names.iter().zip(&at))
            .map(|(n, at)| MotionMark {
                at: *at,
                state: n.clone(),
            })
            .collect(),
    };
    let mut made = Making {
        p,
        open: &open,
        motion: rough,
        notes,
    };
    let vars = match a.solve && a.steps > 0 {
        true => made.vars(a, c, &names, &systems)?,
        false => Vec::new(),
    };
    made.check()?;
    let image = made.image(a, &names, &systems)?;
    let solved = made.solve(a.steps, &vars, &systems, &image)?;
    let points = made.points(&image, &systems)?;
    let held = systems.first().and_then(|s| held_note(s, &made.motion));
    made.notes.extend(held);
    Ok(MotionView {
        motion: made.motion,
        solved,
        points,
        notes: made.notes,
    })
}

/// 像の測り方
pub(crate) struct Image {
    pub merit: ImageMerit,
    pub reference: Reference,
    pub rings: usize,
    pub stopped_as_vignetted: bool,
    /// 使う視野（0 始まり。None は全部）
    pub fields: Option<Vec<usize>>,
}

/// ピント
#[derive(Clone, Copy)]
pub(crate) struct Focus {
    /// 像の評価関数の値
    pub merit: f64,
    /// 一番よくなる像面での値
    pub best: f64,
    /// そこまでの像面のずれ [mm]
    pub shift: f64,
}

impl Image {
    /// 系 s の像の項だけの問題（変数なし）
    pub(crate) fn problem(&self, s: &System) -> Problem {
        let mut p = Problem::single(s.clone());
        p.stopped_as_vignetted = self.stopped_as_vignetted;
        p.add_default(self.merit.into(), self.rings, self.reference.into());
        if let Some(f) = &self.fields {
            // 重みのある視野の順に並んでいる
            let on: Vec<usize> = (0..s.fields.len())
                .filter(|&i| s.fields[i].w > 0.0)
                .collect();
            let mut k = 0;
            p.terms.retain(|_| {
                k += 1;
                on.get(k - 1).is_some_and(|i| f.contains(i))
            });
        }
        p
    }

    /// 系 s の像の評価関数の値
    pub(crate) fn merit(&self, s: &System) -> lensbench_core::Result<f64> {
        self.problem(s).merit(&[])
    }

    /// 使う視野を、どの系でも評価できる物に絞る。絞ったときの理由（what は評価できない系の名前）を返す
    pub(crate) fn keep_traced(
        &mut self,
        systems: &[System],
        what: &dyn Fn(usize) -> String,
    ) -> lensbench_core::Result<Option<String>> {
        let first = |image: &Image| {
            (systems.iter().enumerate()).find_map(|(k, s)| Some((k, image.merit(s).err()?)))
        };
        let Some((k, e)) = first(self) else {
            return Ok(None);
        };
        lensbench_core::par::check_cancel()?;
        let n = systems.iter().map(|s| s.fields.len()).min().unwrap_or(0);
        let mut good = Vec::new();
        for i in 0..n {
            self.fields = Some(vec![i]);
            if first(self).is_none() {
                good.push(i);
            }
        }
        let list: Vec<String> = good.iter().map(|i| (i + 1).to_string()).collect();
        let name = what(k);
        let note = match good.is_empty() {
            true => format!("{name}: the image can't be evaluated, so the focus is not held: {e}"),
            false => format!(
                "only the fields {} are used for the focus, since not every field can be traced in {name} (try ray aiming): {e}",
                list.join(", ")
            ),
        };
        self.fields = Some(good);
        Ok(Some(note))
    }

    /// 系 s のピント。光線ごとの残差は像面のずれの 1 次式（スポットは厳密に、波面はほぼ）なので、残差とその微分の
    /// 最小二乗で決まる。像面をずらした系の評価関数の値どうしは比べない（視野を像高で書いた系では、像面をずらすと
    /// 光線が動き、けられる光線の数が変わって値が跳ぶ）。像面の前の間隔をソルブが決めるなど、ずらせない系は None
    pub(crate) fn focus(&self, s: &System) -> lensbench_core::Result<Option<Focus>> {
        let mut problem = self.problem(s);
        let p = Param::new(s.surfaces.len().saturating_sub(2), Kind::Thick);
        let Ok(t) = s.get_param(p) else {
            return Ok(None);
        };
        if s.with_params_fast(&[(p, t)]).is_err() {
            return Ok(None);
        }
        problem.vars.push(Var::new(p));
        // 差分は、けられの境目の光線で跳ぶ
        problem.analytic_min = 0;
        let (r, j) = problem.jacobian(&[t])?;
        let merit = problem.merit_of(&r);
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
        let (rr, rj, jj) = (dot(&r, &r), dot(&r, &j), dot(&j, &j));
        if jj.is_nan() || jj <= 0.0 {
            return Ok(None);
        }
        // 残差の二乗の和のうち、像面のずれで消える割合
        let gain = if rr > 0.0 { rj * rj / (rr * jj) } else { 0.0 };
        Ok(Some(Focus {
            merit,
            best: merit * (1.0 - gain).max(0.0).sqrt(),
            // 光の進む向きで書く（鏡で折り返しても、正は後ろ）
            shift: -rj / jj * s.light_after(p.index()),
        }))
    }
}

/// 範囲を書いていない変数に、プロジェクト p の `ranges` の範囲を入れる。返すのは注意
pub(crate) fn with_ranges(
    p: &Project,
    c: &SysSpec,
    vars: &mut [VarSpec],
    states: &[Option<String>],
) -> lensbench_core::Result<Vec<String>> {
    let ranged = p.with_stage_ranges(|| lensbench_project::Registered::load(&c.lens_catalog))?;
    Ok(fill_ranges(vars, Some(&ranged), states))
}

/// 作っている途中の動き
struct Making<'a> {
    p: &'a Project,
    open: &'a (dyn Fn(&Project) -> lensbench_core::Result<System> + Sync),
    motion: Motion,
    notes: Vec<String>,
}

/// 間の点で合わせる条件
struct Goal {
    /// 近軸量と、その値
    size: Option<(ParaxQ, f64)>,
    /// ピントのずれ [mm]
    shift: Option<f64>,
}

/// 直した点: 量ごとの、表の値に足す分と、面の表の値
struct Fixed {
    add: Vec<f64>,
    x: Vec<f64>,
}

impl Making<'_> {
    /// 動きを入れた文書（同じ名前の動きは置き換える）
    fn doc(&self) -> Project {
        let mut d = self.p.clone();
        d.motions.retain(|m| m.name != self.motion.name);
        d.motions.push(self.motion.clone());
        d
    }

    /// 文書に入れられる動きか（名前・役の重なり、ほかの動きと取り合う量など）
    fn check(&self) -> lensbench_core::Result<()> {
        self.doc().check_motions()
    }

    /// 位置 at の系
    fn system(&self, doc: &Project, at: Option<f64>) -> lensbench_core::Result<System> {
        let name = self.motion.name.clone();
        // 表に入れない量（状態の間で同じで、基本とは違う量）は、状態の値で
        let first = &self.motion.marks[0].state;
        (self.open)(&(doc.with_state(first)?).with_motions(&[MotionPos { name, at }], Some(first))?)
    }

    /// 間で解く量。指定が無ければ、状態で違う群の移動（無ければ間隔）
    fn vars(
        &mut self,
        a: &MotionParams,
        c: &SysSpec,
        names: &[String],
        systems: &[System],
    ) -> lensbench_core::Result<Vec<VarSpec>> {
        let mut vars = a.vars.clone();
        if vars.is_empty() {
            let of = |item: &str| -> Vec<VarSpec> {
                (self.motion.values.iter())
                    .filter(|(k, v)| {
                        let named = matches!(k.parse(), Ok(ValueAt::Item(i)) if i.item == item);
                        named && v.iter().any(|x| *x != v[0]) && movable(systems, k)
                    })
                    .map(|(k, _)| VarSpec::Name(k.clone()))
                    .collect()
            };
            vars = of("shift");
            if vars.is_empty() {
                vars = of("t");
            }
            if vars.is_empty() {
                self.notes.push(
                    "no moved group or gap differs between the states, so the points between them are only interpolated"
                        .into(),
                );
            }
        }
        for v in &vars {
            let name = v.resolve(1)?.name;
            if self.motion.values.contains_key(&name) {
                continue;
            }
            // 状態で同じ量も、間では解いて動かせる
            let at: ValueAt = name.parse().map_err(Error::Invalid)?;
            let row = names
                .iter()
                .map(|n| {
                    // 面の欄・無いブロックは読めない
                    let v = lensbench_project::state_picks::value_of(&self.p.with_state(n)?, &at);
                    (v.ok().flatten().and_then(|v| v.as_f64()))
                        .map(Some)
                        .ok_or_else(|| {
                            bad(format!(
                                "{name} is not a value of the project that can be solved"
                            ))
                        })
                })
                .collect::<lensbench_core::Result<Vec<_>>>()?;
            self.motion.values.insert(name, row);
        }
        let states: Vec<Option<String>> = names.iter().cloned().map(Some).collect();
        (self.notes).extend(with_ranges(self.p, c, &mut vars, &states)?);
        Ok(vars)
    }

    /// 像の測り方。どの状態でも評価できる視野だけを使う
    fn image(
        &mut self,
        a: &MotionParams,
        names: &[String],
        systems: &[System],
    ) -> lensbench_core::Result<Image> {
        let mut image = Image {
            merit: a.merit,
            reference: a.reference,
            rings: a.rings,
            stopped_as_vignetted: a.stopped_as_vignetted,
            fields: None,
        };
        let what = |k: usize| format!("state {}", names[k]);
        self.notes.extend(image.keep_traced(systems, &what)?);
        Ok(image)
    }

    /// 状態の間の点を足す。vars があれば直し、無ければ補間の値のまま。直した量の名前を返す
    fn solve(
        &mut self,
        steps: usize,
        vars: &[VarSpec],
        systems: &[System],
        image: &Image,
    ) -> lensbench_core::Result<Vec<String>> {
        let states: Vec<Option<Focus>> =
            lensbench_core::par::map(systems, |s| image.focus(s).ok().flatten());
        lensbench_core::par::check_cancel()?;
        let unit = image.merit.as_str();
        for (m, f) in self.motion.marks.iter().zip(&states) {
            let Some(f) =
                f.filter(|f| f.merit > f.best * WORSE && f.merit - f.best > small(image.merit))
            else {
                continue;
            };
            self.notes.push(format!(
                "state {} is out of focus: the {unit} is {:.3e}, but {:.3e} with the image plane moved by {:.4} mm (the motion keeps the values of the state)",
                m.state, f.merit, f.best, f.shift
            ));
        }
        if vars.is_empty() {
            return Ok(Vec::new());
        }
        let defs =
            (vars.iter().map(|v| v.resolve(1))).collect::<lensbench_core::Result<Vec<_>>>()?;
        let vars: Vec<String> = defs.iter().map(|d| d.name.clone()).collect();
        let (axis, at) = (self.motion.axis, self.motion.at.clone());
        let mut size = match axis {
            MotionAxis::Efl => Some(ParaxQ::Efl),
            MotionAxis::Pmag => Some(ParaxQ::Pmag),
            MotionAxis::ObjectDistance | MotionAxis::Free => None,
        };
        // ピントのずれは、状態の値を表と同じ横軸で補間する
        let shifts: Option<Vec<f64>> = states.iter().map(|f| f.map(|f| f.shift)).collect();
        let shift = shifts.and_then(|y| {
            let mut v: Vec<(f64, f64)> = at.iter().map(|a| scaled(axis, *a)).zip(y).collect();
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (x, y) = v.into_iter().unzip();
            Pchip::new(x, y)
        });
        if size.is_some() && shift.is_some() && vars.len() == 1 {
            self.notes.push(format!(
                "only {} moves between the states, so the focus is held but not the {} (solve 2 or more values to hold both)",
                vars[0],
                size.map_or("", |q| q.name())
            ));
            size = None;
        }
        if size.is_none() && shift.is_none() {
            self.notes.push(
                "there is nothing to hold between the states, so the points are only interpolated"
                    .into(),
            );
            return Ok(Vec::new());
        }

        let mut places = Vec::new();
        for (k, w) in at.windows(2).enumerate() {
            for j in 1..=steps {
                let f = j as f64 / (steps + 1) as f64;
                places.push((k, middle(axis, w[0], w[1], f).map(tidy)));
            }
        }
        // 量ごとの、状態の間で動く幅（直しの大きさの単位）
        let span: Vec<f64> = (vars.iter())
            .map(|v| {
                let v = self.motion.values[v].iter().flatten();
                let (lo, hi) = v.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
                hi - lo
            })
            .collect();
        let widest = span.iter().fold(0.0_f64, |a, b| a.max(*b));
        let span: Vec<f64> = (span.iter())
            .map(|s| {
                if widest > 0.0 {
                    s.max(0.01 * widest)
                } else {
                    1.0
                }
            })
            .collect();
        let doc = self.doc();
        let fixed = lensbench_core::par::map(&places, |&(_, at)| {
            let s = self.system(&doc, at)?;
            let now = self.motion.values_at(at).map_err(Error::Invalid)?;
            let mut lim = Vec::new();
            for d in &defs {
                let x = now[&d.name].unwrap_or(f64::NAN);
                // 間隔は、範囲を書かなければ 0 より縮めない
                let gap = matches!(d.name.parse(), Ok(ValueAt::Item(i)) if i.item == "t");
                let lo = match d.lo == f64::NEG_INFINITY && gap && x >= 0.0 {
                    true => 0.0,
                    false => d.lo,
                };
                lim.push(((lo - x).min(0.0), (d.hi - x).max(0.0)));
            }
            let goal = Goal {
                size: size.zip(at),
                shift: shift.as_ref().and_then(|c| c.eval(scaled(axis, at))),
            };
            Ok(correct(&s, &vars, &span, &lim, &goal, image))
        });
        lensbench_core::par::check_cancel()?;

        let mut table: Vec<BTreeMap<String, Option<f64>>> = Vec::new();
        let mut rows: Vec<Option<f64>> = Vec::new();
        let mut got: Vec<(Option<f64>, Fixed)> = Vec::new();
        let mut lost: Vec<(Option<f64>, Error)> = Vec::new();
        let mut fixed = places.iter().zip(fixed).peekable();
        for (k, a) in at.iter().enumerate() {
            rows.push(*a);
            table.push(
                (self.motion.values.iter())
                    .map(|(n, v)| (n.clone(), v[k]))
                    .collect(),
            );
            while let Some((&(_, a), r)) = fixed.next_if(|(p, _)| p.0 == k) {
                let r: lensbench_core::Result<_> = r;
                match r.and_then(|r| r) {
                    Ok(f) => {
                        let mut v = self.motion.values_at(a).map_err(Error::Invalid)?;
                        for (n, d) in vars.iter().zip(&f.add) {
                            if let Some(Some(x)) = v.get_mut(n) {
                                *x += d;
                            }
                        }
                        table.push(v.into_iter().map(|(n, v)| (n, v.map(tidy))).collect());
                        rows.push(a);
                        got.push((a, f));
                    }
                    Err(e) => lost.push((a, e)),
                }
            }
        }
        if let Some((a, e)) = lost.first() {
            self.notes.push(format!(
                "{n} of {m} points between the states were not solved and were left out (the first at {at}: {e})",
                n = lost.len(),
                m = places.len(),
                at = text(*a),
            ));
        }
        let keys: Vec<String> = self.motion.values.keys().cloned().collect();
        self.motion.values = (keys.into_iter())
            .map(|k| {
                let v = table.iter().map(|t| t[&k]).collect();
                (k, v)
            })
            .collect();
        self.motion.at = rows;

        // 解いた値が、表から組んだ系で同じ所に入るか（1 つの間隔を分け合う量など）
        let doc = self.doc();
        for (at, f) in &got {
            let s = self.system(&doc, *at)?;
            for (n, want) in vars.iter().zip(&f.x) {
                let x = s.get_param(s.param(n)?)?;
                if (x - want).abs() > 1e-6 * want.abs().max(1.0) {
                    return Err(Error::Invalid(format!(
                        "{n} can't be solved together with the other quantities (they decide one value together)"
                    )));
                }
            }
        }
        Ok(vars)
    }

    /// 表の点と点の真ん中の像。両隣より悪い所と、間隔が負になる所を注意に足す
    fn points(
        &mut self,
        image: &Image,
        systems: &[System],
    ) -> lensbench_core::Result<Vec<MotionPoint>> {
        let doc = self.doc();
        let at = &self.motion.at;
        let mut places: Vec<(Option<f64>, bool)> = Vec::new();
        for (k, a) in at.iter().enumerate() {
            places.push((*a, true));
            if let Some(b) = at.get(k + 1) {
                places.push((middle(self.motion.axis, *a, *b, 0.5), false));
            }
        }
        let out = lensbench_core::par::map(&places, |&(at, in_table)| {
            let s = self.system(&doc, at)?;
            let ok = |x: f64| x.is_finite().then_some(x);
            let state = (self.motion.marks.iter()).find(|m| in_table && m.at == at);
            let focus = image.focus(&s).ok().flatten();
            let point = MotionPoint {
                at,
                state: state.map(|m| m.state.clone()),
                in_table,
                efl: if s.afocal {
                    None
                } else {
                    ok(ParaxQ::Efl.value(&s))
                },
                merit: focus
                    .map(|f| f.merit)
                    .or_else(|| image.merit(&s).ok())
                    .and_then(ok),
                defocus: focus.and_then(|f| ok(f.shift)),
            };
            Ok((point, crossed(&s, systems)))
        })
        .into_iter()
        .collect::<lensbench_core::Result<Vec<_>>>()?;
        let (out, crossed): (Vec<MotionPoint>, Vec<Option<(usize, f64)>>) = out.into_iter().unzip();
        let deepest = (out.iter().zip(crossed))
            .filter_map(|(p, c)| c.map(|(k, t)| (p.at, k, t)))
            .min_by(|a, b| a.2.total_cmp(&b.2));
        if let Some((at, k, t)) = deepest {
            self.notes.push(format!(
                "at {}, the thickness after surface {k} is negative ({t:.4} mm), so the elements overlap between the states (solve other values, limit them, or add a state there)",
                text(at)
            ));
        }
        let mut worst: Option<(f64, f64, &MotionPoint)> = None;
        for w in out.windows(3).filter(|w| !w[1].in_table) {
            let (Some(a), Some(m), Some(b)) = (w[0].merit, w[1].merit, w[2].merit) else {
                continue;
            };
            let side = a.max(b);
            if m > side * WORSE
                && m - side > small(image.merit)
                && worst.is_none_or(|o| m / side > o.0)
            {
                worst = Some((m / side, side, &w[1]));
            }
        }
        if let Some((_, side, p)) = worst {
            self.notes.push(format!(
                "at {}, between two points: the {} is {:.3e}, but {side:.3e} or less at the points beside it (add more points between the states)",
                text(p.at),
                image.merit.as_str(),
                p.merit.unwrap_or(f64::NAN),
            ));
        }
        let lost: Vec<&MotionPoint> = out.iter().filter(|p| p.merit.is_none()).collect();
        if let Some(p) = lost.first() {
            self.notes.push(format!(
                "the image can't be evaluated at {} positions (the first at {})",
                lost.len(),
                text(p.at)
            ));
        }
        Ok(out)
    }
}

/// 系 s の、どの状態の系 states でも負でないのに負になった面の後ろの厚みのうち、一番深い所（面, mm）
pub(crate) fn crossed(s: &System, states: &[System]) -> Option<(usize, f64)> {
    let thick = |s: &System, k: usize| -> Option<f64> {
        let p = Param::new(k, Kind::Thick);
        // 値の符号の約束でなく、実際の光の進む向きの長さ
        Some(s.get_param(p).ok()? * s.light_after(k))
    };
    (1..s.surfaces.len().saturating_sub(1))
        .filter_map(|k| Some((k, thick(s, k)?)))
        .filter(|&(k, t)| {
            t < -1e-9
                && states
                    .iter()
                    .all(|s| k < s.surfaces.len() && thick(s, k) >= Some(0.0))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// 系 s では動きの値が効かない量の文: ソルブ・ピックアップは動きの値の後に当たるので、その量は動かない
fn held_note(s: &System, m: &Motion) -> Option<String> {
    let held: Vec<&str> = (m.values.keys().chain(m.add.keys()))
        .filter(|n| s.param(n).is_ok_and(|p| s.is_held(p)))
        .map(String::as_str)
        .collect();
    (!held.is_empty()).then(|| {
        format!(
            "motion {} can't move {} (set by a solve or a pickup). Remove the solve or the pickup, or take the value out of the motion",
            m.name,
            held.join(", ")
        )
    })
}

/// 動きの注意の文: 系 now で効かない量（[`held_note`]）と、印の状態が表とずれている所（[`motion_drift`]）
pub fn motion_notes(
    src: &Source,
    c: &SysSpec,
    now: &System,
) -> lensbench_core::Result<Vec<String>> {
    let all = src.project().map_or(&[][..], |p| &p.motions);
    let mut out: Vec<String> = all.iter().filter_map(|m| held_note(now, m)).collect();
    out.extend(motion_drift(src, c)?);
    Ok(out)
}

/// 動きの印の状態が、表とずれている所の文。表は状態と別に持つので、後で状態やレンズを変えてもひとりでには変わらない。
/// 比べるのは、表の量・位置の値（焦点距離か倍率、物体距離）・表に無いのに印の状態で違う量。印の状態の値が合ったままで、
/// 間の点のピントだけが古くなる変更は見ない
fn motion_drift(src: &Source, c: &SysSpec) -> lensbench_core::Result<Vec<String>> {
    let Some(p) = src.project() else {
        return Ok(Vec::new());
    };
    let mut spec = c.open_spec();
    (spec.state, spec.at) = (None, &[]);
    // 2 つの数が、大きさ scale と比べて同じか
    let same = |a: f64, b: f64, scale: f64| (a - b).abs() <= 1e-7 * scale;
    let held: Vec<&String> = (p.motions.iter())
        .flat_map(|m| m.values.keys().chain(m.add.keys()))
        .collect();
    let mut out = Vec::new();
    for m in p.motions.iter().filter(|m| !m.marks.is_empty()) {
        let mut names: Vec<String> = Vec::new();
        for k in &m.marks {
            if !names.contains(&k.state) {
                names.push(k.state.clone());
            }
        }
        let diff = src.state_diff(&spec, &names)?;
        // 量ごとの、表の中で一番大きい値
        let scale = |n: &str| -> f64 {
            let v = m.values[n].iter().flatten();
            v.fold(0.0, |a, x| a.max(x.abs()))
        };
        for k in &m.marks {
            let doc = p.with_state(&k.state)?;
            let table = m.values_at(k.at).map_err(Error::Invalid)?;
            let keys: Vec<&str> = table.keys().map(String::as_str).collect();
            let now = src.moved_values(&spec, &doc, &keys)?;
            let nth = names.iter().position(|n| *n == k.state);
            // 位置そのものの違い（what は量の名前）
            let place = |what: &str, a: String, b: String| {
                format!(
                    "motion {} no longer matches state {} ({what}, table / state: {} / {}). Make the motion again from the states to update it",
                    m.name, k.state, a, b
                )
            };
            let mut off: Vec<String> = Vec::new();
            for ((n, t), v) in table.iter().zip(now) {
                // 取り込んだファイルの中の値は、状態が書いた値から
                let written = || Some(*diff.values.get(n)?.get(nth?)?);
                let Some(v) = v.or_else(written) else {
                    continue;
                };
                let differ = match (t, v) {
                    (Some(a), Some(b)) => !same(*a, b, scale(n).max(b.abs())),
                    (a, b) => a.is_some() != b.is_some(),
                };
                if differ {
                    off.push(format!("{n} {} / {}", text(*t), text(v)));
                }
            }
            // 位置そのもの（レンズの形が変わると、表の値が同じでも焦点距離が変わる）
            if let (Some((q, what)), Some(at), true) = (parax_of(m.axis), k.at, off.is_empty()) {
                let s = src
                    .with_project(doc.clone())
                    .ok_or_else(|| bad("not a project file".into()))?;
                let v = q.value(&s.open(&spec)?.system);
                if !same(v, at, 10.0 * at.abs()) {
                    out.push(place(what, text(Some(at)), text(Some(v))));
                }
            } else if m.axis == MotionAxis::ObjectDistance {
                let (a, b) = (k.at, doc.object_distance);
                let differ = match (a, b) {
                    (Some(a), Some(b)) => !same(a, b, a.abs().max(b.abs())),
                    (a, b) => a.is_some() != b.is_some(),
                };
                if differ {
                    out.push(place("object distance", text(a), text(b)));
                }
            }
            if !off.is_empty() {
                out.push(format!(
                    "motion {} no longer matches state {} (table / state: {}). Make the motion again from the states to update it",
                    m.name,
                    k.state,
                    off.join(", ")
                ));
            }
        }
        // 表に無い量が状態で違えば、位置を選んだ系は状態と違う（ほかの動きが持つ量は除く）
        let distance = m.axis == MotionAxis::ObjectDistance;
        let new: Vec<&str> = (diff.values.keys().chain(&diff.stuck))
            .filter(|k| !(distance && *k == "object_distance"))
            .filter(|k| !held.contains(k))
            .map(String::as_str)
            .collect();
        if !new.is_empty() {
            out.push(format!(
                "motion {} doesn't have {}, which the states set to other values. Make the motion again from the states to add them",
                m.name,
                new.join(", ")
            ));
        }
    }
    Ok(out)
}

/// 位置の数がレンズの近軸の値である動きの、その値と名前
fn parax_of(axis: MotionAxis) -> Option<(ParaxQ, &'static str)> {
    match axis {
        MotionAxis::Efl => Some((ParaxQ::Efl, "focal length")),
        MotionAxis::Pmag => Some((ParaxQ::Pmag, "magnification")),
        MotionAxis::ObjectDistance | MotionAxis::Free => None,
    }
}

/// 位置の数と、その位置を当てた系の値が、これより違えば知らせる（割合。表の点の間の補間の違いより大きく取る）
const OFF: f64 = 2e-3;

/// 動き m の位置 at を当てた系 s の焦点距離・倍率が、位置の数と違えば、その値と注意の文
pub(crate) fn off_axis(s: &System, m: &Motion, at: Option<f64>) -> Option<(f64, String)> {
    let ((q, what), at) = (parax_of(m.axis)?, at?);
    let v = q.value(s);
    let off = v.is_finite() && (v - at).abs() > OFF * at.abs();
    off.then(|| {
        let t = format!(
            "at position {} of motion {}, the {what} is {}. Either the motion only interpolates between the states, or the lens changed after it was made: make it again from the states, correcting the points between them, to update it",
            fmt_sig(at, 6),
            m.name,
            fmt_sig(v, 6)
        );
        (v, t)
    })
}

/// 位置の表示
pub(crate) fn text(at: Option<f64>) -> String {
    at.map_or("∞".into(), |x| match x != 0.0 && x.abs() < 1e-3 {
        true => format!("{x:.6e}"),
        false => format!("{x:.6}"),
    })
}

/// 補間の横軸の数（表の補間と同じ取り方）
fn scaled(axis: MotionAxis, at: Option<f64>) -> f64 {
    match (axis, at) {
        (MotionAxis::ObjectDistance, v) => v.map_or(0.0, |x| 1.0 / x),
        (MotionAxis::Free, v) => v.unwrap_or(f64::NAN),
        (_, v) => v.map_or(f64::NAN, |x| x.abs().ln()),
    }
}

/// 名前で書いた量を、文書に書く値の向きで動かす口
pub(crate) struct Movers<'a> {
    s: &'a System,
    /// 量のパラメータ
    pub ps: Vec<Param>,
    /// 今のパラメータの値
    pub from: Vec<f64>,
    /// 文書の値を 1 増やしたときのパラメータの動き（鏡の後は −1）
    pub sign: Vec<f64>,
}

impl<'a> Movers<'a> {
    pub(crate) fn new(s: &'a System, vars: &[String]) -> lensbench_core::Result<Self> {
        let ps = (vars.iter().map(|n| s.param(n))).collect::<lensbench_core::Result<Vec<_>>>()?;
        Ok(Movers {
            from: (ps.iter().map(|&p| s.get_param(p))).collect::<lensbench_core::Result<_>>()?,
            sign: ps.iter().map(|&p| s.light_sign(p)).collect(),
            s,
            ps,
        })
    }

    /// 文書の値に add を足した系。群の移動は、間隔を直した後の間隔に足す（1 つの間隔を分け合っていても、文書に書いたとき
    /// と同じになる）
    pub(crate) fn moved(&self, add: &[f64]) -> lensbench_core::Result<System> {
        let set = |unit: bool| -> Vec<(Param, f64)> {
            (0..self.ps.len())
                .filter(|&i| self.ps[i].kind.is_unit() == unit)
                .map(|i| (self.ps[i], self.from[i] + self.sign[i] * add[i]))
                .collect()
        };
        (self.s.with_params_fast(&set(false))?).with_params_fast(&set(true))
    }
}

/// 系 s の量 vars を、条件 goal を満たす一番小さい直し（span を単位に）だけ動かす。lim は直しの範囲
fn correct(
    s: &System,
    vars: &[String],
    span: &[f64],
    lim: &[(f64, f64)],
    goal: &Goal,
    image: &Image,
) -> lensbench_core::Result<Fixed> {
    let movers = Movers::new(s, vars)?;
    let moved = |add: &[f64]| movers.moved(add);
    // 条件の残り: 焦点距離は比の対数、ピントは mm
    let rest = |add: &[f64]| -> lensbench_core::Result<Vec<f64>> {
        lensbench_core::par::check_cancel()?;
        let s = moved(add)?;
        let mut out = Vec::new();
        if let Some((q, want)) = goal.size {
            let r = q.value(&s) / want;
            if r.is_nan() || r <= 0.0 {
                return Err(Error::Invalid(format!("the {} changes its sign", q.name())));
            }
            out.push(r.ln());
        }
        if let Some(want) = goal.shift {
            let f = (image.focus(&s)?)
                .ok_or_else(|| Error::Invalid("the focus can't be measured".into()))?;
            out.push(f.shift - want);
        }
        Ok(out)
    };
    let tol: Vec<f64> = (goal.size.map(|_| SIZE_TOL).into_iter())
        .chain(goal.shift.map(|_| FOCUS_TOL))
        .collect();
    let done = |r: &[f64]| r.iter().zip(&tol).all(|(r, t)| r.abs() <= *t);
    // 残りの大きさ（許しを単位に）
    let size = |r: &[f64]| (r.iter().zip(&tol)).fold(0.0_f64, |m, (r, t)| m.max((r / t).abs()));

    let n = vars.len();
    let mut add = vec![0.0; n];
    let mut r = rest(&add)?;
    // 傾きは初めに差分で求め、一歩ごとに残りの変わり方で直す（進みが悪ければ求め直す）
    let mut slope: Vec<Vec<f64>> = Vec::new();
    for _ in 0..ITERS {
        if done(&r) {
            let s = moved(&add)?;
            let x = movers.ps.iter().map(|&p| s.get_param(p));
            return Ok(Fixed {
                x: x.collect::<lensbench_core::Result<_>>()?,
                add,
            });
        }
        let fresh = slope.is_empty();
        if fresh {
            for i in 0..n {
                let h = 1e-4 * span[i].max(0.1);
                let h = if add[i] + h > lim[i].1 { -h } else { h };
                let mut to = add.clone();
                to[i] += h;
                slope.push(
                    rest(&to)?
                        .iter()
                        .zip(&r)
                        .map(|(a, b)| (a - b) / h)
                        .collect(),
                );
            }
        }
        let step = (smallest(&slope, &r, &add, span, lim))
            .ok_or_else(|| Error::Invalid("the values can't meet the conditions".into()))?;
        // 半分ずつ縮めて、残りが減る所まで
        let mut moved = None;
        let mut f = 1.0;
        for _ in 0..8 {
            let to: Vec<f64> = (0..n)
                .map(|i| (add[i] + f * step[i]).clamp(lim[i].0, lim[i].1))
                .collect();
            if let Ok(x) = rest(&to) {
                if size(&x) < size(&r) {
                    moved = Some((to, x));
                    break;
                }
            }
            f *= 0.5;
        }
        match moved {
            Some((to, x)) => {
                // ブロイデンの直し
                let d: Vec<f64> = to.iter().zip(&add).map(|(a, b)| a - b).collect();
                let len: f64 = (0..n).map(|i| (d[i] / span[i]).powi(2)).sum();
                for k in 0..r.len() {
                    let want: f64 = (0..n).map(|i| slope[i][k] * d[i]).sum();
                    let miss = (x[k] - r[k] - want) / len;
                    for i in 0..n {
                        slope[i][k] += miss * d[i] / (span[i] * span[i]);
                    }
                }
                let slow = size(&x) > 0.3 * size(&r);
                (add, r) = (to, x);
                if slow && !fresh {
                    slope.clear();
                }
            }
            None if fresh => {
                return Err(Error::Invalid(
                    "no change of the values holds the size and the focus".into(),
                ))
            }
            None => slope.clear(),
        }
    }
    Err(Error::Invalid(format!("not solved in {ITERS} steps")))
}

/// 傾き slope（量ごと・条件ごと）で残り r を打ち消す、直しの合計（今の直し add も入れて）が一番小さい一歩。範囲 lim を出る量は
/// 端に止めて、残りの量で求め直す。条件を満たせなければ None
fn smallest(
    slope: &[Vec<f64>],
    r: &[f64],
    add: &[f64],
    span: &[f64],
    lim: &[(f64, f64)],
) -> Option<Vec<f64>> {
    let n = slope.len();
    let mut held: Vec<Option<f64>> = vec![None; n];
    loop {
        // 直しの合計 y（span を単位に）: Σ slope·span·y = -r + slope·add − 止めた量の分
        let free: Vec<usize> = (0..n).filter(|&i| held[i].is_none()).collect();
        let b: Vec<f64> = (0..r.len())
            .map(|k| {
                let now: f64 = (0..n).map(|i| slope[i][k] * add[i]).sum();
                let fixed: f64 = (0..n).filter_map(|i| Some(slope[i][k] * held[i]?)).sum();
                now - r[k] - fixed
            })
            .collect();
        let a = |k: usize, i: usize| slope[i][k] * span[i];
        let dot = |k: usize, l: usize| -> f64 { free.iter().map(|&i| a(k, i) * a(l, i)).sum() };
        let w: Vec<f64> = match r.len() {
            1 => {
                let g = dot(0, 0);
                if g.is_nan() || g <= 0.0 {
                    return None;
                }
                vec![b[0] / g]
            }
            _ => {
                let (g, h, c) = (dot(0, 0), dot(1, 1), dot(0, 1));
                let det = g * h - c * c;
                // 2 つの条件が同じ向きにしか動かない
                if det.is_nan() || det <= 1e-14 * g * h {
                    return None;
                }
                vec![(h * b[0] - c * b[1]) / det, (g * b[1] - c * b[0]) / det]
            }
        };
        let mut to: Vec<f64> = (0..n).map(|i| held[i].unwrap_or(0.0)).collect();
        for &i in &free {
            to[i] = span[i] * (0..r.len()).map(|k| a(k, i) * w[k]).sum::<f64>();
        }
        let out = (free.iter()).find(|&&i| to[i] < lim[i].0 || to[i] > lim[i].1);
        match out {
            Some(&i) => held[i] = Some(to[i].clamp(lim[i].0, lim[i].1)),
            None => return Some((0..n).map(|i| to[i] - add[i]).collect()),
        }
    }
}

/// 注意しない小さな差（スポットは mm、波面は波）
pub(crate) fn small(m: ImageMerit) -> f64 {
    match m {
        ImageMerit::Spot => 1e-4,
        _ => 1e-3,
    }
}
