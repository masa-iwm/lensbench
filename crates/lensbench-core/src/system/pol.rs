//! 偏光追跡の入口（面ごとの偏光の準備）

use super::*;
use crate::action::Action;

impl System {
    /// 偏光追跡での面ごとの処理を波長 w について用意する（境界の係数、Jones 行列、媒質の吸収）
    pub fn pol_surfaces(&self, w: usize, coat: &Coatings) -> Result<Vec<PolSurf>> {
        self.check_traceable()?;
        let (keys, before) = coating::media_keys(self);
        let wl = self.wavelengths[w];
        let mut out = Vec::with_capacity(self.surfaces.len());
        // 面の前の媒質の屈折率（[`System::index_before`] と同じ値を、面ごとに数え直さずに）
        let mut nb = self.n(0)[w];
        for (j, d) in self.surfaces.iter().enumerate() {
            let n_before = nb;
            if j > 0 && !d.ignore && !d.is_coord_break() {
                nb = self.n(j)[w];
            }
            let it = self
                .glasses
                .get(&before[j])
                .and_then(|g| coating::internal_t(g, wl));
            let kind = if d.ignore || j == 0 || d.is_coord_break() {
                PolKind::None
            } else {
                match d.action() {
                    Action::Jones(m) => {
                        let a = m.jones8(wl);
                        PolKind::Jones([
                            C64::new(a[0], a[1]),
                            C64::new(a[2], a[3]),
                            C64::new(a[4], a[5]),
                            C64::new(a[6], a[7]),
                        ])
                    }
                    Action::Paraxial { .. } | Action::User(_) => PolKind::None,
                    _ => match &keys[j] {
                        Some(k) => PolKind::Iface(
                            coat.prepare(
                                self,
                                k,
                                wl,
                                n_before,
                                match &d.reflect {
                                    Some(r) if d.is_mirror() => r.n[w],
                                    _ => self.n(j)[w],
                                },
                            )
                            .map_err(|e| e.at(self.surf_label(j)))?,
                        ),
                        None => PolKind::None,
                    },
                }
            };
            let mut ps = PolSurf::new(kind, it);
            if let PolKind::Iface(f) = &ps.kind {
                ps.tab = coat.stack_table(f);
            }
            // 利用者定義の面・形の位置ごとの Jones
            if !d.ignore && j > 0 && !d.is_coord_break() {
                ps.user_jones = match d.action() {
                    Action::User(Some(u)) => crate::trace::UserJones::of_surf(u, wl),
                    _ => d
                        .user_shape()
                        .and_then(|u| crate::trace::UserJones::of_shape(u, wl)),
                };
            }
            if !d.ignore && j > 0 && !d.is_coord_break() {
                ps.density = d.density.clone();
            }
            if !d.ignore && j > 0 {
                ps.cry = match &d.bire {
                    Some(Bire::In { mode, axis, ne }) => {
                        let ne = ne.get(w).copied().ok_or_else(|| {
                            Error::Invalid(format!(
                                "{}: no index for the extraordinary material {}",
                                self.surf_label(j),
                                Bire::e_name(&d.mat.name())
                            ))
                        })?;
                        Some(CryKind::In {
                            mode: *mode,
                            axis: *axis,
                            no: self.n(j)[w],
                            ne,
                        })
                    }
                    Some(Bire::Out) => Some(CryKind::Out),
                    None => None,
                };
            }
            out.push(ps);
        }
        // 板どうしの貼り合わせ: 出口の面の厚さが 0 で、次の有効な面が同じ形・同じ座標の膜のない入口なら、
        // 境界は 1 つとして出口の面で係数を 1 回かける
        for j in 1..self.surfaces.len() {
            let d = &self.surfaces[j];
            if !matches!(out[j].cry, Some(CryKind::Out)) || d.is_mirror() || d.t != 0.0 {
                continue;
            }
            if !matches!(d.after, After::None) {
                continue;
            }
            let Some(k) = (j + 1..self.surfaces.len()).find(|&k| !self.surfaces[k].ignore) else {
                continue;
            };
            let e = &self.surfaces[k];
            let same_shape = e.typ() == d.typ()
                && e.c == d.c
                && e.k == d.k
                && e.asph() == d.asph()
                && e.cx() == d.cx()
                && e.x_section() == d.x_section()
                && e.xy() == d.xy()
                && d.figure_error.is_none()
                && e.figure_error.is_none()
                && d.zern().is_none()
                && d.grid().is_none()
                && e.zern().is_none()
                && e.grid().is_none();
            if e.is_mirror() || !e.coat.is_empty() || e.before.is_some() || !same_shape {
                continue;
            }
            if let Some(CryKind::In { axis, no, ne, .. }) = out[k].cry {
                out[j].cement = Some((axis, no, ne));
                out[k].cemented = true;
            }
        }
        Ok(out)
    }

