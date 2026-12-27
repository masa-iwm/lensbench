//! 面で場を写す先の格子（着地の写像）: 光束全体の波面の向き、写像の傾きと区画の面積。

use crate::pop::Beam;
use lensbench_core::coating::C64;

/// 残りの位相の傾き（方向余弦の x・y 成分）を照度の重みで c0 + c1·x + c2·y（ビームの中心から）に当てはめた [c0, c1, c2]。
/// パイロットの曲率はガウスビームで見積もったものなので、焦点の近くでは実際の波面の曲率と大きく違うことがある。
/// 隣の標本との位相の差は正弦のまま使う（標本の足りない裾では打ち消し合い、パイロットの向きに寄る）
pub(super) fn mean_slope(b: &Beam) -> [[f64; 3]; 2] {
    let (nx, ny, k) = (b.nx, b.ny, b.k());
    // 桁をそろえるため、座標は格子の半幅を 1 とする
    let (hx, hy) = (0.5 * nx as f64 * b.dx, 0.5 * ny as f64 * b.dy);
    let mut g = vec![vec![0.0; 3]; 3];
    let (mut rx, mut ry) = (vec![0.0; 3], vec![0.0; 3]);
    let zero = C64::new(0.0, 0.0);
    for j in 0..ny {
        for i in 0..nx {
            let q = j * nx + i;
            let c = b.u[q];
            let p = c.norm_sqr();
            if p == 0.0 {
                continue;
            }
            let at = |ok: bool, q: usize| if ok { b.u[q] } else { zero };
            let (xl, xr) = (at(i > 0, q.wrapping_sub(1)), at(i + 1 < nx, q + 1));
            let (yl, yr) = (at(j > 0, q.wrapping_sub(nx)), at(j + 1 < ny, q + nx));
            // 場は e^{−ikW} なので、照度 × 傾き = −Im(u* ∂u)/k
            let fx = -(c.conj() * (xr - xl)).im / (2.0 * b.dx * k);
            let fy = -(c.conj() * (yr - yl)).im / (2.0 * b.dy * k);
            let f = [1.0, (b.x(i) - b.x0) / hx, (b.y(j) - b.y0) / hy];
            for r in 0..3 {
                for s in 0..3 {
                    g[r][s] += p * f[r] * f[s];
                }
                rx[r] += fx * f[r];
                ry[r] += fy * f[r];
            }
        }
    }
    let fit = |r: Vec<f64>| {
        let c = lensbench_core::linalg::solve_or_zero(g.clone(), r);
        [c[0], c[1] / hx, c[2] / hy]
    };
    [fit(rx), fit(ry)]
}

/// 中心のまわりの写像の傾き [∂x/∂i, ∂x/∂j, ∂y/∂i, ∂y/∂j]（中心に近い通った点の差分）
pub(super) fn local_jacobian(
    lx: &[f64],
    ly: &[f64],
    good: &[bool],
    nx: usize,
    ny: usize,
) -> [f64; 4] {
    let (ic, jc) = (nx / 2, ny / 2);
    for r in 1..nx.min(ny) / 2 {
        let (i0, i1, j0, j1) = (ic - r, ic + r, jc - r, jc + r);
        let id = |i: usize, j: usize| j * nx + i;
        if [id(i0, jc), id(i1, jc), id(ic, j0), id(ic, j1)]
            .iter()
            .all(|&q| good[q])
        {
            let h = 2.0 * r as f64;
            return [
                (lx[id(i1, jc)] - lx[id(i0, jc)]) / h,
                (lx[id(ic, j1)] - lx[id(ic, j0)]) / h,
                (ly[id(i1, jc)] - ly[id(i0, jc)]) / h,
                (ly[id(ic, j1)] - ly[id(ic, j0)]) / h,
            ];
        }
    }
    [f64::NAN; 4]
}

/// 点 (i, j) のまわりの着地の格子 1 区画の面積（通った隣の点の差分。足りなければ None）
pub(super) fn cell_area(
    lx: &[f64],
    ly: &[f64],
    good: &[bool],
    nx: usize,
    ny: usize,
    i: usize,
    j: usize,
) -> Option<f64> {
    let id = |i: usize, j: usize| j * nx + i;
    let pick = |c: usize, n: usize, f: &dyn Fn(usize) -> bool| -> Option<(usize, usize)> {
        let lo = (c > 0 && f(c - 1)).then(|| c - 1);
        let hi = (c + 1 < n && f(c + 1)).then_some(c + 1);
        match (lo, hi) {
            (Some(l), Some(h)) => Some((l, h)),
            (None, Some(h)) => Some((c, h)),
            (Some(l), None) => Some((l, c)),
            _ => None,
        }
    };
    let (i0, i1) = pick(i, nx, &|a| good[id(a, j)])?;
    let (j0, j1) = pick(j, ny, &|c| good[id(i, c)])?;
    let du = (
        (lx[id(i1, j)] - lx[id(i0, j)]) / (i1 - i0) as f64,
        (ly[id(i1, j)] - ly[id(i0, j)]) / (i1 - i0) as f64,
    );
    let dv = (
        (lx[id(i, j1)] - lx[id(i, j0)]) / (j1 - j0) as f64,
        (ly[id(i, j1)] - ly[id(i, j0)]) / (j1 - j0) as f64,
    );
    let a = (du.0 * dv.1 - du.1 * dv.0).abs();
    (a > 0.0).then_some(a)
}

/// 着地の写像の双線形の値と傾き（格子の番号の小数 (fi, fj)）
pub(super) fn bilinear_map(
    lx: &[f64],
    ly: &[f64],
    nx: usize,
    ny: usize,
    fi: f64,
    fj: f64,
) -> (f64, f64, [f64; 4]) {
    let i0 = (fi.floor() as usize).min(nx - 2);
    let j0 = (fj.floor() as usize).min(ny - 2);
    let (tx, ty) = (fi - i0 as f64, fj - j0 as f64);
    let at = |v: &[f64], a: usize, c: usize| v[c * nx + a];
    let f = |v: &[f64]| {
        let (a, b, c, d) = (
            at(v, i0, j0),
            at(v, i0 + 1, j0),
            at(v, i0, j0 + 1),
            at(v, i0 + 1, j0 + 1),
        );
        let val =
            a * (1.0 - tx) * (1.0 - ty) + b * tx * (1.0 - ty) + c * (1.0 - tx) * ty + d * tx * ty;
        let di = (b - a) * (1.0 - ty) + (d - c) * ty;
        let dj = (c - a) * (1.0 - tx) + (d - b) * tx;
        (val, di, dj)
    };
    let (x, xi, xj) = f(lx);
    let (y, yi, yj) = f(ly);
    (x, y, [xi, xj, yi, yj])
}
