//! 絞りを絞る: 系の開口を F 値で小さくした系（絞りのスライダー、CLI の `--at iris=5.6`）。
//!
//! 動かすのは開口だけで、レンズは開放のときのまま残す。
//!
//! - 自動の半直径は開放の光線で決まった値に固定する。文書の開口を書き換えて組み直すとレンズの径まで絞った光線に合わせて
//!   小さくなり、周辺光量のように縁でけられる量が開放と同じ比になってしまう
//! - 開口で値の変わるソルブ（縁の光線の角度など）は、開放で解けた値に固定する
//! - ガウスのアポダイゼーションは、瞳の縁で測る係数 G を面積の比で直す（当たる光の強さの分布は絞りで変わらない）
//! - ケラレ係数は開放の瞳で求めた値なので、絞った瞳で求め直す（[`refit`]）
//!
//! F 値の意味は開口の書き方による（[`f_number`]）。

use crate::pupil::Apodization;
use crate::system::{Aiming, ApertureKind, Field, TraceOpts};
use crate::{invalid, Result, System};

/// 絞った結果
#[derive(Debug, Clone, PartialEq)]
pub struct Stopped {
    /// 当てた F 値（開放より明るい値を頼まれたら、開放の F 値）
    pub f_number: f64,
    /// 開放の F 値
    pub open: f64,
    /// 開放で止めたか
    pub clamped: bool,
    /// 注意
    pub notes: Vec<String>,
}

impl Stopped {
    /// 開放の F 値が open の系に F 値 f を頼んだときに当たる値
    pub fn of(open: f64, f: f64) -> Stopped {
        let same = (open / f - 1.0).abs() <= OPEN_TOL || rounded(open, f);
        Stopped {
            f_number: if same || f < open { open } else { f },
            open,
            clamped: !same && f < open,
            notes: Vec::new(),
        }
    }
}

/// 開放との比がこれ未満の差なら開放とみなす
const OPEN_TOL: f64 = 1e-12;

/// f が、開放の F 値 open をその桁に丸めて書いた値か（F/5.25338 の 5.253 や 5.25）。桁の少ない値が別の F 値を指すことも
/// あるので、差は 0.5 % まで（F/1.814 の 1.8 は含まない）
fn rounded(open: f64, f: f64) -> bool {
    let digits = f.to_string().split_once('.').map_or(0, |x| x.1.len());
    (open / f - 1.0).abs() <= 5e-3 && format!("{open:.digits$}").parse() == Ok(f)
}

/// 系の F 値。入射瞳径・像側 F 値・絞り径で書いた系は |焦点距離| / 入射瞳径、近軸作動 F 値・物体側の NA・コーン角で書いた系は
/// 近軸の作動 F 値。無限遠の物体ではどちらも同じ。F 値の決まらない系（アフォーカルなど）は None
pub fn f_number(s: &System) -> Option<f64> {
    let p = s.paraxial();
    let f = match s.aperture.0 {
        ApertureKind::Epd | ApertureKind::FNum | ApertureKind::Float => p.isfn,
        ApertureKind::Pwfn | ApertureKind::Na | ApertureKind::Cone => p.wfno,
    };
    (f.is_finite() && f > 0.0).then_some(f)
}

/// 系 s を F 値 f まで絞る。開放より明るい f なら開放のまま（[`Stopped::clamped`]）。失敗なら s は元のまま
pub fn stop_down(s: &mut System, f: f64) -> Result<Stopped> {
    if !(f.is_finite() && f > 0.0) {
        invalid!("iris position {f}: the F-number must be more than 0");
    }
    let Some(open) = f_number(s) else {
        invalid!("the iris can't be set: this system has no F-number (afocal)");
    };
    // 瞳の半径の比（絞った後 / 開放）
    let k = open / f;
    let mut out = Stopped::of(open, f);
    if out.f_number == open {
        return Ok(out);
    }
    let n0 = s.n(0)[s.primary];
    let (kind, v) = s.aperture;
    let stop = s.stop();
    let mut t = s.clone();
    t.edit_raw(|p| {
        match kind {
            ApertureKind::Epd => p.aperture.1 = v * k,
            ApertureKind::FNum | ApertureKind::Pwfn => p.aperture.1 = f,
            // 作動 F 値は物体側の角の正接に反比例する
            ApertureKind::Na => p.aperture.1 = n0 * (k * (v / n0).asin().tan()).atan().sin(),
            ApertureKind::Cone => {
                p.aperture.1 = (k * v.to_radians().tan()).atan().to_degrees();
            }
            ApertureKind::Float => {
                let d = &mut p.surfaces[stop];
                d.semi *= k;
                if let crate::surface::Aperture::Floating { semi } = &mut d.ap {
                    *semi = d.semi;
                }
            }
        }
        if let Apodization::Gaussian(g) = &mut p.apodization {
            *g *= k * k;
        }
        for d in &mut p.surfaces {
            d.semi_auto = false;
        }
        Ok(())
    })?;
    if kind == ApertureKind::Float {
        // 復路の絞りなど、絞りの半径を写す面
        t.resolve_pickups()?;
        t.invalidate_frames();
    }
    hold_solves(&mut t, &mut out.notes);
    let fields = refit(s, &t, k, &mut out.notes);
    if fields != t.fields {
        t.edit_raw(|p| {
            p.fields = fields;
            Ok(())
        })?;
    }
    t.sync_active_config();
    *s = t;
    Ok(out)
}

