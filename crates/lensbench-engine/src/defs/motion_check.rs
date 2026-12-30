//! 動きに沿った検査（motion-check）: プロジェクトの動き（ズーム・フォーカス）の端から端までで、要素どうしの間隔・機構部品の
//! 当たり・範囲（`ranges`）の外に出る値・カムのカーブ（折り返し・急な所・とび）を見る。
//!
//! 間隔は動きで変わる空気だけを見る。中心の間隔のほか、縁までの光軸に平行な間隔の最小も出す（曲率の強い面は縁で先に当たる）。

use lensbench_analysis::figure::{
    sig, Axis, Figure, FigureCx, Panel, Row, Series, Stroke, Text, Tone, View,
};
use lensbench_analysis::{Analysis, Cx, Meta, Variant};
use lensbench_core::mech::fit_check;
use lensbench_core::{Error, Result, System};
use lensbench_project::motions::MotionPos;
use lensbench_project::Project;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::motion_curve::{
    across, axis_name, motion_of, place, position_axis, position_text, project_of, rule, with_unit,
    Notes,
};

/// 数えない違い [mm]（丸めの端）
const TOL: f64 = 1e-6;

/// 折り返しとみる戻りの、動く幅に対する割合（これより小さい戻りは丸めか解の揺れ）
const TURN: f64 = 1e-3;

/// 動きに沿った検査の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct MotionCheckParams {
    /// Name of the motion to follow (if omitted, the zoom motion, or the focus motion of a project without a zoom motion)
    pub motion: Option<String>,
    /// Number of positions, at equal steps between the ends of the motion (in the logarithm of a focal length or a magnification, and in the reciprocal of an object distance). The points of the table and the positions of the states marked in the motion are added
    #[schemars(extend("x-min" = 2))]
    pub points: usize,
    /// Smallest allowed clearance between the elements that move against each other [mm]
    #[schemars(extend("x-min" = 0))]
    pub min_gap: f64,
}

impl Default for MotionCheckParams {
    fn default() -> Self {
        MotionCheckParams {
            motion: None,
            points: 41,
            min_gap: 0.0,
        }
    }
}

/// 動きで変わる空気の間隔 1 つ。長さは光の進む向きが正
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MotionGap {
    /// 前の要素の最後の面
    pub from: usize,
    /// 次の要素の最初の面（像面のこともある）
    pub to: usize,
    /// 位置ごとの、光軸の上の間隔
    pub axis: Vec<Option<f64>>,
    /// 位置ごとの、縁までのいちばん狭い間隔（面が傾き合っている所と像面の前は、光軸の上の間隔）
    pub clearance: Vec<Option<f64>>,
    /// いちばん狭い間隔
    pub min: f64,
    /// その位置（無限遠は null）
    pub at: Option<f64>,
    /// その光軸からの高さ
    pub height: f64,
    /// 許す間隔以上か
    pub ok: bool,
}

/// 動く間に出る機構部品の当たり・はみ出しなど（`mech-check` の誤りの項目）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MotionFit {
    pub kind: String,
    pub part: String,
    pub other: Option<String>,
    pub surface: Option<usize>,
    /// いちばん大きい量 [mm]
    pub value: f64,
    /// その位置（無限遠は null）
    pub at: Option<f64>,
    /// 出る位置の数
    pub positions: usize,
    pub message: String,
}

/// 範囲（`ranges`）の 1 行と、動く間の値の幅
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MotionRange {
    pub value: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// 動く間のいちばん小さい値・大きい値
    pub low: Option<f64>,
    pub high: Option<f64>,
    /// 範囲からいちばん外れる位置（外れなければ省く。無限遠は null）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worst: Option<super::motion_curve::Position>,
    /// 範囲の外になる位置の数
    pub out: usize,
}

/// カムの折り返し: 動きの向きが変わる位置
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MotionTurn {
    pub at: Option<f64>,
    pub value: f64,
}

