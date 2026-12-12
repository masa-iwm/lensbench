//! 光線に沿った位相の光路長・群路長・群遅延分散（GDD）・3 次分散（TOD）。
//!
//! 光路長 P(λ) = Σ Lⱼ nⱼ(λ) を、中心波長 λ₀ で追跡した光線の区間の長さ Lⱼ と、区間の媒質の真空に対する屈折率
//! nⱼ（系の相対屈折率 × 系の温度・気圧の空気の屈折率）で書き、波長の微分 P′・P″・P‴ は屈折率の式から正確に求める
//! （[`crate::jet::Jet3`]。差分を使わない。拡張の材料だけはモデルが式を持たないので差分）。
//!
//! - 群路長 P_g = P − λ P′（群遅延 τ = P_g / c）
//! - GDD = d²φ/dω² = λ³ / (2π c²) · P″
//! - TOD = d³φ/dω³ = −λ⁴ / (4π² c³) · (3 P″ + λ P‴)
//!
//! 区間の長さは λ₀ の道のまま（物質の分散）。道そのものが波長で変わる分（プリズム・回折格子の対の角度分散）は
//! 入らず、その分の GDD（[`path_gdd`]。交点の光路長のヘッセ行列から解析的に、できない面だけ差分）を別に出す。

use crate::error::{Error, Result};
use crate::jet::{Jet3, Re};
use crate::math::{dot, mv, norm, normalize, scale, sub, V3};
use crate::system::{System, TraceOpts};

/// 光速 [mm/fs]
pub const C_MM_PER_FS: f64 = 2.997_924_58e-4;

/// 光線の 1 つの区間（前の面から面 `surf` まで）
#[derive(Debug, Clone)]
pub struct Segment {
    /// 区間の終わりの面
    pub surf: usize,
    /// 区間の媒質を決める面（その面の後の媒質）
    pub medium_surf: usize,
    /// 幾何の長さ [mm]
    pub length: f64,
    /// 真空に対する屈折率の λ₀ での展開（λ は µm）
    pub n: Jet3,
}

/// 群路長・分散の量
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Disp {
    /// 位相の光路長 P [mm]（真空の長さ）
    pub phase_path: f64,
    /// 群路長 P − λ P′ [mm]
    pub group_path: f64,
    /// 群遅延 [fs]
    pub group_delay: f64,
    /// 群遅延分散 [fs²]
    pub gdd: f64,
    /// 3 次分散 [fs³]
    pub tod: f64,
}

impl Disp {
    /// 光路長の展開 p（P(λ₀ + h)、λ は µm、P は mm）から
    pub fn of(p: Jet3, lam: f64) -> Disp {
        let [d1, d2, d3] = p.d();
        let group_path = p.0[0] - lam * d1;
        // SI に直す: λ [m]、P″ [mm/µm² = 1e9 /m]、P‴ [mm/µm³ = 1e15 /m²]、c [m/s]
        let c = 299_792_458.0;
        let l = lam * 1e-6;
        let (p2, p3) = (d2 * 1e9, d3 * 1e15);
        let pi = std::f64::consts::PI;
        let gdd = l.powi(3) / (2.0 * pi * c * c) * p2 * 1e30;
        let tod = -l.powi(4) / (4.0 * pi * pi * c * c * c) * (3.0 * p2 + l * p3) * 1e45;
        Disp {
            phase_path: p.0[0],
            group_path,
            group_delay: group_path / C_MM_PER_FS,
            gdd,
            tod,
        }
    }

    /// 区間の和
    pub fn of_segments(segs: &[Segment], lam: f64) -> Disp {
        Disp::of(path_jet(segs), lam)
    }

    /// self − o
    pub fn minus(&self, o: &Disp) -> Disp {
        Disp {
            phase_path: self.phase_path - o.phase_path,
            group_path: self.group_path - o.group_path,
            group_delay: self.group_delay - o.group_delay,
            gdd: self.gdd - o.gdd,
            tod: self.tod - o.tod,
        }
    }
}

/// 区間の光路長 Σ L n の展開
pub fn path_jet(segs: &[Segment]) -> Jet3 {
    segs.iter()
        .fold(Jet3::k(0.0), |a, s| a + Jet3::k(s.length) * s.n)
}

/// 1 本の光線の区間（[`System::ray_segments`] の元）と、始まり・終わりの点と向き（大域）
struct RayPath {
    lens: Vec<f64>,
    surfs: Vec<usize>,
    /// 始まりの点（無限遠の物体は面 1 の z = 0 の面の上、有限の物体は物点）と入射の向き
    start: V3,
    k0: V3,
    /// 像面に着く点と、着く光線の向き
    end: V3,
    dir: V3,
}

