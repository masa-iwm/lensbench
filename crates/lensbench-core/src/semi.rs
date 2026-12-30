//! 自動の半直径: 全視野・全波長の、像面まで届く光線（途中で止まる光線のすぐ隣は除く）が面を通る高さの最大から求める。
//!
//! 瞳の縁だけでなく中も見る。強い非球面・球面収差の大きい所では、瞳の途中の光線のほうが外を通る。
//! - 回転対称な系（Odd Asphere の面も対称とみる）の、ケラレ係数の無い視野: 視野の向きの直径の上の 32 本（軸上は片側 16 本）と、
//!   軸外では瞳の縁の片側の 16 本。絞りから離れた面では、縁の斜めの光線が子午面の光線より外を通ることがある
//! - ほかの視野と、円筒・トロイダル面などのある系: 瞳の全面の 64 本（視野の向きから 22.5° おきに 4 本ずつ）
//!
//! 刻みは縁に近いほど細かい。途中で当たらない・全反射する・エイミングで解けない光線と、その光線から瞳座標で
//! [`MARGIN`] 以内の光線は数えない。全反射などの境のすぐ内側の光線は、像面まで届いても大きく曲がって面の遠くを通り、
//! 光束の大きさを表さない（高次の非球面が大きく外れた先に当たることもある）。境の前後は刻みを 1/9 にして見る。
//! 数える光線の無い視野（波長ごと）は像面まで届く光線を全部数え、像面まで届く光線が 1 本もない面は、その面まで届いた
//! 光線の高さにする。
//! 物体面は有限なら物点の高さ。ケラレ係数をかけた瞳で追う。
//!
//! 固定の開口（円・矩形・楕円・遮蔽・スパイダーと、半直径を固定した面の浮動開口）で切れた光線は、切れた面までは数え、それより
//! 後ろの面では数えない。縁のすぐ内側の光線は実際に通るので、[`MARGIN`] は使わない。
//! - 通る光線の範囲の縁は瞳の途中にもあるので、切れる光線のある視野では途中の向きの光線も見て、縁の前後の刻みを 1/1024 まで細かくする
//! - 矩形・偏心した開口と回転対称でない系、切れる面が 2 つ以上ある系では、開口の角を通る光線も探す
//! - 全部の光線が切れる視野は、切れた面より後ろの面で、瞳の中心（届かなければ一番近い所）の光線だけを数える（像面がその視野を
//!   含むように）。どの視野の光線も届かない面は、開口が無いときの高さにする
//! - 自動の半直径の面の浮動開口（これから決める値）と、機構部品ではけらない
//!
//! OpticStudio の自動（Fast Semi-Diameters がオン）は瞳の縁の 2 本か 8 本だけを見る（光線が止まるときは、像面まで届くまで
//! 瞳座標を 0.05 ずつ内へ下げ、途中の光線の高さも数える）。開口で切れる光線も数える。縁の光線が一番外を通る系では同じ値になる

use crate::surface::{Aperture, SurfType};
use crate::system::{Batch, FieldSel};
use crate::trace::RayStatus;
use crate::System;

/// 途中で止まる光線から、瞳座標でこの距離以内の光線は数えない（OpticStudio が縁の光線を内へ下げる刻みと同じ）
const MARGIN: f64 = 0.05;

/// 固定の開口の縁を探す回数（1 回で刻みを 1/4 にする）
const CLIP_ROUNDS: usize = 5;

/// 角を探す円の上で、縁を探す回数（円を小さくしながら繰り返すので少なくてよい）
const CLIMB_ROUNDS: usize = 3;

/// 開口の角を探し始める光線の数（面ごと）と、その間の瞳座標の距離
const PEAKS: usize = 3;
const APART: f64 = 0.4;

/// 角を探す円の半径のこの倍か、瞳座標のこの距離より近い始点は 1 つにまとめる
const SAME: f64 = 0.1;
const SAME_MIN: f64 = 0.001;

