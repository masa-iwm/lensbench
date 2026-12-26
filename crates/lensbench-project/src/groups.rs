//! 群の中から群の外へ続く経路: 戻る光（鏡の `back`、BS の口 A）は群の前のブロックを戻り、合流（`join`）で群の中の BS に入った光は
//! 群の後ろのブロックへ続く。群はブロックをまとめるだけなので、群に入れても入れなくても面の並びは同じになる
use crate::blocks::Ctx;
use crate::splitter::{Level, SplitInfo};
use crate::{Block, ImportSource, Place};
use std::path::PathBuf;
use std::sync::Arc;

/// たどっている群（カタログの品の中身も群として置く）と、その外の並び
#[derive(Clone, Debug)]
pub(crate) struct GroupAt {
    /// 群のある並びと、その中の位置。群の中から外へ出る経路が無い群は写さない（None）
    pub(crate) parent: Option<Arc<Vec<Block>>>,
    pub(crate) idx: usize,
    /// ブロックの木の中での所（外の群・BS の口と、並びの中の位置）
    path: String,
    /// 偏心・傾き・移動が無い
    plain: bool,
    /// 群の中身（カタログの品なら品）の最初の面
    start: usize,
    /// カタログの品の中身なら、品の外の基準のフォルダ
    item_base: Option<PathBuf>,
}

/// 並びの中から外へ経路が出うるか（BS・戻る鏡がある。品の中は開かずに、あるとみなす）
fn may_leave(blocks: &[Block]) -> bool {
    blocks.iter().any(|b| match b {
        Block::Splitter { .. } | Block::Mirror { back: true, .. } => true,
        Block::Import { source, .. } => !matches!(source, ImportSource::File(_)),
        Block::Group { blocks, .. } => may_leave(blocks),
        _ => false,
    })
}

/// levels の内から続く群（内から外へ）と、その段の番号
fn groups_of(levels: &[Level]) -> impl Iterator<Item = (usize, &Arc<GroupAt>)> {
    levels.iter().enumerate().rev().map_while(|(k, l)| match l {
        Level::Group(g) => Some((k, g)),
        Level::Branch { .. } => None,
    })
}

impl Ctx<'_, '_> {
    /// 今の並びの idx 番目のブロックの所（[`GroupAt::path`]）
    fn place_path(&self, idx: usize) -> String {
        match self.split.levels.last() {
            None => format!("/{idx}"),
            Some(Level::Group(g)) => format!("{}/{idx}", g.path),
            Some(Level::Branch { key, port }) => format!("{key}:{port}/{idx}"),
        }
    }

    /// 並び siblings の idx にある群（中身 blocks）に入るときの段
    pub(crate) fn group_level(
        &mut self,
        blocks: &[Block],
        (place, shift): (&Place, f64),
        siblings: &[Block],
        idx: usize,
    ) -> Level {
        let item_base = self.split.item_base.take();
        let parent = may_leave(blocks).then(|| self.copy_list(siblings));
        Level::Group(Arc::new(GroupAt {
            parent,
            idx,
            path: self.place_path(idx),
            plain: place.on && !place.moved() && shift == 0.0,
            start: self.sf.len(),
            item_base,
        }))
    }

    /// 並びの idx のブロックが sf の start から end の手前までに足した面のうち、群の外へ出てたどった面を除いた範囲
    pub(crate) fn own_ranges(&self, idx: usize, start: usize, end: usize) -> Vec<[usize; 2]> {
        if self.split.outside.is_empty() {
            return vec![[start, end]];
        }
        let path = self.place_path(idx);
        let mut out = Vec::new();
        let mut at = start;
        let mut cut: Vec<[usize; 2]> = (self.split.outside.iter())
            .filter(|(p, r)| *p == path && r[0] >= start)
            .map(|(_, r)| *r)
            .collect();
        cut.sort_unstable();
        for [a, b] in cut {
            if a.min(end) > at {
                out.push([at, a.min(end)]);
            }
            at = at.max(b);
        }
        if end > at {
            out.push([at, end]);
        }
        out
    }

    /// 面 start の前の厚さ（最初の面の前なら物体距離に足す分）と、今の光の向き
    pub(crate) fn before(&self, start: usize) -> (f64, f64) {
        let t = match start.checked_sub(1) {
            Some(i) => self.sf[i].t,
            None => self.lead,
        };
        (t, self.parity)
    }

