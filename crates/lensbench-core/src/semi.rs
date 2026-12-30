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
//! 物体面は有限なら物点の高さ。ケラレ係数をかけた瞳で追い、開口ではけらない（けられても追跡を続ける）。
//!
//! OpticStudio の自動（Fast Semi-Diameters がオン）は瞳の縁の 2 本か 8 本だけを見る（光線が止まるときは、像面まで届くまで
//! 瞳座標を 0.05 ずつ内へ下げ、途中の光線の高さも数える）。縁の光線が一番外を通る系では同じ値になる

use crate::surface::{Aperture, SurfType};
use crate::system::{Batch, FieldSel};
use crate::trace::RayStatus;
use crate::System;

/// 途中で止まる光線から、瞳座標でこの距離以内の光線は数えない（OpticStudio が縁の光線を内へ下げる刻みと同じ）
const MARGIN: f64 = 0.05;

/// 1 つの視野・波長で追った光線
#[derive(Default)]
struct Beam {
    /// 瞳座標
    q: Vec<[f64; 2]>,
    status: Vec<RayStatus>,
    /// 光線ごとの、物点と（無視しない）面の高さ。1 本に 1 + 面の数
    h: Vec<f64>,
}

impl Beam {
    /// 数える光線の番号と、像面まで届いたか。届く光線は、止まる光線から離れた光線だけ（1 本も無ければ全部）
    fn counted(&self) -> Vec<(usize, bool)> {
        let all = || self.q.iter().zip(&self.status).enumerate();
        let stopped: Vec<[f64; 2]> = all()
            .filter(|(_, (_, s))| !s.is_ok())
            .map(|(_, (q, _))| *q)
            .collect();
        let clear = |q: &[f64; 2]| {
            stopped
                .iter()
                .all(|b| (q[0] - b[0]).hypot(q[1] - b[1]) > MARGIN)
        };
        let any = all().any(|(_, (q, s))| s.is_ok() && clear(q));
        all()
            // 解けていない光線は数えない
            .filter(|(_, (_, s))| !matches!(s, RayStatus::AimFailed { .. }))
            .filter(|(_, (q, s))| !s.is_ok() || !any || clear(q))
            .map(|(k, (_, s))| (k, s.is_ok()))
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

impl System {
    /// 面ごとの、全視野・全波長の光線が通る高さ（面の局所座標の √(x²+y²)）の最大（数える光線は[モジュール](self)の説明）。
    /// 物体面は有限なら物点の高さ、無限遠なら 0。どの光線も届かない面は None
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
        let one = |&(i, w): &(usize, usize)| {
            let mut beam = Beam::default();
            // 追えない視野は空のまま
            let run = |beam: &mut Beam, q: Vec<[f64; 2]>| {
                let (px, py): (Vec<f64>, Vec<f64>) = q.iter().map(|q| (q[0], q[1])).unzip();
                let r = self.trace_heights(FieldSel::Index(i), &px, &py, w, |_, st, h0, v| {
                    beam.status.push(st);
                    beam.h.push(h0);
                    beam.h.extend(v);
                });
                if r.is_ok() {
                    beam.q.extend(q);
                }
            };
            let lines = self.semi_lines(i, sym);
            let n = lines[0].1.len();
            run(&mut beam, lines.iter().flat_map(|l| l.1.clone()).collect());
            // 光線が止まり始める所と、その隣の届く側（MARGIN だけ離れた光線が入る）は、刻みの 1/9 まで細かく見直す
            let mut fine = Vec::new();
            for b in (1..beam.q.len()).filter(|b| b % n != 0) {
                let (inner, outer) = (beam.status[b - 1].is_ok(), beam.status[b].is_ok());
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
            beam
        };
        let beams = crate::par::map(&jobs, one);
        // 像面まで届いた光線と、途中で止まった光線
        let [mut good, mut stopped] = [(); 2].map(|()| Heights::new(self));
        for b in &beams {
            for (k, ok) in b.counted() {
                let v = &b.h[k * (surf.len() + 1)..][..surf.len() + 1];
                let g = if ok { &mut good } else { &mut stopped };
                if !infinite {
                    g.up(0, v[0]);
                }
                for (&j, &v) in surf.iter().zip(&v[1..]) {
                    g.up(j, v);
                }
            }
        }
        let mut h: Vec<Option<f64>> = (good.0.into_iter().zip(stopped.0))
            .map(|(g, s)| g.or(s))
            .collect();
        if self.infinite() {
            h[0] = Some(0.0);
        }
        h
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
