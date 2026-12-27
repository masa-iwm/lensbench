//! 系をまたぐ物理光学の伝搬（OpticStudio の Physical Optics Propagation に当たる）。
//!
//! 初期ビーム（[`StartBeam`]）を始めの面の接平面の上（始めの面の前の媒質の中）に置き、始めの面から終わりの面まで
//! 面ごとに次の 2 つを繰り返す（OpticStudio の POP と同じく、始めの面の開口・屈折も通す。結果は終わりの面の後）。
//!
//! 1. 自由空間: 場のある平面から、それと平行で次の面とビームの軸（中心からパイロットの向きに進む光線）の交点を
//!    通る平面まで、一様な媒質の中を [`pop::propagate`]（Fresnel・角スペクトル・Rayleigh-Sommerfeld）で伝える。
//! 2. 面: 格子の点ごとに、その点の波面の向き（パイロットの傾き・曲率と、残りの位相の傾き）の光線を実光線の追跡
//!    （[`System::trace_from`]。非球面・自由曲面・鏡・座標ブレークを含めて系の追跡と同じ）で面に当てて屈折・反射させ、
//!    出射側の平面（軸の光線の出射の向きに垂直で交点を通る平面）まで進める（面より手前なら負の距離）。場を写す先は、
//!    光束全体の波面（傾きと曲率。[`mean_slope`]）の向きの光線の着地点。光路長（波面に沿って着地点から写す先へ戻す）を
//!    位相に、写す先の格子の伸び縮みを振幅に入れ（パワーを保つ）、出射側の平面の等間隔の格子に補間する。
//!    面の開口（明示の開口。浮動の開口は見ない）は面の上の交点で掛ける。
//!
//! 機構部品の壁（系の `mech_clip` が入のとき）は、間の平面（穴の両端）と面の上で掛ける（[`parts`]）。初期ビームを置く面より前の部品は見ない。
//!
//! 面の作用は「面の接平面の前後で光線を追う薄い板」と同じ近似で、面の中の回折（面の矢高の分の伝搬で場が
//! 横にずれる分）は光線の曲がりとして入る。終わりの面では、出射側の平面の代わりに面の接平面（局所座標の z = 0）に
//! 着地させ、結果を面の局所座標の x・y で返す。
//!
//! 位相の約束・パイロットの持ち方は [`pop`] と同じ（全体の場は u·exp(−i k (パイロットの光路長))）。

mod map;
mod parts;

use self::map::{bilinear_map, cell_area, local_jacobian, mean_slope};
use self::parts::{Parts, NEGLIGIBLE};
use crate::pop::{self, Beam, OutGrid, Pilot, PopMethod, RayBeamOpts};
use lensbench_core::coating::C64;
use lensbench_core::error::Result;
use lensbench_core::invalid;
use lensbench_core::math::*;
use lensbench_core::surface::Aperture;
use lensbench_core::system::{FieldSel, System};
use lensbench_core::trace::aperture_margin;
use std::f64::consts::PI;

/// 場を置く平面（大域の原点、面内の軸 ex・ey、伝搬の側の法線 ez）。鏡の後は左手系になりうる
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plane {
    pub o: V3,
    pub ex: V3,
    pub ey: V3,
    pub ez: V3,
}

impl Plane {
    /// 平面の上の点 (x, y) の大域の位置
    pub fn point(&self, x: f64, y: f64) -> V3 {
        add(self.o, add(scale(self.ex, x), scale(self.ey, y)))
    }
    /// 方向余弦の面内の成分 (ax, ay) の向き（大域）
    pub fn dir(&self, ax: f64, ay: f64) -> V3 {
        let cz = (1.0 - ax * ax - ay * ay).max(1e-12).sqrt();
        add(
            add(scale(self.ex, ax), scale(self.ey, ay)),
            scale(self.ez, cz),
        )
    }
}

/// 初期ビーム
#[derive(Debug, Clone)]
pub enum StartBeam {
    /// ガウスビーム（基本モード）。waist はウエストの半径（1/e² の強度）、waist_z は始めの面からウエストまでの距離
    /// （伝搬の向きが正。0 なら始めの面がウエスト）。x・y で別に与えられる
    Gauss {
        waist: (f64, f64),
        waist_z: (f64, f64),
        decenter: (f64, f64),
    },
    /// 一様な楕円（半径 half。OpticStudio の Top Hat）。平らな波面
    TopHat {
        half: (f64, f64),
        decenter: (f64, f64),
    },
    /// 一様な矩形（半幅 half）。平らな波面
    TopHatRect {
        half: (f64, f64),
        decenter: (f64, f64),
    },
    /// 実光線から作った場（[`pop::beam_from_rays`]。視野・波長は [`PopSysOpts`] のもの）。この場は始めの面の後
    /// （面を通った後）に作るので、始めの面は通さない
    Rays(RayBeamOpts),
    /// 与えた場（パイロット込み。始めの面の局所座標の x・y、伝搬は局所 z の向き dir、始めの面の前の媒質の中）
    Beam(Beam),
}

/// 終わりの面での場の置き方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EndPlane {
    /// 軸の光線（視野の主光線、視野が無ければ局所 z の軸）に垂直で交点を通る平面（OpticStudio の POP の表示と同じ）
    #[default]
    Normal,
    /// 面の接平面（局所座標の x・y）
    Tangent,
}

/// 系をまたぐ伝搬の設定
#[derive(Debug, Clone)]
pub struct PopSysOpts {
    /// 初期ビームを置く面（頂点の接平面の上、その面の前の媒質の中。面を通してから次の面へ伝える）
    pub start: usize,
    /// 終わりの面（その面の後の媒質の中）
    pub end: usize,
    /// ビームの軸にする視野の主光線（初期ビームは始めの面の前で主光線に垂直な平面の上、主光線が面の接平面を通る点に置く）。
    /// None なら面の局所 z の軸の上（接平面の上）
    pub field: Option<FieldSel>,
    /// 波長の番号（0 始まり）
    pub wave: usize,
    /// 格子の一辺の標本の数
    pub n: usize,
    /// 初期の格子の半幅 [mm]（None ならビームの大きさから）
    pub half: Option<(f64, f64)>,
    /// 初期ビームの全パワー [W]
    pub power: f64,
    /// 自由空間の伝搬の方法
    pub method: PopMethod,
    /// 開口の無い絞り面で、絞り半径の円を開口として掛ける（既定 false: OpticStudio の POP と同じく明示の開口だけ）
    pub stop_clip: bool,
    pub end_plane: EndPlane,
    /// 面を薄い位相板として扱う（場を入力の点のまま、位相だけ光線の光路長から。OpticStudio の POP に近い）。
    /// false（デフォルト）は光束全体の波面の向きの光線の着地点へ場を写す（面の矢高の分の光線の横のずれも入る）
    pub thin: bool,
}

impl Default for PopSysOpts {
    fn default() -> Self {
        PopSysOpts {
            start: 1,
            end: 0,
            field: None,
            wave: 0,
            n: 256,
            half: None,
            power: 1.0,
            method: PopMethod::Auto,
            stop_clip: false,
            end_plane: EndPlane::Normal,
            thin: false,
        }
    }
}

