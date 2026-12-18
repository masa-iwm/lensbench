//! 位相の約束。複素振幅の位相の向きをここに書く（強度・MTF の大きさは約束に依らない）。
//!
//! すべての計算で **exp(−ikL)**（光路長 L [mm]、波数 k = 2π/λ、時間因子 exp(+iωt)、平面波 exp(i(ωt − kz))、
//! 複素屈折率 N = n − iκ）にそろえる: 偏光追跡の電場（[`crate::system::System::try_trace_pol`]、
//! OpticStudio の偏光追跡と同じ）、複屈折の位相、薄膜の特性行列（[`crate::coating`]）、FFT PSF・回折 MTF の瞳関数
//! P = exp(+2πiW)（W = 主光線 − 光線の OPD [波]、[`crate::pupil::PupilFunction`]）、Huygens PSF、POP の場と
//! Fresnel の核（lensbench-analysis の `pop`）、光線の格子の場と入射の偏光（lensbench-analysis の `raygrid`、円偏光 + は (1, −i)/√2）、
//! それを使う干渉縞・拡張の解析。
//!
//! OPD の符号は W = (主光線の光路 − 光線の光路) / λ（[`crate::opd::opd`]）。

/// 位相の差 `d` [rad] を [−π, π] に畳む（`d / 2π` の丸め。境界の ±π は `f64::round` に従う）
#[inline]
pub fn wrap_rad(d: f64) -> f64 {
    let tau = std::f64::consts::TAU;
    d - tau * (d / tau).round()
}

/// 格子 (nx × ny、行優先 `y * nx + x`) の位相 `resid`（±π に畳まれた値）を、
/// マスクの中で中心に最も近い画素から外へ 4 近傍の幅優先探索で、隣の画素との差を ±π に取ってつなぐ。
/// つながらない島は、島の中で中心に最も近い画素を中心の値（最初の種）から ±π に取ってから同じようにつなぐ。マスクの外は 0
pub fn unwrap_2d_masked(resid: &[f64], mask: &[bool], nx: usize, ny: usize) -> Vec<f64> {
    let nn = nx * ny;
    assert_eq!(resid.len(), nn, "phase grid size");
    assert_eq!(mask.len(), nn, "mask grid size");
    if nn == 0 {
        return Vec::new();
    }
    let cx = (nx as f64 - 1.0) / 2.0;
    let cy = (ny as f64 - 1.0) / 2.0;
    let dist = |q: usize| ((q / nx) as f64 - cy).hypot((q % nx) as f64 - cx);
    let mut order: Vec<usize> = (0..nn).filter(|&q| mask[q]).collect();
    order.sort_by(|&a, &b| dist(a).total_cmp(&dist(b)).then(a.cmp(&b)));
    let mut out = vec![0.0; nn];
    let mut done = vec![false; nn];
    let mut first: Option<f64> = None;
    let mut queue = std::collections::VecDeque::new();
    for &seed in &order {
        if done[seed] {
            continue;
        }
        out[seed] = match first {
            None => resid[seed],
            Some(r0) => r0 + wrap_rad(resid[seed] - r0),
        };
        first.get_or_insert(out[seed]);
        done[seed] = true;
        queue.push_back(seed);
        while let Some(q) = queue.pop_front() {
            let (i, j) = (q % nx, q / nx);
            let mut nb = [usize::MAX; 4];
            if i > 0 {
                nb[0] = q - 1;
            }
            if i + 1 < nx {
                nb[1] = q + 1;
            }
            if j > 0 {
                nb[2] = q - nx;
            }
            if j + 1 < ny {
                nb[3] = q + nx;
            }
            for r in nb {
                if r != usize::MAX && mask[r] && !done[r] {
                    out[r] = out[q] + wrap_rad(resid[r] - resid[q]);
                    done[r] = true;
                    queue.push_back(r);
                }
            }
        }
    }
    out
}
