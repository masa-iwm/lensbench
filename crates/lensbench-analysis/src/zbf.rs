//! OpticStudio の POP のビームファイル（ZBF、バイナリ）の読み書き。
//!
//! 書式（OpticStudio のマニュアルの「ZBF binary file format」）: 4 バイトの整数 9 個（version = 1、nx、ny、ispol（1 なら
//! Ey も続く）、units（0 mm・1 cm・2 in・3 m）、未使用 4）、8 バイトの実数 20 個（dx、dy、x の pilot の z・Rayleigh 長・くびれ、
//! y の同じ 3 つ、媒質の中の波長、屈折率、受け側の効率、系の効率、未使用 8）、Ex（点ごとに実部・虚部、行優先、行は +y の向き）、
//! 偏光ありなら Ey。Σ(|Ex|² + |Ey|²) が全パワー [W]。標本 i の x は (i − nx/2)·dx（整数の割り算、格子の中心の主光線から）。
//! 場は参照の面（pilot のくびれからの距離 |z| が Rayleigh 長 z_R より遠ければ半径 z の球面、近ければ平面）を除いたもので、
//! z は pilot のくびれから面までの距離を面の局所 z の向きに測ったもの。位相は局所 z の向きを基準にした約束で、
//! 伝搬の向きが局所 z と同じなら lensbench の約束 exp(−ikL) と同じ、逆（奇数回の反射の後）なら複素共役になる。
//! よって lensbench の曲率（[`Pilot::curv`]）は κ = dir/z（dir は局所 z に対する伝搬の向き）、場は dir < 0 なら共役をとる。
//! OpticStudio で保存したビームと pop-beam の場の重なりは鏡の後も 0.9999 以上（tests/pop_beam_refs2）。

use crate::pop::{Beam, Pilot};
use crate::pop_sys::bicubic_c;
use lensbench_core::coating::C64;
use lensbench_core::error::{Error, Result};
use lensbench_core::invalid;
use std::f64::consts::PI;
use std::path::Path;

/// 読んだビームファイル
#[derive(Debug, Clone)]
pub struct Zbf {
    /// 場（Ex。pilot は球面だけ、傾きなし。x0・y0 は主光線を 0 とした格子の中心）
    pub beam: Beam,
    /// 偏光ありのファイルの Ey（なければ None。[`Beam::u`] と同じ並び・正規化）
    pub ey: Option<Vec<C64>>,
    /// ファイルに書かれた受け側・系の効率（ファイバ結合を計算していなければ 0）
    pub receiver: f64,
    pub system: f64,
}

// 長さは呼ぶ前に確かめる
fn i32_at(b: &[u8], k: usize) -> i32 {
    let mut a = [0u8; 4];
    a.copy_from_slice(&b[4 * k..4 * k + 4]);
    i32::from_le_bytes(a)
}
fn f64_at(b: &[u8], off: usize) -> f64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[off..off + 8]);
    f64::from_le_bytes(a)
}

/// 参照の面の曲率（pilot の z・z_R から。|z| > z_R なら 1/z、近ければ平面）。z は ZBF なら局所 z の向き、書くときは伝搬の向き
fn ref_curv(z: f64, zr: f64) -> f64 {
    if z.abs() > zr && z != 0.0 {
        1.0 / z
    } else {
        0.0
    }
}

/// ZBF を読む。dir は保存した面での伝搬の向き（面の局所 z に対して +1、奇数回の反射の後は −1）。pilot の z の符号に効く
pub fn read_zbf(path: &Path, dir: f64) -> Result<Zbf> {
    let b = lensbench_core::vfs::read(path)
        .map_err(|e| Error::Io(format!("{}: {e}", path.display())))?;
    parse_zbf(&b, dir)
}

