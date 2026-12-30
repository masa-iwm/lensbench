//! 外して空気で残したブロック（`"on": false, "off": "air"`）の長さ。面の上書きで変えた中の厚さも入れ、中の厚さ・空気の名前を
//! 残った間隔に残す（最適化で中の厚さを変えると、ブロックを外した状態の間隔も同じだけ変わる）

use crate::faces::face_sites;
use crate::model::FaceMods;
use crate::{block_id, Block, Ctx, Gap, OffMode, Place, SurfOrigin};
use lensbench_core::System;
use std::collections::HashMap;

/// 光の向きか軸を変える鏡のあるブロックは空気で残せない
pub(crate) const MIRROR_KEPT: &str = "a block with a mirror can't be 'kept as air'";

/// 空気で残したブロック 1 つ
#[derive(Debug, Clone, Default)]
pub(crate) struct Kept {
    /// 長さ（光の進む向き）
    len: f64,
    /// 中の厚さ: (名前 `L:0`・空気の id、厚さ)
    parts: Vec<(String, f64)>,
}

/// 展開の中で、空気で残したブロックを覚える所
#[derive(Debug, Default)]
pub(crate) struct KeptAir {
    /// 中の厚さが入った面（[`Gap`] と同じ形）
    pub(crate) inside: Vec<Gap>,
    /// 最後に空気で残したブロック
    pub(crate) last: Option<Kept>,
    /// 空気で残した BS の名前（[`lensbench_core::system::Prescription::air_splitters`]。長さは中の厚さとつながない）
    pub(crate) splitters: Vec<String>,
    /// 今入れる品の、取り込みのブロックの id と面の上書き・操作（次の [`Ctx::placed`] の中身がその品）
    pub(crate) item: Option<(String, Option<FaceMods>)>,
    /// 長さを測るために中身を入れている、空気で残すブロックの深さ（0 なら測っていない）。中の BS は経路の文字を使わずに
    /// まっすぐ通り、合流は経路を変えず、光束の `turn` は折り返せない
    pub(crate) measuring: usize,
    /// 復路のために覚えたもの（[`Ctx::block_key`] ごと）
    back: HashMap<String, Kept>,
}

impl Ctx<'_, '_> {
    /// 測るために入れた面（sf の start から。先頭の空気の長さは lead、記録は gaps・kept の from から）を、空気で残すブロック id の
    /// 長さにする。面はまだ外さない
    pub(crate) fn measure_kept(
        &mut self,
        id: &str,
        faces: Option<&FaceMods>,
        start: usize,
        lead: f64,
        from: (usize, usize),
    ) -> Kept {
        self.note(id, faces, start);
        let map = &self.map[start..];
        let real: Vec<usize> = (0..map.len())
            .filter(|&j| !self.sf[start + j].is_coord_break())
            .collect();
        let mut t: Vec<f64> = (self.sf[start..].iter())
            .map(|s| s.t * self.parity)
            .collect();
        // 中の置き方の戻りの厚さ t2 は、進む長さに入らない（[`Ctx::placed`]）
        let returns: f64 = (map.iter().filter_map(|o| o.ret.as_ref()))
            .filter(|r| r.tail.is_some())
            .map(|r| r.t2 * self.parity)
            .sum();
        let mut len = self.length_since(start) + lead - returns;
        // 面の上書き・状態のピックアップの厚さ（どちらも系に無いブロックには当たらないので、ここで読む）
        let mut set = |j: Option<&usize>, v: Option<f64>| {
            if let (Some(&j), Some(v)) = (j, v) {
                len += v - t[j];
                t[j] = v;
            }
        };
        let mut sites = Vec::new();
        face_sites(&self.project.blocks, &mut sites);
        for (k, (_, f, _)) in sites.iter().enumerate() {
            let own: Vec<usize> = (real.iter().copied())
                .filter(|&j| map[j].mods.contains(&k))
                .collect();
            for e in f.surface_edits.iter().filter(|e| !e.coordbrk) {
                set(own.get(e.surface), e.set.get("t").and_then(|v| v.as_f64()));
            }
        }
        for p in self.project.picked.iter().filter(|p| p.to.field == "t") {
            let own: Vec<usize> = (real.iter().copied())
                .filter(|&j| map[j].is_in(&p.to.block))
                .collect();
            set(own.get(p.to.surface), p.value.as_f64());
        }
        let mut parts: Vec<(String, f64)> = Vec::new();
        let mut ids: Vec<&str> = Vec::new();
        for b in map.iter().flat_map(|o| &o.blocks) {
            if !ids.contains(&b.as_str()) {
                ids.push(b);
            }
        }
        for b in ids {
            let own: Vec<usize> = (real.iter().copied())
                .filter(|&j| map[j].is_in(b))
                .collect();
            // 最後の面の後の厚さは、後ろのブロックの物
            let inner = own.iter().take(own.len().saturating_sub(1));
            parts.extend(inner.enumerate().map(|(i, &j)| (format!("{b}:{i}"), t[j])));
        }
        let airs = (self.gaps[from.0..].iter())
            .filter(|g| !self.auto_airs.values().any(|n| *n == g.0))
            .chain(&self.kept.inside[from.1..]);
        parts.extend(airs.map(|g| (g.0.clone(), g.3)));
        Kept { len, parts }
    }

