//! 部品の壁までの余裕（[`Rims`]）。瞳の格子の光線の間で、光が通る範囲の縁を補間で決める解析のため

use super::{
    landings, landings_at, solid_range, z_part, Bore, Landing, Lead, Outline, CLOSED_TOL, THIN_WALL,
};
use crate::math::{mtv, sub, M3, V3};
use crate::system::{System, Trace};

/// 光線をける縁 1 つ: 面 `to` で終わる区間での、部品 `part` の壁か、面 `to` の素子のある範囲
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rim {
    /// 部品の番号
    pub part: usize,
    /// 区間の終わりの面
    pub to: usize,
    /// 壁（[`super::MechPart::walls`] の番号）。None は部品が保持する素子の範囲（[`Landing`]）
    pub wall: Option<usize>,
}

/// 系の部品の壁。追跡が光線をける判定と同じ壁を、縁までの余裕（中が正 [mm]）で見る
pub struct Rims {
    /// 部品ごとの座標系（決まらない部品は None）
    at: Vec<Option<(V3, M3)>>,
    walls: Vec<Vec<Bore>>,
    outlines: Vec<Outline>,
    lands: Vec<Landing>,
    lead: Lead,
}

impl Rims {
    /// 系 `s` の部品の壁。部品が無いか、部品で光線をけらない設定なら None
    pub fn new(s: &System) -> Option<Rims> {
        let parts = &s.mechanics;
        if !s.mech_clip || parts.is_empty() {
            return None;
        }
        let at: Vec<_> = parts.iter().map(|p| p.frame(s).ok()).collect();
        let lands = landings(s, parts, &at);
        let placed = parts.iter().zip(&at);
        let lead = Lead::new(s, placed.filter_map(|(p, f)| f.as_ref().map(|f| (p, f))));
        Some(Rims {
            walls: parts.iter().map(super::MechPart::walls).collect(),
            outlines: parts.iter().map(super::MechPart::outline).collect(),
            at,
            lands,
            lead,
        })
    }

    /// 面 `to`（いくつでも）で終わる区間を見るのに記録の要る面: 区間の両端（小さい順）
    pub fn record(s: &System, to: impl IntoIterator<Item = usize>) -> Vec<usize> {
        let mut v = std::collections::BTreeSet::new();
        for to in to {
            v.insert(to);
            v.extend((1..to).rev().find(|&j| !s.surfaces[j].ignore));
        }
        v.into_iter().collect()
    }

    /// 区間の両端（[`Rims::record`]）を記録した追跡 `t` の光線 `i` の、面 `to` で終わる区間（大域座標）
    fn segment(&self, t: &Trace, i: usize, to: usize) -> Option<(V3, V3)> {
        let b = t.rec_at(to)?.entry(i).p;
        let a = match (1..to).rev().find_map(|j| t.rec_at(j)) {
            Some(r) => r.entry(i).p,
            None => self.lead.start(t.p0[i], t.k0[i], b),
        };
        a.iter().chain(&b).all(|v| v.is_finite()).then_some((a, b))
    }

    /// 線分 `seg` での縁 `rim` までの余裕。線分が壁の z の範囲を通らなければ None
    fn margin(&self, rim: &Rim, seg: (V3, V3)) -> Option<f64> {
        let Some(w) = rim.wall else {
            return landings_at(&self.lands, rim.to)
                .iter()
                .find(|l| l.part == rim.part)
                .map(|l| l.margin(seg.1));
        };
        let (o, m) = self.at.get(rim.part)?.as_ref()?;
        let (a, b) = (mtv(m, sub(seg.0, *o)), mtv(m, sub(seg.1, *o)));
        wall_margin(a, b, self.walls[rim.part].get(w)?, &self.outlines[rim.part])
    }

    /// 光線をける追跡 `vig`（光線ごとの、けられた面）と同じ光線の、けられた面の区間の両端（[`Rims::record`]）を記録した追跡
    /// `t` から、光線を最初にけった縁（どれか 1 本でもけったもの）
    pub fn cutting(&self, vig: &[usize], t: &Trace) -> Vec<Rim> {
        let mut out = std::collections::BTreeSet::new();
        for (i, &to) in vig.iter().enumerate().filter(|(_, &to)| to > 0) {
            let Some(seg) = self.segment(t, i, to) else {
                continue;
            };
            let walls = (0..self.walls.len()).flat_map(|part| {
                (0..self.walls[part].len()).map(move |w| Rim {
                    part,
                    to,
                    wall: Some(w),
                })
            });
            let lands = landings_at(&self.lands, to).iter().map(|l| Rim {
                part: l.part,
                to,
                wall: None,
            });
            out.extend(
                walls
                    .chain(lands)
                    .filter(|rim| self.margin(rim, seg).is_some_and(|m| m < 0.0)),
            );
        }
        out.into_iter().collect()
    }

    /// 縁の区間の両端（[`Rims::record`]）を記録した追跡 `t` の光線ごとの、縁 `rim` までの余裕 [mm]（中が正）。壁の所を通らない光線は NaN
    pub fn margins(&self, t: &Trace, rim: &Rim) -> Vec<f64> {
        (0..t.rays.len())
            .map(|i| {
                self.segment(t, i, rim.to)
                    .and_then(|seg| self.margin(rim, seg))
                    .unwrap_or(f64::NAN)
            })
            .collect()
    }
}

