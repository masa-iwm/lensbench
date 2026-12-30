//! 簡易設定の公差を作る玉の並びと、鏡で折り返して往復する玉の範囲の対応

use lensbench_core::units::Unit;
use lensbench_core::System;

/// 簡易設定で公差を作る玉 1 つ（[`lens_units`]）
#[derive(Debug, Clone, PartialEq)]
pub struct LensUnit {
    /// 公差の玉の名前: 同じ範囲のブロック（往復する玉は範囲を全部持つブロック）の id、なければ lens1 …
    pub name: String,
    /// 自動の玉（lens1 …）の番号。往復する玉は最初の範囲のもの
    pub auto: usize,
    /// 偏心・傾きを与える玉・群の番号（名前の元。ブロックが無ければ auto と同じ）
    pub unit: usize,
    /// 自動の玉の名前（lens1 …。範囲ごとに分かれた玉をまとめたら、それぞれの名前）。設定ではこの名前で書いてもこの玉に当たる
    pub aliases: Vec<String>,
}

/// 簡易設定で公差を作る玉（面の順。往復する玉は 1 つにまとめる）
pub fn lens_units(s: &System) -> Vec<LensUnit> {
    lens_units_in(s, &lens_links(s))
}

pub(super) fn lens_units_in(s: &System, links: &[LensLink]) -> Vec<LensUnit> {
    (0..s.units.len())
        .filter(|&u| s.units[u].auto)
        // 往復する玉の 2 つ目からの範囲は、最初の範囲の玉にまとめる
        .filter(|&u| !links.iter().any(|l| l.twins.contains(&u)))
        .map(|u| {
            let same = |v: &Unit| !v.auto && v.spans == s.units[u].spans;
            let link = links.iter().find(|l| l.first == u);
            let unit = match link {
                Some(l) => l.unit,
                // 平板の BS のブロックの範囲は、前後の座標ブレークを含む
                None if s.units[u].splitter => (s.units.iter())
                    .position(|v| !v.auto && face_spans(s, v) == s.units[u].spans)
                    .unwrap_or(u),
                None => s.units.iter().position(same).unwrap_or(u),
            };
            LensUnit {
                name: s.units[unit].name.clone(),
                auto: u,
                unit,
                aliases: std::iter::once(u)
                    .chain(link.iter().flat_map(|l| l.twins.iter().copied()))
                    .map(|k| s.units[k].name.clone())
                    .collect(),
            }
        })
        .collect()
}

/// 往復する玉の 2 つ目からの範囲と、最初の範囲に対する向き
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct LinkSpan {
    /// 範囲 [始め, 終わり]
    pub span: [usize; 2],
    /// 最初の範囲と逆向きにたどる（鏡で折り返した戻り）
    pub reversed: bool,
    /// 範囲の前の面（逆向きの範囲の前の間隔の面）
    pub before: Option<usize>,
}

impl LinkSpan {
    /// 最初の範囲が a から始まるときの、最初の範囲の面 j と同じ面
    pub(super) fn surf(&self, a: usize, j: usize) -> usize {
        let k = j - a;
        if self.reversed {
            self.span[1] - k
        } else {
            self.span[0] + k
        }
    }
    /// 最初の範囲の面 j の後の媒質と同じ媒質の面（その面の後の媒質）
    pub(super) fn medium(&self, a: usize, j: usize) -> usize {
        let k = j - a;
        if self.reversed {
            self.span[1] - k - 1
        } else {
            self.span[0] + k
        }
    }
    /// 最初の範囲の後の間隔と同じ間隔の面と、ずれに掛ける数
    pub(super) fn space(&self) -> Option<(usize, f64)> {
        if self.reversed {
            self.before.map(|j| (j, -1.0))
        } else {
            Some((self.span[1], 1.0))
        }
    }
}

/// 同じ玉を往復する（範囲が 2 つ以上ある）玉
#[derive(Debug, Clone)]
pub(super) struct LensLink {
    /// 偏心・傾きを与える玉・群の番号（往復の範囲を全部持つブロックか自動の玉）
    pub unit: usize,
    /// 最初の範囲の自動の玉の番号
    pub first: usize,
    /// 2 つ目からの範囲だけの自動の玉の番号（自動の玉が範囲を全部持てば空）
    pub twins: Vec<usize>,
    pub others: Vec<LinkSpan>,
}

/// 玉・群の範囲から、前後の座標ブレークを除いた範囲（置き方（偏心・傾き）つきのブロックの範囲は前後の座標ブレークを含む）
fn face_spans(s: &System, u: &Unit) -> Vec<[usize; 2]> {
    let cb = |j: usize| s.surfaces[j].is_coord_break();
    let trim = |sp: &[usize; 2]| {
        let [mut a, mut b] = *sp;
        while a < b && cb(a) {
            a += 1;
        }
        while b > a && cb(b) {
            b -= 1;
        }
        [a, b]
    };
    u.spans.iter().map(trim).collect()
}

