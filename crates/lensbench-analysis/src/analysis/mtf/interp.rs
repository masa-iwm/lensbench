//! 瞳の OPD の格子と 6 点補間（[`super::MtfMethod::Interp`]）、求積の点数の見積もり

use super::*;

/// 瞳の OPD の傾きの最大 [波 / 正規化瞳の半径]。一辺 `Tuning::slope_grid` 点（[-1, 1] を `slope_grid` − 1 区間）の
/// 格子の隣り合う点の差で見積もる（けられた点は飛ばす）
pub fn opd_slope_max(s: &System, field: FieldSel, w: usize) -> Result<f64> {
    Ok(PupilInterp::new(s, field, w, T.slope_grid - 1, &MtfFrame::IDENTITY)?.slope_max())
}

/// MTF の求積の点数 n（None なら OPD の傾きから自動で決める）と、傾きを見積もった格子（`Tuning::slope_grid`）。
/// 傾きは向きによらず正規化瞳の x・y の格子で見積もる（組を回すと格子の点が変わり、n が変わりうる）ので、
/// 組 fr が恒等のときだけ、その格子を補間の格子（[`mtf_interp`]）の最初の候補として返す（同じ大きさなら
/// そのまま使い、同じ点を 2 度追わない）
pub(super) fn pupil_points(
    s: &System,
    field: FieldSel,
    wi: usize,
    n: Option<usize>,
    fr: &MtfFrame,
) -> Result<(usize, Option<PupilInterp>)> {
    Ok(match n {
        Some(n) => (n, None),
        None => {
            let ip = PupilInterp::new(s, field, wi, T.slope_grid - 1, &MtfFrame::IDENTITY)?;
            let n = mtf_points(ip.slope_max());
            (n, fr.is_identity().then_some(ip))
        }
    })
}

/// MTF の補間（求積の点数 n）。格子の一辺を min(n, [`Tuning::interp_grid_start`]) から始め、区間の中点の
/// 標本で補間と直接追跡の差が [`Tuning::interp_tol`] を超えれば 2 倍にする（上限 n。n 以下の格子は従来と同じ）。
/// 格子 n でも差が [`Tuning::interp_mask_tol`] を超えるとき（外挿しない Zernike 面の正規化半径の縁など、OPD に
/// 段差がある系）は、全区間の中点で確かめ、差がそれを超える区間の角の格子点を NaN にする。足にその点を
/// 含む求積点は直接追跡になる。中点の標本（一辺およそ 16 点）の半分以上で超えるときは、格子をすべて NaN にして
/// 全部直接追跡
pub(super) fn mtf_interp(
    s: &System,
    field: FieldSel,
    wi: usize,
    n: usize,
    fr: &MtfFrame,
    first: Option<PupilInterp>,
) -> Result<PupilInterp> {
    let tol = InterpTol {
        start: T.interp_grid_start,
        tol: T.interp_tol,
        mask_tol: T.interp_mask_tol,
    };
    let mut ip = refine_interp(s, field, wi, n.max(T.points_min), fr, first, tol)?;
    // 間引いた中点の間に落ちた段差は、格子の値そのものの跳びで見つける（追う点は増えない）
    if !ip.masked && ip.interp_error_estimate() > tol.mask_tol {
        ip.mask_steps(s, field, wi, tol.mask_tol)?;
    }
    Ok(ip)
}

/// 補間の格子を細かくしていく決まり（[`refine_interp`]）
#[derive(Debug, Clone, Copy)]
struct InterpTol {
    /// 格子の一辺の区間数の初めの上限
    start: usize,
    /// 区間の中点の補間と直接追跡の差の許し [波]。超えれば格子を 2 倍にする
    tol: f64,
    /// 格子が上限 n に届いても差がこれを超える区間は直接追跡に回す [波]
    mask_tol: f64,
}

/// [`mtf_interp`] の決まりを tol で与えたもの（一辺 min(n, tol.start) から、差が tol.tol 以下になるまで 2 倍、上限 n）
fn refine_interp(
    s: &System,
    field: FieldSel,
    wi: usize,
    n: usize,
    fr: &MtfFrame,
    mut first: Option<PupilInterp>,
    tol: InterpTol,
) -> Result<PupilInterp> {
    let mut g = n.min(tol.start);
    loop {
        let mut ip = match first.take() {
            Some(ip) if ip.cells == g => ip,
            _ => PupilInterp::new(s, field, wi, g, fr)?,
        };
        if g < n {
            if ip.sampled_error(s, field, wi)? <= tol.tol {
                return Ok(ip);
            }
            g = (2 * g).min(n);
            continue;
        }
        ip.mask_finest(s, field, wi, tol.mask_tol)?;
        return Ok(ip);
    }
}

/// 1 つの波長の、FFT の PSF の瞳の OPD の補間。瞳の格子を増やして求め直すときは、前に探したところの続きから探す
#[derive(Default)]
pub(crate) struct PsfInterp {
    /// 差が許しを超えた格子の、区間の数と差 [波]（粗い順）
    tried: Vec<(usize, f64)>,
    /// tried の最後の格子で、光が瞳の全部に届いていたか
    lit: bool,
    /// 決まった補間（Some(None) は、上限の格子でも補間が効かない系）
    found: Option<Option<std::sync::Arc<PupilInterp>>>,
}