impl System {
    /// 面 k の直前の媒質を決める面（[`System::index_before`] と同じ規則）
    pub fn medium_owner_before(&self, k: usize) -> usize {
        self.owner_before(&self.medium_owner(), k)
    }

    /// [`System::medium_owner_before`] の、[`System::medium_owner`] を作り終えた形（区間ごとに作り直さない）
    fn owner_before(&self, owner: &[usize], k: usize) -> usize {
        let i = (0..k.max(1))
            .rev()
            .find(|&i| i == 0 || (!self.surfaces[i].ignore && !self.surfaces[i].is_coord_break()))
            .unwrap_or(0);
        owner[i]
    }

    /// 面 j の後の媒質の、真空に対する屈折率の波長 lam [µm] での展開（dn・disp・nd と vd のずれ込み。系の相対屈折率に
    /// 系の温度・気圧の空気の屈折率をかける）。GRIN と複屈折材の媒質は誤り
    pub fn medium_jet(&self, j: usize, lam: f64) -> Result<Jet3> {
        self.owner_jet(self.medium_owner()[j], lam)
    }

    /// 媒質を決める面 m（[`System::medium_owner`] の値）の [`System::medium_jet`]
    fn owner_jet(&self, m: usize, lam: f64) -> Result<Jet3> {
        let d = &self.surfaces[m];
        if d.grin().is_some() {
            return Err(Error::Invalid(format!(
                "{}: GRIN media are not supported (the ray path in them is curved)",
                self.surf_label(m)
            )));
        }
        if d.bire.is_some() {
            return Err(Error::Invalid(format!(
                "{}: birefringent media are not supported",
                self.surf_label(m)
            )));
        }
        let l = Jet3::var(lam);
        let b = crate::media::medium_index_g(self, m, l)?
            .ok_or_else(|| Error::Invalid(format!("{} has no medium", self.surf_label(m))))?;
        let n = if d.dn != 0.0 || d.disp != 0.0 {
            let bp = self.base_index(m, self.primary);
            b + Jet3::k(d.dn) + Jet3::k(d.disp) * (b - Jet3::k(bp))
        } else {
            b
        };
        Ok(n * crate::glass::air(l, self.temperature, self.pressure))
    }

    /// 媒質が拡張の材料（屈折率の式を持たず、微分は差分）か
    pub fn medium_is_user_material(&self, j: usize) -> bool {
        let m = self.medium_owner()[j];
        match &self.surfaces[m].mat {
            crate::surface::Material::Glass(g) => self
                .glasses
                .get(g.as_str())
                .is_some_and(|g| g.formula == crate::usermaterial::USER_FORMULA),
            _ => false,
        }
    }

    /// 1 本の光線（正規化視野 (hx, hy)・正規化瞳 (px, py)・波長 w）の区間（無限遠の物体は面 1 の z = 0 の面から、
    /// 有限の物体は物点から、像面まで）。光線が届かなければ誤り
    pub fn ray_segments(&self, w: usize, hxy: (f64, f64), pxy: (f64, f64)) -> Result<Vec<Segment>> {
        let lam = self.wavelengths[w];
        let RayPath { lens, surfs, .. } = self.ray_lengths(w, hxy, pxy)?;
        let owner = self.medium_owner();
        // 媒質ごとに 1 回だけ式を評価する（面数の多い系で区間ごとに数え直さない）
        let mut jets: Vec<Option<Jet3>> = vec![None; self.surfaces.len()];
        lens.iter()
            .zip(&surfs)
            .map(|(&length, &k)| {
                let m = self.owner_before(&owner, k);
                let n = match jets[m] {
                    Some(n) => n,
                    None => *jets[m].insert(self.owner_jet(m, lam)?),
                };
                Ok(Segment {
                    surf: k,
                    medium_surf: m,
                    length,
                    n,
                })
            })
            .collect()
    }

