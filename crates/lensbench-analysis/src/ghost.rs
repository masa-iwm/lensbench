//! ゴースト: 屈折面 a と b（b < a）で 1 回ずつ反射する経路（OpticStudio の Ghost Focus Generator の 2 回反射）。
//!
//! 経路は「面 0〜a を進む → a で反射 → a−1〜b を逆にたどる → b で反射 → b+1〜像面を進む」。これを順次の面の列に
//! 展開した系（[`ghost_system`]）を作り、追跡・偏光・解析は普通の系と同じに使う。
//!
//! - 反射する面は鏡にし、[`Surface::reflect`] に反対側の媒質を持たせる。偏光追跡の係数は、入射側と反対側の境界
//!   （膜込み）の反射 r（[`lensbench_core::coating::Coatings::prepare`]）。
//! - 逆にたどる区間の面は元の面の写し（曲率などの形はそのまま、後ろの媒質は元の面の前の媒質）。面の位置・向きは
//!   元の系と同じ（大域の座標で一致する）: 共軸の区間は厚さの符号を変えるだけ（OpticStudio の鏡のあとの約束）、
//!   傾き・偏心・座標ブレークのある区間は、元の面の座標系へ移す座標ブレークを挟む。
//! - 絞りは最初に通る写しだけに残す。像側で決める開口（F 値・作動 F 値）は、元の系の入射瞳径に置き換える
//!   （ゴーストの系の近軸量で入射光束が変わらないように）。ピックアップは解決済みの値のまま外す。
//! - 元の面に戻せる対応 [`GhostSystem::origin`] を持つ（挟んだ座標ブレークは None）。

use lensbench_core::coating;
use lensbench_core::coating::{Coatings, C64};
use lensbench_core::dispersion::Disp;
use lensbench_core::jet::{Jet3, Re};
use lensbench_core::math::*;
use lensbench_core::surface::{After, Form, Material, Reflect, SurfType, Surface, Tilt};
use lensbench_core::system::paraxial::{PState, Section};
use lensbench_core::system::pol::{PolPath, PolRay};
use lensbench_core::system::types::Aiming;
use lensbench_core::system::{
    apply_cb, step_frame, ApertureKind, FieldSel, PolIn, System, ENPP_MAX,
};
use lensbench_core::trace::PolSurf;
use lensbench_core::{invalid, Result};

/// 展開したゴーストの系
#[derive(Debug, Clone)]
pub struct GhostSystem {
    pub sys: System,
    /// 先に反射する面（元の系の番号）
    pub a: usize,
    /// 後で反射する面（元の系の番号、b < a）
    pub b: usize,
    /// 展開した系の面ごとの元の面の番号（挟んだ座標ブレークは None）
    pub origin: Vec<Option<usize>>,
    /// 展開した系での反射の面の番号（a, b の順）
    pub at: (usize, usize),
}

/// 反射する面になれる面の番号（境界のある面: 媒質が変わるか膜がある。鏡・座標ブレーク・理想レンズ・Jones 面・
/// 無視する面・物体面は除く）を昇順で。像面は膜があるときだけ入れる（先に反射する面 a にだけなれる。
/// 検出器の反射は像面に理想膜 `I.xx` などを付けて表す）
pub fn reflecting_surfaces(sys: &System) -> Vec<usize> {
    let (keys, _) = coating::media_keys(sys);
    let img = sys.image();
    (1..=img)
        .filter(|&k| {
            let d = &sys.surfaces[k];
            keys[k].is_some()
                && (k < img || !d.coat.is_empty())
                && !d.is_mirror()
                && !d.ignore
                && matches!(
                    d.typ(),
                    SurfType::Standard
                        | SurfType::EvenAsph
                        | SurfType::Toroidal
                        | SurfType::ZernikeStd
                        | SurfType::ZernikeFringe
                        | SurfType::GridSag
                        | SurfType::BiconicXy
                )
        })
        .collect()
}

/// 2 回反射の組 (a, b)（a > b、a は先に反射する面）。first..=last の面だけを使う（OpticStudio の First / Last Surface）
pub fn pairs(sys: &System, first: usize, last: usize) -> Vec<(usize, usize)> {
    let s: Vec<usize> = reflecting_surfaces(sys)
        .into_iter()
        .filter(|&k| first <= k && k <= last)
        .collect();
    let mut out = Vec::new();
    for (ia, &a) in s.iter().enumerate() {
        for &b in &s[..ia] {
            out.push((a, b));
        }
    }
    // OpticStudio と同じ並び: 後で反射する面 b の順、その中で a の順
    out.sort_by_key(|&(a, b)| (b, a));
    out
}

/// 傾き・偏心・座標ブレークで軸を動かさない面（厚さだけで進む）
fn plain(d: &Surface) -> bool {
    d.ignore
        || (d.before.is_none()
            && matches!(d.after, After::None | After::Reverse)
            && (!d.is_coord_break() || d.cb().iter().all(|&v| v == 0.0)))
}

/// 面 a で反射し、面 b で反射するゴーストの経路を展開した系
pub fn ghost_system(sys: &System, a: usize, b: usize) -> Result<GhostSystem> {
    Unfolder::new(sys).system(a, b)
}

