//! ボケの円（焦点の外れた点の像）の形と明るさの分布を、像面の光線の点から測る

/// 1 波長のボケの円
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Disc {
    /// いちばん狭い差し渡し / いちばん広い差し渡し（円は 1、口径食のレモン形は 1 より小さい）
    pub roundness: f64,
    /// 縁の明るさ / 中心の明るさ（面積あたりの光。一様なら 1、縁に輪が出るボケは 1 より大きい）
    pub edge: f64,
}

/// 輪郭を分ける向きの数（差し渡しは向かい合う 2 つで測るので偶数）
const SECTORS: usize = 72;
/// 中心とみなす範囲（輪郭までの割合）
const CENTER: f64 = 0.4;
/// 縁とみなす範囲。輪郭のすぐ内側は、光線の点の粗さで輪郭がわずかに内へずれるので外す
const EDGE: (f64, f64) = (0.8, 0.97);

/// 点 (x, y, 光の量) の、重心からの RMS 半径
pub fn rms_radius(pts: &[[f64; 3]]) -> f64 {
    let light: f64 = pts.iter().map(|p| p[2]).sum();
    let mean = |g: &dyn Fn(&[f64; 3]) -> f64| pts.iter().map(|p| p[2] * g(p)).sum::<f64>() / light;
    let (cx, cy) = (mean(&|p| p[0]), mean(&|p| p[1]));
    mean(&|p| (p[0] - cx).powi(2) + (p[1] - cy).powi(2)).sqrt()
}

/// 点 (x, y, 光の量) のボケの円。点が一直線に並ぶときなど、輪郭の決まらないものは None
pub fn disc(pts: &[[f64; 3]]) -> Option<Disc> {
    if !pts.iter().any(|p| p[2] > 0.0) {
        return None;
    }
    // 差し渡し: 向きごとの射影の幅
    let lit = || pts.iter().filter(|p| p[2] > 0.0);
    let (mut narrow, mut wide) = (f64::INFINITY, 0.0f64);
    for k in 0..SECTORS / 2 {
        let (s, c) = (std::f64::consts::PI * k as f64 / (SECTORS / 2) as f64).sin_cos();
        let (lo, hi) = lit().fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| {
            let u = p[0] * c + p[1] * s;
            (a.0.min(u), a.1.max(u))
        });
        narrow = narrow.min(hi - lo);
        wide = wide.max(hi - lo);
    }
    // 輪郭: 外接の長方形の中心から見た、向きごとのいちばん遠い点
    let (x0, x1, y0, y1) = lit().fold(
        (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ),
        |a, p| (a.0.min(p[0]), a.1.max(p[0]), a.2.min(p[1]), a.3.max(p[1])),
    );
    let (ox, oy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let turn = std::f64::consts::TAU;
    let polar = |p: &[f64; 3]| {
        let (dx, dy) = (p[0] - ox, p[1] - oy);
        let a = dy.atan2(dx).rem_euclid(turn) / turn * SECTORS as f64;
        ((a as usize).min(SECTORS - 1), dx.hypot(dy))
    };
    let mut rim = [0.0f64; SECTORS];
    for p in lit() {
        let (k, r) = polar(p);
        rim[k] = rim[k].max(r);
    }
    if rim.iter().any(|r| !(*r > 0.0)) {
        return None;
    }
    let (mut mid, mut out) = (0.0, 0.0);
    for p in lit() {
        let (k, r) = polar(p);
        let u = r / rim[k];
        if u < CENTER {
            mid += p[2];
        } else if u >= EDGE.0 && u < EDGE.1 {
            out += p[2];
        }
    }
    // 2 つの範囲の面積の比は、どの向きでも同じ
    let edge = (out / (EDGE.1.powi(2) - EDGE.0.powi(2))) / (mid / CENTER.powi(2));
    Some(Disc {
        roundness: narrow / wide,
        edge,
    })
}
