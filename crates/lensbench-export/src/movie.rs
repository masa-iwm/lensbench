//! 動きに沿った断面図の動画: GIF（行って戻る繰り返し）か、連番の PNG。コマの範囲と大きさは全部のコマで同じで、左下に位置を書く

use std::path::{Path, PathBuf};

use crate::d2::{self, Background, Options2D, Raster};
use crate::scene::Scene;

/// 動画の形式（ファイルの拡張子で決まる）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovieFormat {
    Gif,
    /// 連番の PNG（`name.png` なら `name_001.png` から）
    Png,
}

impl MovieFormat {
    pub fn from_path(p: &Path) -> Option<MovieFormat> {
        match p.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "gif" => Some(MovieFormat::Gif),
            "png" => Some(MovieFormat::Png),
            _ => None,
        }
    }
}

/// 場面と字のコマを動画に書く。fps は 1 秒のコマ数（GIF だけ。0.01 秒の刻み）。書いたファイルを返す
pub fn write(
    path: &Path,
    frames: &[(Scene, String)],
    o: &Options2D,
    fps: f64,
) -> lensbench_core::Result<Vec<PathBuf>> {
    let Some(format) = MovieFormat::from_path(path) else {
        return Err(lensbench_core::Error::from(format!(
            "{}: the extension of a movie must be gif or png",
            path.display()
        )));
    };
    let put = |p: &Path, r: std::io::Result<Vec<u8>>| {
        r.and_then(|w| lensbench_core::vfs::write(p, w))
            .map_err(lensbench_core::Error::io_at(p.display()))
    };
    if format == MovieFormat::Gif {
        // GIF は半透明を持てないので、地はいつも白
        let o = Options2D {
            background: Background::White,
            ..o.clone()
        };
        let w = gif(|| d2::frames(frames, &o), fps)?;
        put(path, Ok(w))?;
        return Ok(vec![path.to_path_buf()]);
    }
    lensbench_core::vfs::numbered(path, frames.len())
        .zip(d2::frames(frames, o))
        .map(|(p, r)| {
            lensbench_core::par::check_cancel()?;
            let mut w = Vec::new();
            put(&p, d2::write_raster(&mut w, &r, o.background).map(|()| w))?;
            Ok(p)
        })
        .collect()
}

type Color = [u8; 3];

/// 1 色の段の数（縁のぼかしの細かい違いで色の表を使い切らないように丸める。白と黒は残る）
const LEVELS: u32 = 32;

/// 画素 p の、丸めた色の番号
fn code(p: [u8; 3]) -> u16 {
    p.iter().fold(0, |n, v| {
        n * LEVELS as u16 + ((u32::from(*v) * (LEVELS - 1) + 127) / 255) as u16
    })
}

/// 番号の色（[`code`] の逆）
fn color(code: u16) -> Color {
    let n = u32::from(code);
    [n / LEVELS / LEVELS, n / LEVELS % LEVELS, n % LEVELS].map(|v| (v * 255 / (LEVELS - 1)) as u8)
}

/// 色の表にそのまま入れる、多い順の色の数（地・玉の塗り・線の色）
const EXACT: usize = 16;

/// 画素の数 count（丸めた色の番号ごと）からの、全部のコマに共通の色の表（256 色まで）と、色の番号ごとの、一番近い色の表での
/// 番号。多い色はそのまま入れ、残りは、色の幅の一番広い組を 2 つに分けていって 1 組を 1 色にする（多い順だけで選ぶと、
/// 線の縁の色が足りず、重なった線の色が変わる）
fn palette(count: &[usize]) -> (Vec<Color>, Vec<u8>) {
    let mut used: Vec<usize> = (0..count.len()).filter(|c| count[*c] > 0).collect();
    used.sort_by_key(|c| std::cmp::Reverse(count[*c]));
    let (top, rest) = used.split_at(used.len().min(EXACT));
    let mut table: Vec<Color> = top.iter().map(|c| color(*c as u16)).collect();
    // 組の一番広い軸と、その幅の両端
    let widest = |b: &[usize]| {
        (0..3)
            .map(|k| {
                let v = b.iter().map(|c| color(*c as u16)[k]);
                (k, v.clone().min().unwrap_or(0), v.max().unwrap_or(0))
            })
            .max_by_key(|(_, lo, hi)| hi - lo)
            .unwrap_or_default()
    };
    let mut groups: Vec<Vec<usize>> = vec![rest.to_vec()];
    while table.len() + groups.len() < 256 {
        let wide = (0..groups.len())
            .map(|i| (i, widest(&groups[i])))
            .max_by_key(|(_, (_, lo, hi))| hi - lo);
        let Some((i, (k, lo, hi))) = wide.filter(|(_, (_, lo, hi))| hi > lo) else {
            break;
        };
        let mid = (u16::from(lo) + u16::from(hi)) / 2;
        let (a, b) = (groups[i].iter()).partition(|c| u16::from(color(**c as u16)[k]) <= mid);
        groups[i] = a;
        groups.push(b);
    }
    for g in groups.iter().filter(|g| !g.is_empty()) {
        let n: usize = g.iter().map(|c| count[*c]).sum();
        let sum = |k: usize| -> usize {
            (g.iter())
                .map(|c| count[*c] * usize::from(color(*c as u16)[k]))
                .sum()
        };
        table.push([0, 1, 2].map(|k| ((sum(k) + n / 2) / n) as u8));
    }
    let mut index = vec![0; count.len()];
    for c in used {
        let me = color(c as u16);
        let far = |t: &Color| -> i32 {
            (t.iter().zip(me))
                .map(|(a, b)| (i32::from(*a) - i32::from(b)).pow(2))
                .sum()
        };
        let near = table.iter().enumerate().min_by_key(|t| far(t.1));
        index[c] = near.map_or(0, |t| t.0 as u8);
    }
    (table, index)
}

