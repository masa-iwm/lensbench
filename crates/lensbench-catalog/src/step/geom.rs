//! STEP（AP203/AP214/AP242）の B-rep を、立体ごとに組立の置き方を当てて読む（カタログの品の寸法を測る用の最小限）。
//!
//! 品ページの STEP は、枠付きの品（マウント済みのフィルタなど）ではガラスと枠が別の立体の組立になっている。
//! 立体はそれぞれの部品の座標で書かれ、組立の置き方（`REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION`）で
//! 組み合わさるので、置き方を当てずに全部の点を合わせると寸法を誤る。ここでは
//! - 立体（`MANIFOLD_SOLID_BREP`・`BREP_WITH_VOIDS`）ごとに、円・頂点・円柱の面を集め、
//! - 組立の置き方を当てて共通の座標にし、
//! - 光軸（最大の円の軸）に沿った z と軸からの距離で、ガラスと枠を見分ける。
//!
//! 枠（環）は、光軸と同じ軸の円柱の面で、外向きの法線が軸を向く（穴の内壁）ものを持つ立体。ガラスはそれを
//! 持たない立体（円板・玉）。

use lensbench_step::{Arg, StepFile};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

pub(crate) type V3 = [f64; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
/// 単位の向き a に直交する単位の向き（決まった選び方）
fn perp(a: V3) -> V3 {
    let t = if a[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let c = cross(a, t);
    scale(c, 1.0 / dot(c, c).sqrt())
}

pub(crate) fn unit(a: V3) -> Option<V3> {
    let n = dot(a, a).sqrt();
    (n > 0.0 && n.is_finite()).then(|| [a[0] / n, a[1] / n, a[2] / n])
}

pub(crate) fn triple(a: &Arg) -> Option<V3> {
    let n: Vec<f64> = a.list()?.iter().filter_map(Arg::num).collect();
    match n.as_slice() {
        [x, y, z] => Some([*x, *y, *z]),
        [x, y] => Some([*x, *y, 0.0]),
        _ => None,
    }
}

/// 剛体の変換 p' = R p + t
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rigid {
    r: [[f64; 3]; 3],
    t: V3,
}

impl Rigid {
    const ID: Rigid = Rigid {
        r: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        t: [0.0; 3],
    };
    fn rot(&self, v: V3) -> V3 {
        [dot(self.r[0], v), dot(self.r[1], v), dot(self.r[2], v)]
    }
    fn apply(&self, p: V3) -> V3 {
        let q = self.rot(p);
        [q[0] + self.t[0], q[1] + self.t[1], q[2] + self.t[2]]
    }
    fn inv(&self) -> Rigid {
        let mut r = [[0.0; 3]; 3];
        for (i, row) in r.iter_mut().enumerate() {
            for (j, x) in row.iter_mut().enumerate() {
                *x = self.r[j][i];
            }
        }
        let t = [-dot(r[0], self.t), -dot(r[1], self.t), -dot(r[2], self.t)];
        Rigid { r, t }
    }
    /// self ∘ b（b を先に当てる）
    fn then_after(&self, b: &Rigid) -> Rigid {
        let mut r = [[0.0; 3]; 3];
        for (i, row) in r.iter_mut().enumerate() {
            for (j, x) in row.iter_mut().enumerate() {
                *x = (0..3).map(|k| self.r[i][k] * b.r[k][j]).sum();
            }
        }
        Rigid {
            r,
            t: self.apply(b.t),
        }
    }
}

/// 読んだ STEP（[`StepFile`]）と、測りに使う表
pub(crate) struct Step<'a> {
    f: &'a StepFile,
    /// 半周以上の弧の円（CIRCLE）の実体（[`Step::big_arcs`]）
    big: HashSet<u64>,
    /// 円柱の面（CYLINDRICAL_SURFACE）が 1 つも無い（面を全部 B スプラインにして書き出した STEP）
    spline_only: bool,
    /// B スプラインで描いた円柱も円柱の面に読む（[`Step::spline_cyl`]）
    splines: bool,
    /// 立体（MANIFOLD_SOLID_BREP・BREP_WITH_VOIDS）が 1 つも無い（組立の全部を面のモデルの殻にした STEP。[`Step::instances`]）
    shells_only: bool,
}

/// 組立の深さの上限（組の入れ子。これより上は根とみなす）
const MAX_LEVELS: usize = 16;
/// 1 つのファイルの、立体を置く数の上限（組を重ねた小さいファイルで、計算が終わらない・メモリを使い切るのを防ぐ）
const MAX_INSTANCES: usize = 10_000;

impl<'a> Step<'a> {
    /// `hold`: 保持径の手がかりがある測り。B スプラインで描いた円柱（切り欠きのある縁・セルの内壁など、円柱の面と混ぜて
    /// 書き出す STEP がある）も読む。手がかりが無ければねじの山の谷などを穴に取り違えるので、円柱の面の無い STEP だけで読む
    pub(crate) fn new(f: &'a StepFile, hold: bool) -> Step<'a> {
        let has = |ty: &str| f.iter().any(|(_, ps)| ps.iter().any(|(n, _)| n == ty));
        let spline_only = !has("CYLINDRICAL_SURFACE");
        let mut st = Step {
            f,
            big: HashSet::new(),
            spline_only,
            splines: spline_only || hold,
            shells_only: !has("MANIFOLD_SOLID_BREP") && !has("BREP_WITH_VOIDS"),
        };
        st.big = st.big_arcs();
        st
    }

    /// 実体の集まりの、円の弧の辺
    fn turns(&self, set: &BTreeSet<u64>) -> Vec<Turn> {
        set.iter()
            .filter_map(|&j| self.turn(self.part(j, "EDGE_CURVE")?))
            .collect()
    }

    /// 辺（EDGE_CURVE の値 `a`）が円（CIRCLE）の弧なら、その弧
    fn turn(&self, a: &[Arg]) -> Option<Turn> {
        let ca = self.part(a.get(3).and_then(Arg::r)?, "CIRCLE")?;
        let (c, z, _) = ca.get(1).and_then(|x| self.placement(x))?;
        let r = ca.get(2).and_then(Arg::num)?;
        let vert = |i: usize| self.point(self.get(a.get(i)?, "VERTEX_POINT")?.get(1)?);
        let (p1, p2) = (vert(1)?, vert(2)?);
        // 軸の周りの正の向きにたどる始めと終わり
        let same = !matches!(a.get(4), Some(Arg::Bool(false)));
        let (from, to) = if same { (p1, p2) } else { (p2, p1) };
        let mut t = Turn {
            c,
            axis: z,
            r,
            from: sub(from, c),
            w: std::f64::consts::TAU,
        };
        if dot(sub(p1, p2), sub(p1, p2)).sqrt() > 1e-6 * r {
            t.w = t.angle(sub(to, c));
        }
        Some(t)
    }

    /// 辺（EDGE_CURVE）で半周以上を回る円（CIRCLE）の実体。同じ円（中心・軸・半径）を分けて描いた辺は回る角を
    /// 足す。光軸を決めるのに使う（ロッドの穴の周りの溝のような、半径の大きい短い弧を除く）
    fn big_arcs(&self) -> HashSet<u64> {
        // 同じ円の弧の組（中心・軸・半径）。中心は半径の 1% まで、半径は 0.1% まで違ってよい（分けて描いた弧の
        // 中心が丸めでずれる STEP がある）
        let mut groups: Vec<(V3, V3, f64, f64)> = Vec::new();
        let mut ids: Vec<(u64, usize)> = Vec::new();
        let keys: Vec<u64> = self.f.ids().collect();
        for parts in keys.iter().filter_map(|k| self.f.parts(*k)) {
            let Some(a) = parts
                .iter()
                .find(|(n, _)| n == "EDGE_CURVE")
                .map(|(_, a)| a)
            else {
                continue;
            };
            let (Some(cid), Some(t)) = (a.get(3).and_then(Arg::r), self.turn(a)) else {
                continue;
            };
            let Turn {
                c, axis: z, r, w, ..
            } = t;
            let g = match groups.iter().position(|g| {
                dot(g.1, z).abs() > 0.999
                    && (g.2 - r).abs() <= 1e-3 * r
                    && dot(sub(g.0, c), sub(g.0, c)).sqrt() <= 1e-2 * r
            }) {
                Some(i) => i,
                None => {
                    groups.push((c, z, r, 0.0));
                    groups.len() - 1
                }
            };
            groups[g].3 += w;
            ids.push((cid, g));
        }
        ids.into_iter()
            .filter(|(_, g)| groups[*g].3 >= 0.99 * std::f64::consts::PI)
            .map(|(id, _)| id)
            .collect()
    }

    /// 実体 id の部分 ty の値
    fn part(&self, id: u64, ty: &str) -> Option<&'a Vec<Arg>> {
        self.f
            .parts(id)?
            .iter()
            .find(|(n, _)| n == ty)
            .map(|(_, a)| a)
    }
    fn get(&self, a: &Arg, ty: &str) -> Option<&Vec<Arg>> {
        self.part(a.r()?, ty)
    }
    fn point(&self, a: &Arg) -> Option<V3> {
        self.get(a, "CARTESIAN_POINT")?.get(1).and_then(triple)
    }
    fn dir(&self, a: &Arg) -> Option<V3> {
        self.get(a, "DIRECTION")?
            .get(1)
            .and_then(triple)
            .and_then(unit)
    }
    /// AXIS2_PLACEMENT_3D: (原点, 軸, 基準の向き)
    fn placement(&self, a: &Arg) -> Option<(V3, V3, Option<V3>)> {
        let v = self.get(a, "AXIS2_PLACEMENT_3D")?;
        let c = self.point(v.get(1)?)?;
        let z = v
            .get(2)
            .and_then(|x| self.dir(x))
            .unwrap_or([0.0, 0.0, 1.0]);
        Some((c, z, v.get(3).and_then(|x| self.dir(x))))
    }
    /// AXIS2_PLACEMENT_3D の座標（局所 → 外）
    fn frame(&self, a: &Arg) -> Option<Rigid> {
        let (o, z, rx) = self.placement(a)?;
        let x0 = rx.unwrap_or(if z[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        });
        let x = unit(sub(x0, scale(z, dot(x0, z))))?;
        let y = cross(z, x);
        Some(Rigid {
            r: [[x[0], y[0], z[0]], [x[1], y[1], z[1]], [x[2], y[2], z[2]]],
            t: o,
        })
    }

    /// 円（CIRCLE・CYLINDRICAL_SURFACE）: (中心, 軸, 半径)
    fn circle(&self, id: u64) -> Option<(V3, V3, f64)> {
        for ty in ["CIRCLE", "CYLINDRICAL_SURFACE"] {
            if let Some(a) = self.part(id, ty) {
                let (c, z, _) = a.get(1).and_then(|x| self.placement(x))?;
                let r = a.get(2)?.num()?;
                return (r > 0.0).then_some((c, z, r));
            }
        }
        None
    }

    /// id からたどれる実体（番号の順に並ぶ。円・円柱の並びが回によって変わらないように）
    fn reach(&self, start: &[u64]) -> BTreeSet<u64> {
        let mut seen = BTreeSet::new();
        let mut st: Vec<u64> = start.to_vec();
        while let Some(i) = st.pop() {
            if !seen.insert(i) {
                continue;
            }
            if let Some(ps) = self.f.parts(i) {
                for (_, args) in ps {
                    push_refs(args, &mut st);
                }
            }
        }
        seen
    }
}

fn push_refs(args: &[Arg], st: &mut Vec<u64>) {
    for a in args {
        match a {
            Arg::Ref(r) => st.push(*r),
            Arg::List(v) => push_refs(v, st),
            _ => {}
        }
    }
}

/// 円の弧（中心 `c`・軸・半径）: 中心から見た `from` の向きから、軸の周りの正の向きに `w` [rad] 回る
#[derive(Debug, Clone)]
struct Turn {
    c: V3,
    axis: V3,
    r: f64,
    from: V3,
    w: f64,
}

impl Turn {
    /// 弧の始めから見た向き `d` の角 [rad]（0〜2π）
    fn angle(&self, d: V3) -> f64 {
        let y = cross(self.axis, self.from);
        dot(d, y)
            .atan2(dot(d, self.from))
            .rem_euclid(std::f64::consts::TAU)
    }

    /// 弧が、中心から見た向き `d` を通るか
    fn covers(&self, d: V3) -> bool {
        self.angle(d) <= self.w
    }
}

/// 円柱の面
#[derive(Debug, Clone)]
struct CylFace {
    c: V3,
    axis: V3,
    r: f64,
    /// 外向きの法線が軸を向く（穴の内壁）
    inward: bool,
    /// 面の頂点と縁の円の中心（z の範囲を見る）
    pts: Vec<V3>,
    /// 縁に半周以上の弧の円（[`Step::big_arcs`]）がある
    whole: bool,
    /// 縁の円の弧
    turns: Vec<Turn>,
    /// 円柱の面のある STEP で、B スプラインの面から読んだ（ケージのロッドの穴には読まない）
    spline: bool,
}

/// 円すいの面（穴の内壁だけ）。軸の上の `c` で半径 `r`、`axis` の向きに 1 進むと半径が `slope` 増える
#[derive(Debug, Clone)]
struct ConeFace {
    c: V3,
    axis: V3,
    r: f64,
    slope: f64,
    /// 面の頂点と縁の円の中心（z の範囲を見る）
    pts: Vec<V3>,
}

/// 立体 1 つの形（部品の座標か、置き方を当てた共通の座標）
#[derive(Debug, Clone, Default)]
struct Geo {
    circles: Vec<(V3, V3, f64)>,
    /// 半周以上の弧の円（[`Step::big_arcs`]）
    arcs: Vec<(V3, V3, f64)>,
    verts: Vec<V3>,
    cyls: Vec<CylFace>,
    /// 縁が 1 つの円だけの面（円板・球の帽子）: (円の中心, 軸, 半径)。光軸をふさぐ面（ガラスの面）
    caps: Vec<(V3, V3, f64)>,
    /// 平面の面: (面の置き方の点, 外向きの法線)。光を分ける素子の斜めの面を探す（[`fold`]）
    planes: Vec<(V3, V3)>,
    /// 穴の内壁の円すいの面（縁の面取り）
    cones: Vec<ConeFace>,
}

impl Geo {
    fn moved(&self, m: &Rigid) -> Geo {
        Geo {
            circles: self
                .circles
                .iter()
                .map(|(c, a, r)| (m.apply(*c), m.rot(*a), *r))
                .collect(),
            arcs: self
                .arcs
                .iter()
                .map(|(c, a, r)| (m.apply(*c), m.rot(*a), *r))
                .collect(),
            verts: self.verts.iter().map(|p| m.apply(*p)).collect(),
            cyls: self
                .cyls
                .iter()
                .map(|f| CylFace {
                    c: m.apply(f.c),
                    axis: m.rot(f.axis),
                    r: f.r,
                    inward: f.inward,
                    pts: f.pts.iter().map(|p| m.apply(*p)).collect(),
                    whole: f.whole,
                    turns: (f.turns.iter())
                        .map(|t| Turn {
                            c: m.apply(t.c),
                            axis: m.rot(t.axis),
                            from: m.rot(t.from),
                            ..*t
                        })
                        .collect(),
                    spline: f.spline,
                })
                .collect(),
            caps: self
                .caps
                .iter()
                .map(|(c, a, r)| (m.apply(*c), m.rot(*a), *r))
                .collect(),
            planes: self
                .planes
                .iter()
                .map(|(p, n)| (m.apply(*p), m.rot(*n)))
                .collect(),
            cones: self
                .cones
                .iter()
                .map(|f| ConeFace {
                    c: m.apply(f.c),
                    axis: m.rot(f.axis),
                    pts: f.pts.iter().map(|p| m.apply(*p)).collect(),
                    ..*f
                })
                .collect(),
        }
    }
}

/// 立体の名前
const SOLIDS: [&str; 3] = [
    "MANIFOLD_SOLID_BREP",
    "BREP_WITH_VOIDS",
    "SHELL_BASED_SURFACE_MODEL",
];

impl<'a> Step<'a> {
    /// 実体の集まりの円と頂点
    fn geo_of(&self, set: &BTreeSet<u64>) -> Geo {
        let mut g = Geo::default();
        for &j in set {
            if let Some(c) = self.circle(j) {
                g.circles.push(c);
                if self.big.contains(&j) {
                    g.arcs.push(c);
                }
            }
            if let Some(p) = self.part(j, "VERTEX_POINT").and_then(|a| a.get(1)) {
                if let Some(p) = self.point(p) {
                    g.verts.push(p);
                }
            }
        }
        g
    }

    /// 立体の形（部品の座標）
    fn solid_geo(&self, id: u64) -> Geo {
        let set = self.reach(&[id]);
        let mut g = self.geo_of(&set);
        for &j in &set {
            let Some(a) = self
                .part(j, "ADVANCED_FACE")
                .or_else(|| self.part(j, "FACE_SURFACE"))
            else {
                continue;
            };
            let Some(geom) = a.get(2).and_then(Arg::r) else {
                continue;
            };
            if let Some((p, n, _)) = self
                .part(geom, "PLANE")
                .and_then(|pl| pl.get(1))
                .and_then(|x| self.placement(x))
            {
                let same = !matches!(a.get(3), Some(Arg::Bool(false)));
                g.planes.push((p, if same { n } else { scale(n, -1.0) }));
            }
            if let Some(f) = self.cone(a, geom) {
                g.cones.push(f);
                continue;
            }
            if self.part(geom, "CYLINDRICAL_SURFACE").is_none() {
                // B スプラインで描いた円柱
                if let Some(f) = self.splines.then(|| self.spline_cyl(a, geom)).flatten() {
                    g.cyls.push(f);
                    continue;
                }
                // 縁が 1 つの円だけの面（円柱・円錐でない）は帽子
                let one = a.get(1).and_then(Arg::list).is_some_and(|b| b.len() == 1);
                if one && self.part(geom, "CONICAL_SURFACE").is_none() {
                    let mut st = Vec::new();
                    push_refs(std::slice::from_ref(&a[1]), &mut st);
                    let bound = self.reach(&st);
                    // 縁の辺がどれも円であること（ねじの山の螺旋の面は、縁に端の円と線・B スプラインの辺を持つ）
                    let all_circles = bound.iter().all(|&j| {
                        self.part(j, "EDGE_CURVE").is_none_or(|e| {
                            e.get(3)
                                .and_then(Arg::r)
                                .is_some_and(|c| self.part(c, "CIRCLE").is_some())
                        })
                    });
                    if !all_circles {
                        continue;
                    }
                    let fg = self.geo_of(&bound);
                    if let Some(&(c, ax, r)) = fg.circles.first() {
                        let tol = 1e-6 * r + 1e-9;
                        let same = fg.circles.iter().all(|q| {
                            (q.2 - r).abs() <= tol && dot(sub(q.0, c), sub(q.0, c)).sqrt() <= tol
                        });
                        let on_rim = fg.verts.iter().all(|v| {
                            let d = sub(*v, c);
                            let z = dot(d, ax);
                            ((dot(d, d) - z * z).max(0.0).sqrt() - r).abs() <= tol
                        });
                        if same && on_rim {
                            g.caps.push((c, ax, r));
                        }
                    }
                }
                continue;
            }
            let Some((c, axis, r)) = self.circle(geom) else {
                continue;
            };
            let same = !matches!(a.get(3), Some(Arg::Bool(false)));
            let mut st = Vec::new();
            if let Some(b) = a.get(1) {
                push_refs(std::slice::from_ref(b), &mut st);
            }
            let set = self.reach(&st);
            let fg = self.geo_of(&set);
            let pts = fg
                .verts
                .iter()
                .copied()
                .chain(fg.circles.iter().map(|c| c.0))
                .collect();
            g.cyls.push(CylFace {
                c,
                axis,
                r,
                inward: !same,
                pts,
                whole: !fg.arcs.is_empty(),
                turns: self.turns(&set),
                spline: false,
            });
        }
        g
    }

    /// 面 `face` が穴の内壁の円すい（面 `geom` が CONICAL_SURFACE で、外向きの法線が軸を向く）なら、その円すい
    fn cone(&self, face: &[Arg], geom: u64) -> Option<ConeFace> {
        let s = self.part(geom, "CONICAL_SURFACE")?;
        if !matches!(face.get(3), Some(Arg::Bool(false))) {
            return None;
        }
        let (c, axis, _) = s.get(1).and_then(|x| self.placement(x))?;
        let mut st = Vec::new();
        push_refs(std::slice::from_ref(face.get(1)?), &mut st);
        let fg = self.geo_of(&self.reach(&st));
        Some(ConeFace {
            c,
            axis,
            r: s.get(2)?.num()?,
            slope: s.get(3)?.num()?.tan(),
            pts: (fg.verts.iter().copied())
                .chain(fg.circles.iter().map(|c| c.0))
                .collect(),
        })
    }

    /// B スプラインの面が円柱か（[`Step::solid_geo`]）。縁に同じ径で同じ軸の円の辺が光軸の向きに 2 つ以上の位置にあり、
    /// 面の頂点がどれもその円柱の上（光軸の向きは縁の円の間）にあれば円柱とする。外向きの法線が軸を向くか（穴の内壁か）は
    /// 面の形からではなく縁のたどる向きで決める: 面は縁の左にあり（面の外向きの法線の側から見て）、外向きの法線が軸から
    /// 離れる円柱（軸・ボス）では、光軸の向きの下の円を軸の周りに正の向きにたどる
    fn spline_cyl(&self, face: &[Arg], geom: u64) -> Option<CylFace> {
        let spline = self
            .f
            .parts(geom)?
            .iter()
            .any(|(n, _)| n.starts_with("B_SPLINE_SURFACE"));
        if !spline {
            return None;
        }
        // 縁の円の辺: (中心, 軸, 半径, たどる向きが円の向きか)
        let mut circ: Vec<(V3, V3, f64, bool)> = Vec::new();
        for b in face.get(1).and_then(Arg::list)? {
            let fb = self
                .get(b, "FACE_OUTER_BOUND")
                .or_else(|| self.get(b, "FACE_BOUND"))?;
            let bo = !matches!(fb.get(2), Some(Arg::Bool(false)));
            let lp = self.get(fb.get(1)?, "EDGE_LOOP")?;
            for oe in lp.get(1).and_then(Arg::list)? {
                let o = self.get(oe, "ORIENTED_EDGE")?;
                let oo = !matches!(o.get(4), Some(Arg::Bool(false)));
                let e = self.get(o.get(3)?, "EDGE_CURVE")?;
                let es = !matches!(e.get(4), Some(Arg::Bool(false)));
                let Some(ca) = e.get(3).and_then(|x| self.get(x, "CIRCLE")) else {
                    continue;
                };
                let (c, z, _) = ca.get(1).and_then(|x| self.placement(x))?;
                let r = ca.get(2)?.num()?;
                circ.push((c, z, r, (oo == es) == bo));
            }
        }
        let &(c0, a0, r0, _) = circ.first()?;
        let tol = 1e-4 * r0 + 1e-9;
        let rho = |p: V3| {
            let d = sub(p, c0);
            let z = dot(d, a0);
            (dot(d, d) - z * z).max(0.0).sqrt()
        };
        let coax = circ.iter().all(|&(c, a, r, _)| {
            (r - r0).abs() <= tol && dot(a, a0).abs() > 1.0 - 1e-9 && rho(c) <= tol
        });
        if !coax {
            return None;
        }
        // 光軸の向きの位置と、軸 a0 の周りに正の向きにたどるか
        let at: Vec<(f64, bool)> = circ
            .iter()
            .map(|&(c, a, _, fwd)| (dot(sub(c, c0), a0), fwd == (dot(a, a0) > 0.0)))
            .collect();
        let lo = at
            .iter()
            .copied()
            .fold((f64::INFINITY, false), |m, x| if x.0 < m.0 { x } else { m });
        let hi = at.iter().copied().fold(
            (f64::NEG_INFINITY, false),
            |m, x| if x.0 > m.0 { x } else { m },
        );
        if hi.0 - lo.0 <= tol || lo.1 == hi.1 {
            return None;
        }
        let mut st = Vec::new();
        push_refs(std::slice::from_ref(face.get(1)?), &mut st);
        let set = self.reach(&st);
        let fg = self.geo_of(&set);
        let on = fg.verts.iter().all(|v| {
            let z = dot(sub(*v, c0), a0);
            (rho(*v) - r0).abs() <= tol && z >= lo.0 - tol && z <= hi.0 + tol
        });
        if !on {
            return None;
        }
        Some(CylFace {
            c: c0,
            axis: a0,
            r: r0,
            inward: !lo.1,
            pts: fg
                .verts
                .iter()
                .copied()
                .chain(circ.iter().map(|q| q.0))
                .collect(),
            whole: !fg.arcs.is_empty(),
            turns: self.turns(&set),
            spline: !self.spline_only,
        })
    }

    /// 殻ごとに分ける面のモデル（[`Step::instances`]）: 立体の無い STEP の SHELL_BASED_SURFACE_MODEL で、閉じた殻
    /// （CLOSED_SHELL）を持つもの。開いた殻だけの面のモデル（部品ごとの面を開いた殻にする書き出し）は今のまま 1 つの立体
    fn split_model(&self, s: u64) -> Option<&'a Vec<Arg>> {
        let a = self
            .part(s, "SHELL_BASED_SURFACE_MODEL")
            .filter(|_| self.shells_only && self.spline_only)?;
        let closed = a
            .get(1)
            .and_then(Arg::list)?
            .iter()
            .filter_map(Arg::r)
            .any(|sh| self.part(sh, "CLOSED_SHELL").is_some());
        closed.then_some(a)
    }

    /// 立体の殻。外の殻 1 つと、中の殻（`BREP_WITH_VOIDS` の `ORIENTED_CLOSED_SHELL`。空洞でなく部品の外の面が入っている
    /// 書き出しがある）、面のモデルは並んだ殻の全部。面のモデルの殻（[`Step::instances`]）はそれ自身
    fn shells_of(&self, solid: u64) -> Vec<u64> {
        let Some((_, a)) = self
            .f
            .parts(solid)
            .and_then(|ps| ps.iter().find(|(n, _)| SOLIDS.contains(&n.as_str())))
        else {
            return vec![solid];
        };
        a.iter()
            .skip(1)
            .flat_map(|x| x.list().unwrap_or(std::slice::from_ref(x)))
            .filter_map(Arg::r)
            .collect()
    }

    /// 立体を共通の座標に置く変換（組立で同じ部品を何度も使えば、その数だけ）
    fn instances(&self) -> Res<Vec<(u64, Rigid)>> {
        // 番号の順（`iter` の順）
        let solids: Vec<u64> = self
            .f
            .iter()
            .filter(|(_, ps)| ps.iter().any(|(n, _)| SOLIDS.contains(&n.as_str())))
            .map(|(i, _)| i)
            .collect();
        if solids.is_empty() {
            return Ok(Vec::new());
        }
        // 立体の無い STEP の殻の集まりの面のモデル（SHELL_BASED_SURFACE_MODEL）は殻ごとに 1 つの立体とする（組立の全部の
        // 部品を 1 つの面のモデルの殻として書き出す STEP がある。1 つの立体として測ると、部品ごとの穴・ガラスが分からない）。
        // 立体と並ぶ面のモデル（ねじの山の面など）はそのまま
        let mut shells_of: HashMap<u64, u64> = HashMap::new();
        let models: BTreeSet<u64> = solids
            .iter()
            .copied()
            .filter(|s| self.split_model(*s).is_some())
            .collect();
        let solids: Vec<u64> = solids
            .into_iter()
            .flat_map(|s| match self.split_model(s) {
                Some(a) => {
                    let v: Vec<u64> = a
                        .get(1)
                        .and_then(Arg::list)
                        .map(|l| l.iter().filter_map(Arg::r).collect())
                        .unwrap_or_default();
                    for sh in &v {
                        shells_of.insert(*sh, s);
                    }
                    v
                }
                None => vec![s],
            })
            .collect();
        // 表現（…REPRESENTATION）とその項目
        let mut rep_of_solid: HashMap<u64, u64> = HashMap::new();
        let mut reps: Vec<u64> = Vec::new();
        for (id, ps) in self.f.iter() {
            for (n, a) in ps {
                if n.ends_with("REPRESENTATION") && !n.contains("RELATIONSHIP") {
                    if let Some(items) = a.get(1).and_then(Arg::list) {
                        reps.push(id);
                        for it in items.iter().filter_map(Arg::r) {
                            if solids.contains(&it) || models.contains(&it) {
                                rep_of_solid.insert(it, id);
                            }
                        }
                    }
                }
            }
        }
        for (sh, m) in &shells_of {
            if let Some(r) = rep_of_solid.get(m).copied() {
                rep_of_solid.insert(*sh, r);
            }
        }
        // 置き方の無い関係（同じ座標）でつながる表現は同じ組
        let mut uf: HashMap<u64, u64> = reps.iter().map(|r| (*r, *r)).collect();
        fn find(uf: &mut HashMap<u64, u64>, x: u64) -> u64 {
            let mut r = x;
            let mut n = 0;
            while let Some(&p) = uf.get(&r) {
                if p == r || n > 10_000 {
                    break;
                }
                r = p;
                n += 1;
            }
            uf.insert(x, r);
            r
        }
        let mut rels: Vec<(u64, u64, u64, Option<u64>)> = Vec::new(); // (関係, rep1, rep2, 置き方)
        for (id, ps) in self.f.iter() {
            let rr = ps.iter().find(|(n, _)| {
                n == "REPRESENTATION_RELATIONSHIP" || n == "SHAPE_REPRESENTATION_RELATIONSHIP"
            });
            let Some((_, a)) = rr else { continue };
            let (Some(r1), Some(r2)) = (a.get(2).and_then(Arg::r), a.get(3).and_then(Arg::r))
            else {
                continue;
            };
            let tr = ps
                .iter()
                .find(|(n, _)| n == "REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION")
                .and_then(|(_, a)| a.first().and_then(Arg::r));
            rels.push((id, r1, r2, tr));
        }
        for &(_, r1, r2, tr) in &rels {
            if tr.is_none() {
                let a = find(&mut uf, r1);
                let b = find(&mut uf, r2);
                if a != b {
                    uf.insert(a, b);
                }
            }
        }
        // 組立の親子: NEXT_ASSEMBLY_USAGE_OCCURRENCE の子の品の表現
        let mut rep_of_pd: HashMap<u64, Vec<u64>> = HashMap::new();
        let mut child_of_rel: HashMap<u64, u64> = HashMap::new();
        let pds_def = |pds: &Arg| -> Option<u64> {
            self.get(pds, "PRODUCT_DEFINITION_SHAPE")?
                .get(2)
                .and_then(Arg::r)
        };
        for (_, ps) in self.f.iter() {
            for (n, a) in ps {
                if n == "SHAPE_DEFINITION_REPRESENTATION" {
                    if let (Some(d), Some(rep)) =
                        (a.first().and_then(pds_def), a.get(1).and_then(Arg::r))
                    {
                        rep_of_pd.entry(d).or_default().push(rep);
                    }
                }
            }
        }
        for (_, ps) in self.f.iter() {
            for (n, a) in ps {
                if n == "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION" {
                    let (Some(rel), Some(nauo)) =
                        (a.first().and_then(Arg::r), a.get(1).and_then(pds_def))
                    else {
                        continue;
                    };
                    let Some(child_pd) = self
                        .part(nauo, "NEXT_ASSEMBLY_USAGE_OCCURRENCE")
                        .and_then(|v| v.get(4))
                        .and_then(Arg::r)
                    else {
                        continue;
                    };
                    if let Some(rep) = rep_of_pd.get(&child_pd).and_then(|v| v.first()) {
                        child_of_rel.insert(rel, *rep);
                    }
                }
            }
        }
        // 子の組 → (親の組, 子の座標から親の座標へ)
        let mut up: HashMap<u64, Vec<(u64, Rigid)>> = HashMap::new();
        for &(id, r1, r2, tr) in &rels {
            let Some(tr) = tr else { continue };
            let Some(t) = self.part(tr, "ITEM_DEFINED_TRANSFORMATION") else {
                continue;
            };
            let (Some(f1), Some(f2)) = (
                t.get(2).and_then(|x| self.frame(x)),
                t.get(3).and_then(|x| self.frame(x)),
            ) else {
                continue;
            };
            let c1 = find(&mut uf, r1);
            let c2 = find(&mut uf, r2);
            // 子が分からなければ rep_2 を子とする
            let child_is_1 = child_of_rel
                .get(&id)
                .is_some_and(|c| find(&mut uf, *c) == c1);
            let (child, parent, fc, fp) = if child_is_1 {
                (c1, c2, f1, f2)
            } else {
                (c2, c1, f2, f1)
            };
            if child == parent {
                continue;
            }
            up.entry(child)
                .or_default()
                .push((parent, fp.then_after(&fc.inv())));
        }
        // 組 c の、根までの変換（道ごとに 1 つ）を out に足す。`on` は今の道の組、`via` はその間の変換。道の上の組へ
        // 戻る関係は壊れたファイルの循環なので見ない。置き方の数は組を重ねるたびに掛け算で増えるので、上限を超えたら
        // 数え切る前に false
        fn to_root(
            c: u64,
            up: &HashMap<u64, Vec<(u64, Rigid)>>,
            on: &mut Vec<u64>,
            via: &mut Vec<Rigid>,
            room: usize,
            out: &mut Vec<Rigid>,
        ) -> bool {
            on.push(c);
            let mut top = true;
            if on.len() <= MAX_LEVELS {
                for (p, m) in up.get(&c).into_iter().flatten() {
                    if on.contains(p) {
                        continue;
                    }
                    top = false;
                    via.push(*m);
                    let ok = to_root(*p, up, on, via, room, out);
                    via.pop();
                    if !ok {
                        return false;
                    }
                }
            }
            on.pop();
            if top {
                if out.len() >= room {
                    return false;
                }
                out.push(via.iter().rev().fold(Rigid::ID, |q, m| q.then_after(m)));
            }
            true
        }
        let mut out = Vec::new();
        for s in solids {
            let ms = match rep_of_solid.get(&s) {
                Some(r) => {
                    let c = find(&mut uf, *r);
                    let mut v = Vec::new();
                    let room = MAX_INSTANCES.saturating_sub(out.len());
                    if !to_root(c, &up, &mut Vec::new(), &mut Vec::new(), room, &mut v) {
                        return Err(format!(
                            "the STEP assembly places its solids more than {MAX_INSTANCES} times"
                        )
                        .into());
                    }
                    v
                }
                None => vec![Rigid::ID],
            };
            out.extend(ms.into_iter().map(|m| (s, m)));
        }
        Ok(out)
    }
}