/// 角を探し始める光線と視野は、高さが一番外の光線のこの倍まで
const CLOSE: f64 = 0.8;

/// 1 つの視野・波長で追った光線
#[derive(Default, Clone)]
struct Beam {
    /// 瞳座標
    q: Vec<[f64; 2]>,
    status: Vec<RayStatus>,
    /// 固定の開口で最初に切れた面（0 は切れない）
    vig: Vec<usize>,
    /// 光線ごとの、物点と（無視しない）面の高さ。1 本に 1 + 面の数
    h: Vec<f64>,
}

impl Beam {
    /// 固定の開口で光線が切れる一番手前の面
    fn first_cut(&self) -> Option<usize> {
        self.vig.iter().copied().filter(|&v| v != 0).min()
    }

    /// 数える光線 rays のうち、瞳座標が pick に合って、面 j で一番外を通るものの番号と高さ。surf は高さの並びの面の番号
    fn outer(
        &self,
        rays: &[(usize, usize, bool)],
        surf: &[usize],
        j: usize,
        pick: impl Fn([f64; 2]) -> bool,
    ) -> Option<(usize, f64)> {
        let m = surf.partition_point(|&k| k < j);
        (rays.iter())
            .filter(|&&(k, end, ok)| ok && j <= end && pick(self.q[k]))
            .map(|&(k, ..)| (k, self.h[k * (surf.len() + 1) + m + 1]))
            .filter(|(_, h)| h.is_finite())
            .reduce(|a, b| if b.1 > a.1 { b } else { a })
    }

    /// 面 js のそれぞれで、一番外を通る光線と、そこから離れた所（瞳座標で [`APART`] より遠く）で次に外を通る光線（[`PEAKS`] 本まで、
    /// 高さが一番の [`CLOSE`] 倍まで）。偏心した開口の残りの所は、離れた 2 つの角で高さが近いことがある
    fn peaks(&self, surf: &[usize], js: &[usize]) -> Vec<(usize, usize)> {
        let rays = self.counted(true);
        let mut out = Vec::new();
        for &j in js {
            let mut got: Vec<(usize, f64)> = Vec::new();
            while got.len() < PEAKS {
                let far = |q| got.iter().all(|&(k, _)| dist(q, self.q[k]) > APART);
                match self.outer(&rays, surf, j, far) {
                    Some(t) if got.first().is_none_or(|g| t.1 >= CLOSE * g.1) => got.push(t),
                    _ => break,
                }
            }
            out.extend(got.iter().map(|&(k, _)| (j, k)));
        }
        out
    }

    /// 開口で切れる前に、途中で止まったか
    fn stopped(&self, k: usize) -> bool {
        self.vig[k] == 0 && !self.status[k].is_ok()
    }

    /// 光線 k が進む最後の面: 切れた面、止まった面（エイミングの失敗は 0）、像面まで届けば最大の番号
    fn end(&self, k: usize) -> usize {
        match (self.vig[k], self.status[k]) {
            (0, RayStatus::Ok) => usize::MAX,
            (0, RayStatus::AimFailed { .. }) => 0,
            (0, RayStatus::Missed { surf } | RayStatus::Tir { surf }) => surf,
            (v, _) => v,
        }
    }

    /// 光線 a と b の間に、固定の開口の縁があるか（先に終わるほうが開口で切れていて、もう一方だけが届く面に自動の半直径の
    /// 面（auto、番号順）がある）
    fn edge(&self, a: usize, b: usize, auto: &[usize]) -> bool {
        let (ea, eb) = (self.end(a), self.end(b));
        let (first, a, b) = if ea < eb { (a, ea, eb) } else { (b, eb, ea) };
        let next = auto.get(auto.partition_point(|&j| j <= a));
        self.vig[first] != 0 && next.is_some_and(|&j| j <= b)
    }

