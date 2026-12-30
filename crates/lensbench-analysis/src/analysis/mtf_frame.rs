//! MTF の子午・球欠の向き

use super::pupil_jacobian;
use lensbench_core::error::Result;
use lensbench_core::system::{FieldSel, FieldType, System};

/// MTF の子午・球欠の向き
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[derive(schemars::JsonSchema)]
pub enum MtfAxes {
    /// 既定。子午は視野の向き（視野の座標 (x, y)、角度なら (tan θx, tan θy) の向き。回転対称な系の像面の上では
    /// 主光線の像の動径の向き）の周波数、球欠は
    /// それに直交する向き。x・y の両方に角度がある視野・x だけの視野でも、子午は物理的な子午面の向き
    /// （軸上と y だけの視野は y の向きで、[`MtfAxes::Pupil`] と同じ値）
    #[default]
    Field,
    /// 子午は瞳の py、球欠は px の向き（OpticStudio の FFT MTF と同じ。x の角度がある視野では子午面の向きでない）
    Pupil,
}

/// MTF を求める向きの組。瞳の上の向き s（球欠）・t（子午）と、像面の上で周波数を測る向き σ・τ を分けて持つ。
/// 瞳の t は視野の向き、s はそれに直交する向き（正規化瞳の単位ベクトル）。像面の τ は、視野の向きを、ケラレ係数を除いた瞳から
/// 像面への写像 J の回転の分で写した向き（[`image_dirs`]）で、像面が z まわりに回っていれば s・t と違う。
/// 恒等（s = x、t = y）なら、瞳の点は組の座標そのもの
#[derive(Debug, Clone, Copy)]
#[doc(hidden)]
pub struct MtfFrame {
    pub s: [f64; 2],
    pub t: [f64; 2],
    pub id: bool,
    /// 像面の上の向き [σ, τ]。None なら s・t と同じ
    pub img: Option<[[f64; 2]; 2]>,
    /// 子午・球欠を瞳の py・px の向きにとる（[`MtfAxes::Pupil`]）: 周波数の向きは、像面の上でその瞳の向きが写る向き
    pub pupil: bool,
    /// 像面の σ・τ に写る瞳の向きが直交しない（J が歪んでいる）ときの、それぞれの瞳の単位ベクトル。
    /// 球欠と子午を別の組で求める（[`MtfFrame::split`]）
    pub skew: Option<[[f64; 2]; 2]>,
}

/// 像面の向きが瞳の向きと同じ・直交とみなす差（単位ベクトルの成分）。向きが δ ずれた周波数の MTF の差は δ の大きさ
const SAME_DIR: f64 = 1e-9;
/// 瞳の向きの組を球欠・子午で分ける、直交からのずれ（単位ベクトルの成分）
const SKEW_DIR: f64 = 1e-6;

/// 向き v の符号を y ≥ 0（y = 0 なら x > 0）の側にそろえる（MTF は向きの符号によらない）
fn upward(v: [f64; 2]) -> [f64; 2] {
    if v[1] < 0.0 || (v[1] == 0.0 && v[0] < 0.0) {
        [-v[0], -v[1]]
    } else {
        v
    }
}

/// 瞳から像面への写像 J（列が瞳の s・t の向き）の回転の分（極分解の直交行列）で t を写した向き τ と、それに直交する
/// 向き σ = (τy, −τx)。J の伸び縮みは向きに入れない
pub(crate) fn image_dirs(j: &[[f64; 2]; 2]) -> Option<[[f64; 2]; 2]> {
    let [[a, b], [c, d]] = *j;
    // 2 × 2 の極分解: J ± cof J（符号は det J）が直交行列の定数倍
    let g = if a * d - b * c < 0.0 { -1.0 } else { 1.0 };
    let v = [b - g * c, d + g * a];
    let r = v[0].hypot(v[1]);
    if !(r > 0.0) || !r.is_finite() {
        return None;
    }
    let t = upward([v[0] / r, v[1] / r]);
    Some([[t[1], -t[0]], t])
}

impl MtfFrame {
    #[doc(hidden)]
    pub const IDENTITY: MtfFrame = MtfFrame {
        s: [1.0, 0.0],
        t: [0.0, 1.0],
        id: true,
        img: None,
        pupil: false,
        skew: None,
    };