/// 系ごとに 1 回だけ求めればよい量（組ごとに数え直すと面数の 2 乗になる）
pub struct Unfolder<'a> {
    sys: &'a System,
    /// 反射する面になれる面（[`reflecting_surfaces`]）
    ok: Vec<bool>,
    /// 各面の前の媒質の名前
    before_name: Vec<String>,
    /// 面ごとの「面に入る前の座標系」（面の傾き・座標ブレークをかける前）
    pre: Vec<(V3, M3)>,
    /// 先頭から面 k までが傾き・偏心のない面だけか（`plain_to[k]` は 1..k の全部が [`plain`]）
    plain_to: Vec<usize>,
}

impl<'a> Unfolder<'a> {
    pub fn new(sys: &'a System) -> Self {
        let sf = &sys.surfaces;
        let mut ok = vec![false; sf.len()];
        for k in reflecting_surfaces(sys) {
            ok[k] = true;
        }
        let (_, before_name) = coating::media_keys(sys);
        let mut pre = Vec::with_capacity(sf.len());
        let (mut o, mut r) = ([0.0; 3], I3);
        for (j, d) in sf.iter().enumerate() {
            pre.push((o, r));
            if j == 0 {
                continue;
            }
            (_, (o, r)) = step_frame(o, r, d);
        }
        // plain_to[k]: k 以下で plain でない最後の面の番号 + 1（なければ 0）
        let mut plain_to = Vec::with_capacity(sf.len());
        let mut last = 0;
        for (k, d) in sf.iter().enumerate() {
            if !plain(d) {
                last = k + 1;
            }
            plain_to.push(last);
        }
        Unfolder {
            sys,
            ok,
            before_name,
            pre,
            plain_to,
        }
    }

    /// 展開できない系（GRIN の媒質）なら誤り
    fn check(&self) -> Result<()> {
        let sf = &self.sys.surfaces;
        if let Some(j) = (1..sf.len()).find(|&j| !sf[j].ignore && sf[j].grin().is_some()) {
            lensbench_core::notimpl!("ghost: a system with a GRIN medium (surface {j})");
        }
        Ok(())
    }

    /// m..=n の面が全部 [`plain`] か
    pub(crate) fn all_plain(&self, m: usize, n: usize) -> bool {
        self.plain_to[n] <= m
    }