/// ZBF のバイト列を読む（dir は [`read_zbf`]）
pub fn parse_zbf(b: &[u8], dir: f64) -> Result<Zbf> {
    if b.len() < 196 {
        invalid!("not a ZBF beam file (too short)");
    }
    if b[0] == b'A' {
        return Err(Error::NotImplemented(
            "text ZBF files (save the beam as binary)".into(),
        ));
    }
    let (ver, nx, ny, ispol, units) = (
        i32_at(b, 0),
        i32_at(b, 1),
        i32_at(b, 2),
        i32_at(b, 3),
        i32_at(b, 4),
    );
    if ver != 1 || nx < 2 || ny < 2 || !(0..=1).contains(&ispol) {
        invalid!("not a ZBF beam file (version {ver}, {nx} × {ny})");
    }
    let (nx, ny) = (nx as usize, ny as usize);
    // 32 bit（Web 版）でも積があふれないように確かめる
    let Some((np, need)) = nx.checked_mul(ny).and_then(|np| {
        let bytes = np.checked_mul(16 * (1 + ispol as usize))?;
        Some((np, bytes.checked_add(196)?))
    }) else {
        invalid!("not a ZBF beam file (version {ver}, {nx} × {ny})");
    };
    if b.len() < need {
        invalid!("ZBF beam file is truncated ({} of {need} bytes)", b.len());
    }
    let mm = match units {
        0 => 1.0,
        1 => 10.0,
        2 => 25.4,
        3 => 1000.0,
        u => invalid!("ZBF units {u}"),
    };
    let d = |k: usize| f64_at(b, 36 + 8 * k);
    let (dx, dy) = (d(0) * mm, d(1) * mm);
    let (zx, rx, wx) = (d(2) * mm, d(3) * mm, d(4) * mm);
    let (zy, ry, wy) = (d(5) * mm, d(6) * mm, d(7) * mm);
    let (lam, index) = (d(8) * mm, d(9));
    if ![dx, dy, lam, index]
        .iter()
        .all(|v| *v > 0.0 && v.is_finite())
    {
        invalid!("ZBF beam file has a bad grid or wavelength");
    }
    let field = |off: usize| -> Vec<C64> {
        (0..np)
            .map(|q| C64::new(f64_at(b, off + 16 * q), f64_at(b, off + 16 * q + 8)))
            .collect()
    };
    let ex = field(196);
    let ey = (ispol == 1).then(|| field(196 + 16 * np));
    // 格子の中心（標本 i の x は (i − nx/2)·dx）
    let c = |n: usize, h: f64| ((n as f64 - 1.0) / 2.0 - (n / 2) as f64) * h;
    let (kx, ky) = (dir * ref_curv(zx, rx), dir * ref_curv(zy, ry));
    let kap = 0.5 * (kx + ky);
    let k = 2.0 * PI / lam;
    let norm = 1.0 / (dx * dy).sqrt();
    let (x0, y0) = (c(nx, dx), c(ny, dy));
    let fix = |v: Vec<C64>| -> Vec<C64> {
        // x・y で曲率が違えば、平均との差を場に戻す（全体 e^{−ik(κx x² + κy y²)/2} = u e^{−ik κ r²/2}）
        (0..np)
            .map(|q| {
                let (i, j) = (q % nx, q / nx);
                let x = (i as f64 - (nx / 2) as f64) * dx;
                let y = (j as f64 - (ny / 2) as f64) * dy;
                let ph = -0.5 * k * ((kx - kap) * x * x + (ky - kap) * y * y);
                let v = if dir < 0.0 { v[q].conj() } else { v[q] };
                v * norm * C64::from_polar(1.0, ph)
            })
            .collect()
    };
    let wz = |w0: f64, z: f64, zr: f64| {
        if zr > 0.0 {
            w0 * (1.0 + (z / zr).powi(2)).sqrt()
        } else {
            w0
        }
    };
    let mut beam = Beam {
        nx,
        ny,
        dx,
        dy,
        x0,
        y0,
        wl: lam * index,
        index,
        // pilot の球面はファイルでは主光線（0）が中心: κ(x − x0)²/2 + κ x0 (x − x0) = κ x²/2 − 定数
        pilot: Pilot {
            ax: kap * x0,
            ay: kap * y0,
            curv: kap,
        },
        w: 0.0,
        dir: 1.0,
        u: fix(ex),
    };
    let w = 0.5 * (wz(wx, zx, rx) + wz(wy, zy, ry));
    beam.w = if w > 0.0 { w } else { beam.rms_width() };
    Ok(Zbf {
        ey: ey.map(fix),
        beam,
        receiver: d(10),
        system: d(11),
    })
}