/// 面ごとの記録
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct SurfStep {
    /// 面の番号
    pub surface: usize,
    /// 面の前の自由空間の伝搬の距離（0 なら伝えていない）
    pub distance: f64,
    /// 自由空間の伝搬に使った方法（伝えていなければ None）
    pub method: Option<PopMethod>,
    /// 自由空間の伝搬の核の位相の差の最大・Fresnel 近似で落とした位相（[`pop::Prop`]）
    pub kernel_step: f64,
    pub fresnel_error: f64,
    /// 面の後のパワー [W]
    pub power: f64,
    /// 面と、その前の機構部品で失ったパワーの割合（開口・部品の壁・追跡の止まった光線）
    pub lost: f64,
    /// 面の後の場の幅（[`Beam::rms_width`]）・照度の最大
    pub rms_width: f64,
    pub peak: f64,
    /// 面の後のパイロットを除いた位相の、隣り合う標本の差の最大 [rad]（π に近いと標本化が足りない）
    pub phase_step: f64,
    /// 面の後の格子の間隔 [mm]
    pub dx: f64,
    pub dy: f64,
}

/// 伝搬の結果
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct PopSys {
    /// 終わりの面の後の場（[`EndPlane::Tangent`] なら面の局所座標の x・y）
    pub beam: Beam,
    pub plane: Plane,
    /// 初期ビーム
    pub start_beam: Beam,
    /// 面ごとの記録（始めの面（[`StartBeam::Rays`] では次の面）から終わりの面まで、座標ブレーク・無視する面を除く）
    pub steps: Vec<SurfStep>,
    pub warnings: Vec<String>,
}

/// 自由空間の伝搬と面で増えてよいパワーの割合。標本が足りている伝搬では 1e-3 も増えず、足りないと何倍にもなる
const MAX_GAIN: f64 = 0.01;
/// 自由空間の伝搬で格子の外に出てよいパワーの割合。半分を超えて失った場は、その先へ伝えても元の光束を表さない
const MAX_FREE_LOSS: f64 = 0.5;
/// 自由空間の伝搬で格子の外に出たパワーを注意に書く割合（縁の鋭い光束を焦点へ伝えると、縞の裾が 1〜2% 出る）
const WARN_FREE_LOSS: f64 = 0.03;
/// 固定の半径の外に届いたパワーを注意に書く割合
const WARN_OUTSIDE: f64 = 0.01;
/// 位相の標本が足りない所（[`Beam::undersampled`]）にあってよいパワーの割合。基準の系（`tests/refs`）では、パワーの保たれる
/// 伝搬で 0.25〜0.40 なら像面のパワー・ピークが 1024 標本と 3% 以内（幅は裾の分だけ違う）、0.69 からは数割〜何倍も違うことがある
const MAX_UNDERSAMPLED: f64 = 0.5;
/// 位相の標本が足りない所のパワーを注意に書く割合
const WARN_UNDERSAMPLED: f64 = 0.25;

/// 初期ビームを始めの面に置き、終わりの面まで伝える。標本が足りず場を追えなくなったら、値を返さずエラーにする
pub fn pop_system(s: &System, sb: &StartBeam, o: &PopSysOpts) -> Result<PopSys> {
    let img = s.image();
    if o.start == 0 || o.start > img {
        invalid!("start surface {} (1 to {})", o.start, img);
    }
    let after = matches!(sb, StartBeam::Rays(_));
    if o.end < o.start + after as usize || o.end > img {
        invalid!(
            "end surface {} (after the start surface {}, up to the image)",
            o.end,
            o.start
        );
    }
    if o.wave >= s.wavelengths.len() {
        invalid!("wavelength {}", o.wave + 1);
    }
    if o.n < 8 {
        invalid!("grid of {} samples (8 or more)", o.n);
    }
    if !(o.power > 0.0 && o.power.is_finite()) {
        invalid!("power {}", o.power);
    }
    let (mut b, mut pl, tilt) = start_beam(s, sb, o)?;
    lensbench_core::par::check_cancel()?;
    let start_beam = b.clone();
    // 結果の座標の軸にする光線（視野の主光線。始めの平面の座標の 0 から）。面ごとの出射側の平面はこの光線に垂直で
    // 交点を通る（ビームの格子の中心は伝搬で傾きの向きに動くので別に持つ）
    let mut chief = (pl.point(0.0, 0.0), pl.dir(tilt.0, tilt.1));
    let mut steps = Vec::new();
    let mut warnings = Vec::new();
    let parts = Parts::new(s);
    let w = o.wave;
    let real: Vec<usize> = (o.start + after as usize..=o.end)
        .filter(|&j| !s.surfaces[j].ignore && !s.surfaces[j].is_coord_break())
        .collect();
    let last_real = real.last().copied();
    for &j in &real {
        lensbench_core::par::check_cancel()?;
        // 軸の光線と面 j の交点
        let (pa, ka) = (pl.point(b.x0, b.y0), pl.dir(b.pilot.ax, b.pilot.ay));
        let ax = s.trace_from(j, j, &[pa], &[ka], w)?[0];
        if !ax.status.is_ok() {
            invalid!("the beam axis does not reach surface {j}");
        }
        let d = dot(sub(ax.p, pl.o), pl.ez);
        let mut st = SurfStep {
            surface: j,
            distance: 0.0,
            method: None,
            kernel_step: 0.0,
            fresnel_error: 0.0,
            power: 0.0,
            lost: 0.0,
            rms_width: 0.0,
            peak: 0.0,
            phase_step: 0.0,
            dx: 0.0,
            dy: 0.0,
        };
        // 位相の標本が足りない場は、次の伝搬にも、面で光線の向きを作る位相の傾きにも使えない
        let rough = b.undersampled();
        if rough > MAX_UNDERSAMPLED {
            invalid!(
                "the beam cannot be followed to surface {j}: over {:.0} % of its power the phase changes by more than π/2 between samples; use a slower or narrower beam, or a much larger n (after a strong surface, twice n may still not be enough)",
                100.0 * rough
            );
        }
        if rough > WARN_UNDERSAMPLED {
            warnings.push(format!(
                "before surface {j}: over {:.0} % of the power the phase changes by more than π/2 between samples; the width and the tails can be off; check with a larger n",
                100.0 * rough
            ));
        }
        // 機構部品の壁は、間の平面まで伝えて掛ける
        let mut passed = 1.0;
        let mut left = d;
        let cuts = (parts.as_ref()).map_or(Vec::new(), |p| {
            p.cuts(
                &pl,
                pa,
                ka,
                d,
                steps.is_empty() || steps.len() == 1 && !after,
            )
        });
        for c in cuts {
            lensbench_core::par::check_cancel()?;
            let part = parts.as_ref().expect("cuts of the parts");
            let step = c.t - (d - left);
            if !part.may_cut(&c, step, &b, &pl) {
                continue;
            }
            let mut to = (b.clone(), pl, st.clone(), Vec::new());
            travel(&mut to.0, &mut to.1, step, o, &mut to.2, &mut to.3)?;
            let before = to.0.power();
            part.apply(&c, &mut to.0, &to.1, ka);
            let open = to.0.power() / before;
            if !(open > NEGLIGIBLE) {
                invalid!(
                    "the beam is blocked by the mechanical part {} before surface {j}",
                    part.name(&c)
                );
            }
            if 1.0 - open <= NEGLIGIBLE {
                continue;
            }
            passed *= open;
            left -= step;
            (b, pl, st) = (to.0, to.1, to.2);
            warnings.extend(to.3);
        }
        travel(&mut b, &mut pl, left, o, &mut st, &mut warnings)?;
        lensbench_core::par::check_cancel()?;
        let p_in = b.power();
        let target = if Some(j) == last_real && o.end_plane == EndPlane::Tangent {
            EndPlane::Tangent
        } else {
            EndPlane::Normal
        };
        let Passed {
            beam: nb,
            plane: npl,
            chief: nc,
            outside,
            kept,
        } = transfer(
            s,
            j,
            w,
            &b,
            &pl,
            chief,
            target,
            o.stop_clip,
            o.thin,
            parts.as_ref(),
        )?;
        if outside > WARN_OUTSIDE {
            warnings.push(format!(
                "surface {j}: {:.1} % of the power lands outside its fixed semi-diameter, which does not clip this beam; give the surface a circular aperture to clip it",
                100.0 * outside
            ));
        }
        // 面で写す前後でパワーは変わらない。変わったら、標本の間で波面が滑らかでないか、写像がビームの中で折れ重なっている
        if !(kept <= 1.0 + MAX_GAIN) {
            invalid!(
                "the beam cannot be followed through surface {j}: its power turned into {:.3} times, where it should not change; the beam focuses too close to the surface, or the samples are too few",
                kept
            );
        }
        let gone = 100.0 * (1.0 - kept);
        if 1.0 - kept > MAX_FREE_LOSS {
            invalid!(
                "the beam cannot be followed through surface {j}: {:.1} % of its power was lost between samples; the beam focuses too close to the surface, or the samples are too few",
                gone
            );
        }
        if 1.0 - kept > WARN_FREE_LOSS {
            warnings.push(format!(
                "surface {j}: {:.1} % of the power was lost between samples, where the wavefront is not smooth, and is missing from the result; increase n",
                gone
            ));
        }
        chief = nc;
        b = nb;
        pl = npl;
        st.power = b.power();
        st.lost = if p_in > 0.0 {
            (1.0 - st.power / p_in * passed).max(0.0)
        } else {
            0.0
        };
        st.rms_width = b.rms_width();
        st.peak = b.peak();
        st.phase_step = b.phase_step();
        st.dx = b.dx;
        st.dy = b.dy;
        if st.phase_step > 0.5 * PI {
            warnings.push(format!(
                "after surface {j}: the phase changes by {:.2} rad between samples; increase n",
                st.phase_step
            ));
        }
        steps.push(st);
    }
    Ok(PopSys {
        beam: b,
        plane: pl,
        start_beam,
        steps,
        warnings,
    })
}

