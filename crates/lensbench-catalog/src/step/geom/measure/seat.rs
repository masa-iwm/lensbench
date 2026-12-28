//! 機構部品の座（素子が当たる面）の読み方（[`super::mech_part`]）
use super::{dot, Ctx, Geo, Sol, SAME_REL};
use lensbench_project::BoreSpec;

/// 本体 `b` と離れた枠の一部の板か（[`super::mech_part`] の止め輪の見分け）
pub(super) fn is_plate(cx: &Ctx, sols: &[Sol], x: &Sol, b: &Sol) -> bool {
    let (rmax, eps) = (cx.rmax, cx.eps);
    let mid = 0.5 * (x.z[0] + x.z[1]);
    let r0 = x.walls.iter().map(|w| w.0).fold(f64::INFINITY, f64::min);
    x.outs.is_empty()
        && x.walls.iter().any(|w| w.0 > r0 + SAME_REL * rmax)
        && (x.z[0] > b.z[1] + eps || x.z[1] < b.z[0] - eps)
        && !sols.iter().any(|y| {
            !std::ptr::eq(x, y)
                && y.walls
                    .iter()
                    .any(|w| w.1[0] - eps <= mid && mid <= w.1[1] + eps)
        })
}

/// 測った座
pub(super) struct Seat {
    /// 座の z [mm]（枠の前の端から）
    pub z: f64,
    /// 座が素子の後ろの面を受ける（止め輪の奥の固定の縁）
    pub back: bool,
    /// 枠の端から続く、保持する素子より細い穴の段の z [mm]（無ければ 0）
    pub shoulder: f64,
    /// 後ろの板の座ぐり（素子を後ろから入れる穴）の径 [mm]。座はその前の端（素子より細い縁）
    pub pocket: Option<f64>,
}

/// 後ろの板（本体と離れた枠の一部。`plates` はその z [mm]）の座ぐり: 枠の後ろの端まで続く素子の入る穴で、その前が
/// 板の中の素子より細い縁で、座ぐりが手がかり `hold` に合えば、素子は後ろから入り前の面が縁に当たる。(座の z, 座ぐりの径)。座ぐりはねじでない
/// （ねじと同じ径でも、板に切ったねじは図面に無い）
pub(super) fn plate_pocket(
    bores: &[BoreSpec],
    plates: &[[f64; 2]],
    hold: Option<f64>,
    hold_d: f64,
    length: f64,
) -> Option<(f64, f64)> {
    let h = hold?;
    let tol = 1e-6;
    let p = plates.iter().find(|p| p[1] >= length - 1e-3)?;
    bores.windows(2).find_map(|w| {
        let (lip, b) = (&w[0], &w[1]);
        (lip.z0 >= p[0] - 1e-3
            && lip.diameter < hold_d - tol
            && b.diameter >= hold_d - tol
            && super::hold_fits(b.diameter, h)
            && b.z1 >= length - tol)
            .then_some((b.z0, b.diameter))
    })
}

/// 枠の座。`rrs` は付属の止め輪、`z` は枠の両端（STEP の単位）、`length` は枠の長さ [mm]、`plates` は後ろの板の z [mm]
pub(super) fn mount_seat(
    cx: &Ctx,
    rrs: &[&Sol],
    bores: &[BoreSpec],
    hold_d: f64,
    z: [f64; 2],
    length: f64,
    plates: &[[f64; 2]],
) -> Seat {
    let eps = cx.eps;
    let [all0, all1] = z;
    // 座: 本体と別の止め輪（本体より z の短い輪）が前半にあれば、素子はその奥の固定の縁（止め輪の奥で最初の、保持する
    // 素子の径より細い穴の前の端。止め輪との間にほかの止め輪の無いもの）に後ろの面で当たる（止め輪は素子の厚さに合わせて
    // 動く）。縁が無ければ止め輪の奥の面。
    // 枠の端から保持する素子の径より細い穴が続けば、その段（素子が当たる肩）。どれも無ければ枠の端
    let ring_seat = rrs
        .iter()
        .filter(|s| s.z[0] >= all0 - eps)
        .map(|s| s.z[1] - all0)
        .filter(|z| *z < 0.5 * (all1 - all0))
        .fold(0.0, f64::max);
    let shoulder_mm = bores
        .iter()
        .take_while(|b| b.diameter < hold_d - 1e-6)
        .map(|b| b.z1)
        .fold(0.0, f64::max);
    let shoulder = if shoulder_mm < length - 1e-9 {
        shoulder_mm
    } else {
        0.0
    };
    let ring_mm = cx.sc(ring_seat);
    let lip = (ring_seat > 0.0)
        .then(|| {
            bores
                .iter()
                .find(|b| b.z0 >= ring_mm - 1e-6 && b.diameter < hold_d - 1e-6)
                .map(|b| b.z0)
        })
        .flatten()
        // 縁は止め輪より奥（素子の入る間がある）で、間にほかの止め輪が無いこと（2 個の止め輪で挟む品は前の止め輪の奥の面）
        .filter(|z| {
            *z > ring_mm.max(shoulder) + 1e-6
                && *z < length - 1e-9
                && !rrs.iter().any(|s| {
                    let z0 = cx.sc(s.z[0] - all0);
                    z0 > ring_mm - 1e-6 && z0 < *z - 1e-6
                })
        });
    match lip {
        Some(z) => Seat {
            z,
            back: true,
            shoulder,
            pocket: None,
        },
        // 後ろから入れる板では、枠の前から続く細い段は素子の座でない（素子は板の座ぐりの前の縁に当たる）
        None if rrs.is_empty() => match plate_pocket(bores, plates, cx.hold, hold_d, length) {
            Some((z, d)) => Seat {
                z,
                back: false,
                shoulder,
                pocket: Some(d),
            },
            None => Seat {
                z: shoulder,
                back: false,
                shoulder,
                pocket: None,
            },
        },
        None => Seat {
            z: ring_mm.max(shoulder),
            back: false,
            shoulder,
            pocket: None,
        },
    }
}