impl PsfInterp {
    /// 一辺 [`PSF_INTERP_START`] 区間から、区間の中点の補間と直接追跡の差が tol [波] 以下になるまで 2 倍にする。
    /// 区間の数が limit（それより細かいと、補間しても追う本数が減らない）までに収まらない・収まる見込みが無い
    /// （[`interp_hopeless`]）なら None（全部を直接追跡する）。
    /// 全体の上限 n_max でも差が tol を超える区間は直接追跡に回し、半分以上の区間で超える系（格子の面など）は None
    pub(crate) fn get(
        &mut self,
        s: &System,
        field: FieldSel,
        wi: usize,
        limit: usize,
        n_max: usize,
        tol: f64,
    ) -> Result<Option<std::sync::Arc<PupilInterp>>> {
        while self.found.is_none() {
            if interp_hopeless(&self.tried, self.lit, limit, n_max, tol) {
                return Ok(None);
            }
            let g = (self.tried.last()).map_or(PSF_INTERP_START, |t| (2 * t.0).min(n_max));
            let mut ip = PupilInterp::new(s, field, wi, g, &MtfFrame::IDENTITY)?;
            if g < n_max {
                let e = ip.sampled_error(s, field, wi)?;
                if e > tol {
                    self.tried.push((g, e));
                    self.lit = ip.lit();
                    continue;
                }
            } else {
                ip.mask_finest(s, field, wi, tol)?;
            }
            self.found = Some(check_cells(s, field, wi, ip, tol)?.map(std::sync::Arc::new));
        }
        Ok((self.found.clone().flatten()).filter(|ip| ip.cells <= limit))
    }
}

/// 補間の格子を limit 区間まで細かくしても、差が tol に収まる見込みが無いか。tried は差が tol を超えた格子の区間の数と
/// 差 [波]（粗い順）。差は、前の 2 倍で縮んだ割合（初めは [`SMOOTH_SHRINK`]）で縮んでいくとみなす。光の届く縁で OPD が
/// 急に変わる系・粗すぎる系では差がほとんど縮まず、格子を作る時間が全部を追う時間にそのまま上乗せになる。
/// 全体の上限 n_max まで使えるなら、段差の区間だけを直接追跡に回せるので、光が瞳の全部に届く（lit）系は見込みに
/// よらず続ける（届かない所がある系では、追う時間の大半が縁のエイミングで、補間しても減らない）
#[doc(hidden)]
pub fn interp_hopeless(
    tried: &[(usize, f64)],
    lit: bool,
    limit: usize,
    n_max: usize,
    tol: f64,
) -> bool {
    let Some((&(mut g, mut e), before)) = tried.split_last() else {
        return PSF_INTERP_START > limit;
    };
    if 2 * g > limit {
        return true;
    }
    if limit >= n_max && lit {
        return false;
    }
    let shrink = before.last().map_or(SMOOTH_SHRINK, |b| e / b.1);
    while 2 * g <= limit && e > tol {
        g *= 2;
        e *= shrink;
    }
    e > tol
}

/// 格子を 2 倍にしたときに補間の差が縮む割合の、初めの見込み。滑らかな OPD では 6 点の補間なので 1/64 だが、粗い格子では
/// それより速く縮むことがある
const SMOOTH_SHRINK: f64 = 1.0 / 128.0;

/// 補間の格子 ip の全区間の中点を確かめ、補間と直接追跡の差が tol [波] を超える区間を直接追跡に回す。半分以上の区間で
/// 超える系は None
fn check_cells(
    s: &System,
    field: FieldSel,
    wi: usize,
    mut ip: PupilInterp,
    tol: f64,
) -> Result<Option<PupilInterp>> {
    if ip.w.iter().all(|v| v.is_nan()) {
        return Ok(None);
    }
    // 格子を決める確かめは区間の中点を間引いて見るので、狭い所の OPD の段差（面の定義域の縁・全反射の縁など）を
    // 見落としうる。粗い格子なので全区間の中点で確かめ直し（一辺 64 区間で 4 千本ほど）、差が tol を超える区間は
    // 直接追跡に回す。半分以上の区間で超えるなら補間しない
    // 補間できるのに直接追跡では光が通らない中点（区間の中の細いけられ・全反射の帯）の区間も直接追跡に回す
    let cells = ((2.0 / ip.h).round() as usize).max(1);
    let lim = (1.0 + ip.h).powi(2);
    let (mut px, mut py, mut id) = (Vec::new(), Vec::new(), Vec::new());
    for iy in 0..cells {
        for ix in 0..cells {
            let x = -1.0 + (ix as f64 + 0.5) * ip.h;
            let y = -1.0 + (iy as f64 + 0.5) * ip.h;
            if x * x + y * y < lim {
                px.push(x);
                py.push(y);
                id.push((ix, iy));
            }
        }
    }
    let o = frame_opd(s, field, wi, &ip.fr, &px, &py)?;
    let (mut bad, mut seen) = (Vec::new(), 0usize);
    for k in 0..px.len() {
        let Some(v) = ip.eval(px[k], py[k]) else {
            continue;
        };
        seen += 1;
        if !((v - o[k]).abs() <= tol) {
            bad.push(id[k]);
        }
    }
    if 2 * bad.len() >= seen && !bad.is_empty() {
        return Ok(None);
    }
    ip.mask_cells(&bad);
    Ok(Some(ip))
}