    /// 視野 field の向きの組。瞳の向きは、[`MtfAxes::Pupil`]・軸上・x = 0 の視野なら恒等
    pub(crate) fn new(s: &System, field: FieldSel, w: usize, axes: MtfAxes) -> Result<MtfFrame> {
        if axes == MtfAxes::Pupil {
            return Ok(MtfFrame {
                pupil: true,
                ..MtfFrame::IDENTITY
            });
        }
        let (hx, hy) = s.field_sel_norm(field, w)?;
        let (nx, ny) = s.field_norm_values();
        let (x, y) = (hx * nx, hy * ny);
        // 角度の視野の向きは (tan θx, tan θy)（物体の側の主光線の向き。方位 45° 以外では (θx, θy) の向きと違う）
        let (x, y) = if s.field_type == FieldType::Angle {
            let d = lensbench_core::system::angle_dir(x, y)?;
            (d[0], d[1])
        } else {
            (x, y)
        };
        let r = x.hypot(y);
        let mut fr = if x == 0.0 || !(r > 0.0) || !r.is_finite() {
            MtfFrame::IDENTITY
        } else {
            let t = upward([x / r, y / r]);
            MtfFrame {
                s: [t[1], -t[0]],
                t,
                id: false,
                ..MtfFrame::IDENTITY
            }
        };
        // 像空間が平行光などで J が決まらない系は像面の向きも視野の向きのまま（回折 MTF は [`MtfFrame::jacobian`] が断る）
        if let Ok(j) = super::pupil_jacobian_along(s, field, w, [fr.s, fr.t]) {
            fr.orient(&j, s.vig_factors(hx, hy)?);
        }
        Ok(fr)
    }

    /// 像面の向きと瞳の向きのずれを、J（列が s・t の向き）とケラレ係数 vig（[`System::vig_factors`]）から決める。
    /// 像面の向きは視野の向きで決まり、ケラレ係数にはよらないので、係数を除いた瞳からの写像で決める。瞳のずれは
    /// 正規化瞳（係数を入れた瞳）の座標なので、J そのもので決める
    fn orient(&mut self, j: &[[f64; 2]; 2], vig: [f64; 5]) {
        let Some([sg, ta]) = self.unvignetted(j, vig).and_then(|j| image_dirs(&j)) else {
            return;
        };
        if (ta[0] - self.t[0]).abs() > SAME_DIR || (ta[1] - self.t[1]).abs() > SAME_DIR {
            self.img = Some([sg, ta]);
        }
        // 像面の周波数の向き w に当たる瞳のずれは J⁻¹ w（組の座標）
        let [[a, b], [c, d]] = *j;
        let g = (a * d - b * c).signum();
        let inv = |w: [f64; 2]| {
            let v = [g * (d * w[0] - b * w[1]), g * (a * w[1] - c * w[0])];
            let r = v[0].hypot(v[1]);
            [v[0] / r, v[1] / r]
        };
        let (ps, pt) = (inv(sg), inv(ta));
        if ps[1].abs() > SKEW_DIR || pt[0].abs() > SKEW_DIR {
            let xy = |v: [f64; 2]| {
                let (x, y) = self.pupil_xy(v[0], v[1]);
                [x, y]
            };
            self.skew = Some([xy(ps), xy(pt)]);
        }
    }

    /// J（列が s・t の向き）からケラレ係数の写像 V = R(VAN) diag(1 − VCX, 1 − VCY) を除いた J V⁻¹（列は s・t の向き）。
    /// V が潰れていれば None
    fn unvignetted(&self, j: &[[f64; 2]; 2], vig: [f64; 5]) -> Option<[[f64; 2]; 2]> {
        let [_, _, vcx, vcy, van] = vig;
        if vcx == 0.0 && vcy == 0.0 && van == 0.0 {
            return Some(*j);
        }
        let (sn, cs) = van.to_radians().sin_cos();
        let e = [self.s, self.t];
        // 向き v（s・t）の V⁻¹ v を s・t の成分に
        let back = |v: [f64; 2]| {
            let p = [
                (cs * v[0] + sn * v[1]) / (1.0 - vcx),
                (cs * v[1] - sn * v[0]) / (1.0 - vcy),
            ];
            e.map(|e| p[0] * e[0] + p[1] * e[1])
        };
        let b = e.map(back);
        let out = [0, 1].map(|r| [0, 1].map(|c: usize| j[r][0] * b[c][0] + j[r][1] * b[c][1]));
        out.iter().flatten().all(|v| v.is_finite()).then_some(out)
    }