    /// 偏光追跡: 入力の偏光 pol.pols（物体の座標系の (Ex, Ey)）ごとの電場を、最後の面の局所座標で返す。
    /// pol.phase なら伝搬の位相 exp(−i k OPL) 込み（OpticStudio の偏光追跡と同じ約束）。phase = false なら
    /// 膜・境界・Jones 面の振幅と位相だけ（光路長は `trace.rays[i].opl` にある）
    pub fn try_trace_pol(
        &self,
        field: FieldSel,
        px: &[f64],
        py: &[f64],
        w: Option<usize>,
        pol: PolIn,
    ) -> Result<PolTrace> {
        let w = w.unwrap_or(self.primary);
        let (hx, hy) = self.field_sel_norm(field, w)?;
        let spec = self.object_spec(hx, hy)?;
        let vig = self.vig_factors(hx, hy)?;
        self.trace_pol_spec(
            spec,
            px,
            py,
            w,
            TraceOpts::new().vig(vig).hxy((hx, hy)),
            pol,
        )
    }

    /// 物体の指定（物点・方向）と瞳座標の偏光追跡（[`Self::try_trace_pol`] の物体を直接与える形）。
    /// o はケラレ係数・止める面・面ごとの記録・視野（[`Self::trace_spec`] と同じ。o.vig が None なら視野 o.hxy のもの）
    pub fn trace_pol_spec(
        &self,
        spec: ObjSpec,
        px: &[f64],
        py: &[f64],
        w: usize,
        o: TraceOpts,
        pol: PolIn,
    ) -> Result<PolTrace> {
        let ps = self.pol_surfaces(w, pol.coat)?;
        let (mut t, e, err) = self.trace_spec_inner(
            spec,
            px,
            py,
            w,
            o.vig,
            o.upto,
            o.record,
            o.hxy,
            Some((pol, &ps)),
        );
        if let Some(e) = err {
            return Err(e);
        }
        t.hx_hy = o.hxy.unwrap_or((0.0, 0.0));
        Ok(PolTrace { trace: t, e })
    }
}

/// 入力の偏光 (Jx, Jy) から入射の電場を作る基底（物体の座標系で測る）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PolBasis {
    /// (Jx, Jy, 0) を光線に垂直な面へ射影する（規格化しない。斜めの光線では射影の分だけ弱い。OpticStudio の偏光追跡と同じ）
    #[default]
    Projected,
    /// 光線に垂直な面の正規直交の基底 e_x' = x の射影を規格化したもの、e_y' = k × e_x' で E = Jx·e_x' + Jy·e_y'
    /// （OpticStudio の系の偏光と同じ、2026 R1.01 で実測）。|E|² = |Jx|² + |Jy|²
    Orthonormal,
}