/// 補間の値を点ごとに out へ（補間できない点は触らない）。点ごとに独立なので並列でも値は同じ。
/// 文脈（[`scoped`]）は点ごとでなく 1024 点の塊ごとに引き継ぐ（点ごとに引き継ぐと、文脈の Arc の数え直しが
/// スレッドの間で取り合いになり、補間の計算より重くなって並列にしても速くならなかった）
pub(super) fn eval_into(ip: &PupilInterp, x: &[f64], y: &[f64], out: &mut [f64]) {
    const CHUNK: usize = 1024;
    // 中断を頼まれていれば残りの塊を飛ばす（呼び手が check_cancel で誤りにする）
    let stop = lensbench_core::par::cancelled;
    let f = |i: usize, o: &mut f64| {
        if let Some(v) = ip.eval(x[i], y[i]) {
            *o = v;
        }
    };
    if x.len() >= 4 * CHUNK && !lensbench_core::par::sequential() {
        use rayon::prelude::*;
        out.par_chunks_mut(CHUNK)
            .enumerate()
            .for_each(scoped(|(c, ch): (usize, &mut [f64])| {
                if stop() {
                    return;
                }
                for (j, o) in ch.iter_mut().enumerate() {
                    f(c * CHUNK + j, o);
                }
            }));
    } else {
        for (c, ch) in out.chunks_mut(CHUNK).enumerate() {
            if stop() {
                return;
            }
            for (j, o) in ch.iter_mut().enumerate() {
                f(c * CHUNK + j, o);
            }
        }
    }
}

/// 正規化瞳の点 (x, y) の OPD [波]（[`PsfInterp`] の補間 ip、組は恒等）。補間できない点（けられの縁・段差の区間）は
/// 直接追跡する。そのとき補間の格子の追えた点も一緒に追う: 光線のエイミングは解けない光線を同じ束の解けた隣の光線から
/// 解き直すので、縁の光線だけを束にすると隣が無く、全部を 1 束で追ったときに解ける光線まで落ちる（超広角の系）。
/// けられ・止まった点と、エイミングの解けない点（光の届かない所）は NaN
pub(crate) fn psf_opd(
    s: &System,
    field: FieldSel,
    w: usize,
    ip: &PupilInterp,
    x: &[f64],
    y: &[f64],
) -> Result<Vec<f64>> {
    debug_assert!(ip.fr.is_identity());
    let mut out = vec![f64::NAN; x.len()];
    eval_into(ip, x, y, &mut out);
    lensbench_core::par::check_cancel()?;
    let miss: Vec<usize> = (0..x.len()).filter(|&i| out[i].is_nan()).collect();
    if miss.is_empty() {
        return Ok(out);
    }
    let (mut mx, mut my): (Vec<f64>, Vec<f64>) = miss.iter().map(|&i| (x[i], y[i])).unzip();
    for i in 0..ip.w.len() {
        if ip.sampled(i) && ip.w[i].is_finite() {
            let (a, b) = ip.node(i);
            mx.push(a);
            my.push(b);
        }
    }
    let o = opd(s, field, &mx, &my, Some(w), true)?;
    for (k, &i) in miss.iter().enumerate() {
        if o.ok(k) && o.opd[k].is_finite() {
            out[i] = o.opd[k];
        }
    }
    Ok(out)
}

/// [`PsfInterp`] の格子の一辺の初めの区間数
const PSF_INTERP_START: usize = 64;

/// 補間の格子 ip の区間の中点（step 区間おき）で、補間と直接追跡の差 [波]: (区間の番号 ix, iy, 差)。
/// 中点が瞳（半径 1 に区間 1 つ分を足した円）の外の区間と、補間・直接追跡のどちらかができない点は除く
pub(super) fn interp_errors(
    s: &System,
    field: FieldSel,
    wi: usize,
    ip: &PupilInterp,
    step: usize,
) -> Result<Vec<(usize, usize, f64)>> {
    let cells = ((2.0 / ip.h).round() as usize).max(1);
    let lim = if step == 1 { (1.0 + ip.h).powi(2) } else { 1.0 };
    let (mut px, mut py, mut id) = (Vec::new(), Vec::new(), Vec::new());
    for iy in (0..cells).step_by(step) {
        for ix in (0..cells).step_by(step) {
            let x = -1.0 + (ix as f64 + 0.5) * ip.h;
            let y = -1.0 + (iy as f64 + 0.5) * ip.h;
            if x * x + y * y < lim {
                px.push(x);
                py.push(y);
                id.push((ix, iy));
            }
        }
    }
    let o = frame_opd(s, field, wi, &ip.fr, &px, &py)?;
    let mut out = Vec::new();
    for k in 0..px.len() {
        if let (Some(v), true) = (ip.eval(px[k], py[k]), o[k].is_finite()) {
            out.push((id[k].0, id[k].1, (v - o[k]).abs()));
        }
    }
    Ok(out)
}