impl Outline {
    /// 点 (x, y) から外形の縁までの余裕（中が正）
    pub(super) fn margin(&self, x: f64, y: f64) -> f64 {
        let r = if self.square {
            x.abs().max(y.abs())
        } else {
            x.hypot(y)
        };
        self.half - r
    }

    /// 線分 a → b の助変数の区間 [t0, t1] が外形の一番奥へ入る所の、外形の縁までの余裕
    fn deepest(&self, a: V3, b: V3, t0: f64, t1: f64) -> f64 {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        // 距離は助変数の凸関数。最小は端か、丸なら軸に一番近い点、角なら 0 か対角線を横切る点
        let q = dx * dx + dy * dy;
        let inner = if self.square {
            [
                -a[0] / dx,
                -a[1] / dy,
                (a[1] - a[0]) / (dx - dy),
                -(a[0] + a[1]) / (dx + dy),
            ]
        } else {
            [-(a[0] * dx + a[1] * dy) / q, t0, t0, t0]
        };
        inner
            .into_iter()
            .filter(|t| t.is_finite())
            .map(|t| t.clamp(t0, t1))
            .chain([t0, t1])
            .map(|t| self.margin(a[0] + t * dx, a[1] + t * dy))
            .fold(f64::NEG_INFINITY, f64::max)
    }
}

/// 線分 a → b（部品の座標）の、壁 `bore` までの余裕（負なら [`super::segment_clipped`] が切る）。穴の中を通る分と外形の外を
/// 通る分の大きい方。壁の z の範囲を通らなければ None
fn wall_margin(a: V3, b: V3, bore: &Bore, outline: &Outline) -> Option<f64> {
    if bore.radius <= 0.0 {
        let (z0, z1) = (bore.z0 + CLOSED_TOL, bore.z1 - CLOSED_TOL);
        let (t0, t1) = z_part(a, b, z0, z1)?;
        if !outline.half.is_finite() {
            // 外形の分からない閉じた壁はどこでも切る（縁が無いので大きさに意味は無い）
            return solid_range(a, b, z0, z1, outline).map(|_| -1.0);
        }
        return Some(-outline.deepest(a, b, t0, t1));
    }
    let (t0, t1) = z_part(a, b, bore.z0.min(bore.z1), bore.z0.max(bore.z1))?;
    let dz = (b[2] - a[2]).abs();
    if dz > CLOSED_TOL && (t1 - t0) * dz <= CLOSED_TOL && (bore.z1 - bore.z0).abs() > CLOSED_TOL {
        return None;
    }
    let r = |t: f64| (a[0] + t * (b[0] - a[0])).hypot(a[1] + t * (b[1] - a[1]));
    let hole = bore.radius - r(t0).max(r(t1));
    let body = Outline {
        half: outline.half.max(bore.radius * THIN_WALL),
        ..*outline
    };
    Some(if body.half.is_finite() {
        hole.max(-body.deepest(a, b, t0, t1))
    } else {
        hole
    })
}

#[cfg(test)]
mod tests {
    use super::super::segment_clipped;
    use super::*;

    /// 余裕の符号は、追跡が光線を切る判定と同じ（丸・角の外形、外形なし、閉じた壁、斜めの線分）
    #[test]
    fn margin_sign_matches_the_clip() {
        let mut u = 0x9e37_79b9_7f4a_7c15u64;
        let mut rnd = |lo: f64, hi: f64| {
            u ^= u << 13;
            u ^= u >> 7;
            u ^= u << 17;
            lo + (hi - lo) * (u >> 11) as f64 / (1u64 << 53) as f64
        };
        let (mut cut, mut open, mut miss) = (0, 0, 0);
        for i in 0..40_000 {
            let bore = Bore {
                z0: 0.0,
                z1: if i % 5 == 0 { 0.0 } else { 3.0 },
                radius: if i % 7 == 1 { 0.0 } else { 2.0 },
            };
            let outline = Outline {
                half: [5.0, f64::INFINITY, 1.0][i % 3],
                square: i % 2 == 0,
            };
            let a = [rnd(-8.0, 8.0), rnd(-8.0, 8.0), rnd(-4.0, 4.0)];
            let b = [rnd(-8.0, 8.0), rnd(-8.0, 8.0), rnd(-4.0, 8.0)];
            let hit = segment_clipped(a, b, &bore, &outline);
            match wall_margin(a, b, &bore, &outline) {
                Some(m) if m.abs() < 1e-9 => {}
                Some(m) => {
                    assert_eq!(m < 0.0, hit, "{a:?} {b:?} {bore:?} {outline:?} {m}");
                    if hit {
                        cut += 1;
                    } else {
                        open += 1;
                    }
                }
                None => {
                    assert!(!hit, "{a:?} {b:?} {bore:?} {outline:?}");
                    miss += 1;
                }
            }
        }
        assert!(
            cut > 1000 && open > 1000 && miss > 1000,
            "{cut} {open} {miss}"
        );
    }
}
