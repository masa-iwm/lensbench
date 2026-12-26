//! 差し替える所の元のブロック（[`super`]）: 玉のブロックか理想レンズ（面のブロックの 1 面だけの `paraxial`）。
//! 所に置くもの（玉 1 枚か 2 枚組）のブロックの作りと、2 枚組の合成の焦点距離

use super::*;
use lensbench_project::state_picks::ValueAt;
use lensbench_project::{FaceMods, Place, SurfAction};

/// 2 枚組（[`Slot::pair`]）: 所に玉を 2 枚、間に空気を挟んで置く。間の空気は変数 `<所>-gap.t` として組ごとに最適化する
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    /// 同じ品 2 枚だけ（false なら候補の 2 枚のすべての並び。前後を入れ替えた組も別の組）
    #[serde(default = "yes")]
    pub same: bool,
    /// 2 枚の間の空気の初期値 [mm]（頂点の間）。合成の焦点距離の絞り込みもこの値で求める
    #[serde(default = "one")]
    pub gap: f64,
    /// 間の空気の範囲 [mm]
    #[serde(default = "gap_range")]
    pub gap_range: [f64; 2],
}

impl Default for Pair {
    fn default() -> Self {
        Pair {
            same: true,
            gap: one(),
            gap_range: gap_range(),
        }
    }
}

fn yes() -> bool {
    true
}
fn one() -> f64 {
    1.0
}
fn gap_range() -> [f64; 2] {
    [0.0, 10.0]
}

/// 理想レンズの所で `filter.efl` を省いたときの焦点距離の範囲（理想レンズの焦点距離の ±10 %）
const IDEAL_SPAN: f64 = 0.1;

/// 所の元のブロック
#[derive(Debug, Clone)]
pub(super) struct Site {
    /// 理想レンズの焦点距離（玉のブロックなら None）
    pub ideal: Option<f64>,
    /// 元の玉の向き（理想レンズは false）
    pub reversed: bool,
    pub place: Place,
    /// 前面が絞り
    pub stop: bool,
    /// 理想レンズの面の厚さ（置いた玉の後ろに空気のブロックで足す）
    pub after: f64,
    /// 前面のほかの面が絞り（2 枚組には置けない）
    pub inner_stop: bool,
}

impl Site {
    /// 所の元のブロック b（id は block）を読む。玉でも理想レンズでもなければ誤り
    pub(super) fn of(b: &Block, block: &str) -> lensbench_core::Result<Site> {
        match b {
            Block::Lens {
                reversed,
                place,
                faces,
                ..
            } => Ok(Site {
                ideal: None,
                reversed: *reversed,
                place: place.clone(),
                stop: faces.stop == Some(0),
                after: 0.0,
                inner_stop: faces.stop.is_some_and(|k| k != 0),
            }),
            Block::Surfaces {
                surfaces,
                place,
                faces,
                ..
            } => {
                let not_ideal = || -> lensbench_core::Error {
                    format!(
                        "block {block} is not a lens (type lens) nor an ideal lens (a surfaces block of one paraxial surface)"
                    )
                    .into()
                };
                let [s] = surfaces.as_slice() else {
                    return Err(not_ideal());
                };
                let Some(SurfAction::Paraxial { f, mirror: false, .. }) = &s.action else {
                    return Err(not_ideal());
                };
                if s.medium.is_some() || s.coordinate_break.is_some() {
                    return Err(not_ideal());
                }
                let edited = !faces.surface_edits.is_empty() || !faces.surface_ops.is_empty();
                if edited || faces.stop.is_some_and(|k| k != 0) {
                    return Err(format!(
                        "ideal lens {block}: surface edits and operations can't be carried to the lenses (remove them)"
                    )
                    .into());
                }
                if !(f.is_finite() && *f != 0.0) {
                    return Err(format!("ideal lens {block}: the focal length must be finite and nonzero").into());
                }
                Ok(Site {
                    ideal: Some(*f),
                    reversed: false,
                    place: place.clone(),
                    stop: faces.stop == Some(0),
                    after: s.t,
                    inner_stop: false,
                })
            }
            _ => Err(format!(
                "block {block} is not a lens (type lens) nor an ideal lens (a surfaces block of one paraxial surface)"
            )
            .into()),
        }
    }

