//! 偏心・傾けて置いた範囲の戻り: 範囲の後ろで元の光軸に戻す座標ブレークを、範囲の中の厚さに従わせる。
//!
//! プロジェクトの展開は、偏心・傾けたブロックを「入口の座標ブレーク → 中身 → 戻りの座標ブレーク」に置く。戻る先は、元の光軸の
//! 上で中身の長さ L だけ進んだ点なので、戻りの偏心と厚さは L で決まる（L の 1 次式）。値だけを持つと、後から中の厚さを
//! 変えたとき（最適化・公差・ズーム・[`System::with_params`]、ソルブ・ピックアップ）に、後ろの面が前の L のままの所に残る。
//! ここでは関係を [`PlaceReturn`] として系に持ち、厚さが変わるたびに求め直す（座標の戻り [`crate::coord_return`] と同じ所で）。
//!
//! 戻りの厚さを足す面の厚さは「後ろの間隔」と「戻りの分」の和になる。パラメータの値（[`crate::param`]、`7.t`・`a9.t`）と
//! ピックアップは後ろの間隔だけを見る（[`System::gap_thickness`]）。L も後ろの間隔の和なので、入れ子の順によらず決まる。
//! 面の並びそのもの（[`crate::surface::Surface::t`]）は和を持つ

use crate::error::Result;
use crate::invalid;
use crate::param::{Kind, Param};
use crate::system::{Prescription, System};

/// 偏心・傾けて置いた範囲の戻り 1 つ
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct PlaceReturn {
    /// 中身の長さ L を測る面の範囲 [最初, 最後]（入口の座標ブレークから、出口の座標ブレークの前の面まで）
    pub span: [usize; 2],
    /// 範囲を逆向きにたどる（鏡で戻る光）。偏心を合わせるのは入口の座標ブレーク、厚さは入口の前の面で合わせる。
    /// false なら、どちらも出口の座標ブレーク（範囲の次の面）で合わせる
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub back: bool,
    /// 戻りの厚さを足す面
    pub gap: usize,
    /// 元の座標で見た、傾けた光軸の向き（単位ベクトル）
    pub axis: [f64; 3],
    /// 置いたときの長さ
    pub placed: f64,
    /// 今の値に入っている長さ
    pub length: f64,
    /// 長さが `placed` のときの、座標ブレークの偏心 x・y
    pub decenter: [f64; 2],
}

/// 戻りの厚さが足されている面の、後ろの間隔（戻りの分を除いた厚さ）
#[derive(
    Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct GapThickness {
    pub surface: usize,
    pub t: f64,
}

/// 系の戻りの全部
#[derive(
    Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct PlaceReturns {
    /// 戻りの並び
    pub list: Vec<PlaceReturn>,
    /// 戻りの厚さが足されている面の後ろの間隔
    pub gaps: Vec<GapThickness>,
}

/// 光軸が axis を向く座標で l 進んだ点から、元の光軸の上で l 進んだ点への動き（偏心 x・y と厚さ）
pub fn step_back(axis: [f64; 3], l: f64) -> [f64; 3] {
    [-(axis[0] * l), -(axis[1] * l), l - axis[2] * l]
}

impl PlaceReturn {
    /// 傾けた範囲 span の戻り。長さと偏心は [`PlaceReturns::attach`] が今の値から入れる
    pub fn new(span: [usize; 2], back: bool, axis: [f64; 3]) -> PlaceReturn {
        PlaceReturn {
            span,
            back,
            gap: if back {
                span[0].saturating_sub(1)
            } else {
                span[1] + 1
            },
            axis,
            placed: 0.0,
            length: 0.0,
            decenter: [0.0; 2],
        }
    }

    /// 偏心を合わせる座標ブレーク
    pub fn coord_break(&self) -> usize {
        if self.back {
            self.span[0]
        } else {
            self.span[1] + 1
        }
    }

    fn sign(&self) -> f64 {
        if self.back {
            -1.0
        } else {
            1.0
        }
    }

    /// 範囲の後ろの間隔の和 sum に対する (偏心 x, 偏心 y, 厚さ) の分。逆向きの範囲は、長さも動きも逆
    fn part(&self, sum: f64) -> [f64; 3] {
        let s = self.sign();
        step_back(self.axis, s * sum).map(|v| s * v)
    }

    /// `gap` の面の厚さに入っている戻りの分
    pub fn thickness(&self) -> f64 {
        self.part(self.length)[2]
    }