/// 解き直すと形・間隔の変わるソルブがあれば、ソルブを外して開放で解けた値のまま残す
fn hold_solves(t: &mut System, notes: &mut Vec<String>) {
    if t.solves.is_empty() && t.macro_parms.is_empty() {
        return;
    }
    let mut r = t.clone();
    let moved = r.resolve_links().is_err()
        || r.surfaces.iter().zip(&t.surfaces).any(|(a, b)| {
            let near = |x: f64, y: f64| x == y || (x - y).abs() <= 1e-9 * (1.0 + y.abs());
            !(near(a.t, b.t) && near(a.c, b.c) && near(a.k, b.k))
        });
    if moved {
        let p = t.rx_mut();
        p.solves.clear();
        p.macro_parms.clear();
        notes.push(
            "solves that depend on the aperture are held at the values solved with the iris open"
                .into(),
        );
    }
}

/// 絞った系 t の視野（ケラレ係数を直したもの）。open は開放の系、k は入射瞳の半径の比。
///
/// 開放の係数は、視野ごとに光の通る瞳の範囲を軸に沿った楕円で表す。絞ると、その範囲と絞りの像の重なる所だけが残る。
/// 残る範囲の縦と横の端から係数を作り直す（OpticStudio の Set Vignetting と同じく、上下左右の 4 本の光線が端に来るように）。
/// 楕円が絞りの像をまるごと含めば、係数は 0 になる
fn refit(open: &System, t: &System, k: f64, notes: &mut Vec<String>) -> Vec<Field> {
    let mut out = t.fields.clone();
    for (i, q) in out.iter_mut().enumerate() {
        if [q.vdx, q.vdy, q.vcx, q.vcy].iter().all(|&v| v == 0.0) {
            // 円は回しても円
            continue;
        }
        let old = [q.vdx, q.vdy, q.vcx, q.vcy];
        match field_edges(open, t, i, k) {
            Some([x0, x1, y0, y1]) => {
                let zero = |v: f64| if v.abs() < 1e-9 { 0.0 } else { v };
                q.vdx = zero((x0 + x1) / 2.0);
                q.vdy = zero((y0 + y1) / 2.0);
                q.vcx = zero(1.0 - (x1 - x0) / 2.0);
                q.vcy = zero(1.0 - (y1 - y0) / 2.0);
                if [q.vdx, q.vdy, q.vcx, q.vcy].iter().all(|&v| v == 0.0) {
                    q.van = 0.0;
                }
            }
            None => {
                [q.vdx, q.vdy, q.vcx, q.vcy] = old;
                notes.push(format!(
                    "field {}: its vignetting factors could not be found again with the iris stopped down, so the ones for the open iris are used",
                    i + 1
                ));
            }
        }
    }
    out
}

/// 瞳の点の並びから、その光線の高さの並び
type Heights<'a> = Box<dyn Fn(&[[f64; 2]]) -> Vec<f64> + 'a>;