    /// 固定の開口で切れる光線があり、像面まで通る光線が 1 本も無い視野の、開口が無ければ像面まで届く光線のうち瞳の中心に一番近いもの
    fn dark_center(&self) -> Option<usize> {
        if self.lit() || self.vig.iter().all(|&v| v == 0) {
            return None;
        }
        let r = |k: &usize| self.q[*k][0].hypot(self.q[*k][1]);
        (0..self.q.len())
            .filter(|&k| self.status[k].is_ok())
            .min_by(|a, b| r(a).total_cmp(&r(b)))
    }

    /// 像面まで通る光線があるか
    fn lit(&self) -> bool {
        (0..self.q.len()).any(|k| self.end(k) == usize::MAX)
    }

    /// 数える光線の番号・数える最後の面・止まらずにそこまで届いたか。届く光線は、止まる光線から離れた光線だけ
    /// （そこまで届く離れた光線が 1 本も無ければ全部）。clip が偽なら固定の開口を無いものとする
    fn counted(&self, clip: bool) -> Vec<(usize, usize, bool)> {
        let end = |k: usize| match self.status[k] {
            _ if clip => self.end(k),
            s if s.is_ok() => usize::MAX,
            _ => 0,
        };
        let stops = |k: usize| {
            if clip {
                self.stopped(k)
            } else {
                !self.status[k].is_ok()
            }
        };
        let all = || 0..self.q.len();
        let stopped: Vec<[f64; 2]> = all().filter(|&k| stops(k)).map(|k| self.q[k]).collect();
        let clear = |k: usize| {
            let q = self.q[k];
            stopped
                .iter()
                .all(|b| (q[0] - b[0]).hypot(q[1] - b[1]) > MARGIN)
        };
        let far = all()
            .filter(|&k| !stops(k) && clear(k))
            .map(end)
            .max()
            .unwrap_or(0);
        all()
            // 解けていない光線は数えない
            .filter(|&k| !matches!(self.status[k], RayStatus::AimFailed { .. }))
            .filter(|&k| stops(k) || end(k) > far || clear(k))
            .map(|k| (k, if stops(k) { usize::MAX } else { end(k) }, !stops(k)))
            .collect()
    }
}

/// 面ごとの高さの最大
struct Heights(Vec<Option<f64>>);

impl Heights {
    fn new(s: &System) -> Self {
        Heights(vec![None; s.surfaces.len()])
    }

    fn up(&mut self, j: usize, v: f64) {
        if v.is_finite() {
            let e = self.0[j].get_or_insert(0.0);
            *e = e.max(v);
        }
    }
}

/// 瞳座標の点を追って足す関数
type Run<'a> = dyn Fn(&mut Beam, Vec<[f64; 2]>) + 'a;

/// 光線の組 pairs のうち、間に固定の開口の縁があるものを rounds 回細かくする
fn refine(
    beam: &mut Beam,
    mut pairs: Vec<(usize, usize)>,
    rounds: usize,
    auto: &[usize],
    run: &Run,
) {
    for _ in 0..rounds {
        pairs.retain(|&(a, b)| beam.edge(a, b, auto));
        if pairs.is_empty() {
            return;
        }
        let at = beam.q.len();
        let q = (pairs.iter())
            .flat_map(|&(a, b)| {
                let (a, b) = (beam.q[a], beam.q[b]);
                (1..4).map(move |m| {
                    let f = f64::from(m) / 4.0;
                    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
                })
            })
            .collect();
        run(beam, q);
        pairs = (pairs.iter().enumerate())
            .flat_map(|(k, &(a, b))| {
                let p = move |m: usize| match m {
                    0 => a,
                    4 => b,
                    _ => at + 3 * k + m - 1,
                };
                (0..4).map(move |m| (p(m), p(m + 1)))
            })
            .collect();
    }
}

