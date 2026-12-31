//! システムデータ（OpticStudio のオペランド名）。

use crate::math::*;
use crate::system::{FieldSel, FieldType, Section, System, ENPP_MAX};

/// 実光線の作動 F 値（OpticStudio の WFNO）。軸上の光線が追えなければ NaN
pub(crate) fn working_fnum(s: &System) -> f64 {
    let Ok(r) = s.try_trace(
        FieldSel::Norm(0.0, 0.0),
        &[0.0, 1.0, -1.0, 0.0, 0.0],
        &[0.0, 0.0, 0.0, 1.0, -1.0],
        Some(s.primary),
        None,
        false,
    ) else {
        return f64::NAN;
    };
    let k0 = r.rays[0].lmn;
    let m: f64 = r.rays[1..]
        .iter()
        .map(|x| {
            // sin² は外積から出す（内積の 1 − cos² は、ほぼ平行な光で桁落ちする）
            let v = cross(x.lmn, k0);
            dot(v, v)
        })
        .sum::<f64>()
        / 4.0;
    1.0 / (2.0 * s.image_index(s.primary) * m.sqrt())
}

/// 主波長のエアリー半径 1.22 λ F/# [mm]（作動 F 値。アフォーカルと、光が集まらない系は NaN）
pub fn airy_radius(s: &System) -> f64 {
    let r = 1.22 * s.wave(s.primary).mm() * working_fnum(s);
    if s.afocal || !r.is_finite() {
        return f64::NAN;
    }
    r
}

#[derive(Debug, Clone)]
pub struct SystemData {
    pub effl: f64,
    pub epdi: f64,
    pub enpp: f64,
    pub expd: f64,
    pub expp: f64,
    pub wfno: f64,
    pub pwfn: f64,
    pub isfn: f64,
    pub pimh: f64,
    pub pmag: f64,
    pub totr: f64,
    /// 物体面から像面までの、軸に沿った光路の長さ（光が進んだ間隔の和で、折り返しのある系でも正。物体が無限遠なら None）
    pub object_to_image: Option<f64>,
    pub obsn: f64,
    /// 像空間の NA: n′·sin θ′（θ′ は近軸マージナル光線の像空間での実際の角度、tan θ′ = u′、主波長、定めた共役で）。
    /// OpticStudio のヘルプの定義どおり。OpticStudio 2026 R1.01 の表示は sin(atan(n′u′)) で、像空間が空気でないと
    /// これと違う（像面が N-BK7 中の系で 0.0516110、この値は 0.0516499）
    pub isna: f64,
}

pub fn system_data(s: &System) -> SystemData {
    let p = s.paraxial();
    let hmax = s.fields.iter().map(|f| f.x.hypot(f.y)).fold(0.0, f64::max);
    let pimh = match s.field_type {
        // f tan θ のほかの射影では、視野ごとの主光線の画角から
        FieldType::Angle | FieldType::ObjH if !s.projection.is_tan() => s
            .fields
            .iter()
            .map(|f| {
                let spec = s.object_spec_abs(f.x, f.y).ok()?;
                let [x, y] = s.projected_height(spec)?;
                Some(x.hypot(y))
            })
            .try_fold(0.0, |m: f64, h| h.map(|h| m.max(h)))
            .unwrap_or(f64::NAN),
        // 90° 以上の視野に近軸の像高は無い
        FieldType::Angle if hmax >= 90.0 => f64::NAN,
        FieldType::Angle => {
            let t = crate::quantity::Angle::from_deg(hmax).tan();
            if s.infinite() {
                // 物体空間の焦点距離 n·efl（efl は空気換算の 1/パワー）
                s.n(0)[s.primary].abs() * p.efl.abs() * t
            } else {
                (p.pmag * (s.surfaces[0].t + p.enpp) * t).abs()
            }
        }
        FieldType::ObjH => p.pmag.abs() * hmax,
        FieldType::Solve(crate::system::FieldCond::Position { surf }) if surf == s.image() => hmax,
        // 視野の値が像高でない条件
        FieldType::Solve(_) => f64::NAN,
        _ => hmax,
    };
    let mut z = vec![0.0];
    for d in &s.surfaces[1..s.image()] {
        if !d.ignore {
            z.push(z.last().expect("starts with one entry") + d.t);
        }
    }
    let totr =
        z.iter().cloned().fold(f64::MIN, f64::max) - z.iter().cloned().fold(f64::MAX, f64::min);
    // ミラーの後の負の間隔も、光が進む分は足す
    let object_to_image = (!s.infinite()).then(|| {
        (0..s.image())
            .filter(|&j| !s.surfaces[j].ignore)
            .map(|j| s.light_after(j) * s.surfaces[j].t)
            .sum()
    });
    let n0 = s.n(0)[s.primary];
    let obsn = if s.infinite() {
        n0 * p.epd / 2.0 / ENPP_MAX
    } else {
        match p.u_obj {
            None => 0.0,
            Some(u) => n0 * u.abs().atan().sin(),
        }
    };
    let umi = p.marginal.1[s.image() - 1];
    let isna = s.image_index(s.primary) * umi.abs().atan().sin();
    SystemData {
        effl: p.efl,
        epdi: p.epd,
        enpp: p.enpp,
        expd: s.exit_pupil_diameter(),
        // 頂点の尖った面がある系は OpticStudio の EXPP も実光線の射出瞳（OPD の基準と同じ）
        expp: if s.cusp_pupil() {
            s.exit_pupil()
        } else {
            p.expp
        },
        wfno: working_fnum(s),
        pwfn: p.wfno,
        isfn: p.isfn,
        pimh,
        pmag: p.pmag,
        totr,
        object_to_image,
        obsn,
        isna,
    }
}

