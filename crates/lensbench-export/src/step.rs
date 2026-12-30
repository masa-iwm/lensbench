//! STEP（ISO 10303-21、AP214）の書き出し: 玉と鏡は B-rep の立体、光線は折れ線、像面などは縁の円。
//!
//! - 球面は SPHERICAL_SURFACE、平面は PLANE、円錐係数・非球面係数のある面は、断面の曲線（3 次の B スプラインで
//!   補間した B_SPLINE_CURVE_WITH_KNOTS）を軸のまわりに回した SURFACE_OF_REVOLUTION。断面の区間の数は
//!   区間の中点のずれが [`OptionsStep::profile_tol`] 以下になるまで倍にする。側面は CYLINDRICAL_SURFACE。
//! - 立体の 2 面が同じ軸の上にないもの（玉の中で偏心・傾きのあるもの）は、側面を 2 つの縁の円を結ぶ線織面
//!   （有理 B スプライン）にする。
//! - トロイダル面（円柱面など）を含む立体は、面を極座標（周 × 半径）の網で補間した B スプライン曲面にし、
//!   縁は曲面の縁の等パラメータ線（B スプライン曲線）、輪と側面は縁の曲線を結ぶ線織面にする。
//! - 矩形の開口に切り出した鏡は、面を x・y の網で補間した B スプライン曲面（平面なら PLANE）、側面を 4 枚の平面にする。
//! - 単位は mm、座標は大域座標。

use std::io::Write;

use lensbench_core::math::*;

use crate::scene::{Face, MechShape, Outline, Scene, Solid};

/// 書き出しの結果
#[derive(Debug, Clone, Default)]
pub struct StepReport {
    pub solids: usize,
    /// 機構部品の輪の立体
    pub mechs: usize,
    pub rays: usize,
    /// 利用者に見せる注意（写した品の STEP の長さを直せなかった実体など）
    pub notes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct OptionsStep {
    /// 非球面の断面を補間する区間の数の最小（トロイダル面の網の細かさにも使う）
    pub profile_segments: usize,
    /// 非球面の断面の補間の許容差 [mm]: 区間の中点で補間の曲線と面のサグの差がこれ以下になるまで区間を倍にする
    /// （上限 [`MAX_PROFILE_SEGMENTS`] 区間）
    pub profile_tol: f64,
    /// 機構部品を、取った品の STEP の立体で書くときの読み手（[`crate::detail`]。None・無い部品は簡易外形）
    pub mech_detail: Option<crate::detail::Details>,
}

impl Default for OptionsStep {
    fn default() -> Self {
        OptionsStep {
            profile_segments: 64,
            profile_tol: 1e-6,
            mech_detail: None,
        }
    }
}

impl crate::step_embed::Sink for Ents {
    fn next_id(&self) -> usize {
        self.lines.len() + 1
    }
    fn push(&mut self, body: String) -> usize {
        self.add(body)
    }
}

/// 機構部品を取った品の STEP の立体で書く（写した立体の番号）。STEP が無いか写せなければ None
fn embed_mech(
    e: &mut Ents,
    m: &MechShape,
    details: &crate::detail::Details,
    notes: &mut Vec<String>,
) -> Option<Vec<usize>> {
    let flip = m.step.as_ref()?.1;
    let d = details.of(m)?;
    let src = d.step.as_ref()?;
    let ents = &*src.file;
    // 部品の座標 → 大域: 裏返しは x 軸のまわりの 180°（z → 長さ − z）
    let len = m.rings.iter().map(|q| q[1]).fold(0.0, f64::max);
    let fr = &m.frame;
    let (r, o) = if flip {
        let mut r = fr.r;
        for row in r.iter_mut() {
            row[1] = -row[1];
            row[2] = -row[2];
        }
        (
            r,
            add(fr.o, scale(lensbench_core::math::col(&fr.r, 2), len)),
        )
    } else {
        (fr.r, fr.o)
    };
    let mut out = Vec::new();
    let mut unscaled = std::collections::BTreeSet::new();
    for (k, (shell, mt)) in src.shells.iter().enumerate() {
        let name = text(&format!("{} detail {}", m.name, k + 1));
        out.push(crate::step_embed::embed_shell(
            e,
            ents,
            (*shell, mt),
            src.unit_mm,
            (&r, o),
            &name,
            real,
            &mut unscaled,
        )?);
    }
    if !unscaled.is_empty() {
        let types: Vec<String> = unscaled.into_iter().collect();
        let (name, types) = (&m.name, types.join(", "));
        notes.push(format!(
            "the STEP of {name} is not in mm; lengths in these entities may be left unscaled: {types}"
        ));
    }
    (!out.is_empty()).then_some(out)
}

/// STEP の実数（小数点と大文字の E が要る）
#[doc(hidden)]
pub fn real(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return "0.".into();
    }
    let s = format!("{:.15E}", v);
    let (m, e) = s.split_once('E').expect("formatted with {:E}");
    let m = m.trim_end_matches('0');
    if e == "0" {
        m.to_string()
    } else {
        format!("{m}E{e}")
    }
}

#[doc(hidden)]
pub fn text(s: &str) -> String {
    // ISO 10303-21 の文字列: ' は '' に、ASCII 以外は \X2\ 形式に
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\'' => o.push_str("''"),
            '\\' => o.push_str("\\\\"),
            c if c.is_ascii() && !c.is_ascii_control() => o.push(c),
            c => {
                let mut b = [0u16; 2];
                o.push_str("\\X2\\");
                for u in c.encode_utf16(&mut b) {
                    o.push_str(&format!("{:04X}", u));
                }
                o.push_str("\\X0\\");
            }
        }
    }
    o
}

struct Ents {
    lines: Vec<String>,
}

impl Ents {
    fn add(&mut self, s: String) -> usize {
        self.lines.push(s);
        self.lines.len()
    }
    fn point(&mut self, p: V3) -> usize {
        self.add(format!(
            "CARTESIAN_POINT('',({},{},{}))",
            real(p[0]),
            real(p[1]),
            real(p[2])
        ))
    }
    fn dir(&mut self, d: V3) -> usize {
        self.add(format!(
            "DIRECTION('',({},{},{}))",
            real(d[0]),
            real(d[1]),
            real(d[2])
        ))
    }
    fn axis2(&mut self, o: V3, z: V3, x: V3) -> usize {
        let p = self.point(o);
        let a = self.dir(z);
        let r = self.dir(x);
        self.add(format!("AXIS2_PLACEMENT_3D('',#{p},#{a},#{r})"))
    }
}

/// 3 次の B スプラインの基底関数 N_{i,3}(u)（Cox–de Boor）
fn basis(knots: &[f64], i: usize, p: usize, u: f64) -> f64 {
    if p == 0 {
        let last = knots[knots.len() - 1];
        if (knots[i] <= u && u < knots[i + 1]) || (u == last && knots[i] < u && u <= knots[i + 1]) {
            return 1.0;
        }
        return 0.0;
    }
    let mut v = 0.0;
    let d1 = knots[i + p] - knots[i];
    if d1 > 0.0 {
        v += (u - knots[i]) / d1 * basis(knots, i, p - 1, u);
    }
    let d2 = knots[i + p + 1] - knots[i + 1];
    if d2 > 0.0 {
        v += (knots[i + p + 1] - u) / d2 * basis(knots, i + 1, p - 1, u);
    }
    v
}

/// 点列を通る 3 次の B スプライン（等間隔のパラメータ、平均の節点）。制御点と節点を返す
pub fn interpolate(q: &[[f64; 2]]) -> (Vec<[f64; 2]>, Vec<f64>) {
    let v: Vec<Vec<f64>> = q.iter().map(|p| p.to_vec()).collect();
    let (c, k) = interpolate_n(&v);
    (c.iter().map(|p| [p[0], p[1]]).collect(), k)
}

