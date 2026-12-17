//! 解析的な微分に、光線の始め方（入射瞳の位置・大きさ、エイミング）の動きを連鎖律で足す
//!
//! 着地点の微分（[`System::land_grad`]）と光路長の微分（[`System::opl_grad`]）は、開始の光線（位置・方向）を
//! 固定した微分。変数で入射瞳が動く系（絞りより前の面の曲率・厚さなど）では、同じ瞳座標の光線の始め方も動く。
//! その分を d(出力)/d(開始の光線) · d(開始の光線)/dp で足す。前の因子は着地点の微分と同じ逆伝播で一緒に求まり
//! （[`System::land_grad_start`]）、後の因子は変数を ±h ずらした系で開始の光線だけを求めた中心差分（追跡は
//! 最初の面まで）。系全体を追い直す差分より桁で軽い。

use lensbench_core::error::Result;
use lensbench_core::invalid;
use lensbench_core::landing::Sel;
use lensbench_core::param::{Kind, Param};
use lensbench_core::system::{Aiming, FieldSel, System, Trace};

/// 項の解析的な微分の変数（パラメータ）と、光線の始め方を動かす変数の ±h の系
pub(super) struct Dp<'a> {
    pub(super) ps: &'a [Param],
    /// 変数ごと: 始め方を動かすなら (+h の系, −h の系, h)
    pub(super) shift: Vec<Option<(&'a System, &'a System, f64)>>,
}

impl<'a> Dp<'a> {
    pub(super) fn len(&self) -> usize {
        self.ps.len()
    }

    fn moves(&self) -> bool {
        self.shift.iter().any(Option::is_some)
    }

    /// 開始の光線の微分（物体に固定した座標系、[光線][変数][X 3, K 3]）。始め方を動かさない変数は 0
    fn start_d(&self, field: FieldSel, px: &[f64], py: &[f64], w: usize) -> Result<Vec<f64>> {
        let n = px.len();
        let np = self.ps.len();
        let mut d = vec![0.0; n * np * 6];
        let active: Vec<(usize, &System, &System, f64)> = self
            .shift
            .iter()
            .enumerate()
            .filter_map(|(q, sh)| sh.map(|(a, b, h)| (q, a, b, h)))
            .collect();
        if active.is_empty() {
            return Ok(d);
        }
        if !lensbench_core::par::sequential()
            && active.len() >= 2
            && (n >= 4 || active[0].1.aiming != Aiming::Off)
        {
            let cols: Vec<(usize, Vec<f64>)> =
                lensbench_core::par::try_map(&active, |&(q, a, b, h)| -> Result<_> {
                    let (sa, sb) = (starts(a, field, px, py, w)?, starts(b, field, px, py, w)?);
                    let mut col = vec![0.0; n * 6];
                    for i in 0..n {
                        for c in 0..6 {
                            col[i * 6 + c] = (sa[i * 6 + c] - sb[i * 6 + c]) / (2.0 * h);
                        }
                    }
                    Ok((q, col))
                })?;
            for (q, col) in cols {
                for i in 0..n {
                    d[(i * np + q) * 6..(i * np + q + 1) * 6]
                        .copy_from_slice(&col[i * 6..(i + 1) * 6]);
                }
            }
            return Ok(d);
        }
        for &(q, a, b, h) in &active {
            let (sa, sb) = (starts(a, field, px, py, w)?, starts(b, field, px, py, w)?);
            for i in 0..n {
                for c in 0..6 {
                    d[(i * np + q) * 6 + c] = (sa[i * 6 + c] - sb[i * 6 + c]) / (2.0 * h);
                }
            }
        }
        Ok(d)
    }