/// 基点（OpticStudio の Cardinal Points 相当）。面 1 から像面の手前の最後の面までの近軸の系（Y-Z 面）で、波長 w。
///
/// 物体空間の点は面 1 の頂点から、像空間の点は像面の頂点から、それぞれの面の局所 z で測る [mm]（OpticStudio と同じ。
/// 鏡が奇数枚なら像空間の z は光の進む向きと逆）。焦点距離は媒質の中の値（物体空間は負）で、空気換算の `efl` =
/// 1/パワーとは `f_image = n′·efl`、`f_object = −n·efl` の関係。鏡が奇数枚なら n′ は負（OpticStudio と同じ）。
/// 無焦点の系（パワー 0）では焦点距離と位置が無限大になる。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cardinal {
    /// 物体空間・像空間の屈折率
    pub n_object: f64,
    pub n_image: f64,
    /// 空気換算の焦点距離（EFFL と同じ定義）
    pub efl: f64,
    pub f_object: f64,
    pub f_image: f64,
    /// 前側（物体空間）: 焦点・主点・反主点・節点・反節点（面 1 から）
    pub focal_object: f64,
    pub principal_object: f64,
    pub anti_principal_object: f64,
    pub nodal_object: f64,
    pub anti_nodal_object: f64,
    /// 後側（像空間）: 同じ順（像面から）
    pub focal_image: f64,
    pub principal_image: f64,
    pub anti_principal_image: f64,
    pub nodal_image: f64,
    pub anti_nodal_image: f64,
    /// 最後の面から後側焦点までの距離（バックフォーカス、最後の面の局所 z）
    pub bfl: f64,
    /// 面 1 から前側焦点までの距離（フロントフォーカス、負なら面 1 より前）
    pub ffl: f64,
}

pub fn cardinal(s: &System, w: usize) -> Cardinal {
    cardinal_in(s, Section::Y, w)
}

/// 空気換算の焦点距離が XZ 面と YZ 面で違う系の、XZ 面の値（主波長。同じなら None）。`effl` は YZ 面の値
pub fn effl_x(s: &System) -> Option<f64> {
    let [x, y] = [Section::X, Section::Y].map(|sec| cardinal_in(s, sec, s.primary).efl);
    differ(1.0 / x, 1.0 / y).then_some(x)
}

/// 2 つの断面の値が、丸めを超えて違うか
pub fn differ(a: f64, b: f64) -> bool {
    a != b && !((a - b).abs() <= 1e-9 * (a.abs() + b.abs()))
}

/// 断面 `sec` の基点（[`cardinal`]）
fn cardinal_in(s: &System, sec: Section, w: usize) -> Cardinal {
    let img = s.image();
    // 像面の手前の、無視しない最後の面
    let last = (1..img).rev().find(|&j| !s.surfaces[j].ignore).unwrap_or(0);
    let mut c = cardinal_section(s, sec, 1, last, w);
    // 最後の面から像面までの局所 z の距離
    let t_img = if last >= 1 { s.surfaces[last].t } else { 0.0 };
    for v in [
        &mut c.focal_image,
        &mut c.principal_image,
        &mut c.anti_principal_image,
        &mut c.nodal_image,
        &mut c.anti_nodal_image,
    ] {
        *v -= t_img;
    }
    c
}

/// 軸上の物点の近軸像の位置（波長 w、面 last の頂点から局所 z で測る。last が像面なら像面の頂点から）。面 last の後の光が
/// 軸に平行なら無限大
pub fn image_of_object(s: &System, w: usize, last: usize) -> f64 {
    let (img, t0) = (s.image(), s.surfaces[0].t);
    // 光を最後に曲げる面と、そこから測る頂点まで
    let (at, back) = if last == img {
        let lp = (1..img).rev().find(|&j| !s.surfaces[j].ignore).unwrap_or(1);
        (lp, s.surfaces[lp].t)
    } else {
        (last, 0.0)
    };
    let (y1, u0) = if s.infinite() { (1.0, 0.0) } else { (t0, 1.0) };
    let (y, u) = s.ptrace(y1, u0, w, Some(at));
    // 丸めで 0 にならない分も平行とみなす（途中の傾きに比べて見る。物点が前側焦点なら、差し引きの残りが 1e-16 ほど）
    let size = u[..=at].iter().fold(0.0f64, |m, x| m.max(x.abs()));
    if u[at].abs() <= 16.0 * f64::EPSILON * at as f64 * size {
        return f64::INFINITY;
    }
    -s.light_after(at) * y[at] / u[at] - back
}