/// 3 次元の点列の補間（[`interpolate`] と同じ節点）
fn interpolate3(q: &[V3]) -> (Vec<V3>, Vec<f64>) {
    let v: Vec<Vec<f64>> = q.iter().map(|p| p.to_vec()).collect();
    let (c, k) = interpolate_n(&v);
    (c.iter().map(|p| [p[0], p[1], p[2]]).collect(), k)
}

/// 任意の次元の点列の補間
fn interpolate_n(q: &[Vec<f64>]) -> (Vec<Vec<f64>>, Vec<f64>) {
    const P: usize = 3;
    let n = q.len() - 1;
    assert!(n >= P);
    let dim = q[0].len();
    let u: Vec<f64> = (0..=n).map(|k| k as f64 / n as f64).collect();
    let mut knots = vec![0.0; P + 1];
    for j in 1..=(n - P) {
        knots.push(u[j..j + P].iter().sum::<f64>() / P as f64);
    }
    knots.extend([1.0; P + 1]);
    // 連立方程式 N P = Q。N は帯行列（行 k の 0 でない列は k−P〜k+P）で、全正値なので枢軸の入れ替えなしの
    // 消去が安定（de Boor）。帯だけを持ち O(n) で解く
    let m = n + 1;
    const W: usize = 2 * P + 1;
    let mut a: Vec<[f64; W]> = (0..m)
        .map(|k| {
            let mut row = [0.0; W];
            for (j, x) in row.iter_mut().enumerate() {
                if let Some(i) = (k + j).checked_sub(P).filter(|&i| i < m) {
                    *x = basis(&knots, i, P, u[k]);
                }
            }
            row
        })
        .collect();
    let mut b: Vec<Vec<f64>> = q.to_vec();
    for c in 0..m {
        for r in c + 1..m.min(c + P + 1) {
            let f = a[r][c + P - r] / a[c][P];
            if f != 0.0 {
                for k in c..m.min(c + P + 1) {
                    a[r][k + P - r] -= f * a[c][k + P - c];
                }
                let (top, bot) = b.split_at_mut(r);
                for d in 0..dim {
                    bot[0][d] -= f * top[c][d];
                }
            }
        }
    }
    let mut x = vec![vec![0.0; dim]; m];
    for r in (0..m).rev() {
        let mut s = b[r].clone();
        for k in r + 1..m.min(r + P + 1) {
            for d in 0..dim {
                s[d] -= a[r][k + P - r] * x[k][d];
            }
        }
        x[r] = s.iter().map(|v| v / a[r][P]).collect();
    }
    // 端の制御点は端の点そのもの（隣の面と共有する縁の曲線が丸めでずれないよう）
    x[0] = q[0].clone();
    x[n] = q[n].clone();
    (x, knots)
}

/// B スプラインの点（テスト用）
pub fn bspline_eval(ctrl: &[[f64; 2]], knots: &[f64], u: f64) -> [f64; 2] {
    let mut s = [0.0; 2];
    for (i, c) in ctrl.iter().enumerate() {
        let b = basis(knots, i, 3, u);
        s[0] += b * c[0];
        s[1] += b * c[1];
    }
    s
}

/// 面の幾何（ADVANCED_FACE の面と、その自然な法線が頂点で外向きと同じ向きか）
/// 回転面は縁 rim の頂点（基準 x の向き、θ = 0）から頂点の極までの断面の辺（継ぎ目）も返す
fn surface(
    e: &mut Ents,
    f: &Face,
    outward: V3,
    o: &OptionsStep,
    x: V3,
    rim: &Circle,
) -> (usize, bool, Option<usize>) {
    let z = f.axis();
    let vtx = f.frame.o;
    if f.c == 0.0 && f.is_spherical() {
        let a = e.axis2(vtx, z, x);
        let s = e.add(format!("PLANE('',#{a})"));
        return (s, dot(z, outward) > 0.0, None);
    }
    if f.is_spherical() {
        let r = 1.0 / f.c;
        let a = e.axis2(add(vtx, scale(z, r)), z, x);
        let s = e.add(format!("SPHERICAL_SURFACE('',#{a},{})", real(r.abs())));
        // 球の法線は中心から外へ: 頂点では −sign(R)·z
        return (s, dot(scale(z, -r.signum()), outward) > 0.0, None);
    }
    // 回転面: 断面（局所 xz 面、r = 0〜semi）を補間した B スプラインの曲線を軸のまわりに回す
    let (ctrl, knots) = profile(f, o);
    let (m, k) = knot_lists(&knots);
    let pts: Vec<String> = ctrl
        .iter()
        .map(|c| {
            format!(
                "#{}",
                e.point(add(add(vtx, scale(z, c[1])), scale(x, c[0])))
            )
        })
        .collect();
    let curve = e.add(format!(
        "B_SPLINE_CURVE_WITH_KNOTS('',3,({}),.UNSPECIFIED.,.F.,.F.,({m}),({k}),.UNSPECIFIED.)",
        pts.join(",")
    ));
    let (po, pz) = (e.point(vtx), e.dir(z));
    let ax = e.add(format!("AXIS1_PLACEMENT('',#{po},#{pz})"));
    let s = e.add(format!("SURFACE_OF_REVOLUTION('',#{curve},#{ax})"));
    // 継ぎ目: 極（頂点）→ 縁の頂点の断面の辺。面の輪郭は縁の円と継ぎ目の行き帰り（周期の面を閉じる）
    let pole = e.add(format!("VERTEX_POINT('',#{po})"));
    let seam = e.add(format!(
        "EDGE_CURVE('',#{pole},#{},#{curve},.T.)",
        rim.vertex
    ));
    // u は軸のまわりに反時計回り、v は断面に沿って外へ: S_u × S_v は頂点の近くで −z
    (s, dot(scale(z, -1.0), outward) > 0.0, Some(seam))
}

/// 断面の区間の数の上限
pub const MAX_PROFILE_SEGMENTS: usize = 4096;

/// 非球面の断面（r = 0〜semi の (r, サグ)）を補間した 3 次の B スプライン（制御点・節点）。区間の中点で曲線の点
/// (r′, z′) と面のサグ sag(r′) の差が許容差を超えれば区間を倍にする
pub fn profile(f: &Face, o: &OptionsStep) -> (Vec<[f64; 2]>, Vec<f64>) {
    let mut n = o.profile_segments.max(4);
    loop {
        let q: Vec<[f64; 2]> = (0..=n)
            .map(|k| {
                let r = f.semi * k as f64 / n as f64;
                [r, f.sag(r)]
            })
            .collect();
        let (ctrl, knots) = interpolate(&q);
        let err = (0..n)
            .map(|k| {
                let p = bspline_eval(&ctrl, &knots, (k as f64 + 0.5) / n as f64);
                (p[1] - f.sag(p[0].clamp(0.0, f.semi))).abs()
            })
            .fold(0.0, f64::max);
        if err <= o.profile_tol || n >= MAX_PROFILE_SEGMENTS {
            return (ctrl, knots);
        }
        n *= 2;
    }
}

/// 円を有理 2 次の B スプラインで表す 9 点（正方形の辺の中点と角、角の重みは 1/√2）
const CIRCLE9: [(f64, f64, f64); 9] = {
    const H: f64 = std::f64::consts::FRAC_1_SQRT_2;
    [
        (1.0, 0.0, 1.0),
        (1.0, 1.0, H),
        (0.0, 1.0, 1.0),
        (-1.0, 1.0, H),
        (-1.0, 0.0, 1.0),
        (-1.0, -1.0, H),
        (0.0, -1.0, 1.0),
        (1.0, -1.0, H),
        (1.0, 0.0, 1.0),
    ]
};

/// 軸 A の上の円（立体の座標系: 原点 o、軸 a、基準 x）
struct Circle {
    edge: usize,
    /// 縁の頂点（θ = 0 の点）
    vertex: usize,
}

fn circle(e: &mut Ents, o: V3, a: V3, x: V3, z: f64, r: f64) -> Circle {
    let c0 = add(o, scale(a, z));
    let pl = e.axis2(c0, a, x);
    let cu = e.add(format!("CIRCLE('',#{pl},{})", real(r)));
    let p = e.point(add(c0, scale(x, r)));
    let v = e.add(format!("VERTEX_POINT('',#{p})"));
    let edge = e.add(format!("EDGE_CURVE('',#{v},#{v},#{cu},.T.)"));
    Circle { edge, vertex: v }
}