/// 場 b と平面 pl を、面 st.surface へ向けて自由空間の距離 d だけ進め、伝搬の記録と注意を足す
fn travel(
    b: &mut Beam,
    pl: &mut Plane,
    d: f64,
    o: &PopSysOpts,
    st: &mut SurfStep,
    warnings: &mut Vec<String>,
) -> Result<()> {
    let j = st.surface;
    if d.abs() > 1e-9 {
        let r = free_space(b, d, o.method, o.n)?;
        st.distance += d;
        st.method = Some(r.method);
        st.kernel_step = st.kernel_step.max(r.kernel_step);
        st.fresnel_error = st.fresnel_error.max(r.fresnel_error);
        if r.kernel_step > PI / 2.0 {
            warnings.push(format!(
                "before surface {j}: the kernel phase changes by {:.2} rad between samples (more than π/2); increase n",
                r.kernel_step
            ));
        }
        if r.method == PopMethod::Fresnel && r.fresnel_error > 0.01 {
            warnings.push(format!(
                "before surface {j}: the Fresnel approximation drops {:.2} rad of phase",
                r.fresnel_error
            ));
        }
        // 吸収の無い自由空間でパワーは変わらない。増えたら積分の折り返し、減ったら出力の格子の外に出た光
        let kept = r.beam.power() / b.power();
        if !(kept <= 1.0 + MAX_GAIN) {
            invalid!(
                "the beam cannot be followed to surface {j}: propagating {d:.4} mm to it turned its power into {:.3} times, where it should not change; the samples are too few for this beam; use a slower or narrower beam, or a much larger n (after a strong surface, twice n may still not be enough)",
                kept
            );
        }
        let out = 100.0 * (1.0 - kept);
        if 1.0 - kept > MAX_FREE_LOSS {
            invalid!(
                "the beam cannot be followed to surface {j}: propagating {d:.4} mm to it sent {:.1} % of its power outside the grid; the beam converges too fast or has too much aberration",
                out
            );
        }
        if 1.0 - kept > WARN_FREE_LOSS {
            warnings.push(format!(
                "before surface {j}: {:.1} % of the power went outside the grid and is missing from the result",
                out
            ));
        }
        *b = r.beam;
        pl.o = add(pl.o, scale(pl.ez, d));
    }
    Ok(())
}

/// 単位ベクトル a を b に移す最小の回転を v に掛ける（a = −b なら v のまま）
fn rotate_to(v: V3, a: V3, b: V3) -> V3 {
    let c = dot(a, b);
    if c <= -1.0 + 1e-12 {
        return v;
    }
    let ax = cross(a, b);
    add(
        add(scale(v, c), cross(ax, v)),
        scale(ax, dot(ax, v) / (1.0 + c)),
    )
}

/// 面 j の前の空間で、面の局所 z の伝搬の向き（+1 / −1。面 j の前の鏡の数の偶奇）
fn start_dir(s: &System, j: usize) -> f64 {
    let m = (1..j)
        .filter(|&q| {
            let d = &s.surfaces[q];
            !d.ignore && !d.is_coord_break() && d.is_mirror()
        })
        .count();
    if m % 2 == 0 {
        1.0
    } else {
        -1.0
    }
}

/// 光線・場から作ったビームの軸の光線の傾き: 平面の座標の 0 での波面の傾き
fn tilt_at_origin(b: &Beam) -> (f64, f64) {
    let p = b.pilot;
    (p.ax - p.curv * b.x0, p.ay - p.curv * b.y0)
}

