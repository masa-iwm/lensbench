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
//! 入らず、その大きさの見積り（[`path_gdd`]）を別に出す。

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
                norm(sub(rec.p[0], pg))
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

/// 道が波長で変わる分（角度分散）の GDD の見積り [fs²]: λ₀(1 ± 10⁻³) で追跡し直した区間の長さの変化 ΔLⱼ から、
/// E(λ) = Σ ΔLⱼ nⱼ(λ) の 2 階差分。ずらした波長で光線が通らない（届かない・全反射など）か、区間の数が変わる
/// （別の面を通る）なら None（見積りが無いだけで、中心波長の量は求まる）
pub fn path_gdd(s: &System, w: usize, hxy: (f64, f64), pxy: (f64, f64)) -> Result<Option<f64>> {
    let lam = s.wavelengths[w];
    let r0 = s.ray_lengths(w, hxy, pxy)?;
    let h = lam * 1e-3;
    let owner = s.medium_owner();
    let first = r0.surfs.first().copied().unwrap_or(1);
    let last = r0.surfs.last().copied().unwrap_or(1);
    let mut e = 0.0;
    for sg in [-1.0, 1.0] {
        let lw = lam + sg * h;
        let (d, wi) = s.with_wavelength(lw)?;
        let Ok(r1) = d.ray_lengths(wi, hxy, pxy) else {
            return Ok(None);
        };
        if r1.surfs != r0.surfs {
            return Ok(None);
        }
        for ((a, b), &k) in r1.lens.iter().zip(&r0.lens).zip(&r0.surfs) {
            let n = s.owner_jet(s.owner_before(&owner, k), lw)?.v();
            e += (a - b) * n;
        }
        // 決まった 2 点の間の位相に直す: 波長で動いた始まりの点・着く点を、その波長の光線の向きに写した分を足し引きする
        // （始まりは入射の平面波の上、終わりは中心波長の着く点を通りその波長の光線に垂直な面まで）。着く点が横に
        // ずれても、像面の向きによらない
        let n0 = s.owner_jet(s.owner_before(&owner, first), lw)?.v();
        let nl = s.owner_jet(s.owner_before(&owner, last), lw)?.v();
        e += n0 * dot(r1.k0, sub(r1.start, r0.start));
        e -= nl * dot(r1.dir, sub(r1.end, r0.end));
    }
    let p2 = e / (h * h);
    Ok(Some(Disp::of(Jet3([0.0, 0.0, p2 / 2.0, 0.0]), lam).gdd))
}