/// 外向きの法線 n の面で、軸 a のまわりに反時計回りの円をたどる向き（外周なら T）
fn loop_sense(n_dot_a: f64, outer: bool) -> bool {
    (n_dot_a > 0.0) == outer
}

fn bound(e: &mut Ents, c: &Circle, sense: bool, outer: bool) -> usize {
    let oe = e.add(format!(
        "ORIENTED_EDGE('',*,*,#{},{})",
        c.edge,
        if sense { ".T." } else { ".F." }
    ));
    let l = e.add(format!("EDGE_LOOP('',(#{oe}))"));
    let kind = if outer {
        "FACE_OUTER_BOUND"
    } else {
        "FACE_BOUND"
    };
    e.add(format!("{kind}('',#{l},.T.)"))
}

/// 回転面の外周: 縁の円、継ぎ目を縁から極へ、極から縁へ（同じ辺を逆向きに 2 度）
fn bound_seam(e: &mut Ents, c: &Circle, sense: bool, seam: usize) -> usize {
    let t = |b: bool| if b { ".T." } else { ".F." };
    let oc = e.add(format!("ORIENTED_EDGE('',*,*,#{},{})", c.edge, t(sense)));
    let back = e.add(format!("ORIENTED_EDGE('',*,*,#{seam},.F.)"));
    let out = e.add(format!("ORIENTED_EDGE('',*,*,#{seam},.T.)"));
    let l = e.add(format!("EDGE_LOOP('',(#{oc},#{back},#{out}))"));
    e.add(format!("FACE_OUTER_BOUND('',#{l},.T.)"))
}

fn face(e: &mut Ents, bounds: &[usize], surf: usize, same: bool) -> usize {
    let b: Vec<String> = bounds.iter().map(|x| format!("#{x}")).collect();
    e.add(format!(
        "ADVANCED_FACE('',({}),#{surf},{})",
        b.join(","),
        if same { ".T." } else { ".F." }
    ))
}

/// 円の座標系（中心の軸の原点・軸・基準の向き）
#[derive(Clone, Copy)]
struct Axes {
    o: V3,
    a: V3,
    x: V3,
}

/// 2 つの円（同じ向きにたどる）を結ぶ線織面（有理 B スプライン、u: 周 2 次、v: 前→後 1 次）
fn ruled(e: &mut Ents, c0: (Axes, f64, f64), c1: (Axes, f64, f64)) -> usize {
    let mut rows = Vec::new();
    let mut ws = Vec::new();
    for &(cx, cy, w) in &CIRCLE9 {
        let mut row = Vec::new();
        for &(ax, z, r) in [&c0, &c1] {
            let y = cross(ax.a, ax.x);
            let p = add(
                add(ax.o, scale(ax.a, z)),
                add(scale(ax.x, r * cx), scale(y, r * cy)),
            );
            row.push(format!("#{}", e.point(p)));
        }
        rows.push(format!("({})", row.join(",")));
        ws.push(format!("({},{})", real(w), real(w)));
    }
    e.add(format!(
        "(BOUNDED_SURFACE()B_SPLINE_SURFACE(2,1,({}),.UNSPECIFIED.,.T.,.F.,.F.)\
B_SPLINE_SURFACE_WITH_KNOTS((3,2,2,2,3),(2,2),(0.,0.25,0.5,0.75,1.),(0.,1.),.UNSPECIFIED.)\
GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_SURFACE(({}))REPRESENTATION_ITEM('')SURFACE())",
        rows.join(","),
        ws.join(",")
    ))
}

/// 凸多面体を MANIFOLD_SOLID_BREP にする（平面と直線の辺。辺は隣の面と共有する）
fn solid_poly(e: &mut Ents, name: &str, p: &crate::scene::Poly) -> usize {
    let verts: Vec<usize> = p
        .pts
        .iter()
        .map(|&q| {
            let c = e.point(q);
            e.add(format!("VERTEX_POINT('',#{c})"))
        })
        .collect();
    let mut edges: std::collections::HashMap<(usize, usize), usize> = Default::default();
    let mut faces = Vec::new();
    for (nv, f) in &p.faces {
        let mut oes = Vec::new();
        for k in 0..f.len() {
            let (a, b) = (f[k], f[(k + 1) % f.len()]);
            let key = (a.min(b), a.max(b));
            let ed = match edges.get(&key) {
                Some(&x) => x,
                None => {
                    let (i, j) = key;
                    let d = sub(p.pts[j], p.pts[i]);
                    let len = norm(d);
                    let c = e.point(p.pts[i]);
                    let dr = e.dir(normalize(d));
                    let v = e.add(format!("VECTOR('',#{dr},{})", real(len)));
                    let l = e.add(format!("LINE('',#{c},#{v})"));
                    let x = e.add(format!(
                        "EDGE_CURVE('',#{},#{},#{l},.T.)",
                        verts[i], verts[j]
                    ));
                    edges.insert(key, x);
                    x
                }
            };
            oes.push(e.add(format!(
                "ORIENTED_EDGE('',*,*,#{ed},{})",
                if a < b { ".T." } else { ".F." }
            )));
        }
        let ol: Vec<String> = oes.iter().map(|x| format!("#{x}")).collect();
        let lp = e.add(format!("EDGE_LOOP('',({}))", ol.join(",")));
        let bd = e.add(format!("FACE_OUTER_BOUND('',#{lp},.T.)"));
        let q0 = p.pts[f[0]];
        let x = normalize(sub(p.pts[f[1]], q0));
        let pa = e.axis2(q0, *nv, x);
        let pl = e.add(format!("PLANE('',#{pa})"));
        faces.push(e.add(format!("ADVANCED_FACE('',(#{bd}),#{pl},.T.)")));
    }
    let fl: Vec<String> = faces.iter().map(|x| format!("#{x}")).collect();
    let shell = e.add(format!("CLOSED_SHELL('',({}))", fl.join(",")));
    e.add(format!("MANIFOLD_SOLID_BREP('{}',#{shell})", text(name)))
}

