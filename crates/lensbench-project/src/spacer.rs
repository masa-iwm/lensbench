//! 間隔環で空気の厚さを決める（[`MechPlacement::gap`]）: 環が前後の面に当たる半径（環の内径の半分）でのコバ厚が
//! 環の長さになるように、空気の厚さを系のコバ厚のソルブ（[`SolveKind::Edge`]）で解く。ソルブなので、玉の向き・面の形が
//! 変われば解き直しで追従する。環は `on` を省けば前の面の当たる所に置く

use crate::{Gap, MechPlacement, MechSpec};
use lensbench_core::shape::Shape;
use lensbench_core::solves::{Solve, SolveKind};
use lensbench_core::surface::Surface;
use lensbench_core::System;

/// 空気を決める間隔環（[`apply`] の結果、[`crate::expand::place_mechanics`] が使う）
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spacer {
    /// `mechanics` の番号
    pub item: usize,
    /// 厚さを決める面（空気が入る面。環はこの面と次の面に当たる）
    pub surf: usize,
    /// 当たる半径 [mm]（環の内径の半分）
    pub radius: f64,
}

/// 環の当たる半径と長さ: (半径, 長さ)。長さは寸法の `length`（0 なら穴の z の範囲）
pub(crate) fn ring_size(spec: &MechSpec) -> Option<(f64, f64)> {
    let d = spec
        .bores
        .iter()
        .map(|b| b.diameter)
        .fold(f64::INFINITY, f64::min);
    let len = if spec.length > 0.0 {
        spec.length
    } else {
        let z0 = spec
            .bores
            .iter()
            .map(|b| b.z0)
            .fold(f64::INFINITY, f64::min);
        let z1 = spec
            .bores
            .iter()
            .map(|b| b.z1)
            .fold(f64::NEG_INFINITY, f64::max);
        z1 - z0
    };
    (d.is_finite() && d > 0.0 && len.is_finite() && len > 0.0).then_some((d / 2.0, len))
}

/// 頂点のまわりの半径 r の輪に、平らな縁が面の前（`back` なら後ろ）から当たる所の矢高 [mm]: 輪の上の矢高の最小
/// （後ろからは最大）。形は面の項を全部入れた [`Shape::sag`] で、回転対称な形は 1 点、ほかは輪を 2° ごとに見る
/// （x・y の軸の上を含む。半径 1/cx の違いだけの面なら厳密）。輪のどこにも面が無ければ NaN
pub(crate) fn contact_sag(d: &Surface, r: f64, back: bool) -> f64 {
    const N: usize = 180;
    // 座に当たる所は設計の形で（面の誤差は入れない）
    let shape = d.nominal();
    let round = matches!(
        shape,
        Shape::Plane | Shape::Conic { .. } | Shape::EvenAsphere(_) | Shape::OddAsphere { .. }
    );
    if round || r == 0.0 {
        return shape.sag(0.0, r).0;
    }
    // 四半分ずつ 90° 回して作り、軸の上の点の座標をちょうど (±r, 0)・(0, ±r) にする
    (0..N / 4)
        .flat_map(|i| {
            let (s, c) = (std::f64::consts::TAU * i as f64 / N as f64).sin_cos();
            let (x, y) = (r * c, r * s);
            [(x, y), (-y, x), (-x, -y), (y, -x)]
        })
        .map(|(x, y)| shape.sag(x, y).0)
        .filter(|z| z.is_finite())
        .reduce(if back { f64::max } else { f64::min })
        .unwrap_or(f64::NAN)
}

