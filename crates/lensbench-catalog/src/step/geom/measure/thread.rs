//! 部品の端のねじを読む（[`end_thread`]）。オスは部品の外に出ている円柱だけ（[`exposed`]）

use super::{
    relief_next_to, thread_fits, Ctx, Sol, END_TOL_MM, HOLD_BELOW_MM, MIN_THREAD_MM, SAME_REL,
};

/// ねじの外周を囲む内壁の半径の下限（外周の半径に対する比。メスのねじは山の径の円柱でも描かれる。SM05 で 0.95）
const RING_IN_WALL: f64 = 0.94;

/// 端のねじを探す材料: 止め輪を除いた立体、穴の並び [mm]、外形の幅、z の範囲
pub(super) struct Ends<'a> {
    pub(super) keep: &'a [&'a Sol],
    pub(super) bores: &'a [lensbench_project::BoreSpec],
    pub(super) outer: f64,
    pub(super) z: [f64; 2],
}

/// 立体 `i` の外向きの円柱 `o`（半径、z の範囲）のうち、まわりに別の面が無い（部品の外に出ている）範囲。まわりの面は、
/// 同じ z にあるもっと太い外向きの円柱か、ほかの立体の、円柱を囲む内壁（ねじの山の分だけ細くてもよい）
fn exposed(cx: &Ctx, keep: &[&Sol], i: usize, o: (f64, [f64; 2])) -> Vec<[f64; 2]> {
    let (rmax, eps) = (cx.rmax, cx.eps);
    let covers = keep.iter().enumerate().flat_map(|(j, x)| {
        let outs = x.outs.iter().filter(|p| p.0 > o.0 + SAME_REL * rmax);
        let walls = x
            .walls
            .iter()
            .filter(move |w| j != i && w.0 > RING_IN_WALL * o.0);
        outs.chain(walls).map(|c| c.1)
    });
    let mut left = vec![o.1];
    for c in covers {
        left = left
            .into_iter()
            .flat_map(|z| [[z[0], z[1].min(c[0])], [z[0].max(c[1]), z[1]]])
            .filter(|z| z[1] - z[0] > eps)
            .collect();
    }
    left
}

