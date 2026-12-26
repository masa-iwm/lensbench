//! 相対照度と実効 F ナンバー: 像点に届く光束の、像空間の向きの広がり（射影立体角）から求める
//!
//! 像点 x₀（視野のその波長の主光線が像面に当たる点）に届く光線は、瞳の中を通る光線のうち像面で x₀ に着くもの。瞳の縁の各点 (cos a, sin a) について、x₀ に着くように視野 (hx, hy) をニュートン法で解き、その光線の像空間の
//! 向きの、像面の接平面への成分 (L, M) を集める。縁の (L, M) が囲む面積が射影立体角 Ωp で、像面の照度は
//! 物体の輝度が一様なら Ωp に比例する（輝度は光線に沿って保たれる）。けられ係数は使わず、面の開口でけられる向きは
//! 瞳の半径を縮めて縁を探す（縁が中心から見て星形であること）。
//!
//! 系に瞳のアポダイゼーションがあれば、面積の代わりに、瞳の点の光量の重み A²（振幅 A、[`ApodMap`]）を掛けた積分
//! ∫ A² dΩp を使う（[`weighted`]。像面の照度は届く光の量に比例する。スポットの重みと同じ）。OpticStudio の
//! Relative Illumination・RELI・EFNO は A⁴ に当たる値を出すが、合わせない。
//!
//! 1 つの物体点からの光束の向き（像点はばらつく）で測ると、照度は収差の分だけずれる（照合の系で 3e-3）。

use lensbench_core::error::Result;
use lensbench_core::invalid;
use lensbench_core::math::*;
use lensbench_core::pupil::ApodMap;
use lensbench_core::system::launch::{is_steep, normal_axes};
use lensbench_core::system::{FieldSel, ObjSpec, System};
use lensbench_core::trace::RayOut;

/// 1 本ずつ像面まで追う関数（[`System::ray_tracer`]）
type Tracer<'a> = dyn Fn(V3, V3) -> RayOut + Sync + 'a;

/// 縁の光線を解く系・波長・追う関数
struct Ctx<'a> {
    s: &'a System,
    w: usize,
    tr: &'a Tracer<'a>,
    /// 面の開口でけられた光線も届いたものとする（縁の内側の光線。中の遮蔽は、縁だけを見る一様な瞳と同じく数えない）
    pass: bool,
    /// 視野が 90° の近くのときの、視野の点の座標の取り方（[`Chart`]）
    chart: Option<Chart>,
}

/// 90° の近くの視野のまわりの視野の点の座標。角度の視野は (tan x, tan y, 1) の向きなので、y が 90° では x をいくら変えても
/// 向きが変わらず、像点に着く視野をニュートン法で解けない。主光線の向き d に垂直な 2 軸 u の向きのずれを座標にする
#[derive(Clone, Copy)]
struct Chart {
    h0: (f64, f64),
    d: V3,
    u: [V3; 2],
}

impl Ctx<'_> {
    /// 視野の点 h の物体の指定（[`Chart`] が無ければ正規化視野）
    fn spec(&self, h: (f64, f64)) -> Result<ObjSpec> {
        let Some(c) = &self.chart else {
            return self.s.object_spec(h.0, h.1);
        };
        let t = add(scale(c.u[0], h.0 - c.h0.0), scale(c.u[1], h.1 - c.h0.1));
        Ok(ObjSpec::Dir(normalize(add(c.d, t))))
    }
}

/// 縁の点の数の既定（面積はリチャードソン外挿で 1/n⁴ の誤差、照合の系で 128 と 512 の差が 1e-7 以下）
pub const RIM_POINTS: usize = 128;

/// 届いた光線: 正規化視野 h、正規化瞳座標 p、入射瞳の座標 v（[`System::pupil_ray`]）、絞りの点の v での微分 jac
/// （分からなければ None。[`System::aim_pupil_near`]）
#[derive(Clone, Copy)]
struct Near {
    h: (f64, f64),
    p: [f64; 2],
    v: [f64; 2],
    jac: Option<[f64; 4]>,
}