    /// 面 a で反射し、面 b で反射するゴーストの経路を展開した系
    pub fn system(&self, a: usize, b: usize) -> Result<GhostSystem> {
        let sys = self.sys;
        if !(b < a) {
            invalid!("ghost: the first reflecting surface {a} is after the second one {b} (b < a)");
        }
        self.check()?;
        let img = sys.image();
        if b == img {
            invalid!("ghost: the image surface can only be the first reflecting surface a");
        }
        // 像面は膜がなくても a にできる（反射の係数は膜なしの境界のもの）
        let image_ok = |k: usize| {
            k == img
                && !sys.surfaces[k].is_mirror()
                && matches!(
                    sys.surfaces[k].typ(),
                    SurfType::Standard
                        | SurfType::EvenAsph
                        | SurfType::Toroidal
                        | SurfType::ZernikeStd
                        | SurfType::ZernikeFringe
                        | SurfType::GridSag
                        | SurfType::BiconicXy
                )
        };
        for k in [a, b] {
            if !self.ok.get(k).copied().unwrap_or(false) && !image_ok(k) {
                invalid!(
                "ghost: surface {k} can't be a reflecting surface (no interface, mirror, coordinate break, etc.)"
            );
            }
        }
        let sf = &sys.surfaces;
        let nw = sys.wavelengths.len();
        let before_name = &self.before_name;
        let pre = &self.pre;
        let idx_before =
            |m: usize| -> Vec<f64> { (0..nw).map(|w| sys.index_before(m, w)).collect() };
        // 面 m の前の媒質を持つ面（無視する面・鏡・座標ブレークは前の媒質を通す）
        let owner = |m: usize| -> usize {
            let mut k = m - 1;
            while k > 0 && (sf[k].ignore || sf[k].is_mirror() || sf[k].is_coord_break()) {
                k -= 1;
            }
            k
        };
        // 元の a の後ろの媒質
        let after_a = {
            let mut m = before_name[a].clone();
            let d = &sf[a];
            if !d.is_mirror() {
                m = d.mat.label();
            }
            m
        };

        // 挟む座標ブレークの分も見込む
        let cap = 2 * (sf.len() + a - b);
        let mut out: Vec<Surface> = Vec::with_capacity(cap);
        let mut origin: Vec<Option<usize>> = Vec::with_capacity(cap);
        let mut stop_done = false;
        let mut push = |out: &mut Vec<Surface>,
                        origin: &mut Vec<Option<usize>>,
                        mut d: Surface,
                        o: Option<usize>| {
            if d.stop {
                if stop_done {
                    d.stop = false;
                }
                stop_done = true;
            }
            out.push(d);
            origin.push(o);
        };
        // 0〜a−1: そのまま
        for (j, d) in sf.iter().enumerate().take(a) {
            push(&mut out, &mut origin, d.clone(), Some(j));
        }
        // a: 反射（入射側は a の前の媒質、反対側は a の後ろの媒質）
        {
            let d = &sf[a];
            let mut g = d.clone();
            g.mat = Material::Mirror;
            g.reflect = Some(Reflect {
                mat: after_a.clone(),
                n: sys.n(a).to_vec(),
            });
            // 鏡の後ろは前の媒質（媒質を解くときに決まる）
            g.dn = 0.0;
            g.disp = 0.0;
            g.dnd = 0.0;
            g.dvd = 0.0;
            g.after = After::None;
            g.t = 0.0;
            push(&mut out, &mut origin, g, Some(a));
        }
        let at_a = out.len() - 1;
        // 今の座標系（展開した系で、次の面へ渡す座標系）。a の座標系から始める
        let (mut o, mut r) = {
            let (o0, r0) = pre[a];
            step_frame(o0, r0, &out[at_a]).1
        };
        // 直前に置いた面（厚さで z を進める面）と、その元の番号
        let mut last_src = a;
        // a−1〜b を逆に
        let mut at_b = 0;
        for m in (b..a).rev() {
            let d = &sf[m];
            if d.ignore || d.is_coord_break() {
                continue;
            }
            let lp = out.len() - 1;
            if self.all_plain(m, last_src) {
                // 共軸: 元の厚さの符号を変える（座標ブレークの厚さも含む。無視する面の厚さは数えない）
                out[lp].t = -(m..last_src)
                    .filter(|&k| !sf[k].ignore)
                    .map(|k| sf[k].t)
                    .sum::<f64>();
                (o, r) = pre[m];
            } else {
                // 元の面に入る前の座標系へ: 直前の面の厚さで z を、座標ブレーク（順序 0）で x・y と向きを合わせる
                let (ot, rt) = pre[m];
                let dv = mtv(&r, sub(ot, o));
                out[lp].t = dv[2];
                o = add(o, scale(col(&r, 2), dv[2]));
                let [tx, ty, tz] = xyz_angles(&mm(&transpose(&r), &rt));
                let cb = Tilt {
                    d: [dv[0], dv[1], tx, ty, tz],
                    order: 0,
                };
                if cb.d.iter().any(|&v| v != 0.0) {
                    (o, r) = apply_cb(o, r, &cb);
                    let c = Surface {
                        form: Form::CoordBrk { cb: cb.d, order: 0 },
                        mat: Material::Inherit,
                        ..Default::default()
                    };
                    push(&mut out, &mut origin, c, None);
                }
            }
            // 写し: 形はそのまま、後ろの媒質は元の面の前の媒質
            let mut g = d.clone();
            if m == b {
                g.mat = Material::Mirror;
                g.reflect = Some(Reflect {
                    mat: before_name[b].clone(),
                    n: idx_before(b),
                });
                // 反射のあとは元の b の後ろの媒質のまま、元の b と同じ厚さ・傾きで b+1 へ
                g.dn = 0.0;
                g.disp = 0.0;
                g.dnd = 0.0;
                g.dvd = 0.0;
            } else {
                if !d.is_mirror() {
                    // 媒質は元の前の媒質（それを持つ面の材料・屈折率・ずれを写す）
                    let k = owner(m);
                    g.mat = sf[k].mat.clone();
                    g.dn = sf[k].dn;
                    g.disp = sf[k].disp;
                    g.dnd = sf[k].dnd;
                    g.dvd = sf[k].dvd;
                }
                g.after = After::None;
                g.t = 0.0;
                (_, (o, r)) = step_frame(o, r, &g);
            }
            push(&mut out, &mut origin, g, Some(m));
            if m == b {
                at_b = out.len() - 1;
            }
            last_src = m;
        }
        // b+1〜像面: そのまま
        for (j, d) in sf.iter().enumerate().skip(b + 1) {
            push(&mut out, &mut origin, d.clone(), Some(j));
        }

        let mut g = sys.prescription().clone();
        g.surfaces = out;
        g.name = format!("{} ghost {a}-{b}", sys.name);
        renumber(&mut g, &origin);
        if matches!(g.aperture.0, ApertureKind::FNum | ApertureKind::Pwfn) {
            g.aperture = (ApertureKind::Epd, sys.paraxial().epd);
        }
        let g = g.build_raw()?;
        Ok(GhostSystem {
            sys: g,
            a,
            b,
            origin,
            at: (at_a, at_b),
        })
    }
}

