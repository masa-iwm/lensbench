//! 面の誤差を、矢高を次の面に足す面（OpticStudio の Composite、足す面）で書く。
//!
//! 書く前に、誤差のある面（受ける面）の前に足す面を入れた系にする（[`expand`]）。足す面は、厚さ 0・前と同じ媒質の
//! Zernike Sag・Grid Sag の面（[`Surface::is_sag_only`]）。値がコンフィグで変わる誤差は、
//! 足す面の係数（PRAM）と無視（IGNR）の行になる。

use lensbench_core::biconic::XyPoly;
use lensbench_core::configs::ConfigRow;
use lensbench_core::error::Result;
use lensbench_core::figure::{
    sum_of_terms, terms_of_polynomial, ErrorGrid, FigureError, Parts, SAG_ONLY,
};
use lensbench_core::freeform::{GridSag, ZernSag};
use lensbench_core::param::{Kind, Param};
use lensbench_core::solves::SolveKind;
use lensbench_core::surface::{Form, Material, SurfType, Surface};
use lensbench_core::system::System;
use std::sync::Arc;

/// 足す面の矢高を受けられる面の種類か（OpticStudio 2026 R1.01 で、どの種類に足せるかを確かめた。複屈折材の板は不可）
fn type_takes(d: &Surface) -> bool {
    d.bire.is_none()
        && matches!(
            d.typ(),
            SurfType::Standard
                | SurfType::EvenAsph
                | SurfType::OddAsph
                | SurfType::Toroidal
                | SurfType::ZernikeStd
                | SurfType::ZernikeFringe
                | SurfType::GridSag
                | SurfType::Irregular
                | SurfType::TiltSurf
                | SurfType::BiconicXy
        )
}

/// 面 k の誤差を .zmx に書けるか（像面は足す面の矢高を受けられない）
pub(super) fn can_take(s: &System, k: usize) -> bool {
    k > 0 && k != s.image() && type_takes(&s.surfaces[k])
}

/// 面 k は、書いた誤差が OpticStudio の近軸の量に入ってしまうか（正規化半径で止まる項の Z4 と、双一次のグリッド。
/// ほかは [`addons`] で近軸に入らない形にする）
pub(super) fn moves_paraxial(s: &System, k: usize) -> bool {
    let e = s.surfaces[k].figure_error.as_ref();
    has_error(s, k)
        && e.filter(|e| e.on()).is_some_and(|e| {
            let p = e.parts();
            p.zern
                .iter()
                .any(|z| !z.extrapolate && z.coef.get(3).is_some_and(|a| *a != 0.0))
                || p.grid.is_some_and(|g| g.data.linear)
        })
}

/// 縁の厚さのソルブを値で書く面か。OpticStudio の縁は次の面までで、足す面が入ると次の面が変わり、足した矢高も入る
pub(super) fn edge_as_value(s: &System, k: usize) -> bool {
    has_error(s, k) || k < s.image() && has_error(s, k + 1)
}

/// 面 k に .zmx に書く誤差があるか
fn has_error(s: &System, k: usize) -> bool {
    let d = &s.surfaces[k];
    d.figure_error.is_some() && !d.ignore && can_take(s, k)
}

/// 誤差の行のうち、.zmx に書けないもの（格子の大きさ・倍率・角度）か
pub(super) fn row_lost(s: &System, p: Param) -> bool {
    let k = p.surface().filter(|k| *k < s.surfaces.len());
    k.is_none_or(|k| {
        let e = s.surfaces[k].figure_error.as_ref();
        // 面を無視している構成があっても、どれかの構成で書ければよい
        !(can_take(s, k) && e.is_some())
            || e.is_some_and(|e| e.grid().is_some())
                && matches!(p.kind, Kind::ErrSize | Kind::ErrScale | Kind::ErrAngle)
    })
}

/// s を書くと、誤差のある面の前に入る足す面で、面の番号が変わるか
pub(super) fn renumbers(s: &System) -> Result<bool> {
    let n = s.surfaces.len();
    Ok(expand(vec![s.clone()])?[0].surfaces.len() != n)
}