/// 視野 h・正規化瞳座標 p の光線の入射瞳の座標を、近くの届いた光線 n から、視野と瞳座標を一緒に少しずつ動かして
/// （継続法、各点は [`System::aim_pupil_near`]）解く。1 歩で解けなければ刻みを半分にし、1/16 より小さくなったら None
fn aim_from(
    cx: &Ctx,
    n: &Near,
    h: (f64, f64),
    p: [f64; 2],
) -> Option<([f64; 2], Option<[f64; 4]>)> {
    let lerp = |a: f64, b: f64, t: f64| if t >= 1.0 { b } else { a + t * (b - a) };
    let (mut from, mut v, mut jac) = (cx.spec(n.h).ok()?, n.v, n.jac);
    let (mut t, mut dt) = (0.0f64, 1.0f64);
    while t < 1.0 {
        let tn = if dt >= 1.0 - t { 1.0 } else { t + dt };
        let hn = (lerp(n.h.0, h.0, tn), lerp(n.h.1, h.1, tn));
        let pn = [lerp(n.p[0], p[0], tn), lerp(n.p[1], p[1], tn)];
        let r = cx.spec(hn).ok().and_then(|spec| {
            cx.s.aim_pupil_near(from, v, spec, pn, cx.w, jac)
                .map(|vn| (spec, vn))
        });
        match r {
            Some((spec, (vn, jn))) => {
                (from, v) = (spec, vn);
                jac = jn.iter().all(|x| x.is_finite()).then_some(jn);
                t = tn;
                dt *= 2.0;
            }
            None => {
                dt *= 0.5;
                if dt < 1.0 / 16.0 {
                    return None;
                }
            }
        }
    }
    Some((v, jac))
}

/// 視野 h・正規化瞳座標 p の光線の像面の点 (x, y) と向き（像面の局所座標、けられ係数なし）。止まったか、けられたら None。
///
/// near は続けて追う近くの届いた光線（同じ縁の点のニュートン法・二分法の、1 つ前の届いた光線。初めは主光線）で、
/// そこから視野と瞳座標を少しずつ動かしてエイミングし（[`aim_from`]）、届いたらこの光線にする。超広角の系では
/// 近軸の入射瞳から始めると光線が絞りまで届かず、光線ごとに主光線を軸上から継続法で解き直していた（届かない
/// 探りの点では特に遅く、解けるはずの縁の光線を届かないとすることもあった）。近くの光線からたどれなければ届かない
/// とする。届いた光線は絞りの点 p を通る実光線（収束の幅はエイミングと同じ）。near が無いとき（主光線）は
/// [`System::aim_pupil`] で解く。near は縁の点ごとに持つので、結果はスレッド数によらない
fn ray(
    cx: &Ctx,
    h: (f64, f64),
    p: (f64, f64),
    near: &mut Option<Near>,
) -> Result<Option<(f64, f64, V3)>> {
    let (s, w) = (cx.s, cx.w);
    // 視野の範囲の外（ニュートン法の途中）は届かない光線として扱い、呼ぶ側の二分法に回す
    let Ok(spec) = cx.spec(h) else {
        return Ok(None);
    };
    let q = [p.0, p.1];
    let v = match *near {
        Some(n) => aim_from(cx, &n, h, q),
        None => s.aim_pupil(spec, q, w).map(|v| (v, None)),
    };
    let Some((v, jac)) = v else {
        return Ok(None);
    };
    let (p0, k0) = s.pupil_ray(spec, v);
    let r = (cx.tr)(p0, k0);
    if r.status.surf().is_some() || (r.vig != 0 && !cx.pass) || !r.xyz[0].is_finite() {
        return Ok(None);
    }
    *near = Some(Near { h, p: q, v, jac });
    Ok(Some((r.xyz[0], r.xyz[1], r.lmn)))
}

