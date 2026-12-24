//! 図の形の下ごしらえ（ツールキットに依らない）。
//! - 凸でない多角形（凹面のある玉の断面など）の三角形への分け方（[`triangulate`]）。先頭の点からの扇で
//!   埋めると、両凹・メニスカスの断面では面の外まで塗ってしまう。耳切りで分ける
//! - 折れ線の間引き（[`thin`]）・点が多角形の中か（[`inside`]）

#[cfg(test)]
use crate::geom::v2;
use crate::geom::{Rect2, V2};
use std::sync::Arc;

/// 折れ線のうち矩形 r に入る所。破線の周期 period の倍数の所から始めるので、図を動かしても破線の模様は線の上で動かない
/// （大きく拡大した図の長い線を、見えない所まで破線に切らないため）
pub fn clip_line(pts: &[V2], r: Rect2, period: f32) -> Vec<Vec<V2>> {
    let mut out = Vec::new();
    let mut cur: Vec<V2> = Vec::new();
    // 折れ線の始まりから a までの長さ
    let mut run = 0.0f32;
    for &[a, b] in pts.array_windows::<2>() {
        let d = b - a;
        let len = d.length();
        let (mut t0, mut t1) = (0.0f32, 1.0f32);
        for ax in 0..2 {
            let (lo, hi) = (r.min.at(ax) - a.at(ax), r.max.at(ax) - a.at(ax));
            if d.at(ax) == 0.0 {
                if lo > 0.0 || hi < 0.0 {
                    t1 = -1.0;
                }
                continue;
            }
            let (p, q) = (lo / d.at(ax), hi / d.at(ax));
            t0 = t0.max(p.min(q));
            t1 = t1.min(p.max(q));
        }
        if t0 > 0.0 || t0 > t1 {
            out.push(std::mem::take(&mut cur));
        }
        if t0 <= t1 && len > 0.0 {
            if cur.is_empty() {
                let at = t0 * len;
                let back = ((run + at) % period).min(at);
                cur.push(a + d * ((at - back) / len));
            }
            cur.push(a + d * t1);
        }
        run += len;
    }
    out.push(cur);
    out.retain(|l| l.len() > 1);
    out
}

/// 前のフレームと同じ点の多角形は分け方を覚えておく（耳切りは点の数の 2 乗。数百の要素の図では毎フレームの
/// 3 割近くを占めていた）。覚える数が増えすぎたら（図を動かしている間など）捨てる
pub fn triangulate_cached(poly: &[V2]) -> Arc<Vec<[usize; 3]>> {
    type Memo = std::collections::HashMap<u64, (Vec<V2>, Arc<Vec<[usize; 3]>>)>;
    thread_local! {
        static MEMO: std::cell::RefCell<Memo> = Default::default();
    }
    // 点の座標のビットの FNV-1a（SipHash は数百の多角形で目立った）。点の数も混ぜる
    let mut key = 0xcbf2_9ce4_8422_2325_u64 ^ poly.len() as u64;
    for p in poly {
        for b in [p.x.to_bits(), p.y.to_bits()] {
            key = (key ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    MEMO.with(|m| {
        let mut m = m.borrow_mut();
        // ハッシュが重なったほかの多角形の分け方は使わない（点をビットで比べる。分け方を作るより十分軽い）
        if let Some((pts, t)) = m.get(&key) {
            if same_points(pts, poly) {
                return t.clone();
            }
        }
        if m.len() >= 4096 {
            m.clear();
        }
        let t = Arc::new(triangulate(poly));
        m.insert(key, (poly.to_vec(), t.clone()));
        t
    })
}

/// 点の座標がビットまで同じ（NaN・-0 もハッシュと同じに扱う）
fn same_points(a: &[V2], b: &[V2]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(p, q)| p.x.to_bits() == q.x.to_bits() && p.y.to_bits() == q.y.to_bits())
}

/// 折れ線から、画面で見分けられない点（前後の点を結ぶ線から tol 以内）を除く（Douglas–Peucker）。両端は残す。
/// 面の多い系の光線は面ごとに点を持ち、数百の点がほぼ一直線に 1 画素足らずの間隔で並ぶ。線は点ごとに
/// 三角形に分けて描くので、GPU の無い PC ではその数がそのまま 1 フレームの時間になっていた
pub fn thin(pts: Vec<V2>, tol: f32) -> Vec<V2> {
    let n = pts.len();
    if n < 3 {
        return pts;
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0, n - 1)];
    while let Some((a, b)) = stack.pop() {
        let (pa, d) = (pts[a], pts[b] - pts[a]);
        let len = d.length();
        // 区間の中で線から最も離れた点（両端が重なれば端からの距離）
        let far = (a + 1..b)
            .map(|i| {
                let v = pts[i] - pa;
                let e = if len > 0.0 {
                    (d.x * v.y - d.y * v.x).abs() / len
                } else {
                    v.length()
                };
                (i, e)
            })
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, _)) = far.filter(|&(_, e)| e > tol || e.is_nan()) {
            keep[i] = true;
            stack.push((a, i));
            stack.push((i, b));
        }
    }
    pts.into_iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(p))
        .collect()
}