/// 面 k は、足す面の場所に使える何もしない面か: 無視する平らな面で、消えて困る値が無く、ピックアップ・ソルブ・コンフィグの
/// 行のどれも指していない
fn spare(s: &System, k: usize) -> bool {
    let d = &s.surfaces[k];
    let blank = Surface {
        ignore: true,
        comment: d.comment.clone(),
        semi: d.semi,
        semi_auto: d.semi_auto,
        ..Default::default()
    };
    let mut rows = s.configs.iter().flat_map(|c| &c.rows);
    *d == blank
        && !s.pickups.iter().any(|p| p.src == k || p.dst == k)
        && !s.solves.iter().any(|q| q.surf == k)
        && !rows.any(|r| r.param.surface() == Some(k))
}

/// 誤差のある面の前に足す面を入れた系。面の数が同じ系どうしは、足す面の並びもそろえる（値の違いを行にできるように）
pub(super) fn expand(ss: Vec<System>) -> Result<Vec<System>> {
    let any = |s: &System| (0..s.surfaces.len()).any(|k| has_error(s, k));
    if !ss.iter().any(any) {
        return Ok(ss);
    }
    if ss.iter().any(|s| s.surfaces.len() != ss[0].surfaces.len()) {
        return ss
            .into_iter()
            .map(|s| Ok(expand(vec![s])?.remove(0)))
            .collect();
    }
    let table = match &ss[..] {
        [s] => s.configs.clone(),
        _ => None,
    };
    // 誤差の値の組（系ごとか、1 つの系の構成ごと）
    let states = match &table {
        Some(c) => (1..=c.n).map(|k| ss[0].config(k)).collect::<Result<_>>()?,
        None => ss.clone(),
    };
    let now = table.as_ref().map_or(0, |c| c.active - 1);
    // 構成ごとの系は表を持たないので、表の行は元の系で見る
    let whole = ss.clone();
    let mut out: Vec<_> = ss.into_iter().map(|s| s.into_prescription()).collect();
    for k in (1..states[0].surfaces.len()).rev() {
        if !states.iter().any(|s| has_error(s, k)) {
            continue;
        }
        let of = |s: &System| {
            let e = s.surfaces[k].figure_error.clone();
            e.filter(|_| has_error(s, k))
        };
        let r = states
            .iter()
            .map(|s| s.surfaces[k].semi)
            .fold(0.0, f64::max);
        let r = if r > 0.0 { r } else { 1.0 };
        let adds = addons(&states.iter().map(of).collect::<Vec<_>>(), r);
        let n = adds[0].len();
        // 前に続く、何もしない無視する面は、その場所を足す面に使う（読み戻しても面の番号が変わらないように）
        let can = |j: usize| whole.iter().chain(&states).all(|s| spare(s, j));
        let free = (0..n).take_while(|i| k > i + 1 && can(k - i - 1)).count();
        for (i, p) in out.iter_mut().enumerate() {
            let base = p.surfaces[k].clone();
            p.solves.retain(|q| {
                !(matches!(q.kind, SolveKind::Edge { .. }) && (q.surf == k || q.surf + 1 == k))
            });
            let mut v = adds[if table.is_some() { now } else { i }].clone();
            for d in &mut v {
                d.semi = base.semi;
                d.semi_auto = base.semi_auto;
                d.mat = Material::Inherit;
                d.comment = format!("{SAG_ONLY}Figure error");
            }
            p.surfaces[k].figure_error = None;
            for (j, mut d) in v.drain(..free).enumerate() {
                let old = &mut p.surfaces[k - free + j];
                if !old.comment.is_empty() {
                    d.comment = format!("{SAG_ONLY}{}", old.comment);
                }
                *old = d;
            }
            p.insert_surfaces(k, v);
        }
        if let (Some(_), Some(c)) = (&table, &mut out[0].configs) {
            let base = k + n - free;
            c.rows
                .retain(|r| !(r.param.surface() == Some(base) && r.param.kind.is_figure_error()));
            for i in 0..n {
                let ds: Vec<&Surface> = adds.iter().map(|v| &v[i]).collect();
                c.rows.extend(rows(base - n + i, &ds));
            }
        }
    }
    out.into_iter().map(|p| p.build_raw()).collect()
}