/// 組 fr の座標 (u, v)（u は球欠 s、v は子午 t の向き。[`MtfFrame::pupil_xy`]）の点の OPD [波]（けられ・止まった点と
/// 有限でない点は NaN）。正規化瞳の座標に直して追跡する（恒等なら直さない）。光線の列（位置・方向など）は 1 本あたり
/// 100 バイトほどあるので、点が多い（補間の格子が一辺 4096 区間で約 1300 万点）ときに全部を一度に追うと数 GB になる。
/// [`opd_chunk`] 点ずつ追って OPD だけを残す（値は一度に追うのと同じ）
pub(super) fn frame_opd(
    s: &System,
    field: FieldSel,
    w: usize,
    fr: &MtfFrame,
    u: &[f64],
    v: &[f64],
) -> Result<Vec<f64>> {
    let mut out = Vec::with_capacity(u.len());
    let n = opd_chunk(s);
    for (cu, cv) in u.chunks(n).zip(v.chunks(n)) {
        lensbench_core::par::check_cancel()?;
        let o = if fr.is_identity() {
            opd(s, field, cu, cv, Some(w), true)?
        } else {
            let (px, py): (Vec<f64>, Vec<f64>) =
                cu.iter().zip(cv).map(|(&a, &b)| fr.pupil_xy(a, b)).unzip();
            opd(s, field, &px, &py, Some(w), true)?
        };
        out.extend((0..cu.len()).map(|k| {
            if o.ok(k) && o.opd[k].is_finite() {
                o.opd[k]
            } else {
                f64::NAN
            }
        }));
    }
    Ok(out)
}

/// [`frame_opd`] が一度に追う点の数。光線の列を数十 MB に抑え、面の多い系では面の数に反比例させて減らす（中断は
/// 塊の間で見るので、249 面で 26 万点の塊だと 0.5 秒待つ）
fn opd_chunk(s: &System) -> usize {
    ((1 << 22) / s.surfaces.len().max(1)).clamp(1 << 14, 1 << 18)
}

/// 組 fr の座標 (u, v) の正方格子で追跡した OPD の補間（各軸 6 点の Lagrange、5 次）。格子が子午・球欠の向きに
/// 沿うので、どちらかの向きにずらした点の列は格子の線に乗る（[`PupilInterp::eval_lines`]）
pub(crate) struct PupilInterp {
    /// 格子の点数（一辺）・[-1, 1] の区間の数・間隔・始点
    m: usize,
    cells: usize,
    pub(super) h: f64,
    x0: f64,
    /// OPD [波]（けられ・止まった点と、追わない円の外の点（[`PupilInterp::sampled`]）は NaN）、行優先 [iy][ix]
    pub(super) w: Vec<f64>,
    /// 格子の向きの組
    pub(crate) fr: MtfFrame,
    /// 段差のある区間を直接追跡に回した（[`refine_interp`]）
    masked: bool,
}

pub(super) const LAG: usize = 6;

impl PupilInterp {
    /// 一辺 n 区間で [-1, 1] を覆い、補間の足が届くよう外側に 3 点ずつ足す。追うのは [`PupilInterp::sampled`] の点だけ
    fn new(s: &System, field: FieldSel, w: usize, n: usize, fr: &MtfFrame) -> Result<PupilInterp> {
        lensbench_core::par::check_cancel()?;
        let h = 2.0 / n as f64;
        let pad = LAG / 2;
        let m = n + 1 + 2 * pad;
        let x0 = -1.0 - pad as f64 * h;
        let mut ip = PupilInterp {
            m,
            cells: n,
            h,
            x0,
            w: vec![f64::NAN; m * m],
            fr: *fr,
            masked: false,
        };
        let idx: Vec<usize> = (0..m * m).filter(|&i| ip.sampled(i)).collect();
        let px: Vec<f64> = idx.iter().map(|&i| ip.node(i).0).collect();
        let py: Vec<f64> = idx.iter().map(|&i| ip.node(i).1).collect();
        let o = frame_opd(s, field, w, fr, &px, &py)?;
        for (k, &i) in idx.iter().enumerate() {
            if o[k].is_finite() {
                ip.w[i] = o[k];
            }
        }
        Ok(ip)
    }

    /// 同じ細かさの、組 fr の向きの格子（[`mtf_interp`] の格子から）。格子点の OPD は今の格子の補間で求め、補間できない点
    /// （円の外の足の点・けられの縁・段差の近く）だけを追う。直接追跡に回す区間のある系は、その区間が格子の向きで
    /// 変わるので、全区間の中点で確かめ直す
    pub(super) fn turned(
        &self,
        s: &System,
        field: FieldSel,
        w: usize,
        fr: &MtfFrame,
    ) -> Result<PupilInterp> {
        let mut ip = PupilInterp {
            w: vec![f64::NAN; self.w.len()],
            fr: *fr,
            ..*self
        };
        if self.masked && self.w.iter().all(|v| v.is_nan()) {
            // すべて直接追跡にする系
            return Ok(ip);
        }
        let idx: Vec<usize> = (0..ip.w.len()).filter(|&i| ip.sampled(i)).collect();
        let (u, v): (Vec<f64>, Vec<f64>) = idx.iter().map(|&i| ip.node(i)).unzip();
        // 正規化瞳の点を、今の格子の座標に（どちらの組も直交する単位ベクトル）
        let g = self.fr;
        let (x, y): (Vec<f64>, Vec<f64>) = (u.iter().zip(&v))
            .map(|(&u, &v)| {
                let (px, py) = fr.pupil_xy(u, v);
                (px * g.s[0] + py * g.s[1], px * g.t[0] + py * g.t[1])
            })
            .unzip();
        let mut o = vec![f64::NAN; idx.len()];
        eval_into(self, &x, &y, &mut o);
        lensbench_core::par::check_cancel()?;
        fill_direct(s, field, w, fr, &u, &v, &mut o)?;
        for (&i, o) in idx.iter().zip(o) {
            ip.w[i] = o;
        }
        if self.masked {
            ip.mask_steps(s, field, w, T.interp_mask_tol)?;
        }
        Ok(ip)
    }

