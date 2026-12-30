//! 部品が保持する素子のある範囲（[`Landing`]）。面は計算では素子の外まで広がっているので、部品の外形の外を通って素子の無い所で
//! 反射・屈折した光線を、保持径で切る
use super::{MechPart, Outline};
use crate::batch::lanes::Lanes;
use crate::math::{add, col, dot, mtv, norm, scale, sub, M3, V3};
use crate::surface::{Aperture, SurfType, Surface};
use crate::system::System;

/// 部品が保持する素子の面の、素子のある範囲。壁は外形までなので、外形の外を通ってこの範囲の外で面に当たる光線は、素子の無い
/// 所に来ている（半径を書いていない面とミラーには、玉の縁の浮動開口が付かない）
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq)]
pub struct Landing {
    /// 素子の面
    pub surface: usize,
    /// 部品の番号
    pub part: usize,
    /// 大域座標の点 p から範囲の座標の x・y への式 `dot(u, p) - at`（光線ごとに解くので、組むときに 1 つにまとめる）
    u: [V3; 2],
    at: [f64; 2],
    body: Outline,
}

impl Landing {
    /// `o`・`r` は範囲の座標、`center` はその x・y での素子の中心。`slide` は部品の軸に斜めの素子の奥の面で、素子の軸の向き n と、
    /// それに沿って点を戻す面（素子の最初の面）の頂点
    fn new(
        (surface, part): (usize, usize),
        (o, r): (V3, &M3),
        center: [f64; 2],
        body: Outline,
        slide: Option<(V3, V3)>,
    ) -> Self {
        let axes = [col(r, 0), col(r, 1)];
        let mut at = [0, 1].map(|i| dot(axes[i], o) + center[i]);
        let mut u = axes;
        if let Some((n, base)) = slide {
            // p → p + n (n·(base − p))
            for i in 0..2 {
                let c = dot(axes[i], n);
                u[i] = sub(axes[i], scale(n, c));
                at[i] -= c * dot(base, n);
            }
        }
        Landing {
            surface,
            part,
            u,
            at,
            body,
        }
    }

    /// 大域座標の交点 `p` が素子の範囲の外か
    pub fn misses(&self, p: V3) -> bool {
        !self.body.contains(
            dot(self.u[0], p) - self.at[0],
            dot(self.u[1], p) - self.at[1],
        )
    }

    /// 大域座標の交点 `p` から素子の範囲の縁までの余裕 [mm]（中が正）
    pub(super) fn margin(&self, p: V3) -> f64 {
        self.body.margin(
            dot(self.u[0], p) - self.at[0],
            dot(self.u[1], p) - self.at[1],
        )
    }

    /// [`Landing::misses`] を複数の光線でまとめて（同じ式）
    #[cfg_attr(not(debug_assertions), inline(always))]
    pub(crate) fn misses_l<V: Lanes>(&self, p: &[V; 3]) -> V::B {
        let [x, y] = [0, 1].map(|i| {
            let u = &self.u[i];
            p[0] * u[0] + p[1] * u[1] + p[2] * u[2] - self.at[i]
        });
        let half = self.body.half;
        !if self.body.square {
            x.abs().lt(half) & y.abs().lt(half)
        } else {
            (x * x + y * y).lt(half * half)
        }
    }
}

/// 面 `j` が素子の面か: ミラー・媒質の変わる面（`edge`、[`crate::surface::medium_edges`]）・屈折率分布の入口と出口・空気中で働く
/// 薄い素子（理想レンズ・偏光子・コーティングだけの BS など）。何もしない参照の面は素子でない
fn acts(s: &System, edge: &[bool], j: usize) -> bool {
    let grin = |d: &Surface| {
        matches!(
            d.typ(),
            SurfType::Gradium | SurfType::Gradient9 | SurfType::Gradient5
        )
    };
    let d = &s.surfaces[j];
    if d.ignore || d.is_coord_break() {
        return false;
    }
    let before = (0..j)
        .rev()
        .map(|i| &s.surfaces[i])
        .find(|q| !q.is_mirror() && !q.is_coord_break());
    d.is_mirror()
        || edge[j]
        || grin(d)
        || before.is_some_and(grin)
        || matches!(
            d.typ(),
            SurfType::Paraxial
                | SurfType::Jones
                | SurfType::Binary1
                | SurfType::Binary2
                | SurfType::Grating
                | SurfType::User
        )
        || !d.coat.is_empty()
        || d.retarder.is_some()
        || d.density.is_some()
        || d.figure().is_some()
}

