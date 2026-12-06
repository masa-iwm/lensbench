//! 一軸結晶の異常光（複屈折材の板の Mode 1・3）: 板へ入る屈折と、板の中の光線の向き（walk-off）。
//!
//! 板の中の平面波は波数ベクトル m = n(θ) k̂（k̂ は波面法線、θ は k̂ と結晶軸 a の角）で表す。異常光の m は
//! |m|²/ne² + (1/no² − 1/ne²)(m·a)² = 1 を満たす（1/n(θ)² = cos²θ/no² + sin²θ/ne² と同じ）。境界では m の
//! 接線の成分が続く。エネルギー（光線）はこの式の勾配 m/ne² + (1/no² − 1/ne²)(m·a) a の向きに進み、
//! 光線の長さ L あたりの位相（光路長）は m·ŝ L（光線の屈折率 n(θ) cos ρ、ρ は walk-off の角）

use crate::math::*;

/// 異常光の式の勾配の向き（光線の向き、単位ベクトル）
#[inline]
pub(crate) fn ray_dir(m: V3, a: V3, no: f64, ne: f64) -> V3 {
    let d = 1.0 / (no * no) - 1.0 / (ne * ne);
    normalize(add(scale(m, 1.0 / (ne * ne)), scale(a, d * dot(m, a))))
}

/// 等方な媒質（屈折率 n1）から一軸結晶の異常光への屈折。u は入射の向き（単位）、nv は面の法線（単位、向きは
/// どちらでもよい）、a は結晶軸（単位）。返り値は板の中の (波数ベクトル m, 光線の向き ŝ)。光線が面の向こうへ
/// 進む解（ŝ·nv が u·nv と同じ符号）を選ぶ。解がなければ（全反射）None
#[doc(hidden)]
pub fn refract_in(u: V3, n1: f64, nv: V3, a: V3, no: f64, ne: f64) -> Option<(V3, V3)> {
    let cu = dot(u, nv);
    // 波数ベクトルの接線の成分（境界で続く）
    let t = scale(sub(u, scale(nv, cu)), n1);
    let d = 1.0 / (no * no) - 1.0 / (ne * ne);
    let (ta, na) = (dot(t, a), dot(nv, a));
    // m = t + γ nv を式に入れた γ の二次式 A γ² + B γ + C = 0
    let qa = 1.0 / (ne * ne) + d * na * na;
    let qb = 2.0 * d * ta * na;
    let qc = dot(t, t) / (ne * ne) + d * ta * ta - 1.0;
    let disc = qb * qb - 4.0 * qa * qc;
    if !(disc >= 0.0) || !(qa > 0.0) {
        return None;
    }
    let r = disc.sqrt();
    // 桁落ちしない根の公式
    let q = -0.5 * (qb + qb.signum() * r);
    let roots = [q / qa, if q != 0.0 { qc / q } else { -q / qa }];
    roots.into_iter().find_map(|g| {
        let m = add(t, scale(nv, g));
        let s = ray_dir(m, a, no, ne);
        (dot(s, nv) * cu > 0.0 && s.iter().all(|v| v.is_finite())).then_some((m, s))
    })
}

/// 板の中の波数ベクトル m から等方な媒質（屈折率 n2）への屈折。nv は面の法線（単位）。返り値は出た光線の
/// 向き（単位）。m の向きに面を越える解。解がなければ（全反射）None
#[doc(hidden)]
pub fn refract_out(m: V3, s: V3, nv: V3, n2: f64) -> Option<V3> {
    let mn = dot(m, nv);
    let t = sub(m, scale(nv, mn));
    let g2 = n2 * n2 - dot(t, t);
    if !(g2 >= 0.0) {
        return None;
    }
    // 光線（エネルギー）の進む側へ出る
    let side = dot(s, nv).signum();
    Some(scale(add(t, scale(nv, side * g2.sqrt())), 1.0 / n2))
}
