//! 物の場面（非順次の追跡の段 1）: 順次の系・プロジェクトから、物（玉・鏡・絞り・検出器・機構部品）を大域の座標に
//! 1 回だけ置いた並びを作る。
//!
//! - 順次の系の面は、大域の座標で同じ所・同じ形の面（往復で 2 回通る面、BS の別の経路の同じ面）を 1 つの面にまとめる。
//!   同じかどうかは、頂点・軸（向きは逆でもよい）と、面の上の点が相手の面の上に乗ることで見る（[`SAME_TOL`]）。
//!   働きの違う面（理想レンズとダミー面など）と、向きの違う開口は、同じ所にあっても別の面。
//!   同じ系の中で反射を挟まずに続く面（間隔 0 で重ねた ND・開口、接したレンズ）は、同じ所にあっても別の面のまま
//! - 玉は、ガラスを挟む 2 面ごとの区間（[`Region`]）でつながった面の集まり。区間の縁は OpticStudio の玉の形と同じ:
//!   面の形は縁の半径（[`System::shape_radius`]）まで、その外は玉の半径（[`System::lens_radius`]）まで
//!   平らな輪、側面は玉の半径の円柱。2 面の軸がそろわない区間（偏心した玉）と、円でない開口の面（BS のキューブ）の
//!   区間は縁を作らない（[`Object::closed`] が false）
//! - 空気中の鏡は鏡、空気中で開口を持つ面と絞りは絞り、像面は検出器、理想レンズなど空気中の働きのある面と、空気中の
//!   膜の面（ND・理想の BS の分ける面。厚さ 0 の板）は面にする
//! - 機構部品（系の `mechanics`）は、部品の座標の輪ごとの内壁・外壁の円柱と端の輪
//!
//! 面の名前は、展開の面の出どころ（[`SurfOrigin::face`]）の [`FaceId`]。まとめた面はどの名前・どの系の面から来たかを
//! 全部持つ（[`Face::refs`]）。面の両側の媒質は、面の局所座標の −z 側（[`Face::minus`]）と +z 側（[`Face::plus`]）。

use crate::{expand, scene_aperture, Env, ExpandOpts, Expansion, FaceId, Project, SurfOrigin};
use lensbench_core::action::Action;
use lensbench_core::material::Material;
use lensbench_core::math::{add, col, dot, mtv, mv, norm, sub, V3};
use lensbench_core::surface::{Aperture, Surface};
use lensbench_core::system::Frame;
use lensbench_core::{invalid, Result, System};
use std::f64::consts::SQRT_2;

/// 同じ面とみなす位置のずれ [mm]（頂点・面の上の点）と軸の向きのずれ（1 − |cos|）
pub const SAME_TOL: f64 = 1e-9;

/// 物の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectKind {
    /// ガラスの立体（貼り合わせ・プリズム・BS のキューブを含む）
    Lens,
    /// 空気中の鏡
    Mirror,
    /// 空気中の開口（絞り・遮光板）。開口の外は遮る
    Stop,
    /// 空気中の働きのある面（理想レンズ・Jones 面、膜の面（ND・理想の BS の分ける面）など）
    Plane,
    /// 検出器（像面）
    Detector,
    /// 機構部品（壁で光を遮る）
    Mech,
}

/// 面の形（面の局所座標）
#[derive(Debug, Clone)]
pub enum Shape {
    /// 順次の系の面の形（矢高・開口は面のまま。形は `extent` の半径まで）
    Optical {
        surface: Box<Surface>,
        /// 面の形の及ぶ半径（玉の面は縁の半径、ほかは半直径）
        extent: f64,
    },
    /// z = 一定の平らな輪（内側の半径〜外側の半径）
    Annulus { r0: f64, r1: f64, z: f64 },
    /// z 軸のまわりの円柱（半径、z の範囲）
    Cylinder { r: f64, z0: f64, z1: f64 },
    /// z = 一定の平らな正方形の板（半径 r0 の丸い穴の外、一辺の半分 half まで。辺は x・y 軸に沿う）
    Plate { r0: f64, half: f64, z: f64 },
    /// z 軸に沿う正方形の柱の 4 つの側面（一辺の半分、z の範囲）
    Sides { half: f64, z0: f64, z1: f64 },
}

impl Shape {
    /// 局所の原点からの大きさの上限
    pub fn reach(&self) -> f64 {
        match self {
            Shape::Optical { extent, .. } => *extent,
            Shape::Annulus { r1, z, .. } => r1 + z.abs(),
            Shape::Cylinder { r, z0, z1 } => r + z0.abs().max(z1.abs()),
            Shape::Plate { half, z, .. } => half * SQRT_2 + z.abs(),
            Shape::Sides { half, z0, z1, .. } => half * SQRT_2 + z0.abs().max(z1.abs()),
        }
    }
}

/// 面がどの系の何番の面から来たか
#[derive(Debug, Clone, PartialEq)]
pub struct SurfRef {
    /// 系の番号（[`Scene::systems`]）
    pub system: usize,
    /// 系の面の番号
    pub surf: usize,
    /// その面の局所座標の z が場面の面の z と逆向き
    pub flipped: bool,
    /// プロジェクトの面の名前
    pub face: Option<FaceId>,
}

/// 同じ所に重なった面の組の中での順（間隔 0 なので座標では決まらない）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stack {
    /// 組の最初の面（[`Scene::faces`]）
    pub first: usize,
    /// 組の中での位置（組の最初の面の局所の +z の向きに増える）
    pub level: f64,
}