    /// 一辺およそ 48 点に間引いた区間の中点の、補間と直接追跡の差の最大 [波]
    fn sampled_error(&self, s: &System, field: FieldSel, w: usize) -> Result<f64> {
        let step = self.cells.div_ceil(48).max(1);
        Ok((interp_errors(s, field, w, self, step)?.iter()).fold(0.0, |m, &(_, _, e)| m.max(e)))
    }

    /// 上限の格子で、段差・粗すぎる格子を一辺およそ 16 点の中点で探し（安く済ませる）、差が tol [波] を超える区間を
    /// 直接追跡に回す
    fn mask_finest(&mut self, s: &System, field: FieldSel, w: usize, tol: f64) -> Result<()> {
        let errs = interp_errors(s, field, w, self, self.cells.div_ceil(16).max(1))?;
        let nb = errs.iter().filter(|x| x.2 > tol).count();
        if 2 * nb >= errs.len() && nb > 0 {
            // 瞳の半分以上で補間が効かない（格子の面など、OPD が格子の線ごとに折れる系）:
            // 全区間の確かめを省き、すべて直接追跡にする
            self.w.fill(f64::NAN);
            self.masked = true;
        } else if nb > 0 {
            self.mask_steps(s, field, w, tol)?;
        }
        Ok(())
    }

    /// 単位円の中の格子点の全部に光が届くか
    fn lit(&self) -> bool {
        (0..self.w.len()).all(|i| {
            let (x, y) = self.node(i);
            x.hypot(y) > 1.0 || self.w[i].is_finite()
        })
    }

    /// 全区間の中点で補間と直接追跡の差が tol [波] を超える区間を、直接追跡に回す
    fn mask_steps(&mut self, s: &System, field: FieldSel, w: usize, tol: f64) -> Result<()> {
        let bad: Vec<(usize, usize)> = interp_errors(s, field, w, self, 1)?
            .into_iter()
            .filter(|&(_, _, e)| e > tol)
            .map(|(ix, iy, _)| (ix, iy))
            .collect();
        self.mask_cells(&bad);
        Ok(())
    }

    /// 格子点 i の座標
    #[inline]
    fn node(&self, i: usize) -> (f64, f64) {
        (
            self.x0 + (i % self.m) as f64 * self.h,
            self.x0 + (i / self.m) as f64 * self.h,
        )
    }

    /// 格子の値だけから見積もる、区間の中点の補間の誤差の最大 [波]。6 点の Lagrange の中点の誤差は
    /// 6 階の差分 × (5·3·1)² / (2⁶·6!)。滑らかな OPD では補間の誤差そのもの、段差があればその大きさに比例して跳ぶ
    fn interp_error_estimate(&self) -> f64 {
        const BINOM: [f64; 7] = [1.0, -6.0, 15.0, -20.0, 15.0, -6.0, 1.0];
        const MID: f64 = 225.0 / 46080.0;
        let m = self.m;
        let diff = |i: usize, step: usize| -> f64 {
            (BINOM.iter().enumerate())
                .map(|(k, c)| c * self.w[i + k * step])
                .sum::<f64>()
                .abs()
        };
        let mut e = 0.0_f64;
        // 差分の足が格子に収まる始点。f64::max は NaN（けられた点を含む差分）を捨てる
        let fits = |a: usize| a + BINOM.len() <= m;
        for i in 0..m * m {
            if fits(i % m) {
                e = e.max(diff(i, 1));
            }
            if fits(i / m) {
                e = e.max(diff(i, m));
            }
        }
        MID * e
    }

    /// 格子点 i を追うか: 中心から 1 + 5.5h 以内。補間するのは半径 1 + h 以内の点（瞳の中の求積点と、区間の中点の
    /// 確かめ）だけで、その足（各軸 ±3 区間）は中心から 1 + (1 + 3√2)h ≈ 1 + 5.25h 以内に収まる。正方形の
    /// 隅の点（全体の 2 割ほど）は使わないので追わない
    #[inline]
    fn sampled(&self, i: usize) -> bool {
        let (x, y) = self.node(i);
        x.hypot(y) <= 1.0 + 5.5 * self.h
    }

    /// 追った点がどれも有限（けられ・止まった点が無い）か
    pub(super) fn all_finite(&self) -> bool {
        (0..self.w.len()).all(|i| !self.sampled(i) || self.w[i].is_finite())
    }

    /// 単位円（と縁の許し）の中の隣り合う格子点の OPD の差から、OPD の傾きの最大 [波 / 正規化瞳の半径]
    /// （けられた点は飛ばす）
    fn slope_max(&self) -> f64 {
        let m = self.m;
        let ok = |i: usize| {
            let (x, y) = self.node(i);
            x.hypot(y) <= 1.0 + lensbench_core::tol::PUPIL_RIM && self.w[i].is_finite()
        };
        let mut g: f64 = 0.0;
        for iy in 0..m {
            for ix in 0..m {
                let k = iy * m + ix;
                if !ok(k) {
                    continue;
                }
                if ix + 1 < m && ok(k + 1) {
                    g = g.max((self.w[k + 1] - self.w[k]).abs() / self.h);
                }
                if iy + 1 < m && ok(k + m) {
                    g = g.max((self.w[k + m] - self.w[k]).abs() / self.h);
                }
            }
        }
        g
    }