/// STEP を測った結果（長さは STEP の単位）
#[derive(Debug, Clone, PartialEq)]
#[doc(hidden)]
pub struct Measure {
    pub thickness: f64,
    /// 径（数か [幅, 高さ]）
    pub diameter: Value,
    pub note: String,
    /// 枠付きの品の枠（ガラスは thickness・diameter）
    pub frame: Option<lensbench_project::MechSpec>,
    /// ガラスと枠が 1 つの立体（ガラスの径は見えている径）
    pub merged: bool,
    /// ガラスの無い機構部品（厚さ・径は枠の長さ・外径）
    pub mech: bool,
    /// 機構部品の付属の止め輪（枠に含めない）
    pub retaining_rings: Vec<RetainingRing>,
    /// 枠・機構部品の座標（STEP の座標・単位）: 光軸の上の点・光軸の向き・局所の x 軸・枠の端の z（光軸の向きの
    /// `dot(p - o, axis)`）。`frame` の寸法はこの座標で測っている
    pub axes: Option<(V3, V3, V3, f64)>,
    /// 測る前に動かした立体の変換（[`Step::instances`] の順。フィルタホイールの穴を光軸へ回した [`measure`] の `wheel`）。
    /// 動かしていなければ空。`frame` は動かした後の形の寸法
    pub moves: Vec<Option<Rigid>>,
}