/// 立体を MANIFOLD_SOLID_BREP にする
fn solid(e: &mut Ents, sd: &Solid, o: &OptionsStep) -> usize {
    if let Some(p) = &sd.poly {
        return solid_poly(e, &sd.name, p);
    }
    let dir = sd.direction();
    let fa = Axes {
        o: sd.front.frame.o,
        a: sd.front.axis(),
        x: col(&sd.front.frame.r, 0),
    };
    // 後ろの面の円は、軸を前の面の軸と同じ側へ向け、基準を前の面の x に近づける（線織面がねじれないよう）
    let mut ab = sd.back.axis();
    if dot(ab, fa.a) < 0.0 {
        ab = scale(ab, -1.0);
    }
    let ba = Axes {
        o: sd.back.frame.o,
        a: ab,
        x: sd.back_basis().0,
    };
    let coax = sd.coaxial();
    let mut faces = Vec::new();
    // 通しの穴（共軸の立体で、穴が両面の光学面の中にあるときだけ。前の面の局所の円を軸に沿って後ろの面へ）
    let holes = sd
        .hole
        .filter(|_| coax)
        .and_then(|(c, rh)| hole_rings(sd, c, rh, o.profile_segments.max(32)));
    let mut hole_edges: Vec<(Circle, Ring)> = Vec::new();
    // 前の面・後ろの面（外向きは立体の向きで −dir、+dir）
    let mut rims: Vec<(Circle, Axes, f64)> = Vec::new();
    for (k, (f, ax, s)) in [(&sd.front, fa, -dir), (&sd.back, ba, dir)]
        .into_iter()
        .enumerate()
    {
        let outward = scale(ax.a, s);
        let semi = if f.semi > 0.0 { f.semi } else { sd.rim };
        let flat = Face { semi, ..f.clone() };
        let zc = dot(sub(flat.point(semi, 0.0), ax.o), ax.a);
        let inner = circle(e, ax.o, ax.a, ax.x, zc, semi);
        let (srf, same, seam) = if f.semi > 0.0 {
            surface(e, &flat, outward, o, ax.x, &inner)
        } else {
            let pa = e.axis2(add(ax.o, scale(ax.a, zc)), ax.a, ax.x);
            (e.add(format!("PLANE('',#{pa})")), s > 0.0, None)
        };
        let b = match seam {
            Some(sm) => bound_seam(e, &inner, loop_sense(s, true), sm),
            None => bound(e, &inner, loop_sense(s, true), true),
        };
        let mut bs = vec![b];
        if let Some(h) = &holes {
            // 穴の縁（面の上の点を補間した曲線。軸のまわりに反時計回り）は内側の輪郭
            let edge = spline_edge(e, &h[k]);
            bs.push(bound(e, &edge, loop_sense(s, false), false));
            hole_edges.push((
                edge,
                Ring {
                    ctrl: h[k].ctrl.clone(),
                    knots: h[k].knots.clone(),
                },
            ));
        }
        faces.push(face(e, &bs, srf, same));
        if sd.rim > semi * (1.0 + 1e-12) {
            // 平らな輪
            let outer = circle(e, ax.o, ax.a, ax.x, zc, sd.rim);
            let pa = e.axis2(add(ax.o, scale(ax.a, zc)), ax.a, ax.x);
            let pl = e.add(format!("PLANE('',#{pa})"));
            let bo = bound(e, &outer, loop_sense(s, true), true);
            let bi = bound(e, &inner, loop_sense(s, false), false);
            faces.push(face(e, &[bo, bi], pl, s > 0.0));
            rims.push((outer, ax, zc));
        } else {
            rims.push((inner, ax, zc));
        }
    }
    // 側面: 外向きの法線で、前の面の軸の向きに見て手前の円を反時計回り
    let zf = rims[0].2;
    let zb = dot(sub(add(ba.o, scale(ba.a, rims[1].2)), fa.o), fa.a);
    let lo_is_front = zf <= zb;
    let (cl, ch) = if lo_is_front {
        (&rims[0].0, &rims[1].0)
    } else {
        (&rims[1].0, &rims[0].0)
    };
    let (srf, same) = if coax {
        let pa = e.axis2(add(fa.o, scale(fa.a, zf.min(zb))), fa.a, fa.x);
        (
            e.add(format!("CYLINDRICAL_SURFACE('',#{pa},{})", real(sd.rim))),
            true,
        )
    } else {
        // v は前→後。自然な法線 S_u × S_v は、前が手前なら外向き
        (
            ruled(e, (fa, rims[0].2, sd.rim), (ba, rims[1].2, sd.rim)),
            lo_is_front,
        )
    };
    let b1 = bound(e, cl, true, true);
    let b2 = bound(e, ch, false, false);
    faces.push(face(e, &[b1, b2], srf, same));
    if let [(ef, rf), (eb, rb)] = hole_edges.as_slice() {
        // 穴の壁: 前後の穴の縁を結ぶ線織面。外向き（立体の外）は穴の軸の向きなので、外の側面と向きを逆に
        let srf = spline_ruled(e, rf, rb);
        let (hl, hh) = if lo_is_front { (ef, eb) } else { (eb, ef) };
        let b1 = bound(e, hl, false, true);
        let b2 = bound(e, hh, true, false);
        faces.push(face(e, &[b1, b2], srf, !lo_is_front));
    }
    let fl: Vec<String> = faces.iter().map(|x| format!("#{x}")).collect();
    let shell = e.add(format!("CLOSED_SHELL('',({}))", fl.join(",")));
    e.add(format!(
        "MANIFOLD_SOLID_BREP('{}',#{shell})",
        text(&sd.name)
    ))
}

/// 通しの穴（前の面の描く円の局所の中心 c、半径 rh）の前後の面の上の縁の曲線。前の面の点を前の面の軸に沿って
/// 後ろの面へ移す（共軸の立体）。穴が両面の光学面（semi）の中に無いとき、どちらかの面が回転面（非球面・円錐）の
/// ときは None（回転面の輪郭は極から縁への継ぎ目を通るので、穴が極を囲む・継ぎ目を横切ると立体が壊れる）
fn hole_rings(sd: &Solid, c: [f64; 2], rh: f64, m: usize) -> Option<[Ring; 2]> {
    let inside = |f: &Face| {
        let semi = if f.semi > 0.0 { f.semi } else { sd.rim };
        let seamless = f.semi <= 0.0 || f.is_spherical();
        seamless && rh > 0.0 && c[0].hypot(c[1]) + rh < semi * (1.0 - 1e-9)
    };
    if !inside(&sd.front) || !inside(&sd.back) {
        return None;
    }
    let fl = |f: &Face| Face {
        semi: if f.semi > 0.0 { f.semi } else { sd.rim },
        ..f.clone()
    };
    let (front, back) = (fl(&sd.front), fl(&sd.back));
    let mut rings = Vec::new();
    for k in 0..2 {
        let q: Vec<V3> = (0..=m)
            .map(|i| {
                let th = std::f64::consts::TAU * (i % m) as f64 / m as f64;
                let (x, y) = (c[0] + rh * th.cos(), c[1] + rh * th.sin());
                let p = front.point(x, y);
                if k == 0 {
                    return p;
                }
                // 後ろの面の局所座標（描く円の中心から）での同じ軸の上の点
                let l = mtv(&back.frame.r, sub(p, back.frame.o));
                back.point(l[0] - back.off[0], l[1] - back.off[1])
            })
            .collect();
        let (ctrl, knots) = interpolate3(&q);
        rings.push(Ring { ctrl, knots });
    }
    let b = rings.pop()?;
    let f = rings.pop()?;
    Some([f, b])
}

/// 機構部品の輪 [z0, z1, 内側の半径, 外側の半径] の立体（外側・内側の円柱の面と両端の平面の輪）
fn solid_ring(e: &mut Ents, m: &MechShape, k: usize, q: [f64; 4]) -> usize {
    if m.square {
        return solid_square_ring(e, m, k, q);
    }
    let (o, a, x) = (
        m.frame.o,
        m.axis(),
        lensbench_core::math::col(&m.frame.r, 0),
    );
    let hollow = q[2] > 0.0;
    let ol = circle(e, o, a, x, q[0], q[3]);
    let oh = circle(e, o, a, x, q[1], q[3]);
    let mut faces = Vec::new();
    // 両端の平面（前は外向き −a、後ろは +a）
    for (z, s, c) in [(q[0], -1.0, &ol), (q[1], 1.0, &oh)] {
        let pa = e.axis2(add(o, scale(a, z)), a, x);
        let pl = e.add(format!("PLANE('',#{pa})"));
        let mut b = vec![bound(e, c, loop_sense(s, true), true)];
        if hollow {
            let ic = circle(e, o, a, x, z, q[2]);
            b.push(bound(e, &ic, loop_sense(s, false), false));
            faces.push((face(e, &b, pl, s > 0.0), Some(ic)));
        } else {
            faces.push((face(e, &b, pl, s > 0.0), None));
        }
    }
    let mut fl: Vec<usize> = faces.iter().map(|f| f.0).collect();
    // 外側の円柱（外向き）
    let pa = e.axis2(add(o, scale(a, q[0])), a, x);
    let cy = e.add(format!("CYLINDRICAL_SURFACE('',#{pa},{})", real(q[3])));
    let b1 = bound(e, &ol, true, true);
    let b2 = bound(e, &oh, false, false);
    fl.push(face(e, &[b1, b2], cy, true));
    // 内側の円柱（法線は軸向きなので、円柱の自然な向きと逆）
    if let (Some(il), Some(ih)) = (&faces[0].1, &faces[1].1) {
        let pa = e.axis2(add(o, scale(a, q[0])), a, x);
        let cy = e.add(format!("CYLINDRICAL_SURFACE('',#{pa},{})", real(q[2])));
        let b1 = bound(e, il, false, true);
        let b2 = bound(e, ih, true, false);
        fl.push(face(e, &[b1, b2], cy, false));
    }
    let fs: Vec<String> = fl.iter().map(|x| format!("#{x}")).collect();
    let shell = e.add(format!("CLOSED_SHELL('',({}))", fs.join(",")));
    e.add(format!(
        "MANIFOLD_SOLID_BREP('{}',#{shell})",
        text(&format!("{} {}", m.name, k + 1))
    ))
}