/// 座に当たる面の矢高 [mm]（面の頂点から光の進む向き）。座の縁は、座の前（`back` なら後ろ）で座に接する素子より細い穴の
/// 半径から素子の縁（機械半径）までの輪で、面はその輪のどこかで座に当たる: 前の面は輪の上の矢高の最小（凸なら穴の縁、
/// 凹なら素子の縁）、後ろの面は最大のところ。座に接する細い穴が無ければ（止め輪の裏・枠の端）、面の全体が座を越えない
/// ように置く（凸は頂点、凹は縁が座）
pub(crate) fn seat_sag(d: &Surface, spec: &MechSpec, seat: f64, back: bool) -> f64 {
    let edge = d.mech_semi.unwrap_or(d.semi);
    if !(edge.is_finite() && edge > 0.0) {
        return 0.0;
    }
    let hole = spec
        .bores
        .iter()
        .filter(|b| {
            let z = if back { b.z0 } else { b.z1 };
            (z - seat).abs() < 1e-6 && b.diameter < 2.0 * edge
        })
        .map(|b| 0.5 * b.diameter)
        .reduce(f64::min)
        .unwrap_or(0.0);
    const N: usize = 16;
    let sags = (0..=N)
        .map(|i| contact_sag(d, hole + (edge - hole) * i as f64 / N as f64, back))
        .filter(|z| z.is_finite());
    let z = if back {
        sags.fold(f64::NEG_INFINITY, f64::max)
    } else {
        sags.fold(f64::INFINITY, f64::min)
    };
    if z.is_finite() {
        z
    } else {
        0.0
    }
}

/// `gap` のある機構部品について、その空気の厚さをコバ厚のソルブにする。spec は部品 k の寸法（解けなければ誤り）
pub(crate) fn apply(
    s: &mut System,
    ms: &[MechPlacement],
    specs: &dyn Fn(usize) -> lensbench_core::Result<MechSpec>,
    gaps: &[Gap],
    states: &[crate::State],
) -> lensbench_core::Result<Vec<Spacer>> {
    let mut out: Vec<Spacer> = Vec::new();
    for (k, m) in ms.iter().enumerate() {
        let Some(id) = &m.gap else { continue };
        let tag = format!("mechanics {}", k + 1);
        if m.on.is_some() || m.seat || m.after.is_some() {
            return Err(format!(
                "{tag}: gap can't be used with on, seat or after (the spacer is placed in the gap)"
            )
            .into());
        }
        // 環が決める厚さを状態が変えると、ソルブに黙って上書きされる
        if let Some(st) = states.iter().find(|st| {
            st.set.get(id).is_some_and(|m| m.contains_key("t"))
                || st.picks.iter().any(|q| {
                    matches!(&q.to, crate::value_at::ValueAt::Item(i) if i.block == *id && i.item == "t")
                })
        }) {
            return Err(format!(
                "{tag}: state {} changes the thickness of air {id}, which the spacer sets",
                st.name
            )
            .into());
        }
        let hits: Vec<&Gap> = gaps.iter().filter(|g| g.0 == *id).collect();
        let surf = match hits.as_slice() {
            [g] if g.2 > 0.0 => g.1,
            [] => return Err(format!("{tag}: no air block {id} for gap").into()),
            [_] => {
                return Err(
                    format!("{tag}: air {id} is after a mirror (gap needs a forward air)").into(),
                )
            }
            _ => {
                return Err(format!(
                    "{tag}: air {id} is passed twice (gap needs an air passed once)"
                )
                .into())
            }
        };
        if out.iter().any(|x| x.surf == surf) {
            return Err(format!("{tag}: air {id} is set by two spacers").into());
        }
        if surf + 1 >= s.image() {
            return Err(format!(
                "{tag}: air {id} is before the image surface (a spacer goes between two surfaces)"
            )
            .into());
        }
        let (radius, len) = ring_size(&specs(k)?).ok_or_else(|| {
            format!("{tag}: the spacer needs a bore (inner diameter) and a length")
        })?;
        if s.solves.iter().any(|q| q.surf == surf && !q.kind.is_curv())
            || s.pickups
                .iter()
                .any(|p| p.dst == surf && p.what == lensbench_core::param::Kind::Thick)
        {
            return Err(
                format!("{tag}: the thickness of air {id} already has a solve or pickup").into(),
            );
        }
        s.edit_raw(|rx| {
            rx.solves.push(Solve {
                surf,
                kind: SolveKind::Edge {
                    thickness: len,
                    radius,
                },
            });
            Ok(())
        })?;
        out.push(Spacer {
            item: k,
            surf,
            radius,
        });
    }
    if !out.is_empty() {
        s.resolve_links()?;
    }
    Ok(out)
}