    /// インポート id が sf の start から足した面の前後の長さを、後ろの空気を足す前に覚える（[`Inside`]）。before は足す前の
    /// [`Self::before`]。光束の `turn` で折り返す途中なら、後ろの長さは無い
    pub(crate) fn note_inside(&mut self, id: &str, start: usize, before: (f64, f64)) {
        if id.is_empty() || self.sf.len() <= start {
            return;
        }
        let (t, dir) = before;
        let head = (self.before(start).0 - t) * if start > 0 { dir } else { 1.0 };
        self.map[start].head = Some((id.to_string(), head));
        if self.turn.pending {
            return;
        }
        let (Some(s), Some(o)) = (self.sf.last(), self.map.last_mut()) else {
            return;
        };
        // 置き方の戻りの座標ブレークの厚さのうち、光軸の上の戻りの点までの分は長さに入れない
        let back = (o.ret.as_ref().filter(|r| r.tail.is_some())).map_or(0.0, |r| r.t2);
        o.tail = Some((id.to_string(), (s.t - back) * self.parity));
    }

    /// 並びの idx のブロック b をたどり終えた: 自分の面（[`Self::own_ranges`]）に id を付け、外へ出た範囲の記録を捨てる
    pub(crate) fn note_own(&mut self, b: &Block, idx: usize, start: usize, end: usize) {
        for [s, e] in self.own_ranges(idx, start, end) {
            self.note_to(crate::block_id(b), b.faces(), s, e);
        }
        if !self.split.outside.is_empty() {
            let path = self.place_path(idx);
            self.split.outside.retain(|(p, _)| *p != path);
        }
    }

    /// 戻る光が群 g の初めまで戻った: 群の前のブロックを戻る（outer は群の外の段）
    pub(crate) fn return_from_group(
        &mut self,
        g: &GroupAt,
        outer: &[Level],
    ) -> lensbench_core::Result<()> {
        let Some(parent) = g.parent.clone() else {
            return Err("the return path can't leave the group (internal error)".into());
        };
        if !g.plain {
            // 鏡のある群は動かせない（往路の群の展開と同じ誤り）
            return Err("a decentered, tilted or moved group can't hold a mirror that sends the light back out of it (tilt the mirror itself and set shift to 0)".into());
        }
        let start = self.sf.len();
        // 品の外のブロックは、品の外の基準のフォルダ・読んでいる品で引く
        let inside = g.item_base.clone().map(|b| {
            (
                std::mem::replace(&mut self.base, b),
                self.loading.pop(),
                self.item_at.pop(),
            )
        });
        let r = self.back_seq(&parent, g.idx, Some(outer)).and_then(|()| {
            if self.split.stopped {
                return Ok(());
            }
            self.return_at(outer)
        });
        if let Some((base, loading, at)) = inside {
            self.base = base;
            self.loading.extend(loading);
            self.item_at.extend(at);
        }
        r?;
        let end = self.sf.len();
        self.split.outside.push((g.path.clone(), [start, end]));
        Ok(())
    }

    /// 合流で BS（info、鍵 key）に入り、口 out へ出た後: 口の先をたどる。分岐の無い BS は 1 回目に出た口なら、BS の後の
    /// ブロックへ、群の中ならその後に群の後ろのブロックへ続く。sf の start からの面に、BS を入れた群を付ける
    pub(crate) fn join_onward(
        &mut self,
        key: &str,
        info: &SplitInfo,
        out: usize,
        start: usize,
    ) -> lensbench_core::Result<()> {
        let outer = std::mem::replace(&mut self.split.levels, info.plevels.clone());
        let r = self.join_walk(key, info, out, start);
        self.split.levels = outer;
        r?;
        // 合流のある群のうち、BS の無い群の面ではない
        let end = self.sf.len();
        for l in &self.split.levels {
            let Level::Group(g) = l else { continue };
            let holds = |q: &Level| matches!(q, Level::Group(x) if x.path == g.path);
            if !info.plevels.iter().any(holds) {
                self.split.outside.push((g.path.clone(), [start, end]));
            }
        }
        Ok(())
    }

    fn join_walk(
        &mut self,
        key: &str,
        info: &SplitInfo,
        out: usize,
        start: usize,
    ) -> lensbench_core::Result<()> {
        let mut on = false;
        if !info.spec.branch(out).is_empty() {
            self.traverse_branch(key, out)?;
        } else if !info.spec.has_branches() && out == info.fwd {
            on = true;
            self.walk_from(&info.parent, info.pidx + 1)?;
        }
        // 群の中の、BS の後ろのブロック（空気は面を持たない）を通らずに終わったか
        let has_faces = |v: &[Block]| v.iter().any(|b| !matches!(b, Block::Air { .. }));
        let mut left = !on && !self.split.done && has_faces(&info.parent[info.pidx + 1..]);
        for (n, (k, g)) in groups_of(&info.plevels).enumerate() {
            let Some(parent) = &g.parent else {
                return Err("a join can't leave the group (internal error)".into());
            };
            self.tag_joined(&parent[g.idx], info.skipped[n], start, !left)?;
            self.split.levels.truncate(k);
            if !on {
                left |= !self.split.done && has_faces(&parent[g.idx + 1..]);
                continue;
            }
            let more = groups_of(&info.plevels[..=k])
                .any(|(_, q)| q.parent.as_ref().is_some_and(|p| q.idx + 1 < p.len()));
            if more && (!g.plain || g.item_base.is_some()) {
                return Err(format!(
                    "join to {}: the light can't go on to the blocks after a decentered, tilted or moved group or a catalog item (put the BS outside the group)",
                    info.id
                )
                .into());
            }
            self.walk_from(parent, g.idx + 1)?;
        }
        Ok(())
    }

