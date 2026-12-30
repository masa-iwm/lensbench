//! ヤコビアン 1 回の中で項の間で共有する計算（変数をずらした系・開始の光線・射出瞳の微分）

use super::{launch_of, waves, TermKind};
use lensbench_core::error::Result;
use lensbench_core::param::Kind;
use lensbench_core::param::Param;
use lensbench_core::pupil::exit_pupil_near;
use lensbench_core::solves::SolveKind;
use lensbench_core::system::{FieldSel, System};
use lensbench_core::LockExt;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// ヤコビアン 1 回の中で項の間で共有する計算: 変数をずらした系・開始の光線・[`JacCache::launch_moves`] の答え・射出瞳の微分。
/// どれも項ごとに求めたときと同じ値（同じ計算を 1 回にするだけ）
pub(super) struct JacCache {
    nv: usize,
    /// (構成, 変数) ごとの、変数を刻みだけずらした系（作れなければ None）
    shifted: Vec<OnceLock<Option<System>>>,
    /// (構成, 変数) ごとの、変数を −刻みだけずらした系（光線の始め方の微分の中心差分、[`JacCache::pair`]）
    shifted_m: Vec<OnceLock<Option<System>>>,
    /// 並列計算の前に求めた (構成, 視野, 波長) ごとの元の系の開始の光線（ロックなしで読む）
    pre_launch: Vec<(LaunchKey, Launch)>,
    /// (構成, 視野, 波長) ごとの元の系の開始の光線（求まらなければ None）
    launch: Mutex<Vec<(LaunchKey, Launch)>>,
    /// 並列計算の前に求めた (構成, 変数) ごとの [`JacCache::launch_moves`] の答え（ロックなしで読む）
    pre_moves: Vec<Vec<(FieldSel, Option<usize>, bool)>>,
    /// (構成, 変数, 視野, 波長の指定) ごとの [`JacCache::launch_moves`] の答え
    moves: Mutex<Vec<(MovesKey, bool)>>,
    /// 構成ごとの射出瞳の微分
    pub(super) pupil: Vec<PupilCache>,
}

type LaunchKey = (usize, FieldSel, usize);
/// 開始の光線（求まらなければ None）
type Launch = Option<Arc<Vec<f64>>>;
type MovesKey = (usize, usize, FieldSel, Option<usize>);

/// 項が光線の始め方に依存するときの (視野, 波長)
fn term_launch_fw(k: &TermKind) -> Option<(FieldSel, Option<usize>)> {
    match k {
        TermKind::Spot { field, wave, .. }
        | TermKind::Wavefront { field, wave, .. }
        | TermKind::Centroid { field, wave, .. }
        | TermKind::Ray { field, wave, .. }
        | TermKind::RayPath { field, wave, .. }
        | TermKind::ParaxRay { field, wave, .. }
        | TermKind::FNum { field, wave, .. }
        | TermKind::Opd { field, wave, .. } => Some((*field, *wave)),
        _ => None,
    }
}

impl JacCache {
    pub(super) fn new(nc: usize, nv: usize) -> JacCache {
        JacCache {
            nv,
            shifted: (0..nc * nv).map(|_| OnceLock::new()).collect(),
            shifted_m: (0..nc * nv).map(|_| OnceLock::new()).collect(),
            pre_launch: Vec::new(),
            launch: Mutex::new(Vec::new()),
            pre_moves: vec![Vec::new(); nc * nv],
            moves: Mutex::new(Vec::new()),
            pupil: (0..nc).map(|_| Mutex::new(HashMap::new())).collect(),
        }
    }