/// 視野 i の、絞った後に残る瞳の範囲の端 [x の下, x の上, y の下, y の上]（絞った瞳の座標、VAN の回転の前の軸）
fn field_edges(open: &System, t: &System, i: usize, k: f64) -> Option<[f64; 4]> {
    let f = &open.fields[i];
    let (cx, cy, ax, ay) = (f.vdx, f.vdy, 1.0 - f.vcx, 1.0 - f.vcy);
    if !(ax > 0.0 && ay > 0.0) {
        return None;
    }
    // 絞った瞳の座標 1 の、開放の瞳の座標での大きさ（エイミングする系は絞りの面で、しない系は入射瞳で測る）
    let unit = if open.aiming == Aiming::Off {
        [k; 2]
    } else {
        let (a, b) = (t.stop_radius(), open.stop_radius());
        [(a.0 / b.0).abs(), (a.1 / b.1).abs()]
    };
    let (sin, cos) = f.van.to_radians().sin_cos();
    // 開放の瞳の点（回転の前）が、絞りの面で絞った半径の何倍の所を通るか
    let height: Heights = if open.aiming == Aiming::Off {
        let (hx, hy) = open.hxhy(i);
        let spec = open.object_spec(hx, hy).ok()?;
        let stop = open.stop();
        let (rx, ry) = t.stop_radius();
        Box::new(move |p| {
            let px: Vec<f64> = p.iter().map(|q| q[0] * cos - q[1] * sin).collect();
            let py: Vec<f64> = p.iter().map(|q| q[0] * sin + q[1] * cos).collect();
            let o = TraceOpts::new().vig([0.0; 5]).upto(stop).hxy((hx, hy));
            let r = open.trace_spec(spec, &px, &py, open.primary, o);
            r.rays
                .iter()
                .map(|r| (r.xyz[0] / rx).hypot(r.xyz[1] / ry))
                .collect()
        })
    } else {
        // エイミングする系の瞳座標は、絞りの面の座標そのもの
        Box::new(move |p| {
            p.iter()
                .map(|q| (q[0] / unit[0]).hypot(q[1] / unit[1]))
                .collect()
        })
    };
    // 線の上で残る区間。axis 0 は x の向き、at はもう一方の座標
    let span = |axis: usize, at: f64| -> Option<[f64; 2]> {
        let (c, a, d, b) = if axis == 0 {
            (cx, ax, cy, ay)
        } else {
            (cy, ay, cx, ax)
        };
        let w = 1.0 - ((at - d) / b).powi(2);
        if !(w > 0.0) {
            return None;
        }
        let h = a * w.sqrt();
        inside(c - h, c + h, &|u| {
            let p: Vec<[f64; 2]> = u
                .iter()
                .map(|&u| if axis == 0 { [u, at] } else { [at, u] })
                .collect();
            height(&p)
        })
    };
    let mid = |r: [f64; 2]| (r[0] + r[1]) / 2.0;
    // 楕円の中心が絞りの像の外にあることもあるので、瞳の中心を通る線からも試す
    let mut y = span(1, cx).or_else(|| span(1, 0.0))?;
    let mut x = span(0, mid(y))?;
    for _ in 0..3 {
        y = span(1, mid(x))?;
        x = span(0, mid(y))?;
    }
    Some([
        x[0] / unit[0],
        x[1] / unit[0],
        y[0] / unit[1],
        y[1] / unit[1],
    ])
}

/// 区間 [a, b] のうち height ≤ 1 の所の両端（光線の届かない所は外とみる）。無ければ None
fn inside(a: f64, b: f64, height: &dyn Fn(&[f64]) -> Vec<f64>) -> Option<[f64; 2]> {
    const N: usize = 64;
    let grid = |a: f64, b: f64| -> Vec<f64> {
        (0..=N).map(|i| a + (b - a) * i as f64 / N as f64).collect()
    };
    let ok = |h: f64| h <= 1.0;
    let u = grid(a, b);
    let h = height(&u);
    let (lo, hi) = (
        h.iter().position(|&h| ok(h)),
        h.iter().rposition(|&h| ok(h)),
    );
    // 端 (外, 内) を細かくしていき、最後は直線で
    let refine = |mut out: f64, mut inn: f64| -> f64 {
        let (mut ho, mut hi) = (f64::NAN, f64::NAN);
        for _ in 0..3 {
            let u = grid(inn, out);
            let h = height(&u);
            let j = h.iter().position(|&h| !ok(h)).unwrap_or(N).max(1);
            (inn, out, hi, ho) = (u[j - 1], u[j], h[j - 1], h[j]);
        }
        let f = (1.0 - hi) / (ho - hi);
        if f.is_finite() {
            inn + (out - inn) * f.clamp(0.0, 1.0)
        } else {
            inn
        }
    };
    let (lo, hi) = (lo?, hi?);
    Some([
        if lo == 0 { a } else { refine(u[lo - 1], u[lo]) },
        if hi == N { b } else { refine(u[hi + 1], u[hi]) },
    ])
}