/// 元の系の面の番号を持つ欄を、展開した系（面ごとの元の番号 `origin`）に合わせる。大域の座標の基準・機構部品・面の仕上げ・視野の
/// 条件は、最初に通る写しの番号にする（どの写しも元の面と同じ所にある）。機構部品が保持する面と直交する鏡の組は全部の写し。値を
/// 面へ解き終えたもの（ピックアップ・ソルブ・座標の戻り・マルチコンフィグの表・マクロ）と、玉・群・名前・描く立体・プリズムの口は、
/// 元の番号で違う面に効かないように外す
fn renumber(g: &mut lensbench_core::Prescription, origin: &[Option<usize>]) {
    use lensbench_core::system::types::{FieldCond, FieldType};
    let first = |j: usize| origin.iter().position(|&x| x == Some(j));
    g.glrs = first(g.glrs).unwrap_or(1);
    for m in &mut g.mechanics {
        m.surface = first(m.surface).unwrap_or(m.surface);
        m.holds = (0..origin.len())
            .filter(|&k| origin[k].is_some_and(|j| m.holds.contains(&j)))
            .collect();
    }
    // 直交する鏡の組は、通るたびに 1 組（鏡は a・b にならないので、どの回も組の全部を続けて通る）
    g.mirror_sets = std::mem::take(&mut g.mirror_sets)
        .iter()
        .flat_map(|set| {
            let copies: Vec<usize> = (0..origin.len())
                .filter(|&k| origin[k].is_some_and(|j| set.contains(&j)))
                .collect();
            copies
                .chunks(set.len().max(1))
                .map(<[usize]>::to_vec)
                .collect::<Vec<_>>()
        })
        .collect();
    for f in &mut g.finishes {
        for j in [&mut f.surface, &mut f.edge].into_iter().flatten() {
            *j = first(*j).unwrap_or(*j);
        }
    }
    if let FieldType::Solve(c) = &mut g.field_type {
        match c {
            FieldCond::Position { surf } => *surf = first(*surf).unwrap_or(*surf),
            FieldCond::DirSum { s1, s2 } | FieldCond::DirDiff { s1, s2 } => {
                for j in [s1, s2] {
                    *j = first(*j).unwrap_or(*j);
                }
            }
        }
    }
    for d in &mut g.surfaces {
        d.coord_return = None;
    }
    g.place_returns = Default::default();
    g.pickups.clear();
    g.solves.clear();
    g.macros.clear();
    g.macro_parms.clear();
    g.configs = None;
    g.units.clear();
    g.names.clear();
    g.surface_names.clear();
    g.block_gaps.clear();
    g.solids.clear();
    g.ports.clear();
}

/// ゴーストの近軸の量（主波長）
#[derive(Debug, Clone, Copy)]
pub struct GhostParaxial {
    pub a: usize,
    pub b: usize,
    /// 像面での近軸の周辺光線の高さ（ゴーストのぼけの半径）
    pub marginal_y: f64,
    /// 像面での近軸の周辺光線の角度（像空間の媒質での u）
    pub marginal_u: f64,
    /// 像面から近軸のゴーストの焦点までの距離（光の進む向きが正。無限遠は inf）
    pub focus: f64,
    /// 近軸の作動 F 値（ゴーストの光束の、像空間での）
    pub wfno: f64,
}

/// ゴーストの系の近軸の量
pub fn paraxial(g: &GhostSystem) -> GhostParaxial {
    let s = &g.sys;
    let p = s.paraxial();
    let img = s.image();
    let (ym, um) = (&p.marginal.0, &p.marginal.1);
    let (y, u) = (ym[img], um[img - 1]);
    GhostParaxial {
        a: g.a,
        b: g.b,
        marginal_y: y,
        marginal_u: u,
        focus: if u != 0.0 { -y / u } else { f64::INFINITY },
        wfno: p.wfno,
    }
}

/// ゴーストの一覧の 1 行
#[derive(Debug, Clone)]
pub struct GhostInfo {
    pub par: GhostParaxial,
    /// 軸上の視野の主光線の強度の比（ゴースト / 元の系、主波長、x・y の偏光の平均）。膜込みの反射率・透過率・吸収を含む。
    /// 求められないとき（光線が届かない、膜の係数がない）は Err に理由
    pub intensity: std::result::Result<f64, String>,
}

/// 偏光の入力（x・y の直線偏光）
fn pols() -> [[C64; 2]; 2] {
    [
        [C64::new(1.0, 0.0), C64::new(0.0, 0.0)],
        [C64::new(0.0, 0.0), C64::new(1.0, 0.0)],
    ]
}

/// 電場の強度（偏光の入力の平均）
fn power_of(e: &[[C64; 3]]) -> f64 {
    e.iter()
        .map(|e| e.iter().map(|z| z.norm_sqr()).sum::<f64>())
        .sum::<f64>()
        / 2.0
}

/// 系の軸上の視野の主光線の強度（主波長、x・y の偏光の平均）
fn chief_power(s: &System, coat: &Coatings) -> std::result::Result<f64, String> {
    let pols = pols();
    let t = s.try_trace_pol(
        FieldSel::Norm(0.0, 0.0),
        &[0.0],
        &[0.0],
        None,
        PolIn::new(&pols, coat),
    )?;
    let r = &t.trace.rays[0];
    if r.status.surf().is_some() {
        return Err(stops_at(r.status.code()));
    }
    let p = power_of(&t.e[0]);
    if !p.is_finite() {
        return Err(NO_COEF.into());
    }
    Ok(p)
}

fn stops_at(j: usize) -> String {
    format!("the chief ray stops at surface {j}")
}

const NO_COEF: &str = "the polarization coefficients can't be found";