    /// ヤコビアンの各項が同時に同じ順で `OnceLock` を奪い合わないよう、必要な ±h の系・開始光線の判定・射出瞳の微分を
    /// 変数ごとに並列に前計算して埋める
    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare(
        &mut self,
        sys: &[System],
        vars: &[super::Var],
        x: &[f64],
        steps: &[f64],
        terms: &[super::Term],
        acts: &[Vec<usize>],
        eligible: &[bool],
    ) {
        if !eligible.iter().any(|&e| e) {
            return;
        }
        let nc = sys.len();
        let nv = self.nv;
        let mut need_cfg = vec![false; nc];
        let mut need_shift = vec![false; nc * nv];
        let mut fw_jobs: Vec<(usize, FieldSel, Option<usize>)> = Vec::new();
        let mut launch_jobs: Vec<(usize, FieldSel, usize)> = Vec::new();
        let mut move_jobs: Vec<(usize, usize, FieldSel, Option<usize>)> = Vec::new();
        let mut pupil_jobs: Vec<(usize, Param)> = Vec::new();
        let mut fw_seen: Vec<Vec<usize>> = Vec::new();

        for (ti, t) in terms.iter().enumerate() {
            if !eligible[ti] {
                continue;
            }
            let c = t.config;
            need_cfg[c] = true;
            let fw_idx = term_launch_fw(&t.kind).map(|(field, wave)| {
                if let Some(idx) = fw_jobs
                    .iter()
                    .position(|e| e.0 == c && e.1 == field && e.2 == wave)
                {
                    idx
                } else {
                    let idx = fw_jobs.len();
                    fw_jobs.push((c, field, wave));
                    fw_seen.push(Vec::new());
                    for w in waves_with_primary(&sys[c], wave) {
                        if !launch_jobs
                            .iter()
                            .any(|e| e.0 == c && e.1 == field && e.2 == w)
                        {
                            launch_jobs.push((c, field, w));
                        }
                    }
                    idx
                }
            });
            let needs_pupil = matches!(t.kind, TermKind::Wavefront { .. } | TermKind::Opd { .. });
            for &q in &acts[ti] {
                if !vars[q].plain_in(c) {
                    continue;
                }
                need_shift[c * nv + q] = true;
                if let Some(idx) = fw_idx {
                    if !fw_seen[idx].contains(&q) {
                        fw_seen[idx].push(q);
                        let (_, field, wave) = fw_jobs[idx];
                        move_jobs.push((c, q, field, wave));
                    }
                }
                if needs_pupil {
                    let p = vars[q].param;
                    if !pupil_jobs.iter().any(|e| e.0 == c && e.1 == p) {
                        pupil_jobs.push((c, p));
                    }
                }
            }
        }

        let cfgs: Vec<usize> = (0..nc).filter(|&c| need_cfg[c]).collect();
        lensbench_core::par::map(&cfgs, |&c| {
            let _ = sys[c].frames();
            let _ = sys[c].paraxial();
        });

        self.pre_launch = lensbench_core::par::map(&launch_jobs, |&(c, field, w)| {
            (
                (c, field, w),
                launch_of(&sys[c], field, w).ok().map(Arc::new),
            )
        });

        let shift_jobs: Vec<(usize, usize)> = (0..nc)
            .flat_map(|c| (0..nv).map(move |q| (c, q)))
            .filter(|&(c, q)| need_shift[c * nv + q])
            .collect();
        lensbench_core::par::map(&shift_jobs, |&(c, q)| {
            let s = &sys[c];
            let p = vars[q].param;
            let opt = s.with_params_fast(&[(p, x[q] + steps[q])]).ok();
            if let Some(ref s2) = opt {
                let _ = s2.frames();
                let _ = s2.paraxial();
            }
            let _ = self.shifted[c * nv + q].set(opt);
        });

        let pre_launch = &self.pre_launch;
        let shifted = &self.shifted;
        let move_results = lensbench_core::par::map(&move_jobs, |&(c, q, field, wave)| {
            let s = &sys[c];
            let s2 = shifted[c * nv + q]
                .get()
                .expect("shifted pre-populated")
                .as_ref();
            let m = match s2 {
                None => true,
                Some(s2) => launch_differs(waves_with_primary(s, wave), |w| {
                    let base = pre_launch
                        .iter()
                        .find(|e| e.0 == (c, field, w))
                        .and_then(|e| e.1.clone())?;
                    Some((base, launch_of(s2, field, w).ok()?))
                }),
            };
            (c, q, field, wave, m)
        });
        for (c, q, field, wave, m) in move_results {
            self.pre_moves[c * nv + q].push((field, wave, m));
        }

        let shift_m_jobs: Vec<(usize, usize)> = shift_jobs
            .into_iter()
            .filter(|&(c, q)| {
                super::launch::chainable(vars[q].param)
                    && self.shifted[c * nv + q].get().is_some_and(Option::is_some)
                    && self.pre_moves[c * nv + q].iter().any(|&(_, _, m)| m)
            })
            .collect();
        lensbench_core::par::map(&shift_m_jobs, |&(c, q)| {
            let s = &sys[c];
            let p = vars[q].param;
            let opt = s.with_params_fast(&[(p, x[q] - steps[q])]).ok();
            if let Some(ref sb) = opt {
                let _ = sb.frames();
                let _ = sb.paraxial();
            }
            let _ = self.shifted_m[c * nv + q].set(opt);
        });

        if !pupil_jobs.is_empty() {
            lensbench_core::par::map(&pupil_jobs, |&(c, p)| {
                let _ = pupil_d(&sys[c], p, Some(&self.pupil[c]));
            });
        }
    }