/// 開口の角（矩形の角、軸外や傾いた面で 2 つの開口の縁が重なる所）を通る光線を足す。角は線の間に来るので、面ごとに外を通る
/// 光線（[`Beam::peaks`]）のそれぞれから、まわりの円の上の点と、円と開口の縁の交点を、円を半分にしながら追って登る。
/// surf は（無視しない）面の番号、js はそのうち見る面
fn climb(beam: &mut Beam, surf: &[usize], js: &[usize], run: &Run) {
    const DIRS: usize = 16;
    let mut step = 0.2;
    let mut at = beam.peaks(surf, js);
    for _ in 0..8 {
        // 面どうしで近い始点はまとめる（円の上の点の間隔よりずっと近いものだけ）
        let mut from: Vec<usize> = Vec::new();
        for &(_, k) in &at {
            let q = beam.q[k];
            if (from.iter()).all(|&f| dist(q, beam.q[f]) > (SAME * step).max(SAME_MIN)) {
                from.push(k);
            }
        }
        let first = beam.q.len();
        let q = (from.iter())
            .flat_map(|&k| {
                let c = beam.q[k];
                (0..DIRS).map(move |m| {
                    let (s, co) = (std::f64::consts::TAU * m as f64 / DIRS as f64).sin_cos();
                    let q = [c[0] + step * co, c[1] + step * s];
                    // 瞳の外に出たら縁の上へ
                    let r = q[0].hypot(q[1]).max(1.0);
                    q.map(|v| v / r)
                })
            })
            .collect();
        run(beam, q);
        // 円の上の、開口の縁との交点（縁に沿って進む）
        let pairs = (0..from.len() * DIRS).map(|m| {
            let next = if m % DIRS == DIRS - 1 {
                m + 1 - DIRS
            } else {
                m + 1
            };
            (first + m, first + next)
        });
        refine(beam, pairs.collect(), CLIMB_ROUNDS, js, run);
        // それぞれの円の中で一番外を通る光線へ移る
        let mut rays = beam.counted(true);
        // 前の回までの光線は、今の始点のほかは見ない（まわりで一番外の光線を始点にしてある）
        let mut old: Vec<usize> = at.iter().map(|&(_, k)| k).collect();
        old.sort_unstable();
        rays.retain(|&(k, ..)| k >= first || old.binary_search(&k).is_ok());
        for (j, k) in &mut at {
            let near = beam.outer(&rays, surf, *j, |q| dist(q, beam.q[*k]) <= step * 1.01);
            *k = near.map_or(*k, |(k, _)| k);
        }
        step *= 0.5;
    }
}