/// 1 組を展開した系で求める（[`survey`] の使い回しができない組と、照合用）
fn survey_one(
    u: &Unfolder,
    a: usize,
    b: usize,
    main: &std::result::Result<f64, String>,
    coat: &Coatings,
) -> Result<GhostInfo> {
    let g = u.system(a, b)?;
    let intensity = match (main, chief_power(&g.sys, coat)) {
        (Ok(m), Ok(p)) => Ok(p / m),
        (Err(e), _) => Err(format!("the original system: {e}")),
        (_, Err(e)) => Err(e),
    };
    Ok(GhostInfo {
        par: paraxial(&g),
        intensity,
    })
}

/// first..=last の面の全部の組を、1 組ずつ展開した系で求める（[`survey`] と同じ値になることの照合用）
#[doc(hidden)]
pub fn survey_unfolded(
    sys: &System,
    first: usize,
    last: usize,
    coat: &Coatings,
) -> Result<Vec<GhostInfo>> {
    let main = chief_power(sys, coat);
    let u = Unfolder::new(sys);
    let ps = pairs(sys, first, last);
    lensbench_core::par::map(&ps, |&(a, b)| survey_one(&u, a, b, &main, coat))
        .into_iter()
        .collect()
}

/// 組 (a, b) を、a ごとの系 ga（a で反射し、いちばん前の b まで戻る系）と b ごとの系 tb（b で反射して像面へ進む系）
/// に区切ったもの。展開した系 (a, b) の面の並びは、ga の 0..kb と tb の at.1.. をつないだものと同じ
struct Split<'s> {
    ga: &'s GhostSystem,
    /// ga での b の写しの番号（展開した系 (a, b) での b の反射の面の番号と同じ）
    kb: usize,
    tb: &'s GhostSystem,
}

impl Split<'_> {
    /// 展開した系の番号 i を (ga か tb, その系での番号) に
    fn img(&self) -> usize {
        self.kb + self.tb.sys.image() - self.tb.at.1
    }

    /// 展開した系の近軸光線（[`System::ptrace`] と同じ値）の、展開した系の面 sg での高さ、像面での高さ、像面の前の
    /// 傾き。ga の部分は (y1, u0) ごとに前の組の続きから追う（区切っても同じビット）
    fn ptrace(&self, y1: f64, u0: f64, w: usize, sg: usize, c: &mut ParCache) -> [f64; 3] {
        let (ga, tb) = (&self.ga.sys, &self.tb.sys);
        let key = (y1.to_bits(), u0.to_bits());
        let i = match c.runs.iter().position(|r| r.key == key) {
            Some(i) => i,
            None => {
                let na = ga.surfaces.len();
                let (mut y, mut u) = (vec![f64::NAN; na], vec![f64::NAN; na]);
                let t0 = ga.surfaces[0].t;
                y[0] = y1 - u0 * if t0.is_finite() { t0 } else { 0.0 };
                u[0] = u0;
                c.runs.push(Run {
                    key,
                    next: 1,
                    st: PState {
                        y: y1,
                        u: u0,
                        n: ga.n(0)[w],
                    },
                    y,
                    u,
                });
                c.runs.len() - 1
            }
        };
        let r = &mut c.runs[i];
        if r.next < self.kb {
            r.st = ga.ptrace_resume(
                Section::Y,
                r.next,
                r.st,
                w,
                self.kb - 1,
                true,
                &mut r.y,
                &mut r.u,
            );
            r.next = self.kb;
        }
        let nt = tb.surfaces.len();
        c.yt.clear();
        c.yt.resize(nt, f64::NAN);
        c.ut.clear();
        c.ut.resize(nt, f64::NAN);
        let at = self.tb.at.1;
        tb.ptrace_resume(
            Section::Y,
            at,
            r.st,
            w,
            tb.image(),
            false,
            &mut c.yt,
            &mut c.ut,
        );
        let get = |v: &[f64], vt: &[f64], i: usize| {
            if i < self.kb {
                v[i]
            } else {
                vt[i - self.kb + at]
            }
        };
        let img = self.img();
        [
            get(&r.y, &c.yt, sg),
            get(&r.y, &c.yt, img),
            get(&r.u, &c.ut, img - 1),
        ]
    }

    /// 展開した系 (a, b) の近軸の量（[`paraxial`] と同じ値: [`System::paraxial`] の求め方のうち、ゴーストの系で
    /// 使うところ）
    fn paraxial(&self, sys: &System, c: &mut ParCache) -> GhostParaxial {
        let (a, b) = (self.ga.a, self.tb.b);
        let pw = sys.primary;
        let s = sys.stop();
        // 展開した系の絞り: 最初に通る写し
        let sg = if s <= a {
            s
        } else {
            let at = self.tb.at.1;
            let q = (at..self.tb.origin.len())
                .find(|&i| self.tb.origin[i] == Some(s))
                .expect("stop after the reflections");
            self.kb + q - at
        };
        let t0 = sys.surfaces[0].t;
        let la = self.ptrace(1.0, 0.0, pw, sg, c)[0];
        let lb = self.ptrace(0.0, 1.0, pw, sg, c)[0];
        let enpp = if sys.telecentric || la.abs() < 1e-300 {
            ENPP_MAX
        } else {
            let e = lb / la;
            if e.abs() >= ENPP_MAX {
                ENPP_MAX
            } else {
                e
            }
        };
        let (kind, val) = match sys.aperture.0 {
            ApertureKind::FNum | ApertureKind::Pwfn => (ApertureKind::Epd, sys.paraxial().epd),
            _ => sys.aperture,
        };
        let mut u_obj: Option<f64> = None;
        let epd = match kind {
            ApertureKind::Float => {
                let semi = sys.surfaces[s].semi;
                if sys.infinite() {
                    2.0 * semi / la.abs()
                } else {
                    let u = semi / (lb + la * t0).abs();
                    u_obj = Some(u);
                    2.0 * u * (enpp + t0).abs()
                }
            }
            ApertureKind::Na | ApertureKind::Cone => {
                let n0 = sys.n(0)[pw];
                let th = if kind == ApertureKind::Na {
                    (val / n0).asin()
                } else {
                    val.to_radians()
                };
                let u = th.tan();
                u_obj = Some(u);
                2.0 * u * (enpp + t0).abs()
            }
            _ => val,
        };
        let [_, y, u] = if sys.infinite() {
            self.ptrace(epd / 2.0, 0.0, pw, sg, c)
        } else {
            let u = *u_obj.get_or_insert(epd / 2.0 / (enpp + t0));
            self.ptrace(u * t0, u, pw, sg, c)
        };
        let n_i = self.tb.sys.image_index(pw);
        GhostParaxial {
            a,
            b,
            marginal_y: y,
            marginal_u: u,
            focus: if u != 0.0 { -y / u } else { f64::INFINITY },
            wfno: if u != 0.0 {
                1.0 / (2.0 * n_i * u.abs())
            } else {
                f64::INFINITY
            },
        }
    }
}