fn cross(o: V2, a: V2, b: V2) -> f32 {
    (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
}

/// 単純な多角形を三角形（点の番号）に分ける（耳切り）。重なった点・一直線の点は飛ばす。
/// 自分と交わる輪郭などで耳が見つからなくなったら、残りは扇で埋める
pub fn triangulate(poly: &[V2]) -> Vec<[usize; 3]> {
    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    let area2: f32 = (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum();
    // 左回り（面積が正）として扱う
    let sgn = if area2 < 0.0 { -1.0 } else { 1.0 };
    let scale = poly
        .iter()
        .fold(0.0f32, |m, p| m.max(p.x.abs()).max(p.y.abs()))
        .max(1.0);
    let eps = 1e-6 * scale * scale;
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n - 2);
    let mut guard = 0;
    while idx.len() > 3 && guard < 2 * n * n {
        guard += 1;
        let m = idx.len();
        let mut cut = None;
        for i in 0..m {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (poly[ia], poly[ib], poly[ic]);
            let cr = sgn * cross(a, b, c);
            if cr.abs() <= eps {
                // 重なった点・一直線の点は三角形を作らずに外す
                cut = Some((i, None));
                break;
            }
            if cr < 0.0 {
                continue;
            }
            let blocked = idx.iter().any(|&j| {
                if j == ia || j == ib || j == ic {
                    return false;
                }
                let p = poly[j];
                if p == a || p == b || p == c {
                    return false;
                }
                sgn * cross(a, b, p) >= 0.0
                    && sgn * cross(b, c, p) >= 0.0
                    && sgn * cross(c, a, p) >= 0.0
            });
            if !blocked {
                cut = Some((i, Some([ia, ib, ic])));
                break;
            }
        }
        match cut {
            Some((i, tri)) => {
                out.extend(tri);
                idx.remove(i);
            }
            None => break,
        }
    }
    if idx.len() >= 3 {
        for w in 1..idx.len() - 1 {
            let t = [idx[0], idx[w], idx[w + 1]];
            if cross(poly[t[0]], poly[t[1]], poly[t[2]]).abs() > eps {
                out.push(t);
            }
        }
    }
    out
}

/// 点が多角形の中か
pub fn inside(poly: &[V2], p: V2) -> bool {
    let mut c = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            c = !c;
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 両凹の断面（凹面を 2 本の弧に見立てる）: 三角形の重心がどれも断面の中で、面積の和が断面の面積
    #[test]
    fn biconcave_triangles_stay_inside() {
        let arc = |x0: f32, bulge: f32, rev: bool| -> Vec<V2> {
            let mut v: Vec<V2> = (0..=16)
                .map(|i| {
                    let y = -4.0 + 8.0 * i as f32 / 16.0;
                    v2(x0 + bulge * (1.0 - (y / 4.0).powi(2)), y)
                })
                .collect();
            if rev {
                v.reverse();
            }
            v
        };
        // 左の面は右へ、右の面は左へ凹む（中心が薄い）
        let mut poly = arc(0.0, 1.5, false);
        poly.extend(arc(4.0, -1.5, true));
        let tris = triangulate(&poly);
        assert_eq!(tris.len(), poly.len() - 2);
        let area = |a: V2, b: V2, c: V2| cross(a, b, c).abs() / 2.0;
        let mut sum = 0.0;
        for t in &tris {
            let (a, b, c) = (poly[t[0]], poly[t[1]], poly[t[2]]);
            let g = v2((a.x + b.x + c.x) / 3.0, (a.y + b.y + c.y) / 3.0);
            assert!(inside(&poly, g), "{t:?} {g:?}");
            sum += area(a, b, c);
        }
        let n = poly.len();
        let poly_area = (0..n)
            .map(|i| {
                let (a, b) = (poly[i], poly[(i + 1) % n]);
                a.x * b.y - b.x * a.y
            })
            .sum::<f32>()
            .abs()
            / 2.0;
        assert!(
            (sum - poly_area).abs() < 1e-3 * poly_area,
            "{sum} {poly_area}"
        );
    }

    /// 向きが逆・重なった点があっても埋まる
    #[test]
    fn handles_reverse_order_and_duplicates() {
        let mut poly = vec![
            v2(0.0, 0.0),
            v2(0.0, 0.0),
            v2(4.0, 0.0),
            v2(2.0, 1.0),
            v2(4.0, 2.0),
            v2(0.0, 2.0),
        ];
        let a = triangulate(&poly).len();
        poly.reverse();
        let b = triangulate(&poly).len();
        assert_eq!((a, b), (3, 3));
    }

    /// 覚えた分け方は同じ点の多角形にだけ使う（点の数が同じ別の多角形には作り直す）
    #[test]
    fn cache_reuses_only_for_same_points() {
        let a = [(0.0, 0.0), (4.0, 0.0), (2.0, 1.0), (4.0, 2.0), (0.0, 2.0)].map(|(x, y)| v2(x, y));
        let b = [(0.0, 0.0), (4.0, 0.0), (4.0, 2.0), (2.0, 1.0), (0.0, 2.0)].map(|(x, y)| v2(x, y));
        let ta = triangulate_cached(&a);
        assert!(Arc::ptr_eq(&ta, &triangulate_cached(&a)));
        assert_eq!(*triangulate_cached(&b), triangulate(&b));
        assert!(same_points(&a, &a) && !same_points(&a, &b));
    }

    /// 間引き: 一直線に並んだ点は両端だけ、折れた所は残す。tol より外れた点は残す
    #[test]
    fn thin_keeps_only_visible_bends() {
        let mut v: Vec<V2> = (0..=100)
            .map(|i| v2(i as f32, 0.01 * (i % 2) as f32))
            .collect();
        v.extend((1..=50).map(|i| v2(100.0, i as f32)));
        let t = thin(v.clone(), 0.2);
        assert_eq!(t, vec![v[0], v[100], v[150]]);
        let w = vec![v2(0.0, 0.0), v2(5.0, 0.5), v2(10.0, 0.0)];
        assert_eq!(thin(w.clone(), 0.2), w);
        assert_eq!(thin(w[..2].to_vec(), 0.2).len(), 2);
    }

    #[test]
    fn point_in_polygon() {
        let sq = [v2(0.0, 0.0), v2(1.0, 0.0), v2(1.0, 1.0), v2(0.0, 1.0)];
        assert!(inside(&sq, v2(0.5, 0.5)));
        assert!(!inside(&sq, v2(1.5, 0.5)));
    }

    /// 矩形の外へ出た所で切れ、破線の始まりは周期の倍数の所
    #[test]
    fn clipped_lines_keep_the_dash_phase() {
        let r = Rect2::from_min_size(v2(0.0, 0.0), v2(100.0, 100.0));
        let l = clip_line(&[v2(-95.0, 50.0), v2(1.0e6, 50.0)], r, 9.0);
        assert_eq!(l.len(), 1);
        // 始まりから 90 = 9 × 10 の所
        assert!((l[0][0].x + 5.0).abs() < 1e-3, "{l:?}");
        assert!((l[0][1].x - 100.0).abs() < 0.1, "{l:?}");
        // 中で折れて、出て、戻る
        let p = [
            v2(10.0, 10.0),
            v2(50.0, 10.0),
            v2(50.0, 200.0),
            v2(60.0, 200.0),
            v2(60.0, 20.0),
        ];
        let l = clip_line(&p, r, 9.0);
        assert_eq!(l.iter().map(Vec::len).collect::<Vec<_>>(), [3, 2]);
        assert_eq!(l[0], [p[0], p[1], v2(50.0, 100.0)]);
        assert!(clip_line(&[v2(-5.0, -5.0), v2(200.0, -5.0)], r, 9.0).is_empty());
    }
}