/// 初期ビームとその平面、平面の座標の 0 を通る軸の光線の傾き（方向余弦の面内の成分）
fn start_beam(s: &System, sb: &StartBeam, o: &PopSysOpts) -> Result<(Beam, Plane, (f64, f64))> {
    let j = o.start;
    let w = o.wave;
    let Some(f) = s.frames().surf[j] else {
        invalid!("surface {j} has no position");
    };
    let n = s.index_before(j, w).abs();
    let wl = s.wavelengths[w] * 1e-3;
    let lam = wl / n;
    let mut dir = start_dir(s, j);
    // ビームの軸: 主光線が面 j の前で接平面を通る点と向き（格子の中心とパイロットの向き。偏心は格子の中でずらす）
    let (c, a) = ((0.0, 0.0), (0.0, 0.0));
    let mut pl0 = None;
    if let (Some(fs), false) = (o.field, matches!(sb, StartBeam::Rays(_))) {
        let t = s.try_trace(fs, &[0.0], &[0.0], Some(w), Some(j), false)?;
        let r = &t.rays[0];
        if !r.status.is_ok() {
            invalid!("the chief ray does not reach surface {j}");
        }
        // 面 j の前の点と向き（面 1 なら追跡の始め、ほかは面 j − 1 の後）
        let (p0, k0) = if j == 1 {
            (t.p0[0], t.k0[0])
        } else {
            let tb = s.try_trace(fs, &[0.0], &[0.0], Some(w), Some(j - 1), false)?;
            (tb.rays[0].p, tb.rays[0].k)
        };
        let z = col(&f.r, 2);
        let den = dot(k0, z);
        if den.abs() < 1e-9 {
            invalid!("the chief ray does not reach surface {j}");
        }
        let q = add(p0, scale(k0, dot(sub(f.o, p0), z) / den));
        dir = den.signum();
        // 主光線に垂直な平面（局所の x・y を z → 主光線の最小の回転で回したもの）
        let k0 = normalize(k0);
        let zd = scale(z, dir);
        pl0 = Some(Plane {
            o: q,
            ex: rotate_to(col(&f.r, 0), zd, k0),
            ey: rotate_to(col(&f.r, 1), zd, k0),
            ez: k0,
        });
    }
    let pl = pl0.unwrap_or(Plane {
        o: f.o,
        ex: col(&f.r, 0),
        ey: col(&f.r, 1),
        ez: scale(col(&f.r, 2), dir),
    });
    let pilot = Pilot {
        ax: a.0,
        ay: a.1,
        curv: 0.0,
    };
    let nn = o.n;
    let mut b = match *sb {
        StartBeam::Gauss {
            waist,
            waist_z,
            decenter,
        } => {
            if !(waist.0 > 0.0 && waist.1 > 0.0) {
                invalid!("waist {} {}", waist.0, waist.1);
            }
            let k = 2.0 * PI / lam;
            // q = z + i z_R（ウエストから始めの面までの距離 z = −waist_z）
            let q = |w0: f64, wz: f64| C64::new(-wz, PI * w0 * w0 / lam);
            let (qx, qy) = (q(waist.0, waist_z.0), q(waist.1, waist_z.1));
            let (ix, iy) = (C64::new(1.0, 0.0) / qx, C64::new(1.0, 0.0) / qy);
            // ビームの半径（1/e²）
            let wz = |iq: C64| (-lam / (PI * iq.im)).sqrt();
            let (wx, wy) = (wz(ix), wz(iy));
            let curv = 0.5 * (ix.re + iy.re);
            let hw = 4.0 * wx.max(wy) + decenter.0.abs().max(decenter.1.abs());
            let half = o.half.unwrap_or((hw, hw));
            let x0 = c.0 + decenter.0;
            let y0 = c.1 + decenter.1;
            let mut b = Beam::from_fn(
                (nn, nn),
                (2.0 * half.0 / nn as f64, 2.0 * half.1 / nn as f64),
                c,
                wl,
                n,
                // 波面の中心はビームの中心 c + decenter: κ (x − x0)²/2 は格子の中心から見て傾き −κ·decenter を持つ
                Pilot {
                    ax: pilot.ax - curv * decenter.0,
                    ay: pilot.ay - curv * decenter.1,
                    curv,
                },
                |x, y| {
                    let (xx, yy) = (x - x0, y - y0);
                    // 全体 exp(−i k (x²/(2 q_x) + y²/(2 q_y)))、パイロットの曲率の分を戻す
                    let e = C64::new(0.0, -0.5 * k) * (ix * xx * xx + iy * yy * yy)
                        + C64::new(0.0, 0.5 * k * curv * (xx * xx + yy * yy));
                    e.exp()
                },
            );
            b.w = 0.5 * (wx + wy);
            b
        }
        StartBeam::TopHat { half: h, decenter } | StartBeam::TopHatRect { half: h, decenter } => {
            if !(h.0 > 0.0 && h.1 > 0.0) {
                invalid!("top hat half width {} {}", h.0, h.1);
            }
            let circ = matches!(sb, StartBeam::TopHat { .. });
            let hw = 2.0 * h.0.max(h.1) + decenter.0.abs().max(decenter.1.abs());
            let half = o.half.unwrap_or((hw, hw));
            let x0 = c.0 + decenter.0;
            let y0 = c.1 + decenter.1;
            let ap = if circ {
                Aperture::Ellipse {
                    hx: h.0,
                    hy: h.1,
                    dx: x0,
                    dy: y0,
                }
            } else {
                Aperture::Rect {
                    hx: h.0,
                    hy: h.1,
                    dx: x0,
                    dy: y0,
                }
            };
            let mut b = Beam::from_fn(
                (nn, nn),
                (2.0 * half.0 / nn as f64, 2.0 * half.1 / nn as f64),
                c,
                wl,
                n,
                pilot,
                |_, _| C64::new(1.0, 0.0),
            );
            b.apply_aperture(ap, 8);
            b.w = b.rms_width();
            b
        }
        StartBeam::Rays(ro) => {
            let fs = o.field.unwrap_or(FieldSel::Index(0));
            let ro = RayBeamOpts {
                n: nn,
                half: o.half.map(|h| h.0.max(h.1)).or(ro.half),
                ..ro
            };
            let rb = pop::beam_from_rays(s, fs, Some(w), j, &ro)?;
            let mut b = rb.beam;
            let pl = Plane {
                ez: scale(col(&f.r, 2), b.dir),
                ..pl
            };
            b.dir = 1.0;
            b.normalize(o.power);
            let tilt = tilt_at_origin(&b);
            return Ok((b, pl, tilt));
        }
        StartBeam::Beam(ref bb) => {
            let mut b = bb.clone();
            let pl = Plane {
                ez: scale(col(&f.r, 2), b.dir),
                ..pl
            };
            b.dir = 1.0;
            b.wl = wl;
            b.index = n;
            b.normalize(o.power);
            let tilt = tilt_at_origin(&b);
            return Ok((b, pl, tilt));
        }
    };
    b.normalize(o.power);
    // 偏心したビームでも、軸は視野の主光線
    Ok((b, pl, a))
}

/// 自由空間の伝搬。角スペクトルは補間せず自然な格子（入力の |1 + κd| 倍の間隔、0 で広げた分を含む）の中央の
/// n × n を切り出す（位相の速い場を補間すると振幅が欠ける）。積分は出力の格子を [`auto_grid`] で
fn free_space(b: &Beam, d: f64, method: PopMethod, n: usize) -> Result<pop::Prop> {
    // Auto の選びは場を計算せずに決める（重い角スペクトルや積分を、選ばないのに計算しない）
    let (method, fresnel) = if method == PopMethod::Auto {
        let (m, p) = pop::auto_method(b, d, auto_grid(b, d, (b.nx, b.ny)))?;
        (m, Some(p))
    } else {
        (method, None)
    };
    if method == PopMethod::Angular {
        // 角スペクトルは、残りの場を放物面のパイロットでなく同じ曲率の球面に対するものに直して伝える
        let r = pop::propagate(&to_sphere(b, 1.0), d, method, OutGrid::default())?;
        let mut r = crop(r, n);
        r.beam = to_sphere(&r.beam, -1.0);
        return Ok(r);
    }
    match fresnel {
        // Fresnel 近似の誤差が大きく、Rayleigh-Sommerfeld が重すぎて選ばれなかった（速い集光）: 入力の点ごとの
        // 近似の誤差を出力の窓の中心で補って Fresnel の積分をする
        Some(p) if method == PopMethod::Fresnel && p.fresnel_error > 0.01 && d > 0.0 => {
            corrected_fresnel(b, d, &p)
        }
        Some(_) => pop::propagate(b, d, method, auto_grid(b, d, (b.nx, b.ny))),
        None => pop::propagate(b, d, method, auto_grid(b, d, (n, n))),
    }
}

/// パイロットの曲率 κ の放物面 κX²/2 に対する残りの場を、同じ曲率の球面 (√(1 + κ²X²) − 1)/κ（X は中心からの距離）に
/// 対するものに直す（sg = 1。−1 なら戻す）。角スペクトルの曲がった座標の伝搬は、パイロットの波面の光線が
/// 焦点を通る（出力の点 = 入力の点 × (1 + κd)）として残りを近軸で伝えるので、球面に対する残りを渡せば、集光の速い
/// 場でも放物面と球面の差（f/5 の 5 mm の間隔で 1 rad を超える）が入らない
fn to_sphere(b: &Beam, sg: f64) -> Beam {
    let kap = b.pilot.curv;
    if kap == 0.0 {
        return b.clone();
    }
    let k = b.k();
    let mut o = b.clone();
    for j in 0..b.ny {
        for i in 0..b.nx {
            let (x, y) = (b.x(i) - b.x0, b.y(j) - b.y0);
            let r2 = x * x + y * y;
            let t = kap * kap * r2;
            // 球面 − 放物面 = (√(1 + t) − 1 − t/2)/κ（相殺を避けて）
            let ds = -(t * t) / (kap * (1.0 + (1.0 + t).sqrt()).powi(2) * 2.0);
            // 全体 = u e^{−ik P} = u′ e^{−ik S} → u′ = u e^{−ik (P − S)} = u e^{ik ds}
            o.u[j * b.nx + i] *= C64::from_polar(1.0, sg * k * ds);
        }
    }
    o
}