/// 場面の面
#[derive(Debug, Clone)]
pub struct Face {
    /// 物の番号（[`Scene::objects`]）
    pub object: usize,
    /// 局所座標（大域の原点と、列が軸の回転）
    pub frame: Frame,
    pub shape: Shape,
    /// 局所の −z 側・+z 側の媒質
    pub minus: Material,
    pub plus: Material,
    /// 局所の −z 側・+z 側の媒質の、来た系の波長ごとの屈折率（面ごとのずれ dn・disp・nd・vd 込み。同じ名前の材料でも
    /// 面によって違うことがある）
    pub n: [Vec<f64>; 2],
    /// 膜の名前（無ければ空）
    pub coat: String,
    /// ほかの面と同じ所に重なった面（間隔 0 で続く ND・開口・接したレンズの面など）なら、その組の中での順
    pub stack: Option<Stack>,
    /// 来た順次の系の面（縁の面は空）
    pub refs: Vec<SurfRef>,
    /// 順次の面だけでは閉じない立体（プリズム）の面・閉じる面なら、その本当の形（面は立体の内側だけ）
    pub outline: Option<std::sync::Arc<crate::solid::Outline>>,
}

impl Face {
    /// 局所座標の点を大域へ
    pub fn to_global(&self, p: V3) -> V3 {
        add(self.frame.o, mv(&self.frame.r, p))
    }
    /// 大域の点を局所座標へ
    pub fn to_local(&self, p: V3) -> V3 {
        mtv(&self.frame.r, sub(p, self.frame.o))
    }
    /// 局所の z 軸（大域）
    pub fn axis(&self) -> V3 {
        col(&self.frame.r, 2)
    }
    /// 局所座標の点 p が面の形の中か（立体の本当の形で切る）
    pub fn keeps(&self, p: V3) -> bool {
        self.outline
            .as_ref()
            .is_none_or(|o| o.keeps(self.to_global(p)))
    }
    /// 両側の媒質が同じか（材料の名前と屈折率）
    pub fn same_media(&self) -> bool {
        self.minus.label() == self.plus.label() && same_index(&self.n[0], &self.n[1])
    }
    /// 面の名前（来た面の名前のうち最初のもの）
    pub fn name(&self) -> Option<&FaceId> {
        self.refs.iter().find_map(|r| r.face.as_ref())
    }
}

/// 物
#[derive(Debug, Clone)]
pub struct Object {
    pub name: String,
    pub kind: ObjectKind,
    /// 面の番号（[`Scene::faces`]）
    pub faces: Vec<usize>,
    /// 縁まで閉じた立体か（玉で縁を作れなかった区間があれば false。玉以外は true）
    pub closed: bool,
}

/// 玉の中のガラスの区間: 2 つの光学面の間の媒質
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    /// 前・後の面（[`Scene::faces`]、順次の系で通った順）
    pub a: usize,
    pub b: usize,
    pub material: Material,
    /// 媒質の屈折率（波長ごと、ずれ込み）
    pub n: Vec<f64>,
}

/// 物の場面
#[derive(Debug, Clone, Default)]
pub struct Scene {
    pub objects: Vec<Object>,
    pub faces: Vec<Face>,
    pub regions: Vec<Region>,
    /// 足した順次の系の名前（[`SurfRef::system`] の番号の順）
    pub systems: Vec<String>,
    /// 面・区間の屈折率（[`Face::n`]・[`Region::n`]）を持つ波長 [µm]。空なら、最初に足した系の波長
    pub wavelengths: Vec<f64>,
    /// 縁を作れなかった区間などの注意
    pub notes: Vec<String>,
    /// 面ごとの玉の縁の値（光学面だけ）: (縁の半径, 玉の半径)
    edge: Vec<Option<(f64, f64)>>,
    /// 足した機構部品（同じ部品を 2 回足さない）
    mech_keys: Vec<Vec<i64>>,
    finished: bool,
}

/// 面 j の媒質の前後（順次の系の進む向きで）
fn media(s: &System) -> Vec<(Material, Material)> {
    let mut before = Material::Air;
    s.surfaces
        .iter()
        .map(|d| {
            let after = match &d.mat {
                Material::Mirror | Material::Inherit => before.clone(),
                m => m.clone(),
            };
            let r = (before.clone(), after.clone());
            // 無視した面の後ろの媒質は、次の面の前の媒質にならない（[`System::index_before`] と同じ）
            if !d.ignore {
                before = after;
            }
            r
        })
        .collect()
}

/// 場面の波長での系の屈折率。系の波長が場面と違えば（光束・状態ごとに波長の違うプロジェクト）、場面の波長を足した系で求める
struct Indices<'a> {
    /// 屈折率を引く系。場面の波長で決まらない材料があれば None（屈折率は NaN になり、使う側で誤りにする）
    s: Option<std::borrow::Cow<'a, System>>,
    /// s の波長のうち、場面の波長の始まりの番号
    from: usize,
    /// 場面の波長の数
    nw: usize,
}