fn fmt(x: f64) -> String {
    let r = (x * 1e4).round() / 1e4;
    format!("{r}")
}

use super::{Res, RetainingRing};

mod notes;

/// 立体ごとの形（共通の座標）と、全体の円と頂点（立体が無ければ全部の実体から）
fn load(st: &Step) -> Res<(Vec<Geo>, Geo)> {
    let inst = st.instances()?;
    let mut cache: HashMap<u64, Geo> = HashMap::new();
    let geos: Vec<Geo> = inst
        .iter()
        .map(|(s, m)| cache.entry(*s).or_insert_with(|| st.solid_geo(*s)).moved(m))
        .collect();
    let all: Geo = if geos.is_empty() {
        let ids: BTreeSet<u64> = st.f.ids().collect();
        st.geo_of(&ids)
    } else {
        let mut g = Geo::default();
        for x in &geos {
            g.circles.extend(x.circles.iter().copied());
            g.arcs.extend(x.arcs.iter().copied());
            g.verts.extend(x.verts.iter().copied());
        }
        g
    };
    Ok((geos, all))
}

#[doc(hidden)]
pub mod measure;
#[doc(hidden)]
pub mod standards;
pub(crate) use measure::measure;

/// STEP の立体の殻（`CLOSED_SHELL` の実体の番号）ごとの、STEP の座標から部品の座標 [mm] への変換（3 行 4 列、
/// `[R | t]`）。部品の座標は [`measure`] で枠・機構部品として測った座標（z は枠の端から光軸の向き、x は角の部品の
/// 辺に直交）。同じ殻が組立で何度も置かれていれば、置き方ごとに 1 つ
pub(crate) fn shell_poses(f: &StepFile, k: f64, hold: Option<f64>) -> Res<Vec<super::ShellPose>> {
    // 丸めは品を測ったとき（`read_step`）と同じ。保持径の手がかりで光軸を選ぶとき、同じ形の穴（フィルタホイールの穴）が
    // 同じ寸法かを丸めた値で比べるので、丸めないと計算の誤差で別の形になり、品と違う軸（ホイールの中心）に置いてしまう
    let m = measure(f, k, super::round6, hold)?;
    let Some((o, axis, x, z0)) = m.axes else {
        return Err("the mount or mechanical part coordinates can't be found from the STEP (no solid with a bore)".into());
    };
    poses_at(f, k, add(o, scale(axis, z0)), x, axis, &m.moves)
}