    /// 並び v の from から後ろを往路でたどる
    fn walk_from(&mut self, v: &[Block], from: usize) -> lensbench_core::Result<()> {
        for (i, x) in v.iter().enumerate().skip(from) {
            if self.split.done {
                break;
            }
            self.block(x, v, i)?;
        }
        Ok(())
    }

    /// 合流で途中から入った群 b の面（sf の start から）に群を付ける。skipped は群の初めから合流の先の BS までの面の数、
    /// whole は群の終わりまで通ったか。群の一部だけを通るときは群の面の番号が合わないので、保持する素子としてだけ付ける
    /// （[`crate::SurfOrigin::joined`]）
    fn tag_joined(
        &mut self,
        b: &Block,
        skipped: usize,
        start: usize,
        whole: bool,
    ) -> lensbench_core::Result<()> {
        let id = crate::block_id(b);
        // この経路で通った面の、群の初めからの番号
        let v = self.sf[start..].iter().filter(|s| !s.is_coord_break());
        let passed = skipped..if whole {
            usize::MAX
        } else {
            skipped + v.count()
        };
        // 群の面を変えるもの。通らない面だけなら、この経路で当てるものは無い
        let hits = b.faces().is_some_and(|f| {
            let ops = f.surface_ops.iter().any(|op| {
                !matches!(op.clone().target_mut(),
                    crate::edit_spec::BlockRef::Sys(crate::Ref::Index(i)) if !passed.contains(i))
            });
            ops || f.surface_edits.iter().any(|e| passed.contains(&e.surface))
                || f.stop.is_some_and(|i| passed.contains(&i))
        });
        if skipped == 0 && (whole || hits) {
            self.note(id, b.faces(), start);
            return Ok(());
        }
        if hits {
            return Err(format!(
                "block {id}: a join enters the group in the middle, so surface_edits, surface_ops and stop of the group can't be used for the surfaces after the BS (write them in the blocks inside)"
            )
            .into());
        }
        if !id.is_empty() {
            for o in &mut self.map[start..] {
                if !o.joined.iter().any(|q| q == id) {
                    o.joined.push(id.to_string());
                }
            }
        }
        Ok(())
    }

    /// 今の位置までの、外の群ごと（内から外へ）の面の数（座標ブレークを除く。[`SplitInfo::skipped`]）
    pub(crate) fn skipped_faces(&self) -> Vec<usize> {
        groups_of(&self.split.levels)
            .map(|(_, g)| {
                let v = &self.sf[g.start.min(self.sf.len())..];
                v.iter().filter(|s| !s.is_coord_break()).count()
            })
            .collect()
    }

    /// 外の群の並びのブロックの木の位置を out に写す（ほかの展開の合流で使う）
    pub(crate) fn copy_group_nodes(
        &self,
        out: &mut std::collections::HashMap<usize, crate::expand::NodePath>,
    ) {
        for (_, g) in groups_of(&self.split.levels) {
            if let Some(p) = &g.parent {
                self.copy_nodes(p, out);
            }
        }
    }
}

/// インポートの中にある前後の長さ [mm]（光の進む向き）。前後の空気のブロック・群の移動は入らず、文書のブロックからは
/// 分からない
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize)]
pub struct Inside {
    /// 最初の面の前（カタログの品の並びの先頭の空気など）
    #[serde(skip_serializing_if = "crate::catalog::is_zero_f64")]
    pub head: f64,
    /// 最後の面の後ろ
    #[serde(skip_serializing_if = "crate::catalog::is_zero_f64")]
    pub tail: f64,
}

/// 展開した系の面 map の、インポート id の中にある前後の長さ（無ければ 0。[`Ctx::note_inside`]）
pub(crate) fn inside_of(map: &[crate::SurfOrigin], id: &str) -> Inside {
    let of = |f: fn(&crate::SurfOrigin) -> &Option<(String, f64)>| {
        let hit = |o| f(o).as_ref().filter(|x| x.0 == id).map(|x| x.1);
        map.iter().find_map(hit).unwrap_or(0.0)
    };
    Inside {
        head: of(|o| &o.head),
        tail: of(|o| &o.tail),
    }
}