    /// 光線の区間の長さと区間の終わりの面
    fn ray_lengths(&self, w: usize, (hx, hy): (f64, f64), (px, py): (f64, f64)) -> Result<RayPath> {
        let spec = self.object_spec(hx, hy)?;
        let vig = self.vig_factors(hx, hy)?;
        let t = self.trace_spec(
            spec,
            &[px],
            &[py],
            w,
            TraceOpts::new().vig(vig).hxy((hx, hy)).record(),
        );
        if !t.ok(0) {
            return Err(Error::Invalid(format!(
                "the ray (hx {hx}, hy {hy}, px {px}, py {py}) does not reach the image"
            )));
        }
        let fr = self.frames();
        let inf = self.infinite();
        let mut pg = t.p0[0];
        let mut first = true;
        let (mut lens, mut surfs) = (Vec::new(), Vec::new());
        let k0 = normalize(t.k0[0]);
        let mut start = t.p0[0];
        let (mut end, mut dir) = (t.p0[0], k0);
        for rec in &t.rec {
            let k = rec.surf;
            if self.surfaces[k].is_coord_break() || fr.surf[k].is_none() {
                continue;
            }
            let len = if first && inf {
                // 面 1 の局所座標の z = 0 の面から（OpticStudio の生の光路長と同じ始まり）
                let f = fr.surf[k].as_ref().expect("checked above");
                let kin = crate::math::mtv(&f.r, crate::math::normalize(t.k0[0]));
                let len = rec.xyz[0][2] / kin[2];
                start = sub(rec.p[0], scale(k0, len));
                len
            } else {
                // 符号つき: 面の交点が光線の向きに対して前の交点より後ろにある（DISZ 0 のダミー面の後の傾けた面など）と、
                // 光線は戻って進む虚の区間で、位相は負に数える（追跡の光路長と同じ）
                let d = sub(rec.p[0], pg);
                norm(d).copysign(dot(d, dir))
            };
            first = false;
            pg = rec.p[0];
            lens.push(len);
            surfs.push(k);
            end = rec.p[0];
            // 面の後の向き（局所座標の物理的な向き）を大域へ。像面では着く光線の向き
            let f = fr.surf[k].as_ref().expect("checked above");
            dir = mv(&f.r, rec.lmn[0]);
        }
        Ok(RayPath {
            lens,
            surfs,
            start,
            k0,
            end,
            dir,
        })
    }
}

/// 2 × 2 の対称・一般の行列
type M2 = [[f64; 2]; 2];

fn m2_inv(a: &M2) -> Option<M2> {
    let det = a[0][0] * a[1][1] - a[0][1] * a[1][0];
    if !det.is_finite() || det.abs() < 1e-300 {
        return None;
    }
    Some([
        [a[1][1] / det, -a[0][1] / det],
        [-a[1][0] / det, a[0][0] / det],
    ])
}

fn m2_mul(a: &M2, b: &M2) -> M2 {
    let mut r = [[0.0; 2]; 2];
    for i in 0..2 {
        for j in 0..2 {
            r[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j];
        }
    }
    r
}

fn m2_tmul(a: &M2, b: &M2) -> M2 {
    // aᵀ b
    let mut r = [[0.0; 2]; 2];
    for i in 0..2 {
        for j in 0..2 {
            r[i][j] = a[0][i] * b[0][j] + a[1][i] * b[1][j];
        }
    }
    r
}

fn m2_v(a: &M2, v: [f64; 2]) -> [f64; 2] {
    [
        a[0][0] * v[0] + a[0][1] * v[1],
        a[1][0] * v[0] + a[1][1] * v[1],
    ]
}

fn m2_tv(a: &M2, v: [f64; 2]) -> [f64; 2] {
    [
        a[0][0] * v[0] + a[1][0] * v[1],
        a[0][1] * v[0] + a[1][1] * v[1],
    ]
}

/// 交点 1 つ: 大域の位置 p、面に沿う 2 つの向き t[a] = ∂p/∂a（a は面の局所の x・y）、2 階 pab[(xx, xy, yy)]
struct Node {
    p: V3,
    /// 面の後の光線の向き（大域）。次の交点が後ろにあれば、その区間は戻って進む虚の区間（光路長は負）
    k: V3,
    t: [V3; 2],
    pab: [V3; 3],
}

impl Node {
    fn pab(&self, a: usize, b: usize) -> V3 {
        self.pab[a + b]
    }
}