/// Fresnel の核 exp(−ik(d + ρ²/(2d)))（ρ は入力と出力の点の横のずれ）と Rayleigh-Sommerfeld の核
/// (d/r) exp(−ikr)/r（r = √(d² + ρ²)）の比を、出力の窓の中心 x_c で入力の点ごとに入力の場へ掛けてから Fresnel の積分で伝える。
/// 残る誤差は出力の点の窓の中心からのずれの分だけ（集光の窓は小さいので、ρ⁴ の項がそのまま残る Fresnel より桁で小さい）。
/// 戻す fresnel_error はその残りの誤差の目安
fn corrected_fresnel(b: &Beam, d: f64, plan: &pop::Prop) -> Result<pop::Prop> {
    let o = &plan.beam;
    let k = b.k();
    let (xc, yc) = (o.x0, o.y0);
    let corr = |x1: f64, y1: f64, x2: f64, y2: f64| -> (f64, f64) {
        let r2 = (x1 - x2).powi(2) + (y1 - y2).powi(2);
        let r = (d * d + r2).sqrt();
        // 位相 k (r − d − ρ²/(2d))（相殺を避けて ρ⁴ から）と振幅 d²/r²
        let ph = k * (r - d - r2 / (2.0 * d));
        (ph, d * d / (r * r))
    };
    let mut nb = b.clone();
    let th = 1e-6 * b.peak();
    let corners = [
        (o.x(0), o.y(0)),
        (o.x(o.nx - 1), o.y(0)),
        (o.x(0), o.y(o.ny - 1)),
        (o.x(o.nx - 1), o.y(o.ny - 1)),
    ];
    let mut err: f64 = 0.0;
    for j in 0..b.ny {
        for i in 0..b.nx {
            let q = j * b.nx + i;
            let (x, y) = (b.x(i), b.y(j));
            let (ph, a) = corr(x, y, xc, yc);
            nb.u[q] *= C64::from_polar(a, -ph);
            if b.u[q].norm_sqr() > th {
                for c in corners {
                    err = err.max((corr(x, y, c.0, c.1).0 - ph).abs());
                }
            }
        }
    }
    let out = OutGrid {
        n: Some((o.nx, o.ny)),
        half: Some((o.dx * o.nx as f64 / 2.0, o.dy * o.ny as f64 / 2.0)),
        center: Some((xc, yc)),
    };
    let mut r = pop::propagate(&nb, d, PopMethod::Fresnel, out)?;
    r.fresnel_error = err;
    Ok(r)
}

/// 格子の中央の n × n（偶奇が合わなければ n + 1）を切り出す（中心は変えない）
fn crop(mut r: pop::Prop, n: usize) -> pop::Prop {
    let b = &r.beam;
    let cut = |m: usize| -> (usize, usize) {
        if m <= n {
            return (0, m);
        }
        let k = if (m - n).is_multiple_of(2) { n } else { n + 1 };
        ((m - k) / 2, k)
    };
    let (ox, kx) = cut(b.nx);
    let (oy, ky) = cut(b.ny);
    if (kx, ky) == (b.nx, b.ny) {
        return r;
    }
    let mut u = Vec::with_capacity(kx * ky);
    for j in oy..oy + ky {
        u.extend_from_slice(&b.u[j * b.nx + ox..j * b.nx + ox + kx]);
    }
    let nb = Beam {
        nx: kx,
        ny: ky,
        u,
        ..b.clone()
    };
    r.beam = nb;
    r.beam.w = r.beam.rms_width();
    r
}

/// 積分の出力の格子の外に落ちてよいと見るパワーの割合（x・y それぞれ、[`auto_grid`]）
const GRID_TAIL: f64 = 0.005;

/// 自由空間の伝搬の出力の格子: 標本の数 n、場のある範囲を幾何的に広げた幅と回折の広がり。残りの位相（収差）の傾きで
/// 光線がその外へ落ちるなら、落ちる光が [`GRID_TAIL`] に収まるまで広げる。ただし、積分の核の位相が入力の隣の標本との間で
/// π/2 を超えて変わる（[`pop::Prop::kernel_step`] の注意が出る）幅までは広げない（その先は折り返しの光が入る）
fn auto_grid(b: &Beam, d: f64, n: (usize, usize)) -> OutGrid {
    let lam = b.wl / b.index;
    let (ex, ey) = pop::extent(b);
    let f = (1.0 + b.pilot.curv * d).abs();
    let gx = ex * f + 8.0 * lam * d.abs() / ex.max(1e-12);
    let gy = ey * f + 8.0 * lam * d.abs() / ey.max(1e-12);
    let half = (gx.max(4.0 * lam), gy.max(4.0 * lam));
    let far = aberrated_half(b, d, half);
    let cap = |h: f64, e: f64| lam * d.abs() / (4.0 * h) - e * f;
    OutGrid {
        n: Some(n),
        half: Some((
            far.0.min(cap(b.dx, ex)).max(half.0),
            far.1.min(cap(b.dy, ey)).max(half.1),
        )),
        center: None,
    }
}

/// 標本ごとに、パイロットと残りの位相の傾き（隣の標本との位相の差）を合わせた向きの光線が距離 d で落ちる点を求め、[`GRID_TAIL`] を除く
/// パワーが入る半幅（half より狭くはしない）
fn aberrated_half(b: &Beam, d: f64, half: (f64, f64)) -> (f64, f64) {
    let (nx, ny, k) = (b.nx, b.ny, b.k());
    let p0 = b.pilot;
    // 向きの余弦の面内の成分から、距離 d での横のずれ（近軸にしない。速い集光では球面収差と同じ形の差が出る）
    let shift = |ax: f64, ay: f64| {
        let cz = (1.0 - ax * ax - ay * ay).max(1e-12).sqrt();
        (d * ax / cz, d * ay / cz)
    };
    let mid = shift(p0.ax, p0.ay);
    let zero = C64::new(0.0, 0.0);
    // 残りの場は e^{−ikW} なので、傾き W′ は隣との位相の差の −1/(kΔ) 倍（両隣の差を振幅の重みで平均する）
    let slope = |lo: C64, c: C64, hi: C64, h: f64| -(hi * c.conj() + c * lo.conj()).arg() / (k * h);
    let (mut out_x, mut out_y) = (Vec::new(), Vec::new());
    let mut total = 0.0;
    for j in 0..ny {
        for i in 0..nx {
            let q = j * nx + i;
            let c = b.u[q];
            let p = c.norm_sqr();
            if p == 0.0 {
                continue;
            }
            total += p;
            let at = |ok: bool, q: usize| if ok { b.u[q] } else { zero };
            let wx = slope(at(i > 0, q.wrapping_sub(1)), c, at(i + 1 < nx, q + 1), b.dx);
            let wy = slope(
                at(j > 0, q.wrapping_sub(nx)),
                c,
                at(j + 1 < ny, q + nx),
                b.dy,
            );
            let (x1, y1) = (b.x(i) - b.x0, b.y(j) - b.y0);
            let s = shift(p0.ax + p0.curv * x1 + wx, p0.ay + p0.curv * y1 + wy);
            let (x, y) = ((x1 + s.0 - mid.0).abs(), (y1 + s.1 - mid.1).abs());
            if x > half.0 {
                out_x.push((x, p));
            }
            if y > half.1 {
                out_y.push((y, p));
            }
        }
    }
    let reach = |mut v: Vec<(f64, f64)>, h: f64| {
        // 遠い方から GRID_TAIL の分を除いた、残りの一番遠い点
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut s = 0.0;
        for (r, p) in v {
            s += p;
            if s > GRID_TAIL * total {
                return r;
            }
        }
        h
    };
    (reach(out_x, half.0), reach(out_y, half.1))
}