impl<'a> Indices<'a> {
    fn new(s: &'a System, waves: &[f64]) -> Indices<'a> {
        use std::borrow::Cow;
        let nw = waves.len();
        if s.wavelengths == waves {
            let s = Some(Cow::Borrowed(s));
            return Indices { s, from: 0, nw };
        }
        let more = waves.iter().try_fold(Cow::Borrowed(s), |t, &lam| {
            t.with_wavelength(lam).ok().map(|x| Cow::Owned(x.0))
        });
        Indices {
            s: more,
            from: s.wavelengths.len(),
            nw,
        }
    }

    fn get(&self, f: impl Fn(&System) -> Option<Vec<f64>>) -> Vec<f64> {
        (self.s.as_deref().and_then(f))
            .map_or_else(|| vec![f64::NAN; self.nw], |n| n[self.from..].to_vec())
    }

    /// 面 j の後ろの媒質
    fn after(&self, j: usize) -> Vec<f64> {
        self.get(|s| Some(s.n(j).to_vec()))
    }

    fn material(&self, m: &Material) -> Vec<f64> {
        self.get(|s| s.material_index(m).ok())
    }

    /// 面 j の前後の媒質（材料は [`sides`] と同じ）
    fn sides(&self, j: usize) -> (Vec<f64>, Vec<f64>) {
        (
            self.get(|s| Some(side_indices(s, j).0)),
            self.get(|s| Some(side_indices(s, j).1)),
        )
    }
}

/// 面 j の前後の媒質の屈折率（系の波長ごと、材料は [`sides`] と同じ）。決まらなければ NaN（使う側で誤りにする）
fn side_indices(s: &System, j: usize) -> (Vec<f64>, Vec<f64>) {
    let d = &s.surfaces[j];
    let nw = s.wavelengths.len();
    let before: Vec<f64> = (0..nw).map(|w| s.index_before(j, w)).collect();
    let of = |m: &Material| s.material_index(m).unwrap_or_else(|_| vec![f64::NAN; nw]);
    let after = match &d.reflect {
        Some(r) if d.is_mirror() && r.n.len() == nw => r.n.clone(),
        Some(r) if d.is_mirror() => of(&behind(&r.mat)),
        // 像面の後ろは、系の追跡では前の媒質のまま。場面では像面に書いた材料
        _ if j == s.image() && !d.is_mirror() && d.mat.is_medium() => of(&d.mat),
        _ => s.n(j).to_vec(),
    };
    (before, after)
}

/// 屈折率が全部の波長で同じか（丸めの差は見ない）
fn same_index(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1e-12)
}

fn same_mat(a: &Material, b: &Material) -> bool {
    match (a, b) {
        (Material::Glass(x), Material::Glass(y)) => x.eq_ignore_ascii_case(y),
        _ => a == b,
    }
}

/// 玉の面 j の範囲（頂点からの半径）。中心の合った円の開口の面は形の終わる半径。偏心した円の開口の面は、開口の全部を含む半径
/// （開口の中の光がすり抜けないように。開口の外は開口で切る）
fn reach(s: &System, j: usize) -> f64 {
    let d = &s.surfaces[j];
    match d.ap {
        Aperture::Circular { max, dx, dy, .. } if dx != 0.0 || dy != 0.0 => {
            d.semi.max(max + dx.hypot(dy)) + d.chip_zone
        }
        _ => s.shape_radius(j, true, 1.0),
    }
}

/// 場面の面 g が、頂点 f・面 d（形の半径 extent）と同じ所・同じ形の光学面か: (g の面, 局所の z が逆向きか)
fn same_place<'a>(g: &'a Face, f: &Frame, d: &Surface, extent: f64) -> Option<(&'a Surface, bool)> {
    let Shape::Optical {
        surface,
        extent: e2,
    } = &g.shape
    else {
        return None;
    };
    let scale = 1.0 + norm(f.o);
    if norm(sub(g.frame.o, f.o)) > SAME_TOL * scale {
        return None;
    }
    let c = dot(col(&f.r, 2), g.axis());
    if 1.0 - c.abs() > SAME_TOL {
        return None;
    }
    // 面の上の点が相手の面に乗る（小さい方の半径の中の点。半径の決まっていない面は、もう片方の半径で比べる）
    let r = match (extent > 0.0, *e2 > 0.0) {
        (true, true) => extent.min(*e2),
        (false, false) => 1.0,
        _ => extent.max(*e2),
    };
    // 面の誤差は許しの幅より小さいことがあるので、有無を別に比べる
    if d.figure().is_some() != surface.figure().is_some() {
        return None;
    }
    let (sh, sh2) = (d.shape(), surface.shape());
    let pts = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (-0.7, 0.7), (0.5, -0.5)];
    let ok = pts.iter().all(|&(u, v)| {
        let (x, y) = (u * r, v * r);
        let z = sh.sag(x, y).0;
        let p = add(f.o, mv(&f.r, [x, y, z]));
        let q = g.to_local(p);
        let z2 = sh2.sag(q[0], q[1]).0;
        (z.is_nan() && z2.is_nan()) || (q[2] - z2).abs() <= SAME_TOL * scale
    });
    ok.then_some((surface, c < 0.0))
}

/// 面の働きの種類。境界の屈折・反射と複屈折材の境界は同じ種類（1 つの面を、経路によって通ったり反射したりする）
fn works(d: &Surface) -> u8 {
    match d.action() {
        Action::Refract | Action::Reflect { .. } | Action::Birefringent(_) => 0,
        Action::Paraxial { .. } => 1,
        Action::Jones(_) => 2,
        Action::Diffract(_) => 3,
        Action::Fresnel(_) => 4,
        Action::User(_) => 5,
    }
}

/// 順次の系の面 1 つを光が通るところ（場面の面にするか、場面の面と比べるもの）
struct Pass {
    /// 系の面の番号
    surf: usize,
    kind: ObjectKind,
    frame: Frame,
    /// 光学面の半径（玉は平らな縁の始まり）
    extent: f64,
    /// 局所の −z 側・+z 側の媒質（部分反射の面は、入った側と向こうの媒質）
    minus: Material,
    plus: Material,
    /// 局所の −z 側・+z 側の媒質の屈折率（[`Face::n`]）
    n: [Vec<f64>; 2],
    /// 軸の光線の大域の向き（面に入る前）
    dir: V3,
}

impl Pass {
    /// 局所の z が逆向き（flipped）の場面の面から見た、−z 側・+z 側の媒質
    fn media(&self, flipped: bool) -> (&Material, &Material) {
        if flipped {
            (&self.plus, &self.minus)
        } else {
            (&self.minus, &self.plus)
        }
    }
}

/// 系をたどる間に通った場面の面
#[derive(Default)]
struct Walk {
    /// これまでに通った反射の数
    turns: usize,
    /// 場面の面 → 最後に通ったときの反射の数
    last: std::collections::HashMap<usize, usize>,
}