/// 点 p0（頂点 v0）から p1（v1）への直線の辺
fn line_edge(e: &mut Ents, p0: V3, p1: V3, v0: usize, v1: usize) -> usize {
    let d = sub(p1, p0);
    let c = e.point(p0);
    let dr = e.dir(normalize(d));
    let v = e.add(format!("VECTOR('',#{dr},{})", real(norm(d))));
    let l = e.add(format!("LINE('',#{c},#{v})"));
    e.add(format!("EDGE_CURVE('',#{v0},#{v1},#{l},.T.)"))
}

fn oriented(e: &mut Ents, edge: usize, sense: bool) -> usize {
    e.add(format!(
        "ORIENTED_EDGE('',*,*,#{edge},{})",
        if sense { ".T." } else { ".F." }
    ))
}

/// 向きを付けた辺の並びの輪郭（面の外周か内側）
fn edge_loop(e: &mut Ents, oes: &[usize], outer: bool) -> usize {
    let l: Vec<String> = oes.iter().map(|x| format!("#{x}")).collect();
    let l = e.add(format!("EDGE_LOOP('',({}))", l.join(",")));
    let kind = if outer {
        "FACE_OUTER_BOUND"
    } else {
        "FACE_BOUND"
    };
    e.add(format!("{kind}('',#{l},.T.)"))
}

/// 角の機構部品の輪: 正方形の柱（一辺 2·q[3]、辺は局所の x・y 軸に沿う）から内側の円柱を抜いた立体
fn solid_square_ring(e: &mut Ents, m: &MechShape, k: usize, q: [f64; 4]) -> usize {
    let (o, a) = (m.frame.o, m.axis());
    let x = lensbench_core::math::col(&m.frame.r, 0);
    let y = lensbench_core::math::col(&m.frame.r, 1);
    let h = q[3];
    let hollow = q[2] > 0.0;
    // 角（軸のまわりに反時計回り）
    let cs = [[h, h], [-h, h], [-h, -h], [h, -h]];
    let at = |c: [f64; 2], z: f64| add(add(o, scale(a, z)), add(scale(x, c[0]), scale(y, c[1])));
    let mut vs = [[0usize; 4]; 2];
    for (i, z) in [q[0], q[1]].into_iter().enumerate() {
        for j in 0..4 {
            let p = e.point(at(cs[j], z));
            vs[i][j] = e.add(format!("VERTEX_POINT('',#{p})"));
        }
    }
    // 前後の端の辺（角 j → j+1）と、縦の辺（前 → 後ろ）
    let mut ring_e = [[0usize; 4]; 2];
    for (i, z) in [q[0], q[1]].into_iter().enumerate() {
        for j in 0..4 {
            let j1 = (j + 1) % 4;
            ring_e[i][j] = line_edge(e, at(cs[j], z), at(cs[j1], z), vs[i][j], vs[i][j1]);
        }
    }
    let mut vert_e = [0usize; 4];
    for j in 0..4 {
        vert_e[j] = line_edge(e, at(cs[j], q[0]), at(cs[j], q[1]), vs[0][j], vs[1][j]);
    }
    let mut fl = Vec::new();
    let mut inner = Vec::new();
    // 両端の平面（前は外向き −a で周を時計回り、後ろは +a で反時計回り）
    for (i, z, s) in [(0usize, q[0], -1.0), (1, q[1], 1.0)] {
        let pa = e.axis2(add(o, scale(a, z)), a, x);
        let pl = e.add(format!("PLANE('',#{pa})"));
        let oes: Vec<usize> = if s > 0.0 {
            (0..4).map(|j| oriented(e, ring_e[i][j], true)).collect()
        } else {
            (0..4)
                .rev()
                .map(|j| oriented(e, ring_e[i][j], false))
                .collect()
        };
        let mut b = vec![edge_loop(e, &oes, true)];
        if hollow {
            let ic = circle(e, o, a, x, z, q[2]);
            b.push(bound(e, &ic, loop_sense(s, false), false));
            inner.push(ic);
        }
        fl.push(face(e, &b, pl, s > 0.0));
    }
    // 4 つの側面（外向き）: 前の辺 → 次の角の縦の辺 → 後ろの辺を戻る → この角の縦の辺を戻る
    for j in 0..4 {
        let j1 = (j + 1) % 4;
        let c = cs[j];
        let c1 = cs[j1];
        let n = normalize(add(scale(x, c[0] + c1[0]), scale(y, c[1] + c1[1])));
        let mid = scale(add(at(c, q[0]), at(c1, q[0])), 0.5);
        let pa = e.axis2(mid, n, a);
        let pl = e.add(format!("PLANE('',#{pa})"));
        let oes = [
            oriented(e, ring_e[0][j], true),
            oriented(e, vert_e[j1], true),
            oriented(e, ring_e[1][j], false),
            oriented(e, vert_e[j], false),
        ];
        let b = edge_loop(e, &oes, true);
        fl.push(face(e, &[b], pl, true));
    }
    // 内側の円柱（法線は軸向き）
    if let [il, ih] = &inner[..] {
        let pa = e.axis2(add(o, scale(a, q[0])), a, x);
        let cy = e.add(format!("CYLINDRICAL_SURFACE('',#{pa},{})", real(q[2])));
        let b1 = bound(e, il, false, true);
        let b2 = bound(e, ih, true, false);
        fl.push(face(e, &[b1, b2], cy, false));
    }
    let fs: Vec<String> = fl.iter().map(|x| format!("#{x}")).collect();
    let shell = e.add(format!("CLOSED_SHELL('',({}))", fs.join(",")));
    e.add(format!(
        "MANIFOLD_SOLID_BREP('{}',#{shell})",
        text(&format!("{} {}", m.name, k + 1))
    ))
}

/// 節点を重複度でまとめた (重複度, 値) の STEP の書き方
fn knot_lists(knots: &[f64]) -> (String, String) {
    let mut kv: Vec<(f64, usize)> = Vec::new();
    for &k in knots {
        match kv.last_mut() {
            Some((v, m)) if *v == k => *m += 1,
            _ => kv.push((k, 1)),
        }
    }
    let m: Vec<String> = kv.iter().map(|(_, m)| m.to_string()).collect();
    let k: Vec<String> = kv.iter().map(|(v, _)| real(*v)).collect();
    (m.join(","), k.join(","))
}

/// 周の向き（u、θ = 0〜2π）に補間した閉じた曲線の制御点・節点
struct Ring {
    ctrl: Vec<V3>,
    knots: Vec<f64>,
}

/// 縁の曲線（3 次の B スプライン）の辺。頂点は θ = 0 の点
fn spline_edge(e: &mut Ents, r: &Ring) -> Circle {
    let pts: Vec<String> = r.ctrl.iter().map(|&p| format!("#{}", e.point(p))).collect();
    let (m, k) = knot_lists(&r.knots);
    let cu = e.add(format!(
        "B_SPLINE_CURVE_WITH_KNOTS('',3,({}),.UNSPECIFIED.,.T.,.F.,({m}),({k}),.UNSPECIFIED.)",
        pts.join(",")
    ));
    let p = e.point(r.ctrl[0]);
    let v = e.add(format!("VERTEX_POINT('',#{p})"));
    let edge = e.add(format!("EDGE_CURVE('',#{v},#{v},#{cu},.T.)"));
    Circle { edge, vertex: v }
}