    /// 1 点の補間。足の 36 点のどれかが NaN（けられ）なら None
    pub(super) fn eval(&self, x: f64, y: f64) -> Option<f64> {
        let (wx, ix) = self.weights(x)?;
        let (wy, iy) = self.weights(y)?;
        let mut acc = 0.0;
        for (a, &cy) in wy.iter().enumerate() {
            let o = (iy + a) * self.m + ix;
            let row: &[f64; LAG] = self.w[o..o + LAG].try_into().expect("slice of LAG");
            let mut r = 0.0;
            for k in 0..LAG {
                r += row[k] * wx[k];
            }
            acc += r * cy;
        }
        acc.is_finite().then_some(acc)
    }

    /// 1 軸の Lagrange の重みと足の最初の番号
    fn weights(&self, x: f64) -> Option<([f64; LAG], usize)> {
        let t = (x - self.x0) / self.h;
        // 足が格子に収まる t は [LAG/2 − 1, m − LAG/2)。先に範囲を見る（NaN・無限大もここで落ちる）。
        // t ≥ 0 なので、整数への変換（切り捨て）がそのまま floor になる
        let lo = (LAG / 2 - 1) as f64;
        if !(t >= lo && t < self.m as f64 - (LAG / 2) as f64) {
            return None;
        }
        let i = t as isize - (LAG as isize / 2 - 1);
        debug_assert!(i >= 0 && i as usize + LAG <= self.m);
        let u = t - i as f64; // 足の点 0..LAG に対する位置
        let wv = lensbench_core::interp::lagrange::<LAG>(u);
        Some((wv, i as usize))
    }
}

impl PupilInterp {
    /// 区間 (ix, iy)（[-1, 1] を区切った区間の番号）の 4 隅の格子点を NaN にする（補間させず直接追跡させる）
    fn mask_cells(&mut self, cells: &[(usize, usize)]) {
        let pad = LAG / 2;
        self.masked |= !cells.is_empty();
        for &(ix, iy) in cells {
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (gx, gy) = (pad + ix + dx, pad + iy + dy);
                if gx < self.m && gy < self.m {
                    self.w[gy * self.m + gx] = f64::NAN;
                }
            }
        }
    }
}

/// 組 fr の座標の点 (x, y) の OPD [波]。補間できない点は直接追跡する。けられ・止まった点は NaN
pub(super) fn opd_at(
    s: &System,
    field: FieldSel,
    w: usize,
    fr: &MtfFrame,
    ip: Option<&PupilInterp>,
    x: &[f64],
    y: &[f64],
) -> Result<Vec<f64>> {
    let mut out = vec![f64::NAN; x.len()];
    let mut miss = Vec::new();
    match ip {
        Some(ip) => {
            eval_into(ip, x, y, &mut out);
            lensbench_core::par::check_cancel()?;
            miss.extend((0..x.len()).filter(|&i| out[i].is_nan()));
        }
        None => miss.extend(0..x.len()),
    }
    if !miss.is_empty() {
        let mx: Vec<f64> = miss.iter().map(|&i| x[i]).collect();
        let my: Vec<f64> = miss.iter().map(|&i| y[i]).collect();
        let o = frame_opd(s, field, w, fr, &mx, &my)?;
        for (k, &i) in miss.iter().enumerate() {
            if o[k].is_finite() {
                out[i] = o[k];
            }
        }
    }
    Ok(out)
}