/// 足す面 j の、コンフィグで変わる値の行
fn rows(j: usize, ds: &[&Surface]) -> Vec<ConfigRow> {
    let top = ds.iter().filter_map(|d| d.zern()).map(|z| z.coef.len());
    let coef =
        |d: &Surface, i: usize| (d.zern()).map_or(0.0, |z| z.coef.get(i).copied().unwrap_or(0.0));
    let terms = (0..top.max().unwrap_or(0)).map(|i| {
        let v: Vec<f64> = ds.iter().map(|d| coef(d, i)).collect();
        (Kind::Zern(i as u16 + 1), v)
    });
    let r4 = ds.iter().map(|d| d.asph().get(1).copied().unwrap_or(0.0));
    let r4 = (Kind::Asph(1), r4.collect());
    let off = ds.iter().map(|d| f64::from(u8::from(d.ignore))).collect();
    std::iter::once((Kind::Ignore, off))
        .chain(std::iter::once(r4))
        .chain(terms)
        .filter(|(_, v)| v.iter().any(|x| *x != v[0]))
        .map(|(kind, values)| ConfigRow {
            param: Param::new(j, kind),
            values,
            names: Vec::new(),
            picks: Vec::new(),
        })
        .collect()
}

/// 面 k の誤差は、回したグリッドを x・y に沿ったグリッドに取り直して書くか（[`turned_grid`]）
pub(super) fn resamples(s: &System, k: usize) -> bool {
    let e = s.surfaces[k].figure_error.as_ref();
    has_error(s, k) && e.is_some_and(|e| e.grid().is_some() && e.angle() != 0.0)
}

/// 頂点のまわりに deg [deg]（x から y へ）回したグリッドを、x・y に沿った半分の間隔のグリッドに取り直したもの。値と傾きは
/// 点の上で元のグリッドと同じ。
///
/// 足す面のチルトでも回せるが、OpticStudio はチルトのある足す面の矢高を光線が頂点の平面を通る位置で求め、一緒に足す
/// ほかの面の傾きまで回すので使わない
///
/// グリッドの外は 0 なので、そのままでは縁に掛かる升目の補間が縁の内側まで乱れる。縁から升目 1 つ分は縁の値と傾きで延ばす
fn turned_grid(g: &GridSag, deg: f64) -> GridSag {
    const MOST: f64 = 500.0; // 片側の点の数の上限
    let (sn, cs) = deg.to_radians().sin_cos();
    let (gw, gh) = (
        0.5 * (g.nx - 1) as f64 * g.dx,
        0.5 * (g.ny - 1) as f64 * g.dy,
    );
    let (w, h) = (gw * cs.abs() + gh * sn.abs(), gw * sn.abs() + gh * cs.abs());
    let step = (0.5 * g.dx.min(g.dy)).max(w.max(h) / MOST);
    // 丸めで 1 点増えないように、わずかに小さく見る
    let half = |v: f64| (v / step - 1e-9).ceil() as usize + 2;
    let (nx, ny) = (2 * half(w) + 1, 2 * half(h) + 1);
    let (xdec, ydec) = (g.xdec * cs - g.ydec * sn, g.xdec * sn + g.ydec * cs);
    let at = |x: f64, y: f64| {
        let (p, q) = (x * cs + y * sn, y * cs - x * sn);
        let (a, b) = (
            p.clamp(g.xdec - gw, g.xdec + gw),
            q.clamp(g.ydec - gh, g.ydec + gh),
        );
        if (p - a).hypot(q - b) > 1.5 * step {
            return Some([0.0; 3]);
        }
        let (z, u, v) = g.eval(a, b)?;
        Some([
            z + u * (p - a) + v * (q - b),
            u * cs - v * sn,
            u * sn + v * cs,
        ])
    };
    let points = (0..nx * ny).map(|k| {
        let x = xdec + ((k % nx) as f64 - half(w) as f64) * step;
        let y = ydec + ((k / nx) as f64 - half(h) as f64) * step;
        let d = 1e-3 * step;
        let zx = |y: f64| at(x, y).map_or(0.0, |v| v[1]);
        let zxy = (zx(y + d) - zx(y - d)) / (2.0 * d);
        at(x, y).map(|[z, zx, zy]| [z, zx, zy, zxy])
    });
    let points: Vec<Option<[f64; 4]>> = points.collect();
    GridSag {
        nx,
        ny,
        dx: step,
        dy: step,
        xdec,
        ydec,
        nodata: points.iter().map(|p| p.is_none()).collect(),
        z: points.into_iter().map(Option::unwrap_or_default).collect(),
        linear: g.linear,
        cells: Default::default(),
    }
}

