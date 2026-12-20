//! 色: premultiplied の sRGB の 8 bit（egui の `Color32`・GPU の premultiplied の RGBA と同じ並び）

/// premultiplied の sRGB の色 `[r, g, b, a]`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
        Rgba([r, g, b, 255])
    }

    /// 不透明の色（`0xRRGGBB`）
    pub const fn hex(c: u32) -> Rgba {
        Rgba::rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
    }

    /// premultiply していない値から（egui の `Color32::from_rgba_unmultiplied` と同じ丸め）
    pub const fn unmultiplied(r: u8, g: u8, b: u8, a: u8) -> Rgba {
        match a {
            0 => Rgba([0; 4]),
            255 => Rgba::rgb(r, g, b),
            a => Rgba([mul_frac(r, a), mul_frac(g, a), mul_frac(b, a), a]),
        }
    }

    pub const fn r(self) -> u8 {
        self.0[0]
    }
    pub const fn g(self) -> u8 {
        self.0[1]
    }
    pub const fn b(self) -> u8 {
        self.0[2]
    }

    /// 全部の成分（不透明度も）に掛ける。薄くする（egui の `Color32::gamma_multiply` と同じ丸め）
    pub fn fade(self, f: f32) -> Rgba {
        Rgba(self.0.map(|x| (x as f32 * f + 0.5) as u8))
    }
}

/// `v · a / 255` の丸め（固定小数点）
const fn mul_frac(v: u8, a: u8) -> u8 {
    let p = (v as u16) * (a as u16) + 128;
    ((p + (p >> 8)) >> 8) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unmultiplied_rounds_like_a_fixed_point_product() {
        assert_eq!(
            Rgba::unmultiplied(255, 128, 0, 128),
            Rgba([128, 64, 0, 128])
        );
        assert_eq!(Rgba::unmultiplied(9, 9, 9, 0), Rgba([0; 4]));
        assert_eq!(Rgba::unmultiplied(9, 8, 7, 255), Rgba::rgb(9, 8, 7));
        assert_eq!(Rgba::hex(0x4DB6FF), Rgba::rgb(0x4D, 0xB6, 0xFF));
        assert_eq!(Rgba::rgb(200, 100, 0).fade(0.5), Rgba([100, 50, 0, 128]));
    }
}