/// a ごとの近軸光線の途中（[`Split::ptrace`]）
#[derive(Default)]
struct ParCache {
    runs: Vec<Run>,
    yt: Vec<f64>,
    ut: Vec<f64>,
}

/// 始めの (y1, u0) ごとの、ga の面 next の前までの近軸光線
struct Run {
    key: (u64, u64),
    next: usize,
    st: PState,
    y: Vec<f64>,
    u: Vec<f64>,
}

/// 主光線を区切って追えるか（系ごと）。視野・開口の決め方がゴーストの系ごとに変わらず、偏光の状態を面の間で
/// 渡せること。できなければ 1 組ずつ展開した系で求める
fn split_ok(sys: &System) -> bool {
    use lensbench_core::system::types::FieldType;
    let vig0 = sys
        .vig_factors(0.0, 0.0)
        .is_ok_and(|v| v[0] == 0.0 && v[1] == 0.0);
    matches!(sys.field_type, FieldType::Angle | FieldType::ObjH)
        && vig0
        && !sys.surfaces.iter().any(|d| d.bire.is_some())
        && !(sys.mech_clip && !sys.mechanics.is_empty())
}

/// first..=last の面の全部の組の近軸の量と強度の比
///
/// 組ごとに展開した系を作ると面数の 3 乗になるので、a ごとの系（a で反射し、いちばん前の b まで戻る）と
/// b ごとの系（b で反射して像面へ進む）を 1 回ずつ作り、主光線と近軸光線を区切って追う: a ごとに往路と戻りを
/// 1 回だけ追い、組ごとには b から像面までだけを追う。値は展開した系で求めたもの（[`survey_unfolded`]）と
/// 丸めの差（区切りで大域の座標を通す分）まで同じ。区切れない系・組は展開した系で求める
pub fn survey(sys: &System, first: usize, last: usize, coat: &Coatings) -> Result<Vec<GhostInfo>> {
    let ps = pairs(sys, first, last);
    let main = chief_power(sys, coat);
    let u = Unfolder::new(sys);
    if ps.is_empty() {
        return Ok(Vec::new());
    }
    // GRIN などで展開できない系は最初の組の誤り（1 組ずつ求めるときと同じ）
    u.check()?;
    let split = split_ok(sys);
    let aim = sys.aiming != Aiming::Off;
    let s = sys.stop();
    let pw = sys.primary;
    // b ごとの系: b の次に反射する面（組の中でいちばん前の a）で作る
    let mut bs: Vec<(usize, usize)> = Vec::new();
    for &(a, b) in &ps {
        match bs.last_mut() {
            Some((bb, aa)) if *bb == b => *aa = (*aa).min(a),
            _ => bs.push((b, a)),
        }
    }
    let tbs = lensbench_core::par::map_or_cancel(&bs, |&(b, a)| {
        let g = u.system(a, b).ok()?;
        let ps = g.sys.pol_surfaces(pw, coat).ok();
        Some((g, ps))
    })?;
    // b から像面までの追跡の準備（組ごとに使い回す）
    let paths: Vec<Option<PolPath>> = tbs
        .iter()
        .map(|t| {
            let (g, _) = t.as_ref()?;
            g.sys.pol_path(g.at.1, g.sys.image(), pw).ok()
        })
        .collect();
    let tb_of = |b: usize| {
        let i = bs.binary_search_by_key(&b, |x| x.0).ok()?;
        let (g, ps) = tbs[i].as_ref()?;
        Some((g, ps, paths[i].as_ref()))
    };
    // a ごとに: 組の b を大きい順に
    let mut as_: Vec<(usize, Vec<usize>)> = Vec::new();
    {
        let mut v = ps.clone();
        v.sort_by_key(|&(a, b)| (a, std::cmp::Reverse(b)));
        for (a, b) in v {
            match as_.last_mut() {
                Some((aa, bv)) if *aa == a => bv.push(b),
                _ => as_.push((a, vec![b])),
            }
        }
    }
    let pols = pols();
    let rows = lensbench_core::par::map_or_cancel(&as_, |(a, bv)| -> Vec<Result<GhostInfo>> {
        let a = *a;
        let bmin = *bv.last().expect("pairs of a");
        let ga = u.system(a, bmin).ok();
        let ps_a = ga.as_ref().and_then(|g| g.sys.pol_surfaces(pw, coat).ok());
        // 主光線を区切って追えるか（実光線のエイミングは絞りまでを追うので、絞りが a より後ろなら組ごとに違う）
        let split_a = split && !(aim && s > a) && ps_a.is_some();
        // ga での主光線の今の状態
        let mut pre = Pre::Start;
        let mut pcache = ParCache::default();
        let mut out = Vec::with_capacity(bv.len());
        for &b in bv {
            if lensbench_core::par::cancelled() {
                break;
            }
            let (Some(ga), Some((tbg, ps_b, path_b))) = (ga.as_ref(), tb_of(b)) else {
                out.push(survey_one(&u, a, b, &main, coat));
                continue;
            };
            let kb = (ga.at.0 + 1..ga.origin.len())
                .find(|&i| ga.origin[i] == Some(b))
                .expect("copy of b in the system of a");
            // b の後の光の向きは、a で反射するまでの傾いた面（BS の膜・折り曲げの鏡）にもよる。tb の a は b の次の面なので、
            // 違えば展開した系で
            if !ga.sys.light_goes_on(kb, &tbg.sys, tbg.at.1) {
                out.push(survey_one(&u, a, b, &main, coat));
                continue;
            }
            let sp = Split { ga, kb, tb: tbg };
            let par = sp.paraxial(sys, &mut pcache);
            let p = match (ps_a.as_ref(), ps_b.as_ref(), path_b) {
                (Some(ps_a), Some(ps_b), Some(path_b)) if split_a => {
                    chief_split(&mut pre, ga, kb, tbg, ps_a, ps_b, path_b, &pols, pw)
                }
                _ => None,
            };
            out.push(match p {
                Some(p) => Ok(GhostInfo {
                    par,
                    intensity: match (&main, p) {
                        (Ok(m), Ok(p)) => Ok(p / m),
                        (Err(e), _) => Err(format!("the original system: {e}")),
                        (_, Err(e)) => Err(e),
                    },
                }),
                None => survey_one(&u, a, b, &main, coat).map(|g| GhostInfo {
                    par,
                    intensity: g.intensity,
                }),
            });
        }
        out
    })?;
    // 並びを (b, a) の順に戻す（誤りは 1 組ずつ求めるときと同じく、その順で最初のもの）
    let mut all: Vec<((usize, usize), Result<GhostInfo>)> = Vec::with_capacity(ps.len());
    for ((a, bv), r) in as_.iter().zip(rows) {
        all.extend(bv.iter().map(|&b| (b, *a)).zip(r));
    }
    all.sort_by_key(|x| x.0);
    all.into_iter().map(|x| x.1).collect()
}