impl Walk {
    /// 通ったばかりで、その後に反射していない面か（光はその面に戻れない）
    fn just_passed(&self, k: usize) -> bool {
        self.last.get(&k) == Some(&self.turns)
    }

    /// 場面の面 k を、系の面 d として通る
    fn pass(&mut self, k: usize, d: &Surface) {
        self.turns += usize::from(d.is_mirror());
        self.last.insert(k, self.turns);
    }
}

/// 系 s の、場面の物になる面を光の順に（md は [`media`]）。軸の光線の大域の向きは、物体の空間の軸から始め、反射の面
/// （頂点の法線＝面の局所の z）で折り返す。面の局所の +z へ進むかはこの向きと面の z の内積で決める。鏡の回数の偶奇では
/// 決めない: BS を大域の座標に置く（`at`）・合流で入る BS は、座標ブレークで局所の z を光の進む向きにそろえるので、
/// 偶奇と合わない
fn passes(s: &System, md: &[(Material, Material)], ix: &Indices) -> Vec<Pass> {
    let fr = s.frames();
    let mut dir = col(&fr.obj.r, 2);
    let mut out = Vec::new();
    for j in (1..=s.image()).filter(|&j| counts(s, j)) {
        let d = &s.surfaces[j];
        let Some(frame) = fr.surf[j] else { continue };
        let n = col(&frame.r, 2);
        let along = dot(dir, n);
        let dir_in = dir;
        if d.is_mirror() {
            dir = [0, 1, 2].map(|i| dir[i] - 2.0 * along * n[i]);
        }
        let (before, after) = sides(d, &md[j]);
        // 空気中の膜の無いダミー面: 物ではない
        let Some(kind) = kind_of(s, j, &before, &after) else {
            continue;
        };
        let (n_before, n_after) = ix.sides(j);
        let (minus, plus, n) = if along >= 0.0 {
            (before, after, [n_before, n_after])
        } else {
            (after, before, [n_after, n_before])
        };
        out.push(Pass {
            surf: j,
            kind,
            frame,
            extent: if kind == ObjectKind::Lens {
                reach(s, j)
            } else {
                d.semi
            },
            minus,
            plus,
            n,
            dir: dir_in,
        });
    }
    out
}

/// 面 d の両側の媒質（md は [`media`] の面 d の値）。境界での部分反射（光束の turn・BS の反射）は、向こうの媒質が
/// 反射の欄に書いてある
fn sides(d: &Surface, md: &(Material, Material)) -> (Material, Material) {
    let (before, mut after) = md.clone();
    if let Some(rf) = d.reflect.as_ref().filter(|_| d.is_mirror()) {
        after = behind(&rf.mat);
    }
    (before, after)
}

/// 部分反射の面の向こうの媒質（反射の欄の名前 mat）
fn behind(mat: &str) -> Material {
    if mat.is_empty() {
        Material::Air
    } else {
        Material::parse(mat)
    }
}

/// 系 s の面 j（両側の媒質は [`sides`]）が場面で作る物の種類。空気中の膜の無いダミー面は物ではない（None）。空気中の
/// 膜の面（ND など）と空気どうしの部分反射（理想の BS の分ける面）は、厚さ 0 の板として働きのある面
fn kind_of(s: &System, j: usize, before: &Material, after: &Material) -> Option<ObjectKind> {
    let d = &s.surfaces[j];
    let partial = d.is_mirror() && d.reflect.is_some();
    Some(if j == s.image() {
        ObjectKind::Detector
    } else if !before.is_air() || !after.is_air() {
        ObjectKind::Lens
    } else if d.is_mirror() && !partial {
        ObjectKind::Mirror
    } else if j == s.stop() || !matches!(d.ap, Aperture::None | Aperture::Floating { .. }) {
        ObjectKind::Stop
    } else if !matches!(d.action(), Action::Refract) && !partial {
        ObjectKind::Plane
    } else if partial || !d.coat.is_empty() {
        // 空気中の膜の面: 膜の R・T で反射・透過・吸収する厚さ 0 の板。理想の BS の分ける面は、通る経路では膜の
        // ダミー面、反射の経路では部分反射の面で、同じ所の 1 つの面にまとまる
        ObjectKind::Plane
    } else {
        return None;
    })
}

/// 系 s の面 j を含む要素（[`System::units`]、自動で作ったものを除く）のうち、いちばん狭いものの名前
fn unit_of(s: &System, j: usize) -> Option<&str> {
    s.units
        .iter()
        .filter(|u| !u.auto && !u.name.is_empty())
        .filter_map(|u| {
            let sp = u.spans.iter().find(|sp| sp[0] <= j && j <= sp[1])?;
            Some((sp[1] - sp[0], u.name.as_str()))
        })
        .min_by_key(|x| x.0)
        .map(|x| x.1)
}

/// 系 s の面 j が場面の物になるか（[`Scene`] に入れたときと同じ判定。像面の後・数えない面・ダミー面は false）
pub(crate) fn is_object(s: &System, j: usize) -> bool {
    if j > s.image() || !counts(s, j) {
        return false;
    }
    let (before, after) = sides(&s.surfaces[j], &media(s)[j]);
    kind_of(s, j, &before, &after).is_some()
}

/// 面が光学面として場面に入るか（物体面・無視・座標ブレークを除く）
fn counts(s: &System, j: usize) -> bool {
    j >= 1 && !s.surfaces[j].ignore && !s.surfaces[j].is_coord_break()
}

/// 系の大域座標を、プロジェクトの光束・経路で共通のもの（最初の面が基準。`at` と同じ座標）にする。`glrs` が像面などだと、
/// 基準の面の場所は光束・経路ごとに違うので、そのまま 1 つの場面に重ねると同じ物が別の場所に 2 つ置かれる
pub fn common_global(s: &mut System) -> Result<()> {
    if s.glrs != 1 {
        s.edit_raw(|rx| {
            rx.glrs = 1;
            Ok(())
        })?;
    }
    Ok(())
}

