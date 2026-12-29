//! 自動の半直径: 全視野・全波長の、像面まで届く光線が面を通る高さの最大から半直径を求める。
//!
//! 瞳の縁だけでなく中も見る。強い非球面・球面収差の大きい所では、瞳の途中の光線のほうが外を通る。
//! - 回転対称な系の、ケラレ係数の無い視野: 視野の向きの直径の上の 32 本（軸上は片側 16 本）。面の上の高さ
//!   √(x²+y²) は子午面で最大になるとみる
//! - ほかの視野と、円筒・トロイダル面などのある系: 瞳の全面の 64 本（視野の向きから 22.5° おきに 4 本ずつ）
//!
//! 刻みは縁に近いほど細かい。途中で当たらない・全反射する・エイミングで解けない光線は数えず、光線が止まり始める所は
//! 刻みを 1/9 にして見直す。像面まで届く光線が 1 本もない面だけは、その面まで届いた光線の高さにする。
//! 物体面は有限なら物点の高さ。ケラレ係数をかけた瞳で追い、開口ではけらない（けられても追跡を続ける）。
//!
//! OpticStudio の自動（Fast Semi-Diameters がオン）は瞳の縁の 2 本か 8 本だけを見る（光線が止まるときは、像面まで届くまで
//! 瞳座標を 0.05 ずつ内へ下げ、途中の光線の高さも数える）。縁の光線が一番外を通る系では同じ値になる

use crate::surface::{Aperture, SurfType};
use crate::system::{Batch, FieldSel};
use crate::trace::RayStatus;
use crate::System;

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

    fn merge(&mut self, o: &Heights) {
        for (j, v) in o.0.iter().enumerate() {
            if let Some(v) = v {
                self.up(j, *v);
            }
        }
    }
}

impl System {
    /// 面ごとの、全視野・全波長の像面まで届く光線が通る高さ（面の局所座標の √(x²+y²)）の最大（取り方は[モジュール](self)の説明）。
    /// 物体面は有限なら物点の高さ、無限遠なら 0。どの光線も届かない面は None
    pub fn ray_heights(&self) -> Vec<Option<f64>> {
        // symmetric() は円筒・トロイダル・利用者定義の面があっても true（近軸は YZ 面で求める）。ここでは x 方向の高さも要る
        let sym = self.symmetric()
            && self.surfaces.iter().all(|d| {
                d.ignore
                    || !matches!(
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
        // 視野の光束ごとの [像面まで届いた光線, 途中で止まった光線] の高さの最大
        let one = |&(i, w): &(usize, usize)| {
            let mut h = [Heights::new(self), Heights::new(self)];
            // 光線ごとに、像面まで届いたか。追えない視野は空
            let mut run = |px: &[f64], py: &[f64]| -> Vec<bool> {
                let mut ok = Vec::with_capacity(px.len());
                let r = self.trace_heights(FieldSel::Index(i), px, py, w, |_, status, h0, v| {
                    ok.push(status.is_ok());
                    // 解けていない光線は、どちらにも入れない
                    if matches!(status, RayStatus::AimFailed { .. }) {
                        return;
                    }
                    let g = &mut h[usize::from(!status.is_ok())];
                    if !infinite {
                        g.up(0, h0);
                    }
                    for (&j, v) in surf.iter().zip(v) {
                        g.up(j, v);
                    }
                });
                if r.is_err() {
                    ok.clear();
                }
                ok
            };
            let (spokes, n) = self.semi_spokes(i, sym);
            let (mut px, mut py) = (Vec::new(), Vec::new());
            // 外ほど細かい刻み（一番外を通る光線は縁の近くに多い）
            for u in &spokes {
                for k in 1..=n {
                    let r = (std::f64::consts::FRAC_PI_2 * k as f64 / n as f64).sin();
                    px.push(u[0] * r);
                    py.push(u[1] * r);
                }
            }
            let ok = run(&px, &py);
            // 光線が止まり始める所は、刻みの 1/9 まで細かく見直す
            let (mut fx, mut fy) = (Vec::new(), Vec::new());
            for b in (1..ok.len()).filter(|b| b % n != 0) {
                let a = b - 1;
                if ok[a] != ok[b] {
                    for m in 1..9 {
                        let f = f64::from(m) / 9.0;
                        fx.push(px[a] + (px[b] - px[a]) * f);
                        fy.push(py[a] + (py[b] - py[a]) * f);
                    }
                }
            }
            if !fx.is_empty() {
                run(&fx, &fy);
            }
            h
        };
        let mut all = [Heights::new(self), Heights::new(self)];
        for h in crate::par::map(&jobs, one) {
            for (a, b) in all.iter_mut().zip(&h) {
                a.merge(b);
            }
        }
        let [good, stopped] = all;
        let mut h: Vec<Option<f64>> = (good.0.into_iter().zip(stopped.0))
            .map(|(g, s)| g.or(s))
            .collect();
        if self.infinite() {
            h[0] = Some(0.0);
        }
        h
    }

    /// 自動の半直径を求める光線を並べる、瞳の中心からの向きと、向きごとの本数（視野 i）。
    /// 本数の合計はまとめ追跡の組（16 本）の倍数にする
    fn semi_spokes(&self, i: usize, sym: bool) -> (Vec<[f64; 2]>, usize) {
        let f = &self.fields[i];
        // 視野の向き。視野の値 (x, y) の向き（矩形の正規化でも正規化視野 (hx, hy) ではない）
        let r = f.x.hypot(f.y);
        let u = if r > 0.0 {
            [f.x / r, f.y / r]
        } else {
            [0.0, 1.0]
        };
        let vig = [f.vdx, f.vdy, f.vcx, f.vcy, f.van];
        if !sym || vig.iter().any(|&v| v != 0.0) {
            // 視野の向きから 22.5° おき
            let v = (0..16)
                .map(|k| (std::f64::consts::FRAC_PI_8 * f64::from(k)).sin_cos())
                .map(|(s, c)| [u[0] * c + u[1] * s, u[1] * c - u[0] * s])
                .collect();
            return (v, 4);
        }
        if r > 0.0 {
            (vec![u, [-u[0], -u[1]]], 16)
        } else {
            (vec![u], 16)
        }
    }

    /// 自動の半直径が追跡に効くか: 自動の面に浮動開口がある（ける）、Irregular の面（半直径で正規化）、
    /// 自動の半直径を元にするピックアップ（曲率などを半直径から取るものも）、半径 0 のコバ厚のソルブ（半直径で測る）。最適化・公差の内側
    /// （[`System::with_params_fast`]）はこのときだけ求め直す
    pub fn semi_affects_trace(&self) -> bool {
        let auto = |k: usize| self.surfaces.get(k).is_some_and(|d| d.semi_auto);
        self.surfaces.iter().any(|d| {
            d.semi_auto
                && (matches!(d.ap, Aperture::Floating { .. })
                    || matches!(d.shape(), crate::shape::Shape::Irregular(_)))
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