/// ビームスプリッターの、公差を付ける面・間隔（通る順。ピックアップで決まるものも入れる）
pub(super) struct Splitter {
    /// 片側が空気の面（キューブの貼り合わせた面は入れない）
    pub outer: Vec<usize>,
    /// 向かい合う面の間隔の厚さを持つ面と、広がる向きの符号
    pub gaps: Vec<(usize, f64)>,
    /// 通る範囲ごとの、出た後の間隔の厚さを持つ面と、広がる向きの符号
    pub after: Vec<(usize, f64)>,
}

/// 自動の玉 u（[`Unit::splitter`]）の面と間隔
pub(super) fn splitter(s: &System, u: usize) -> Splitter {
    let mut out = Splitter {
        outer: Vec::new(),
        gaps: Vec::new(),
        after: Vec::new(),
    };
    let air = lensbench_core::elements::air_after(s);
    // 反射の面では、裏側（光が行かない側）の媒質も見る
    let behind = |j: usize| (s.surfaces[j].reflect.as_ref()).is_some_and(|r| r.mat == "AIR");
    for &[a, b] in &s.units[u].spans {
        let faces: Vec<usize> = (a..=b)
            .filter(|&j| !s.surfaces[j].is_coord_break())
            .collect();
        out.outer
            .extend((faces.iter().copied()).filter(|&j| air[j - 1] || air[j] || behind(j)));
        // 斜めの面から出る間隔は、向きを変える座標ブレークの厚さで進む
        out.gaps.extend(faces.windows(2).filter_map(|w| {
            let t = |j: usize| s.surfaces[j].t;
            let j = (w[0]..w[1]).find(|&j| t(j) != 0.0)?;
            Some((j, t(j).signum()))
        }));
        // 平板の後の間隔も、光軸に戻す座標ブレークの厚さで進む（最後の面の厚さは、軸へ移す分）
        let end = (b + 1..s.surfaces.len()).find(|&j| !s.surfaces[j].is_coord_break());
        let out_of = (b..end.unwrap_or(b + 1)).rev();
        let last = out_of.map(|j| (j, s.surfaces[j].t)).find(|x| x.1 != 0.0);
        out.after.extend(last.map(|(j, t)| (j, t.signum())));
    }
    out
}

/// 往復する玉。プロジェクトを展開した系では自動の玉が往復の範囲を全部持つ。ほかの系（.zmx を直接読んだ系など）では、
/// どの範囲も自動の玉 1 つの範囲と同じ玉・群（`define_unit`）で往復を知る
pub(super) fn lens_links(s: &System) -> Vec<LensLink> {
    // BS は、範囲の中の順で面を対応させない（[`Unit::splitter`]）
    let bs: Vec<&Unit> = s.units.iter().filter(|u| u.splitter).collect();
    let blocks: Vec<(usize, Vec<[usize; 2]>)> = (s.units.iter().enumerate())
        .filter(|(_, u)| !u.auto && u.spans.len() > 1)
        .map(|(i, u)| (i, face_spans(s, u)))
        .filter(|(_, v)| !bs.iter().any(|b| b.spans == *v))
        .collect();
    let link = |unit: usize, autos: &[usize], spans: &[[usize; 2]]| {
        let len = |sp: &[usize; 2]| sp[1] - sp[0];
        let dir = |sp: &[usize; 2]| s.surfaces[sp[0]].t.signum();
        let fine = spans.iter().all(|sp| len(sp) == len(&spans[0]));
        fine.then(|| LensLink {
            unit,
            first: autos[0],
            twins: autos[1..].to_vec(),
            others: (spans[1..].iter())
                .map(|sp| LinkSpan {
                    span: *sp,
                    reversed: dir(sp) != dir(&spans[0]),
                    before: sp[0].checked_sub(1),
                })
                .collect(),
        })
    };
    let whole = s
        .units
        .iter()
        .enumerate()
        .filter(|(_, u)| u.auto && u.spans.len() > 1 && !u.splitter);
    let mut out: Vec<LensLink> = whole
        .filter_map(|(i, u)| {
            let block = blocks.iter().find(|b| b.1 == u.spans);
            link(block.map_or(i, |b| b.0), &[i], &u.spans)
        })
        .collect();
    let auto_of = |sp: &[usize; 2]| s.units.iter().position(|v| v.auto && v.spans == [*sp]);
    out.extend(blocks.iter().filter_map(|(i, spans)| {
        let autos: Vec<usize> = spans.iter().map(auto_of).collect::<Option<_>>()?;
        link(*i, &autos, spans)
    }));
    out
}