/// 光軸を折る部品（[`measure::fold::measure_fold`]）の [`shell_poses`]: 部品の座標は、置いた入る側の部品の座標
/// （z は入る光軸の向きで z = 折れる点の z が折れる点、y は出る光軸の側。lensbench-project の `fold_mech::place`）。
/// `reversed` は出る側の口から入る置き方（`MechSpec::fold_swapped` の寸法の座標）。`hold` は保持する素子の径 [mm]
pub(crate) fn fold_shell_poses(
    f: &StepFile,
    k: f64,
    hold: f64,
    from: super::FoldEntry,
) -> Res<Vec<super::ShellPose>> {
    // 丸めは品を測ったとき（`read_step_fold`）と同じ（fold.z を同じ値にする）
    let (m, fp, d_out) = measure::fold::measure_fold(f, k, super::round6, hold)?
        .ok_or("no folding form in the STEP for the held element")?;
    let (Some((_, d_in, _, _)), Some(spec)) = (m.axes, m.frame) else {
        return Err("the folding part's coordinates can't be found from the STEP".into());
    };
    // 素子の表が外に出たマウント: 測った座標がそのまま部品の座標（reversed は置き方の側で y を逆にする）
    if let (Some(_), Some((o, axis, x, z0))) = (spec.incidence, m.axes) {
        return poses_at(f, k, add(o, scale(axis, z0)), x, axis, &[]);
    }
    // 入る光軸の向きと、出る光軸の向き。素通りするかは STEP の形でなく品が決める（ミラーを付けて折るだけに使う 4 つ口の
    // キューブ、素通りの口が傾いていて測りが読まないキューブ）
    let swapped = |through: bool| {
        let mut m = spec.clone();
        if let Some(x) = &mut m.fold {
            x.through = through;
        }
        m.fold_swapped()
    };
    let (z, out, sp) = match from {
        super::FoldEntry::Entrance => (d_in, d_out, spec),
        super::FoldEntry::Exit => (scale(d_out, -1.0), scale(d_in, -1.0), swapped(false)),
        super::FoldEntry::Opposite => (scale(d_in, -1.0), d_out, swapped(true)),
    };
    let fz = sp.fold.map_or(0.0, |x| x.z);
    let y = unit(sub(out, scale(z, dot(out, z)))).ok_or("the folding part's axes are parallel")?;
    poses_at(f, k, sub(fp, scale(z, fz / k)), cross(y, z), z, &[])
}