/// とび: 表の隣り合う 2 点の間で、前後の動きに比べて急に変わる所
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MotionJump {
    pub from: Option<f64>,
    pub to: Option<f64>,
}

/// 動きが動かす量 1 つのカーブ
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MotionMove {
    /// 量の住所（`G2.shift`・`d12.t`）
    pub value: String,
    pub start: f64,
    pub end: f64,
    pub min: f64,
    pub max: f64,
    /// 向きの変わる位置（無ければ空）
    pub turns: Vec<MotionTurn>,
    /// いちばん急な所の傾き（始めから終わりまでを 1 とした位置あたり、動く幅に対する比。まっすぐなら 1）
    pub steepest: Option<f64>,
    /// いちばん急な所（無限遠は null）
    pub steepest_at: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jump: Option<MotionJump>,
}

/// 動きに沿った検査の結果。並びは位置ごと
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MotionCheckOut {
    /// 動きの名前
    pub motion: String,
    /// 位置の数の意味（efl・pmag・object_distance・free）
    pub axis: String,
    /// 長さの単位
    pub unit: String,
    /// 位置（物体距離の無限遠は null）
    pub at: Vec<Option<f64>>,
    /// 当たり・狭すぎる間隔・範囲の外・とび・組めない位置が 1 つも無いか（折り返しは注意しない）
    pub ok: bool,
    pub min_gap: f64,
    pub gaps: Vec<MotionGap>,
    pub fit: Vec<MotionFit>,
    pub ranges: Vec<MotionRange>,
    pub moves: Vec<MotionMove>,
    /// 組めない位置の数
    pub failed: usize,
    pub warnings: Vec<String>,
}

/// 位置ごとの文書: 今の位置のうち、動き name だけを at に移したもの
pub(super) struct Placed {
    doc: Project,
    state: Option<String>,
    /// ほかの動きの位置
    rest: Vec<MotionPos>,
    name: String,
}

impl Placed {
    /// doc は状態を当てる前のプロジェクト
    pub(super) fn new(cx: &Cx<'_>, doc: &Project, name: &str) -> Result<Placed> {
        let src = cx.source()?;
        let state = src.state();
        Ok(Placed {
            doc: match &state {
                Some(n) => doc.with_state(n)?,
                None => doc.clone(),
            },
            rest: (src.motions()?.into_iter())
                .filter(|(n, _)| n != name)
                .map(|(name, at)| MotionPos { name, at })
                .collect(),
            state,
            name: name.into(),
        })
    }

    /// 位置 at の文書と、動きが動かす量の値（物体距離・視野・曲率など、機構の動きでない物は除く）
    pub(super) fn at(&self, at: Option<f64>) -> Result<(Project, Vec<(String, f64)>)> {
        let mut to = self.rest.clone();
        to.push(MotionPos {
            name: self.name.clone(),
            at,
        });
        let p = self
            .doc
            .clone()
            .with_positions(&to, self.state.as_deref())?;
        let own = self.doc.motion(&self.name);
        let all = self.doc.moved_at(&to, &p)?;
        let v = (own.iter().flat_map(|m| m.moves()))
            .filter(|k| !value_unit(k).is_empty())
            .filter_map(|k| Some((k.to_string(), all.get(k)?.1?)))
            .collect();
        Ok((p, v))
    }
}

pub(super) struct MotionCheck;