impl PolBasis {
    /// 向き k（大域の単位ベクトル）の光線の、入射の電場（大域）。r は物体の座標系の向き
    pub fn field(self, j: [C64; 2], r: &M3, k: V3) -> CV3 {
        match self {
            PolBasis::Projected => {
                let e: CV3 = [0, 1, 2].map(|c| j[0] * r[c][0] + j[1] * r[c][1]);
                let ek = e[0] * k[0] + e[1] * k[1] + e[2] * k[2];
                [0, 1, 2].map(|c| e[c] - ek * k[c])
            }
            PolBasis::Orthonormal => {
                // 物体の座標系で作って大域へ回す。kz で割らないので、視野が 90° でも、それを超えても連続
                let [kx, ky, kz] = mtv(r, k);
                let s = ky.hypot(kz);
                let ex = if s > X_AXIS {
                    [s, -kx * ky / s, -kx * kz / s]
                } else {
                    // 光線が x 軸に沿うと x の射影が無い。kz > 0 の側から近づいたときの向き
                    [0.0, 0.0, -kx.signum()]
                };
                let (gx, gy) = (mv(r, ex), mv(r, cross([kx, ky, kz], ex)));
                [0, 1, 2].map(|c| j[0] * gx[c] + j[1] * gy[c])
            }
        }
    }
}

/// 光線が x 軸に沿うとみなす、x 軸との角の正弦（丸めの大きさより十分大きく、扱う視野の刻みより十分小さい）
const X_AXIS: f64 = 1e-12;

/// 偏光追跡の入力: 入力の偏光（物体の座標系の (Ex, Ey)、基底 basis）、膜、伝搬の位相をかけるか
#[derive(Debug, Clone, Copy)]
pub struct PolIn<'a> {
    pub pols: &'a [[C64; 2]],
    pub coat: &'a Coatings,
    /// 伝搬の位相 exp(−i k OPL) をかける（既定 true）
    pub phase: bool,
    /// 入射の電場の作り方（既定は射影）
    pub basis: PolBasis,
}

impl<'a> PolIn<'a> {
    pub fn new(pols: &'a [[C64; 2]], coat: &'a Coatings) -> Self {
        Self {
            pols,
            coat,
            phase: true,
            basis: PolBasis::default(),
        }
    }
    /// 入射の電場を基底 basis で作る
    pub fn basis(mut self, basis: PolBasis) -> Self {
        self.basis = basis;
        self
    }
    /// 伝搬の位相をかけない
    pub fn no_phase(self) -> Self {
        self.phase(false)
    }
    pub fn phase(mut self, phase: bool) -> Self {
        self.phase = phase;
        self
    }
}

/// 偏光で追う区間の準備（[`System::pol_path`]）
pub struct PolPath<'a> {
    plan: batch::Plan<'a>,
    /// 終わりの電場を大域へ戻す、最後に通る面の向き（通る面が無ければ、電場は大域のまま）
    rot: Option<M3>,
}

/// 偏光の光線 1 本の状態（大域の位置・方向・電場）。経路を区切って追うのに使う（[`System::pol_ray_launch`]・
/// [`System::pol_ray_from`]。ゴーストの一覧が、組ごとに系を作らずに往路・戻りを使い回すため）
#[derive(Debug, Clone)]
pub struct PolRay {
    /// 最後の面の上の大域の位置
    pub p: V3,
    /// 最後の面の後の大域の方向
    pub k: V3,
    /// 偏光の入力ごとの電場（大域の座標、伝搬の位相なし）
    pub e: Vec<[C64; 3]>,
    pub status: RayStatus,
    /// けられた面（0 = けられていない）
    pub vig: usize,
    /// 係数を求められなかったときの誤り（膜の表の範囲外など。電場は NaN）
    pub err: Option<Error>,
}