/// 間隔環の注意: 環が当たる半径で面に当たらない（凹面で、外へ行くほど環の側へ出る）・環の内径が面の有効径より小さい
/// （有効径が機械半径より小さく書いてある面だけ）・環の内径が玉の縁の径以上。
/// 自動の半直径を求めた後に呼ぶ
pub(crate) fn notes(
    s: &System,
    sp: &[Spacer],
    specs: &[(usize, MechSpec)],
    names: &dyn Fn(usize) -> String,
) -> Vec<String> {
    let mut w = Vec::new();
    for x in sp {
        let name = names(x.item);
        let outer = specs
            .iter()
            .find(|(k, _)| *k == x.item)
            .map_or(0.0, |(_, m)| m.outer_diameter / 2.0);
        for (j, side) in [(x.surf, 1.0), (x.surf + 1, -1.0)] {
            let d = &s.surfaces[j];
            let semi = d.semi;
            // 有効径は、玉の縁（機械半径）より小さく書いてあるときだけ見る（縁と同じなら有効径は分からないので、光を
            // 切るかは mech-check のケラレで見る）
            let clear_known = d.mech_semi.is_some_and(|m| m > semi + 1e-9);
            if clear_known && semi.is_finite() && semi > 0.0 && x.radius < semi - 1e-9 {
                w.push(format!(
                    "spacer {name}: the inner diameter {:.4} is smaller than the clear diameter {:.4} of surface {j}",
                    2.0 * x.radius,
                    2.0 * semi
                ));
            }
            // 環の端より外の面の点が環の側へ出れば、環は内径の縁でなく外で当たる（前の面は z が大きい側、次の面は小さい側）。
            // 面は機械半径（無ければ半直径）まで、環は外径まで
            let edge = d.mech_semi.unwrap_or(semi);
            if edge.is_finite() && edge > 0.0 && x.radius >= edge - 1e-9 {
                w.push(format!(
                    "spacer {name}: the inner diameter {:.4} is not smaller than the edge diameter {:.4} of surface {j} (it doesn't touch the lens)",
                    2.0 * x.radius,
                    2.0 * edge
                ));
                continue;
            }
            let r_out = if outer > 0.0 { outer.min(edge) } else { edge };
            if r_out.is_finite() && r_out > x.radius {
                let z0 = contact_sag(d, x.radius, side > 0.0);
                let z1 = contact_sag(d, r_out, side > 0.0);
                if (z1 - z0) * side > 1e-9 {
                    w.push(format!(
                        "spacer {name}: surface {j} is concave toward the spacer, so the spacer doesn't touch it at the inner edge (the gap is not the solved value)"
                    ));
                }
            }
        }
    }
    w
}

/// 寸法のねじの系列: `thread`（チューブの内側のねじ）、無ければ前の端、後ろの端のねじの名前
pub(crate) fn thread_of(spec: &MechSpec) -> Option<String> {
    std::iter::once(spec.thread.as_str())
        .chain(spec.front_thread.iter().map(|t| t.thread.as_str()))
        .chain(spec.back_thread.iter().map(|t| t.thread.as_str()))
        .map(str::trim)
        .find(|t| !t.is_empty())
        .map(str::to_string)
}

/// カタログのファイル f の、ねじの系列 thread の間隔環（種類 `spacer`）の品と長さ（[`ring_size`]）。
/// ねじは寸法の端のねじか仕様の `thread` で見る（大文字・小文字は区別しない）。読めなければ空
pub(crate) fn stock(f: &std::path::Path, thread: &str) -> Vec<lensbench_core::mech::SpacerStock> {
    let Ok(cat) = crate::UserCatalog::load_shared(f) else {
        return Vec::new();
    };
    let want = thread.trim().to_uppercase();
    cat.items
        .iter()
        .filter(|(_, it)| it.kind == Some(crate::catalog_spec::ItemKind::Spacer))
        .filter_map(|(name, it)| {
            let spec = it.mech()?;
            let t = thread_of(spec).or_else(|| {
                it.specs
                    .get("thread")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            })?;
            if t.trim().to_uppercase() != want {
                return None;
            }
            let (_, length) = ring_size(spec)?;
            Some(lensbench_core::mech::SpacerStock {
                name: name.clone(),
                length,
            })
        })
        .collect()
}