/// a ごとの系の主光線の状態（[`chief_split`]）
enum Pre {
    /// まだ追っていない
    Start,
    /// 面 next より前まで追った（vig: それまでにけられた）
    At { next: usize, r: PolRay, vig: bool },
    /// 往路・戻りの面で止まった（この a の残りの組も同じ面で止まる）
    Stopped(usize),
    /// 区切って追えない（残りの組は展開した系で）
    Bad,
}

/// 組 (a, b) の主光線の強度を、ga の面 kb − 1 まで（前の組の続きから）と tb の b から像面までに区切って追う。
/// None は区切って求められない（展開した系で求める）
#[allow(clippy::too_many_arguments)]
fn chief_split(
    pre: &mut Pre,
    ga: &GhostSystem,
    kb: usize,
    tb: &GhostSystem,
    ps_a: &[PolSurf],
    ps_b: &[PolSurf],
    path_b: &PolPath,
    pols: &[[C64; 2]],
    pw: usize,
) -> Option<std::result::Result<f64, String>> {
    let (r, vig_before) = match std::mem::replace(pre, Pre::Bad) {
        Pre::Bad => return None,
        Pre::Stopped(j) => {
            *pre = Pre::Stopped(j);
            return Some(Err(stops_at(j)));
        }
        Pre::Start => (
            ga.sys
                .pol_ray_launch(FieldSel::Norm(0.0, 0.0), pw, kb - 1, pols, ps_a)
                .ok()?,
            false,
        ),
        Pre::At { next, r, vig } => (ga.sys.pol_ray_from(next, kb - 1, &r, pw, ps_a).ok()?, vig),
    };
    if let Some(j) = r.status.surf() {
        *pre = Pre::Stopped(j);
        return Some(Err(stops_at(j)));
    }
    if r.err.is_some() {
        // 係数の誤りの文は展開した系の面の名前を持つので、展開した系で
        return None;
    }
    let vig = vig_before || r.vig != 0;
    let at = tb.at.1;
    let t = tb.sys.pol_ray_along(path_b, &r, ps_b);
    *pre = Pre::At { next: kb, r, vig };
    if let Some(j) = t.status.surf() {
        return Some(Err(stops_at(j - at + kb)));
    }
    if t.err.is_some() && !vig && t.vig == 0 {
        return None;
    }
    let p = power_of(&t.e);
    Some(if p.is_finite() {
        Ok(p)
    } else {
        Err(NO_COEF.into())
    })
}