/// ZBF に書く（mm、偏光なし。dir は [`read_zbf`]）。格子は主光線（座標の 0）を中心に標本 nx/2 を置く OpticStudio の並びに 3 次で補間し直し、
/// pilot の傾きと格子の中心のずれは場に入れる。pilot の z・z_R・くびれは曲率 κ と pilot の半径 w の Gauss ビームから求め、
/// 場は OpticStudio の参照の面（[`ref_curv`]）を基準にし直す。
/// receiver・system は書き込む効率（なければ 0）
pub fn write_zbf(b: &Beam, path: &Path, dir: f64, receiver: f64, system: f64) -> Result<()> {
    lensbench_core::vfs::write(path, zbf_bytes(b, dir, receiver, system))
        .map_err(|e| Error::Io(format!("{}: {e}", path.display())))
}

/// ZBF のバイト列
pub fn zbf_bytes(b: &Beam, dir: f64, receiver: f64, system: f64) -> Vec<u8> {
    let (nx, ny) = (b.nx, b.ny);
    let k = b.k();
    let lam = b.wl / b.index;
    let p = b.pilot;
    let kap = p.curv;
    // pilot: 1/q = κ − i λ′/(π w²)、q = z′ + i z_R（z′ はくびれからの位置、正は発散）→ ZBF の z = dir·z′
    let w = if b.w > 0.0 { b.w } else { b.rms_width() };
    let q = C64::new(1.0, 0.0) / C64::new(kap, -lam / (PI * w * w));
    let (zp, zr) = (q.re, q.im.abs());
    let kref = ref_curv(zp, zr);
    // 全体の位相 k(a·X + κ|X|²/2)（X = x − x0）を 0 のまわりの κ|x|²/2 と残りの 1 次（と定数）に分ける
    let (tx, ty) = (p.ax - kap * b.x0, p.ay - kap * b.y0);
    let mut u = Vec::with_capacity(nx * ny);
    let norm = (b.dx * b.dy).sqrt();
    for j in 0..ny {
        let y = (j as f64 - (ny / 2) as f64) * b.dy;
        let fj = (y - b.y0) / b.dy + (ny as f64 - 1.0) / 2.0;
        for i in 0..nx {
            let x = (i as f64 - (nx / 2) as f64) * b.dx;
            let fi = (x - b.x0) / b.dx + (nx as f64 - 1.0) / 2.0;
            let inside = fi >= 0.0 && fj >= 0.0 && fi <= (nx - 1) as f64 && fj <= (ny - 1) as f64;
            let v = if inside {
                bicubic_c(&b.u, nx, ny, fi, fj)
            } else {
                C64::default()
            };
            // E = u e^{−ik(κ|x|²/2 + t·x)} = u′ e^{−ik κref |x|²/2}
            let ph = -k * (tx * x + ty * y + 0.5 * (kap - kref) * (x * x + y * y));
            let v = v * norm * C64::from_polar(1.0, ph);
            u.push(if dir < 0.0 { v.conj() } else { v });
        }
    }
    let z = dir * zp;
    let w0 = (lam * zr / PI).sqrt();
    let mut o = Vec::with_capacity(196 + 16 * nx * ny);
    for v in [1i32, nx as i32, ny as i32, 0, 0, 0, 0, 0, 0] {
        o.extend_from_slice(&v.to_le_bytes());
    }
    let mut d = [0.0f64; 20];
    d[..12].copy_from_slice(&[
        b.dx, b.dy, z, zr, w0, z, zr, w0, lam, b.index, receiver, system,
    ]);
    for v in d {
        o.extend_from_slice(&v.to_le_bytes());
    }
    for c in u {
        o.extend_from_slice(&c.re.to_le_bytes());
        o.extend_from_slice(&c.im.to_le_bytes());
    }
    o
}