/// 瞳の点 p を通って像点 x0 に着く光線の向き（視野を h から解く）。解けない・けられたら None
///
/// ニュートン法の 1 歩が届かない光線（全反射・開口・視野の外）に入ったら、歩幅を半分にして戻る（届く光線の範囲の縁の
/// 近くでは、解があっても全幅の 1 歩が外へ出る。そこで止めると、届く縁の光線をけられたものと見て縁を内側に取っていた）。
/// 微分の刻みの先が届かなければ逆向きの刻みで差分を取る。
///
/// start が [`Start::Far`] でなければ、誤差が丸めの大きさ（1e-9）で縮まなくなった点も着いたものとする。近くの解けた
/// 光線から少し動かす継続法・二分法でだけ使う: 主光線から縁へ 1 歩で跳ぶと、同じ像点に着く別の枝の解（二回通過の系で
/// 視野が何十倍も外れた光線）に入ることがあり、そこは条件が悪くて丸めで止まる（そのまま受け入れて相対照度が 1 点だけ
/// 0.7 % 跳ねた）
fn ray_to(
    cx: &Ctx,
    x0: (f64, f64),
    h: &mut (f64, f64),
    p: (f64, f64),
    near: &mut Option<Near>,
    start: Start,
) -> Result<Option<V3>> {
    // 正規化視野の刻み（像面の位置の視野での微分）
    const D: f64 = 1e-6;
    let tol = 1e-13 * (1.0 + x0.0.abs().max(x0.1.abs()));
    // 収束しなくても、誤差がこれ以内で縮まなくなったら（丸めとエイミングの残差の大きさ）着いたものとする
    let accept = 1e-9 * (1.0 + x0.0.abs().max(x0.1.abs()));
    let floor = STALL_FLOOR * (1.0 + x0.0.abs().max(x0.1.abs()));
    let Some(mut r) = ray(cx, *h, p, near)? else {
        return Ok(None);
    };
    // 今までで誤差の最も小さい点（誤差、視野、向き）
    let mut best: Option<(f64, (f64, f64), V3)> = None;
    let mut mark: Option<(f64, usize)> = None;
    for it in 0..40 {
        let e = (r.0 - x0.0, r.1 - x0.1);
        let ne = e.0.abs().max(e.1.abs());
        if ne < tol {
            return Ok(Some(r.2));
        }
        // 前の誤差の半分まで縮まなかった: 誤差が丸めの大きさで止まった（以前は tol に届くまで上限の 40 回回して
        // 届かない光線としていた。超広角の系の縁の光線の多くがそうで、相対照度の縁の探索の大半の時間だった）
        if let Some((nb, hb, kb)) = best.filter(|_| start != Start::Far) {
            if !(ne <= 0.5 * nb) && nb.min(ne) <= accept {
                if ne < nb {
                    return Ok(Some(r.2));
                }
                *h = hb;
                return Ok(Some(kb));
            }
        }
        if best.is_none_or(|b| ne < b.0) {
            best = Some((ne, *h, r.2));
        }
        // 誤差の最小が小さく（floor 以下）なってから STALL 回続けて半分に縮まない: 解が無いとする（像点に届く範囲の
        // 折り返しの外。誤差は折り返しまでの距離で止まって上下する。以前は上限の 40 回まで回し、折り返しの系の
        // 相対照度の追跡の 7 割がそれだった）。誤差の大きいうち（主光線から縁へ跳んだ直後）は、上下しながら十数回の
        // 後に収束する本物の解があるので止めない
        if mark.is_none_or(|(m, _)| ne < 0.5 * m) {
            mark = Some((ne, it));
        } else if mark.is_some_and(|(m, i)| m <= floor && it - i >= STALL) {
            return Ok(None);
        }
        // 前進差分、届かなければ後退差分
        let mut col = |dh: (f64, f64)| -> Result<Option<(f64, f64)>> {
            for sgn in [1.0, -1.0] {
                if let Some(q) = ray(cx, (h.0 + sgn * dh.0, h.1 + sgn * dh.1), p, near)? {
                    return Ok(Some(((q.0 - r.0) / (sgn * D), (q.1 - r.1) / (sgn * D))));
                }
            }
            Ok(None)
        };
        let (Some(jx), Some(jy)) = (col((D, 0.0))?, col((0.0, D))?) else {
            return Ok(None);
        };
        let j = [[jx.0, jy.0], [jx.1, jy.1]];
        let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
        if det == 0.0 || !det.is_finite() {
            return Ok(None);
        }
        let dh = (
            (j[1][1] * e.0 - j[0][1] * e.1) / det,
            (-j[1][0] * e.0 + j[0][0] * e.1) / det,
        );
        if dh.0.abs().max(dh.1.abs()) < 1e-15 {
            return Ok(Some(r.2));
        }
        // 届く光線に着くまで歩幅を半分に（像面での誤差が減らなくても、届く所で次の 1 歩を取り直す）
        let mut t = 1.0;
        let next = loop {
            let hn = (h.0 - t * dh.0, h.1 - t * dh.1);
            if let Some(q) = ray(cx, hn, p, near)? {
                break Some((hn, q));
            }
            t *= 0.5;
            if t < start.min_step() {
                break None;
            }
        };
        let Some((hn, q)) = next else {
            return Ok(None);
        };
        *h = hn;
        r = q;
    }
    Ok(None)
}