impl System {
    /// 視野 field の主光線（瞳の中心）を偏光 pols（物体の座標系の (Ex, Ey)）で出し、面 last まで追う
    /// （[`System::try_trace_pol`] の 1 本と同じ光線。ps は [`System::pol_surfaces`]、伝搬の位相はかけない）
    pub fn pol_ray_launch(
        &self,
        field: FieldSel,
        w: usize,
        last: usize,
        pols: &[[C64; 2]],
        ps: &[PolSurf],
    ) -> Result<PolRay> {
        let (hx, hy) = self.field_sel_norm(field, w)?;
        let spec = self.object_spec(hx, hy)?;
        let vig = self.vig_factors(hx, hy)?;
        let l = Launch::Pupil {
            spec,
            signed: false,
            px: &[0.0],
            py: &[0.0],
            vig: Some(vig),
            hxy: Some((hx, hy)),
        };
        let (st, fail) = self.launch_rays(&l, w);
        let fr = self.frames();
        if fail[0] {
            return Ok(PolRay {
                p: [f64::NAN; 3],
                k: [f64::NAN; 3],
                e: vec![[C64::new(f64::NAN, f64::NAN); 3]; pols.len()],
                status: RayStatus::AimFailed { stop: self.stop() },
                vig: 0,
                err: None,
            });
        }
        let (p, k) = st[0];
        let e = pols
            .iter()
            .map(|&a| PolBasis::Projected.field(a, &fr.obj.r, k))
            .collect();
        let path = self.pol_path(1, last, w)?;
        Ok(self.pol_ray_along(
            &path,
            &PolRay {
                p,
                k,
                e,
                status: RayStatus::Ok,
                vig: 0,
                err: None,
            },
            ps,
        ))
    }

    /// 面 from から last までを偏光で追う準備（[`System::pol_ray_along`]。同じ区間を何本も追うときに使い回す）
    pub fn pol_path(&self, from: usize, last: usize, w: usize) -> Result<PolPath<'_>> {
        if from == 0 || from > last || last > self.image() {
            invalid!("surfaces {from} to {last} (1 to the image)");
        }
        let mut plan = batch::Plan::new_range(self, w, from, last, self.floating_clip)?;
        if self.mech_clip && !self.mechanics.is_empty() {
            plan = plan.with_mech(self.frames());
        }
        // 無視の面には座標系が無い（通らない）ので、その前の通る面の向き
        let fr = self.frames();
        let on = |&j: &usize| !self.surfaces[j].ignore && fr.surf[j].is_some();
        let at = (from..=last).rev().find(on);
        // 光路長（位相）は使わない
        Ok(PolPath {
            plan: plan.without_opl(),
            rot: at.and_then(|j| fr.surf[j]).map(|f| f.r),
        })
    }

    /// 面 from の前の媒質の中の状態 r（大域、[`PolRay`]）から面 last まで偏光追跡する（from より前の面は通らない。
    /// ps は [`System::pol_surfaces`]）。GRIN の媒質・異常光の板の中からは始められない
    pub fn pol_ray_from(
        &self,
        from: usize,
        last: usize,
        r: &PolRay,
        w: usize,
        ps: &[PolSurf],
    ) -> Result<PolRay> {
        Ok(self.pol_ray_along(&self.pol_path(from, last, w)?, r, ps))
    }

    /// 状態 r（面 path の始めの面の前の媒質の中、大域）から path の区間を偏光追跡する
    pub fn pol_ray_along(&self, path: &PolPath, r: &PolRay, ps: &[PolSurf]) -> PolRay {
        let (plan, p, k, e) = (&path.plan, r.p, r.k, r.e.clone());
        let np = e.len();
        let mut lanes = batch::PolLanes::<1>::new(e, np, ps);
        let r = batch::trace_one_pol(plan, p, k, None, &mut lanes);
        // 電場は最後の面の局所座標 → 大域へ
        let e = lanes
            .e
            .iter()
            .map(|x| match path.rot {
                Some(m) => [0, 1, 2].map(|c| m[c][0] * x[0] + m[c][1] * x[1] + m[c][2] * x[2]),
                None => *x,
            })
            .collect();
        let [err] = lanes.err;
        PolRay {
            p: r.p,
            k: r.k,
            e,
            status: r.status,
            vig: r.vig,
            err,
        }
    }
}