/// 端 `end`（z）のねじ: 端に接する、ねじの谷の径の外向きの円柱（オス、外径より細い）か内壁（メス）。`front` は前の端
pub(super) fn end_thread(
    cx: &Ctx,
    e: &Ends,
    end: f64,
    front: bool,
) -> Option<lensbench_project::ThreadEnd> {
    let (rmax, eps) = (cx.rmax, cx.eps);
    let relief = |major: f64| relief_next_to(e.bores, major);
    let thread_of = |r: f64, female: bool| thread_fits(cx.sc(2.0 * r), female, &relief);
    // 端から 1 mm 以内（面取りの分）
    let tol = END_TOL_MM / cx.k;
    let dist = |zz: [f64; 2]| (zz[0] - end).abs().min((zz[1] - end).abs());
    let far = |zz: [f64; 2]| (zz[0] - end).abs().max((zz[1] - end).abs());
    // オス: 外径より細い外向きの円柱が端から続く範囲（ねじと逃げ）がねじ込む長さ。まわりに別の面がある所は外に出て
    // いない（付属の止め輪・回るセルの外周、カバーやナットの下のねじ）
    let narrow: Vec<(f64, [f64; 2], bool)> = e
        .keep
        .iter()
        .enumerate()
        .flat_map(|(i, x)| x.outs.iter().map(move |o| (i, *o)))
        .filter(|(_, o)| 2.0 * o.0 < e.outer - SAME_REL * rmax)
        .flat_map(|(i, o)| {
            exposed(cx, e.keep, i, o)
                .into_iter()
                .map(move |z| (o.0, z, z == o.1))
        })
        .collect();
    // 一部だけ外に出ている円柱は、面取りより長く出ているものだけ（ねじの穴から少し出た止め輪を除く）
    if let Some((t, r)) = narrow
        .iter()
        .filter(|o| dist(o.1) <= tol && (o.2 || o.1[1] - o.1[0] > tol))
        .find_map(|o| Some((thread_of(o.0, false)?, o.0)))
    {
        // ねじより太い段（肩・胴）で止まる
        let mut reach = 0.0f64;
        loop {
            let next = narrow
                .iter()
                .filter(|o| o.0 <= r + SAME_REL * rmax)
                .filter(|o| dist(o.1) <= reach + tol && far(o.1) > reach + 1e-9)
                .map(|o| far(o.1))
                .fold(reach, f64::max);
            if next <= reach + 1e-9 {
                break;
            }
            reach = next;
        }
        if cx.sc(reach) < MIN_THREAD_MM {
            return None;
        }
        return Some(lensbench_project::ThreadEnd {
            thread: t.name.to_string(),
            male: true,
            length: cx.sc(reach),
            recess: 0.0,
        });
    }
    // メス: 端から最も近い内壁がねじの径（ケージ板のように、ねじの穴の端が外形の端から引っ込んでいても。
    // 引っ込みは recess）
    // 同じ近さの内壁が複数なら、ねじの径のもの、次に細いもの（面をたどる順によらない）
    // メスのねじの中に入っている別の立体（付属の止め輪など）の内壁は見ない。ねじの端の面取りまでは覆わないので、
    // 長さの半分より多く入っていればよい
    let in_thread = |i: usize, w: &(f64, [f64; 2])| {
        e.keep.iter().enumerate().any(|(j, x)| {
            j != i
                && x.walls.iter().any(|v| {
                    v.0 > w.0
                        && v.1[1].min(w.1[1]) - v.1[0].max(w.1[0]) > 0.5 * (w.1[1] - w.1[0])
                        && thread_of(v.0, true).is_some()
                })
        })
    };
    let walls = e.keep.iter().enumerate();
    let walls = walls.flat_map(|(i, x)| x.walls.iter().filter(move |w| !in_thread(i, w)));
    let nearest = walls.min_by(|a, b| {
        let (da, db) = (dist(a.1), dist(b.1));
        if (da - db).abs() > eps {
            return da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal);
        }
        let ta = thread_of(a.0, true).is_none();
        let tb = thread_of(b.0, true).is_none();
        ta.cmp(&tb)
            .then(a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
    })?;
    let t = thread_of(nearest.0, true)?;
    // 山の径で描いたメスと同じ径の素の穴: 前の端で、手がかりがねじの素子と違い内径の幅にだけ合えば素の穴（奥で保持する枠の前の板）
    let other = |h: f64| t.holds > 0.0 && (h - t.holds).abs() > HOLD_BELOW_MM;
    let plain =
        front && cx.hold.is_some_and(other) && (t.major - cx.sc(2.0 * nearest.0)).abs() > 0.05;
    // ねじの奥: 同じねじの径の内壁が続く範囲（別の立体の短い輪が同じ径の内壁を持っていても、本体の
    // 長い内壁まで。面をたどる順によらない）
    let mut reach = far(nearest.1);
    loop {
        let next = e
            .keep
            .iter()
            .flat_map(|x| x.walls.iter())
            .filter(|w| {
                thread_of(w.0, true).is_some_and(|u| u.name == t.name) && dist(w.1) <= reach + eps
            })
            .map(|w| far(w.1))
            .fold(reach, f64::max);
        if next <= reach + eps {
            break;
        }
        reach = next;
    }
    // ねじの長さは面取りも含める（端から 1 mm 以内の面取りは端まで）
    let total = e.z[1] - e.z[0];
    let start = if dist(nearest.1) <= tol {
        0.0
    } else {
        dist(nearest.1)
    };
    let stop = if total - reach <= tol { total } else { reach };
    (!plain && dist(nearest.1) < 0.5 * total && cx.sc(stop - start) >= MIN_THREAD_MM).then(|| {
        lensbench_project::ThreadEnd {
            thread: t.name.to_string(),
            male: false,
            length: cx.sc(stop - start),
            // 1 mm 以内は面取り（オスの肩は端の面に当たる）
            recess: if dist(nearest.1) <= tol {
                0.0
            } else {
                cx.sc(dist(nearest.1))
            },
        }
    })
}