/// 部品の座標（STEP の座標の原点 `o`、局所の x 軸 `x`、z 軸 `axis`）への殻ごとの置き方（[`shell_poses`]）。
/// `moves` は測る前に動かした立体の変換（[`Measure::moves`]）
fn poses_at(
    f: &StepFile,
    k: f64,
    o: V3,
    x: V3,
    axis: V3,
    moves: &[Option<Rigid>],
) -> Res<Vec<super::ShellPose>> {
    let y = cross(axis, x);
    let st = Step::new(f, false);
    let mut out = Vec::new();
    for (i, (solid, rg)) in st.instances()?.into_iter().enumerate() {
        let rg = match moves.get(i) {
            Some(Some(m)) => m.then_after(&rg),
            _ => rg,
        };
        let shells = st.shells_of(solid);
        // p → k·B·(R p + t − o)（B の行は x・y・axis）
        let mut mtx = [[0.0; 4]; 3];
        for (i, b) in [x, y, axis].into_iter().enumerate() {
            for (j, v) in mtx[i].iter_mut().take(3).enumerate() {
                *v = k * (0..3).map(|l| b[l] * rg.r[l][j]).sum::<f64>();
            }
            mtx[i][3] = k * dot(b, sub(rg.t, o));
        }
        out.extend(shells.into_iter().map(|s| (s, mtx)));
    }
    Ok(out)
}