    /// 所のブロックを状態が変えないか。回す状態 used が玉の中身（品・向き・面の値）を変えるなら、候補の代わりにその値が
    /// 入るので誤り。理想レンズは、どの状態でも面を変えるものは置いた玉に当たらないので誤りで、面の厚さがあれば
    /// 外せない（外すと元は厚さごと消えるが、置いた後は後ろの空気が残る）
    pub(super) fn check_states(
        &self,
        p: &Project,
        block: &str,
        used: &[&str],
    ) -> lensbench_core::Result<()> {
        if self.ideal.is_none() {
            // 光束（`状態+光束`・状態を持つ光束）も、当てる状態の名前で見る
            let runs = |st: &str| {
                used.iter().any(|n| {
                    let own = |b: &str| p.beam(b).and_then(|b| b.state.as_deref()) == Some(st);
                    *n == st || own(n) || n.split_once('+').is_some_and(|(s, _)| s.trim() == st)
                })
            };
            for st in p.states.iter().filter(|st| runs(&st.name)) {
                let set = st.set.get(block).into_iter().flat_map(|m| m.keys());
                let picks = st.picks.iter().filter_map(|k| match &k.to {
                    ValueAt::Item(i) if i.block == block => i.item.split('/').next(),
                    ValueAt::Face(f) if f.block == block => Some("surface_edits"),
                    _ => None,
                });
                let body = ["source", "reversed", "surface_edits", "surface_ops"];
                if let Some(k) = set
                    .map(String::as_str)
                    .chain(picks)
                    .find(|k| body.contains(k))
                {
                    return Err(format!(
                        "place {block}: state {} changes the lens itself ({k}), so the candidates can't be compared as they are sold (remove it from the state)",
                        st.name
                    )
                    .into());
                }
            }
            return Ok(());
        }
        let can_off = !self.place.on
            || p.states
                .iter()
                .any(|st| st.set.get(block).is_some_and(|m| m.contains_key("on")));
        if self.after != 0.0 && can_off {
            return Err(format!(
                "ideal lens {block}: it can be turned off, so its surface thickness can't be carried to the air after the lens (move the thickness to an air block)"
            )
            .into());
        }
        for st in &p.states {
            if let Some(m) = st.set.get(block) {
                // 置き方（ON/OFF・偏心・傾き）は置いた玉にも当たる
                if m.keys()
                    .any(|k| !matches!(k.as_str(), "on" | "off" | "decenter" | "tilt"))
                {
                    return Err(format!(
                        "ideal lens {block}: state {} changes it, which can't be carried to the lenses",
                        st.name
                    )
                    .into());
                }
            }
        }
        Ok(())
    }

    /// 置くものの焦点距離の範囲: `filter.efl`、省けば理想レンズの焦点距離のまわり
    pub(super) fn efl_range(&self, f: &Filter) -> [Option<f64>; 2] {
        match (f.efl, self.ideal) {
            ([None, None], Some(fi)) => {
                let (a, b) = (fi * (1.0 - IDEAL_SPAN), fi * (1.0 + IDEAL_SPAN));
                [Some(a.min(b)), Some(a.max(b))]
            }
            (r, _) => r,
        }
    }

