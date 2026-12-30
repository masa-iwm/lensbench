//! 要素の間の空気と、厚みが負のガラス・重なる玉や鏡（計算は通るが、実際に作れる系の値ではない）を探す

use super::System;
use crate::math::{col, dot, mtv, scale, sub, I3, V3};
use crate::surface::{SurfType, Surface};

/// 数えない負の長さ [mm]（丸めの端）
const TOL: f64 = 1e-9;

/// 光の通る面（無視した面は無いのと同じで、厚みも材料も使わない）: (面の番号, 面, 前後で媒質が変わるか)
fn live(surfaces: &[Surface]) -> impl Iterator<Item = (usize, &Surface, bool)> {
    let of = || surfaces.iter().enumerate().filter(|(_, d)| !d.ignore);
    let edge = crate::surface::edges_of(of().map(|(_, d)| d));
    of().zip(edge).map(|((j, d), e)| (j, d, e))
}

impl System {
    /// 厚みが負のガラス: ガラスに入る面（中で反射するなら反射の面も）と、そこからガラスを出る（か反射する）面までの厚み
    /// （光の進む向きが正）。中に境でない面があれば足す。座標ブレークで折る中は、厚みだけでは決まらないので見ない。
    /// 無視した面は無いものとして見る
    pub fn negative_glass(&self) -> Vec<(usize, f64)> {
        let mut out = Vec::new();
        // 今いるガラスの (入った面, 厚みの和。座標ブレークがあれば NaN)
        let mut at: Option<(usize, f64)> = None;
        for (j, d, edge) in live(&self.surfaces) {
            if d.typ() == SurfType::CoordBrk {
                at = at.map(|(k, _)| (k, f64::NAN));
                continue;
            }
            let mirror = d.is_mirror();
            if edge || mirror {
                out.extend(at.filter(|x| x.1 < -TOL));
                let glass = match mirror {
                    true => at.is_some(),
                    false => !d.mat.is_air(),
                };
                at = glass.then_some((j, 0.0));
            }
            if let Some((_, t)) = &mut at {
                *t += d.t * self.light_after(j);
            }
        }
        out
    }

    /// 空気をはさんで続く 2 つの面（玉の面・鏡）のうち、後の面が光の進む向きで前の面より手前にあるもの: (前の面, 後の面,
    /// 間の長さ（負）)。間の仮の面・絞り・座標ブレークの厚みは負でもよく、頂点どうしの位置だけで見る。長さは前の面の
    /// 法線の向きに測り、傾いた面のずれで取り違えないように、後の面の法線の向きでも負のときだけ数える。物体と像面は
    /// 見ない（虚物体・虚像）。無視した面は無いものとして見る
    pub fn overlaps(&self) -> Vec<(usize, usize, f64)> {
        let frames = &self.frames().surf;
        let mut out = Vec::new();
        // 前の面と、その後が空気か
        let mut last: Option<(usize, bool)> = None;
        for (j, d, edge) in live(&self.surfaces) {
            let mirror = d.is_mirror();
            if !(edge || mirror) {
                continue;
            }
            if let Some((k, true)) = last {
                if let (Some(a), Some(b)) = (&frames[k], &frames[j]) {
                    let v = sub(b.o, a.o);
                    // 前の面を出る光の向きと、後の面に入る光の向き
                    let turn = if self.surfaces[k].is_mirror() {
                        -1.0
                    } else {
                        1.0
                    };
                    let t = turn * self.light_into(k) * dot(v, col(&a.r, 2));
                    let u = self.light_into(j) * dot(v, col(&b.r, 2));
                    if t < -TOL && u < -TOL {
                        out.push((k, j, t));
                    }
                }
            }
            let air = match mirror {
                true => last.is_none_or(|x| x.1),
                false => d.mat.is_air(),
            };
            last = Some((j, air));
        }
        out
    }

    /// 要素（玉・鏡・近軸レンズ）の後の空気: (前の要素の最後の面, 次の要素の最初の面か像面, 間の厚みの和)。長さは光の進む向きが
    /// 正で、間の仮の面・絞りの厚みを足す。無視した面は無いものとして見る
    pub fn air_gaps(&self) -> Vec<(usize, usize, f64)> {
        let image = self.image();
        let mut out = Vec::new();
        // 空気に出た面と、そこからの厚みの和
        let mut at: Option<(usize, f64)> = None;
        let mut glass = false;
        for (j, d, edge) in live(&self.surfaces) {
            let mirror = d.is_mirror();
            if j > 0 && (edge || mirror || j == image || d.typ() == SurfType::Paraxial) {
                out.extend(at.take().map(|(k, t)| (k, j, t)));
                glass = match mirror {
                    true => glass,
                    false => !d.mat.is_air(),
                };
                at = (!glass).then_some((j, 0.0));
            }
            if let Some((_, t)) = &mut at {
                *t += d.t * self.light_after(j);
            }
        }
        out
    }

    /// 初めの要素の最初の面と、終わりの要素の最後の面（要素が無ければ None）
    fn element_ends(&self) -> Option<(usize, usize)> {
        let image = self.image();
        let mut it = (live(&self.surfaces))
            .filter(|(j, d, edge)| {
                *j > 0 && *j < image && (*edge || d.is_mirror() || d.typ() == SurfType::Paraxial)
            })
            .map(|x| x.0);
        let first = it.next()?;
        Some((first, it.last().unwrap_or(first)))
    }

    /// 要素（[`System::air_gaps`] で区切った玉・鏡・近軸レンズ）の、像面に対する位置
    pub fn element_places(&self) -> Vec<ElementPlace> {
        let Some((start, end)) = self.element_ends() else {
            return Vec::new();
        };
        let frames = self.frames();
        let raw = crate::units::raw_frames(self);
        let image = self.image();
        let (Some(to), Some(raw_to)) = (frames.surf[image], raw.surf[image]) else {
            return Vec::new();
        };
        // 要素に入る光軸は、要素の前の傾き（座標ブレーク・鏡や玉の傾き）を当てる前の軸
        let axis = |j: usize| -> V3 {
            let before = (0..j).rev().find(|&k| {
                let d = &self.surfaces[k];
                !d.ignore && !(d.is_coord_break() && d.t == 0.0)
            });
            let r = before.and_then(|k| raw.post[k]).map_or(I3, |f| f.r);
            mtv(&raw_to.r, col(&r, 2))
        };
        let gaps = self.air_gaps();
        let firsts = std::iter::once(start).chain(gaps.iter().map(|g| g.1));
        let lasts = (gaps.iter().map(|g| g.0)).chain(std::iter::once(end));
        firsts
            .zip(lasts)
            .filter(|(first, last)| first <= last && *first < image)
            .filter_map(|(first, last)| {
                let at = mtv(&to.r, sub(frames.surf[first]?.o, to.o));
                let axis = axis(first);
                // 像面が真横にあって決まらなければ、光の進む向き
                let toward = -dot(at, axis);
                let side = match toward.abs() > 1e-6 * dot(at, at).sqrt() {
                    true => toward.signum(),
                    false => self.light_into(first),
                };
                Some(ElementPlace {
                    first,
                    last,
                    at,
                    axis: scale(axis, side),
                })
            })
            .collect()
    }
}

/// 要素の、像面に対する位置（像面の座標系）
#[derive(Debug, Clone)]
pub struct ElementPlace {
    /// 初めの面・終わりの面
    pub first: usize,
    pub last: usize,
    /// 初めの面の頂点
    pub at: V3,
    /// 要素に入る光軸の向き（像の側を正にした単位ベクトル）
    pub axis: V3,
}