/// グリッドの頂点の曲率（x・y の向き。OpticStudio の近軸の量に入る分）。双一次のグリッドは決まらないので None
fn grid_power(p: &Parts) -> Option<[f64; 2]> {
    let grid = p.grid.as_ref().filter(|g| !g.data.linear)?;
    let d = Surface {
        form: Form::GridSag {
            asph: Vec::new(),
            grid: Some(grid.data.clone()),
            grid_file: String::new(),
            zern: None,
        },
        ..Default::default()
    };
    let s = d.nominal();
    // 丸めの誤差だけの曲率は無いものとする
    let (g, z) = (&grid.data, grid.data.z.iter().flatten());
    let top = z.fold(0.0f64, |m, v| m.max(v.abs())) / (g.dx * g.dy);
    Some([s.paraxial_curv_x(), s.paraxial_curv()])
        .filter(|c| c.iter().any(|c| c.abs() > 1e-10 * top))
}

/// 頂点の曲率 c（x・y の向き）を打ち消す x²・y² の項の面。r は正規化半径
fn cancel(c: [f64; 2], r: f64) -> Form {
    let a = c.map(|c| -0.5 * c * r * r);
    let xy = XyPoly::from_terms(r, &[(2, 0, a[0]), (0, 2, a[1])]);
    Form::BiconicXy {
        x: None,
        xy: Some(Arc::new(xy.expect("finite terms of degree 2"))),
    }
}

/// 項の並びの、いちばん多い項の数
fn most_terms<'a>(zs: impl Iterator<Item = &'a ZernSag>) -> usize {
    zs.map(|z| z.coef.len()).max().unwrap_or(0)
}

/// 項 z と、r² から始まる r の偶数べきの係数 asph の面。項の数は n にそろえる（足りない項は 0。項の数はコンフィグの行に無い）
fn zern_form(z: ZernSag, n: usize, asph: Vec<f64>) -> Form {
    let mut a = z.coef.clone();
    a.resize(n, 0.0);
    let (fringe, zern) = (z.fringe, Some(Arc::new(z.with_coef(a))));
    if fringe {
        Form::ZernikeFringe { asph, zern }
    } else {
        Form::ZernikeStd { asph, zern }
    }
}

/// 項 z（中心は頂点）と同じ矢高を、近軸の量に入る Z4 を使わずに書いた項と、r⁴ の係数:
/// ρ² = ρ⁴ + 1/6 − (6ρ⁴ − 6ρ² + 1)/6 なので、r⁴ の項と、一定の項、6ρ⁴ − 6ρ² + 1 の項（Standard の 11 番・Fringe の 9 番）にする
fn without_power(z: ZernSag) -> (ZernSag, f64) {
    let mut a = z.coef.clone();
    let z4 = a.get(3).copied().unwrap_or(0.0);
    // (Z4 の大きさ, 6ρ⁴ − 6ρ² + 1 の項の番号と大きさ)
    let (g4, n, gn) = if z.fringe {
        (1.0, 9, 1.0)
    } else {
        (3f64.sqrt(), 11, 5f64.sqrt())
    };
    let mut r4 = 0.0;
    if z4 != 0.0 {
        let p = 2.0 * g4 * z4; // ρ² の係数
        a.resize(a.len().max(n), 0.0);
        a[3] = 0.0;
        a[0] += p / 6.0 - g4 * z4;
        a[n - 1] -= p / (6.0 * gn);
        r4 = p / z.norm.powi(4);
    }
    (z.with_coef(a), r4)
}