    /// 所の id が block のブロックの代わりに置くブロックの並び（[`Self::replaces`] のときだけ）。second があれば
    /// 2 枚組で、間の空気は gap
    pub(super) fn blocks(
        &self,
        block: &str,
        first: &SwapPart,
        second: Option<&SwapPart>,
        gap: f64,
    ) -> Vec<Block> {
        let lens = |id: String, c: &SwapPart, place: Place, stop: bool| {
            let mut faces = FaceMods::default();
            faces.stop = stop.then_some(0);
            Block::Lens {
                id,
                source: LensSource::Catalog {
                    vendor: c.vendor.clone(),
                    part: c.part.clone(),
                },
                reversed: c.reversed,
                edge: None,
                at: None,
                place,
                faces,
            }
        };
        let mut out = match second {
            Some(b) => vec![Block::Group {
                id: block.to_string(),
                name: String::new(),
                role: None,
                shift: 0.0,
                blocks: vec![
                    lens(format!("{block}-1"), first, Place::default(), self.stop),
                    Block::Air {
                        id: gap_id(block),
                        t: gap,
                        medium: None,
                    },
                    lens(format!("{block}-2"), b, Place::default(), false),
                ],
                place: self.place.clone(),
                faces: FaceMods::default(),
            }],
            None => vec![lens(
                block.to_string(),
                first,
                self.place.clone(),
                self.stop,
            )],
        };
        if self.after != 0.0 {
            out.push(Block::Air {
                id: String::new(),
                t: self.after,
                medium: None,
            });
        }
        out
    }

    /// 元のブロックを置き換える（理想レンズか 2 枚組）。false なら玉のブロックの品と向きだけを替える
    pub(super) fn replaces(&self, pair: Option<&Pair>) -> bool {
        self.ideal.is_some() || pair.is_some()
    }
}

/// 2 枚組の間の空気の id
pub(super) fn gap_id(block: &str) -> String {
    format!("{block}-gap")
}

/// 2 枚組の間の空気の変数（範囲つき）
pub(super) fn gap_var(block: &str, pr: &Pair) -> VarSpec {
    VarSpec::Full(VarRange {
        name: pair_gap_var(block),
        min: Some(pr.gap_range[0]),
        max: Some(pr.gap_range[1]),
    })
}

/// 2 枚組の設定の検査
pub(super) fn check_pair(block: &str, pr: &Pair) -> lensbench_core::Result<()> {
    let [lo, hi] = pr.gap_range;
    if !(lo.is_finite() && hi.is_finite() && lo <= hi && pr.gap >= lo && pr.gap <= hi) {
        return Err(
            format!("pair of {block}: gap_range must be finite with min ≤ gap ≤ max").into(),
        );
    }
    Ok(())
}

/// 前後を空気とした玉を裏返した行列（[y; n u] の行列 [[A, B], [C, D]] → [[D, B], [C, A]]）
fn flip(m: &[[f64; 2]; 2]) -> [[f64; 2]; 2] {
    [[m[1][1], m[0][1]], [m[1][0], m[0][0]]]
}

/// 玉 a の後ろ（頂点の間 gap の空気）に玉 b を置いた組の近軸の焦点距離
pub(super) fn pair_efl(a: &Candidate, ra: bool, b: &Candidate, rb: bool, gap: f64) -> f64 {
    let ma = if ra { flip(&a.abcd) } else { a.abcd };
    let mb = if rb { flip(&b.abcd) } else { b.abcd };
    // C = Cb (Aa + g Ca) + Db Ca
    let c = mb[1][0] * (ma[0][0] + gap * ma[1][0]) + mb[1][1] * ma[1][0];
    if c == 0.0 {
        f64::INFINITY
    } else {
        -1.0 / c
    }
}

/// 2 枚組を組むときに試す並びの数の上限（候補が多すぎる同じでない組を誤って始めないため）
const MAX_PAIR_TRIALS: usize = 10_000_000;