/// 道が波長で変わる分（角度分散）の GDD [fs²] を、交点の光路長のヘッセ行列から解析的に求める。
///
/// 光路長を交点（面の局所の x・y）の関数 F(x, λ) = n₀ k₀·P₁（無限遠の物体。有限は n₀ |P₁ − 物点|）+ Σ nⱼ |Pⱼ₊₁ − Pⱼ|
/// （終わりは中心波長の像面に着く点に固定）と書くと、実際の道は ∂F/∂x = 0 で、
/// E″ = ∂²F/∂λ² − gᵀ H⁻¹ g（H = ∂²F/∂x²、g = ∂²F/∂x∂λ）。第 1 項は物質の分散で、道の分は −gᵀ H⁻¹ g。
/// H は隣の交点どうしだけがつながる 2 × 2 のブロックの三重対角なので、ブロックの LDLᵀ で 1 回掃くだけで足りる。
/// 面の矢高の 2 階は二次曲面・偶数次非球面は式、ほかの形は勾配の差分（[`crate::landing`] と同じ）。
/// 位相を持つ面・理想レンズ・利用者定義の面・複屈折材を通る光線は None（呼ぶ側が差分の見積りにする）
pub fn path_gdd_exact(
    s: &System,
    w: usize,
    hxy: (f64, f64),
    pxy: (f64, f64),
) -> Result<Option<f64>> {
    use crate::action::Action;
    let lam = s.wavelengths[w];
    let (hx, hy) = hxy;
    let spec = s.object_spec(hx, hy)?;
    let vig = s.vig_factors(hx, hy)?;
    let t = s.trace_spec(
        spec,
        &[pxy.0],
        &[pxy.1],
        w,
        TraceOpts::new().vig(vig).hxy(hxy).record(),
    );
    if !t.ok(0) {
        return Err(Error::Invalid(format!(
            "the ray (hx {hx}, hy {hy}, px {}, py {}) does not reach the image",
            pxy.0, pxy.1
        )));
    }
    let fr = s.frames();
    let owner = s.medium_owner();
    let k0 = normalize(t.k0[0]);
    // 交点（像面の着く点は固定の終わり）と、そこまでの区間の媒質の (n, n′)
    let mut nodes: Vec<Node> = Vec::new();
    let mut media: Vec<(f64, f64)> = Vec::new();
    let mut end = None;
    // 屈折・素通りの面か（前後の媒質が同じなら光線は曲がらず、交点を変数から外せる）
    let mut through: Vec<bool> = Vec::new();
    let img = s.image();
    for rec in &t.rec {
        let k = rec.surf;
        let d = &s.surfaces[k];
        if d.is_coord_break() || fr.surf[k].is_none() {
            continue;
        }
        let (pass, bends) = match d.action() {
            Action::Refract => (false, true),
            Action::Reflect { .. } => (false, false),
            Action::Jones(_) => (true, true),
            _ => return Ok(None),
        };
        let n = s.owner_jet(s.owner_before(&owner, k), lam)?;
        media.push((n.0[0], n.d()[0]));
        if k == img {
            end = Some(rec.p[0]);
            break;
        }
        let f = fr.surf[k].as_ref().expect("checked above");
        let (g, h) = crate::landing::surf_gh(d, pass, rec.xyz[0]);
        let (zx, zy) = (-g[0], -g[1]);
        through.push(bends);
        nodes.push(Node {
            p: rec.p[0],
            k: mv(&f.r, rec.lmn[0]),
            t: [mv(&f.r, [1.0, 0.0, zx]), mv(&f.r, [0.0, 1.0, zy])],
            pab: [
                mv(&f.r, [0.0, 0.0, h[0]]),
                mv(&f.r, [0.0, 0.0, h[1]]),
                mv(&f.r, [0.0, 0.0, h[2]]),
            ],
        });
    }
    let Some(end) = end else {
        return Ok(None);
    };
    if media.len() != nodes.len() + 1 {
        return Ok(None);
    }
    // 前後の媒質（n と dn/dλ）が同じ屈折・素通りの面（ダミー面・空気中の Jones の面）は、光線がまっすぐ通るので
    // 交点を外しても F の停留値と微分は変わらない（両隣を結ぶ直線が面を通る）。外さないと、長さ 0 の区間
    // （DISZ 0 のダミー面）で式が立たず、短い区間でヘッセ行列が悪条件になる
    let mut i = 0;
    while i < nodes.len() {
        if through[i] && media[i] == media[i + 1] {
            nodes.remove(i);
            through.remove(i);
            media.remove(i + 1);
        } else {
            i += 1;
        }
    }
    let m = nodes.len();
    if m == 0 {
        // 曲げる面が無い: 道は波長で変わらない
        return Ok(Some(0.0));
    }
    // ブロック: 対角 dg[i]、右隣との cr[i]（i と i+1）、勾配 g[i]
    let mut dg = vec![[[0.0; 2]; 2]; m];
    let mut cr = vec![[[0.0; 2]; 2]; m];
    let mut gv = vec![[0.0; 2]; m];
    // 区間の長さ L = |q − p| の、端の点の動きに対する 1 階（±u）と 2 階（(I − u uᵀ) / L）
    let seg = |p: V3, q: V3| -> (V3, f64) {
        let dd = sub(q, p);
        let l = norm(dd);
        (scale(dd, 1.0 / l), l)
    };
    let quad = |ta: V3, u: V3, l: f64, tb: V3| (dot(ta, tb) - dot(ta, u) * dot(u, tb)) / l;
    // 始まりの区間
    let (n0, dn0) = media[0];
    if s.infinite() {
        for a in 0..2 {
            gv[0][a] += dn0 * dot(k0, nodes[0].t[a]);
            for b in 0..2 {
                dg[0][a][b] += n0 * dot(k0, nodes[0].pab(a, b));
            }
        }
    } else {
        let (u, l) = seg(t.p0[0], nodes[0].p);
        // 区間の長さは符号つき（[`System::ray_segments`] と同じ）
        let sg = 1f64.copysign(dot(u, k0));
        let (n0, dn0) = (n0 * sg, dn0 * sg);
        for a in 0..2 {
            gv[0][a] += dn0 * dot(u, nodes[0].t[a]);
            for b in 0..2 {
                dg[0][a][b] +=
                    n0 * (quad(nodes[0].t[a], u, l, nodes[0].t[b]) + dot(u, nodes[0].pab(a, b)));
            }
        }
    }
    // 交点の間の区間
    for i in 0..m {
        let (n, dn) = media[i + 1];
        let q = if i + 1 < m { nodes[i + 1].p } else { end };
        let (u, l) = seg(nodes[i].p, q);
        if !(l > 0.0) {
            return Ok(None);
        }
        let sg = 1f64.copysign(dot(u, nodes[i].k));
        let (n, dn) = (n * sg, dn * sg);
        for a in 0..2 {
            gv[i][a] -= dn * dot(u, nodes[i].t[a]);
            for b in 0..2 {
                dg[i][a][b] +=
                    n * (quad(nodes[i].t[a], u, l, nodes[i].t[b]) - dot(u, nodes[i].pab(a, b)));
            }
        }
        if i + 1 < m {
            let nx = &nodes[i + 1];
            for a in 0..2 {
                gv[i + 1][a] += dn * dot(u, nx.t[a]);
                for b in 0..2 {
                    dg[i + 1][a][b] += n * (quad(nx.t[a], u, l, nx.t[b]) + dot(u, nx.pab(a, b)));
                    cr[i][a][b] -= n * quad(nodes[i].t[a], u, l, nx.t[b]);
                }
            }
        }
    }
    // ブロックの LDLᵀ: gᵀ H⁻¹ g = Σ g′ᵢᵀ D′ᵢ⁻¹ g′ᵢ
    let mut q = 0.0;
    let mut d = dg[0];
    let mut gg = gv[0];
    for i in 0..m {
        let Some(di) = m2_inv(&d) else {
            return Ok(None);
        };
        let y = m2_v(&di, gg);
        q += gg[0] * y[0] + gg[1] * y[1];
        if i + 1 < m {
            // D′ᵢ₊₁ = Dᵢ₊₁ − Cᵢᵀ D′ᵢ⁻¹ Cᵢ、g′ᵢ₊₁ = gᵢ₊₁ − Cᵢᵀ D′ᵢ⁻¹ g′ᵢ
            let c = &cr[i];
            let dic = m2_mul(&di, c);
            let ctdic = m2_tmul(c, &dic);
            let mut nd = dg[i + 1];
            for a in 0..2 {
                for b in 0..2 {
                    nd[a][b] -= ctdic[a][b];
                }
            }
            let cy = m2_tv(c, y);
            gg = [gv[i + 1][0] - cy[0], gv[i + 1][1] - cy[1]];
            d = nd;
        }
    }
    let p2 = -q;
    if !p2.is_finite() {
        return Ok(None);
    }
    Ok(Some(Disp::of(Jet3([0.0, 0.0, p2 / 2.0, 0.0]), lam).gdd))
}