trait SubSq {
    fn sub_sq(self, b: f64) -> f64;
}
impl SubSq for f64 {
    /// 負にならない差（丸め誤差で負の平方根を取らない）
    fn sub_sq(self, b: f64) -> f64 {
        (self - b).max(0.0)
    }
}

/// 円の無い品: 頂点（無ければ全部の点）の箱
fn boxed(st: &Step, all: &Geo, sc: impl Fn(f64) -> f64) -> Res<Measure> {
    let pts: Vec<V3> = if all.verts.len() >= 2 {
        all.verts.clone()
    } else {
        st.f.iter()
            .filter_map(|(_, ps)| ps.iter().find(|(n, _)| n == "CARTESIAN_POINT"))
            .filter_map(|(_, a)| a.get(1).and_then(triple))
            .collect()
    };
    if pts.len() < 2 {
        return Err("no points in the STEP".into());
    }
    let mut ext = [0.0; 3];
    for (a, e) in ext.iter_mut().enumerate() {
        let (lo, hi) = pts
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(p[a]), hi.max(p[a]))
            });
        *e = hi - lo;
    }
    ext.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    if ext[0].is_nan() || ext[0] <= 0.0 {
        return Err("the STEP shape has no thickness".into());
    }
    let d = if (ext[1] - ext[2]).abs() < 1e-9 {
        json!(sc(ext[2]))
    } else {
        json!([sc(ext[1]), sc(ext[2])])
    };
    Ok(Measure {
        thickness: sc(ext[0]),
        diameter: d,
        note: format!(
            "no circles, so a box of {} vertices (along the coordinate axes)",
            pts.len()
        ),
        frame: None,
        merged: false,
        mech: false,
        retaining_rings: Vec::new(),
        axes: None,
        moves: Vec::new(),
    })
}