/// 場面を作るプロジェクトの展開と名前: 光束があれば光束ごと（`beam 名前`）、無ければ BS の経路ごと（`path TR`、BS が
/// 無ければ `system` の 1 つ）。展開の間はファイル・合流の先の BS の置き方を使い回す
pub fn expansions(p: &Project, env: &Env) -> Result<Vec<(String, Expansion)>> {
    let names = p.beam_names();
    let cache = crate::SourceCache::default();
    let one = |o: ExpandOpts| {
        expand(
            p,
            env,
            &ExpandOpts {
                cache: Some(&cache),
                ..o
            },
        )
        .map_err(|e| e.into_error())
    };
    if !names.is_empty() {
        return names
            .into_iter()
            .map(|n| {
                Ok((
                    format!("beam {n}"),
                    one(ExpandOpts {
                        state: Some(n),
                        ..Default::default()
                    })?,
                ))
            })
            .collect();
    }
    let mut qs = crate::paths_cached(p, env, &cache)?;
    if qs.is_empty() {
        qs.push(String::new());
    }
    qs.into_iter()
        .map(|q| {
            let x = one(ExpandOpts {
                path: (!q.is_empty()).then_some(q.as_str()),
                ..Default::default()
            })?;
            let label = if q.is_empty() {
                "system".to_string()
            } else {
                format!("path {q}")
            };
            Ok((label, x))
        })
        .collect()
}

/// 重なった面の組の中の位置 s に、向き d の光が当たる順（小さい方が先）
pub fn stack_rank(faces: &[Face], s: Stack, d: V3) -> f64 {
    if dot(d, faces[s.first].axis()) >= 0.0 {
        s.level
    } else {
        -s.level
    }
}

impl Scene {
    pub fn new() -> Scene {
        Scene::default()
    }

    /// 屈折率を waves [µm] で持つ場面（[`Scene::wavelengths`]）
    pub fn at_wavelengths(waves: &[f64]) -> Scene {
        Scene {
            wavelengths: waves.to_vec(),
            ..Scene::default()
        }
    }

    /// プロジェクトの場面: [`expansions`] の展開を全部足したもの
    pub fn from_project(p: &Project, env: &Env) -> Result<Scene> {
        let mut sc = Scene::new();
        for (label, mut x) in expansions(p, env)? {
            common_global(&mut x.system)?;
            sc.add_system(&label, &x.system, Some(&x.map))?;
        }
        sc.finish()?;
        Ok(sc)
    }

    /// 順次の系 s（名前 label）の物を足す。map は展開の面の出どころ（無ければ面の名前は None）。足し終えたら
    /// [`Self::finish`] で玉の縁を作る
    pub fn add_system(
        &mut self,
        label: &str,
        s: &System,
        map: Option<&[SurfOrigin]>,
    ) -> Result<()> {
        if self.finished {
            invalid!("scene: a system can't be added after the scene is finished");
        }
        if let Some(m) = map {
            if m.len() != s.surfaces.len() {
                invalid!(
                    "the surface origins ({}) don't match the system ({} surfaces)",
                    m.len(),
                    s.surfaces.len()
                );
            }
        }
        let sys = self.systems.len();
        self.systems.push(label.to_string());
        if self.wavelengths.is_empty() {
            self.wavelengths = s.wavelengths.clone();
        }
        let ix = Indices::new(s, &self.wavelengths);
        let fr = s.frames();
        let md = media(s);
        let img = s.image();
        let mut walk = Walk::default();
        // この系で直前に通った場面の面
        let mut prev: Option<usize> = None;
        // 系の面 j → 場面の面
        let mut at: Vec<Option<usize>> = vec![None; s.surfaces.len()];
        for pass in passes(s, &md, &ix) {
            let j = pass.surf;
            let d = &s.surfaces[j];
            let extent = pass.extent;
            let edge = (pass.kind == ObjectKind::Lens).then(|| {
                (
                    s.shape_radius(j, true, 1.0),
                    s.lens_radius(j).max(s.shape_radius(j, true, 1.0)),
                )
            });
            let face = map.and_then(|m| m[j].face.clone());
            let k = match self.find_same(&pass, d, &walk) {
                Some((k, flipped)) => {
                    self.merge(k, d.semi, extent, edge);
                    // 同じ面の両側の媒質が系の間で合うか
                    let (m2, p2) = pass.media(flipped);
                    let g = &self.faces[k];
                    if !same_mat(&g.minus, m2) || !same_mat(&g.plus, p2) {
                        let (a, b) = (m2.name(), p2.name());
                        let (c, e) = (g.minus.name(), g.plus.name());
                        self.notes.push(format!(
                            "scene: {label} surface {j} has the media {a} | {b} but the same face has {c} | {e}"
                        ));
                    } else if !same_index(&g.n[0], &pass.n[usize::from(flipped)])
                        || !same_index(&g.n[1], &pass.n[usize::from(!flipped)])
                    {
                        self.notes.push(format!(
                            "scene: {label} surface {j} has other refractive indices than the same face passed before, which are used"
                        ));
                    }
                    self.faces[k].refs.push(SurfRef {
                        system: sys,
                        surf: j,
                        flipped,
                        face,
                    });
                    k
                }
                None => {
                    // 物の名前: 展開の面の出どころのブロック、無ければ系の要素（読み込んだプロジェクトの系）
                    let name = map
                        .and_then(|m| m[j].blocks.first().cloned())
                        .or_else(|| unit_of(s, j).map(str::to_string))
                        .unwrap_or_default();
                    let stack = self.stack_of(&pass, d, prev);
                    let o = self.objects.len();
                    self.objects.push(Object {
                        name,
                        kind: pass.kind,
                        faces: Vec::new(),
                        closed: true,
                    });
                    self.faces.push(Face {
                        object: o,
                        frame: pass.frame,
                        shape: Shape::Optical {
                            surface: Box::new(d.clone()),
                            extent,
                        },
                        minus: pass.minus,
                        plus: pass.plus,
                        n: pass.n,
                        coat: d.coat.clone(),
                        stack,
                        refs: vec![SurfRef {
                            system: sys,
                            surf: j,
                            flipped: false,
                            face,
                        }],
                        outline: map.and_then(|m| m[j].outline.clone()),
                    });
                    self.edge.push(edge);
                    let k = self.faces.len() - 1;
                    self.objects[o].faces.push(k);
                    k
                }
            };
            at[j] = Some(k);
            walk.pass(k, d);
            prev = Some(k);
        }
        // ガラスの区間: 媒質がガラスの、続く 2 つの光学面
        let js: Vec<usize> = (1..=img).filter(|&j| at[j].is_some()).collect();
        for w in js.windows(2) {
            let (ja, jb) = (w[0], w[1]);
            let m = md[ja].1.clone();
            if m.is_air() || !m.is_medium() {
                continue;
            }
            let (a, b) = (at[ja].unwrap_or(0), at[jb].unwrap_or(0));
            if a == b {
                continue;
            }
            let dup = self
                .regions
                .iter()
                .any(|r| (r.a == a && r.b == b) || (r.a == b && r.b == a));
            // 立体の本当の形を持つ面（プリズム）の間は縁を作らない（閉じる面は下で足す）
            let solid = self.faces[a].outline.is_some() && self.faces[b].outline.is_some();
            if !dup && !solid {
                self.regions.push(Region {
                    a,
                    b,
                    material: m,
                    n: ix.after(ja),
                });
            }
            // 検出器（像面）はガラスに接していても玉にまとめない（種類が消えないように）
            let (oa, ob) = (self.faces[a].object, self.faces[b].object);
            if self.objects[oa].kind != ObjectKind::Detector
                && self.objects[ob].kind != ObjectKind::Detector
            {
                self.join(oa, ob);
            }
        }
        // 中実のプリズムを閉じる面（同じ立体は 1 度だけ）
        for j in 1..=img {
            let (Some(k), Some(o)) = (at[j], map.and_then(|m| m[j].outline.clone())) else {
                continue;
            };
            let glass = Material::Glass(o.glass.clone());
            let f = &self.faces[k];
            let n = if same_mat(&f.minus, &glass) {
                f.n[0].clone()
            } else if same_mat(&f.plus, &glass) {
                f.n[1].clone()
            } else {
                ix.material(&glass)
            };
            self.add_sides(f.object, &o, n);
        }
        // 機構部品
        for part in &s.mechanics {
            let (o, r) = part.frame_in(fr)?;
            // 描く断面（`profile`）と違い、保持径までは広げない（光を切る穴は書いてある径）
            let rings = part.opaque();
            let nw = self.wavelengths.len();
            self.add_mech(&part.name, Frame { o, r }, &rings, part.square, nw);
        }
        Ok(())
    }