/// 制御点の網（u: 3 次、v: 3 次か 1 次）の B スプライン曲面。closed は u が周の向き（閉じた曲面）か
fn spline_surface(
    e: &mut Ents,
    net: &[Vec<V3>],
    uk: &[f64],
    vk: &[f64],
    vdeg: usize,
    closed: bool,
) -> usize {
    let rows: Vec<String> = net
        .iter()
        .map(|row| {
            let r: Vec<String> = row.iter().map(|&p| format!("#{}", e.point(p))).collect();
            format!("({})", r.join(","))
        })
        .collect();
    let (um, uks) = knot_lists(uk);
    let (vm, vks) = knot_lists(vk);
    e.add(format!(
        "B_SPLINE_SURFACE_WITH_KNOTS('',3,{vdeg},({}),.UNSPECIFIED.,{},.F.,.F.,({um}),({vm}),({uks}),({vks}),.UNSPECIFIED.)",
        rows.join(","),
        if closed { ".T." } else { ".F." }
    ))
}

/// 2 つの周の曲線を結ぶ線織面（u: 周 3 次、v: 1 次）
fn spline_ruled(e: &mut Ents, a: &Ring, b: &Ring) -> usize {
    let net: Vec<Vec<V3>> = a
        .ctrl
        .iter()
        .zip(&b.ctrl)
        .map(|(&p, &q)| vec![p, q])
        .collect();
    spline_surface(e, &net, &a.knots, &[0.0, 0.0, 1.0, 1.0], 1, true)
}

/// 面 f の局所の点を、立体の円の座標系 ax の角度 θ・半径 ρ で
fn polar_point(f: &Face, ax: &Axes, th: f64, rho: f64) -> V3 {
    let y = cross(ax.a, ax.x);
    let d = add(scale(ax.x, th.cos()), scale(y, th.sin()));
    let (lx, ly) = (dot(d, col(&f.frame.r, 0)), dot(d, col(&f.frame.r, 1)));
    f.point(rho * lx, rho * ly)
}

/// 周の曲線（半径 rho の上の点を θ で補間）
fn polar_ring(f: &Face, ax: &Axes, rho: f64, m: usize) -> Ring {
    let q: Vec<V3> = (0..=m)
        .map(|i| {
            polar_point(
                f,
                ax,
                std::f64::consts::TAU * (i % m) as f64 / m as f64,
                rho,
            )
        })
        .collect();
    let (ctrl, knots) = interpolate3(&q);
    Ring { ctrl, knots }
}

/// 面を極座標の網（u: θ、v: ρ = 0〜semi）の B スプライン曲面にする。曲面と縁の曲線（v = 1 の等パラメータ線）を返す
fn polar_surface(
    e: &mut Ents,
    f: &Face,
    ax: &Axes,
    semi: f64,
    m: usize,
    n: usize,
) -> (usize, Ring) {
    // 先に ρ の向きに補間し、制御点の列を θ の向きに補間する（テンソル積）
    let mut vk = Vec::new();
    let cols: Vec<Vec<V3>> = (0..=m)
        .map(|i| {
            let th = std::f64::consts::TAU * (i % m) as f64 / m as f64;
            let q: Vec<V3> = (0..=n)
                .map(|j| polar_point(f, ax, th, semi * j as f64 / n as f64))
                .collect();
            let (c, k) = interpolate3(&q);
            vk = k;
            c
        })
        .collect();
    let mut uk = Vec::new();
    let mut net = vec![vec![[0.0; 3]; n + 1]; m + 1];
    for j in 0..=n {
        let q: Vec<V3> = cols.iter().map(|c| c[j]).collect();
        let (c, k) = interpolate3(&q);
        uk = k;
        for i in 0..=m {
            net[i][j] = c[i];
        }
    }
    // 頂点（ρ = 0）は 1 点に
    for row in net.iter_mut() {
        row[0] = cols[0][0];
    }
    let rim = Ring {
        ctrl: net.iter().map(|r| r[n]).collect(),
        knots: uk.clone(),
    };
    (spline_surface(e, &net, &uk, &vk, 3, true), rim)
}

/// トロイダル面を含む立体: 面・輪・側面をすべて B スプラインで書く（縁は B スプラインの曲線で共有する）。
/// 向きの決め方は [`solid`] と同じ（周の向き u は円の軸 a のまわりに反時計回り）
fn solid_spline(e: &mut Ents, sd: &Solid, o: &OptionsStep) -> usize {
    let m = o.profile_segments.max(8);
    let n = (o.profile_segments / 2).max(4);
    let dir = sd.direction();
    let fa = Axes {
        o: sd.front.frame.o,
        a: sd.front.axis(),
        x: col(&sd.front.frame.r, 0),
    };
    let mut ab = sd.back.axis();
    if dot(ab, fa.a) < 0.0 {
        ab = scale(ab, -1.0);
    }
    let ba = Axes {
        o: sd.back.frame.o,
        a: ab,
        x: sd.back_basis().0,
    };
    let mut faces = Vec::new();
    let mut rims: Vec<(Circle, Ring, f64)> = Vec::new();
    let [rf, rb] = sd.rims();
    for (f, ax, s, rim) in [(&sd.front, fa, -dir, rf), (&sd.back, ba, dir, rb)] {
        let semi = if f.semi > 0.0 { f.semi } else { rim };
        let flat = Face { semi, ..f.clone() };
        let (srf, inner_ring) = polar_surface(e, &flat, &ax, semi, m, n);
        let inner = spline_edge(e, &inner_ring);
        // 自然な法線 S_u × S_v は頂点の近くで −a
        let same = s < 0.0;
        let b = bound(e, &inner, loop_sense(s, true), true);
        faces.push(face(e, &[b], srf, same));
        let zc = dot(sub(flat.point(semi, 0.0), ax.o), ax.a);
        if rim > semi * (1.0 + 1e-12) {
            // 輪: 縁の曲線と、同じ高さで外径まで広げた曲線を結ぶ線織面
            let outer_ring = polar_ring(&flat, &ax, rim, m);
            let outer = spline_edge(e, &outer_ring);
            let pl = spline_ruled(e, &inner_ring, &outer_ring);
            let bo = bound(e, &outer, loop_sense(s, true), true);
            let bi = bound(e, &inner, loop_sense(s, false), false);
            faces.push(face(e, &[bo, bi], pl, same));
            rims.push((outer, outer_ring, zc));
        } else {
            rims.push((inner, inner_ring, zc));
        }
    }
    let zf = rims[0].2;
    let zb = dot(sub(add(ba.o, scale(ba.a, rims[1].2)), fa.o), fa.a);
    let lo_is_front = zf <= zb;
    let srf = spline_ruled(e, &rims[0].1, &rims[1].1);
    let (cl, ch) = if lo_is_front {
        (&rims[0].0, &rims[1].0)
    } else {
        (&rims[1].0, &rims[0].0)
    };
    let b1 = bound(e, cl, true, true);
    let b2 = bound(e, ch, false, false);
    faces.push(face(e, &[b1, b2], srf, lo_is_front));
    let fl: Vec<String> = faces.iter().map(|x| format!("#{x}")).collect();
    let shell = e.add(format!("CLOSED_SHELL('',({}))", fl.join(",")));
    e.add(format!(
        "MANIFOLD_SOLID_BREP('{}',#{shell})",
        text(&sd.name)
    ))
}

/// 長方形の範囲の面 1 枚の、立体の座標系（軸 a、x。どちらの面も周は軸のまわりに反時計回り）での見方
struct RectEnd<'a> {
    f: &'a Face,
    a: V3,
    x: V3,
    /// 角へ向かう局所の x・y の半幅のベクトル（立体の x の向き、a × x の向き）
    half: [[f64; 2]; 2],
}

impl<'a> RectEnd<'a> {
    fn new(f: &'a Face, a: V3, x: V3) -> Self {
        let h = f.outline.half().unwrap_or([f.semi; 2]);
        let half = [x, cross(a, x)].map(|d| {
            let l = mtv(&f.frame.r, d);
            [l[0] * h[0], l[1] * h[1]]
        });
        RectEnd { f, a, x, half }
    }