    fn base_launch(
        &self,
        c: usize,
        s: &System,
        field: FieldSel,
        w: usize,
    ) -> Option<Arc<Vec<f64>>> {
        let key = (c, field, w);
        if let Some((_, v)) = self.pre_launch.iter().find(|e| e.0 == key) {
            return v.clone();
        }
        if let Some((_, v)) = self.launch.lock_ok().iter().find(|e| e.0 == key) {
            return v.clone();
        }
        let v = launch_of(s, field, w).ok().map(Arc::new);
        self.launch.lock_ok().push((key, v.clone()));
        v
    }

    /// 構成 c の系 s の変数 q（パラメータ p、値 v）を ±h ずらした系（どちらかが作れなければ None）
    pub(super) fn pair(
        &self,
        c: usize,
        s: &System,
        q: usize,
        p: Param,
        v: f64,
        h: f64,
    ) -> Option<(&System, &System)> {
        let a = lensbench_core::par::get_or_make(&self.shifted[c * self.nv + q], || {
            s.with_params_fast(&[(p, v + h)]).ok()
        })
        .as_ref()?;
        let b = lensbench_core::par::get_or_make(&self.shifted_m[c * self.nv + q], || {
            s.with_params_fast(&[(p, v - h)]).ok()
        })
        .as_ref()?;
        Some((a, b))
    }

    /// 構成 c の系 s で、変数 q（パラメータ p、値 v）を h ずらすと、項 k の光線の始め方が変わるか。求まらなければ
    /// 変わるとみなす
    #[allow(clippy::too_many_arguments)]
    pub(super) fn launch_moves(
        &self,
        c: usize,
        s: &System,
        k: &TermKind,
        q: usize,
        p: Param,
        v: f64,
        h: f64,
    ) -> bool {
        let Some((field, wave)) = term_launch_fw(k) else {
            return true;
        };
        if let Some(&(_, _, m)) = self.pre_moves[c * self.nv + q]
            .iter()
            .find(|e| e.0 == field && e.1 == wave)
        {
            return m;
        }
        let key = (c, q, field, wave);
        if let Some((_, m)) = self.moves.lock_ok().iter().find(|e| e.0 == key) {
            return *m;
        }
        let s2 = lensbench_core::par::get_or_make(&self.shifted[c * self.nv + q], || {
            s.with_params_fast(&[(p, v + h)]).ok()
        });
        let m = match s2 {
            None => true,
            Some(s2) => launch_differs(waves_with_primary(s, wave), |w| {
                Some((
                    self.base_launch(c, s, field, w)?,
                    launch_of(s2, field, w).ok()?,
                ))
            }),
        };
        self.moves.lock_ok().push((key, m));
        m
    }
}

/// 波長の指定 wave の波長に主波長を足したもの
fn waves_with_primary(s: &System, wave: Option<usize>) -> Vec<usize> {
    let mut ws = waves(s, wave);
    if !ws.contains(&s.primary) {
        ws.push(s.primary);
    }
    ws
}

/// 波長ごとに元の系と変えた系の開始の光線を比べ、どれかが違えば true（求まらなければ true）
fn launch_differs(
    ws: Vec<usize>,
    mut pair: impl FnMut(usize) -> Option<(Arc<Vec<f64>>, Vec<f64>)>,
) -> bool {
    for w in ws {
        let Some((a, b)) = pair(w) else {
            return true;
        };
        let scale = a.iter().fold(1.0f64, |m, x| m.max(x.abs()));
        if a.iter()
            .zip(&b)
            .any(|(x, y)| !((x - y).abs() <= 1e-12 * scale))
        {
            return true;
        }
    }
    false
}

/// 射出瞳の位置の微分と、像空間の屈折率の微分を求めるための ± にずらした系（パラメータ p での中心差分）
pub(super) struct PupilD {
    h: f64,
    /// 射出瞳の位置の微分。参照球を置けないほど遠い（[`exit_pupil_near`] でない）ときは、位置の逆数の微分
    pub(super) de: f64,
    a: System,
    b: System,
}

impl PupilD {
    /// 像空間の屈折率（波長 w）の微分
    pub(super) fn dn(&self, w: usize) -> f64 {
        (self.a.image_index(w) - self.b.image_index(w)) / (2.0 * self.h)
    }
}

/// 構成ごとの [`PupilD`] の共有（射出瞳・像空間の屈折率は視野・光線によらないので、ヤコビアン 1 回の中で
/// 項の間で (構成, 変数) ごとに 1 回だけ求める）
pub(super) type PupilCache = Mutex<HashMap<Param, Arc<PupilD>>>;

