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
    /// 自動の玉の名前（lens1 …。往復する玉は範囲ごとに 1 つ）。設定ではこの名前で書いてもこの玉に当たる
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
        .filter(|&u| !links.iter().any(|l| l.others.iter().any(|o| o.auto == u)))
        .map(|u| {
            let same = |v: &Unit| !v.auto && v.spans == s.units[u].spans;
            let link = links.iter().find(|l| l.first == u);
            let unit = match link {
                Some(l) => l.unit,
                None => s.units.iter().position(same).unwrap_or(u),
            };
            LensUnit {
                name: s.units[unit].name.clone(),
                auto: u,
                unit,
                aliases: std::iter::once(u)
                    .chain(link.iter().flat_map(|l| l.others.iter().map(|o| o.auto)))
                    .map(|k| s.units[k].name.clone())
                    .collect(),
            }
        })
        .collect()
}

/// 往復するブロックの中の玉のうち、範囲ごとに別の玉として数える物（1 つのブロックに玉が 2 つ以上・玉のほかの面もある
/// ときなど）の、ブロックの id と自動の玉の番号。剛体の偏心・傾きが、往きと戻りで別々にずれる
pub fn split_passes(s: &System) -> Vec<(String, Vec<usize>)> {
    let links = lens_links(s);
    let tied =
        |u: usize| (links.iter()).any(|l| l.first == u || l.others.iter().any(|o| o.auto == u));
    let blocks = s.units.iter().filter(|b| !b.auto && b.spans.len() > 1);
    let of = |b: &Unit| -> Vec<usize> {
        let inside = |a: &[usize; 2]| b.spans.iter().any(|x| x[0] <= a[0] && a[1] <= x[1]);
        (0..s.units.len())
            .filter(|&u| s.units[u].auto && !tied(u) && s.units[u].spans.iter().all(inside))
            .collect()
    };
    blocks
        .map(|b| (b.name.clone(), of(b)))
        .filter(|x| !x.1.is_empty())
        .collect()
}

/// 往復する玉の 2 つ目からの範囲（自動の玉の番号と、最初の範囲に対する向き）
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct LinkSpan {
    /// 自動の玉（lens1 …）の番号
    pub auto: usize,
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

/// 鏡で折り返して同じ玉を往復する（範囲が 2 つ以上あり、どの範囲も自動の玉の範囲と同じ）ブロックの玉
#[derive(Debug, Clone)]
pub(super) struct LensLink {
    /// 往復の範囲を持つ玉（ブロック）の番号
    pub unit: usize,
    /// 最初の範囲の自動の玉の番号
    pub first: usize,
    pub others: Vec<LinkSpan>,
}

pub(super) fn lens_links(s: &System) -> Vec<LensLink> {
    // 置き方（偏心・傾き）つきのブロックの範囲は前後の座標ブレークを含むので、玉の面だけの範囲にする
    let trim = |sp: &[usize; 2]| {
        let cb = |j: usize| s.surfaces[j].typ() == lensbench_core::surface::SurfType::CoordBrk;
        let [mut a, mut b] = *sp;
        while a < b && cb(a) {
            a += 1;
        }
        while b > a && cb(b) {
            b -= 1;
        }
        [a, b]
    };
    let auto_of = |sp: &[usize; 2]| {
        s.units
            .iter()
            .position(|v| v.auto && v.spans.len() == 1 && v.spans[0] == *sp)
    };
    let mut out = Vec::new();
    for (i, u) in s.units.iter().enumerate() {
        if u.auto || u.spans.len() < 2 {
            continue;
        }
        let spans: Vec<[usize; 2]> = u.spans.iter().map(trim).collect();
        let Some(autos) = spans.iter().map(auto_of).collect::<Option<Vec<usize>>>() else {
            continue;
        };
        let [a, b] = spans[0];
        let n = b - a;
        let dir = |sp: &[usize; 2]| s.surfaces[sp[0]].t.signum();
        let mut others = Vec::new();
        let mut fine = true;
        for (k, sp) in spans.iter().enumerate().skip(1) {
            if sp[1] - sp[0] != n {
                fine = false;
                break;
            }
            others.push(LinkSpan {
                auto: autos[k],
                span: *sp,
                reversed: dir(sp) != dir(&spans[0]),
                before: sp[0].checked_sub(1),
            });
        }
        if fine {
            out.push(LensLink {
                unit: i,
                first: autos[0],
                others,
            });
        }
    }
    out
}