/// 縁の面取りの底と、縁の細い穴の端・半径を同じとみなす差 [mm]
const CHAMFER_MM: f64 = 0.02;

/// 縁の両側とも素子より太く、座からも決まらないとき、素子の入る穴とみなす径の、保持する素子の径に対する比の上限。
/// これより太い穴は光の逃げ
const ENTRY_MAX: f64 = 1.065;

/// 縁の境目 `i`（`bores[i - 1]` と `bores[i]` の間。太い穴の側は `right` なら z の大きい側）に、素子が太い穴の側から当たるか。
/// 縁の反対側の面取りは光の逃げなので、細い穴を延ばさない。`seat` は面取りを読む前の座の z（0 は枠の端で、決め手が無い）
fn enters(bores: &[BoreSpec], i: usize, right: bool, hold_d: f64, seat: f64) -> bool {
    // 縁: 素子より細い穴の続き（段があってもよい）
    let thin = |b: &&BoreSpec| b.diameter < hold_d;
    let (at, far, beyond) = if right {
        let n = bores[..i].iter().rev().take_while(thin).count();
        let j = i - n;
        (bores[i].z0, bores[j].z0, j.checked_sub(1))
    } else {
        let n = bores[i..].iter().take_while(thin).count();
        let j = i + n;
        (bores[i].z0, bores[j - 1].z1, (j < bores.len()).then_some(j))
    };
    let side = if right { 1.0 } else { -1.0 };
    if seat > 1e-6 && side * (seat - at) > -1e-6 {
        return true;
    }
    if seat > 1e-6 && side * (seat - far) < 1e-6 {
        return false;
    }
    let near = if right { bores[i] } else { bores[i - 1] }.diameter;
    match beyond.map(|j| bores[j].diameter) {
        // 反対側が枠の端なら、素子はこちらからしか入らない
        None => true,
        // 両側が同じ太さなら決まらない
        Some(d) => near <= ENTRY_MAX * hold_d && (near - d).abs() > SAME_REL * hold_d,
    }
}

/// 縁（保持する素子の径より細い穴）の、素子の入る穴の側に面取り（円すいの内壁）があれば、縁の細い穴を面取りの始まり（素子の側から
/// 進んで、径が素子の径より細くなる最初の z。平らな素子が当たる面）まで延ばす。素子の入る側は [`enters`]。座がその縁なら、座も一緒に移す。円柱の内壁だけで
/// 読んだ縁と座は、面取りの底にある
pub(super) fn chamfer(cx: &Ctx, geos: &[Geo], all0: f64, f: &mut lensbench_project::MechSpec) {
    let Some(h) = f.holds.as_mut() else { return };
    let hold = 0.5 * cx.hold.unwrap_or(h.diameter).min(h.diameter);
    // 円すいの両端の (z, 半径) [mm]。z の小さい順
    let cones: Vec<[(f64, f64); 2]> = (geos.iter().flat_map(|g| &g.cones))
        .filter(|c| cx.coax(c.c, c.axis))
        .filter_map(|c| {
            let (z0, s) = (cx.z_of(c.c), c.slope * dot(c.axis, cx.axis).signum());
            let zs = c.pts.iter().map(|p| cx.z_of(*p));
            let (lo, hi) = zs.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| {
                (lo.min(z), hi.max(z))
            });
            let end = |z: f64| ((z - all0) * cx.k, (c.r + s * (z - z0)) * cx.k);
            (hi > lo).then(|| [end(lo), end(hi)])
        })
        .collect();
    // 面取りを読む前の穴と座
    let (bores, seat) = (f.bores.clone(), h.seat_z);
    for i in 1..f.bores.len() {
        let (a, b) = (f.bores[i - 1], f.bores[i]);
        let (ra, rb) = (0.5 * a.diameter, 0.5 * b.diameter);
        let from = a.z1;
        if (b.z0 - from).abs() > 1e-6 || ra.min(rb) >= hold || ra.max(rb) < hold {
            continue;
        }
        // 縁から素子の入る穴への向きと、その穴の長さ
        let (side, room) = if ra < rb {
            (1.0, b.z1 - b.z0)
        } else {
            (-1.0, a.z1 - a.z0)
        };
        if !enters(&bores, i, side > 0.0, 2.0 * hold, seat) {
            continue;
        }
        let (mut z, mut r) = (from, ra.min(rb));
        // 面取りが 2 段以上のこともある。半径は毎回増えるので、同じ円すいは 2 度読まない
        while let Some((lo, hi)) = cones.iter().find_map(|&[p, q]| {
            let (lo, hi) = if side > 0.0 { (p, q) } else { (q, p) };
            let joined = (lo.0 - z).abs() < CHAMFER_MM && (lo.1 - r).abs() < CHAMFER_MM;
            (joined && hi.1 > r + 1e-6).then_some((lo, hi))
        }) {
            let t = ((hold - lo.1) / (hi.1 - lo.1)).clamp(0.0, 1.0);
            (z, r) = (lo.0 + t * (hi.0 - lo.0), hi.1);
            if t < 1.0 {
                break;
            }
        }
        let z = (cx.round)(z);
        let moved = side * (z - from);
        if moved > 1e-6 && moved < room - 1e-6 {
            f.bores[i - 1].z1 = z;
            f.bores[i].z0 = z;
            if (h.seat_z - from).abs() < 1e-6 && h.seat_back == (side < 0.0) {
                h.seat_z = z;
            }
        }
    }
}