/// 面 j の開口（明示の開口。stop_clip なら開口の無い絞り面は絞り半径の円）
fn clip_aperture(s: &System, j: usize, stop_clip: bool) -> Option<Aperture> {
    match s.surfaces[j].ap {
        Aperture::None | Aperture::Floating { .. } => {
            if stop_clip {
                pop::surface_aperture(s, j)
            } else {
                None
            }
        }
        a => Some(a),
    }
}

/// [`transfer`] の結果
struct Passed {
    beam: Beam,
    plane: Plane,
    /// 出射側の主光線（交点と向き）
    chief: (V3, V3),
    /// 開口として掛けない固定の半径の外に届いたパワーの割合
    outside: f64,
    /// 場を出射側の格子へ写した前後のパワーの比（標本が足りていれば 1。開口・部品で切った分は入らない）
    kept: f64,
}

/// 面 j を通す（場は面 j の頂点付近の平面 pl の上、面の前の媒質の中）
#[allow(clippy::too_many_arguments)]
fn transfer(
    s: &System,
    j: usize,
    w: usize,
    b: &Beam,
    pl: &Plane,
    chief: (V3, V3),
    target: EndPlane,
    stop_clip: bool,
    thin: bool,
    parts: Option<&Parts>,
) -> Result<Passed> {
    let (nx, ny) = (b.nx, b.ny);
    let np = nx * ny;
    let k0 = 2.0 * PI / b.wl;
    let k1 = b.k();
    let n2 = s.index_before(j + 1, w).abs();
    let p = b.pilot;
    let th = 1e-14 * b.peak();
    // 残りの位相の傾き（中心差分、片側が 0 なら片側）
    let grad = |i: usize, jj: usize| -> (f64, f64) {
        let at = |a: usize, c: usize| b.u[c * nx + a];
        let g1 = |lo: Option<C64>, mid: C64, hi: Option<C64>, h: f64| -> f64 {
            let ok = |c: &C64| c.norm_sqr() > th;
            match (lo.filter(ok), hi.filter(ok)) {
                (Some(l), Some(r)) => (r * l.conj()).arg() / (2.0 * h),
                (None, Some(r)) if ok(&mid) => (r * mid.conj()).arg() / h,
                (Some(l), None) if ok(&mid) => (mid * l.conj()).arg() / h,
                _ => 0.0,
            }
        };
        let m = at(i, jj);
        let gx = g1(
            (i > 0).then(|| at(i - 1, jj)),
            m,
            (i + 1 < nx).then(|| at(i + 1, jj)),
            b.dx,
        );
        let gy = g1(
            (jj > 0).then(|| at(i, jj - 1)),
            m,
            (jj + 1 < ny).then(|| at(i, jj + 1)),
            b.dy,
        );
        (gx, gy)
    };
    let mut ps = Vec::with_capacity(np + 1);
    let mut ks = Vec::with_capacity(np + 1);
    for jj in 0..ny {
        for i in 0..nx {
            let (x, y) = (b.x(i), b.y(jj));
            let (gx, gy) = grad(i, jj);
            // 全体の位相 arg(u) − k1 (パイロット) の傾き = −k1 (方向余弦)
            let mut ax = p.ax + p.curv * (x - b.x0) - gx / k1;
            let mut ay = p.ay + p.curv * (y - b.y0) - gy / k1;
            let r2 = ax * ax + ay * ay;
            if r2 > 0.999 {
                let f = (0.999 / r2).sqrt();
                ax *= f;
                ay *= f;
            }
            ps.push(pl.point(x, y));
            ks.push(pl.dir(ax, ay));
        }
    }
    // 格子の中心の光線（パイロットの向き）と主光線
    ps.push(pl.point(b.x0, b.y0));
    ks.push(pl.dir(p.ax, p.ay));
    ps.push(chief.0);
    ks.push(chief.1);
    // 場を写す先を決める光線（光束全体の波面の向き。標本ごとの残りの位相の傾きは入れない）
    if !thin {
        let [tx, ty] = mean_slope(b);
        for jj in 0..ny {
            for i in 0..nx {
                let (x, y) = (b.x(i) - b.x0, b.y(jj) - b.y0);
                let mut ax = p.ax + p.curv * x + tx[0] + tx[1] * x + tx[2] * y;
                let mut ay = p.ay + p.curv * y + ty[0] + ty[1] * x + ty[2] * y;
                let r2 = ax * ax + ay * ay;
                if r2 > 0.999 {
                    let f = (0.999 / r2).sqrt();
                    ax *= f;
                    ay *= f;
                }
                ps.push(ps[jj * nx + i]);
                ks.push(pl.dir(ax, ay));
            }
        }
    }
    lensbench_core::par::check_cancel()?;
    let outs = s.trace_from(j, j, &ps, &ks, w)?;
    lensbench_core::par::check_cancel()?;
    let ax = outs[np];
    let ch = outs[np + 1];
    if !ax.status.is_ok() || !ch.status.is_ok() {
        invalid!("the beam axis does not pass surface {j}");
    }
    let kin = ks[np + 1];
    let kout = ch.k;
    lensbench_core::par::check_cancel()?;
    // 出射側の平面
    let npl = match target {
        EndPlane::Normal => {
            let ez = normalize(kout);
            let ki = normalize(kin);
            // 鏡では基底を鏡映（左手系になる）、屈折では入射の向き → 出射の向きの最小の回転
            let nrm = sub(ez, ki);
            let nn = norm(nrm);
            let reflect = s.surfaces[j].is_mirror() && nn > 1e-12;
            let tr = |v: V3| {
                if reflect {
                    let u = scale(nrm, 1.0 / nn);
                    sub(v, scale(u, 2.0 * dot(v, u)))
                } else {
                    rotate_to(v, ki, ez)
                }
            };
            let ex = tr(pl.ex);
            let ex = normalize(sub(ex, scale(ez, dot(ex, ez))));
            let ey = tr(pl.ey);
            let ey = sub(ey, scale(ez, dot(ey, ez)));
            let ey = normalize(sub(ey, scale(ex, dot(ey, ex))));
            Plane {
                o: ch.p,
                ex,
                ey,
                ez,
            }
        }
        EndPlane::Tangent => {
            let Some(f) = s.frames().surf[j] else {
                invalid!("surface {j} has no position");
            };
            let z = col(&f.r, 2);
            let sg = if dot(kout, z) < 0.0 { -1.0 } else { 1.0 };
            Plane {
                o: f.o,
                ex: col(&f.r, 0),
                ey: col(&f.r, 1),
                ez: scale(z, sg),
            }
        }
    };
    let ap = clip_aperture(s, j, stop_clip);
    let pix = (b.dx * b.dy).sqrt();
    // 数で決めた半径（光線は切るが、場には掛けない）
    let d = &s.surfaces[j];
    let rim = (matches!(d.ap, Aperture::Floating { .. }) && !d.semi_auto && s.floating_clip)
        .then_some(d.semi);
    let (mut inc, mut outside) = (0.0, 0.0);
    // 着地点・光路長（パイロットの光路長込み）・開口の割合
    let land = |r: &lensbench_core::trace::RayOut| -> Option<(f64, f64, f64)> {
        if !r.status.is_ok() {
            return None;
        }
        let den = dot(r.k, npl.ez);
        if den.abs() < 1e-9 {
            return None;
        }
        let s2 = dot(sub(npl.o, r.p), npl.ez) / den;
        let l = add(r.p, scale(r.k, s2));
        let q = sub(l, npl.o);
        Some((dot(q, npl.ex), dot(q, npl.ey), r.opl + r.lens_opd + n2 * s2))
    };
    let Some((xa, ya, _)) = land(&ax) else {
        invalid!("the beam axis does not reach the plane after surface {j}");
    };
    let parts = parts.map(|p| {
        let arrived = outs[..np].iter().filter(|r| r.status.is_ok());
        p.on_surface(j, arrived.map(|r| r.p))
    });
    let mut lx = vec![f64::NAN; np];
    let mut ly = vec![f64::NAN; np];
    let mut sm = vec![f64::NAN; np];
    let mut amp = vec![0.0; np];
    let mut ph = vec![0.0; np];
    let mut good = vec![false; np];
    // 場を写す先。薄い位相板では入力の点のまま（軸の着地点に合わせて平行に移す）、そうでなければ光束全体の波面の向きの
    // 光線の着地点。標本ごとの傾きを入れた光線の着地点へは写さない: 焦点の近くや暗い縞では傾きが標本ごとにばらばらで、
    // 着地点の格子が折れ重なり、振幅が発散する
    let mut mapped = vec![false; np];
    for jj in 0..ny {
        for i in 0..nx {
            let q = jj * nx + i;
            let to = if thin {
                Some((b.x(i) - b.x0 + xa, b.y(jj) - b.y0 + ya))
            } else {
                land(&outs[np + 2 + q]).map(|(x, y, _)| (x, y))
            };
            if let Some((x, y)) = to {
                (lx[q], ly[q], mapped[q]) = (x, y, true);
            }
        }
    }
    for jj in 0..ny {
        for i in 0..nx {
            let q = jj * nx + i;
            let Some((x2, y2, l)) = land(&outs[q]) else {
                continue;
            };
            let (x, y) = (b.x(i), b.y(jj));
            let cov = match ap {
                Some(a) => {
                    let m = aperture_margin(a, outs[q].xyz[0], outs[q].xyz[1]);
                    (0.5 + m / pix).clamp(0.0, 1.0)
                }
                None => 1.0,
            };
            let cov = cov * parts.as_ref().map_or(1.0, |p| p.open(outs[q].p, pix));
            if let (None, Some(r)) = (ap, rim) {
                let i = b.u[q].norm_sqr() * cov * cov;
                inc += i;
                if outs[q].xyz[0].hypot(outs[q].xyz[1]) > r {
                    outside += i;
                }
            }
            if !mapped[q] {
                continue;
            }
            // 光路長は、出射の波面に沿って光線の着地点から場を写す先へ戻す
            let kk = outs[q].k;
            let l = l - n2 * (dot(kk, npl.ex) * (x2 - lx[q]) + dot(kk, npl.ey) * (y2 - ly[q]));
            // 全体の光路長 = 入力のパイロットの光路長 + 光線の光路長
            sm[q] = b.pilot_phase(x, y) / k0 + l;
            amp[q] = b.u[q].norm() * cov;
            ph[q] = b.u[q].arg();
            good[q] = true;
        }
    }
    // 中心の着地点のまわりの写像の傾き（格子の番号あたり）: 失敗した点の写像の穴埋めと出力の格子の間隔に使う
    let (ic, jc) = ((nx - 1) as f64 / 2.0, (ny - 1) as f64 / 2.0);
    let a = local_jacobian(&lx, &ly, &mapped, nx, ny);
    let det = a[0] * a[3] - a[1] * a[2];
    if !(det.abs() > 0.0 && det.is_finite()) {
        invalid!("the beam is lost at surface {j}");
    }
    for jj in 0..ny {
        for i in 0..nx {
            let q = jj * nx + i;
            if !mapped[q] {
                let (di, dj) = (i as f64 - ic, jj as f64 - jc);
                lx[q] = xa + a[0] * di + a[1] * dj;
                ly[q] = ya + a[2] * di + a[3] * dj;
            }
        }
    }
    lensbench_core::par::check_cancel()?;
    // パイロットの当てはめ: 全体の光路長 ≈ c0 + n2 (a_x X + a_y Y + κ (X² + Y²)/2)
    let mut g = vec![vec![0.0; 4]; 4];
    let mut rhs = vec![0.0; 4];
    let mut wsum = 0.0;
    for q in 0..np {
        if !good[q] {
            continue;
        }
        let wt = amp[q] * amp[q];
        if wt <= th {
            continue;
        }
        let (x, y) = (lx[q] - xa, ly[q] - ya);
        let f = [1.0, x, y, 0.5 * (x * x + y * y)];
        for r in 0..4 {
            for c in 0..4 {
                g[r][c] += wt * f[r] * f[c];
            }
            rhs[r] += wt * f[r] * sm[q];
        }
        wsum += wt;
    }
    if !(wsum > 0.0) {
        invalid!("the beam is blocked at surface {j}");
    }
    // 光路長の大きさで正規方程式の桁が落ちないよう、定数を引いてから解く
    let c0 = sm[(jc.round() as usize) * nx + ic.round() as usize];
    let c0 = if c0.is_finite() { c0 } else { ax.opl };
    let sc = g[0].clone();
    for r in 0..4 {
        rhs[r] -= c0 * sc[r];
    }
    let cf = lensbench_core::linalg::solve_or_zero(g, rhs);
    let pilot = Pilot {
        ax: cf[1] / n2,
        ay: cf[2] / n2,
        curv: cf[3] / n2,
    };
    let pl_opl = |x: f64, y: f64| -> f64 {
        let (x, y) = (x - xa, y - ya);
        cf[0] + c0 + cf[1] * x + cf[2] * y + 0.5 * cf[3] * (x * x + y * y)
    };
    // 入力の点の、入ってきた場（振幅は格子の伸び縮みでパワーを保つ）と、この面で足す光路長から出力のパイロットを
    // 引いたもの（滑らかな実数）。2 つを別に補間する（位相の速い複素数をそのまま補間すると、標本の間で位相が回る所で
    // 振幅が欠けて位相もずれる。光路長は実数のまま 3 次で補間すれば、面で足す収差は標本化によらず入る）
    let mut v = vec![C64::new(0.0, 0.0); np];
    let mut tt = vec![f64::NAN; np];
    for jj in 0..ny {
        for i in 0..nx {
            let q = jj * nx + i;
            if !good[q] {
                continue;
            }
            tt[q] = sm[q] - pl_opl(lx[q], ly[q]);
            if amp[q] == 0.0 {
                continue;
            }
            let jac = cell_area(&lx, &ly, &mapped, nx, ny, i, jj).unwrap_or(det.abs());
            let sj = (b.dx * b.dy / jac).sqrt();
            v[q] = C64::from_polar(amp[q] * sj, ph[q]);
        }
    }
    lensbench_core::par::check_cancel()?;
    fill_nan(&mut tt, nx, ny);
    lensbench_core::par::check_cancel()?;
    // 出力の格子（間隔は写像の傾きの大きさ、中心は軸の着地点）
    let dx2 = a[0].hypot(a[1]);
    let dy2 = a[2].hypot(a[3]);
    let mut o = Beam {
        nx,
        ny,
        dx: dx2,
        dy: dy2,
        x0: xa,
        y0: ya,
        wl: b.wl,
        index: n2,
        pilot,
        w: 0.0,
        dir: 1.0,
        u: vec![C64::new(0.0, 0.0); np],
    };
    let pix2 = dx2.min(dy2);
    let ainv = [a[3] / det, -a[1] / det, -a[2] / det, a[0] / det];
    let xs: Vec<f64> = (0..nx).map(|i| o.x(i)).collect();
    let ys: Vec<f64> = (0..ny).map(|jj| o.y(jj)).collect();
    lensbench_core::par::for_each_chunk_or_cancel(&mut o.u[..], nx, |jj, row| {
        for (i, cell) in row.iter_mut().enumerate() {
            let (x, y) = (xs[i], ys[jj]);
            // 初めの推定: 中心のまわりの線形の写像の逆
            let (ddx, ddy) = (x - xa, y - ya);
            let mut fi = ic + ainv[0] * ddx + ainv[1] * ddy;
            let mut fj = jc + ainv[2] * ddx + ainv[3] * ddy;
            // ニュートン法（双線形の写像）。収束しない点と、写像が裏返った所（波面の集まる線の向こう）に落ちた点には
            // 光を置かない（暗い裾の点が、明るい所の光を拾ってしまう）
            let mut found = false;
            for _ in 0..12 {
                // 縁から丸めの分だけ外れた点は縁の点として続ける（pop::snap_index）
                let (Some(si), Some(sj)) = (pop::snap_index(fi, nx), pop::snap_index(fj, ny))
                else {
                    break;
                };
                (fi, fj) = (si, sj);
                let (mx, my, jm) = bilinear_map(&lx, &ly, nx, ny, fi, fj);
                let dt = jm[0] * jm[3] - jm[1] * jm[2];
                if dt.abs() < 1e-30 {
                    break;
                }
                let (ex, ey) = (x - mx, y - my);
                found = dt * det > 0.0 && ex.hypot(ey) < 1e-3 * pix2;
                if ex.hypot(ey) < 1e-9 * pix2 {
                    break;
                }
                fi += (jm[3] * ex - jm[1] * ey) / dt;
                fj += (-jm[2] * ex + jm[0] * ey) / dt;
            }
            let (Some(fi), Some(fj)) = (pop::snap_index(fi, nx), pop::snap_index(fj, ny)) else {
                continue;
            };
            if !found {
                continue;
            }
            let t = bicubic_r(&tt, nx, ny, fi, fj);
            *cell = bicubic_c(&v, nx, ny, fi, fj) * C64::from_polar(1.0, -k0 * t);
        }
    })?;
    o.w = o.rms_width();
    let outside = if inc > 0.0 { outside / inc } else { 0.0 };
    // 開口・部品を掛けた後のパワーは、写す前後で変わらない
    let open = amp.iter().map(|a| a * a).sum::<f64>() * b.dx * b.dy;
    let kept = o.power() / open;
    Ok(Passed {
        beam: o,
        plane: npl,
        chief: (ch.p, ch.k),
        outside,
        kept,
    })
}