/// 面 `from` から面 `to` までの近軸の系の基点（[`cardinal`] と同じ定義。OpticStudio の CARD の Surf1・Surf2）。
/// 物体空間の点は面 `from` の頂点から、像空間の点は面 `to` の頂点から測る。物体空間の屈折率は面 `from` の前の媒質、
/// 像空間の屈折率は面 `to` の後の媒質
pub fn cardinal_span(s: &System, from: usize, to: usize, w: usize) -> Cardinal {
    cardinal_section(s, Section::Y, from, to, w)
}

/// 断面 `sec` の基点（[`cardinal_span`]。[`Section::X`] は XZ 面の曲率で、円筒・トロイダル・バイコーニックなどの面のある
/// 系で YZ 面と違う）
pub fn cardinal_section(s: &System, sec: Section, from: usize, to: usize, w: usize) -> Cardinal {
    let from = from.max(1);
    let n0 = s.index_before(from, w);
    let n1 = s.index_before(to + 1, w);
    let (ya, ua) = s.ptrace_section(sec, from, 1.0, 0.0, w, Some(to));
    let (_, ub) = s.ptrace_section(sec, from, 0.0, 1.0, w, Some(to));
    // 換算した傾き (y, n·u) の行列: 面 from の頂点 → 面 to の頂点（面の後）
    let (m11, m21) = (ya[to], n1 * ua[to]);
    let m22 = n1 * ub[to] / n0;
    let phi = -m21;
    // 面 from の前の光の向きから見た、面 to の後の光の向き（展開した向き → 物理的な向き）
    let sgn = s.light_into(from) * s.light_after(to);
    let inf = f64::INFINITY;
    if phi == 0.0 || !phi.is_finite() {
        return Cardinal {
            n_object: n0,
            n_image: n1,
            efl: inf,
            f_object: -inf,
            f_image: inf,
            focal_object: inf,
            principal_object: inf,
            anti_principal_object: inf,
            nodal_object: inf,
            anti_nodal_object: inf,
            focal_image: inf,
            principal_image: inf,
            anti_principal_image: inf,
            nodal_image: inf,
            anti_nodal_image: inf,
            bfl: inf,
            ffl: inf,
        };
    }
    let efl = 1.0 / phi;
    // 鏡の数が奇数なら像空間の屈折率を負とする（OpticStudio と同じ）。像空間の位置は面 to の局所 z（物理的な向き）で、
    // 座標ブレークで裏返した後は屈折率の符号と向きが分かれる
    let mirrors = (s.surfaces.get(from..=to).unwrap_or(&[]).iter())
        .filter(|d| !d.ignore && d.is_mirror())
        .count();
    let n1s = if mirrors % 2 == 1 { -n1 } else { n1 };
    let (fo, fi) = (-n0 * efl, sgn * n1 * efl);
    // 像空間（面 to から、展開した向き）: 焦点 F′ は平行光の交わる点。物理的な向きに直して主点 P′ = F′ − f′
    let bfl = sgn * m11 * n1 * efl;
    let fz = bfl;
    let pz = fz - fi;
    // 物体空間（面 from から）: 焦点 F は出ていく光が平行になる点、主点 P = F − f
    let ffl = -m22 * n0 * efl;
    let fz0 = ffl;
    let pz0 = fz0 - fo;
    // 節点は主点から光軸に沿って (n′ − n)/φ（像空間では局所 z の向きに直す。n′ の符号は鏡の数）、反主点は焦点について
    // 主点の反対側、反節点は焦点について節点の反対側
    let dn = (n1s - n0) * efl;
    let turned = if n1s * sgn < 0.0 { -1.0 } else { 1.0 };
    let (nz0, nz) = (pz0 + dn, pz + turned * dn);
    Cardinal {
        n_object: n0,
        n_image: n1s,
        efl,
        f_object: fo,
        f_image: fi,
        focal_object: fz0,
        principal_object: pz0,
        anti_principal_object: 2.0 * fz0 - pz0,
        nodal_object: nz0,
        anti_nodal_object: 2.0 * fz0 - nz0,
        focal_image: fz,
        principal_image: pz,
        anti_principal_image: 2.0 * fz - pz,
        nodal_image: nz,
        anti_nodal_image: 2.0 * fz - nz,
        bfl,
        ffl,
    }
}