/// 組ごとの、軸上の主光線（主波長）の位相・群の光路長の元の経路との差（真空の長さ、[`Disp`]）。届かない組は None
///
/// 傾き・偏心の無い系で軸上の主光線が軸に沿って進む区間では、ゴーストの経路は元の経路に b と a の間の往復を足した
/// ものなので、差はその区間の光路長の 2 倍（元の経路の区間をそのまま使う）。軸に沿わない組・反射する面が回転対称で
/// ない組だけ、展開した系を追う（並列）。値は展開した系で求めたもの（[`path_differences_unfolded`]）と丸めの差まで同じ。
/// 中断を頼まれたら誤り
pub fn path_differences(sys: &System, ps: &[(usize, usize)]) -> Result<Vec<Option<Disp>>> {
    let w = sys.primary;
    let lam = sys.wavelengths[w];
    let Ok(segs) = sys.ray_segments(w, (0.0, 0.0), (0.0, 0.0)) else {
        return Ok(vec![None; ps.len()]);
    };
    let nominal = Disp::of_segments(&segs, lam);
    let u = Unfolder::new(sys);
    let last = sys.surfaces.len() - 1;
    let ordered = segs.windows(2).all(|x| x[0].surf < x[1].surf);
    let plain = last >= 1 && u.all_plain(1, last) && ordered;
    // 区間 i が軸に沿うか（長さが前の区間の面からの軸上の距離に等しい）。外れた区間の数の累積と、光路長の累積
    let mut bad = vec![0usize];
    let mut pre = vec![Jet3::k(0.0)];
    for (i, g) in segs.iter().enumerate() {
        let ok = i > 0 && {
            let k0 = segs[i - 1].surf;
            let d: f64 = (k0..g.surf).map(|j| sys.surfaces[j].t.abs()).sum();
            (g.length - d).abs() <= 1e-9 * d.max(1.0)
        };
        bad.push(bad[i] + usize::from(!ok));
        pre.push(pre[i] + Jet3::k(g.length) * g.n);
    }
    let sym = |k: usize| {
        let d = &sys.surfaces[k];
        d.figure().is_none()
            && matches!(
                d.typ(),
                SurfType::Standard | SurfType::EvenAsph | SurfType::Toroidal
            )
    };
    let fast = |a: usize, b: usize| -> Option<Disp> {
        if !(plain && sym(a) && sym(b)) {
            return None;
        }
        let i0 = segs.binary_search_by_key(&b, |g| g.surf).ok()?;
        let i1 = segs.binary_search_by_key(&a, |g| g.surf).ok()?;
        // b に着く区間から a に着く区間まで全部が軸に沿う
        if bad[i1 + 1] != bad[i0] {
            return None;
        }
        Some(Disp::of(Jet3::k(2.0) * (pre[i1 + 1] - pre[i0 + 1]), lam))
    };
    let first: Vec<Option<Option<Disp>>> = ps.iter().map(|&(a, b)| fast(a, b).map(Some)).collect();
    let slow: Vec<(usize, usize)> = ps
        .iter()
        .zip(&first)
        .filter(|(_, f)| f.is_none())
        .map(|(p, _)| *p)
        .collect();
    let mut rest = lensbench_core::par::map_or_cancel(&slow, |&(a, b)| {
        unfolded_difference(&u, a, b, &nominal)
    })?
    .into_iter();
    Ok(first
        .into_iter()
        .map(|f| f.unwrap_or_else(|| rest.next().expect("one per slow pair")))
        .collect())
}

/// 組ごとに展開した系を追って求める [`path_differences`]（照合用）
#[doc(hidden)]
pub fn path_differences_unfolded(sys: &System, ps: &[(usize, usize)]) -> Vec<Option<Disp>> {
    let w = sys.primary;
    let Ok(segs) = sys.ray_segments(w, (0.0, 0.0), (0.0, 0.0)) else {
        return vec![None; ps.len()];
    };
    let nominal = Disp::of_segments(&segs, sys.wavelengths[w]);
    let u = Unfolder::new(sys);
    lensbench_core::par::map(ps, |&(a, b)| unfolded_difference(&u, a, b, &nominal))
}

fn unfolded_difference(u: &Unfolder<'_>, a: usize, b: usize, nominal: &Disp) -> Option<Disp> {
    let g = u.system(a, b).ok()?;
    let w = g.sys.primary;
    let segs = g.sys.ray_segments(w, (0.0, 0.0), (0.0, 0.0)).ok()?;
    Some(Disp::of_segments(&segs, g.sys.wavelengths[w]).minus(nominal))
}
