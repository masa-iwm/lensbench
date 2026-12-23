//! [`Layout3d`] のバイト列。Web 版で計算の Web Worker から画面へ渡す形（JSON より小さく、座標を文字にしない）。
//! 同じ版の中の受け渡しだけに使う（ファイルに残さない）。
//!
//! リトルエンディアンで、数と番号は u32、座標は f64。字は長さ＋UTF-8、無い番号は [`NONE`]。

use super::{Layout3d, Mesh3d, KINDS};
use lensbench_export::scene::RayPath;

/// 無い番号（`RayPath::faint`）
const NONE: u32 = u32::MAX;

impl Layout3d {
    /// バイト列にする（[`Layout3d::from_bytes`] で同じ値に戻る）
    pub fn to_bytes(&self) -> Vec<u8> {
        let points: usize = self.meshes.iter().map(|m| m.pos.len()).sum::<usize>()
            + self.rays.iter().map(|r| r.points.len()).sum::<usize>();
        let tris: usize = self.meshes.iter().map(|m| m.tris.len()).sum();
        let heads = 64 * (self.meshes.len() + self.rays.len());
        let mut w = Vec::with_capacity(24 * points + 12 * tris + heads + 4096);
        text(&mut w, &self.rest.to_string());
        index(&mut w, self.meshes.len());
        for m in &self.meshes {
            text(&mut w, &m.name);
            text(&mut w, m.kind);
            m.surfaces.iter().for_each(|&j| index(&mut w, j));
            coords(&mut w, &m.pos);
            index(&mut w, m.tris.len());
            for i in m.tris.iter().flatten() {
                w.extend_from_slice(&i.to_le_bytes());
            }
        }
        index(&mut w, self.rays.len());
        for r in &self.rays {
            for i in [r.field, r.wave, r.vig, r.err, r.cfg] {
                index(&mut w, i);
            }
            let faint = r.faint.map_or(NONE, |k| k as u32);
            w.extend_from_slice(&faint.to_le_bytes());
            w.extend_from_slice(&r.px.to_le_bytes());
            w.extend_from_slice(&r.py.to_le_bytes());
            coords(&mut w, &r.points);
        }
        w
    }

    /// [`Layout3d::to_bytes`] のバイト列から。途中で切れている・余る・知らない種類の網は誤り
    pub fn from_bytes(b: &[u8]) -> Result<Layout3d, String> {
        let mut r = Reader(b);
        let rest = serde_json::from_str(r.text()?).map_err(|e| e.to_string())?;
        let n = r.index()?;
        let mut meshes = Vec::new();
        for _ in 0..n {
            let name = r.text()?.to_string();
            let kind = r.text()?;
            let kind = KINDS
                .into_iter()
                .find(|k| *k == kind)
                .ok_or_else(|| format!("unknown mesh kind {kind}"))?;
            meshes.push(Mesh3d {
                name,
                kind,
                surfaces: [r.index()?, r.index()?],
                pos: r.coords()?,
                tris: r.tris()?,
            });
        }
        let n = r.index()?;
        let mut rays = Vec::new();
        for _ in 0..n {
            rays.push(RayPath {
                field: r.index()?,
                wave: r.index()?,
                vig: r.index()?,
                err: r.index()?,
                cfg: r.index()?,
                faint: Some(r.u32()?).filter(|&k| k != NONE).map(|k| k as usize),
                px: r.f64()?,
                py: r.f64()?,
                points: r.coords()?,
            });
        }
        if !r.0.is_empty() {
            return Err("the 3D layout data has extra bytes".into());
        }
        Ok(Layout3d { meshes, rays, rest })
    }
}

fn index(w: &mut Vec<u8>, i: usize) {
    w.extend_from_slice(&(i as u32).to_le_bytes());
}

fn text(w: &mut Vec<u8>, s: &str) {
    index(w, s.len());
    w.extend_from_slice(s.as_bytes());
}

fn coords(w: &mut Vec<u8>, p: &[[f64; 3]]) {
    index(w, p.len());
    for x in p.iter().flatten() {
        w.extend_from_slice(&x.to_le_bytes());
    }
}

/// 残りのバイト列
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let (a, b) = (self.0.split_at_checked(n)).ok_or("the 3D layout data is cut short")?;
        self.0 = b;
        Ok(a)
    }

    /// 長さの決まった並び `n` 個分（`size` バイトずつ）
    fn list(&mut self, n: usize, size: usize) -> Result<&'a [u8], String> {
        self.take(n.saturating_mul(size))
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let mut a = [0; N];
        a.copy_from_slice(self.take(N)?);
        Ok(a)
    }

    fn u32(&mut self) -> Result<u32, String> {
        self.array().map(u32::from_le_bytes)
    }

    fn index(&mut self) -> Result<usize, String> {
        Ok(self.u32()? as usize)
    }

    fn f64(&mut self) -> Result<f64, String> {
        self.array().map(f64::from_le_bytes)
    }

    fn text(&mut self) -> Result<&'a str, String> {
        let n = self.index()?;
        std::str::from_utf8(self.take(n)?).map_err(|e| e.to_string())
    }

    fn coords(&mut self) -> Result<Vec<[f64; 3]>, String> {
        let n = self.index()?;
        let (all, _) = self.list(n, 24)?.as_chunks::<8>();
        let (rows, _) = all.as_chunks::<3>();
        Ok(rows.iter().map(|p| p.map(f64::from_le_bytes)).collect())
    }

    fn tris(&mut self) -> Result<Vec<[u32; 3]>, String> {
        let n = self.index()?;
        let (all, _) = self.list(n, 12)?.as_chunks::<4>();
        let (rows, _) = all.as_chunks::<3>();
        Ok(rows.iter().map(|t| t.map(u32::from_le_bytes)).collect())
    }
}