    /// 長方形の中の割合 (u, v)（−1〜1）の点
    fn at(&self, u: f64, v: f64) -> V3 {
        let [p, q] = self.half;
        self.f.at(u * p[0] + v * q[0], u * p[1] + v * q[1])
    }
}

/// 矩形の開口に切り出した立体（鏡と玉）: 前後の面と 4 枚の側面。側面は、前後の縁が同じ平面にあれば平面、
/// なければ（傾いた面・中で回した面の玉）縁どうしを結ぶ線織面
fn solid_rect(e: &mut Ents, sd: &Solid, o: &OptionsStep) -> usize {
    let a = sd.front.axis();
    let ab = if dot(sd.back.axis(), a) < 0.0 {
        scale(sd.back.axis(), -1.0)
    } else {
        sd.back.axis()
    };
    let front = RectEnd::new(&sd.front, a, col(&sd.front.frame.r, 0));
    let back = RectEnd::new(&sd.back, ab, sd.back_basis().0);
    // 軸の手前の面から
    let ends = if sd.direction() > 0.0 {
        [front, back]
    } else {
        [back, front]
    };
    // 角（軸のまわりに反時計回り）
    let cs = [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]];
    let corner = [&ends[0], &ends[1]].map(|q| cs.map(|c| q.at(c[0], c[1])));
    let verts = corner.map(|q| {
        q.map(|p| {
            let p = e.point(p);
            e.add(format!("VERTEX_POINT('',#{p})"))
        })
    });
    // 1 辺の区間の数
    let n = (o.profile_segments / 2).max(4);
    let step = |i: usize| -1.0 + 2.0 * i as f64 / n as f64;
    // 角 j から j + 1 への縁の点
    let side = |q: &RectEnd, j: usize| -> Vec<V3> {
        let j1 = (j + 1) % 4;
        (0..=n)
            .map(|k| {
                let t = k as f64 / n as f64;
                let mix = |d: usize| (1.0 - t) * cs[j][d] + t * cs[j1][d];
                q.at(mix(0), mix(1))
            })
            .collect()
    };
    let sides = [&ends[0], &ends[1]].map(|q| [0, 1, 2, 3].map(|j| side(q, j)));
    // 側面が平面なら、その外向きの法線
    let normal: [Option<V3>; 4] = std::array::from_fn(|j| {
        let (lo, hi) = (&sides[0][j], &sides[1][j]);
        let along = sub(lo[n], lo[0]);
        let m = cross(along, sub(hi[0], lo[0]));
        // 縁の厚みが無い角では、軸の向きで決める
        let m = if norm(m) > 1e-9 * dot(along, along) {
            normalize(m)
        } else {
            normalize(cross(along, a))
        };
        let m = scale(m, dot(m, cross(along, a)).signum());
        let tol = 1e-9 * (1.0 + sd.rim);
        let flat = lo
            .iter()
            .chain(hi)
            .all(|&p| dot(sub(p, lo[0]), m).abs() <= tol);
        flat.then_some(m)
    });
    let mut faces = Vec::new();
    let mut ring = [[0usize; 4]; 2];
    let mut ctrls: [[Vec<V3>; 4]; 2] = Default::default();
    let mut knots = Vec::new();
    for (i, q) in ends.iter().enumerate() {
        for j in 0..4 {
            let j1 = (j + 1) % 4;
            if q.f.is_flat() && normal[j].is_some() {
                ring[i][j] = line_edge(e, corner[i][j], corner[i][j1], verts[i][j], verts[i][j1]);
                continue;
            }
            let (ctrl, k) = interpolate3(&sides[i][j]);
            let pts: Vec<String> = ctrl.iter().map(|&p| format!("#{}", e.point(p))).collect();
            let (m, ks) = knot_lists(&k);
            let cu = e.add(format!(
                "B_SPLINE_CURVE_WITH_KNOTS('',3,({}),.UNSPECIFIED.,.F.,.F.,({m}),({ks}),.UNSPECIFIED.)",
                pts.join(",")
            ));
            ring[i][j] = e.add(format!(
                "EDGE_CURVE('',#{},#{},#{cu},.T.)",
                verts[i][j], verts[i][j1]
            ));
            ctrls[i][j] = ctrl;
            knots = k;
        }
        let srf = if q.f.is_flat() {
            let pa = e.axis2(q.at(0.0, 0.0), q.a, q.x);
            e.add(format!("PLANE('',#{pa})"))
        } else {
            // 先に y の向きに補間し、制御点の列を x の向きに補間する（テンソル積。縁は辺の曲線と同じ）
            let mut vk = Vec::new();
            let cols: Vec<Vec<V3>> = (0..=n)
                .map(|p| {
                    let g: Vec<V3> = (0..=n).map(|r| q.at(step(p), step(r))).collect();
                    let (c, k) = interpolate3(&g);
                    vk = k;
                    c
                })
                .collect();
            let mut uk = Vec::new();
            let mut net = vec![vec![[0.0; 3]; n + 1]; n + 1];
            for r in 0..=n {
                let g: Vec<V3> = cols.iter().map(|c| c[r]).collect();
                let (c, k) = interpolate3(&g);
                uk = k;
                for (row, p) in net.iter_mut().zip(c) {
                    row[r] = p;
                }
            }
            spline_surface(e, &net, &uk, &vk, 3, false)
        };
        // 自然な法線は軸の向き。外向きは、手前の面で −軸、奥の面で +軸
        let up = i == 1;
        let oes: Vec<usize> = if up {
            (0..4).map(|j| oriented(e, ring[i][j], true)).collect()
        } else {
            (0..4)
                .rev()
                .map(|j| oriented(e, ring[i][j], false))
                .collect()
        };
        let b = edge_loop(e, &oes, true);
        faces.push(face(e, &[b], srf, up));
    }
    let post: [usize; 4] =
        std::array::from_fn(|j| line_edge(e, corner[0][j], corner[1][j], verts[0][j], verts[1][j]));
    for j in 0..4 {
        let j1 = (j + 1) % 4;
        let srf = match normal[j] {
            Some(m) => {
                let pa = e.axis2(corner[0][j], m, normalize(sub(corner[0][j1], corner[0][j])));
                e.add(format!("PLANE('',#{pa})"))
            }
            None => {
                // 縁に沿う向き × 軸の向きが外向き
                let net: Vec<Vec<V3>> = (ctrls[0][j].iter().zip(&ctrls[1][j]))
                    .map(|(&p, &q)| vec![p, q])
                    .collect();
                spline_surface(e, &net, &knots, &[0.0, 0.0, 1.0, 1.0], 1, false)
            }
        };
        let oes = [
            oriented(e, ring[0][j], true),
            oriented(e, post[j1], true),
            oriented(e, ring[1][j], false),
            oriented(e, post[j], false),
        ];
        let b = edge_loop(e, &oes, true);
        faces.push(face(e, &[b], srf, true));
    }
    let fl: Vec<String> = faces.iter().map(|x| format!("#{x}")).collect();
    let shell = e.add(format!("CLOSED_SHELL('',({}))", fl.join(",")));
    e.add(format!(
        "MANIFOLD_SOLID_BREP('{}',#{shell})",
        text(&sd.name)
    ))
}