/// 開口が素子の端を決めているか（遮蔽とスパイダーは外側を切らない）。面を自動の半径にした浮動開口は、光に合わせて広がるので
/// 端でない
fn bounded(d: &Surface) -> bool {
    match d.ap {
        Aperture::None | Aperture::Obsc { .. } | Aperture::Spider { .. } => false,
        Aperture::Floating { .. } => !d.semi_auto,
        Aperture::Circular { .. } | Aperture::Rect { .. } | Aperture::Ellipse { .. } => true,
    }
}

/// 部品 `parts`（座標系 `frames`、決まらない部品は None）が保持する素子の面（[`acts`]）の範囲（面の順）。範囲は保持径、無ければ
/// 外形（どちらも無い部品は範囲が分からないので入れない）。面に半径（`semi`）の指定があれば、面の接平面で部品の軸と交わる点から
/// 測り、指定の方が大きければそちらを使う。指定が無ければ部品の軸からの距離で見る（斜めの素子は部品の軸の向きに見た範囲）。
/// 斜めの素子の奥の面は、素子の軸に沿って最初の面へ戻した点で見る。端を決める開口のある面（[`bounded`]）は開口が切るので入れない。
/// 順によらず通るプリズムの中の反射面（`mirror_sets`）も、面の延長の上で反射する計算なので入れない（出入りの面の開口が切る）
#[doc(hidden)]
pub fn landings(s: &System, parts: &[MechPart], frames: &[Option<(V3, M3)>]) -> Vec<Landing> {
    let mut out = Vec::new();
    if parts.iter().all(|p| p.holds.is_empty()) {
        return out;
    }
    let edge = crate::surface::medium_edges(&s.surfaces);
    let fr = s.frames();
    for (k, (p, f)) in parts.iter().zip(frames).enumerate() {
        let Some((o, m)) = f else { continue };
        let body = if p.hold_radius > 0.0 {
            Outline {
                half: p.hold_radius,
                square: false,
            }
        } else {
            p.outline()
        };
        if !body.half.is_finite() {
            continue;
        }
        let axis = col(m, 2);
        let mut held: Vec<_> = p
            .holds
            .iter()
            .filter(|&&j| j < s.surfaces.len() && acts(s, &edge, j))
            .filter_map(|&j| Some((j, fr.surf.get(j).copied().flatten()?)))
            .collect();
        held.sort_by_key(|h| h.0);
        held.dedup_by_key(|h| h.0);
        for (i, &(j, g)) in held.iter().enumerate() {
            let d = &s.surfaces[j];
            // 裏面鏡・プリズムの中の反射（前の媒質が空気でない）
            let inner = d.is_mirror() && edge[j];
            if bounded(d) || (inner && s.mirror_sets.iter().any(|q| q.contains(&j))) {
                continue;
            }
            // 同じ素子の最初の面: 法線がほぼ同じで、頂点がその法線の上に並ぶ面（無ければこの面）
            let (n, base) = held[..i]
                .iter()
                .map(|(_, b)| (col(&b.r, 2), b.o))
                .find(|&(n, o)| {
                    let v = sub(g.o, o);
                    dot(n, col(&g.r, 2)).abs() > 0.9 && norm(sub(v, scale(n, dot(v, n)))) < 1e-6
                })
                .unwrap_or((col(&g.r, 2), g.o));
            let slide = (dot(n, axis).abs() < 1.0 - 1e-9 && dot(sub(g.o, base), n).abs() > 1e-9)
                .then_some((n, base));
            let tilt = dot(axis, n);
            let fixed = !d.semi_auto && d.semi > 0.0 && tilt.abs() > 1e-6;
            out.push(if fixed {
                // 部品の軸と素子の最初の面の接平面の交わる点を、素子の軸に沿ってこの面へ移した所が中心
                let c = add(*o, scale(axis, dot(sub(base, *o), n) / tilt));
                let q = mtv(&g.r, sub(c, g.o));
                let rim = if body.square {
                    body.half * std::f64::consts::SQRT_2
                } else {
                    body.half
                };
                let nl = mtv(&g.r, n);
                let center = [q[0] - q[2] / nl[2] * nl[0], q[1] - q[2] / nl[2] * nl[1]];
                let disc = Outline {
                    half: rim.max(d.semi * (1.0 + 1e-9)),
                    square: false,
                };
                Landing::new((j, k), (g.o, &g.r), center, disc, None)
            } else {
                Landing::new((j, k), (*o, m), [0.0; 2], body, slide)
            });
        }
    }
    out.sort_by_key(|l| (l.surface, l.part));
    out
}

/// 面 `j` の [`Landing`]（`lands` は面の順）
pub(crate) fn landings_at(lands: &[Landing], j: usize) -> &[Landing] {
    let a = lands.partition_point(|l| l.surface < j);
    let n = lands[a..].iter().take_while(|l| l.surface == j).count();
    &lands[a..a + n]
}
