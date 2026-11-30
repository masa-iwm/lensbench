//! 最適球（Best Fit Sphere）: 面の断面の矢高 z(r) に当てはめる球。OpticStudio の評価関数 BFSD と Sag Table・
//! 面の図（Surface Sag など）の Remove Best Fit Sphere の 3 つの求め方。
//!
//! 球は頂点が z = d、曲率 c の z = d + c r² / (1 + √(1 − c² r²))。断面は半径 r の昇順の点（等間隔）で渡し、量は
//! 面積の重み（2π r）で数える。

/// 最適球の求め方
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Default,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum BfsMethod {
    /// 削る体積が最小（球は空気の側に置き、面までの深さを削る。OpticStudio の Minimum Volume）
    #[default]
    MinVolume,
    /// 頂点を面の頂点に置いて矢高の差の RMS が最小（RMS, no offset）
    MinRms,
    /// 頂点の位置も動かして矢高の差の RMS が最小（RMS, with offset）
    MinRmsOffset,
}

/// 当てはめた球
#[derive(Debug, Clone, PartialEq)]
pub struct Bfs {
    /// 曲率（平面は 0）
    pub c: f64,
    /// 頂点の z（面の頂点からのずれ）
    pub d: f64,
}

impl Bfs {
    /// 半径 r の球の矢高（頂点のずれ d を含まない）
    pub fn sag(&self, r: f64) -> f64 {
        let c = self.c;
        c * r * r / (1.0 + (1.0 - c * c * r * r).sqrt())
    }

    /// 半径 r の球の傾き dz/dr
    pub fn slope(&self, r: f64) -> f64 {
        let c = self.c;
        c * r / (1.0 - c * c * r * r).sqrt()
    }
}

/// 断面 (r, z) に球を当てはめる。r は昇順・等間隔（2 点以上）、z は有限。`below` は球を面の z の小さい側に置くか
/// （面の後ろがガラスなら前の空気の側。Minimum Volume だけに効く）。c0 は探す幅の目安の曲率（近軸の曲率）。
/// 量は面積の重み（2π r の台形積分）で数える
pub fn fit(r: &[f64], z: &[f64], below: bool, method: BfsMethod, c0: f64) -> Bfs {
    let n = r.len();
    let h = (r[n - 1] - r[0]) / (n - 1).max(1) as f64;
    let w: Vec<f64> = (0..n)
        .map(|i| {
            let t = if i == 0 || i == n - 1 { 0.5 } else { 1.0 };
            t * 2.0 * std::f64::consts::PI * r[i] * h
        })
        .collect();
    fit_points(r, z, &w, below, method, c0)
}

/// 点ごとの半径 r・矢高 z・重み w（面の上の点の集まり、順は問わない）に球を当てはめる。r の最大が当てはめの半径
pub fn fit_points(r: &[f64], z: &[f64], w: &[f64], below: bool, method: BfsMethod, c0: f64) -> Bfs {
    let n = r.len();
    let sph = |c: f64, y: f64| c * y * y / (1.0 + (1.0 - c * c * y * y).sqrt());
    let sum = |v: &dyn Fn(usize) -> f64| -> f64 { (0..n).map(|i| w[i] * v(i)).sum::<f64>() };
    let dz = |c: f64| -> Vec<f64> { (0..n).map(|i| z[i] - sph(c, r[i])).collect() };
    // 曲率 c での頂点 d と目的の値
    let eval = |c: f64| -> (f64, f64) {
        let e = dz(c);
        match method {
            BfsMethod::MinVolume => {
                let d = if below {
                    e.iter().copied().fold(f64::INFINITY, f64::min)
                } else {
                    e.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                };
                (d, sum(&|i| (e[i] - d).abs()))
            }
            BfsMethod::MinRms => (0.0, sum(&|i| e[i] * e[i])),
            BfsMethod::MinRmsOffset => {
                let a = sum(&|_| 1.0);
                let d = if a > 0.0 { sum(&|i| e[i]) / a } else { e[0] };
                (d, sum(&|i| (e[i] - d) * (e[i] - d)))
            }
        }
    };
    // 頂点に最も近い点と最も遠い点
    let (mut i0, mut i1) = (0, 0);
    for i in 0..n {
        if r[i] < r[i0] {
            i0 = i;
        }
        if r[i] > r[i1] {
            i1 = i;
        }
    }
    let (r0, r1) = (r[i0], r[i1]);
    // 曲率の探す幅: 近軸の曲率と、頂点と各点を通る球の曲率（外側の半分の点）の範囲のまわり（球が r1 まで届く範囲）
    let (mut ca, mut cb) = (c0, c0);
    for i in 0..n {
        if r[i] >= 0.5 * r1 && r1 > r0 {
            let dzi = z[i] - z[i0];
            let ci = 2.0 * dzi / (r[i] * r[i] - r0 * r0 + dzi * dzi).max(f64::MIN_POSITIVE);
            ca = ca.min(ci);
            cb = cb.max(ci);
        }
    }
    let wd = (cb - ca) + 1.0 / (r1 * 1e3);
    let lim = (1.0 - 1e-9) / r1;
    let (mut a, mut b) = ((ca - wd).max(-lim), (cb + wd).min(lim));
    let g = (5f64.sqrt() - 1.0) / 2.0;
    let obj = |c: f64| eval(c).1;
    let (mut x1, mut x2) = (b - g * (b - a), a + g * (b - a));
    let (mut f1, mut f2) = (obj(x1), obj(x2));
    for _ in 0..200 {
        if (b - a).abs() <= 1e-15 * (1.0 + a.abs()) {
            break;
        }
        if f1 < f2 {
            b = x2;
            x2 = x1;
            f2 = f1;
            x1 = b - g * (b - a);
            f1 = obj(x1);
        } else {
            a = x1;
            x1 = x2;
            f1 = f2;
            x2 = a + g * (b - a);
            f2 = obj(x2);
        }
    }
    // 平面に当てはめると曲率は探す幅の丸めの残り（1e-16 ほど）になるので 0 にする
    let c = match (a + b) / 2.0 {
        c if (c * r1).abs() < 1e-12 => 0.0,
        c => c,
    };
    Bfs { c, d: eval(c).0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sphere_fits_itself() {
        let r: Vec<f64> = (0..=100).map(|i| 5.0 * i as f64 / 100.0).collect();
        let s = Bfs { c: 0.02, d: 0.0 };
        let z: Vec<f64> = r.iter().map(|&y| s.sag(y)).collect();
        for m in [
            BfsMethod::MinVolume,
            BfsMethod::MinRms,
            BfsMethod::MinRmsOffset,
        ] {
            let f = fit(&r, &z, true, m, 0.0);
            assert!((f.c - 0.02).abs() < 1e-10, "{m:?} {}", f.c);
            assert!(f.d.abs() < 1e-12, "{m:?} {}", f.d);
        }
    }
}
