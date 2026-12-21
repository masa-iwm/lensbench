//! 機構部品の座（素子が当たる面）の読み方（[`super::mech_part`]）
use super::{Ctx, Sol};
use lensbench_project::BoreSpec;

/// 測った座
pub(super) struct Seat {
    /// 座の z [mm]（枠の前の端から）
    pub z: f64,
    /// 座が素子の後ろの面を受ける（止め輪の奥の固定の縁）
    pub back: bool,
    /// 枠の端から続く、保持する素子より細い穴の段の z [mm]（無ければ 0）
    pub shoulder: f64,
}

/// 枠の座。`rrs` は付属の止め輪、`z` は枠の両端（STEP の単位）、`length` は枠の長さ [mm]
pub(super) fn mount_seat(
    cx: &Ctx,
    rrs: &[&Sol],
    bores: &[BoreSpec],
    hold_d: f64,
    z: [f64; 2],
    length: f64,
    eps: f64,
) -> Seat {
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
        },
        None => Seat {
            z: ring_mm.max(shoulder),
            back: false,
            shoulder,
        },
    }
}