    /// 長さが sum のときの、座標ブレークの偏心
    fn decenter_at(&self, sum: f64) -> [f64; 2] {
        if sum == self.placed {
            return self.decenter;
        }
        let (a, b) = (self.part(sum), self.part(self.placed));
        [0, 1].map(|i| self.decenter[i] + (a[i] - b[i]))
    }
}

/// 後ろの間隔 own と戻りの分 part の和
fn join(own: f64, part: f64) -> f64 {
    if part == 0.0 {
        own
    } else {
        part + own
    }
}

/// 厚さ t から戻りの分 part を除いた後ろの間隔。[`join`] で t にちょうど戻る値を選ぶ（丸め誤差の分は、桁の少ない値を先に）
fn split(t: f64, part: f64) -> f64 {
    let own = t - part;
    if part == 0.0 {
        return t;
    }
    let short = format!("{own:.12e}").parse().unwrap_or(own);
    [short, own, own.next_up(), own.next_down()]
        .into_iter()
        .find(|&v| join(v, part) == t)
        .unwrap_or(own)
}

impl PlaceReturns {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// 面 j の厚さを変えると動く戻りがあるか（傾けた範囲の中の面）
    pub fn follow(&self, j: usize) -> bool {
        self.list
            .iter()
            .any(|r| (r.span[0]..=r.span[1]).contains(&j))
    }

    /// 面 j の厚さに入っている戻りの分
    fn part_at(&self, j: usize) -> f64 {
        let at = self.list.iter().filter(|r| r.gap == j);
        at.map(|r| r.part(r.length)[2]).sum()
    }

    fn gap_mut(&mut self, j: usize) -> Option<&mut GapThickness> {
        self.gaps.iter_mut().find(|g| g.surface == j)
    }

    /// 面 j の後ろの間隔（戻りの厚さが足されていない面は None）
    fn gap(&self, j: usize) -> Option<f64> {
        self.gaps.iter().find(|g| g.surface == j).map(|g| g.t)
    }

    /// 範囲の端が面の並びの中の座標ブレークか
    fn holds(r: &PlaceReturn, sf: &[crate::surface::Surface]) -> bool {
        let cb = |j: usize| sf.get(j).is_some_and(|d| d.is_coord_break());
        cb(r.span[0]) && cb(r.span[1] + 1) && r.gap < sf.len()
    }

    /// 面の番号が面の並び sf の中を指すか
    pub fn check(&self, sf: &[crate::surface::Surface]) -> Result<()> {
        if let Some(g) = self.gaps.iter().find(|g| g.surface >= sf.len()) {
            invalid!("gap thickness: no surface {}", g.surface);
        }
        for r in &self.list {
            let [a, b] = r.span;
            // 面 0 は物体面。出口の座標ブレークの後ろに像面がある
            if a < 1 + usize::from(r.back) || a > b || b + 2 >= sf.len() {
                invalid!("return of a decentered or tilted range: surfaces {a} to {b}");
            }
            if !Self::holds(r, sf) {
                invalid!(
                    "return of a decentered or tilted range: surfaces {a} and {} must be coordinate breaks",
                    b + 1
                );
            }
            let norm = r.axis.iter().map(|v| v * v).sum::<f64>();
            let finite = [r.placed, r.length, r.decenter[0], r.decenter[1]];
            if !((norm - 1.0).abs() < 1e-9 && finite.iter().all(|v| v.is_finite())) {
                invalid!("return of the decentered or tilted surfaces {a} to {b}: the axis must be a unit vector and the lengths finite numbers");
            }
            if r.gap >= sf.len() || self.gap(r.gap).is_none() {
                invalid!(
                    "return of a decentered or tilted range: no gap thickness for surface {}",
                    r.gap
                );
            }
        }
        Ok(())
    }
}

/// 今の値のままの面の並びに、戻り list を付ける。範囲が入れ子なら内側を先に並べる
pub(crate) fn attach(rx: &mut Prescription, list: Vec<PlaceReturn>) -> Result<()> {
    let mut all = std::mem::take(&mut rx.place_returns);
    for mut r in list {
        let [a, b] = r.span;
        if a == 0 || a > b || b + 1 >= rx.surfaces.len() || r.gap >= rx.surfaces.len() {
            invalid!("return of a decentered or tilted range: surfaces {a} to {b}");
        }
        let sum: f64 = (a..=b)
            .map(|j| all.gap(j).unwrap_or(rx.surfaces[j].t))
            .sum();
        let cb = rx.surfaces[r.coord_break()].cb();
        (r.placed, r.length, r.decenter) = (sum, sum, [cb[0], cb[1]]);
        all.list.push(r);
        let j = r.gap;
        let t = split(rx.surfaces[j].t, all.part_at(j));
        match all.gap_mut(j) {
            Some(g) => g.t = t,
            None => all.gaps.push(GapThickness { surface: j, t }),
        }
    }
    all.check(&rx.surfaces)?;
    rx.place_returns = all;
    Ok(())
}