    /// 瞳の向きが球欠と子午で直交しないとき、球欠用・子午用の組（どちらも自分の向きだけが正しい）。直交するなら None
    pub(crate) fn split(&self) -> Option<[MtfFrame; 2]> {
        let [ps, pt] = self.skew?;
        let img = Some(self.image());
        let fr = |s: [f64; 2], t: [f64; 2]| MtfFrame {
            s,
            t,
            id: false,
            img,
            pupil: false,
            skew: None,
        };
        Some([fr(ps, [-ps[1], ps[0]]), fr([pt[1], -pt[0]], pt)])
    }

    /// 瞳の向きが恒等か（組の座標が正規化瞳の座標そのもの）
    pub(crate) fn is_identity(&self) -> bool {
        self.id
    }

    /// 像面の上の向き [σ, τ]（[`MtfAxes::Pupil`] では像面の局所の x・y。回折 MTF の向きは [`MtfFrame::diffraction_dirs`]）
    pub(crate) fn image(&self) -> [[f64; 2]; 2] {
        self.img.unwrap_or([self.s, self.t])
    }

    /// 像面の上の子午の向き τ（y なら None）
    pub(crate) fn tangential(&self) -> Option<[f64; 2]> {
        let t = self.image()[1];
        (t != MtfFrame::IDENTITY.t).then_some(t)
    }

    /// 回折 MTF の周波数の、像面の上の向き [σ, τ]。[`MtfAxes::Pupil`] なら瞳の px・py の向きが像面に写る向き
    pub(crate) fn diffraction_dirs(
        &self,
        s: &System,
        field: FieldSel,
        w: usize,
    ) -> Result<[[f64; 2]; 2]> {
        if !self.pupil {
            return Ok(self.image());
        }
        let j = pupil_jacobian(s, field, w)?;
        let col = |c: usize| {
            let r = j[0][c].hypot(j[1][c]);
            [j[0][c] / r, j[1][c] / r]
        };
        Ok([col(0), col(1)])
    }

    /// 組の座標 (u, v)（u は s、v は t の向き）を正規化瞳の座標に
    #[inline]
    #[doc(hidden)]
    pub fn pupil_xy(&self, u: f64, v: f64) -> (f64, f64) {
        if self.id {
            return (u, v);
        }
        (u * self.s[0] + v * self.t[0], u * self.s[1] + v * self.t[1])
    }

    /// 組の向きの J' = n′·∂(L', M')/∂(u, v)（行が L' = (L, M)·σ・M' = (L, M)·τ、列が s・t の向きの瞳の座標）。
    /// [`MtfAxes::Pupil`] では、瞳の px・py の向きに動いたときの (L, M) の変化の長さ（像面の向きによらない）に対角の符号を
    /// つけた対角の行列
    pub(crate) fn jacobian(&self, s: &System, field: FieldSel, w: usize) -> Result<[[f64; 2]; 2]> {
        let j = if self.id {
            pupil_jacobian(s, field, w)?
        } else {
            super::pupil_jacobian_along(s, field, w, [self.s, self.t])?
        };
        let small =
            |c: usize| j[1 - c][c].abs() <= lensbench_core::tol::JACOBIAN_REL * j[c][c].abs();
        if self.pupil {
            // 非対角が丸めだけなら J のまま
            if small(0) && small(1) {
                return Ok(j);
            }
            let len = |c: usize| {
                let (d, o) = (j[c][c], j[1 - c][c]);
                d.hypot(o) * if d.abs() >= o.abs() { d } else { o }.signum()
            };
            return Ok([[len(0), 0.0], [0.0, len(1)]]);
        }
        if self.id && self.img.is_none() {
            return Ok(j);
        }
        let img = self.image();
        let at = |r: usize, c: usize| img[r][0] * j[0][c] + img[r][1] * j[1][c];
        Ok([[at(0, 0), at(0, 1)], [at(1, 0), at(1, 1)]])
    }
}