/// 画素の、丸めた色の番号
fn codes(r: &Raster) -> Vec<u16> {
    (r.rgb8().as_chunks::<3>().0.iter())
        .map(|p| code(*p))
        .collect()
}

/// GIF（端から端へ行って戻る順で、両端は 1 回ずつ。ずっと繰り返す）。2 コマ目からは、前のコマと違う所だけを書く。
/// コマの数が多くてもメモリを使わないように、コマは持たずに 2 回描く（色を数える・書く）
fn gif<I: Iterator<Item = Raster>>(
    frames: impl Fn() -> I,
    fps: f64,
) -> lensbench_core::Result<Vec<u8>> {
    let (mut w, mut h) = (0, 0);
    let mut count = vec![0usize; (LEVELS * LEVELS * LEVELS) as usize];
    for r in frames() {
        lensbench_core::par::check_cancel()?;
        (w, h) = (r.w, r.h);
        for c in codes(&r) {
            count[usize::from(c)] += 1;
        }
    }
    if w.max(h) > usize::from(u16::MAX) {
        return Err(format!("{w} x {h} px is too large for a GIF").into());
    }
    let (table, index) = palette(&count);
    let size = |x: usize| (x as u16).to_le_bytes();
    let mut out = b"GIF89a".to_vec();
    out.extend(size(w));
    out.extend(size(h));
    // 256 色の共通の表
    out.extend([0xf7, 0, 0]);
    for i in 0..256 {
        out.extend(table.get(i).unwrap_or(&[0; 3]));
    }
    out.extend(b"\x21\xff\x0bNETSCAPE2.0\x03\x01\x00\x00\x00");
    let delay = (100.0 / fps).round().clamp(2.0, 6000.0) as u16;
    let part = |f: &[u8], at: [usize; 4]| image(f, w, at, delay);
    // 戻りのコマ（後で逆の順に足す）
    let mut back: Vec<Vec<u8>> = Vec::new();
    let mut before: Option<Vec<u8>> = None;
    for (k, r) in frames().enumerate() {
        lensbench_core::par::check_cancel()?;
        let f: Vec<u8> = codes(&r).iter().map(|c| index[usize::from(*c)]).collect();
        match &before {
            None => out.extend(part(&f, [0, 0, w, h])?),
            Some(b) => {
                let at = changed(b, &f, w);
                out.extend(part(&f, at)?);
                if k > 1 {
                    back.push(part(b, at)?);
                }
            }
        }
        before = Some(f);
    }
    out.extend(back.into_iter().rev().flatten());
    out.push(0x3b);
    Ok(out)
}

/// 幅 w のコマ f の、箱 [左, 上, 幅, 高さ] の中を、前のコマに重ねる 1 コマに
fn image(f: &[u8], w: usize, at: [usize; 4], delay: u16) -> lensbench_core::Result<Vec<u8>> {
    let [x, y, dx, dy] = at;
    let mut out = vec![0x21, 0xf9, 4, 4];
    out.extend(delay.to_le_bytes());
    out.extend([0, 0, 0x2c]);
    out.extend(at.iter().flat_map(|v| (*v as u16).to_le_bytes()));
    out.extend([0, 8]);
    let part: Vec<u8> = (y..y + dy)
        .flat_map(|j| &f[j * w + x..j * w + x + dx])
        .copied()
        .collect();
    let packed = weezl::encode::Encoder::new(weezl::BitOrder::Lsb, 8)
        .encode(&part)
        .map_err(|e| lensbench_core::Error::from(e.to_string()))?;
    for block in packed.chunks(255) {
        out.push(block.len() as u8);
        out.extend(block);
    }
    out.push(0);
    Ok(out)
}

/// 幅 w の画像 a と b の違う所の箱 [左, 上, 幅, 高さ]（同じなら 1 画素）
fn changed(a: &[u8], b: &[u8], w: usize) -> [usize; 4] {
    let (mut lo, mut hi) = ([usize::MAX; 2], [0; 2]);
    for (i, _) in a.iter().zip(b).enumerate().filter(|(_, (p, q))| p != q) {
        let at = [i % w, i / w];
        for k in 0..2 {
            lo[k] = lo[k].min(at[k]);
            hi[k] = hi[k].max(at[k]);
        }
    }
    match lo[0] == usize::MAX {
        true => [0, 0, 1, 1],
        false => [lo[0], lo[1], hi[0] - lo[0] + 1, hi[1] - lo[1] + 1],
    }
}