impl Analysis for MotionCheck {
    type Params = MotionCheckParams;
    type Output = MotionCheckOut;
    fn meta(&self) -> Meta {
        Meta {
            name: "motion-check",
            about: "Check along a zoom or focus motion: collisions, travel ranges and cam curves",
            help: "Check of a motion of a project file (a zoom or focus motion) from one end to the other: the clearance between the elements that move against each other, on the axis and out to the edge (gaps: the smallest value, its position and height; too small below min_gap), the errors of mech-check while the mechanical parts move (fit: collision, overlap, protrude), the values that leave their range in the project's ranges, or the travel of a catalog stage (ranges), and the curve of every quantity that the motion moves (moves): where it turns back, how steep it is at its steepest (1 for a straight line) and whether it jumps between two points of the table (more than 5 times the change around it, a sign that the solution switched). ok is false when a clearance is too small, a part collides, a value is out of its range, a curve jumps or a position can't be built. A curve that turns back is not an error, since a cam can follow it",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &MotionCheckParams) -> Result<MotionCheckOut> {
        if !(2..=1000).contains(&p.points) {
            return Err(Error::Invalid("points must be 2 to 1000".into()));
        }
        if !(p.min_gap >= 0.0 && p.min_gap.is_finite()) {
            return Err(Error::Invalid(format!("min_gap {} (0 or more)", p.min_gap)));
        }
        let written = project_of(cx)?;
        let m = motion_of(&written, p.motion.as_deref())?;
        let src = cx.source()?;
        let mut other = Vec::new();
        // ステージの品を引く範囲は、品のストロークを入れたもの
        let doc = match written.has_stage_ranges() {
            true => match src.project_devices(&mut other)? {
                Some(t) => Project::from_json(&t)?,
                None => written.clone(),
            },
            false => written.clone(),
        };
        // 折り返しととびは表の点にあるので、表の点も見る
        let mut at = m.steps(p.points);
        let key = |a: &Option<f64>| m.fraction(*a).unwrap_or(0.0);
        at.extend(m.at.iter().copied());
        at.sort_by(|a, b| key(a).total_cmp(&key(b)));
        at.dedup_by(|a, b| (key(a) - key(b)).abs() < 1e-9);
        let part: Vec<f64> = at.iter().map(key).collect();

        let mut notes = Notes::default();
        let mut systems: Vec<Option<System>> = Vec::with_capacity(at.len());
        let mut docs = Vec::with_capacity(at.len());
        let mut first = None;
        let placed = Placed::new(cx, &doc, &m.name)?;
        for &x in &at {
            lensbench_core::par::check_cancel()?;
            let v = Variant {
                motion: Some((m.name.clone(), x)),
                ..Variant::default()
            };
            let mut n = Vec::new();
            let s = src.load(&v, &mut n);
            if let Err(e) = &s {
                n.push(e.warning_text());
                first.get_or_insert_with(|| e.clone());
            }
            notes.add(&place(&m.name, x), n);
            systems.push(s.ok());
            docs.push(placed.at(x).ok());
        }
        if systems.iter().all(Option::is_none) {
            return Err(first.unwrap_or_else(|| Error::Invalid("no system".into())));
        }
        let unit = "mm".to_string();
        let gaps = gaps(&systems, &at, p.min_gap);
        let fit = fits(&systems, &at)?;
        let ranges = ranges(&doc, &docs, &at)?;
        // とびは表の点だけで見る（補間した点はなめらかにつながる）
        let table: Vec<usize> = (m.at.iter())
            .filter_map(|a| part.iter().position(|f| (f - key(a)).abs() < 1e-9))
            .collect();
        let moves = moves(&docs, &at, &part, &table);
        let failed = systems.iter().filter(|s| s.is_none()).count();
        let ok = failed == 0
            && fit.is_empty()
            && gaps.iter().all(|g| g.ok)
            && ranges.iter().all(|r| r.out == 0)
            && moves.iter().all(|m| m.jump.is_none());
        let mut warnings = notes.lines();
        warnings.extend(other);
        Ok(MotionCheckOut {
            motion: m.name.clone(),
            axis: axis_name(m),
            unit,
            at,
            ok,
            min_gap: p.min_gap,
            gaps,
            fit,
            ranges,
            moves,
            failed,
            warnings,
        })
    }
    fn figure(&self, o: &MotionCheckOut, fx: &FigureCx) -> Option<Figure> {
        Some(figure(o, fx))
    }
    fn has_figure(&self) -> bool {
        true
    }
    fn read_output(&self, v: &Value) -> Option<MotionCheckOut> {
        lensbench_analysis::read_json(v)
    }
}

/// 面 k の後から面 j の前までの、縁まで見たいちばん狭い間隔と、その高さ。面の法線が大きく傾き合う（折り返しなどの）所は
/// 光軸に平行に測れないので None
fn clearance(s: &System, k: usize, j: usize, semi: f64) -> Option<(f64, f64)> {
    let fr = &s.frames().surf;
    let (a, b) = (fr.get(k)?.as_ref()?, fr.get(j)?.as_ref()?);
    let (sa, sb) = (s.surfaces[k].shape(), s.surfaces[j].shape());
    let axis = |r: &[[f64; 3]; 3], i: usize| [r[0][i], r[1][i], r[2][i]];
    let dot = |u: [f64; 3], v: [f64; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    if dot(axis(&a.r, 2), axis(&b.r, 2)).abs() < 0.9 {
        return None;
    }
    let mut best: Option<(f64, f64)> = None;
    const RINGS: usize = 24;
    const ARMS: usize = 8;
    for i in 0..=RINGS {
        let h = semi * i as f64 / RINGS as f64;
        for q in 0..if i == 0 { 1 } else { ARMS } {
            let (y, x) = (std::f64::consts::TAU * q as f64 / ARMS as f64).sin_cos();
            let (x, y) = (h * x, h * y);
            let p = [x, y, sa.sag(x, y).0];
            // 前の面の点を、後の面の座標で見る
            let g: [f64; 3] = std::array::from_fn(|c| a.o[c] + dot(a.r[c], p) - b.o[c]);
            let [u, v, w] = [0, 1, 2].map(|c| dot(axis(&b.r, c), g));
            let t = s.light_into(j) * (sb.sag(u, v).0 - w);
            if t.is_finite() && best.is_none_or(|b| t < b.0) {
                best = Some((t, h));
            }
        }
    }
    best
}

/// 動きで変わる空気の間隔
fn gaps(systems: &[Option<System>], at: &[Option<f64>], min_gap: f64) -> Vec<MotionGap> {
    let all: Vec<_> = (systems.iter())
        .map(|s| s.as_ref().map(System::air_gaps))
        .collect();
    let Some(first) = all.iter().flatten().next() else {
        return Vec::new();
    };
    let image = systems.iter().flatten().next().map_or(0, |s| s.image());
    // 自動の半直径は位置で変わる。玉の大きさは一番大きい所
    let semi = |j: usize| {
        (systems.iter().flatten())
            .filter_map(|s| s.surfaces.get(j))
            .map(|d| d.semi)
            .fold(0.0_f64, f64::max)
    };
    let mut out = Vec::new();
    for &(from, to, len) in first {
        let axis: Vec<Option<f64>> = (all.iter())
            .map(|g| {
                let g = g.as_ref()?.iter().find(|g| (g.0, g.1) == (from, to))?;
                Some(g.2)
            })
            .collect();
        if axis.iter().flatten().all(|t| (t - len).abs() <= TOL) {
            continue;
        }
        let r = semi(from).min(semi(to));
        let mut worst: Option<(f64, f64, Option<f64>)> = None;
        let mut clear = Vec::with_capacity(axis.len());
        for ((s, t), &x) in systems.iter().zip(&axis).zip(at) {
            let c = match (s, t) {
                // 像面は大きさが決まっていないので中心だけ
                (Some(_), Some(t)) if to == image => Some((*t, 0.0)),
                (Some(s), Some(t)) => Some(clearance(s, from, to, r).unwrap_or((*t, 0.0))),
                _ => None,
            };
            if let Some((t, h)) = c {
                if worst.is_none_or(|w| t < w.0) {
                    worst = Some((t, h, x));
                }
            }
            clear.push(c.map(|c| c.0));
        }
        let Some((min, height, x)) = worst else {
            continue;
        };
        out.push(MotionGap {
            from,
            to,
            axis,
            clearance: clear,
            min,
            at: x,
            height,
            ok: min >= min_gap - TOL,
        });
    }
    out
}

/// 動く間に出る機構部品の誤り（同じ部品・相手・面は 1 つにまとめ、量のいちばん大きい位置）
fn fits(systems: &[Option<System>], at: &[Option<f64>]) -> Result<Vec<MotionFit>> {
    let mut out: Vec<MotionFit> = Vec::new();
    for (s, &x) in systems.iter().zip(at) {
        let Some(s) = s.as_ref().filter(|s| !s.mechanics.is_empty()) else {
            continue;
        };
        lensbench_core::par::check_cancel()?;
        for f in (fit_check(s, &s.mechanics)?)
            .into_iter()
            .filter(|f| f.error)
        {
            let name = |k: usize| s.mechanics[k].name.clone();
            let new = MotionFit {
                kind: f.kind.into(),
                part: name(f.part),
                other: f.other.map(name),
                surface: f.surface,
                value: f.value,
                at: x,
                positions: 1,
                message: f.message,
            };
            let same = |o: &&mut MotionFit| {
                (&o.kind, &o.part, &o.other, o.surface)
                    == (&new.kind, &new.part, &new.other, new.surface)
            };
            match out.iter_mut().find(same) {
                Some(o) => {
                    let n = o.positions + 1;
                    if new.value > o.value {
                        *o = new;
                    }
                    o.positions = n;
                }
                None => out.push(new),
            }
        }
    }
    Ok(out)
}

type Doc = Option<(Project, Vec<(String, f64)>)>;

/// 範囲を書いた量の、動く間の値
fn ranges(doc: &Project, docs: &[Doc], at: &[Option<f64>]) -> Result<Vec<MotionRange>> {
    let mut out: Vec<MotionRange> = (doc.ranges.iter())
        .map(|r| MotionRange {
            value: r.value.clone(),
            min: r.min,
            max: r.max,
            low: None,
            high: None,
            worst: None,
            out: 0,
        })
        .collect();
    let mut far = vec![0.0_f64; out.len()];
    for ((p, _), &x) in docs
        .iter()
        .zip(at)
        .filter_map(|(d, x)| Some((d.as_ref()?, x)))
    {
        for v in p.range_values()? {
            let r = &mut out[v.range];
            if let Some(y) = v.value {
                r.low = Some(r.low.map_or(y, |a| a.min(y)));
                r.high = Some(r.high.map_or(y, |a| a.max(y)));
            }
            if v.ok {
                continue;
            }
            r.out += 1;
            let y = v.value.unwrap_or(f64::NAN);
            let d = (r.min.map_or(0.0, |m| m - y)).max(r.max.map_or(0.0, |m| y - m));
            if r.worst.is_none() || d > far[v.range] {
                far[v.range] = d;
                r.worst = Some(super::motion_curve::Position { at: x });
            }
        }
    }
    Ok(out)
}

/// 値の並び y の向きが変わる所の番号。戻りが least より小さい揺れは数えない
fn turns(y: &[f64], least: f64) -> Vec<usize> {
    let mut out = Vec::new();
    // 今の向き（0 は決まっていない）と、その向きでいちばん先の点
    let (mut way, mut top) = (0.0, 0);
    let (mut lo, mut hi) = (0, 0);
    for (i, &v) in y.iter().enumerate() {
        if way == 0.0 {
            lo = if v < y[lo] { i } else { lo };
            hi = if v > y[hi] { i } else { hi };
            if y[hi] - y[lo] > least {
                way = if hi > lo { 1.0 } else { -1.0 };
                top = i;
                // 向きが決まるまでの揺れの頂点は始めの点とみなす
            }
            continue;
        }
        if way * (v - y[top]) >= 0.0 {
            top = i;
        } else if way * (y[top] - v) > least {
            out.push(top);
            (way, top) = (-way, i);
        }
    }
    out
}

/// 動きが動かす量のカーブ。part は位置の割合（0〜1）、table は表の点の番号
fn moves(docs: &[Doc], at: &[Option<f64>], part: &[f64], table: &[usize]) -> Vec<MotionMove> {
    let Some(names) = docs.iter().flatten().next() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (name, _) in &names.1 {
        let of = |i: usize| -> Option<f64> {
            let v = &docs[i].as_ref()?.1;
            v.iter().find(|(k, _)| k == name).map(|x| x.1)
        };
        let pts: Vec<(usize, f64)> = (0..docs.len()).filter_map(|i| Some((i, of(i)?))).collect();
        let y: Vec<f64> = pts.iter().map(|p| p.1).collect();
        let (Some(&start), Some(&end)) = (y.first(), y.last()) else {
            continue;
        };
        let min = y.iter().copied().fold(f64::INFINITY, f64::min);
        let max = y.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let span = max - min;
        let turns = (turns(&y, (TURN * span).max(TOL)).into_iter())
            .map(|i| MotionTurn {
                at: at[pts[i].0],
                value: y[i],
            })
            .collect();
        let steep = (pts.windows(2))
            .map(|w| {
                let d = (w[1].1 - w[0].1).abs() / (part[w[1].0] - part[w[0].0]);
                (d / span, at[w[0].0])
            })
            .filter(|_| span > TOL)
            .reduce(|a, b| if b.0 > a.0 { b } else { a });
        // 点の間の広さが違う表は、同じ広さあたりの動きに直して比べる
        let nodes: Option<Vec<(f64, f64)>> =
            (table.iter()).map(|&i| Some((part[i], of(i)?))).collect();
        let jump = nodes.filter(|n| n.len() > 3).and_then(|n| {
            let even = 1.0 / (n.len() - 1) as f64;
            let d: Vec<f64> = (n.windows(2))
                .map(|w| (w[1].1 - w[0].1).abs() / (w[1].0 - w[0].0) * even)
                .collect();
            let size = y.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
            let (k, _) = lensbench_optim::zoom::step_jump(&d, size)?;
            Some(MotionJump {
                from: at[table[k]],
                to: at[table[k + 1]],
            })
        });
        out.push(MotionMove {
            value: name.clone(),
            start,
            end,
            min,
            max,
            turns,
            steepest: steep.map(|s| s.0),
            steepest_at: steep.and_then(|s| s.1),
            jump,
        });
    }
    out
}

/// 機構の動きの量の単位（住所の項目から）。視野・曲率など、ほかの量は空
pub(super) fn value_unit(name: &str) -> &'static str {
    let item = name.rsplit_once('.').map_or(name, |x| x.1);
    match item.split('/').next().unwrap_or(item) {
        "t" | "shift" | "decenter" | "semi" => "mm",
        "tilt" => "°",
        _ => "",
    }
}

fn num(x: Option<f64>) -> Text {
    Text::raw(x.map_or("-".into(), |x| sig(x, 5)))
}

fn verdict(ok: bool) -> Text {
    Text::new(if ok { "OK" } else { "Problem" })
}

fn table(label: &str, head: &[&str], rows: Vec<Row>) -> Option<View> {
    let mut p = Panel::rows(rows);
    if p.table.is_empty() {
        return None;
    }
    p.head = head.iter().map(|h| Text::new(*h)).collect();
    Some(View {
        label: Text::new(label),
        ..View::single(p)
    })
}

fn gap_name(g: &MotionGap) -> Text {
    Text::raw(format!("S{}-S{}", g.from, g.to))
}

fn figure(o: &MotionCheckOut, fx: &FigureCx) -> Figure {
    let x: Vec<f64> = o.at.iter().map(|a| across(&o.axis, *a)).collect();
    let mut views = Vec::new();
    let rows = (o.gaps.iter())
        .map(|g| Row {
            more: vec![
                Text::raw(position_text(g.at)),
                Text::raw(sig(g.height, 4)),
                verdict(g.ok),
            ],
            ..Row::new(gap_name(g), Text::raw(sig(g.min, 4)))
        })
        .collect();
    let head = [
        "Between surfaces",
        "Smallest clearance [mm]",
        "Position",
        "Height [mm]",
        "Check",
    ];
    views.extend(table("Clearance", &head, rows));
    if !o.gaps.is_empty() {
        let y = Axis::new(with_unit("Clearance", &o.unit)).include(&[0.0]);
        let mut p = Panel::new(position_axis(&o.motion, &o.axis), y);
        for (i, g) in o.gaps.iter().enumerate() {
            let y: Vec<f64> = (g.clearance.iter())
                .map(|c| c.unwrap_or(f64::NAN))
                .collect();
            p.series
                .push(Series::xy(gap_name(g), Tone::Index(i), &x, &y));
        }
        for g in o.gaps.iter().filter(|g| !g.ok) {
            p.rules.push(rule(across(&o.axis, g.at), Stroke::Dashed));
        }
        views.push(View {
            label: Text::new("Clearance curve"),
            ..View::single(p)
        });
    }
    let rows = (o.fit.iter())
        .map(|f| Row {
            more: vec![
                Text::raw(position_text(f.at)),
                Text::raw(f.positions.to_string()),
                Text::raw(f.message.clone()),
            ],
            ..Row::new(Text::raw(f.part.clone()), Text::raw(sig(f.value, 4)))
        })
        .collect();
    let head = ["Part", "Amount [mm]", "Position", "Positions", "Message"];
    views.extend(table("Mechanical parts", &head, rows));
    let rows = (o.ranges.iter())
        .map(|r| Row {
            more: vec![
                num(r.high),
                num(r.min),
                num(r.max),
                Text::raw(r.worst.map_or("-".into(), |w| position_text(w.at))),
                verdict(r.out == 0),
            ],
            ..Row::new(Text::raw(r.value.clone()), num(r.low))
        })
        .collect();
    let head = [
        "Value",
        "Smallest",
        "Largest",
        "Lower limit",
        "Upper limit",
        "Worst position",
        "Check",
    ];
    views.extend(table("Ranges", &head, rows));
    let rows = (o.moves.iter())
        .map(|m| {
            let turns: Vec<String> = m.turns.iter().map(|t| position_text(t.at)).collect();
            let or = |t: String| Text::raw(if t.is_empty() { "-".into() } else { t });
            let steep = m.steepest.map_or(String::new(), |s| {
                format!("{} ({})", sig(s, 3), position_text(m.steepest_at))
            });
            let jump = m.jump.as_ref().map_or(String::new(), |j| {
                format!("{} – {}", position_text(j.from), position_text(j.to))
            });
            Row {
                more: vec![
                    num(Some(m.end)),
                    num(Some(m.max - m.min)),
                    or(turns.join(", ")),
                    or(steep),
                    or(jump),
                ],
                ..Row::new(
                    with_unit(&m.value, value_unit(&m.value)),
                    num(Some(m.start)),
                )
            }
        })
        .collect();
    let head = [
        "Value",
        "Start",
        "End",
        "Travel",
        "Turns back at",
        "Steepest (straight = 1)",
        "Jump",
    ];
    views.extend(table("Cam curves", &head, rows));
    let f = Figure::new(Text::new("Check along a motion"), fx, views);
    let f = f.note(match o.ok {
        true => Text::new("No problem found along the motion"),
        false => Text::new("Problems found along the motion"),
    });
    f.warnings(&o.warnings)
}

#[cfg(test)]
mod tests {
    use super::turns;

    #[test]
    fn small_waves_are_not_turns() {
        assert!(turns(&[0.0, 1.0, 2.0, 3.0], 1e-3).is_empty());
        assert!(turns(&[0.0, 1.0, 0.9999, 2.0, 3.0], 1e-3).is_empty());
        assert_eq!(turns(&[0.0, 2.0, 1.0, 0.0, 3.0], 1e-3), [1, 3]);
        assert_eq!(turns(&[0.0, -2.0, -1.0], 1e-3), [1]);
        assert!(turns(&[1.0, 1.0, 1.0], 1e-3).is_empty());
    }
}