/// 所の選び方の並び: 1 枚なら候補ごと（flip なら向きの両方）、2 枚組なら合成の焦点距離が efl の範囲に入る組
pub(super) fn picks_of(
    block: &str,
    site: &Site,
    lenses: Vec<Candidate>,
    flip: bool,
    pair: Option<&Pair>,
    efl: &[Option<f64>; 2],
) -> lensbench_core::Result<Vec<Pick>> {
    let r0 = site.reversed;
    let turns: &[bool] = if flip { &[false, true] } else { &[false] };
    let Some(pr) = pair else {
        let mut v = Vec::new();
        for l in lenses {
            for &t in turns {
                v.push(Pick {
                    efl: l.efl,
                    lens: l.clone(),
                    reversed: r0 ^ t,
                    second: None,
                });
            }
        }
        return Ok(v);
    };
    let n = lenses.len();
    let trials = if pr.same { n } else { n.saturating_mul(n) }.saturating_mul(turns.len().pow(2));
    if trials > MAX_PAIR_TRIALS {
        return Err(format!(
            "pair of {block}: too many pairs to try ({trials}, limit {MAX_PAIR_TRIALS}; narrow the filter or use same)"
        )
        .into());
    }
    let mut v = Vec::new();
    for i in 0..n {
        for j in 0..n {
            if pr.same && i != j {
                continue;
            }
            let (a, b) = (&lenses[i], &lenses[j]);
            for &ta in turns {
                for &tb in turns {
                    let (ra, rb) = (r0 ^ ta, r0 ^ tb);
                    let f = pair_efl(a, ra, b, rb, pr.gap);
                    if in_range(f, efl) {
                        v.push(Pick {
                            lens: a.clone(),
                            reversed: ra,
                            second: Some((b.clone(), rb)),
                            efl: f,
                        });
                    }
                }
            }
        }
    }
    Ok(v)
}

/// blocks の中（群・BS の腕も）の id のブロックを new の並びに置き換える。見つからなければ false
pub(super) fn replace_block(blocks: &mut Vec<Block>, id: &str, new: Vec<Block>) -> bool {
    if let Some(k) = blocks.iter().position(|b| b.id() == id) {
        blocks.splice(k..=k, new);
        return true;
    }
    for b in blocks.iter_mut() {
        let kids: Vec<&mut Vec<Block>> = match b {
            Block::Group { blocks, .. } => vec![blocks],
            Block::Splitter { spec, .. } => {
                vec![&mut spec.ports.b, &mut spec.ports.c, &mut spec.ports.d]
            }
            _ => Vec::new(),
        };
        for k in kids {
            if replace_block(k, id, new.clone()) {
                return true;
            }
        }
    }
    false
}

/// 玉のブロック b の中身を品 part にする。面の値の上書き・ソルブは前の玉のものなので外し、置き方・絞り・縁は残す。
/// 玉のブロックでなければ何もしない
pub(super) fn put_part(b: &mut Block, part: &SwapPart) {
    if let Block::Lens {
        source,
        reversed,
        faces,
        ..
    } = b
    {
        *source = LensSource::Catalog {
            vendor: part.vendor.clone(),
            part: part.part.clone(),
        };
        *reversed = part.reversed;
        faces.surface_edits.clear();
        faces.surface_ops.clear();
    }
}

/// 結果の所の玉 l を置くブロックの並び（[`SwapSearch::fitted_project`] と同じ形）で、プロジェクト p のブロック `l.block` の
/// 代わりに置く。理想レンズか、l が 2 枚組（間の空気 `<所>-gap` の厚さは gap）なら新しい並び（理想レンズの面の
/// 厚さは後ろの id の無い空気）、玉のブロックに 1 枚なら中身だけ替えたブロック（[`put_part`]）
pub fn placed_blocks(p: &Project, l: &SwapLens, gap: f64) -> lensbench_core::Result<Vec<Block>> {
    let b = lensbench_project::doc_ops::find_block(&p.blocks, &l.block)
        .ok_or_else(|| format!("no block {}", l.block))?;
    let site = Site::of(b, &l.block)?;
    let first = SwapPart {
        vendor: l.vendor.clone(),
        part: l.part.clone(),
        reversed: l.reversed,
    };
    if site.ideal.is_none() && l.second.is_none() {
        let mut b = b.clone();
        put_part(&mut b, &first);
        return Ok(vec![b]);
    }
    Ok(site.blocks(&l.block, &first, l.second.as_ref(), gap))
}

/// ブロック b が理想レンズ（面のブロックの 1 面だけの、ミラーでない `paraxial`）で、差し替えの所にできるか
pub fn is_ideal_lens(b: &Block) -> bool {
    Site::of(b, "").is_ok_and(|s| s.ideal.is_some())
}

/// 2 枚組の間の空気の変数の名前（`<所>-gap.t`）
pub fn pair_gap_var(block: &str) -> String {
    format!("{}.t", gap_id(block))
}