/// 着く点が光束の焦点の近く（回折の焦点深度の中）にあること（[`near_focus`]）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NearFocus {
    /// 着く点から、波面の曲がりのいちばん強い向きの焦点までの距離 [mm]（幾何光学の 1/κ）
    pub distance_mm: f64,
    /// 焦点深度の目安 λ₀ / (n (sin²θ + (λ₀ / (n a))²)) [mm]（θ は光束の開きの半角、a は光束の幅の目安＝像面より前の面での
    /// いちばん大きい半径）
    pub depth_mm: f64,
    /// 着く点の横の色ずれ |dx/dλ| [mm/µm]（瞳の座標を固めて波長を変えたときの、光線に垂直な向きの動き）。波長をずらした光線が通らなければ ∞
    pub lateral_color: f64,
    /// 道の変化の分の GDD の大きさの上限 [fs²]: 値は −n (dx/dλ)² × 波面の曲率で（n は像側の屈折率。
    /// 発散する項はアイコナールのヘッセ行列 = n × 曲率から来る）、回折で頭打ちになった曲率は
    /// 1/(2 z_R) = π/(2 × 焦点深度) を超えない。色ずれが無ければ 0、測れなければ ∞
    pub bound_fs2: f64,
}

/// 着く点が光束の焦点の近くにあるか。着く点を固定した幾何光学の位相（[`path_gdd`]）は、波面の曲率 κ に比例する項を
/// 持ち、焦点（κ → ∞）で発散する。実際の波面の曲率は回折で頭打ちになる（焦点深度の中では幾何光学の 1/κ が成り立たない）
/// ので、幾何光学の曲率の最大 κ が 1 / 焦点深度を超えれば Some。曲率は瞳の座標をずらした光線の着く点と向きの差から
/// （向きの変化 = κ × 着く点の横の変化）、光束の開きと幅は同じ視野の瞳の縁の 4 本と瞳の中心の光線から。
/// 平行の光束は半径の回折の開き λ₀/(n a) で焦点深度が決まり、曲率は 0 なので、近くにならない。光線が届かなければ None
pub fn near_focus(
    s: &System,
    w: usize,
    hxy: (f64, f64),
    pxy: (f64, f64),
) -> Result<Option<NearFocus>> {
    let lam_mm = s.wavelengths[w] * 1e-3;
    let (hx, hy) = hxy;
    let spec = s.object_spec(hx, hy)?;
    let vig = s.vig_factors(hx, hy)?;
    let d = 1e-3;
    let (px, py) = pxy;
    let xs = [px, px + d, px - d, px, px, 0.0, 1.0, -1.0, 0.0, 0.0];
    let ys = [py, py, py, py + d, py - d, 0.0, 0.0, 0.0, 1.0, -1.0];
    let t = s.trace_spec(
        spec,
        &xs,
        &ys,
        w,
        TraceOpts::new().vig(vig).hxy(hxy).record(),
    );
    if (0..6).any(|i| !t.rays[i].status.is_ok()) {
        return Ok(None);
    }
    let k0 = normalize(t.rays[0].k);
    // 光線 k0 に垂直な 2 つの向き
    let a = if k0[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let b1 = normalize(sub(a, scale(k0, dot(a, k0))));
    let b2 = [
        k0[1] * b1[2] - k0[2] * b1[1],
        k0[2] * b1[0] - k0[0] * b1[2],
        k0[0] * b1[1] - k0[1] * b1[0],
    ];
    // 瞳の x・y の中心差分: 着く点の横の変化（k0 に垂直な面へ k0 に沿って写す）と向きの変化
    let diff = |i: usize, j: usize| {
        let (ri, rj) = (&t.rays[i], &t.rays[j]);
        let (ki, kj) = (normalize(ri.k), normalize(rj.k));
        let de = sub(ri.p, rj.p);
        let de = sub(de, scale(k0, dot(de, k0)));
        let dk = sub(ki, kj);
        ([dot(b1, de), dot(b2, de)], [dot(b1, dk), dot(b2, dk)])
    };
    let (ex, kx) = diff(1, 2);
    let (ey, ky) = diff(3, 4);
    // K = Jk Je⁻¹（列が瞳の x・y）。最大の特異値を曲率の最大に
    let det = ex[0] * ey[1] - ey[0] * ex[1];
    let kappa = if det == 0.0 {
        f64::INFINITY
    } else {
        // Je⁻¹ = adj / det
        let inv = [[ey[1] / det, -ey[0] / det], [-ex[1] / det, ex[0] / det]];
        let k = [
            [
                kx[0] * inv[0][0] + ky[0] * inv[1][0],
                kx[0] * inv[0][1] + ky[0] * inv[1][1],
            ],
            [
                kx[1] * inv[0][0] + ky[1] * inv[1][0],
                kx[1] * inv[0][1] + ky[1] * inv[1][1],
            ],
        ];
        let f2 = k[0][0].powi(2) + k[0][1].powi(2) + k[1][0].powi(2) + k[1][1].powi(2);
        let dk = (k[0][0] * k[1][1] - k[0][1] * k[1][0]).abs();
        ((f2 + ((f2 * f2 - 4.0 * dk * dk).max(0.0)).sqrt()) / 2.0).sqrt()
    };
    // 光束の開き（瞳の中心の光線との角の正弦の 2 乗の平均）と着く所の半径（瞳の縁の光線の横の離れの平均）
    let kc = normalize(t.rays[5].k);
    let edges: Vec<usize> = (6..10).filter(|&i| t.rays[i].status.is_ok()).collect();
    if edges.is_empty() {
        return Ok(None);
    }
    let m = edges.len() as f64;
    let sin2 = edges
        .iter()
        .map(|&i| {
            let c = dot(normalize(t.rays[i].k), kc).clamp(-1.0, 1.0);
            1.0 - c * c
        })
        .sum::<f64>()
        / m;
    // 光束の幅の目安: 像面より前の面のうち、縁の光線と中心の光線の離れの平均がいちばん大きい所（集光する光束は
    // レンズの所の半径、平行の光束はその幅）。着く所の半径は焦点の近くで 0 になり、回折の開きを過大にするので使わない
    let img = s.image();
    let rad = t
        .rec
        .iter()
        .filter(|r| r.surf < img)
        .map(|r| {
            edges
                .iter()
                .map(|&i| norm(sub(r.p[i], r.p[5])))
                .sum::<f64>()
                / m
        })
        .filter(|x| x.is_finite())
        .fold(0.0, f64::max);
    let n = s.image_index(w).abs();
    let diffr = if rad > 0.0 {
        (lam_mm / (n * rad)).powi(2)
    } else {
        0.0
    };
    let depth = lam_mm / (n * (sin2 + diffr));
    let distance = 1.0 / kappa;
    if !(distance < depth) {
        return Ok(None);
    }
    // 着く点の横の色ずれ（λ₀(1 ± 10⁻³) で同じ瞳の座標の光線）。届かなければ上限は決まらない（無限大）
    let lam = s.wavelengths[w];
    let h = lam * 1e-3;
    let mut ends = Vec::new();
    for sg in [-1.0, 1.0] {
        let (d, wi) = s.with_wavelength(lam + sg * h)?;
        match d.ray_lengths(wi, hxy, pxy) {
            Ok(r) => ends.push(r.end),
            Err(_) => break,
        }
    }
    let (lateral, bound) = if let [a, b] = ends[..] {
        let de = sub(b, a);
        let lat = norm(sub(de, scale(k0, dot(de, k0)))) / (2.0 * h);
        let p2 = n * lat * lat * std::f64::consts::PI / (2.0 * depth);
        (
            lat,
            Disp::of(Jet3([0.0, 0.0, p2 / 2.0, 0.0]), lam).gdd.abs(),
        )
    } else {
        (f64::INFINITY, f64::INFINITY)
    };
    Ok(Some(NearFocus {
        distance_mm: distance,
        depth_mm: depth,
        lateral_color: lateral,
        bound_fs2: bound,
    }))
}

/// 横の色ずれがこれ以下 [mm/µm] なら、焦点の近くでも道の変化の分は 0（軸対称の系の軸上など。差分の丸めの分より大きく、
/// 上限が 1e-10 fs² の程度より小さい）
const NO_LATERAL_COLOR: f64 = 1e-9;

/// 道が波長で変わる分（角度分散）の GDD [fs²]。ふつうは交点のヘッセ行列から解析的に求め（[`path_gdd_exact`]）、
/// それができない面（位相を持つ面など）を通る光線だけ差分で見積る（[`path_gdd_fd`]）。どちらも無ければ None
/// （中心波長の量は求まる）。着く点が光束の焦点の近く（[`near_focus`]）なら、幾何光学では決まらないので None（着く点に
/// 横の色ずれが無ければ、道の変化の分は 0）
pub fn path_gdd(s: &System, w: usize, hxy: (f64, f64), pxy: (f64, f64)) -> Result<Option<f64>> {
    if let Some(f) = near_focus(s, w, hxy, pxy)? {
        return Ok((f.lateral_color <= NO_LATERAL_COLOR).then_some(0.0));
    }
    match path_gdd_exact(s, w, hxy, pxy)? {
        Some(g) => Ok(Some(g)),
        None => path_gdd_fd(s, w, hxy, pxy),
    }
}

/// 道が波長で変わる分の GDD の差分の見積り [fs²]: λ₀(1 ± 10⁻³)・λ₀(1 ± 2 × 10⁻³) で、中心波長の光線と同じ点に着く光線（瞳の座標を
/// ニュートン法で合わせる）を追跡し、区間の長さの変化 ΔLⱼ から E(λ) = Σ ΔLⱼ nⱼ(λ) の 5 点の 2 階差分。位相は決まった 2 点の
/// 間で測る（始まりは入射の平面波の上か物点、終わりは中心波長の光線の着く点）。合わせきれない残りは着く光線の向きに
/// 写して 1 次で直す。ずらした波長で光線が通らない（届かない・全反射など）か、区間の数が変わる（別の面を通る）なら None
pub fn path_gdd_fd(s: &System, w: usize, hxy: (f64, f64), pxy: (f64, f64)) -> Result<Option<f64>> {
    let lam = s.wavelengths[w];
    let r0 = s.ray_lengths(w, hxy, pxy)?;
    let h = lam * 1e-3;
    let owner = s.medium_owner();
    let first = r0.surfs.first().copied().unwrap_or(1);
    let last = r0.surfs.last().copied().unwrap_or(1);
    let dp = 1e-6;
    let tol = 1e-12 * (1.0 + norm(r0.end));
    // e[k] = E(λ₀ + (k+1)h) + E(λ₀ − (k+1)h)（E(λ₀) = 0）
    let mut e = [0.0; 2];
    for (side, sg) in [(0, -1.0), (0, 1.0), (1, -2.0), (1, 2.0)] {
        let lw = lam + sg * h;
        let (d, wi) = s.with_wavelength(lw)?;
        let Ok(mut r1) = d.ray_lengths(wi, hxy, pxy) else {
            return Ok(None);
        };
        // 中心波長の着く点に合わせる（ニュートン法、最小二乗の 2 × 2）。着く点の瞳の座標についての微分は、その波長で
        // 毎回取り直す（焦点の近くでは着く点が瞳でほとんど動かず、中心波長の微分を使い回すと合わせきれない）
        let mut p = pxy;
        for _ in 0..12 {
            let res = sub(r1.end, r0.end);
            if norm(res) <= tol {
                break;
            }
            let jac = |q: (f64, f64)| -> Option<V3> {
                d.ray_lengths(wi, hxy, q)
                    .ok()
                    .map(|r| scale(sub(r.end, r1.end), 1.0 / dp))
            };
            let Some((jx, jy)) = jac((p.0 + dp, p.1)).zip(jac((p.0, p.1 + dp))) else {
                break;
            };
            let (aa, ab, bb) = (dot(jx, jx), dot(jx, jy), dot(jy, jy));
            let det = aa * bb - ab * ab;
            if !(det.abs() > 1e-30 * aa.max(bb).powi(2)) {
                break;
            }
            let (u, v) = (dot(jx, res), dot(jy, res));
            let q = (p.0 - (bb * u - ab * v) / det, p.1 - (aa * v - ab * u) / det);
            match d.ray_lengths(wi, hxy, q) {
                Ok(r) if r.surfs == r0.surfs && norm(sub(r.end, r0.end)) < norm(res) => {
                    p = q;
                    r1 = r;
                }
                _ => break,
            }
        }
        if r1.surfs != r0.surfs {
            return Ok(None);
        }
        for ((a, b), &k) in r1.lens.iter().zip(&r0.lens).zip(&r0.surfs) {
            let n = s.owner_jet(s.owner_before(&owner, k), lw)?.v();
            e[side] += (a - b) * n;
        }
        // 始まりの点（平面波の上で動いた分。物点なら動かない）と、着く点の残りのずれを、その波長の光線の向きに写す
        let n0 = s.owner_jet(s.owner_before(&owner, first), lw)?.v();
        let nl = s.owner_jet(s.owner_before(&owner, last), lw)?.v();
        e[side] += n0 * dot(r1.k0, sub(r1.start, r0.start));
        e[side] -= nl * dot(r1.dir, sub(r1.end, r0.end));
    }
    // 5 点の 2 階差分（刻みの誤差 O(h⁴)）。3 点（O(h²)）では、GDD が波長で速く変わる焦点の近くで相対 6e-3 外れた
    let p2 = (16.0 * e[0] - e[1]) / (12.0 * h * h);
    Ok(Some(Disp::of(Jet3([0.0, 0.0, p2 / 2.0, 0.0]), lam).gdd))
}