/// 射出瞳の位置 [mm] の絶対値がこれより大きければ、微分を逆数の差分から求める
const EXPP_BY_INVERSE: f64 = 1e4;

/// 射出瞳の位置と像空間の屈折率の、パラメータ p での微分（中心差分）。pc があればそこで共有する
pub(super) fn pupil_d(s: &System, p: Param, pc: Option<&PupilCache>) -> Result<Arc<PupilD>> {
    if let Some(d) = pc.and_then(|c| c.lock_ok().get(&p).cloned()) {
        return Ok(d);
    }
    let v = s.get_param(p)?;
    // 回転対称な系の射出瞳は近軸で滑らか。回転対称でない系は実光線の外挿で求めるので 1e-8 程度の
    // 揺れがあり、刻みを大きめにする（中心差分なので、偏心 0 で近軸と実光線の求め方が切り替わる分も
    // 打ち消し合う）
    let at = |h: f64| -> Result<(System, System)> {
        Ok((
            s.with_params_fast(&[(p, v + h)])?,
            s.with_params_fast(&[(p, v - h)])?,
        ))
    };
    let sc = v.abs().max(typical(p.kind));
    let mut h = 1e-6 * sc;
    let (mut a, mut b) = at(h)?;
    if !(a.symmetric() && b.symmetric()) {
        h = 1e-3 * sc;
        (a, b) = at(h)?;
    }
    // 射出瞳が遠い（像側がほぼテレセントリックな）系では、刻みの間に射出瞳が無限遠をまたぐほど位置が動く。
    // 逆数はなめらかなので、逆数の差分から求める
    let (e, ea, eb) = (s.exit_pupil(), a.exit_pupil(), b.exit_pupil());
    let inverse = || (1.0 / ea - 1.0 / eb) / (2.0 * h);
    let de = if !exit_pupil_near(e) {
        inverse()
    } else if e.abs() > EXPP_BY_INVERSE {
        -e * e * inverse()
    } else {
        (ea - eb) / (2.0 * h)
    };
    let d = Arc::new(PupilD { h, de, a, b });
    if let Some(c) = pc {
        c.lock_ok().insert(p, d.clone());
    }
    Ok(d)
}

/// 差分の刻みの目安（種類ごとの値の大きさ）
pub(super) fn typical(k: Kind) -> f64 {
    match k {
        Kind::Curv | Kind::CurvX => 1e-2,
        Kind::Radius | Kind::RadiusX => 10.0,
        Kind::Conic | Kind::ConicX => 1.0,
        Kind::Asph(i) => 1e-3 / lensbench_core::jet::powi(10f64, 2 * i as i32 + 2),
        Kind::Zern(_) | Kind::ErrTerm(_) | Kind::Xy(_) => 1e-3,
        Kind::Lines => 1e2,
        Kind::Phase(_) => 1e2,
        Kind::ErrSize => 1e-2,
        Kind::Dn => 1e-3,
        Kind::Disp => 1e-2,
        Kind::ModelNd => 1e-1,
        Kind::ModelVd => 10.0,
        Kind::ModelDpgf => 1e-2,
        _ => 1.0,
    }
}

/// パラメータ p がこの系では何も変えないか: 無視している面（IGNR）のパラメータで、ほかの面がピックアップせず、
/// ソルブ・傾けた範囲の戻りも参照しない（マルチコンフィグで、ほかの構成でだけ使う面の変数。無視している面は厚さも座標系に効かない）
pub(super) fn inert(s: &System, p: Param) -> bool {
    let Some(j) = p.surface() else {
        return false;
    };
    if j == 0 || j >= s.surfaces.len() || !s.surfaces[j].ignore || !s.macro_parms.is_empty() {
        return false;
    }
    // 傾けた範囲の中の面の厚さは、範囲の戻りの長さに入る
    if s.pickups.iter().any(|q| q.src == j) || s.place_returns.follow(j) {
        return false;
    }
    !s.solves.iter().any(|q| match q.kind {
        SolveKind::Position { other, .. } => {
            let (a, b) = (other.min(q.surf), other.max(q.surf));
            (a..=b).contains(&j)
        }
        SolveKind::Compensator { other, .. }
        | SolveKind::CenterOfCurvature { other }
        | SolveKind::ConcentricSurface { other }
        | SolveKind::ConcentricRadius { other } => other == j,
        SolveKind::MacroCurv { .. } | SolveKind::MacroThick { .. } => true,
        _ => false,
    })
}