/// 複素数の格子の 3 次の補間（Keys、a = −1/2。端の 1 区画は双線形）
pub(crate) fn bicubic_c(v: &[C64], nx: usize, ny: usize, fi: f64, fj: f64) -> C64 {
    let i0 = (fi.floor() as usize).min(nx - 2);
    let j0 = (fj.floor() as usize).min(ny - 2);
    let (tx, ty) = (fi - i0 as f64, fj - j0 as f64);
    let at = |a: usize, c: usize| v[c * nx + a];
    if i0 == 0 || j0 == 0 || i0 + 2 >= nx || j0 + 2 >= ny {
        return at(i0, j0) * ((1.0 - tx) * (1.0 - ty))
            + at(i0 + 1, j0) * (tx * (1.0 - ty))
            + at(i0, j0 + 1) * ((1.0 - tx) * ty)
            + at(i0 + 1, j0 + 1) * (tx * ty);
    }
    let wx = keys(tx);
    let wy = keys(ty);
    let mut acc = C64::new(0.0, 0.0);
    for (b, wyb) in wy.iter().enumerate() {
        let jj = j0 + b - 1;
        let mut row = C64::new(0.0, 0.0);
        for (a, wxa) in wx.iter().enumerate() {
            row += at(i0 + a - 1, jj) * *wxa;
        }
        acc += row * *wyb;
    }
    acc
}