    /// カタログの品 item（取り込みのブロックの id と面の上書き）として入れた sf の start からの面に、品の中のブロックへの道
    /// `id/中の id` と、取り込みのブロックを付ける（[`Ctx::qualify_item`]・[`Ctx::note`] と同じ。空気で残す品の面は、その前に外れる）
    pub(crate) fn note_item(&mut self, item: Option<(String, Option<FaceMods>)>, start: usize) {
        let Some((id, faces)) = item else {
            return;
        };
        for o in self.map[start..].iter_mut().filter(|_| !id.is_empty()) {
            let own = o.blocks.iter().filter(|b| !b.contains('/'));
            let paths: Vec<String> = own.map(|b| format!("{id}/{b}")).collect();
            o.blocks.extend(paths);
        }
        self.note(&id, faces.as_ref(), start);
    }

    /// 取り込んだプロジェクト s（取り込みの番号 inst、sf の start から、向き sign）の中で空気で残したブロックの名前を、道 `id/名前` で写す。
    /// 取り込みごと空気で残すなら、中のブロック inner の道も付ける（長さを測るときに要る。面はその後で外す）
    pub(crate) fn keep_inside(
        &mut self,
        id: &str,
        s: &System,
        (inst, start, sign): (usize, usize, f64),
        inner: Option<&[SurfOrigin]>,
    ) {
        if let Some(m) = inner {
            self.qualify_file(id, m, inst, start);
        }
        if !id.is_empty() {
            let inside = s.air_splitters.iter().map(|b| format!("{id}/{b}"));
            self.kept.splitters.extend(inside);
        }
        for n in s.names.iter().filter(|n| n.kept && !id.is_empty()) {
            let j = n.param.index();
            let at = (self.map[start..].iter()).position(|o| o.zmx == Some((inst, j)));
            let (Some(at), Some(rest)) = (at, n.rest) else {
                continue;
            };
            let dir = s.light_sign(n.param);
            let own = dir * s.gap_thickness(j) - rest;
            (self.kept.inside).push((format!("{id}/{}", n.name), start + at + 1, dir * sign, own));
        }
    }

    /// 空気で残したブロックの分だけ間隔を空ける
    pub(crate) fn keep(&mut self, k: Kept) {
        for (name, t) in &k.parts {
            (self.kept.inside).push((name.clone(), self.sf.len(), self.parity, *t));
        }
        self.gap(k.len);
        self.kept.last = Some(k);
    }

    /// 往路で空気で残したブロック b の長さを、復路のために覚える
    pub(crate) fn keep_for_return(&mut self, b: &Block) {
        if let Some(k) = self.kept.last.take() {
            self.kept.back.insert(self.block_key(b), k);
        }
    }

    /// 復路で、空気で残したブロック b の分だけ間隔を空ける。往路で通っていなければ長さ len
    pub(crate) fn keep_back(&mut self, b: &Block, len: f64) {
        match self.kept.back.get(&self.block_key(b)).cloned() {
            Some(k) => self.keep(k),
            None => self.gap(len),
        }
        self.kept.last = None;
    }

    /// 復路で OFF の群 b（中身 blocks、置き方 place）を通る。詰めるなら何も無く、空気で残すなら往路で測った長さを空ける
    /// （往路で通っていなければ、ここで往路と同じように中身を入れて測る）
    pub(crate) fn group_back_off(
        &mut self,
        b: &Block,
        blocks: &[Block],
        place: &Place,
    ) -> lensbench_core::Result<()> {
        if place.off != OffMode::Air {
            return Ok(());
        }
        if let Some(k) = self.kept.back.get(&self.block_key(b)).cloned() {
            self.keep(k);
        } else {
            self.placed(place, (block_id(b), b.faces()), &mut |c: &mut Self| {
                (blocks.iter().enumerate()).try_for_each(|(i, x)| c.block(x, blocks, i))
            })?;
        }
        self.kept.last = None;
        Ok(())
    }
}