/// 面の値を直に書き換えた分（戻りの面の厚さ・偏心）を取り込み、範囲の中の厚さが変わった戻りを求め直す。
/// 変わった面があれば true
pub(crate) fn resolve(rx: &mut Prescription) -> Result<bool> {
    if rx.place_returns.is_empty() {
        return Ok(false);
    }
    // 端の座標ブレークを別の種類の面に変えた・面の並びを途中で切った系では、もう戻りではない（値は残る）
    if !(rx.place_returns.list.iter()).all(|r| PlaceReturns::holds(r, &rx.surfaces)) {
        let mut list = std::mem::take(&mut rx.place_returns).list;
        list.retain(|r| PlaceReturns::holds(r, &rx.surfaces));
        attach(rx, list)?;
    }
    let mut all = std::mem::take(&mut rx.place_returns);
    let sf = &mut rx.surfaces;
    let mut changed = false;
    {
        for k in 0..all.gaps.len() {
            let GapThickness { surface: j, t } = all.gaps[k];
            let part = all.part_at(j);
            if sf[j].t != join(t, part) {
                all.gaps[k].t = split(sf[j].t, part);
            }
        }
        let gaps = &all.gaps;
        for r in &mut all.list {
            let (now, cb) = (r.decenter_at(r.length), sf[r.coord_break()].cb());
            for i in 0..2 {
                if cb[i] != now[i] {
                    r.decenter[i] += cb[i] - now[i];
                }
            }
            let own = |j: usize| gaps.iter().find(|g| g.surface == j).map(|g| g.t);
            r.length = (r.span[0]..=r.span[1])
                .map(|j| own(j).unwrap_or(sf[j].t))
                .sum();
            let to = r.decenter_at(r.length);
            if let Some((cb, _)) = sf[r.coord_break()].cb_mut() {
                changed |= cb[..2] != to;
                cb[..2].copy_from_slice(&to);
            }
        }
        for g in &all.gaps {
            let t = join(g.t, all.part_at(g.surface));
            changed |= sf[g.surface].t != t;
            sf[g.surface].t = t;
        }
    }
    rx.place_returns = all;
    Ok(changed)
}

impl Prescription {
    /// 面 j の後ろの間隔: 厚さから、偏心・傾けた範囲の戻りの分を除いた値（ふつうの面は厚さそのもの）
    pub fn gap_thickness(&self, j: usize) -> f64 {
        (self.place_returns.gap(j)).unwrap_or_else(|| self.surfaces[j].t)
    }

    /// 面 j の後ろの間隔を t にする（[`Prescription::gap_thickness`]）
    pub(crate) fn set_gap_thickness(&mut self, j: usize, t: f64) {
        let part = match self.place_returns.gap_mut(j) {
            Some(g) => {
                g.t = t;
                self.place_returns.part_at(j)
            }
            None => 0.0,
        };
        self.surfaces[j].t = join(t, part);
    }

    /// 戻りの関係を外し、値はそのまま残す（[`System::without_place_returns`]）。厚さのピックアップは、戻りの分を含む厚さどうしの関係に直す
    fn freeze_place_returns(&mut self) {
        if self.place_returns.is_empty() {
            return;
        }
        let touched = |s: &Self, q: &crate::pickup::Pickup| {
            (q.what == Kind::Thick && s.place_returns.gap(q.dst).is_some())
                || (q.source() == Kind::Thick && s.place_returns.gap(q.src).is_some())
        };
        let hit: Vec<usize> = (0..self.pickups.len())
            .filter(|&i| touched(self, &self.pickups[i]))
            .collect();
        self.place_returns = PlaceReturns::default();
        for i in hit {
            let mut q = self.pickups[i];
            let (Some(a), Some(b)) = (self.surfaces.get(q.src), self.surfaces.get(q.dst)) else {
                continue;
            };
            q.offset = 0.0;
            if let (Some(v), Some(y)) = (q.value(a), crate::pickup::pick_get(b, q.what)) {
                self.pickups[i].offset = y - v;
            }
        }
    }

