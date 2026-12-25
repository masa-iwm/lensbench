//! 瞳の格子の点の波面 [波] から、アポダイゼーションの振幅 A で重みを付けた RMS を求める（`wavefront`・`zernike` と、瞳の上の干渉縞
//! [`crate::interference::interferogram`]）。
//! 重みが A なのは [`super::apodized_amplitude`] と同じ理由（ストレール比を波面の 2 次まで展開した分散の重み）で、
//! ガウス求積の [`crate::sweep::rms`] と同じ。A がどこでも 1 なら、重みの無い式とビット単位で同じ値になる。

use lensbench_core::linalg::lstsq_cols;

/// 重み a の平均のまわりの、重み a の分散
pub(crate) fn variance(v: &[f64], a: &[f64]) -> f64 {
    let sw: f64 = a.iter().sum();
    let mean = v.iter().zip(a).map(|(x, w)| w * x).sum::<f64>() / sw;
    v.iter()
        .zip(a)
        .map(|(x, w)| w * (x - mean).powi(2))
        .sum::<f64>()
        / sw
}

/// 重心を基準にした分散: ピストンと瞳座標に比例する傾きを除いた残りの、重み a の二乗平均。
/// 傾きの当てはめにも重み a を入れる（分散が最小になる。[`crate::sweep::rms`] の重心と同じ扱い）。
/// OpticStudio の Zernike の画面は、傾きを重みなしで当てはめてから分散だけに重みを入れる。それに合わせるなら、
/// ここの `Some(a)` を `None` にする
pub(super) fn centroid_variance(px: &[f64], py: &[f64], v: &[f64], a: &[f64]) -> f64 {
    let r = without_tilt(px, py, v, Some(a));
    let sw: f64 = a.iter().sum();
    r.iter().zip(a).map(|(x, w)| w * (x * x)).sum::<f64>() / sw
}

/// 波面 v から、1・px・py の最小二乗（重み a、None なら重みなし。QR）を引いた残り
pub(super) fn without_tilt(px: &[f64], py: &[f64], v: &[f64], a: Option<&[f64]>) -> Vec<f64> {
    let m = v.len();
    let sq: Vec<f64> = a.map_or_else(|| vec![1.0; m], |a| a.iter().map(|w| w.sqrt()).collect());
    let q: Vec<f64> = sq
        .iter()
        .copied()
        .chain(px.iter().zip(&sq).map(|(x, s)| x * s))
        .chain(py.iter().zip(&sq).map(|(y, s)| y * s))
        .collect();
    let rhs: Vec<f64> = v.iter().zip(&sq).map(|(x, s)| x * s).collect();
    let t = lstsq_cols(q, m, &rhs);
    px.iter()
        .zip(py)
        .zip(v)
        .map(|((&x, &y), vi)| vi - (t[0] + x * t[1] + y * t[2]))
        .collect()
}