/// 像点 x0 に届く光束の、瞳の向き a の縁の光線の向き（けられたら瞳の半径を縮めて境目を探す）
///
/// 縁（半径 1）で解けなければ、中心（主光線）から半径を少しずつ広げて解き続け（継続法: 1 つ前に解けた半径の視野と
/// 光線から始める。解ければ刻みを 2 倍、解けなければ半分）、刻みが [`RIM_STEP_MIN`] より小さくなった所を境目として、
/// その先の 1 刻みの中を二分法で詰める。像面が焦点から大きく外れた系（二回通過で像面が瞳の近くにある系など）では、
/// 縁の光線を像点に着けるには視野を何倍も動かす必要があり、中心から 1 歩で跳ぶとニュートン法が収束しないことがある。
/// 前は解けなかった最初の半径を境目と決めていたので、けられの無い系でも縁を内側に取り、相対照度が所々 0.2〜3 % 落ちた
///
/// 返すのは解けた縁の光線と、縁の半径（けられなければ 1）
fn rim_dir(cx: &Ctx, x0: (f64, f64), h0: (f64, f64), c0: Near, a: f64) -> Result<(Solved, f64)> {
    let (c, sn) = (a.cos(), a.sin());
    let mut h = h0;
    // 近くの届いた光線（[`ray`]）。初めは主光線、継続法・二分法では届いた半径の下端の光線から
    let mut near = Some(c0);
    if let Some(k) = ray_to(cx, x0, &mut h, (c, sn), &mut near, Start::Far)? {
        return Ok(((k, h, near.expect("届いた光線")), 1.0));
    }
    let mut best = None;
    let (mut lo, mut hl, mut near_lo) = (0.0, h0, c0);
    let try_at = |m: f64, hl, near_lo, start| solve_at(cx, x0, (m * c, m * sn), hl, near_lo, start);
    let mut step: f64 = 0.25;
    while lo < 1.0 && step >= RIM_STEP_MIN {
        let m = (lo + step).min(1.0);
        match try_at(m, hl, near_lo, Start::Step)? {
            Some((k, hm, nm)) => {
                (lo, hl, near_lo, best) = (m, hm, nm, Some((k, hm, nm)));
                step *= 2.0;
            }
            None => step *= 0.5,
        }
    }
    if lo < 1.0 {
        // 境目は lo と lo + 2·step（最後に解けなかった刻み）の間。二分法で詰める
        let mut hi = (lo + 2.0 * step).min(1.0);
        while hi - lo > RIM_TOL {
            let m = 0.5 * (lo + hi);
            match try_at(m, hl, near_lo, Start::Bisect)? {
                Some((k, hm, nm)) => (lo, hl, near_lo, best) = (m, hm, nm, Some((k, hm, nm))),
                None => hi = m,
            }
        }
    }
    match best {
        Some(k) => Ok((k, lo)),
        None => invalid!(
            "no ray of the field reaches its image point through the pupil (direction {a:.3} rad)"
        ),
    }
}

/// 解けた光線（視野 h、届いた光線 near）から、瞳の点 p を通って像点 x0 に着く光線を解く
fn solve_at(
    cx: &Ctx,
    x0: (f64, f64),
    p: (f64, f64),
    mut h: (f64, f64),
    near: Near,
    start: Start,
) -> Result<Option<Solved>> {
    let mut near = Some(near);
    Ok(ray_to(cx, x0, &mut h, p, &mut near, start)?.map(|k| (k, h, near.expect("届いた光線"))))
}

