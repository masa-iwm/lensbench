//! 機構部品の座（素子が当たる面）の読み方（[`super::mech_part`]）
use super::{Ctx, Sol, SAME_REL};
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