/// 瞳座標の 2 点の間の距離
fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl System {
    /// 面ごとの、全視野・全波長の光線が通る高さ（面の局所座標の √(x²+y²)）の最大（数える光線は[モジュール](self)の説明）。
    /// 物体面は有限なら物点の高さ、無限遠なら 0。どの光線も届かない面は None。固定の開口で切れた光線は、切れた面より後ろで数えない
    pub fn ray_heights(&self) -> Vec<Option<f64>> {
        // 瞳は視野の向きの直径と縁の片側だけ見てよいか。symmetric() と違い、回転対称な Odd Asphere の面は対称とみて、円筒・トロイダルの面
        // （近軸は YZ 面で求めるので symmetric() は true）は x の向きの高さも見る。面の誤差のある系は全面を見る
        let sym = self.coaxial()
            && self.surfaces.iter().all(|d| {
                let shape = d.shape();
                let odd = matches!(shape, crate::shape::Shape::OddAsphere { .. });
                d.ignore
                    || d.figure().is_none()
                        && (odd || !shape.is_freeform())
                        && !matches!(
                            d.typ(),
                            SurfType::Toroidal | SurfType::CylFresnel | SurfType::User
                        )
            });
        let jobs: Vec<(usize, usize)> = (0..self.fields.len())
            .flat_map(|i| (0..self.wavelengths.len()).map(move |w| (i, w)))
            .collect();
        let surf: Vec<usize> = (1..self.surfaces.len())
            .filter(|&j| !self.surfaces[j].ignore)
            .collect();
        let infinite = self.infinite();
        let open = self.open_semis();
        let auto: Vec<usize> = (surf.iter().copied())
            .filter(|&j| self.surfaces[j].semi_auto)
            .collect();
        // 固定の開口も回転対称か
        let round = surf.iter().all(|&j| match self.surfaces[j].ap {
            Aperture::None | Aperture::Floating { .. } => true,
            Aperture::Circular {
                dx, dy, hdx, hdy, ..
            } => [dx, dy, hdx, hdy] == [0.0; 4],
            Aperture::Obsc { dx, dy, .. } => [dx, dy] == [0.0; 2],
            _ => false,
        });
        // 光線を追って足す。追えない視野は空のまま
        let add = |(i, w): (usize, usize)| {
            let open = &open;
            move |beam: &mut Beam, q: Vec<[f64; 2]>| {
                let (px, py): (Vec<f64>, Vec<f64>) = q.iter().map(|q| (q[0], q[1])).unzip();
                let r = self.trace_heights(
                    FieldSel::Index(i),
                    &px,
                    &py,
                    w,
                    open,
                    |_, st, vig, h0, v| {
                        beam.status.push(st);
                        beam.vig.push(vig);
                        beam.h.push(h0);
                        beam.h.extend(v);
                    },
                );
                if r.is_ok() {
                    beam.q.extend(q);
                }
            }
        };
        let one = |&(i, w): &(usize, usize)| {
            let mut beam = Beam::default();
            let run = add((i, w));
            let lines = self.semi_lines(i, sym);
            let n = lines[0].1.len();
            run(&mut beam, lines.iter().flat_map(|l| l.1.clone()).collect());
            // 光線が止まり始める所と、その隣の届く側（MARGIN だけ離れた光線が入る）は、刻みの 1/9 まで細かく見直す
            let mut fine = Vec::new();
            for b in (1..beam.q.len()).filter(|b| b % n != 0) {
                let (inner, outer) = (!beam.stopped(b - 1), !beam.stopped(b));
                if inner == outer {
                    continue;
                }
                let mut split = |p: [f64; 2], q: [f64; 2]| {
                    fine.extend((1..9).map(|m| {
                        let f = f64::from(m) / 9.0;
                        [p[0] + (q[0] - p[0]) * f, p[1] + (q[1] - p[1]) * f]
                    }));
                };
                split(beam.q[b - 1], beam.q[b]);
                if inner {
                    let first = (b - 1) % n == 0;
                    let before = if first { lines[b / n].0 } else { beam.q[b - 2] };
                    split(before, beam.q[b - 1]);
                } else if (b + 1) % n != 0 {
                    split(beam.q[b], beam.q[b + 1]);
                }
            }
            if !fine.is_empty() {
                run(&mut beam, fine);
            }
            // 切れる光線の後ろに自動の半直径の面があるときだけ
            if beam
                .first_cut()
                .is_some_and(|c| auto.iter().any(|&j| j > c))
            {
                self.find_clip_edges(&mut beam, &lines, round, &auto, &run);
            }
            beam
        };
        let mut beams = crate::par::map(&jobs, one);
        // 開口の角。回転対称な系の同心の開口でも、切れる面が 2 つあれば、軸外では縁の交わる所が角になる（途中で止まる光線の
        // ある視野では、境の近くの大きく曲がった光線へ登ってしまうので探さない）
        let corner = |b: &Beam| {
            let c = b.first_cut();
            let two = || b.vig.iter().any(|&v| v != 0 && Some(v) != c);
            let stops = || (0..b.q.len()).any(|k| b.stopped(k));
            c.is_some() && (!(sym && round) || two() && !stops())
        };
        if beams.iter().any(corner) {
            // 開口の角を探すのは、面ごとに、一番外を通る視野とその [`CLOSE`] 倍までの視野の、一番外を通る波長だけ
            let nw = self.wavelengths.len();
            let mut todo = vec![Vec::new(); beams.len()];
            let tops: Vec<Vec<Option<(usize, f64)>>> = (beams.iter())
                .map(|b| {
                    let rays = b.counted(true);
                    let top = |&j: &usize| b.outer(&rays, &surf, j, |_| true);
                    surf.iter().map(top).collect()
                })
                .collect();
            for (m, &j) in surf.iter().enumerate().filter(|(_, j)| auto.contains(j)) {
                let h = |b: usize| tops[b][m].map_or(0.0, |(_, h)| h);
                let max = (0..beams.len()).map(h).fold(0.0, f64::max);
                for f in (0..beams.len()).step_by(nw) {
                    let b = (f..f + nw).fold(f, |a, b| if h(b) > h(a) { b } else { a });
                    if h(b) >= CLOSE * max && corner(&beams[b]) && beams[b].first_cut() < Some(j) {
                        todo[b].push(j);
                    }
                }
            }
            let climbs: Vec<usize> = (0..beams.len()).filter(|&b| !todo[b].is_empty()).collect();
            let done = crate::par::map(&climbs, |&b| {
                let mut beam = beams[b].clone();
                climb(&mut beam, &surf, &todo[b], &add(jobs[b]));
                beam
            });
            for (b, beam) in climbs.into_iter().zip(done) {
                beams[b] = beam;
            }
        }
        // 像面か切れる面まで届いた光線と、途中で止まった光線
        let lit = beams.iter().any(Beam::lit);
        let sum = |clip: bool| {
            let [mut good, mut stopped] = [(); 2].map(|()| Heights::new(self));
            for b in &beams {
                let center = b.dark_center().filter(|_| clip && lit);
                let center = center.map(|k| (k, usize::MAX, true));
                for (k, end, ok) in b.counted(clip).into_iter().chain(center) {
                    let v = &b.h[k * (surf.len() + 1)..][..surf.len() + 1];
                    let g = if ok { &mut good } else { &mut stopped };
                    if !infinite {
                        g.up(0, v[0]);
                    }
                    for (&j, &v) in surf.iter().zip(&v[1..]).filter(|(&j, _)| j <= end) {
                        g.up(j, v);
                    }
                }
            }
            (good.0, stopped.0)
        };
        let (mut h, mut stopped) = sum(true);
        // どの視野の光線も手前で切れて届かない面は、開口が無いときの高さ
        if h.contains(&None) && beams.iter().any(|b| b.vig.iter().any(|&v| v != 0)) {
            let (g, s) = sum(false);
            h.iter_mut().zip(g).for_each(|(h, g)| *h = h.or(g));
            stopped = s;
        }
        h.iter_mut().zip(stopped).for_each(|(h, s)| *h = h.or(s));
        if self.infinite() {
            h[0] = Some(0.0);
        }
        h
    }

    /// 半径がこれから決まる面（面の番号ごと）: 自動の半直径と、それを元にするピックアップで決まる半直径。浮動開口があってもけらない
    fn open_semis(&self) -> Vec<bool> {
        use crate::param::Kind::Semi;
        let mut open: Vec<bool> = self.surfaces.iter().map(|d| d.semi_auto).collect();
        // ピックアップの鎖をたどる（1 回で 1 段以上進む）
        for _ in 0..self.pickups.len() {
            for p in &self.pickups {
                if p.what == Semi && p.source() == Semi && open.get(p.src) == Some(&true) {
                    open[p.dst] = true;
                }
            }
        }
        open
    }

    /// 固定の開口で切れる光線のある視野で、開口の縁のすぐ内側の光線を足す。通る範囲の縁は瞳の途中にもあるので、直径と縁だけを
    /// 見る視野では途中の向きの線も足す
    fn find_clip_edges(
        &self,
        beam: &mut Beam,
        lines: &[([f64; 2], Vec<[f64; 2]>)],
        round: bool,
        auto: &[usize],
        run: &Run,
    ) {
        let n = lines[0].1.len();
        // 瞳の中心（線の手前の点）
        let c = beam.q.len();
        run(beam, vec![[0.0; 2]]);
        let mut at: Vec<(usize, usize)> = (0..lines.len()).map(|l| (c, l * n)).collect();
        let mut pairs = Vec::new();
        if lines.len() == 3 {
            // 縁の片側の線の両端は、直径の両端
            at[2].0 = n - 1;
            pairs.push((3 * n - 1, 2 * n - 1));
        }
        // 途中の向き（全面の線のほかに）。開口も回転対称なら軸外の視野の 45° おきで、もう片側は左右対称。ほかは 22.5° おきの全部の向き
        let extra = match (lines.len(), round) {
            (3, true) => vec![2, 4, 6],
            (1 | 3, false) => (1..16).collect(),
            _ => Vec::new(),
        };
        for k in extra {
            let (s, co) = (std::f64::consts::FRAC_PI_8 * f64::from(k)).sin_cos();
            at.push((c, beam.q.len()));
            let v = lines[0].1.iter();
            let v = v.map(|q| [q[0] * co + q[1] * s, q[1] * co - q[0] * s]);
            run(beam, v.collect());
        }
        for (c, b) in at {
            pairs.push((c, b));
            pairs.extend((b + 1..b + n).map(|b| (b - 1, b)));
        }
        refine(beam, pairs, CLIP_ROUNDS, auto, run);
    }

    /// 自動の半直径を求める光線（視野 i）。線ごとの、手前の点（並べない）と並べる点で、点の数はどの線も同じ。
    /// 本数の合計はまとめ追跡の組（16 本）の倍数にする
    fn semi_lines(&self, i: usize, sym: bool) -> Vec<([f64; 2], Vec<[f64; 2]>)> {
        use std::f64::consts::{FRAC_PI_2, FRAC_PI_8, PI};
        let f = &self.fields[i];
        // 視野の向き。視野の値 (x, y) の向き（矩形の正規化でも正規化視野 (hx, hy) ではない）
        let r = f.x.hypot(f.y);
        let u = if r > 0.0 {
            [f.x / r, f.y / r]
        } else {
            [0.0, 1.0]
        };
        // 視野の向きから角度 a の向き
        let turn = |a: f64| {
            let (s, c) = a.sin_cos();
            [u[0] * c + u[1] * s, u[1] * c - u[0] * s]
        };
        // 瞳の中心からの線。外ほど細かい刻み（一番外を通る光線は縁の近くに多い）
        let spoke = |u: [f64; 2], n: u32| {
            let at = |k: u32| (FRAC_PI_2 * f64::from(k) / f64::from(n)).sin();
            ([0.0; 2], (1..=n).map(|k| u.map(|v| v * at(k))).collect())
        };
        let vig = [f.vdx, f.vdy, f.vcx, f.vcy, f.van];
        if !sym || vig.iter().any(|&v| v != 0.0) {
            // 視野の向きから 22.5° おき
            return (0..16)
                .map(|k| spoke(turn(FRAC_PI_8 * f64::from(k)), 4))
                .collect();
        }
        if r == 0.0 {
            return vec![spoke(u, 16)];
        }
        // 縁の片側（もう片側は左右対称）
        let rim = (0..16).map(|k| turn(PI * (f64::from(k) + 0.5) / 16.0));
        vec![spoke(u, 16), spoke([-u[0], -u[1]], 16), (u, rim.collect())]
    }

    /// 自動の半直径が追跡に効くか: 自動の面に浮動開口がある（ける）、Irregular の面（半直径で正規化）、
    /// 自動の半直径を元にするピックアップ（曲率などを半直径から取るものも）、半径 0 のコバ厚のソルブ（半直径で測る）。最適化・公差の内側
    /// （[`System::with_params_fast`]）はこのときだけ求め直す
    pub fn semi_affects_trace(&self) -> bool {
        let auto = |k: usize| self.surfaces.get(k).is_some_and(|d| d.semi_auto);
        self.surfaces.iter().any(|d| {
            d.semi_auto
                && (matches!(d.ap, Aperture::Floating { .. })
                    || matches!(d.nominal(), crate::shape::Shape::Irregular(_)))
        }) || self
            .pickups
            .iter()
            .any(|p| p.source() == crate::param::Kind::Semi && auto(p.src))
            || self.solves.iter().any(|q| {
                matches!(q.kind, crate::solves::SolveKind::Edge { radius: r, .. } if r == 0.0)
                    && (auto(q.surf) || auto(q.surf + 1))
            })
    }

    /// 自動の半直径の面（[`crate::surface::Surface::semi_auto`]）の半直径を光線から求め直す（Floating 開口の半径も）。
    /// 光線が届かない面は値を変えない。半直径のピックアップは解決し直す
    pub fn update_semi(&mut self) {
        if !self.surfaces.iter().any(|d| d.semi_auto) {
            return;
        }
        // まとめた編集の中で、半直径が追跡に効かなければ最後に 1 回（結果は最後の系だけで決まる）
        if self.batch != Batch::Off {
            if !self.semi_affects_trace() {
                self.batch = Batch::SemiPending;
                return;
            }
            self.batch = Batch::On;
        }
        // 複製で追う（座標系などのキャッシュをこの系に残さない）
        let h = self.clone().ray_heights();
        // 絞りの大きさで決める系（Float By Stop Size）の絞りの半直径は開口そのものなので求めない
        let fixed_stop =
            (self.aperture.0 == crate::system::ApertureKind::Float).then(|| self.stop());
        for (j, (d, v)) in self.rx_mut().surfaces.iter_mut().zip(h).enumerate() {
            let Some(v) = v else { continue };
            if !d.semi_auto || Some(j) == fixed_stop {
                continue;
            }
            d.semi = v;
            if let Aperture::Floating { semi } = &mut d.ap {
                *semi = v;
            }
        }
        // 機械半径のピックアップの元の玉の半径も半直径で変わる
        if self.pickups.iter().any(|p| {
            matches!(
                p.what,
                crate::param::Kind::Semi | crate::param::Kind::MechSemi
            )
        }) {
            let _ = self.resolve_pickups();
        }
        // 浮動開口の半径が変わると追跡の準備も変わる
        self.invalidate_frames();
    }

    /// 編集をまとめる: 系の複製 1 つに f を当て（中の編集は複製しない）、自動の半直径は（追跡に効かなければ）
    /// 最後に 1 回だけ求め直す。f が失敗を返せば元のまま。f の中で失敗した編集の後の系は途中まで変わっているので、
    /// 失敗は握りつぶさずに返すこと。半直径が追跡に効かないうちは、半直径は最後の系だけで決まるので編集ごとに求め直したときと同じ。
    /// 効く系（[`System::semi_affects_trace`]）では編集のたびに求め直す。今の半直径を読む編集（自動を外して固定する、
    /// 半直径を元にするピックアップを足す、半直径が追跡に効くようにする など）の前には、呼ぶ側が
    /// [`System::settle_semi`] で残りを求め直すこと
    pub fn batch<R>(
        &mut self,
        f: impl FnOnce(&mut System) -> crate::Result<R>,
    ) -> crate::Result<R> {
        let mut t = self.clone();
        // まとめた編集の中のまとめた編集は、外のまとめが終わるときまで求め直しを残す
        if self.batch != Batch::Off {
            let r = f(&mut t)?;
            *self = t;
            return Ok(r);
        }
        t.batch = Batch::On;
        let r = f(&mut t)?;
        if t.batch == Batch::SemiPending {
            t.batch = Batch::Off;
            t.update_semi();
        }
        t.batch = Batch::Off;
        *self = t;
        Ok(r)
    }

    /// [`System::batch`] の中で残っている自動の半直径の求め直しを今する（今の半直径を読む編集の前に）。外では何もしない
    pub fn settle_semi(&mut self) {
        if self.batch == Batch::SemiPending {
            self.batch = Batch::Off;
            self.update_semi();
            self.batch = Batch::On;
        }
    }
}