/// 誤差の組（同じ面の、系・構成ごと）を、並びの同じ足す面にする。誤差の無い組・効かない組の足す面は無視する面にする
///
/// OpticStudio は足す面の Z4・r²・x²・y² の項とグリッドの頂点の曲率を近軸の量に入れる（ほかの項の ρ² の分は入れない）。
/// 面の誤差は近軸に入れないので、Z4 は入らない項で書き（[`without_power`]）、グリッドの分は x²・y² の項の足す面で
/// 打ち消して、同じ矢高を Zernike の項で戻す。r は項の無い面の正規化半径
fn addons(es: &[Option<Arc<FigureError>>], r: f64) -> Vec<Vec<Surface>> {
    let flat = |g: &GridSag| g.z.iter().flatten().all(|v| *v == 0.0);
    let parts = |e: &Option<Arc<FigureError>>| {
        let mut p = e.as_ref()?.parts();
        // 倍率 0 のグリッドは無い物とする（ほかの組のグリッドの足す面を無視する）
        p.grid = p.grid.filter(|g| !flat(&g.data));
        if let Some(g) = p.grid.as_mut().filter(|_| p.grid_angle != 0.0) {
            *g = ErrorGrid {
                data: Arc::new(turned_grid(&g.data, p.grid_angle)),
                file: String::new(),
            };
        }
        Some(p)
    };
    let parts: Vec<Option<Parts>> = es.iter().map(parts).collect();
    let power: Vec<Option<[f64; 2]>> = parts.iter().map(|p| grid_power(p.as_ref()?)).collect();
    let on: Vec<bool> = es
        .iter()
        .map(|e| e.as_ref().is_some_and(|e| e.on()))
        .collect();
    let terms = |p: &Option<Parts>, extrapolate: bool| -> Vec<ZernSag> {
        let all = p.iter().flat_map(|p| p.zern.iter().cloned());
        all.filter(|z| z.extrapolate == extrapolate).collect()
    };
    let mut out: Vec<Vec<Surface>> = vec![Vec::new(); es.len()];
    let mut push = |forms: Vec<Option<Form>>| {
        let Some(any) = forms.iter().flatten().next().cloned() else {
            return;
        };
        for (i, f) in forms.into_iter().enumerate() {
            out[i].push(Surface {
                ignore: !on[i] || f.is_none(),
                form: f.unwrap_or_else(|| any.clone()),
                ..Default::default()
            });
        }
    };
    let inside: Vec<Option<ZernSag>> = parts.iter().map(|p| terms(p, false).pop()).collect();
    let n = most_terms(inside.iter().flatten());
    push(
        (inside.into_iter())
            .map(|z| Some(zern_form(z?, n, Vec::new())))
            .collect(),
    );
    // 正規化半径の外にも続く項は、どの組も同じ円の 1 つの並びにする
    let all = parts.iter().zip(&power).map(|(p, c)| {
        let mut v = terms(p, true);
        let at = v.first().map_or(r, |z| z.norm);
        v.extend(c.map(|[x, y]| {
            let f = |u: f64, w: f64| 0.5 * (x * u * u + y * w * w);
            terms_of_polynomial(f, 2, [0.0; 2], at)
        }));
        v
    });
    let all: Vec<Vec<ZernSag>> = all.collect();
    if let Some(a) = all.iter().flatten().next() {
        let frame = |z: &ZernSag| (z.fringe, z.norm, z.dx, z.dy);
        let alike = all.iter().flatten().all(|z| frame(z) == frame(a));
        let mut unit = a.clone().with_coef(Vec::new());
        unit.fringe &= alike && [a.dx, a.dy] == [0.0; 2];
        [unit.dx, unit.dy] = [0.0; 2];
        let sums = all.iter().map(|v| {
            let v: Vec<ZernSag> = std::iter::once(&unit).chain(v).cloned().collect();
            without_power(sum_of_terms(&v).expect("at least one set of terms"))
        });
        let sums: Vec<(ZernSag, f64)> = sums.collect();
        let n = most_terms(sums.iter().map(|s| &s.0));
        push(
            (sums.into_iter())
                .map(|(z, r4)| Some(zern_form(z, n, vec![0.0, r4])))
                .collect(),
        );
    }
    push(power.iter().map(|c| c.map(|c| cancel(c, r))).collect());
    push(
        parts
            .iter()
            .map(|p| {
                let g = p.as_ref()?.grid.clone()?;
                Some(Form::GridSag {
                    asph: Vec::new(),
                    grid: Some(g.data),
                    grid_file: g.file,
                    zern: None,
                })
            })
            .collect(),
    );
    out
}