/// 瞳の向き a の、縁より内側の半径 rs（昇順）を通って像点 x0 に着く光線の向き。1 つ内側の解けた光線から外へ順に解く。
/// 解けなければ、主光線・縁の光線から 1 歩で跳び（面の形の段などで像点への着き方が途中で跳ぶと、内側から続けて
/// 進めない）、それでも解けなければ間を半分ずつに刻む。
///
/// 段のすぐ近くでは、どの視野の光線も像点に着かない瞳の点がある（光が来ない隙間）。そこは両隣の解けた向きの間を
/// 半径で直線につなぐ（縁の面積の中での取り分が、隣の点の重みになるだけ）。1/4 を超える点が解けなければ誤り
fn inner_dirs(
    cx: &Ctx,
    x0: (f64, f64),
    center: Solved,
    (rim, rim_r): (Solved, f64),
    a: f64,
    rs: &[f64],
) -> Result<Vec<V3>> {
    let (c, sn) = (a.cos(), a.sin());
    let at = |m: f64, from: Solved, start| solve_at(cx, x0, (m * c, m * sn), from.1, from.2, start);
    let (mut lo, mut last) = (0.0, center);
    let mut out: Vec<Option<V3>> = Vec::with_capacity(rs.len());
    for &target in rs {
        let mut hit = at(target, last, Start::Step)?;
        for from in [center, rim] {
            if hit.is_none() {
                hit = at(target, from, Start::Far)?;
            }
        }
        let mut step = 0.5 * (target - lo);
        while hit.is_none() && step >= RIM_STEP_MIN {
            let m = (lo + step).min(target);
            match at(m, last, Start::Step)? {
                Some(k) => {
                    (lo, last) = (m, k);
                    if m == target {
                        hit = Some(k);
                    }
                }
                None => step *= 0.5,
            }
        }
        if let Some(k) = hit {
            (lo, last) = (target, k);
        }
        out.push(hit.map(|k| k.0));
    }
    let missing = out.iter().filter(|k| k.is_none()).count();
    if 4 * missing > rs.len() {
        invalid!(
            "{missing} of {} rays inside the pupil (direction {a:.3} rad) can't be solved to reach the image point, so the illumination can't be weighted by the apodization",
            rs.len()
        );
    }
    // 解けた点 [中心, …, 縁] の間を直線でつなぐ
    let known: Vec<(f64, V3)> = std::iter::once((0.0, center.0))
        .chain(rs.iter().zip(&out).filter_map(|(&r, k)| k.map(|k| (r, k))))
        .chain([(rim_r, rim.0)])
        .collect();
    Ok(rs
        .iter()
        .zip(&out)
        .map(|(&r, k)| {
            k.unwrap_or_else(|| {
                let i = known.partition_point(|q| q.0 < r);
                let ((r0, a), (r1, b)) = (known[i - 1], known[i]);
                let f = (r - r0) / (r1 - r0);
                std::array::from_fn(|x| a[x] + f * (b[x] - a[x]))
            })
        })
        .collect())
}

/// アポダイゼーションのある瞳の、縁までの半径を 1 とした動径 t の求積（[0, 1] のガウス・ルジャンドル）と、点での微分
struct Radial {
    t: Vec<f64>,
    w: Vec<f64>,
    /// 点 j での t の微分を、値の並び [中心, t の点…, 縁] の重みで表したもの（全部の点を通る多項式の微分）
    d: Vec<Vec<f64>>,
}

impl Radial {
    /// 重み A² の求積が足りる点の数を、光線を追わずに瞳の面積の積分 ∫ A² t dt で選ぶ
    fn new(ap: &ApodMap) -> Radial {
        const MAX: usize = 64;
        let probe = |n: usize| -> Vec<f64> {
            let (x, w) = lensbench_core::opd::gauss_legendre(n);
            (0..8)
                .map(|k| {
                    let (sn, c) = (k as f64 * std::f64::consts::FRAC_PI_4).sin_cos();
                    x.iter()
                        .zip(&w)
                        .map(|(&x, &w)| {
                            let t = 0.5 * (x + 1.0);
                            w * t * ap.amp(t * c, t * sn).powi(2)
                        })
                        .sum()
                })
                .collect()
        };
        let full = probe(MAX);
        let n = [8, 12, 16, 24, 32, 48]
            .into_iter()
            .find(|&n| {
                probe(n)
                    .iter()
                    .zip(&full)
                    .all(|(a, b)| (a - b).abs() <= 1e-8 * b)
            })
            .unwrap_or(MAX);
        let (x, w) = lensbench_core::opd::gauss_legendre(n);
        let t: Vec<f64> = x.iter().map(|x| 0.5 * (x + 1.0)).collect();
        let w = w.iter().map(|w| 0.5 * w).collect();
        let nodes: Vec<f64> = std::iter::once(0.0)
            .chain(t.iter().copied())
            .chain([1.0])
            .collect();
        // 重心形の重み（ラグランジュ補間の微分の行列）
        let b: Vec<f64> = (0..nodes.len())
            .map(|i| {
                (0..nodes.len())
                    .filter(|&k| k != i)
                    .map(|k| 0.25 / (nodes[i] - nodes[k]))
                    .product()
            })
            .collect();
        let d = (1..=n)
            .map(|j| {
                let mut row: Vec<f64> = (0..nodes.len())
                    .map(|i| {
                        if i == j {
                            0.0
                        } else {
                            b[i] / b[j] / (nodes[j] - nodes[i])
                        }
                    })
                    .collect();
                row[j] = -row.iter().sum::<f64>();
                row
            })
            .collect();
        Radial { t, w, d }
    }
}