    /// 面の番号を m で付け替える（面を入れた・消した後。消す面が要る戻りは [`Prescription::drop_place_returns`] で外してある）
    pub(crate) fn renumber_place_returns(&mut self, m: impl Fn(usize) -> usize) {
        let all = &mut self.place_returns;
        for r in &mut all.list {
            // 範囲の端は座標ブレークの番号から（座標ブレークのすぐ前に入れた面も範囲に入る）
            r.span = [m(r.span[0]), m(r.span[1] + 1) - 1];
            r.gap = m(r.gap);
        }
        for g in &mut all.gaps {
            g.surface = m(g.surface);
        }
    }

    /// 面 j を消す前に、j が要る戻りを外す（値は残る）。外した範囲の説明を返す
    pub(crate) fn drop_place_returns(&mut self, j: usize) -> Vec<String> {
        let needs = |r: &PlaceReturn| r.span[0] == j || r.span[1] + 1 == j || r.gap == j;
        if !self.place_returns.list.iter().any(needs) {
            return Vec::new();
        }
        let mut list = std::mem::take(&mut self.place_returns).list;
        let mut notes = Vec::new();
        list.retain(|r| {
            if needs(r) {
                notes.push(format!(
                    "the surfaces after the decentered or tilted surfaces {} to {} no longer follow the thicknesses inside",
                    r.span[0],
                    r.span[1] + 1
                ));
            }
            !needs(r)
        });
        if !list.is_empty() {
            // 残りの範囲は今の値から付け直す（番号は確かめてある）
            let _ = attach(self, list);
        }
        notes
    }
}

impl System {
    /// 偏心・傾けた範囲の戻り list を付ける（値は変えない。範囲が入れ子なら内側を先に並べる）
    pub fn add_place_returns(&mut self, list: Vec<PlaceReturn>) -> Result<()> {
        if list.is_empty() {
            return Ok(());
        }
        self.edit_raw(|rx| attach(rx, list))
    }

    /// 戻りの関係を外し、値で書いた系（面の並びを作り直す変更と、関係を書けない形式への書き出しの前に）。マルチコンフィグの
    /// 表は、構成ごとの戻りの値の行（偏心と厚さ）にする
    pub fn without_place_returns(&self) -> Result<System> {
        let mut s = self.clone();
        if s.place_returns.is_empty() {
            return Ok(s);
        }
        let mut rows: Vec<(Param, Vec<f64>)> = Vec::new();
        if let Some(c) = &self.configs {
            let each = (1..=c.n)
                .map(|k| self.config(k))
                .collect::<Result<Vec<_>>>()?;
            for r in &self.place_returns.list {
                let cb = r.coord_break();
                rows.extend([
                    (
                        Param::new(cb, Kind::Dx),
                        each.iter().map(|e| e.surfaces[cb].cb()[0]).collect(),
                    ),
                    (
                        Param::new(cb, Kind::Dy),
                        each.iter().map(|e| e.surfaces[cb].cb()[1]).collect(),
                    ),
                    (
                        Param::new(r.gap, Kind::Thick),
                        each.iter().map(|e| e.surfaces[r.gap].t).collect(),
                    ),
                ]);
            }
            rows.retain(|(_, v)| v.iter().any(|x| *x != v[0]));
        }
        s.rx_mut().freeze_place_returns();
        s.changed()?;
        for (p, v) in rows {
            s.set_config_row(p, v)?;
        }
        Ok(s)
    }

    /// 面 j の厚さを変えたときに一緒に動く、戻りの座標ブレークの偏心と戻りの厚さ（パラメータ, 倍率）
    pub(crate) fn place_return_slopes(&self, j: usize) -> Vec<(Param, f64)> {
        let hit = self.place_returns.list.iter();
        hit.filter(|r| (r.span[0]..=r.span[1]).contains(&j))
            .flat_map(|r| {
                // 逆向きの範囲は長さも動きも逆なので、傾きは同じ
                let [dx, dy, dt] = step_back(r.axis, 1.0);
                let cb = r.coord_break();
                [
                    (Param::new(cb, Kind::Dx), dx),
                    (Param::new(cb, Kind::Dy), dy),
                    (Param::new(r.gap, Kind::Thick), dt),
                ]
            })
            .filter(|x| x.1 != 0.0)
            .collect()
    }
}
