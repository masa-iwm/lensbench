//! 書き出しの元になる場面: 玉（ガラスの立体）・鏡・面（像面など）と光線の折れ線を大域座標で持つ。
//!
//! - ガラスの立体は、ガラスを挟む隣り合った 2 面ごとに 1 つ（貼り合わせは 2 つ）。名前は面を含むプロジェクトの要素・群の
//!   名前（系の玉・群 `units`。無ければ L1 …）と面の番号・ガラス。外径は 2 面の半径の大きい方で、
//!   小さい方の面は外径まで平らに延ばす（OpticStudio のレイアウトと同じ描き方）。
//!   ダブルパスなどで同じ形の立体を 2 回通るときは 1 つにまとめる。
//! - 空気中の鏡は、光の来ない側に厚さ（半径の 1/10）を付けた立体にする。
//! - 像面・有限の物体面・理想レンズは厚さのない面（[`Plate`]）にする。
//! - 機構部品（系の `mechanics`）は部品の軸のまわりの輪（[`MechShape`]、内側の半径〜外側の半径）にする。
//! - 光線は面ごとの交点を結ぶ。けられた光線はけられた面まで、エラーの光線は止まった面の手前まで描く
//!   （[`Options::whole_rays`] なら像面まで届く光線だけ）。

use lensbench_core::elements::air_after;
use lensbench_core::math::*;
use lensbench_core::surface::{Aperture, Surface};
use lensbench_core::system::Frame;
use lensbench_core::{Error, FieldSel, Result, System};

mod unfold;
pub use unfold::{unfold_maps, Unfold};

mod cut;
mod face;
mod free_order;
mod section;
use cut::{cut_face, cut_out};
pub use face::{Face, Outline};
#[doc(hidden)]
pub use free_order::free_points;
pub use section::{face_section, face_section_xz, solid_section, solid_section_xz, solid_sections};

/// 光線を並べる瞳の上の形
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fan {
    /// y 方向の扇（OpticStudio のレイアウトの既定）
    Y,
    /// x 方向の扇
    X,
    /// x と y の十字
    Cross,
    /// 正方格子（円の外は除く）
    Grid,
    /// 主光線と、瞳の縁の円周（3D の既定）
    Ring,
}

impl std::str::FromStr for Fan {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Fan, String> {
        Ok(match s.to_ascii_lowercase().as_str() {
            "y" => Fan::Y,
            "x" => Fan::X,
            "cross" | "xy" => Fan::Cross,
            "grid" => Fan::Grid,
            "ring" => Fan::Ring,
            _ => return Err(format!("ray pattern {s} must be y, x, cross, grid or ring")),
        })
    }
}

/// 瞳座標の並び（n は扇・十字の片方向の本数、格子の一辺、円周の本数。円周には主光線も付ける）
pub fn pupil(fan: Fan, n: usize) -> (Vec<f64>, Vec<f64>) {
    let n = n.max(1);
    let line = |n: usize| -> Vec<f64> {
        if n == 1 {
            vec![0.0]
        } else {
            (0..n)
                .map(|i| -1.0 + 2.0 * i as f64 / (n - 1) as f64)
                .collect()
        }
    };
    match fan {
        Fan::Y => (vec![0.0; n], line(n)),
        Fan::X => (line(n), vec![0.0; n]),
        Fan::Cross => {
            let l = line(n);
            let mut px = l.clone();
            let mut py = vec![0.0; n];
            for &v in &l {
                if v != 0.0 {
                    px.push(0.0);
                    py.push(v);
                }
            }
            (px, py)
        }
        Fan::Grid => {
            let l = line(n);
            let (mut px, mut py) = (Vec::new(), Vec::new());
            for &y in &l {
                for &x in &l {
                    if x * x + y * y <= 1.0 + 1e-12 {
                        px.push(x);
                        py.push(y);
                    }
                }
            }
            (px, py)
        }
        Fan::Ring => std::iter::once((0.0, 0.0))
            .chain((0..n).map(|i| {
                let a = 2.0 * std::f64::consts::PI * i as f64 / n as f64;
                (a.cos(), a.sin())
            }))
            .unzip(),
    }
}

/// 場面の作り方
#[derive(Debug, Clone)]
pub struct Options {
    /// 視野（0 始まり、None で全視野）
    pub fields: Option<Vec<usize>>,
    /// 波長（0 始まり、None で主波長だけ）
    pub waves: Option<Vec<usize>>,
    pub fan: Fan,
    /// 光線の本数（[`pupil`] の n）
    pub rays: usize,
    /// 描き始める面（None で自動: 有限の物体が近ければ物体面、ほかは面 1。遠い有限の物体は、面 1 の手前に [`LEAD`] だけ
    /// 光線を描く）
    pub first: Option<usize>,
    /// 自動のとき、物体が近くても遠い物体と同じに描く（重ね描きで、描き始める所をそろえる）
    pub far: bool,
    /// 描き終える面（None で像面）
    pub last: Option<usize>,
    /// 光路に沿って展開する（鏡・BS の反射で折れた後の区間を、折れる前の光軸の延長に並べ直す）。
    /// 反射ごとに鏡の頂点の接平面で鏡映するので、展開した区間は左右が裏返る（2D の断面図向け）
    pub unfold: bool,
    /// 像面に置いた検出器のセンサの外形（像面の頂点の接平面の長方形。描き終える面が像面のときだけ）
    pub sensor: Option<Sensor>,
    /// 像面まで届く光線だけを描く。面の開口・機構部品に切られる光線（系の `mech_clip` が切でも）と、エラーで止まる光線は
    /// 始めから描かず、数だけを [`Scene::hidden_rays`] に持つ
    pub whole_rays: bool,
}

/// 検出器のセンサの外形（[`Options::sensor`]）
#[derive(Debug, Clone, PartialEq)]
pub struct Sensor {
    /// 名前（検出器のブロックの id）
    pub name: String,
    /// 面の大きさ [mm]（像面の局所の x, y。画素の数 × 画素の大きさ）
    pub size: [f64; 2],
}