/// 瞳の向き 1 本の、求積の点ごとの (向きの動径の微分 ∂u/∂t, 向き u, 光量の重み A²)
type Spoke = Vec<([f64; 2], [f64; 2], f64)>;

/// 重み付きの射影立体角 ∫ A² dΩp = ∫∫ A² (∂u/∂t × ∂u/∂a) dt da（u は接平面の向き (L, M)）。瞳の向き a の微分は両隣の
/// 差にする。A が 1 なら、縁の点の多角形の面積と同じ値になる（多角形の面積の t の微分がこの和）
fn weighted(q: &Radial, spokes: &[Spoke], step: usize) -> f64 {
    let m = spokes.len() / step;
    let mut s = 0.0;
    for i in 0..m {
        let (here, next, prev) = (
            &spokes[i * step],
            &spokes[(i + 1) % m * step],
            &spokes[(i + m - 1) % m * step],
        );
        for (j, w) in q.w.iter().enumerate() {
            let (ut, _, a2) = here[j];
            let (n, p) = (next[j].1, prev[j].1);
            s += w * a2 * 0.5 * (ut[0] * (n[1] - p[1]) - ut[1] * (n[0] - p[0]));
        }
    }
    s.abs()
}

/// [`ray_to`] の始めの点
#[derive(Clone, Copy, PartialEq)]
enum Start {
    /// 主光線から縁へ 1 歩で跳ぶ
    Far,
    /// 継続法: 解けた半径から刻み（1/1024 以上）先へ
    Step,
    /// 二分法: 解けた半径からすぐ近く（境目の区間の中）へ
    Bisect,
}

impl Start {
    /// ニュートン法の 1 歩が届かない光線に入ったとき、歩幅を半分にして戻る下限。二分法では戻らず、届かないとする:
    /// 境目のすぐ近くでは、全幅の 1 歩が届かなければ解もほぼ必ず境目の外にある（戻って探すと 1 回 8 本追い、
    /// 超広角の系の相対照度の追跡の 6 割がそれだった。戻らなくても値の差は W2 で 5e-8、縁の点の数による誤差より小さい）
    fn min_step(self) -> f64 {
        match self {
            Start::Bisect => 1.0,
            _ => 1.0 / 256.0,
        }
    }
}

/// [`rim_dir`] で解けた縁の光線: 像空間の向き、そのときの視野、届いた光線
type Solved = (V3, (f64, f64), Near);

/// [`ray_to`] のニュートン法で、誤差の最小が半分に縮まないまま続いたら解が無いとする回数（誤差が
/// [`STALL_FLOOR`] 以下になってから。収束する点はそこから 1 回ごとにおよそ半分以下に縮む）
const STALL: usize = 8;

/// [`STALL`] で打ち切る誤差の大きさ（像面の位置の、1 + |x0| に対する比）
const STALL_FLOOR: f64 = 1e-2;

/// [`rim_dir`] の二分法で境目を詰める幅（正規化瞳の半径。面積の誤差はこの程度の比で、縁の点の数による誤差
/// （照合の系で 1e-7）より十分小さい。以前は 30 回で 1e-12 まで詰めていた）
const RIM_TOL: f64 = 1e-10;

