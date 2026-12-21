//! 無圧縮の zip を足すそばから書く（npz・xlsx の入れ物）。読み手は持たない

use std::io::Write;

/// CRC-32（zip の検査の値）
pub fn crc32(b: &[u8]) -> u32 {
    !crc32_update(!0, b)
}

/// CRC-32 を続けて計算する（始めは `!0`、終わりに `!` を取る）
fn crc32_update(mut c: u32, b: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            *e = c;
        }
        t
    });
    for &x in b {
        c = t[((c ^ x as u32) & 0xff) as usize] ^ (c >> 8);
    }
    c
}

/// zip の 32 ビット・16 ビットの欄の上限（これ以上は zip64 の欄に書き、こちらは 0xFFFFFFFF・0xFFFF）
#[derive(Clone, Copy)]
pub struct ZipLimits {
    pub u32: u64,
    pub u16: usize,
}

pub const ZIP_LIMITS: ZipLimits = ZipLimits {
    u32: u32::MAX as u64,
    u16: u16::MAX as usize,
};

/// 無圧縮の zip を足すそばから書く（中身を全部は持たない）。4 GB・65,535 個を超える分は zip64 で書く
/// （numpy の np.load も読む）
pub struct Zip {
    lim: ZipLimits,
    /// 次の局所の頭の位置
    off: u64,
    central: Vec<u8>,
    n: usize,
}

impl Zip {
    pub fn new(lim: ZipLimits) -> Zip {
        Zip {
            lim,
            off: 0,
            central: Vec::new(),
            n: 0,
        }
    }

    /// 1 つ書く。中身は `parts` をつないだもの
    pub fn add<W: Write>(&mut self, w: &mut W, name: &str, parts: &[&[u8]]) -> std::io::Result<()> {
        let lim = self.lim;
        let off = self.off;
        let crc = !parts.iter().fold(!0u32, |c, p| crc32_update(c, p));
        let nb = name.as_bytes();
        let size: u64 = parts.iter().map(|p| p.len() as u64).sum();
        let big = size >= lim.u32;
        let far = off >= lim.u32;
        // 版: zip64 の欄を持つなら 4.5
        let ver: u16 = if big || far { 45 } else { 20 };
        let size32 = if big { u32::MAX } else { size as u32 };
        // 局所の頭: 大きければ大きさは zip64 の追加の欄（元の大きさ・圧縮後の大きさ）
        let mut lx = Vec::new();
        if big {
            lx.extend_from_slice(&1u16.to_le_bytes());
            lx.extend_from_slice(&16u16.to_le_bytes());
            lx.extend_from_slice(&size.to_le_bytes());
            lx.extend_from_slice(&size.to_le_bytes());
        }
        let mut h = Vec::with_capacity(30 + nb.len() + lx.len());
        h.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        h.extend_from_slice(&ver.to_le_bytes());
        h.extend_from_slice(&0u16.to_le_bytes()); // フラグ
        h.extend_from_slice(&0u16.to_le_bytes()); // 無圧縮
        h.extend_from_slice(&0u16.to_le_bytes()); // 時刻
        h.extend_from_slice(&0x0021u16.to_le_bytes()); // 日付 1980-01-01
        h.extend_from_slice(&crc.to_le_bytes());
        h.extend_from_slice(&size32.to_le_bytes());
        h.extend_from_slice(&size32.to_le_bytes());
        h.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        h.extend_from_slice(&(lx.len() as u16).to_le_bytes());
        h.extend_from_slice(nb);
        h.extend_from_slice(&lx);
        w.write_all(&h)?;
        for p in parts {
            w.write_all(p)?;
        }
        // 中央の頭: zip64 の追加の欄は、溢れた欄だけを元の大きさ・圧縮後の大きさ・頭の位置の順に
        let mut cx = Vec::new();
        if big {
            cx.extend_from_slice(&size.to_le_bytes());
            cx.extend_from_slice(&size.to_le_bytes());
        }
        if far {
            cx.extend_from_slice(&off.to_le_bytes());
        }
        if !cx.is_empty() {
            let body = std::mem::take(&mut cx);
            cx.extend_from_slice(&1u16.to_le_bytes());
            cx.extend_from_slice(&(body.len() as u16).to_le_bytes());
            cx.extend_from_slice(&body);
        }
        let c = &mut self.central;
        c.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        c.extend_from_slice(&ver.to_le_bytes());
        c.extend_from_slice(&ver.to_le_bytes());
        c.extend_from_slice(&0u16.to_le_bytes());
        c.extend_from_slice(&0u16.to_le_bytes());
        c.extend_from_slice(&0u16.to_le_bytes());
        c.extend_from_slice(&0x0021u16.to_le_bytes());
        c.extend_from_slice(&crc.to_le_bytes());
        c.extend_from_slice(&size32.to_le_bytes());
        c.extend_from_slice(&size32.to_le_bytes());
        c.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        c.extend_from_slice(&(cx.len() as u16).to_le_bytes());
        c.extend_from_slice(&[0u8; 6]); // 注釈・ディスク番号・内部属性
        c.extend_from_slice(&0u32.to_le_bytes()); // 外部属性
        c.extend_from_slice(&(if far { u32::MAX } else { off as u32 }).to_le_bytes());
        c.extend_from_slice(nb);
        c.extend_from_slice(&cx);
        self.off += h.len() as u64 + size;
        self.n += 1;
        Ok(())
    }

    /// 中央の目録と終わりの記録を書く
    pub fn finish<W: Write>(self, w: &mut W) -> std::io::Result<()> {
        let Zip {
            lim,
            off,
            central,
            n,
        } = self;
        w.write_all(&central)?;
        let clen = central.len() as u64;
        // 終わりの記録: 数・中央の大きさ・位置のどれかが溢れれば、zip64 の終わりの記録とその在り処を先に書く
        let z64 = n >= lim.u16 || clen >= lim.u32 || off >= lim.u32;
        if z64 {
            let mut e = Vec::with_capacity(56 + 20);
            e.extend_from_slice(&0x0606_4b50u32.to_le_bytes());
            e.extend_from_slice(&44u64.to_le_bytes()); // この後の大きさ
            e.extend_from_slice(&45u16.to_le_bytes());
            e.extend_from_slice(&45u16.to_le_bytes());
            e.extend_from_slice(&[0u8; 8]); // ディスク番号
            e.extend_from_slice(&(n as u64).to_le_bytes());
            e.extend_from_slice(&(n as u64).to_le_bytes());
            e.extend_from_slice(&clen.to_le_bytes());
            e.extend_from_slice(&off.to_le_bytes());
            e.extend_from_slice(&0x0706_4b50u32.to_le_bytes());
            e.extend_from_slice(&0u32.to_le_bytes());
            e.extend_from_slice(&(off + clen).to_le_bytes());
            e.extend_from_slice(&1u32.to_le_bytes()); // ディスクの数
            w.write_all(&e)?;
        }
        let n16 = if n >= lim.u16 { u16::MAX } else { n as u16 };
        let c32 = |x: u64| if x >= lim.u32 { u32::MAX } else { x as u32 };
        let mut e = Vec::with_capacity(22);
        e.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        e.extend_from_slice(&[0u8; 4]);
        e.extend_from_slice(&n16.to_le_bytes());
        e.extend_from_slice(&n16.to_le_bytes());
        e.extend_from_slice(&c32(clen).to_le_bytes());
        e.extend_from_slice(&c32(off).to_le_bytes());
        e.extend_from_slice(&0u16.to_le_bytes());
        w.write_all(&e)
    }
}
