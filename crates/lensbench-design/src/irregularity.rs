//! 面の不規則性の公差（`j.irr`、OpticStudio の TIRR・TEXI・TEZI に当たる物）。どの種類の面でも、面の誤差
//! （[`lensbench_core::figure`]）にそのまま足す Zernike の項（`added`）で表す。面の種類と、もう書いてある誤差（測ったデータなど）
//! は変えない。
//!
//! 項は面のクリア半径（軸外の開口ならその円）の中の Standard の順で、係数を公差のパラメータ（`j.errz{n}`）にする。矢高は
//! 係数の 1 次なので、感度の代理モデルでも向き（非点収差の角度・項の割合）ごと正しく入る。面の誤差なので、近軸の量には入らない。

use lensbench_core::error::Result;
use lensbench_core::figure::FigureError;
use lensbench_core::freeform::{zern_nm, ZernSag};
use lensbench_core::invalid;
use lensbench_core::param::{Kind, Param};
use lensbench_core::pickup::Pickup;
use lensbench_core::surface::{Aperture, Surface};
use lensbench_core::System;

use crate::montecarlo::{Dist, Tol};
use crate::tol_spec::{ZernOrder, ZernTerms};

/// 項 n（Standard、1 から）と、公差の値 1 µm のときの係数 [mm]
type Terms = Vec<(usize, f64)>;

/// 不規則性の形の項と、試行ごとに乱数で決める向き。
/// - 省けば、値 v が PV の (v/2)(ρ⁴ + ρ_y²)（球面収差と非点収差が半々。頂点で 0）。非点収差の角度を一様に引く
/// - `standard`: 値が RMS。感度はどの項も同じ大きさ、試行では項の割合が乱数で RMS がいつも上限
/// - `fringe`: 項ごとに値/√n（向きは引かない）
fn shape(z: Option<&ZernTerms>) -> Result<(Terms, Option<Dist>)> {
    let Some(z) = z else {
        // ρ⁴ + ρ_y² = 7/12 + (3/4)(2ρ² − 1) − (1/2) ρ² cos 2φ + (1/6)(6ρ⁴ − 6ρ² + 1)
        let half = 0.5e-3;
        let terms = vec![
            (1, half * 7.0 / 12.0),
            (4, half * 3f64.sqrt() / 4.0),
            (5, 0.0),
            (6, -half / (2.0 * 6f64.sqrt())),
            (11, half / (6.0 * 5f64.sqrt())),
        ];
        return Ok((terms, Some(Dist::DirAngle)));
    };
    let fringe = z.order == ZernOrder::Fringe;
    let top = ZernSag::max_terms(fringe);
    if !(1..=z.to).contains(&z.from) || z.to > top {
        invalid!(
            "Zernike terms {} to {} (they go from 1 to {top}, and from can't be above to)",
            z.from,
            z.to
        );
    }
    let each = 1e-3 / ((z.to - z.from + 1) as f64).sqrt();
    if !fringe {
        let terms = (z.from..=z.to).map(|n| (n, each)).collect();
        return Ok((terms, Some(Dist::DirComp)));
    }
    let mut coef = vec![0.0; z.to];
    coef[z.from - 1..].fill(each);
    let std = ZernSag::new(true, 1.0, coef, true).with_order(false);
    let coef = std
        .expect("every Fringe term has its Standard term")
        .coef
        .into_iter();
    let terms = (coef.enumerate())
        .filter(|(_, a)| *a != 0.0)
        .map(|(i, a)| (i + 1, a))
        .collect();
    Ok((terms, None))
}

/// 不規則性の公差を付ける面の並び。最初の面に付け、ほかの面（同じ物を通る面）は最初の面と同じ誤差になる
#[derive(Debug, Clone)]
pub(crate) struct Item<'a> {
    pub surfaces: Vec<usize>,
    pub zernike: Option<&'a ZernTerms>,
    /// 効く構成（0 から。None はすべて）
    pub configs: Option<Vec<usize>>,
}