/// [`rim_dir`] の継続法の半径の刻みの下限（これより小さい刻みでも解けなければ、そこをけられの境目とする）
const RIM_STEP_MIN: f64 = 1.0 / 1024.0;

/// 視野 field の波長 w の主光線が像面に当たる点に届く光束の射影立体角 Ωp に、像空間の屈折率の 2 乗をかけたもの
/// （光学的な方向余弦 n′L・n′M の面積）。アポダイゼーションがあれば、瞳の点の光量の重み A²（瞳の中心で 1）を掛けた積分。n は縁の点の数（偶数、8 以上）
pub fn exit_cone(s: &System, field: FieldSel, w: usize, n: usize) -> Result<f64> {
    if s.afocal {
        invalid!("the illumination of an afocal image space is not supported");
    }
    if n < 8 || !n.is_multiple_of(2) {
        invalid!("the number of rim points must be even and 8 or more ({n})");
    }
    if w >= s.wavelengths.len() {
        invalid!("wavelength {w} (of {})", s.wavelengths.len());
    }
    let h0 = s.field_sel_norm(field, w)?;
    let tr = s.ray_tracer(w);
    let mut v0 = None;
    let chart = match s.object_spec(h0.0, h0.1)? {
        spec @ ObjSpec::Dir(d) if is_steep(spec) => Some(Chart {
            h0,
            d,
            u: normal_axes(d),
        }),
        _ => None,
    };
    let cx = Ctx {
        s,
        w,
        tr: &tr,
        pass: false,
        chart,
    };
    let inner = Ctx { pass: true, ..cx };
    let Some(c) = ray(&cx, h0, (0.0, 0.0), &mut v0)? else {
        // 止まったのか、開口でけられただけか
        let t = s.try_trace(field, &[0.0], &[0.0], Some(w), None, false)?;
        return Err(lensbench_core::Error::Invalid(
            s.advise_aiming("the chief ray doesn't reach the image", !t.traced(0)),
        )
        .with_code(lensbench_core::error::code::PUPIL_VIGNETTED));
    };
    let v0 = v0.expect("届いた光線の入射瞳の座標");
    let x0 = (c.0, c.1);
    // 像面の x0 での接平面の正規直交基底 e1（x 寄り）・e2
    let img = &s.surfaces[s.image()];
    let (_, zx, zy) = lensbench_core::freeform::sag_xy(img, x0.0, x0.1);
    let (zx, zy) = if zx.is_finite() && zy.is_finite() {
        (zx, zy)
    } else {
        (0.0, 0.0)
    };
    let nrm = normalize([-zx, -zy, 1.0]);
    let e1 = normalize(sub([1.0, 0.0, 0.0], scale(nrm, nrm[0])));
    let e2 = cross(nrm, e1);
    let apod = ApodMap::new(s, field)?;
    let radial = (!apod.is_uniform()).then(|| Radial::new(&apod));
    let plane = |d: V3| [dot(d, e1), dot(d, e2)];
    // 縁の点は独立に解く（並列、結果はスレッド数によらない）
    let ks: Vec<usize> = (0..n).collect();
    let pts = lensbench_core::par::try_map(&ks, |&k| -> Result<((f64, f64), Spoke)> {
        lensbench_core::par::check_cancel()?;
        let a = 2.0 * std::f64::consts::PI * k as f64 / n as f64;
        let (rim_ray, r) = rim_dir(&cx, x0, h0, v0, a)?;
        let rim = plane(rim_ray.0);
        let mut spoke = Spoke::new();
        if let Some(q) = &radial {
            let rs: Vec<f64> = q.t.iter().map(|t| t * r).collect();
            let mut u = vec![plane(c.2)];
            u.extend(
                inner_dirs(&inner, x0, (c.2, h0, v0), (rim_ray, r), a, &rs)?
                    .into_iter()
                    .map(plane),
            );
            u.push(rim);
            for (j, row) in q.d.iter().enumerate() {
                let ut = [0, 1].map(|x| row.iter().zip(&u).map(|(d, u)| d * u[x]).sum());
                let a2 = apod.amp(rs[j] * a.cos(), rs[j] * a.sin()).powi(2);
                spoke.push((ut, u[j + 1], a2));
            }
        }
        Ok(((rim[0], rim[1]), spoke))
    })?;
    let (pts, spokes): (Vec<(f64, f64)>, Vec<Spoke>) = pts.into_iter().unzip();
    let area = |step: usize| -> f64 {
        if let Some(q) = &radial {
            return weighted(q, &spokes, step);
        }
        let m = n / step;
        let mut a = 0.0;
        for i in 0..m {
            let (x0, y0) = pts[i * step];
            let (x1, y1) = pts[((i + 1) % m) * step];
            a += x0 * y1 - x1 * y0;
        }
        (a / 2.0).abs()
    };
    // 多角形の面積の誤差は滑らかな縁で 1/n² の級数なので、半分の点の面積とでリチャードソン外挿
    let a = (4.0 * area(1) - area(2)) / 3.0;
    let ni = s.image_index(w);
    Ok(a * ni * ni)
}

