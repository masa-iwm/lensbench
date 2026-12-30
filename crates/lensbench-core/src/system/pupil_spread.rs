//! 瞳座標の光線が物体側で占める広がり: 有限の物体は立体角、平行光は入射瞳の面積。光源の出方から光線の運ぶパワーを決めるのに使う

use super::launch::StartKind;
use super::*;

/// 絞りまで追って間隔を測る差分の刻み（入射瞳の半径に対する比）
const STEP: f64 = 1e-5;

/// 瞳座標の光線ごとの広がり（[`System::pupil_spread`]）
#[derive(Debug, Clone, PartialEq)]
pub struct PupilSpread {
    /// 主光線からの離れ: 有限の物体は角の sin、平行光は入射瞳の座標の距離 [mm]
    pub off: Vec<f64>,
    /// 正規化瞳の面積あたりの、立体角 [sr]（有限の物体）か入射瞳の座標の面積 [mm²]（平行光）
    pub area: Vec<f64>,
}

impl System {
    /// 物体 spec・正規化瞳座標 (px, py)（ケラレ係数なし）の、波長 w の光線の広がり。エイミングする系は、解いた光線のすぐ隣を
    /// 絞りまで追って間隔を求める（隣の瞳座標を解くと、別の解へ飛ぶことがある）。エイミングで解けない光線と、主光線から
    /// つながっていない解（瞳が裏返っている所）の光線は、近軸の入射瞳で等間隔に並ぶとみる（どの値も有限）
    pub fn pupil_spread(&self, spec: ObjSpec, px: &[f64], py: &[f64], w: usize) -> PupilSpread {
        if let Some(g) = &self.aim_by {
            return g.pupil_spread(spec, px, py, w);
        }
        let half = self.paraxial().epd / 2.0;
        // 先頭は主光線
        let with_chief = |v: &[f64]| -> Vec<f64> { [&[0.0], v].concat() };
        let (qx, qy) = (with_chief(px), with_chief(py));
        let mut ex: Vec<f64> = qx.iter().map(|x| x * half).collect();
        let mut ey: Vec<f64> = qy.iter().map(|y| y * half).collect();
        let mut fail = vec![false; qx.len()];
        let geom = StartGeom::new(self, spec);
        let area = half * half;
        let mut scale = vec![Some(area); qx.len()];
        if self.aiming != Aiming::Off {
            self.aim(spec, &qx, &qy, &mut ex, &mut ey, &mut fail, w);
            let h = STEP * half.abs().max(1.0);
            // 光線 i の隣（x に ±h、y に ±h）の、絞りでの位置
            let near = |j: usize| {
                let (i, d) = (j / 4, [[h, 0.0], [-h, 0.0], [0.0, h], [0.0, -h]][j % 4]);
                geom.ray(ex[i] + d[0], ey[i] + d[1])
            };
            let at = self.at_stop(4 * qx.len(), &near, w);
            let (rx, ry) = self.stop_radius();
            // 入射瞳の座標の面積 / 正規化瞳の面積（裏返っていれば負）
            let one = |i: usize| -> Option<f64> {
                let [a, b, c, d] = [0, 1, 2, 3].map(|k| at[4 * i + k]);
                let (a, b, c, d) = (a?, b?, c?, d?);
                let det = (a[0] - b[0]) * (c[1] - d[1]) - (a[1] - b[1]) * (c[0] - d[0]);
                let r = 4.0 * h * h * rx * ry / det;
                (!fail[i] && r.is_finite()).then_some(r)
            };
            scale = (0..qx.len()).map(one).collect();
            let chief = scale[0].unwrap_or(area);
            for s in &mut scale {
                *s = s.filter(|s| s.signum() == chief.signum()).map(f64::abs);
            }
        }
        // 光線 i の入射瞳の座標と、面積の比
        let ray = |i: usize| match scale[i] {
            Some(s) => ([ex[i], ey[i]], s),
            None => ([qx[i] * half, qy[i] * half], area),
        };
        let (c, _) = ray(0);
        let k0 = geom.ray(c[0], c[1]).1;
        let normal = col(&geom.r0, 2);
        let (off, area) = (1..qx.len())
            .map(|i| {
                let (v, scale) = ray(i);
                match geom.kind {
                    StartKind::Point(p) => {
                        let (_, k) = geom.ray(v[0], v[1]);
                        let e = add(geom.o1, mv(&geom.r0, [v[0], v[1], geom.z]));
                        let r = norm(sub(e, p));
                        // 入射瞳の面の面積 1 を物点から見た立体角 cos / r²
                        let solid = dot(k, normal).abs() / (r * r);
                        (norm(cross(k0, k)), solid * scale)
                    }
                    _ => ((v[0] - c[0]).hypot(v[1] - c[1]), scale),
                }
            })
            .unzip();
        PupilSpread { off, area }
    }

    /// 光線 0..n（始点と方向は start）を絞りまで追った、絞りの局所座標の (x, y)。届かなければ None
    fn at_stop(
        &self,
        n: usize,
        start: &(dyn Fn(usize) -> (V3, V3) + Sync),
        w: usize,
    ) -> Vec<Option<[f64; 2]>> {
        const L: usize = batch::L;
        let plan = batch::Plan::new(self, self.frames(), w, self.stop(), false);
        let xy = |r: &RayOut| r.status.surf().is_none().then_some([r.xyz[0], r.xyz[1]]);
        let lanes = !plan.is_empty() && batch::use_for(n);
        // 組は入力の順に固定（端の足りない分は最後の光線を繰り返す）
        let group = |b: usize| -> [Option<[f64; 2]>; L] {
            let st: [(V3, V3); L] = std::array::from_fn(|l| start((b * L + l).min(n - 1)));
            if lanes {
                let r = batch::trace_lanes(&plan, &st.map(|s| s.0), &st.map(|s| s.1), None);
                std::array::from_fn(|l| xy(&r[l]))
            } else {
                st.map(|(p, k)| xy(&batch::trace_one_plain(&plan, p, k)))
            }
        };
        let nb = n.div_ceil(L);
        let g: Vec<_> = if n >= PAR_MIN_RAYS && !crate::par::sequential() {
            (0..nb)
                .into_par_iter()
                .with_min_len(PAR_CHUNK / L)
                .map(scoped(group))
                .collect()
        } else {
            (0..nb).map(group).collect()
        };
        let mut out: Vec<_> = g.into_iter().flatten().collect();
        out.truncate(n);
        out
    }
}