    /// 着地点の微分（[`System::land_grad`] と同じ並び、成分は sel だけ）に始め方の動きを足したもの。t は s の
    /// (field, px, py, w) の記録つきの追跡
    pub(super) fn land(
        &self,
        s: &System,
        t: &Trace,
        field: FieldSel,
        (px, py): (&[f64], &[f64]),
        w: usize,
        sel: Sel,
    ) -> Result<Vec<f64>> {
        if !self.moves() {
            return s.land_grad_sel(t, w, self.ps, None, sel);
        }
        Ok(self.land_opl(s, t, field, (px, py), w, false, sel)?.0)
    }

    /// 着地点の微分と、want_opl なら光路長の微分（[`System::opl_grad`]、端点を固定）に、始め方の動きを足したもの。
    /// 光路長は始点が dX0 動くと −n0 K0·dX0（フェルマーの原理。方向の変化は 1 次で効かない）
    #[allow(clippy::too_many_arguments)]
    pub(super) fn land_opl(
        &self,
        s: &System,
        t: &Trace,
        field: FieldSel,
        (px, py): (&[f64], &[f64]),
        w: usize,
        want_opl: bool,
        sel: Sel,
    ) -> Result<(Vec<f64>, Vec<f64>)> {
        let np = self.ps.len();
        let moves = self.moves();
        let n = t.rays.len();
        if moves && (px.len() != n || py.len() != n) {
            invalid!(
                "launch derivatives: {} rays for {} pupil points",
                n,
                px.len()
            );
        }
        // 着地点と光路長の微分（光路長も同じ逆伝播で）
        let (mut g, mut go, b0) = if want_opl {
            s.land_opl_grad(t, w, self.ps, moves, sel)?
        } else if moves {
            let (g, b0) = s.land_grad_start(t, w, self.ps, None, sel)?;
            (g, Vec::new(), b0)
        } else {
            (
                s.land_grad_sel(t, w, self.ps, None, sel)?,
                Vec::new(),
                Vec::new(),
            )
        };
        if !moves {
            return Ok((g, go));
        }
        let d = self.start_d(field, px, py, w)?;
        let st = s.start_rays_fixed(t);
        let n0 = first_surface(s).map_or(1.0, |j| s.index_before(j, w));
        for i in 0..n {
            if t.rays[i].status.surf().is_some() {
                continue;
            }
            for q in 0..np {
                let dd = &d[(i * np + q) * 6..(i * np + q + 1) * 6];
                if dd.iter().all(|&v| v == 0.0) {
                    continue;
                }
                if dd.iter().any(|v| !v.is_finite()) {
                    invalid!("the launch of a ray can't be differentiated");
                }
                for y in 0..4 {
                    let b = &b0[(i * 4 + y) * 6..(i * 4 + y + 1) * 6];
                    g[(i * np + q) * 4 + y] += (0..6).map(|c| b[c] * dd[c]).sum::<f64>();
                }
                if want_opl {
                    let k0 = &st[i * 6 + 3..i * 6 + 6];
                    go[i * np + q] -= n0 * (0..3).map(|c| k0[c] * dd[c]).sum::<f64>();
                }
            }
        }
        Ok((g, go))
    }
}

/// 最初の無視しない面
fn first_surface(s: &System) -> Option<usize> {
    (1..s.surfaces.len()).find(|&j| !s.surfaces[j].ignore)
}

/// 系 s の (field, px, py, w) の開始の光線（物体に固定した座標系、[光線][X 3, K 3]）。追跡はしない
fn starts(s: &System, field: FieldSel, px: &[f64], py: &[f64], w: usize) -> Result<Vec<f64>> {
    s.launch_rays_fixed(field, px, py, w)
}

/// 変数 p の始め方の動きを連鎖律で足せるか（物点・物体面を動かすもの、系全体の量、玉・群は差分に任せる。
/// 着地点の微分は物点の動きを別に足すので、重ねない）
pub(super) fn chainable(p: Param) -> bool {
    p.surface().is_some_and(|j| j >= 1)
        && !matches!(p.kind, Kind::ObjX | Kind::ObjY)
        && !p.kind.is_global()
}