/// STEP を書き出す
pub fn write_step<W: Write>(w: &mut W, sc: &Scene, o: &OptionsStep) -> std::io::Result<StepReport> {
    let mut e = Ents { lines: Vec::new() };
    let mut rep = StepReport::default();
    // 製品の定義
    let app =
        e.add("APPLICATION_CONTEXT('core data for automotive mechanical design processes')".into());
    e.add(format!(
        "APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{app})"
    ));
    let pc = e.add(format!("PRODUCT_CONTEXT('',#{app},'mechanical')"));
    let pdc = e.add(format!(
        "PRODUCT_DEFINITION_CONTEXT('part definition',#{app},'design')"
    ));
    let name = if sc.name.trim().is_empty() {
        "lensbench layout".to_string()
    } else {
        sc.name.trim().to_string()
    };
    let prod = e.add(format!("PRODUCT('{0}','{0}','',(#{pc}))", text(&name)));
    e.add(format!(
        "PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(#{prod}))"
    ));
    let pdf = e.add(format!("PRODUCT_DEFINITION_FORMATION('','',#{prod})"));
    let pd = e.add(format!("PRODUCT_DEFINITION('design','',#{pdf},#{pdc})"));
    let pds = e.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{pd})"));
    let lu = e.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))".into());
    let au = e.add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))".into());
    let su = e.add("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())".into());
    let un = e.add(format!(
        "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#{lu},'distance_accuracy_value','confusion accuracy')"
    ));
    let ctx = e.add(format!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{un}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{lu},#{au},#{su}))REPRESENTATION_CONTEXT('Context #1','3D Context with UNIT and UNCERTAINTY'))"
    ));
    // 立体
    let mut items = Vec::new();
    for sd in &sc.solids {
        let tor = sd.front.asymmetric() || sd.back.asymmetric();
        items.push(
            if matches!(sd.front.outline, Outline::Rect(_)) && sd.poly.is_none() {
                solid_rect(&mut e, sd, o)
            } else if tor {
                solid_spline(&mut e, sd, o)
            } else {
                solid(&mut e, sd, o)
            },
        );
        rep.solids += 1;
    }
    // 詳しい形を描く光軸を折る部品の対の枝は書かない
    let hidden = o.mech_detail.as_ref().map(|d| d.hidden(&sc.mechs));
    let mut simple = Vec::new();
    for (k, m) in sc.mechs.iter().enumerate() {
        if hidden.as_ref().is_some_and(|h| h[k]) {
            continue;
        }
        if let Some(src) = &o.mech_detail {
            let before = e.lines.len();
            if let Some(v) = embed_mech(&mut e, m, src, &mut rep.notes) {
                rep.mechs += v.len();
                items.extend(v);
                continue;
            }
            // 途中まで写した実体を残さない
            e.lines.truncate(before);
            simple.push(m);
        }
        for (k, q) in m.rings.iter().enumerate() {
            items.push(solid_ring(&mut e, m, k, *q));
            rep.mechs += 1;
        }
    }
    rep.notes.extend(crate::detail::simple_note(&simple));
    // 光線と面の縁
    let mut curves = Vec::new();
    for r in &sc.rays {
        if r.points.len() < 2 {
            continue;
        }
        let ps: Vec<String> = r
            .points
            .iter()
            .map(|&p| format!("#{}", e.point(p)))
            .collect();
        curves.push(e.add(format!(
            "POLYLINE('{} ({:.3},{:.3})',({}))",
            text(&crate::d2::ray_name(sc, r)),
            r.px,
            r.py,
            ps.join(",")
        )));
        rep.rays += 1;
    }
    for p in &sc.plates {
        let f = &p.face;
        if let Some(c) = p.corners() {
            // センサの長方形: 閉じた折れ線
            let ps: Vec<String> = c
                .iter()
                .chain(&c[..1])
                .map(|&q| format!("#{}", e.point(q)))
                .collect();
            curves.push(e.add(format!("POLYLINE('{}',({}))", text(&p.name), ps.join(","))));
            continue;
        }
        if let Outline::Rect([hx, hy]) = f.outline {
            // 長方形の縁: 閉じた折れ線（平面でない面は辺を細かく分ける）
            let n = if f.is_flat() {
                1
            } else {
                o.profile_segments.max(8)
            };
            let cs = [[hx, hy], [-hx, hy], [-hx, -hy], [hx, -hy], [hx, hy]];
            let mut ps = vec![format!("#{}", e.point(f.at(hx, hy)))];
            for w in cs.windows(2) {
                for k in 1..=n {
                    let t = k as f64 / n as f64;
                    let q = [0, 1].map(|d| (1.0 - t) * w[0][d] + t * w[1][d]);
                    ps.push(format!("#{}", e.point(f.at(q[0], q[1]))));
                }
            }
            curves.push(e.add(format!("POLYLINE('{}',({}))", text(&p.name), ps.join(","))));
            continue;
        }
        if f.asymmetric() {
            // 縁は平面の円でないので、縁の点を補間した曲線
            let ax = Axes {
                o: f.frame.o,
                a: f.axis(),
                x: col(&f.frame.r, 0),
            };
            let r = polar_ring(f, &ax, f.semi, o.profile_segments.max(8));
            let pts: Vec<String> = r.ctrl.iter().map(|&q| format!("#{}", e.point(q))).collect();
            let (m, k) = knot_lists(&r.knots);
            curves.push(e.add(format!(
                "B_SPLINE_CURVE_WITH_KNOTS('{}',3,({}),.UNSPECIFIED.,.T.,.F.,({m}),({k}),.UNSPECIFIED.)",
                text(&p.name),
                pts.join(",")
            )));
            continue;
        }
        let c0 = f.to_global([0.0, 0.0, f.sag(f.semi)]);
        let pl = e.axis2(c0, f.axis(), col(&f.frame.r, 0));
        curves.push(e.add(format!(
            "CIRCLE('{}',#{pl},{})",
            text(&p.name),
            real(f.semi)
        )));
    }
    let origin = e.axis2([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
    let main_items: Vec<String> = std::iter::once(origin).map(|x| format!("#{x}")).collect();
    let main = e.add(format!(
        "SHAPE_REPRESENTATION('{}',({}),#{ctx})",
        text(&name),
        main_items.join(",")
    ));
    e.add(format!("SHAPE_DEFINITION_REPRESENTATION(#{pds},#{main})"));
    // 面のモデル（取った品の STEP の開いた殻）は立体の表現に入れられない
    let (surfaces, solids): (Vec<usize>, Vec<usize>) = items
        .into_iter()
        .partition(|&x| e.lines[x - 1].starts_with(crate::step_embed::SURFACE_MODEL));
    for (ty, name, v) in [
        ("ADVANCED_BREP_SHAPE_REPRESENTATION", "solids", solids),
        (
            "MANIFOLD_SURFACE_SHAPE_REPRESENTATION",
            "surfaces",
            surfaces,
        ),
    ] {
        if v.is_empty() {
            continue;
        }
        let mut it: Vec<String> = v.iter().map(|x| format!("#{x}")).collect();
        it.insert(0, format!("#{origin}"));
        let br = e.add(format!("{ty}('{name}',({}),#{ctx})", it.join(",")));
        e.add(format!(
            "SHAPE_REPRESENTATION_RELATIONSHIP('','',#{main},#{br})"
        ));
    }
    if !curves.is_empty() {
        let cl: Vec<String> = curves.iter().map(|x| format!("#{x}")).collect();
        let gs = e.add(format!("GEOMETRIC_CURVE_SET('rays',({}))", cl.join(",")));
        let wr = e.add(format!(
            "GEOMETRICALLY_BOUNDED_WIREFRAME_SHAPE_REPRESENTATION('rays',(#{origin},#{gs}),#{ctx})"
        ));
        e.add(format!(
            "SHAPE_REPRESENTATION_RELATIONSHIP('','',#{main},#{wr})"
        ));
    }
    writeln!(w, "ISO-10303-21;")?;
    writeln!(w, "HEADER;")?;
    writeln!(w, "FILE_DESCRIPTION(('lensbench layout'),'2;1');")?;
    writeln!(
        w,
        "FILE_NAME('{}','',(''),(''),'lensbench {}','lensbench','');",
        text(&name),
        lensbench_core::VERSION
    )?;
    writeln!(
        w,
        "FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));"
    )?;
    writeln!(w, "ENDSEC;")?;
    writeln!(w, "DATA;")?;
    for (i, l) in e.lines.iter().enumerate() {
        writeln!(w, "#{}={};", i + 1, l)?;
    }
    writeln!(w, "ENDSEC;")?;
    writeln!(w, "END-ISO-10303-21;")?;
    Ok(rep)
}