impl PupilInterp {
    /// 1 軸が一定の点の列の補間（行ごとに固定の軸を先に縮約するので [`PupilInterp::eval`] より速い）。
    /// fixed_x なら点は (c, v[i])、そうでなければ (v[i], c)。2 本の列 ca・cb を同じ v で求め、補間できない点は
    /// NaN のまま。AVX2・FMA のある CPU では積和を融合する（lensbench_core::fma）。融合しないときの fixed_x の値は
    /// [`PupilInterp::eval`] とビットまで同じ（足し算の順が同じ）
    #[allow(clippy::too_many_arguments)]
    pub(super) fn eval_lines(
        &self,
        fixed_x: bool,
        ca: f64,
        cb: f64,
        v: &[f64],
        oa: &mut [f64],
        ob: &mut [f64],
        col: &mut [Vec<f64>; 2],
    ) {
        #[cfg(target_arch = "x86_64")]
        {
            if lensbench_core::fma::enabled() {
                // 安全: AVX2・FMA があることを確かめた
                return unsafe { self.eval_lines_fma(fixed_x, ca, cb, v, oa, ob, col) };
            }
        }
        self.eval_lines_impl::<false>(fixed_x, ca, cb, v, oa, ob, col)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    #[allow(clippy::too_many_arguments)]
    unsafe fn eval_lines_fma(
        &self,
        fixed_x: bool,
        ca: f64,
        cb: f64,
        v: &[f64],
        oa: &mut [f64],
        ob: &mut [f64],
        col: &mut [Vec<f64>; 2],
    ) {
        self.eval_lines_impl::<true>(fixed_x, ca, cb, v, oa, ob, col)
    }

    /// F なら積和を融合する（呼ぶのは FMA を有効にした関数の中だけ）
    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    fn eval_lines_impl<const F: bool>(
        &self,
        fixed_x: bool,
        ca: f64,
        cb: f64,
        v: &[f64],
        oa: &mut [f64],
        ob: &mut [f64],
        col: &mut [Vec<f64>; 2],
    ) {
        use lensbench_core::fma::madd;
        let m = self.m;
        let mut have = [false; 2];
        for (j, c) in [ca, cb].into_iter().enumerate() {
            let Some((wc, ic)) = self.weights(c) else {
                continue;
            };
            have[j] = true;
            let cj = &mut col[j];
            cj.clear();
            if fixed_x {
                // 閉包にしない（閉包は FMA を有効にした関数の外でコンパイルされ、融合がソフトの計算になる）
                cj.reserve(m);
                for iy in 0..m {
                    let o = iy * m + ic;
                    let row: &[f64; LAG] = self.w[o..o + LAG].try_into().expect("slice of LAG");
                    let mut r = 0.0;
                    for k in 0..LAG {
                        r = madd::<F>(row[k], wc[k], r);
                    }
                    cj.push(r);
                }
            } else {
                cj.resize(m, 0.0);
                for (a, &wa) in wc.iter().enumerate() {
                    let row = &self.w[(ic + a) * m..(ic + a + 1) * m];
                    for (o, &r) in cj.iter_mut().zip(row) {
                        *o = madd::<F>(r, wa, *o);
                    }
                }
            }
        }
        if !have[0] && !have[1] {
            return;
        }
        if have[0] && have[1] {
            // 2 本とも求まる行（ほとんどの行）: 2 本の和を並べて計算する（それぞれの足し算の順は下と同じ）
            let (c0, c1) = (&col[0][..], &col[1][..]);
            for (i, &x) in v.iter().enumerate() {
                let Some((wv, iv)) = self.weights(x) else {
                    continue;
                };
                let a0: &[f64; LAG] = c0[iv..iv + LAG].try_into().expect("slice of LAG");
                let a1: &[f64; LAG] = c1[iv..iv + LAG].try_into().expect("slice of LAG");
                let mut acc = [0.0f64; 2];
                for a in 0..LAG {
                    acc[0] = madd::<F>(a0[a], wv[a], acc[0]);
                    acc[1] = madd::<F>(a1[a], wv[a], acc[1]);
                }
                if acc[0].is_finite() {
                    oa[i] = acc[0];
                }
                if acc[1].is_finite() {
                    ob[i] = acc[1];
                }
            }
            return;
        }
        for (i, &x) in v.iter().enumerate() {
            let Some((wv, iv)) = self.weights(x) else {
                continue;
            };
            for (j, o) in [&mut oa[i], &mut ob[i]].into_iter().enumerate() {
                if !have[j] {
                    continue;
                }
                let c: &[f64; LAG] = col[j][iv..iv + LAG].try_into().expect("slice of LAG");
                let mut acc = 0.0;
                for a in 0..LAG {
                    acc = madd::<F>(c[a], wv[a], acc);
                }
                if acc.is_finite() {
                    *o = acc;
                }
            }
        }
    }

    /// 格子の OPD が x ↔ y の入れ替えと y の反転で変わらない（|差| ≤ 1e-9 波、けられの形も同じ）か。
    /// 軸上の回転対称な系では子午と球欠の MTF が同じになる
    fn symmetric(&self) -> bool {
        let m = self.m;
        let same = |a: f64, b: f64| (a.is_nan() && b.is_nan()) || (a - b).abs() <= 1e-9;
        (0..m).all(|iy| {
            (0..m).all(|ix| {
                let v = self.w[iy * m + ix];
                same(v, self.w[ix * m + iy]) && same(v, self.w[(m - 1 - iy) * m + ix])
            })
        })
    }
}

/// 子午と球欠の MTF が同じになるか（軸上の回転対称な系）: 格子の OPD が対称（[`PupilInterp::symmetric`]）で、
/// 瞳の縮尺 J が x・y で同じ
pub(super) fn axis_symmetric(jm: &[[f64; 2]; 2], ip: &PupilInterp) -> bool {
    let a = jm[0][0].abs() * lensbench_core::tol::JACOBIAN_REL;
    (jm[0][0] - jm[1][1]).abs() <= a && jm[0][1].abs() <= a && jm[1][0].abs() <= a && ip.symmetric()
}

/// 直接追跡の点（補間できなかった点、組 fr の座標）を埋める
pub(super) fn fill_direct(
    s: &System,
    field: FieldSel,
    w: usize,
    fr: &MtfFrame,
    x: &[f64],
    y: &[f64],
    out: &mut [f64],
) -> Result<()> {
    let miss: Vec<usize> = (0..x.len()).filter(|&i| out[i].is_nan()).collect();
    if !miss.is_empty() {
        let mx: Vec<f64> = miss.iter().map(|&i| x[i]).collect();
        let my: Vec<f64> = miss.iter().map(|&i| y[i]).collect();
        let o = frame_opd(s, field, w, fr, &mx, &my)?;
        for (k, &i) in miss.iter().enumerate() {
            if o[k].is_finite() {
                out[i] = o[k];
            }
        }
    }
    Ok(())
}

/// 周波数・向きごとの求積の点数（[`MtfMethod::Auto`]・[`MtfMethod::Interp`] で点数が自動のとき。上限は自動の n）。
/// 求積するのは位相差 D(p) = W(p + s/2) − W(p − s/2)（s はずらし (dx, dy)）の位相因子なので、要る点数は W ではなく
/// D の傾きで決まる。D の傾きの最大 g_D [波 / 半径] を、重なりの中の [`Tuning::shift_grid`]² 点で補間した D の隣り合う
/// 点の差で見積もり、n_D = [`Tuning::shift_fac`]·g_D + [`Tuning::points_pad`]（[`Tuning::points_min`]〜[`Tuning::points_max`]）にする。自動の n（[`mtf_points`]）は W の傾き g から D の
/// 傾きの上限 2g を見込むが、低い周波数（ずらしが小さい）では D ≈ s·∇W で傾きはずっと小さい（OPD の傾きが
/// 600 波 / 半径を超える系の低い周波数で、g_D は g の 1/15 ほど）。補間の格子がすべて有限（けられなし）のときだけ呼ぶ
pub(super) fn shift_points(ip: &PupilInterp, dx: f64, dy: f64) -> usize {
    shift_points_with(dx, dy, |pa, pb| {
        Ok(pa
            .iter()
            .zip(pb)
            .map(|(a, b)| match (ip.eval(a.0, a.1), ip.eval(b.0, b.1)) {
                (Some(va), Some(vb)) => va - vb,
                _ => f64::NAN,
            })
            .collect())
    })
    .expect("interpolation does not fail")
}

/// [`shift_points`] の D を opd_at（補間できない点は直接追跡）で求めるもの。瞳が切れている系（[`clipped_otf`]）で
/// 使う: けられた点の D は NaN で、隣り合う点の差から外れる
#[allow(clippy::too_many_arguments)]
pub(super) fn shift_points_at(
    s: &System,
    field: FieldSel,
    w: usize,
    fr: &MtfFrame,
    ip: Option<&PupilInterp>,
    dx: f64,
    dy: f64,
) -> Result<usize> {
    shift_points_with(dx, dy, |pa, pb| {
        let (xa, ya): (Vec<f64>, Vec<f64>) = pa.iter().copied().unzip();
        let (xb, yb): (Vec<f64>, Vec<f64>) = pb.iter().copied().unzip();
        let oa = opd_at(s, field, w, fr, ip, &xa, &ya)?;
        let ob = opd_at(s, field, w, fr, ip, &xb, &yb)?;
        Ok(oa.iter().zip(&ob).map(|(a, b)| a - b).collect())
    })
}

/// [`shift_points`] の本体。d(点の組 +s/2, −s/2) が D の値（求められない点は NaN）
fn shift_points_with(
    dx: f64,
    dy: f64,
    d_of: impl FnOnce(&[(f64, f64)], &[(f64, f64)]) -> Result<Vec<f64>>,
) -> Result<usize> {
    let m = T.shift_grid;
    let d = dx.hypot(dy);
    let a = 1.0 - 0.5 * d;
    if a <= 0.0 {
        return Ok(T.points_min);
    }
    let (ex, ey) = if d > 0.0 {
        (dx / d, dy / d)
    } else {
        (1.0, 0.0)
    };
    // 重なり（レンズ形）の中の m×m 点: ずらす向きの座標 t は区間の中心、直交する座標 u は各 t の弦を m 等分した
    // 区間の中心（[`lens_quad`] と同じ形の領域を覆う。周波数が高いと領域が細く、正方格子では点が足りない）
    let mut pt = vec![(0.0, 0.0); m * m];
    for i in 0..m {
        let t = a * (-1.0 + (2 * i + 1) as f64 / m as f64);
        let x = (1.0 - (t.abs() + 0.5 * d).powi(2)).max(0.0).sqrt();
        for j in 0..m {
            let u = x * (-1.0 + (2 * j + 1) as f64 / m as f64);
            pt[i * m + j] = (t * ex - u * ey, t * ey + u * ex);
        }
    }
    let pa: Vec<(f64, f64)> = pt
        .iter()
        .map(|p| (p.0 + 0.5 * dx, p.1 + 0.5 * dy))
        .collect();
    let pb: Vec<(f64, f64)> = pt
        .iter()
        .map(|p| (p.0 - 0.5 * dx, p.1 - 0.5 * dy))
        .collect();
    let dv = d_of(&pa, &pb)?;
    let mut g: f64 = 0.0;
    let mut slope = |k: usize, k2: usize| {
        let (v, v2) = (dv[k], dv[k2]);
        let dist = (pt[k2].0 - pt[k].0).hypot(pt[k2].1 - pt[k].1);
        if v.is_finite() && v2.is_finite() && dist > 0.0 {
            g = g.max((v2 - v).abs() / dist);
        }
    };
    for i in 0..m {
        for j in 0..m {
            let k = i * m + j;
            if j + 1 < m {
                slope(k, k + 1);
            }
            if i + 1 < m {
                slope(k, k + m);
            }
        }
    }
    Ok(((T.shift_fac * g).ceil() as usize)
        .saturating_add(T.points_pad)
        .clamp(T.points_min, T.points_max))
}