    /// 足し終えた場面の玉の縁（平らな輪と側面の円柱）を作る
    pub fn finish(&mut self) -> Result<()> {
        if self.finished {
            return Ok(());
        }
        self.finished = true;
        let regions = self.regions.clone();
        for r in &regions {
            self.add_edge(r);
        }
        // 空になった物（まとめた物）を除いて番号を詰める
        let mut new = vec![usize::MAX; self.objects.len()];
        let mut objs = Vec::new();
        for (i, o) in self.objects.iter().enumerate() {
            if !o.faces.is_empty() {
                new[i] = objs.len();
                objs.push(o.clone());
            }
        }
        for f in &mut self.faces {
            f.object = new[f.object];
        }
        self.objects = objs;
        Ok(())
    }

    /// 系 system の面 surf がまとめられた場面の面
    pub fn face_of(&self, system: usize, surf: usize) -> Option<usize> {
        self.faces
            .iter()
            .position(|f| f.refs.iter().any(|r| r.system == system && r.surf == surf))
    }

    /// 名前 id の面（場面の面）
    pub fn face_named(&self, id: &FaceId) -> Option<usize> {
        self.faces
            .iter()
            .position(|f| f.refs.iter().any(|r| r.face.as_ref() == Some(id)))
    }

    /// 場面に足していない順次の系 s の面ごとの、場面の面（同じ所に無ければ None）。面の選び方は [`Self::add_system`] と同じ
    pub fn locate_system(&self, s: &System) -> Vec<Option<usize>> {
        let mut at = vec![None; s.surfaces.len()];
        let mut walk = Walk::default();
        for pass in passes(s, &media(s), &Indices::new(s, &s.wavelengths)) {
            let d = &s.surfaces[pass.surf];
            let k = self.find_same(&pass, d, &walk).map(|x| x.0);
            match k {
                Some(k) => walk.pass(k, d),
                None => walk.turns += usize::from(d.is_mirror()),
            }
            at[pass.surf] = k;
        }
        at
    }