impl Item<'_> {
    fn acts(&self, c: usize) -> bool {
        self.configs.as_ref().is_none_or(|v| v.contains(&c))
    }
}

/// 同じ物の面を共有する公差の組
struct Group {
    first: usize,
    terms: Vec<usize>,
    /// 公差ごとの、効く構成を見るための番号と、誤差を当てる面
    members: Vec<(usize, Vec<usize>)>,
}

impl Group {
    /// 構成 c で誤差を当てる面（最初の面が先頭。どの公差も効かなければ空）
    fn faces(&self, items: &[Item], c: usize) -> Vec<usize> {
        let mut js: Vec<usize> = (self.members.iter())
            .filter(|(i, _)| items[*i].acts(c))
            .flat_map(|(_, js)| js.iter().copied())
            .collect();
        js.sort_unstable_by_key(|&j| (j != self.first, j));
        js.dedup();
        js
    }
}

/// 往復でたどる同じ面の、2 回目からの面: 展開のときに、置き方（面の前の偏心・傾き）を全部、面 j につないだ面
fn passes(s: &System, j: usize) -> Vec<usize> {
    let same = |k: usize| {
        (0..5).all(|i| {
            s.pickups.iter().any(|p| {
                (p.dst, p.src, p.what, p.from) == (k, j, Kind::Before(i), None)
                    && p.scale == 1.0
                    && p.offset == 0.0
            })
        })
    };
    (0..s.surfaces.len()).filter(|&k| same(k)).collect()
}

/// 項の円（中心、半径 [mm]）: クリア半径。開口が軸から外れていれば、その開口を囲む円（軸外の鏡など）
fn circle(d: &Surface) -> ([f64; 2], f64) {
    match d.ap {
        Aperture::Circular { max, dx, dy, .. } if (dx, dy) != (0.0, 0.0) => ([dx, dy], max),
        Aperture::Rect { hx, hy, dx, dy } if (dx, dy) != (0.0, 0.0) => ([dx, dy], hx.hypot(hy)),
        Aperture::Ellipse { hx, hy, dx, dy } if (dx, dy) != (0.0, 0.0) => ([dx, dy], hx.max(hy)),
        _ => ([0.0; 2], d.semi),
    }
}

/// 公差の面に、係数 0 の項を持つ誤差を足す（形は変わらない）。効くどの構成・どの回に通る同じ面も、
/// いちばん大きい円の項にして、1 つの値で動かす。効かない構成は変えない
pub(crate) fn prepare(configs: &mut [System], items: &[Item]) -> Result<()> {
    let mut groups: Vec<Group> = Vec::new();
    for (k, it) in items.iter().enumerate() {
        let first = it.surfaces[0];
        let mut all = it.surfaces.clone();
        for (_, s) in configs.iter().enumerate().filter(|(c, _)| it.acts(*c)) {
            for &j in &it.surfaces {
                if let Some(i) = (0..s.surfaces.len()).find(|&i| passes(s, i).contains(&j)) {
                    if i != first {
                        invalid!("surface {j} is another pass of surface {i} (give the irregularity to surface {i})");
                    }
                }
                all.extend(passes(s, j));
            }
        }
        let mut new = Group {
            first,
            terms: shape(it.zernike)?.0.iter().map(|t| t.0).collect(),
            members: Vec::new(),
        };
        // 面を共有する組は 1 つにまとめる（最初の面が同じときだけ。違えば、どちらに従うか決まらない）
        let (hit, rest): (Vec<_>, Vec<_>) = groups.into_iter().partition(|g| {
            g.members
                .iter()
                .any(|m| m.1.iter().any(|j| all.contains(j)))
        });
        groups = rest;
        for g in hit {
            if g.first != first {
                invalid!(
                    "the irregularities of surfaces {} and {} share a surface (put the same surface first)",
                    g.first,
                    first
                );
            }
            new.members.extend(g.members);
            new.terms.extend(g.terms);
        }
        new.members.push((k, all));
        new.terms.sort_unstable();
        new.terms.dedup();
        groups.push(new);
    }
    for g in &groups {
        let faces: Vec<Vec<usize>> = (0..configs.len()).map(|c| g.faces(items, c)).collect();
        let circles = (configs.iter().zip(&faces))
            .flat_map(|(s, js)| js.iter().map(|&j| circle(&s.surfaces[j])));
        let (at, r) = circles
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .expect("a surface");
        if !(r > 0.0 && r.is_finite()) {
            invalid!("surface {} has no semi-diameter", g.first);
        }
        for (s, js) in configs.iter_mut().zip(&faces) {
            let Some((&first, more)) = js.split_first() else {
                continue;
            };
            s.edit(|rx| {
                for &j in js {
                    let d = &mut rx.surfaces[j];
                    if !d.takes_figure_error() {
                        invalid!("surface {j} ({:?}) can't have an irregularity", d.typ());
                    }
                    // 効かせていない誤差は、中身を外して公差の分だけにする
                    let e = FigureError::with_added(d.figure(), at, r);
                    d.figure_error = Some(std::sync::Arc::new(
                        e.map_err(|e| format!("surface {j}: {e}"))?,
                    ));
                }
                for &j in more {
                    for &n in &g.terms {
                        let what = Kind::ErrTerm(n as u16);
                        if !rx.pickups.iter().any(|p| p.dst == j && p.what == what) {
                            rx.pickups.push(Pickup::new(j, first, what, 1.0, 0.0));
                        }
                    }
                }
                Ok(())
            })?;
        }
    }
    Ok(())
}