/// 実数の格子の 3 次の補間（[`bicubic_c`] と同じ重み）
fn bicubic_r(v: &[f64], nx: usize, ny: usize, fi: f64, fj: f64) -> f64 {
    let i0 = (fi.floor() as usize).min(nx - 2);
    let j0 = (fj.floor() as usize).min(ny - 2);
    let (tx, ty) = (fi - i0 as f64, fj - j0 as f64);
    let at = |a: usize, c: usize| v[c * nx + a];
    if i0 == 0 || j0 == 0 || i0 + 2 >= nx || j0 + 2 >= ny {
        return at(i0, j0) * ((1.0 - tx) * (1.0 - ty))
            + at(i0 + 1, j0) * (tx * (1.0 - ty))
            + at(i0, j0 + 1) * ((1.0 - tx) * ty)
            + at(i0 + 1, j0 + 1) * (tx * ty);
    }
    let wx = keys(tx);
    let wy = keys(ty);
    let mut acc = 0.0;
    for (b, wyb) in wy.iter().enumerate() {
        let mut row = 0.0;
        for (a, wxa) in wx.iter().enumerate() {
            row += at(i0 + a - 1, j0 + b - 1) * wxa;
        }
        acc += row * wyb;
    }
    acc
}

/// NaN の点を隣の値の平均で埋める（埋まるまで 1 周りずつ広げる。全部 NaN なら 0）
fn fill_nan(v: &mut [f64], nx: usize, ny: usize) {
    if v.iter().all(|x| x.is_nan()) {
        v.iter_mut().for_each(|x| *x = 0.0);
        return;
    }
    let sides = |q: usize| {
        let (i, j) = (q % nx, q / nx);
        [
            (i > 0).then(|| q - 1),
            (i + 1 < nx).then(|| q + 1),
            (j > 0).then(|| q - nx),
            (j + 1 < ny).then(|| q + nx),
        ]
        .into_iter()
        .flatten()
    };
    // 次に埋める点（値のある点の隣の NaN）だけを持つ。1 周りの値は、その前の周りまでの値から決める
    let mut edge: Vec<usize> = (0..v.len())
        .filter(|&q| v[q].is_nan() && sides(q).any(|r| !v[r].is_nan()))
        .collect();
    while !edge.is_empty() {
        let new: Vec<f64> = edge
            .iter()
            .map(|&q| {
                let (mut s, mut c) = (0.0, 0);
                for w in sides(q).map(|r| v[r]).filter(|w| !w.is_nan()) {
                    s += w;
                    c += 1;
                }
                s / c as f64
            })
            .collect();
        for (&q, w) in edge.iter().zip(new) {
            v[q] = w;
        }
        let mut next: Vec<usize> = edge
            .iter()
            .flat_map(|&q| sides(q))
            .filter(|&r| v[r].is_nan())
            .collect();
        next.sort_unstable();
        next.dedup();
        edge = next;
    }
}

/// Keys の 3 次の核（a = −1/2）の、点 −1, 0, 1, 2 の重み（t は 0 と 1 の間）
fn keys(t: f64) -> [f64; 4] {
    let t2 = t * t;
    let t3 = t2 * t;
    [
        -0.5 * t3 + t2 - 0.5 * t,
        1.5 * t3 - 2.5 * t2 + 1.0,
        -1.5 * t3 + 2.0 * t2 + 0.5 * t,
        0.5 * t3 - 0.5 * t2,
    ]
}