    /// 系の面 d の通り p と同じ所・同じ形の光学面: (場面の面, 局所の z が逆向きか)。同じ系で通ったばかりで、その後に
    /// 反射していない面（[`Walk`]）は別の面。同じ所に重なった面がいくつもあれば、両側の媒質・膜・開口・働きの合う数が
    /// 最も多い面で、同じ数なら光が先に当たる面（同じ膜の板を重ねて往復すると、戻りは逆の順に通る）
    fn find_same(&self, p: &Pass, d: &Surface, walk: &Walk) -> Option<(usize, bool)> {
        let hits = self.faces.iter().enumerate().filter_map(|(k, g)| {
            if self.objects[g.object].kind != p.kind || walk.just_passed(k) {
                return None;
            }
            let (surface, flipped) = same_place(g, &p.frame, d, p.extent)?;
            let same_ap = scene_aperture::same(g, surface.ap, &p.frame, d.ap);
            // 理想レンズ・偏光の面・回折の面などと、ただの面は別の物。同じ値の開口でも向きが違えば別の開口
            let turned = p.kind == ObjectKind::Stop && surface.ap == d.ap && !same_ap;
            if works(d) != works(surface) || turned {
                return None;
            }
            let (a, b) = p.media(flipped);
            let score = usize::from(same_mat(&g.minus, a) && same_mat(&g.plus, b))
                + usize::from(g.coat == d.coat)
                + usize::from(same_ap)
                + usize::from(works(d) != 0 && d.action() == surface.action());
            let rank = g.stack.map_or(0.0, |s| stack_rank(&self.faces, s, p.dir));
            Some((score, rank, k, flipped))
        });
        hits.min_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)))
            .map(|(_, _, k, flipped)| (k, flipped))
    }

    /// 新しい面 d（通り p）が場面の面と同じ所に重なるなら、その組の中での順（[`Face::stack`]）。直前に通った面 prev が
    /// 同じ組なら、光の向きでそのすぐ後ろ。そうでなければ、組のどの面よりも手前
    fn stack_of(&mut self, p: &Pass, d: &Surface, prev: Option<usize>) -> Option<Stack> {
        let dir = p.dir;
        let k = self
            .faces
            .iter()
            .position(|g| same_place(g, &p.frame, d, p.extent).is_some())?;
        let first = self.faces[k]
            .stack
            .get_or_insert(Stack {
                first: k,
                level: 0.0,
            })
            .first;
        let rank = |g: &Face| {
            g.stack
                .filter(|s| s.first == first)
                .map(|s| stack_rank(&self.faces, s, dir))
        };
        let ranks = || self.faces.iter().filter_map(rank);
        let at = match prev.and_then(|k| rank(&self.faces[k])) {
            Some(p) => {
                let next = ranks().filter(|&v| v > p).fold(f64::INFINITY, f64::min);
                if next.is_finite() {
                    0.5 * (p + next)
                } else {
                    p + 1.0
                }
            }
            None => ranks().fold(f64::INFINITY, f64::min) - 1.0,
        };
        // 組の軸に沿う位置に戻す（符号は自分の逆）
        let level = stack_rank(&self.faces, Stack { first, level: at }, dir);
        Some(Stack { first, level })
    }

    /// まとめた面の半径を広げる（経路で自動の半直径が違うとき、大きい方）
    fn merge(&mut self, k: usize, semi: f64, extent: f64, edge: Option<(f64, f64)>) {
        if let Shape::Optical { surface, extent: e } = &mut self.faces[k].shape {
            *e = e.max(extent);
            surface.semi = surface.semi.max(semi);
        }
        if let (Some(Some((a, b))), Some((c, d))) = (self.edge.get_mut(k), edge) {
            *a = a.max(c);
            *b = b.max(d);
        }
    }

    /// 物 b を物 a にまとめる（面を移す）
    fn join(&mut self, a: usize, b: usize) {
        if a == b {
            return;
        }
        let fs = std::mem::take(&mut self.objects[b].faces);
        for &k in &fs {
            self.faces[k].object = a;
        }
        self.objects[a].faces.extend(fs);
        self.objects[a].kind = ObjectKind::Lens;
        if self.objects[a].name.is_empty() {
            self.objects[a].name = std::mem::take(&mut self.objects[b].name);
        }
    }

    /// ガラスの区間の縁: 端の面の平らな輪と、側面の円柱
    fn add_edge(&mut self, r: &Region) {
        let (fa, fb) = (&self.faces[r.a], &self.faces[r.b]);
        let o = fa.object;
        let (Some((ea, ra)), Some((eb, rb))) = (self.edge[r.a], self.edge[r.b]) else {
            return;
        };
        let circ = |f: &Face| match &f.shape {
            Shape::Optical { surface, .. } => {
                matches!(surface.ap, Aperture::None | Aperture::Floating { .. })
                    || matches!(surface.ap, Aperture::Circular { min, dx, dy, .. } if min == 0.0 && dx == 0.0 && dy == 0.0)
            }
            _ => false,
        };
        // 軸がそろい、頂点の差が軸に沿う
        let ax = fa.axis();
        let d = sub(fb.frame.o, fa.frame.o);
        let along = dot(d, ax);
        let off = norm(sub(d, [ax[0] * along, ax[1] * along, ax[2] * along]));
        let c = dot(ax, fb.axis());
        let scale = 1.0 + norm(d);
        if !circ(fa) || !circ(fb) || 1.0 - c.abs() > SAME_TOL || off > SAME_TOL * scale {
            self.objects[o].closed = false;
            let name = self.objects[o].name.clone();
            let (a, b) = (r.a, r.b);
            // 名前の無いレンズは別の文にする（訳の中に英語の「a lens」が残らない）
            self.notes.push(if name.is_empty() {
                format!(
                    "scene: the edge of a lens between faces {a} and {b} isn't made (not coaxial or not a round aperture)"
                )
            } else {
                format!(
                    "scene: the edge of {name} between faces {a} and {b} isn't made (not coaxial or not a round aperture)"
                )
            });
            return;
        }
        let rim = ra.max(rb);
        let sag = |f: &Face, rr: f64| match &f.shape {
            Shape::Optical { surface, .. } => surface.nominal().sag(rr, 0.0).0,
            _ => 0.0,
        };
        // 面の縁（形の終わる半径）の点（大域）
        let (za, zb_own) = (sag(fa, ea), sag(fb, eb));
        let (pa, pb) = (fa.to_global([ea, 0.0, za]), fb.to_global([eb, 0.0, zb_own]));
        // a の座標での b の縁の z、b の座標での a の縁の z
        let zb = fa.to_local(pb)[2];
        let za_in_b = fb.to_local(pa)[2];
        // 面 f の、区間の向こうの側の媒質と屈折率
        let outside = |f: &Face| -> (Material, Vec<f64>) {
            if same_mat(&f.minus, &r.material) && same_index(&f.n[0], &r.n) {
                (f.plus.clone(), f.n[1].clone())
            } else {
                (f.minus.clone(), f.n[0].clone())
            }
        };
        let (out_a, out_b) = (outside(fa), outside(fb));
        let (frame_a, frame_b) = (fa.frame, fb.frame);
        let mut new = Vec::new();
        // 端の輪（ガラスは区間の内側、向こうは面の向こうの媒質）。toward: 局所の +z 側に区間がある
        for (frame, e, z, toward, out) in [
            (frame_a, ea, za, zb > za, out_a.clone()),
            (frame_b, eb, zb_own, za_in_b > zb_own, out_b),
        ] {
            if e < rim {
                let inside = (r.material.clone(), r.n.clone());
                let ((minus, n0), (plus, n1)) = if toward { (out, inside) } else { (inside, out) };
                new.push(Face {
                    object: o,
                    frame,
                    shape: Shape::Annulus { r0: e, r1: rim, z },
                    minus,
                    plus,
                    n: [n0, n1],
                    coat: String::new(),
                    stack: None,
                    refs: Vec::new(),
                    outline: None,
                });
            }
        }
        if zb != za {
            // 円柱は −z 側の約束を内側に読み替える: minus = 内（ガラス）、plus = 外（a の外の媒質）
            new.push(Face {
                object: o,
                frame: frame_a,
                shape: Shape::Cylinder {
                    r: rim,
                    z0: za.min(zb),
                    z1: za.max(zb),
                },
                minus: r.material.clone(),
                plus: out_a.0,
                n: [r.n.clone(), out_a.1],
                coat: String::new(),
                stack: None,
                refs: Vec::new(),
                outline: None,
            });
        }
        for f in new {
            self.faces.push(f);
            self.edge.push(None);
            let k = self.faces.len() - 1;
            self.objects[o].faces.push(k);
        }
    }

    /// 立体（プリズム）を閉じる、順次の系に無い面（同じ形は 1 度だけ）
    /// n は立体のガラスの屈折率（波長ごと）
    fn add_sides(&mut self, object: usize, o: &std::sync::Arc<crate::solid::Outline>, n: Vec<f64>) {
        use crate::solid::SideShape;
        if o.sides.is_empty() || o.glass.is_empty() {
            return;
        }
        let q = |v: f64| (v * 1e6).round() as i64;
        let mut key: Vec<i64> = vec![-1];
        for x in &o.sides {
            key.extend(x.o.iter().chain(x.r.iter().flatten()).map(|&v| q(v)));
        }
        if self.mech_keys.contains(&key) {
            return;
        }
        self.mech_keys.push(key);
        let glass = Material::Glass(o.glass.clone());
        for x in &o.sides {
            let shape = match x.shape {
                SideShape::Plane { extent } => Shape::Optical {
                    surface: Box::new(Surface {
                        semi: extent,
                        ..Default::default()
                    }),
                    extent,
                },
                SideShape::Cylinder { r, z0, z1 } => Shape::Cylinder { r, z0, z1 },
            };
            self.faces.push(Face {
                object,
                frame: Frame { o: x.o, r: x.r },
                shape,
                // 平面の +z・円柱の外向きが立体の外
                minus: glass.clone(),
                plus: Material::Air,
                n: [n.clone(), vec![1.0; n.len()]],
                coat: String::new(),
                stack: None,
                refs: Vec::new(),
                outline: Some(o.clone()),
            });
            self.edge.push(None);
            let k = self.faces.len() - 1;
            self.objects[object].faces.push(k);
        }
    }

    /// 機構部品の壁（同じ所・同じ形の部品は 1 つ）。nw は波長の数
    fn add_mech(&mut self, name: &str, frame: Frame, rings: &[[f64; 4]], square: bool, nw: usize) {
        let q = |v: f64| (v * 1e6).round() as i64;
        let mut key: Vec<i64> = frame.o.iter().map(|&v| q(v)).collect();
        // 軸まわりの回転も見る（角の部品）
        key.extend(frame.r.iter().flatten().map(|&v| q(v)));
        key.extend(rings.iter().flatten().map(|&v| q(v)));
        key.push(square as i64);
        if rings.is_empty() || self.mech_keys.contains(&key) {
            return;
        }
        self.mech_keys.push(key);
        let o = self.objects.len();
        self.objects.push(Object {
            name: name.to_string(),
            kind: ObjectKind::Mech,
            faces: Vec::new(),
            closed: true,
        });
        let add = |sc: &mut Scene, shape: Shape| {
            sc.faces.push(Face {
                object: o,
                frame,
                shape,
                minus: Material::Air,
                plus: Material::Air,
                n: [vec![1.0; nw], vec![1.0; nw]],
                coat: String::new(),
                stack: None,
                refs: Vec::new(),
                outline: None,
            });
            sc.edge.push(None);
            let k = sc.faces.len() - 1;
            sc.objects[o].faces.push(k);
        };
        for q in rings {
            let [z0, z1, ri, ro] = *q;
            if ri > 0.0 {
                add(self, Shape::Cylinder { r: ri, z0, z1 });
            }
            let outer = if square {
                Shape::Sides { half: ro, z0, z1 }
            } else {
                Shape::Cylinder { r: ro, z0, z1 }
            };
            add(self, outer);
            for z in [z0, z1] {
                let end = if square {
                    Shape::Plate {
                        r0: ri,
                        half: ro,
                        z,
                    }
                } else {
                    Shape::Annulus { r0: ri, r1: ro, z }
                };
                add(self, end);
            }
        }
    }
}