impl Default for Options {
    fn default() -> Self {
        Options {
            fields: None,
            waves: None,
            fan: Fan::Y,
            rays: 7,
            first: None,
            far: false,
            last: None,
            unfold: false,
            sensor: None,
            whole_rays: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolidKind {
    /// ガラスの立体（材料あり）
    Glass,
    /// 空気中の鏡（裏に厚さを付けたもの）
    Mirror,
}

/// 2 面で挟まれた立体（外径 rim の円柱の側面で閉じる）
#[derive(Debug, Clone)]
pub struct Solid {
    pub kind: SolidKind,
    pub front: Face,
    pub back: Face,
    pub rim: f64,
    /// 材料（鏡は "MIRROR"）
    pub material: String,
    /// 表示用の名前（例: "L1 S2-S3 N-BK7"）
    pub name: String,
    /// 四角い開口の平面 2 枚で挟む立体（ビームスプリッターのキューブの半分の直角プリズムなど）は、
    /// 2 つの長方形の角を囲む凸多面体で描く（外径まで延ばした円板では形が違う）
    pub poly: Option<Poly>,
    /// 通しの穴（前の面の描く円の局所 x・y の中心、半径）。空気中の鏡の円形の開口の最小の半径（穴あきの鏡）
    pub hole: Option<([f64; 2], f64)>,
}

/// 凸多面体（大域座標の頂点と、外から見て反時計回りの頂点の番号で並べた面と外向きの法線）
#[derive(Debug, Clone)]
pub struct Poly {
    pub pts: Vec<V3>,
    pub faces: Vec<(V3, Vec<usize>)>,
}

impl Poly {
    /// 点を囲む凸多面体（点は 4 つ以上で同じ平面にないこと。重なった点はまとめる）
    pub fn hull(points: &[V3]) -> Option<Poly> {
        let scale_len = points
            .iter()
            .flat_map(|p| p.iter())
            .fold(1.0f64, |m, v| m.max(v.abs()));
        let eps = 1e-9 * scale_len;
        let mut pts: Vec<V3> = Vec::new();
        for &p in points {
            if !pts.iter().any(|&q| norm(sub(p, q)) <= eps) {
                pts.push(p);
            }
        }
        let n = pts.len();
        if n < 4 {
            return None;
        }
        let mut planes: Vec<(V3, f64)> = Vec::new();
        for i in 0..n {
            for j in i + 1..n {
                for k in j + 1..n {
                    let c = cross(sub(pts[j], pts[i]), sub(pts[k], pts[i]));
                    if norm(c) <= eps * scale_len {
                        continue;
                    }
                    let mut nv = normalize(c);
                    let mut d = dot(nv, pts[i]);
                    let side: Vec<f64> = pts.iter().map(|&q| dot(nv, q) - d).collect();
                    if side.iter().all(|&v| v <= eps) {
                    } else if side.iter().all(|&v| v >= -eps) {
                        nv = scale(nv, -1.0);
                        d = -d;
                    } else {
                        continue;
                    }
                    if !planes
                        .iter()
                        .any(|(m, e)| norm(sub(*m, nv)) < 1e-9 && (e - d).abs() <= eps)
                    {
                        planes.push((nv, d));
                    }
                }
            }
        }
        if planes.len() < 4 {
            return None;
        }
        let mut faces = Vec::new();
        for (nv, d) in planes {
            let on: Vec<usize> = (0..n)
                .filter(|&i| (dot(nv, pts[i]) - d).abs() <= eps)
                .collect();
            let c = scale(
                on.iter().fold([0.0; 3], |a, &i| add(a, pts[i])),
                1.0 / on.len() as f64,
            );
            let u = normalize(sub(pts[on[0]], c));
            let w = cross(nv, u);
            let mut ord = on.clone();
            ord.sort_by(|&a, &b| {
                let ang = |i: usize| {
                    let v = sub(pts[i], c);
                    dot(v, w).atan2(dot(v, u))
                };
                ang(a).total_cmp(&ang(b))
            });
            faces.push((nv, ord));
        }
        Some(Poly { pts, faces })
    }

    /// 大域の 2 つの座標軸（0 = x, 1 = y, 2 = z）へ投影した外形（凸包、頂点は大域座標のまま）
    pub fn outline(&self, a: usize, b: usize) -> Vec<V3> {
        let mut idx: Vec<usize> = (0..self.pts.len()).collect();
        let q = |i: usize| (self.pts[i][a], self.pts[i][b]);
        idx.sort_by(|&i, &j| {
            let (x, y) = (q(i), q(j));
            x.0.total_cmp(&y.0).then(x.1.total_cmp(&y.1))
        });
        let cr = |o: usize, p: usize, r: usize| {
            let (o, p, r) = (q(o), q(p), q(r));
            (p.0 - o.0) * (r.1 - o.1) - (p.1 - o.1) * (r.0 - o.0)
        };
        let mut lower: Vec<usize> = Vec::new();
        for &i in &idx {
            while lower.len() >= 2 && cr(lower[lower.len() - 2], lower[lower.len() - 1], i) <= 0.0 {
                lower.pop();
            }
            lower.push(i);
        }
        let mut upper: Vec<usize> = Vec::new();
        for &i in idx.iter().rev() {
            while upper.len() >= 2 && cr(upper[upper.len() - 2], upper[upper.len() - 1], i) <= 0.0 {
                upper.pop();
            }
            upper.push(i);
        }
        lower.pop();
        upper.pop();
        lower.extend(upper);
        lower.into_iter().map(|i| self.pts[i]).collect()
    }
}

/// 四角い開口の平面の角（大域座標）。平面でないか開口が四角でなければ None
fn rect_corners(d: &Surface, f: &Face) -> Option<Vec<V3>> {
    let Aperture::Rect { hx, hy, dx, dy } = d.ap else {
        return None;
    };
    if f.c != 0.0 || f.asymmetric() || f.free.is_some() || f.asph.iter().any(|&a| a != 0.0) {
        return None;
    }
    Some(
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .iter()
            .map(|&(sx, sy)| f.to_global([dx + sx * hx, dy + sy * hy, 0.0]))
            .collect(),
    )
}

impl Solid {
    /// 前の面の局所 z で、後ろの面がある側の符号（+1 か -1）
    pub fn direction(&self) -> f64 {
        let v = sub(self.back.point(0.0, 0.0), self.front.point(0.0, 0.0));
        let d = dot(v, self.front.axis());
        if d < 0.0 {
            -1.0
        } else {
            1.0
        }
    }

    /// 後ろの面の周の向きの基準（大域の x・y の単位ベクトル）。軸を前の面の軸と同じ側へ向け、前の面の x を後ろの面に
    /// 投げたものと軸 × x（前の面の座標系が左手系＝展開で鏡映したものなら −軸 × x）。
    /// 前の面の局所 x・y の角度 t の縁の点と、後ろの面のこの基準の角度 t の縁の点を側面で結ぶ
    /// （面どうしが軸のまわりに回っていても側面がねじれない。STEP の側面・3D の網・2D の断面で同じ）
    pub fn back_basis(&self) -> (V3, V3) {
        let fx = col(&self.front.frame.r, 0);
        let mut ab = self.back.axis();
        if dot(ab, self.front.axis()) < 0.0 {
            ab = scale(ab, -1.0);
        }
        // 展開の鏡映をかけた座標系は左手系（局所 y = −z × x）。前の面の局所 y と同じ側を向くよう、
        // 手の向きを前の面の座標系に合わせる（合わせないと戻りの玉の断面が交差し、側面がねじれる）
        let f = &self.front.frame.r;
        let hand = dot(cross(col(f, 0), col(f, 1)), col(f, 2));
        let hand = if hand < 0.0 { -1.0 } else { 1.0 };
        let across = |v: V3| sub(v, scale(ab, dot(ab, v)));
        let bx = across(fx);
        if norm(bx) > 1e-6 {
            let bx = normalize(bx);
            return (bx, scale(cross(ab, bx), hand));
        }
        // 後ろの面の軸が前の面の x と平行（y のまわりに 90° 傾いた面）なら x は投げられないので、y から決める
        let by = normalize(across(col(f, 1)));
        (scale(cross(by, ab), hand), by)
    }

    /// 後ろの面の、[`Self::back_basis`] の向きの (c, s) の点（局所 x・y で c·bx + s·by）
    pub fn back_point(&self, c: f64, s: f64) -> V3 {
        let (bx, by) = self.back_basis();
        let l = mtv(&self.back.frame.r, add(scale(bx, c), scale(by, s)));
        self.back.point(l[0], l[1])
    }

    /// 2 面が同じ軸の上にあるか（軸が平行で、後ろの面の頂点が前の面の軸の上）
    pub fn coaxial(&self) -> bool {
        let (a, b) = (self.front.axis(), self.back.axis());
        let v = sub(self.back.frame.o, self.front.frame.o);
        let off = sub(v, scale(a, dot(v, a)));
        let scale_len = self.rim.max(norm(v)).max(1.0);
        norm(cross(a, b)) < 1e-9 && norm(off) < 1e-9 * scale_len
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlateKind {
    Image,
    Object,
    /// 理想レンズ
    Paraxial,
    /// 検出器のセンサの外形（[`Plate::rect`] の長方形）
    Sensor,
}

/// 厚さのない面
#[derive(Debug, Clone)]
pub struct Plate {
    pub kind: PlateKind,
    pub face: Face,
    pub name: String,
    /// 長方形の半分の大きさ（局所の x, y。face は平面で、中心は face の頂点）。None は face の円
    pub rect: Option<[f64; 2]>,
}

impl Plate {
    /// 長方形の 4 隅（大域、局所の (+,+)・(−,+)・(−,−)・(+,−) の順）
    pub fn corners(&self) -> Option<[V3; 4]> {
        let [a, b] = self.rect?;
        Some([(a, b), (-a, b), (-a, -b), (a, -b)].map(|(x, y)| self.face.point(x, y)))
    }

    /// 局所の yz 面（xz なら xz 面）の断面の点。長方形は両端の 2 点
    pub fn section(&self, xz: bool, n: usize) -> Vec<V3> {
        match (self.rect, xz) {
            (Some([_, b]), false) => vec![self.face.point(0.0, -b), self.face.point(0.0, b)],
            (Some([a, _]), true) => vec![self.face.point(-a, 0.0), self.face.point(a, 0.0)],
            (None, false) => face_section(&self.face, n),
            (None, true) => face_section_xz(&self.face, n),
        }
    }
}

/// 光線の折れ線（大域座標）
#[derive(Debug, Clone, PartialEq)]
pub struct RayPath {
    /// 視野・波長（0 始まり）
    pub field: usize,
    pub wave: usize,
    /// 瞳座標
    pub px: f64,
    pub py: f64,
    pub points: Vec<V3>,
    /// けられた面（0 はけられていない）
    pub vig: usize,
    /// 止まった面（0 は最後まで）
    pub err: usize,
    /// 重ね描きの構成（0 始まり、[`overlay`] の並びの番号。1 つの系の場面は 0）
    pub cfg: usize,
    /// 機構部品に切られる点の、`points` での位置。系の `mech_clip` が切なら、そこから後ろを薄く描く
    /// （入なら光線はその点で終わる）。None は部品に切られない
    pub faint: Option<usize>,
}

/// 機構部品の形: 部品の座標系（原点・列が軸）と、軸のまわりの輪 [z0, z1, 内側の半径, 外側の半径]
#[derive(Debug, Clone)]
pub struct MechShape {
    pub name: String,
    pub frame: Frame,
    pub rings: Vec<[f64; 4]>,
    /// 外側が角（外側の半径は正方形の一辺の半分、辺は局所の x・y 軸に沿う）
    pub square: bool,
    /// 詳しい形の STEP のファイルと、裏返して置くか（[`crate::detail`]。光軸を折る部品は裏返さず `fold` で置く）
    pub step: Option<(String, bool)>,
    /// 保持径 [mm]（詳しい形の STEP の光軸の手がかり。[`crate::detail::DetailSource::load`]）。None は保持径の無い部品
    pub hold: Option<f64>,
    /// 光軸を折る部品の詳しい形の置き方（STEP は入る側の部品が持つ）。None は同軸の部品
    pub fold: Option<crate::detail::Fold>,
    /// 光軸を折る部品の、もう一方の枝の名前（`MechPart::fold_with`）。詳しい形を描いた枝の対の枝は描かない
    pub fold_with: String,
}

impl RayPath {
    /// 濃く描く点と薄く描く点（機構部品に切られる点から後ろ。点は両方に入る）。薄い所がなければ後ろは空
    pub fn split_faint(&self) -> (&[V3], &[V3]) {
        match self.faint {
            Some(k) if k < self.points.len() => (&self.points[..=k], &self.points[k..]),
            _ => (&self.points[..], &[]),
        }
    }
}

/// 機構部品に切られた後ろの光線の色の割合（[`crate::Rgb::faint`]）
pub const FAINT: f64 = 0.3;

impl MechShape {
    pub fn to_global(&self, p: V3) -> V3 {
        add(self.frame.o, mv(&self.frame.r, p))
    }

    pub fn axis(&self) -> V3 {
        col(&self.frame.r, 2)
    }

    /// 部品の軸と局所の y 軸（`xz` なら x 軸）を含む断面の、輪ごとの壁の四角（大域座標、片側ずつ 2 つ）
    pub fn section(&self, xz: bool) -> Vec<Vec<V3>> {
        let mut v = Vec::new();
        for q in &self.rings {
            for side in [1.0, -1.0] {
                let p = |r: f64, z: f64| {
                    let l = if xz {
                        [side * r, 0.0, z]
                    } else {
                        [0.0, side * r, z]
                    };
                    self.to_global(l)
                };
                v.push(vec![
                    p(q[2], q[0]),
                    p(q[3], q[0]),
                    p(q[3], q[1]),
                    p(q[2], q[1]),
                ]);
            }
        }
        v
    }

    /// 同じ位置・形の部品を見分ける鍵
    pub fn key(&self) -> Vec<i64> {
        let q = |v: f64| (v * 1e6).round() as i64;
        let mut k: Vec<i64> = self.frame.o.iter().map(|&v| q(v)).collect();
        k.extend(self.axis().iter().map(|&v| q(v)));
        k.extend(self.rings.iter().flatten().map(|&v| q(v)));
        k.push(self.square as i64);
        k
    }
}

#[derive(Debug, Clone)]
pub struct Scene {
    pub name: String,
    pub solids: Vec<Solid>,
    pub plates: Vec<Plate>,
    /// 絞りの面（平面の円。1 つの系の場面では多くて 1 つ、重ね描きでは位置と大きさの違う物だけ）
    pub stops: Vec<Face>,
    /// 機構部品
    pub mechs: Vec<MechShape>,
    pub rays: Vec<RayPath>,
    pub fields: usize,
    pub waves: Vec<f64>,
    /// 重ね描きした構成の名前（[`overlay`]。1 つの系の場面は空）
    pub configs: Vec<String>,
    /// 光軸がブロックに入る点・出る点が面の頂点に無いブロック（プリズム）の、その点（寸法線の端）
    pub ports: Vec<Port>,
    /// 面ごとの、その面を出た後の光軸（展開した場面では展開した向き。無視する面は None）
    pub axes: Vec<Option<crate::axis::AxisStep>>,
    /// 途中で止まるので描いていない光線の数（[`Options::whole_rays`]）
    pub hidden_rays: usize,
}

/// 光軸がブロックに入る点・出る点（[`lensbench_core::mech::Port`] を大域座標で）
#[derive(Debug, Clone, PartialEq)]
pub struct Port {
    /// 点を置く面（ブロックの最初の面か最後の面）
    pub surf: usize,
    pub p: V3,
    /// 出る点（偽なら入る点）
    pub out: bool,
}

impl Scene {
    /// 場面の全部を、f の局所座標にあったとみて大域座標へ移す（p → f.o + f.r·p。f.r は回転）
    pub fn place(&mut self, f: &Frame) {
        let point = |p: &mut V3| *p = add(f.o, mv(&f.r, *p));
        let dir = |v: &mut V3| *v = mv(&f.r, *v);
        let frame = |g: &mut Frame| {
            g.o = add(f.o, mv(&f.r, g.o));
            g.r = mm(&f.r, &g.r);
        };
        for sd in &mut self.solids {
            frame(&mut sd.front.frame);
            frame(&mut sd.back.frame);
            if let Some(p) = &mut sd.poly {
                p.pts.iter_mut().for_each(point);
                p.faces.iter_mut().for_each(|x| dir(&mut x.0));
            }
        }
        self.plates
            .iter_mut()
            .for_each(|p| frame(&mut p.face.frame));
        self.stops.iter_mut().for_each(|f| frame(&mut f.frame));
        self.mechs.iter_mut().for_each(|m| frame(&mut m.frame));
        for r in &mut self.rays {
            r.points.iter_mut().for_each(point);
        }
        self.ports.iter_mut().for_each(|p| point(&mut p.p));
        for a in self.axes.iter_mut().flatten() {
            dir(&mut a.dir);
        }
    }

    /// 全部の点の箱（最小・最大）
    pub fn bounds(&self) -> (V3, V3) {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut put = |p: V3| {
            if p.iter().all(|v| v.is_finite()) {
                for i in 0..3 {
                    lo[i] = lo[i].min(p[i]);
                    hi[i] = hi[i].max(p[i]);
                }
            }
        };
        for s in &self.solids {
            if let Some(p) = &s.poly {
                p.pts.iter().for_each(|&q| put(q));
                continue;
            }
            for f in [&s.front, &s.back] {
                f.extent(s.rim, &mut put);
            }
        }
        for p in &self.plates {
            match p.corners() {
                Some(c) => c.into_iter().for_each(&mut put),
                None => p.face.extent(p.face.semi, &mut put),
            }
        }
        for m in &self.mechs {
            for q in &m.rings {
                for z in [q[0], q[1]] {
                    if m.square {
                        for (sx, sy) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
                            put(m.to_global([sx * q[3], sy * q[3], z]));
                        }
                    } else {
                        circle_extent(&m.frame, z, q[3], &mut put);
                    }
                }
            }
        }
        for r in &self.rays {
            r.points.iter().for_each(|&p| put(p));
        }
        if !lo[0].is_finite() {
            return ([0.0; 3], [0.0; 3]);
        }
        (lo, hi)
    }

    /// 箱の対角の長さ
    pub fn size(&self) -> f64 {
        let (lo, hi) = self.bounds();
        norm(sub(hi, lo)).max(1e-6)
    }
}

/// 局所の z = z の平面上の、軸まわりの半径 r の円の箱の両端を put に渡す
fn circle_extent(f: &Frame, z: f64, r: f64, put: &mut impl FnMut(V3)) {
    let c = add(f.o, scale(col(&f.r, 2), z));
    let mut d = [0.0; 3];
    for (i, v) in d.iter_mut().enumerate() {
        *v = r * f.r[i][0].hypot(f.r[i][1]);
    }
    put(sub(c, d));
    put(add(c, d));
}

fn surface_semi(d: &Surface) -> f64 {
    let mut s = d.semi;
    if s <= 0.0 {
        if let Aperture::Circular { max, .. } = d.ap {
            s = max;
        }
    }
    s
}

/// 遠い有限の物体から来る光線を面 1 の手前に描く長さ（面 1〜像面の長さとの比）。全部を描くと図が縮んでレンズが見えず、
/// 描かないと光線が広がって来ることが分からない
const LEAD: f64 = 0.5;

/// 面 1〜像面の長さ（1 mm 以上）
fn track(s: &System) -> f64 {
    s.surfaces[1..s.image()]
        .iter()
        .filter(|d| !d.ignore)
        .map(|d| d.t.abs())
        .sum::<f64>()
        .max(1.0)
}

/// 光線 i が最初の面の点 `hit` へ入って来る向きに、長さ `l` だけ手前の点。物点が手前にあるときは、物点より先へは延ばさない
/// （虚物体は面の向こう）
fn before(t: &lensbench_core::system::Trace, i: usize, hit: V3, l: f64) -> Option<V3> {
    let k = t.k0[i];
    let from = dot(sub(hit, t.p0[i]), k);
    let l = if from > 0.0 { l.min(from) } else { l };
    let a = sub(hit, scale(k, l / norm(k)));
    a.iter().all(|v| v.is_finite()).then_some(a)
}

/// 描き始める面の既定: 有限の物体が近ければ（物体までが面 1〜像面の長さの 10 倍以内）物体面 0、ほかは面 1。
/// 虚物体（面 1 の先の点へ集まる光）は近くても面 1（物体面から描くと、光線が物点から面 1 へ戻る線になる）
pub fn auto_first(s: &System) -> usize {
    if !s.infinite() && (0.0..=10.0 * track(s)).contains(&s.surfaces[0].t) {
        0
    } else {
        1
    }
}

/// 系から場面を作る
pub fn build(s: &System, opt: &Options) -> Result<Scene> {
    let nf = s.fields.len();
    let fields: Vec<usize> = match &opt.fields {
        None => (0..nf).collect(),
        Some(v) => v.clone(),
    };
    if let Some(&i) = fields.iter().find(|&&i| i >= nf) {
        return Err(Error::Invalid(format!("no field {} (1 to {nf})", i + 1)));
    }
    let nw = s.wavelengths.len();
    let waves: Vec<usize> = match &opt.waves {
        None => vec![s.primary],
        Some(v) => v.clone(),
    };
    for &i in &waves {
        lensbench_core::waves::index(i + 1, nw)?;
    }
    let img = s.image();
    let last = opt.last.unwrap_or(img).min(img);
    let fr = s.frames();
    // 展開: 面へ来る区間・出る区間の写像。展開しなければ恒等
    let maps = if opt.unfold {
        unfold_maps(s)
    } else {
        vec![(Unfold::ID, Unfold::ID); s.surfaces.len()]
    };
    let f_in = |j: usize| fr.surf[j].map(|f| maps[j].0.frame(f));
    let f_out = |j: usize| fr.surf[j].map(|f| maps[j].1.frame(f));
    // 描き始める面
    let first = match opt.first {
        Some(f) => f.min(last),
        None if opt.far => 1.min(last),
        None => auto_first(s),
    };
    // 遠い有限の物体から来る光線を、面 1 の手前に描く長さ
    let lead = (opt.first.is_none() && first == 1 && !s.infinite()).then(|| LEAD * track(s));
    if first == 0 && s.infinite() {
        return Err(Error::Invalid(
            "an object at infinity can't be drawn from the object surface (draw from surface 1)"
                .into(),
        ));
    }

    // 光線を描き始める面。面 1 から描くとき、先頭の厚さ 0 の座標ブレーク（最初の要素の偏心・チルト）の点は描かない:
    // 頂点の平面との交点なので、広い視野では要素に当たる点から遠く離れ（89° なら 1 m 以上）、図が縮む
    let begin = match opt.first {
        None if first == 1 => (1..last)
            .find(|&j| {
                let d = &s.surfaces[j];
                !d.ignore && !(d.is_coord_break() && d.t == 0.0)
            })
            .unwrap_or(first),
        _ => first.max(1),
    };

    // 光線（半径の決まっていない面の大きさにも使う）
    let (px, py) = pupil(opt.fan, opt.rays);
    let mut rays = Vec::new();
    let mut hidden_rays = 0;
    // 届くかは、描き終える面より後ろで止まる光線もあるので、像面まで追って見る
    let traced = if opt.whole_rays { img } else { last };
    let mut reach = vec![0.0f64; s.surfaces.len()];
    // 機構部品の座標系（座標の決まらない部品があれば、部品で切る点を求めない）
    let mframes = lensbench_core::mech::frames(s, &s.mechanics).ok();
    let lands = mframes.as_ref().map_or(Vec::new(), |f| {
        lensbench_core::mech::clip_landings(s, &s.mechanics, f)
    });
    let lead_in =
        (mframes.as_ref()).map(|f| lensbench_core::mech::Lead::new(s, s.mechanics.iter().zip(f)));
    let mut trace_into = |fi: usize, w: usize, px: &[f64], py: &[f64], keep: bool| -> Result<()> {
        let t = s.try_trace(FieldSel::Index(fi), px, py, Some(w), Some(traced), true)?;
        for i in 0..px.len() {
            let r = &t.rays[i];
            // 機構部品に最初に切られる所（mech-check と同じ）
            let cut = match &mframes {
                Some(mf) if keep && !mf.is_empty() && r.status.surf().is_none() => {
                    let raw: Vec<(usize, V3)> = t
                        .rec
                        .iter()
                        .filter(|rs| rs.surf >= 1 && (r.vig == 0 || rs.surf <= r.vig))
                        .map(|rs| (rs.surf, rs.entry(i).p))
                        .take_while(|q| q.1.iter().all(|v| v.is_finite()))
                        .collect();
                    // 物体から最初の面までの区間も
                    let start = raw
                        .first()
                        .zip(lead_in.as_ref())
                        .map(|(&(_, b), l)| (0, l.start(t.p0[i], t.k0[i], b)));
                    let raw: Vec<_> = start.into_iter().chain(raw).collect();
                    lensbench_core::mech::clip_point(&raw, &s.mechanics, mf, &lands)
                }
                _ => None,
            };
            let stopped = r.vig != 0 || r.status.surf().is_some() || cut.is_some();
            if opt.whole_rays && keep && stopped {
                hidden_rays += 1;
            }
            // 描くのは描き終える面まで（像面まで追っても、線は途中まで追ったときと同じ）
            let rec = &t.rec[..t.rec.partition_point(|rs| rs.surf <= last)];
            // 直交する鏡の組は、光線ごとに本当に当たる順で描き直す（展開した図は面の順の写像で描くので、そのまま）
            let free = if opt.unfold {
                std::collections::HashMap::new()
            } else {
                free_points(s, rec, i)
            };
            let mut faint = None;
            let mut pts = Vec::new();
            // 点ごとに、座標ブレーク（光線の通らない座標の置き換え）の点か
            let mut cbs = Vec::new();
            // ここまでに座標ブレークしか通っていない（光線が入って来た向きのまま）
            let mut straight = true;
            if first == 0 && t.p0[i].iter().all(|v| v.is_finite()) {
                pts.push(t.p0[i]);
                cbs.push(false);
            }
            for rs in rec {
                let (j, e) = (&rs.surf, rs.entry(i));
                let stop_here = r.status.surf().is_some_and(|s| *j >= s);
                if stop_here || !e.p.iter().all(|v| v.is_finite()) {
                    break;
                }
                if r.vig != 0 && *j > r.vig {
                    break;
                }
                // 部品に切られる点（この面で終わる区間の途中）。部品で切る設定なら光線はそこで終わる
                if let Some(c) = cut.filter(|c| c.surface == *j) {
                    if let (true, true, Some(l)) = (pts.is_empty(), straight, lead) {
                        // 遠い物体から面 1 までの間で切られる: 手前に描く長さの中なら、切られる点まで描く
                        if let Some(a) = before(&t, i, e.p, l) {
                            if dot(sub(c.point, a), t.k0[i]) > 0.0 {
                                pts.push(maps[*j].0.point(a));
                                cbs.push(false);
                            }
                        }
                    }
                    if *j > begin || !pts.is_empty() {
                        pts.push(maps[*j].0.point(c.point));
                        cbs.push(false);
                        faint = Some(pts.len() - 1);
                    } else {
                        faint = Some(0);
                    }
                    if s.mech_clip {
                        break;
                    }
                }
                reach[*j] = reach[*j].max(e.xyz[0].hypot(e.xyz[1]));
                // 展開した図では座標ブレークの点を飛ばす（光線の延長の上の点で、戻って見える）
                let cb = s.surfaces[*j].is_coord_break();
                let p = free.get(j).copied().unwrap_or(Some(e.p));
                if let Some(hit) = p.filter(|_| *j >= begin && !(opt.unfold && cb)) {
                    let p = maps[*j].0.point(hit);
                    // 鏡の手前の座標ブレークの点が、鏡に当たる点より先（光線の延長の上）なら除く（どの鏡でも。
                    // 鏡を突き抜けて戻る線は描かない）。軸外の鏡の切り出しの中心の座標ブレークは、切り出しの手前で
                    // 当たる光線では鏡の向こうになる
                    if s.surfaces[*j].is_mirror() && cbs.last() == Some(&true) && pts.len() >= 2 {
                        let (a, b) = (pts[pts.len() - 2], pts[pts.len() - 1]);
                        let (ab, ap) = (sub(b, a), sub(p, a));
                        let lap = dot(ap, ap);
                        let t = if lap > 0.0 { dot(ab, ap) / lap } else { 0.0 };
                        let off = sub(ab, scale(ap, t));
                        if t > 1.0 + 1e-12 && norm(off) <= 1e-9 * (1.0 + lap.sqrt()) {
                            // 切られる点は座標ブレークでないので、最後の点を除いても番号は変わらない
                            pts.pop();
                            cbs.pop();
                        }
                    }
                    if let (true, Some(l)) = (pts.is_empty() && straight, lead) {
                        if let Some(a) = before(&t, i, hit, l) {
                            pts.push(maps[*j].0.point(a));
                            cbs.push(false);
                        }
                    }
                    pts.push(p);
                    cbs.push(cb);
                }
                straight &= cb;
            }
            let kept = drop_virtual_points(&mut pts, &cbs);
            // 除いた点の分だけ詰める（切られる点そのものは座標ブレークでないので残る）
            let faint = faint.map(|k| {
                kept.get(..k)
                    .map_or(k, |v| v.iter().filter(|&&x| x).count())
            });
            if keep && !(opt.whole_rays && stopped) {
                rays.push(RayPath {
                    field: fi,
                    wave: w,
                    px: px[i],
                    py: py[i],
                    points: pts,
                    vig: r.vig,
                    err: r.status.code(),
                    cfg: 0,
                    faint,
                });
            }
        }
        Ok(())
    };
    for &fi in &fields {
        for &w in &waves {
            trace_into(fi, w, &px, &py, true)?;
        }
    }
    // 半径の決まっていない面のため、全視野の瞳の縁も追う（描かない）
    let (rx, ry) = pupil(Fan::Ring, 16);
    for fi in 0..nf {
        trace_into(fi, s.primary, &rx, &ry, false)?;
    }

    let semi_of = |j: usize| -> f64 {
        let v = surface_semi(&s.surfaces[j]);
        if v > 0.0 {
            v
        } else {
            reach[j]
        }
    };

    // 立体
    let air = air_after(s);
    let active: Vec<usize> = (first.max(1)..=last)
        .filter(|&j| {
            let d = &s.surfaces[j];
            !d.ignore && !d.is_coord_break() && fr.surf[j].is_some()
        })
        .collect();
    let mut solids: Vec<Solid> = Vec::new();
    let mut keys: Vec<Vec<i64>> = Vec::new();
    let mut nl = 0;
    let key_of = face_key;
    // 形を別に持つ立体（プリズム）の面は、玉・鏡としては描かない
    let drawn: Vec<usize> = s
        .solids
        .iter()
        .flat_map(|d| d.surfaces.iter().copied())
        .collect();
    for w in active.windows(2) {
        let (a, b) = (w[0], w[1]);
        if air[a] || drawn.contains(&a) || drawn.contains(&b) {
            continue;
        }
        let (da, db) = (&s.surfaces[a], &s.surfaces[b]);
        if da.action().is_ideal() || db.action().is_ideal() {
            continue;
        }
        // 面の形はクリア半径 + チップゾーンまで（その外は平ら）
        let (mut sa, mut sb) = (semi_of(a) + da.chip_zone, semi_of(b) + db.chip_zone);
        // ガラスの立体は前の面から出る区間で描く（BS の斜面で反射した後のキューブなど）
        let mut fa = Face::from_surface(da, f_out(a).expect("frame of an active surface"), sa, a);
        let mut fb = Face::from_surface(db, f_in(b).expect("frame of an active surface"), sb, b);
        // 2 面が同じ軸外の円の切り出しなら、切り出しの円柱で描く（楕円・矩形の開口の玉は円のまま）
        let mut cut = false;
        if let (Some(ca), Some(cb)) = (cut_out(da), cut_out(db)) {
            if ca == cb && ca.1 == Outline::Circle {
                fa = fa.cut_at(ca.0, ca.2 + da.chip_zone);
                fb = fb.cut_at(cb.0, cb.2 + db.chip_zone);
                (sa, sb) = (fa.semi, fb.semi);
                cut = true;
            }
        }
        let mut ka = key_of(&fa);
        let mut kb = key_of(&fb);
        if ka > kb {
            std::mem::swap(&mut ka, &mut kb);
        }
        ka.extend(kb);
        if keys.contains(&ka) {
            continue;
        }
        keys.push(ka);
        // 外径は 2 面の半径と、玉の固定した機械半径（OpticStudio の Mech Semi-Dia）の大きい方。機械半径は親の頂点からの
        // 半径なので、軸外の切り出しには使わない（切り出しの中心のまわりに大きな輪ができる）
        let rim = if cut {
            sa.max(sb)
        } else {
            sa.max(sb).max(s.fixed_mech(a))
        };
        if rim <= 0.0 {
            continue;
        }
        nl += 1;
        let mat = medium_name(s, a);
        let poly = match (rect_corners(da, &fa), rect_corners(db, &fb)) {
            (Some(mut p), Some(q)) => {
                p.extend(q);
                Poly::hull(&p)
            }
            _ => None,
        };
        solids.push(Solid {
            kind: SolidKind::Glass,
            name: format!(
                "{} S{a}-S{b} {mat}",
                unit_name(s, a, b).unwrap_or(&format!("L{nl}"))
            ),
            material: mat,
            front: fa,
            back: fb,
            rim,
            poly,
            hole: None,
        });
    }
    fill_split_halves(s, &mut solids);
    // 空気中の鏡
    let mut nm = 0;
    for (i, &j) in active.iter().enumerate() {
        let d = &s.surfaces[j];
        if !d.is_mirror() || !air[j] || j == img || drawn.contains(&j) {
            continue;
        }
        // 開口の形に切り出す鏡は、その範囲だけ
        let f = cut_face(
            Face::from_surface(
                d,
                f_in(j).expect("frame of an active surface"),
                semi_of(j),
                j,
            ),
            d,
        );
        let semi = f.semi;
        if semi <= 0.0 {
            continue;
        }
        // 穴（開口の最小の半径。中心は描く円の中心から）
        let hole = match d.ap {
            Aperture::Circular {
                min,
                dx,
                dy,
                hdx,
                hdy,
                ..
            } if min > 0.0 => Some(([dx + hdx - f.off[0], dy + hdy - f.off[1]], min)),
            _ => None,
        };
        let k = key_of(&f);
        if keys.contains(&k) {
            continue;
        }
        keys.push(k);
        // 光の来た側: 直前の面の頂点から見た向き
        let from = if i > 0 {
            f_out(active[i - 1]).expect("frame of an active surface").o
        } else {
            sub(f.frame.o, f.axis())
        };
        let v = sub(f.frame.o, from);
        let sgn = if dot(v, f.axis()) < 0.0 { -1.0 } else { 1.0 };
        let th = (semi / 10.0).max(1e-3);
        // 裏の面は、鏡の面（描く円の中）から厚さだけ離した、軸に直交する平面
        // （頂点を中心に描く面は頂点の z = 0 も含める。軸外の切り出しは頂点を含まない）
        let (zlo, zhi) = if f.off == [0.0; 2] && f.outline == Outline::Circle {
            let zr = f.sag(semi);
            (zr.min(0.0), zr.max(0.0))
        } else {
            f.z_range()
        };
        let zb = if sgn > 0.0 { zhi + th } else { zlo - th };
        let back = Face {
            frame: Frame {
                o: f.to_global([0.0, 0.0, zb]),
                r: f.frame.r,
            },
            c: 0.0,
            k: 0.0,
            asph: Vec::new(),
            toroidal: false,
            free: None,
            cx: 0.0,
            semi,
            off: f.off,
            outline: f.outline,
            surf: j,
        };
        nm += 1;
        solids.push(Solid {
            kind: SolidKind::Mirror,
            name: format!("{} S{j}", unit_name(s, j, j).unwrap_or(&format!("M{nm}"))),
            material: "MIRROR".into(),
            front: f,
            back,
            rim: semi,
            poly: None,
            hole,
        });
    }
    // 形を別に持つ立体（プリズム）: 基準の面の座標の点を囲む凸多面体
    for d in &s.solids {
        let j = d.surface;
        if !active.contains(&j) {
            continue;
        }
        let Some(f) = f_in(j) else { continue };
        let pts: Vec<V3> = d.pts.iter().map(|&p| add(f.o, mv(&f.r, p))).collect();
        let Some(poly) = Poly::hull(&pts) else {
            continue;
        };
        let rim = pts.iter().map(|&p| norm(sub(p, f.o))).fold(0.0, f64::max);
        let face = Face::from_surface(&s.surfaces[j], f, rim, j);
        let mirror = d.glass.is_empty();
        solids.push(Solid {
            kind: if mirror {
                SolidKind::Mirror
            } else {
                SolidKind::Glass
            },
            name: d.name.clone(),
            material: if mirror {
                "MIRROR".into()
            } else {
                d.glass.clone()
            },
            front: face.clone(),
            back: face,
            rim,
            poly: Some(poly),
            hole: None,
        });
    }
    // 厚さのない面
    let mut plates = Vec::new();
    if first == 0 {
        if let Some(f0) = fr.surf[0] {
            let d = &s.surfaces[0];
            let face = cut_face(Face::from_surface(d, f0, obj_semi(s), 0), d);
            if face.semi > 0.0 {
                plates.push(Plate {
                    kind: PlateKind::Object,
                    face,
                    name: "OBJ".into(),
                    rect: None,
                });
            }
        }
    }
    for &j in &active {
        let d = &s.surfaces[j];
        let kind = if j == img {
            PlateKind::Image
        } else if d.action().is_ideal() {
            PlateKind::Paraxial
        } else {
            continue;
        };
        let f = f_in(j).expect("frame of an active surface");
        let face = cut_face(Face::from_surface(d, f, semi_of(j), j), d);
        if face.semi <= 0.0 {
            continue;
        }
        plates.push(Plate {
            kind,
            face,
            name: if kind == PlateKind::Image {
                "IMA".into()
            } else {
                format!("P S{j}")
            },
            rect: None,
        });
    }
    let stops = active
        .iter()
        .filter(|&&j| s.surfaces[j].stop)
        .filter_map(|&j| Some(Face::flat(f_in(j)?, semi_of(j), j)))
        .collect();
    // 検出器のセンサ: 像面の頂点の接平面の長方形
    if let Some(sn) = opt.sensor.as_ref().filter(|_| last == img) {
        let half = [sn.size[0] / 2.0, sn.size[1] / 2.0];
        if let (Some(f), true) = (f_in(img), half.iter().all(|h| *h > 0.0 && h.is_finite())) {
            plates.push(Plate {
                kind: PlateKind::Sensor,
                face: Face::flat(f, half[0].hypot(half[1]), img),
                name: sn.name.clone(),
                rect: Some(half),
            });
        }
    }
    // 機構部品: 置いた面から出る区間の写像で（展開では反射の後の部品も軸の延長に並ぶ）
    let mut mechs = Vec::new();
    for p in &s.mechanics {
        let (o, r) = p.frame(s)?;
        let j = p.surface.min(maps.len() - 1);
        // 光軸を折る部品の step_flip は、ほかの口から入る置き方（裏返しでない）。素子の表が外に出たマウントも同じ測りで置く
        let fold = (!p.fold_with.is_empty() || p.open_front).then_some(
            match (p.step_flip, p.fold_through) {
                (false, _) => crate::detail::Fold::Entering,
                (true, false) => crate::detail::Fold::Reversed,
                (true, true) => crate::detail::Fold::Opposite,
            },
        );
        // 裏の脚の穴を部品にしたマウントの本体は、素子の穴の奥を中まで詰まった形に描かない（光は脚の穴を通る）
        let legs = p.open_front && s.mechanics.iter().any(|q| q.fold_with == p.name);
        let mut rings = p.profile();
        rings.retain(|q| !legs || q[2] > 0.0);
        mechs.push(MechShape {
            name: p.name.clone(),
            frame: maps[j].1.frame(Frame { o, r }),
            rings,
            square: p.square,
            step: (!p.step.is_empty()).then(|| (p.step.clone(), p.step_flip && fold.is_none())),
            hold: (p.hold_radius > 0.0).then_some(2.0 * p.hold_radius),
            fold,
            fold_with: p.fold_with.clone(),
        });
    }
    let ports = s
        .ports
        .iter()
        .filter(|q| (first..=last).contains(&q.surface))
        .filter_map(|q| {
            let f = fr.surf.get(q.surface).copied().flatten()?;
            let m = if q.out {
                maps[q.surface].1
            } else {
                maps[q.surface].0
            };
            Some(Port {
                surf: q.surface,
                p: m.point(add(f.o, mv(&f.r, q.at))),
                out: q.out,
            })
        })
        .collect();
    Ok(Scene {
        name: s.name.clone(),
        solids,
        plates,
        stops,
        mechs,
        rays,
        fields: nf,
        waves: s.wavelengths.clone(),
        configs: Vec::new(),
        ports,
        axes: crate::axis::steps(s, &maps),
        hidden_rays,
    })
}

/// BS のキューブの反射側の口だけを通ると、入る面〜分ける面と分ける面〜反射側の出る面の立体は
/// どちらもキューブの同じ半分（直角プリズム）になり、透過側の半分は面の並びに無い。続く 2 つの多面体の立体が
/// ガラスの中の鏡の面（分ける面）を挟んで同じ形なら、後ろの方をその面で折り返した半分に替える
/// （折り返した半分がもう描かれていれば替えない）。
fn fill_split_halves(s: &System, solids: &mut [Solid]) {
    let same = |a: &Poly, b: &Poly| {
        let eps = 1e-9
            * a.pts
                .iter()
                .flat_map(|p| p.iter())
                .fold(1.0f64, |m, v| m.max(v.abs()));
        a.pts.len() == b.pts.len()
            && a.pts
                .iter()
                .all(|&p| b.pts.iter().any(|&q| norm(sub(p, q)) <= eps))
    };
    for i in 1..solids.len() {
        let (prev, cur) = (&solids[i - 1], &solids[i]);
        let j = cur.front.surf;
        if prev.back.surf != j
            || prev.kind != SolidKind::Glass
            || cur.kind != SolidKind::Glass
            || !s.surfaces[j].is_mirror()
            || cur.front.c != 0.0
        {
            continue;
        }
        let (Some(pa), Some(pb)) = (&prev.poly, &cur.poly) else {
            continue;
        };
        if !same(pa, pb) {
            continue;
        }
        // 分ける面の平面で折り返す
        let (o, n) = (cur.front.frame.o, cur.front.axis());
        let refl = |p: V3| sub(p, scale(n, 2.0 * dot(sub(p, o), n)));
        let pts: Vec<V3> = pb.pts.iter().map(|&p| refl(p)).collect();
        let Some(m) = Poly::hull(&pts) else {
            continue;
        };
        if solids
            .iter()
            .any(|sd| sd.poly.as_ref().is_some_and(|q| same(q, &m)))
        {
            continue;
        }
        solids[i].poly = Some(m);
    }
}

/// 立体・面の重なりを見分ける鍵（頂点・軸の向き・曲率を 1e-6 で丸めたもの）
fn face_key(f: &Face) -> Vec<i64> {
    let q = |v: f64| (v * 1e6).round() as i64;
    let mut k: Vec<i64> = f.frame.o.iter().map(|&v| q(v)).collect();
    k.extend(f.axis().iter().map(|&v| q(v)));
    k.push(q(f.c * 1e3));
    k.push(q(f.cx * 1e3));
    k.extend(f.off.iter().map(|&v| q(v)));
    match f.outline {
        Outline::Circle => {}
        Outline::Ellipse(h) => k.extend([1, q(h[0]), q(h[1])]),
        Outline::Rect(h) => k.extend([2, q(h[0]), q(h[1])]),
    }
    k
}

impl Face {
    /// 大域座標で d だけ平行に動かす
    pub fn shift(&mut self, d: V3) {
        self.frame.o = add(self.frame.o, d);
    }
}

impl Solid {
    /// 同じ位置・形の立体を見分ける鍵（前後の面を入れ替えても同じ）
    pub fn key(&self) -> Vec<i64> {
        let mut a = face_key(&self.front);
        let mut b = face_key(&self.back);
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        a.extend(b);
        a.push((self.rim * 1e6).round() as i64);
        // 形を別に持つ立体は、同じ面に置いた別の立体（六角柱の BS の 2 つの半分など）を頂点の重心で見分ける
        if let Some(p) = &self.poly {
            let c = p.pts.iter().fold([0.0; 3], |s, &q| add(s, q));
            a.extend(c.map(|v| (v / p.pts.len().max(1) as f64 * 1e6).round() as i64));
        }
        a
    }
}

/// 重ねた場面の、番号を付ける系に無い面の番号（[`Scene::renumber`]）
pub const NO_SURF: usize = u32::MAX as usize;

impl Scene {
    /// 立体と面の番号を付け直す（重ね描きで、別の構成の面を今の系の番号で指すため）。今の系に無い面（None）は
    /// [`NO_SURF`]
    pub fn renumber(&mut self, to: impl Fn(usize) -> Option<usize>) {
        let faces = (self
            .solids
            .iter_mut()
            .flat_map(|s| [&mut s.front, &mut s.back]))
        .chain(self.plates.iter_mut().map(|p| &mut p.face));
        for f in faces {
            f.surf = to(f.surf).unwrap_or(NO_SURF);
        }
    }
}

/// 複数の構成（.zmx のマルチコンフィグ・プロジェクトの状態・BS の経路）の場面を 1 つに重ねる。
///
/// 構成 k（0 始まり）は大域座標で k·offset だけずらす（OpticStudio のレイアウトの構成ごとのオフセットと同じ）。
/// 同じ位置・形の立体と面は 1 つだけ残す（ずらせば構成ごとに別の位置なので、玉も構成ごとに描く）。
/// 光線の [`RayPath::cfg`] は構成の番号、立体・面の名前の頭に構成の名前を付ける（構成が 2 つ以上のとき）
pub fn overlay(parts: Vec<(String, Scene)>, offset: V3) -> Result<Scene> {
    if parts.is_empty() {
        return Err(Error::Invalid("no configurations to overlay".into()));
    }
    let many = parts.len() > 1;
    let mut out = Scene {
        name: parts[0].1.name.clone(),
        solids: Vec::new(),
        plates: Vec::new(),
        stops: Vec::new(),
        mechs: Vec::new(),
        rays: Vec::new(),
        fields: 0,
        waves: parts[0].1.waves.clone(),
        configs: parts.iter().map(|p| p.0.clone()).collect(),
        ports: Vec::new(),
        axes: Vec::new(),
        hidden_rays: 0,
    };
    let mut skeys: Vec<Vec<i64>> = Vec::new();
    let mut pkeys: Vec<Vec<i64>> = Vec::new();
    for (k, (label, sc)) in parts.into_iter().enumerate() {
        let d = scale(offset, k as f64);
        let tag = |n: &str| {
            if many {
                format!("{label} {n}")
            } else {
                n.to_string()
            }
        };
        for mut sd in sc.solids {
            sd.front.shift(d);
            sd.back.shift(d);
            if let Some(p) = &mut sd.poly {
                p.pts.iter_mut().for_each(|q| *q = add(*q, d));
            }
            let key = sd.key();
            if skeys.contains(&key) {
                continue;
            }
            skeys.push(key);
            sd.name = tag(&sd.name);
            out.solids.push(sd);
        }
        for mut p in sc.plates {
            p.face.shift(d);
            let mut key = face_key(&p.face);
            key.push((p.face.semi * 1e6).round() as i64);
            key.extend(p.rect.iter().flatten().map(|v| (v * 1e6).round() as i64));
            if pkeys.contains(&key) {
                continue;
            }
            pkeys.push(key);
            p.name = tag(&p.name);
            out.plates.push(p);
        }
        for mut f in sc.stops {
            f.shift(d);
            let key = |f: &Face| (face_key(f), (f.semi * 1e6).round() as i64);
            if !out.stops.iter().any(|x| key(x) == key(&f)) {
                out.stops.push(f);
            }
        }
        for mut m in sc.mechs {
            m.frame.o = add(m.frame.o, d);
            if out.mechs.iter().any(|x| x.key() == m.key()) {
                continue;
            }
            m.name = tag(&m.name);
            out.mechs.push(m);
        }
        for mut r in sc.rays {
            r.points.iter_mut().for_each(|p| *p = add(*p, d));
            r.cfg = k;
            out.rays.push(r);
        }
        if k == 0 {
            out.ports = sc.ports;
            out.axes = sc.axes;
        }
        out.fields = out.fields.max(sc.fields);
        out.hidden_rays += sc.hidden_rays;
    }
    Ok(out)
}

/// 面 a〜b を含むいちばん狭い玉・群の名前（プロジェクトの要素の id・型番など。読込で作った lens1 … は使わない）
fn unit_name(s: &System, a: usize, b: usize) -> Option<&str> {
    s.units
        .iter()
        .filter(|u| !u.auto)
        .filter_map(|u| {
            let sp = u.spans.iter().find(|sp| sp[0] <= a && b <= sp[1])?;
            Some((sp[1] - sp[0], u.name.as_str()))
        })
        .min_by_key(|x| x.0)
        .map(|x| x.1)
}

fn medium_name(s: &System, j: usize) -> String {
    // 鏡・座標ブレーク・無視する面は前の媒質を引き継ぐ
    let mut k = j;
    loop {
        let d = &s.surfaces[k];
        if k == 0 || !(d.is_mirror() || d.is_coord_break() || d.ignore) {
            return d.mat.name();
        }
        k -= 1;
    }
}

/// 物体面の大きさ: 視野の最大の物体高（物体高の視野でなければ 0 にせず、主光線の開始点から）
fn obj_semi(s: &System) -> f64 {
    let mut m: f64 = 0.0;
    for i in 0..s.fields.len() {
        let (hx, hy) = s.hxhy(i);
        if let Ok(lensbench_core::system::ObjSpec::Point(p)) = s.object_spec(hx, hy) {
            m = m.max(p[0].hypot(p[1]));
        }
    }
    m
}

/// 光線の線から、座標ブレークの点のうち、前後の点を結ぶ直線の上で前の点より後ろに戻る点（光線の延長の上の交点）を除く。
/// 平板の BS の口の座標は軸上で板の厚さの所にあり、傾いた板の縁の側では光線が実際に通った裏面より手前になるため。
/// 光の通る面（負の厚さで戻るダミー面も含む）の点は除かない
#[doc(hidden)]
pub fn drop_virtual_points(pts: &mut Vec<V3>, cbs: &[bool]) -> Vec<bool> {
    if pts.len() < 3 || cbs.len() != pts.len() {
        return Vec::new();
    }
    let mut keep = vec![true; pts.len()];
    let mut prev = 0;
    for k in 1..pts.len() - 1 {
        let (a, b, c) = (pts[prev], pts[k], pts[k + 1]);
        let ab = sub(b, a);
        let ac = sub(c, a);
        let lac = dot(ac, ac).sqrt();
        if !cbs[k] || lac == 0.0 {
            prev = k;
            continue;
        }
        // b から直線 ac までの距離
        let t = dot(ab, ac) / (lac * lac);
        let off = sub(ab, scale(ac, t));
        let on_line = dot(off, off).sqrt() <= 1e-9 * (1.0 + lac);
        // 前の点より後ろ（t < 0）だけ。先の点より先（t > 1）は虚の物体から始まる線などで、描く
        if on_line && t < -1e-12 {
            keep[k] = false;
        } else {
            prev = k;
        }
    }
    let mut k = 0;
    pts.retain(|_| {
        k += 1;
        keep[k - 1]
    });
    keep
}