/// 相対照度: 視野 field の像点の照度の、軸上の視野 (0, 0) の像点に対する比（物体の輝度が一様、けられ係数なし）
pub fn relative_illumination(s: &System, field: FieldSel, w: usize, n: usize) -> Result<f64> {
    let a0 = exit_cone(s, FieldSel::Norm(0.0, 0.0), w, n)?;
    let a = exit_cone(s, field, w, n)?;
    Ok(a / a0)
}

/// 実効 F ナンバー 1 / (2 NA)（NA = √(Ωp n′² / π)、[`exit_cone`]）
pub fn effective_fno(s: &System, field: FieldSel, w: usize, n: usize) -> Result<f64> {
    let a = exit_cone(s, field, w, n)?;
    Ok(1.0 / (2.0 * (a / std::f64::consts::PI).sqrt()))
}

/// ケラレ係数を面の開口に置き換えた系（OpticStudio の Relative Illumination・Vignetting Plot の既定 Remove Vignetting Factors、
/// 道具 Replace Vignetting With Apertures と同じ）: ケラレ係数を使った今の半直径（自動の値も）を全部の面で先に読んで固定にし、
/// 前後で媒質が変わる面（[`lensbench_core::surface::medium_edges`]）で開口の無い面に、その半直径の浮動開口を付けてから、
/// 全部の視野のケラレ係数を 0 にする（係数の無い系はそのまま）。OpticStudio 2026 R1.01 の A6 で、既定の RI・Vignetting Plot と差 0。
/// 1 面ずつ固定にすると、前の面の開口で後ろの面の自動の値が縮むので合わない
pub fn replace_vignetting(s: &System) -> Result<System> {
    use lensbench_core::surface::{Aperture, SurfType};
    // ケラレ係数の無い系はそのまま（演算子 RELI と同じ値。自動の半直径を固定すると縁の光線がわずかにけられる）
    let no_vig = s
        .fields
        .iter()
        .all(|f| f.vdx == 0.0 && f.vdy == 0.0 && f.vcx == 0.0 && f.vcy == 0.0 && f.van == 0.0);
    if no_vig {
        return Ok(s.clone());
    }
    let semi: Vec<f64> = s.surfaces.iter().map(|d| d.semi).collect();
    let edge = lensbench_core::surface::medium_edges(&s.surfaces);
    // 絞りの大きさで決める系（Float By Stop Size）の絞りの半直径は瞳そのもの
    let float_stop =
        (s.aperture.0 == lensbench_core::system::ApertureKind::Float).then(|| s.stop());
    let mut t = s.clone();
    t.edit_raw(|rx| {
        let n = rx.surfaces.len();
        for (k, d) in rx.surfaces.iter_mut().enumerate() {
            d.semi = semi[k];
            d.semi_auto = false;
            let inner = k > 0 && k + 1 < n;
            let cb = d.typ() == SurfType::CoordBrk;
            // 半直径を書いていない面（0）には付けない（プロジェクトの展開の浮動開口と同じ）
            let has = semi[k] > 0.0;
            if inner && has && edge[k] && !cb && Some(k) != float_stop && d.ap == Aperture::None {
                d.ap = Aperture::Floating { semi: semi[k] };
            }
        }
        for f in rx.fields.iter_mut() {
            (f.vdx, f.vdy, f.vcx, f.vcy, f.van) = (0.0, 0.0, 0.0, 0.0, 0.0);
        }
        rx.floating_clip = true;
        Ok(())
    })?;
    Ok(t)
}
