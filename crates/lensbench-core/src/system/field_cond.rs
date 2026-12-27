//! 実像高・条件で定める視野の主光線の物体を解く（system.rs から分けた）
use super::*;

/// 視野の解のキャッシュの件数の上限（視野の掃引で増え続けないよう、超えたら捨てて解き直す）
const REALH_MAX: usize = 4096;

/// 軸からの角度 |v| [rad]・方位 v の光の向き（90° 以上も表せる）
fn tilted(v: [f64; 2]) -> ObjSpec {
    let a = v[0].hypot(v[1]);
    let k = if a > 0.0 { a.sin() / a } else { 1.0 };
    ObjSpec::Dir([k * v[0], k * v[1], a.cos()])
}

/// f(v) = tgt を、v = 0 から目標を少しずつ tgt へ近づけて解く。1 度に解くと、広い視野では、同じ像高に別の向き（系の後ろなど）から
/// 届く光線へ飛ぶことがあるため、軸からつながる解だけを採る。
/// v は視野の角度 [rad] か、それに近い大きさの傾き。1 歩で 0.3（約 17°）より動いたら別の解へ飛んだとみなして歩幅を半分にし、
/// 目標の 1/1000 でも進めなければ、軸からつながる解は無いとする（どちらも試した系で決めた値）
fn follow(
    nw: &crate::newton2::Newton2,
    f: impl Fn([f64; 2]) -> [f64; 2],
    tgt: [f64; 2],
) -> Option<[f64; 2]> {
    let (mut v, mut done, mut step) = ([0.0; 2], 0.0, 0.125);
    while done < 1.0 {
        let to = f64::min(done + step, 1.0);
        let n = nw.solve(&f, v, tgt.map(|a| a * to));
        let near = n.err() < 1e-9 * tgt[0].abs().max(tgt[1].abs()).max(1.0);
        if near && (n.v[0] - v[0]).hypot(n.v[1] - v[1]) < 0.3 {
            (v, done, step) = (n.v, to, 1.5 * step);
        } else {
            step *= 0.5;
            if step < 1e-3 {
                return None;
            }
        }
    }
    Some(v)
}

impl System {
    /// 条件 c の目標値 (x, y) を満たす主光線の物体を解く（実像高と条件で定める視野）。結果は系にキャッシュする
    pub(super) fn cond_spec(&self, c: FieldCond, x: f64, y: f64) -> Result<ObjSpec> {
        let img_s = self.image();
        let surfs = match c {
            FieldCond::Position { surf } => vec![surf],
            FieldCond::DirSum { s1, s2 } | FieldCond::DirDiff { s1, s2 } => vec![s1, s2],
        };
        for &j in &surfs {
            if j == 0 || j > img_s || self.surfaces[j].ignore {
                invalid!("field condition surface {j} (surfaces not ignored, 1 to {img_s})");
            }
        }
        let wave = self.field_wave.unwrap_or(self.primary);
        let key = (c, wave, x.to_bits(), y.to_bits());
        if let Some(v) = self.cache.realh.lock_ok().get(&key) {
            return v.clone();
        }
        let r = self.solve_cond(c, wave, x, y);
        let mut m = self.cache.realh.lock_ok();
        // 視野の掃引で増え続けないよう、上限で捨てる（解き直せばよい）
        if m.len() >= REALH_MAX {
            m.clear();
        }
        m.insert(key, r.clone());
        r
    }

    /// [`Self::cond_spec`] の、覚えた結果を使わずに解くところ
    fn solve_cond(&self, c: FieldCond, wave: usize, x: f64, y: f64) -> Result<ObjSpec> {
        let img_s = self.image();
        // 初期値: 像面の位置なら近軸の像高から、ほかは軸上から
        let start = match c {
            FieldCond::Position { surf } if surf == img_s => {
                let h1 = self.paraxial().chief_image_per_unit;
                [x / h1, y / h1]
            }
            _ => [0.0, 0.0],
        };
        let spec = |v: [f64; 2]| {
            if self.infinite() {
                ObjSpec::Dir(normalize([v[0], v[1], 1.0]))
            } else {
                ObjSpec::Point(v)
            }
        };
        let img = |v: [f64; 2]| self.ray_quantity(spec(v), [0.0, 0.0], wave, c, false).1;
        // 収束は残差 < 1e-13（<= の幅は 1e-13 のすぐ下の数）
        let nw = crate::newton2::Newton2 {
            tol: f64::from_bits(1e-13f64.to_bits() - 1),
            max_it: 40,
            diff: crate::newton2::Diff {
                h: 1e-7,
                rel: true,
                central: false,
            },
            line: crate::newton2::Line::Full,
        };
        let v = nw.solve(img, start, [x, y]).v;
        let q = img(v);
        let e = (q[0] - x).abs().max((q[1] - y).abs());
        let near = |e: f64| e < 1e-9 * x.abs().max(y.abs()).max(1.0);
        let mut s = spec(v);
        if !near(e) {
            // 傾きでは 90° 以上の視野を表せず、歪曲の大きい系では 1 歩で行き過ぎる: 軸からたどって解き直す。未知数は、無限遠の
            // 物体は角度、有限の物体は入射瞳の中心から見た傾き（それが無いテレセントリックは、近軸で決まる物体の高さとの比）
            let l = match self.angle_chief_scale(45.0) {
                l if !self.telecentric && l.is_finite() && l != 0.0 => l,
                _ => start[0].hypot(start[1]),
            };
            let turned = |v: [f64; 2]| {
                if self.infinite() {
                    tilted(v)
                } else {
                    ObjSpec::Point(v.map(|a| a * l))
                }
            };
            let wide = |v: [f64; 2]| self.ray_quantity(turned(v), [0.0, 0.0], wave, c, false).1;
            let image = matches!(c, FieldCond::Position { surf } if surf == img_s);
            let again = image.then(|| follow(&nw, wide, [x, y])).flatten();
            match again {
                Some(v) => s = turned(v),
                _ if !e.is_finite() => {
                    let m = if image {
                        format!("real image height field ({x}, {y}): no real chief ray reaches it")
                    } else {
                        format!("field ({x}, {y}) with condition {c:?}: can't be solved")
                    };
                    return Err(Error::Invalid(self.advise_aiming(m, true)));
                }
                _ if image => {
                    invalid!("real image height field ({x}, {y}): no real chief ray reaches it (off by {e})")
                }
                _ => {
                    invalid!("field ({x}, {y}) with condition {c:?}: can't be solved (off by {e})")
                }
            }
        }
        Ok(s)
    }
}