/// 不規則性の公差（と、向きを決める補助の公差）。lo・hi は µm。面は [`prepare`] しておく
pub(crate) fn tols(it: &Item, label: String, (lo, hi): (f64, f64), dist: Dist) -> Result<Vec<Tol>> {
    let j = it.surfaces[0];
    let (terms, turn) = shape(it.zernike)?;
    let n = terms.len();
    let mut out = vec![Tol {
        label: label.clone(),
        params: (terms.iter())
            .map(|t| Param::new(j, Kind::ErrTerm(t.0 as u16)))
            .collect(),
        lo,
        hi,
        relative: false,
        dist,
        scale: terms.iter().map(|t| t.1).collect(),
        glass: None,
        configs: it.configs.clone(),
        irregular: true,
    }];
    let aux = |label: String, dist: Dist| Tol {
        label,
        params: Vec::new(),
        lo: 0.0,
        hi: 0.0,
        relative: false,
        dist,
        scale: Vec::new(),
        glass: None,
        configs: None,
        irregular: false,
    };
    match turn {
        Some(Dist::DirAngle) => out.push(aux(format!("{label} angle"), Dist::DirAngle)),
        Some(d) => out.extend((0..n).map(|k| aux(format!("{label} z{}", terms[k].0), d))),
        None => {}
    }
    Ok(out)
}

/// 不規則性の公差 t（値 1 のときの係数が `scale`）の形を、項の中心のまわりに deg だけ回した係数
pub(crate) fn turned(t: &Tol, deg: f64) -> Vec<f64> {
    let term = |p: &Param| match p.kind {
        Kind::ErrTerm(n) => zern_nm(n as usize, false),
        _ => (0, 0, true),
    };
    let at: Vec<_> = t.params.iter().map(term).collect();
    (at.iter().enumerate())
        .map(|(k, &(n, m, cs))| {
            if m == 0 {
                return t.scale_of(k);
            }
            let of = |cs: bool| {
                let k = at.iter().position(|&a| a == (n, m, cs));
                k.map_or(0.0, |k| t.scale_of(k))
            };
            // A cos m(φ − θ) + B sin m(φ − θ)
            let (s, c) = (m as f64 * deg).to_radians().sin_cos();
            if cs {
                of(true) * c - of(false) * s
            } else {
                of(true) * s + of(false) * c
            }
        })
        .collect()
}
