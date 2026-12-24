//! 光束の `turn` で取り込み（`import`）の面で折り返す: 取り込んだ範囲を 1 つの玉の並びにし（[`FileTurn`]）、カタログの品は
//! 中の玉へ振り替える。取り込んだプロジェクトの中のブロックへの道 `T/L2` を展開の面の出どころに足す

use super::*;
use crate::turn::TurnAt;

/// 光束の `turn` で折り返す、ファイルの取り込み（.zmx・系ファイル・プロジェクト）の面の並び（[`Ctx::file_turn`]）
pub(crate) struct FileTurn {
    /// 取り込んだ範囲の面を 1 つの玉の並びにしたもの。要素の間の空気は前の面の厚さ、最後の面の厚さは取り込みの後ろの空気
    pub(crate) e: Element,
    /// 面ごとの、取り込んだ系の面番号
    pub(crate) from: Vec<usize>,
    /// 取り込んだのがプロジェクトなら、その展開の面ごとの出どころ（中のブロックの id で面を引く）
    pub(crate) inner: Option<Vec<SurfOrigin>>,
}

impl FileTurn {
    /// 取り込んだ範囲の要素 keep（要素とその後ろの空気）から
    pub(crate) fn new(keep: &[Element], inner: Option<Vec<SurfOrigin>>) -> FileTurn {
        let mut v: Vec<Surface> = Vec::new();
        let mut from = Vec::new();
        for e in keep {
            if e.kind == Kind::Air {
                if let Some(s) = v.last_mut() {
                    s.t += e.t;
                }
                continue;
            }
            for (i, s) in e.surfaces.iter().enumerate() {
                v.push(s.clone());
                from.push(e.from + i);
            }
        }
        FileTurn {
            e: Element {
                kind: Kind::Lens,
                from: from.first().copied().unwrap_or(0),
                surfaces: v,
                n: Vec::new(),
                um: Vec::new(),
                t: 0.0,
                reversed: false,
            },
            from,
            inner,
        }
    }

    /// 往路の向きが sign の所に置く並び（逆なら面の前後の傾きを映す。[`Ctx::element_from`] と同じ。形と厚さは
    /// 面を足すときに直す）
    pub(crate) fn placed(mut self, sign: f64) -> FileTurn {
        if sign < 0.0 {
            self.e.surfaces.iter_mut().for_each(Surface::mirror_tilts);
        }
        self
    }

    /// 取り込みの後ろの空気（最後の面の厚さ）
    pub(crate) fn trail(&self) -> f64 {
        self.e.surfaces.last().map_or(0.0, |s| s.t)
    }

    /// 取り込み id で折り返す面 at の、並びの中の番号。道の後ろ（`inner`）は取り込んだプロジェクトの中のブロック（入れ子の
    /// 取り込みの中は更に道）で、面はそのブロックの往路の面の番号（座標ブレークを除く）
    pub(crate) fn face(&self, id: &str, at: &TurnAt) -> lensbench_core::Result<usize> {
        let n = self.e.surfaces.len();
        let Some(x) = &at.inner else {
            return Ok(at.surface);
        };
        let Some(map) = &self.inner else {
            return Err(format!(
                "turn: import {id} is a .zmx or a system file, so {id}/{x} can't be written (number the surface in the import)"
            )
            .into());
        };
        let mine: Vec<usize> = (0..n)
            .filter(|&j| {
                map.get(self.from[j]).is_some_and(|o| {
                    o.blocks.iter().any(|b| b == x)
                        && o.face
                            .as_ref()
                            .is_some_and(|f| !f.cb && !f.back && f.pass == 0)
                })
            })
            .collect();
        if mine.is_empty() {
            return Err(
                format!("turn: import {id} has no block {x} in the imported surfaces").into(),
            );
        }
        mine.get(at.surface).copied().ok_or_else(|| {
            format!(
                "turn: block {id}/{x} surface {} ({} surfaces)",
                at.surface,
                mine.len()
            )
            .into()
        })
    }
}

/// 取り込んだ .zmx の要素 els のうち、面 a〜z に始まる要素とその直後の空気（範囲の外の要素の後の空気は除く）。
/// 座標の戻りは値だけにする（戻り先の面の番号は取り込んだ系のもの。つながりは [`crate::zmx_links::carry_coord_returns`]）
pub(crate) fn kept(els: Vec<Element>, a: usize, z: usize) -> Vec<Element> {
    let mut keep = Vec::new();
    let mut last_in = false;
    for mut e in els {
        e.surfaces.iter_mut().for_each(|d| d.coord_return = None);
        if e.kind == Kind::Air {
            if last_in {
                keep.push(e);
            }
        } else {
            last_in = e.from >= a && e.from <= z;
            if last_in {
                keep.push(e);
            }
        }
    }
    keep
}

impl Ctx<'_, '_> {
    /// ファイルの取り込み id（f）の面の並び（光束の `turn`・戻る道）。stop はブロックの `stop: i`（.zmx の絞りは使わない）
    pub(crate) fn file_turn(
        &mut self,
        id: &str,
        f: &ImportFile,
        set: &std::collections::BTreeMap<String, serde_json::Map<String, serde_json::Value>>,
        stop: Option<usize>,
    ) -> lensbench_core::Result<FileTurn> {
        let (s, inner) = self.load_file(
            &f.path,
            f.config,
            (f.state.as_deref(), f.beam_path.as_deref()),
            set,
            self.picked_inside(id),
        )?;
        let (a, z) = (f.from.unwrap_or(1), f.to.unwrap_or(s.image() - 1));
        let mut keep = kept(elements::split_any(&s), a, z);
        let faces: Vec<usize> = (a..=z.min(s.image() - 1))
            .filter(|&j| !s.surfaces[j].is_coord_break())
            .collect();
        let stop_at = stop.and_then(|i| faces.get(i).copied());
        for e in &mut keep {
            let from = e.from;
            for (k, d) in e.surfaces.iter_mut().enumerate() {
                d.stop = Some(from + k) == stop_at;
            }
        }
        Ok(FileTurn::new(&keep, inner))
    }

    /// 光束の `turn` で、取り込み id（ファイル）の面 at で往路から折り返す。往路でたどった面には取り込んだ .zmx の
    /// 面番号を付ける（.zmx のピックアップ・ソルブを付け替える。同じ面の 2 回目からは往復のピックアップでつなぐ）
    pub(crate) fn turn_file(
        &mut self,
        id: &str,
        t: &FileTurn,
        place: &Place,
        at: &TurnAt,
        inst: usize,
    ) -> lensbench_core::Result<()> {
        if !place.on {
            return Err("turn: the block is OFF".into());
        }
        let k = t.face(id, at)?;
        self.zpicks[inst].sign = self.parity;
        let start = self.sf.len();
        let out = self.turn_walk(id, &t.e, place, true, k, Some(t))?;
        let mut seen = std::collections::HashSet::new();
        for o in &mut self.map[start..] {
            if o.back {
                continue;
            }
            let Some((j, _)) = o.part else {
                continue;
            };
            if seen.insert(j) {
                o.zmx = Some((inst, t.from[j]));
            }
        }
        if let Some(m) = &t.inner {
            let src = self.turned_src(t, start);
            self.qualify(id, m, start, &src);
        }
        if !out {
            self.turn.pending = true;
        }
        Ok(())
    }

    /// カタログの品の取り込み id（品の群 g）で往路から折り返す面 at を、品の中の玉のブロックとその面に振り替える。
    /// 品は玉 1 つ（と空気）だけ: 品の面はブロックの木に無いので、品の中の面は品の面の並びの番号で往復をつなぐ
    /// （[`crate::twins`]）。玉が 2 つ以上の品で折り返すと、別の玉の面を同じ面とみなしてしまう。道の後ろ（`inner`）は
    /// 品の中の玉の id、無ければ玉の面の番号
    pub(crate) fn item_turn(
        &mut self,
        id: &str,
        g: &Block,
        at: &TurnAt,
    ) -> lensbench_core::Result<()> {
        fn flat<'x>(v: &'x [Block], out: &mut Vec<&'x Block>) {
            for b in v {
                match b {
                    Block::Group { blocks, .. } => flat(blocks, out),
                    Block::Air { .. } => {}
                    _ => out.push(b),
                }
            }
        }
        let Block::Group { blocks, .. } = g else {
            unreachable!()
        };
        let mut all = Vec::new();
        flat(blocks, &mut all);
        let [lens @ Block::Lens { .. }] = all[..] else {
            return Err(format!(
                "turn: import {id} is a catalog item with blocks other than one lens and air, which can't be turned in"
            )
            .into());
        };
        if let Some(x) = at.inner.as_ref().filter(|x| *x != block_id(lens)) {
            return Err(format!("turn: import {id} has no lens {x}").into());
        }
        let hit = (lens, at.surface);
        self.turn.alias = Some((id.to_string(), block_id(lens).to_string()));
        self.turn.redirect = Some((hit.0 as *const Block, hit.1));
        Ok(())
    }
}

impl Ctx<'_, '_> {
    /// 取り込み id で足した面（展開した面 start から）に、取り込んだプロジェクトの中のブロックへの道 `id/中の id` を足す
    /// （[`SurfOrigin::blocks`]。入れ子の取り込みの道 `id/A/L2` も中の展開から引き継ぐ）。src[k] は面 start + k の、
    /// 取り込んだ系での面番号（無ければ道を足さない）。道は光束の `turn` と面の参照が同じ範囲の引き方で使う
    pub(crate) fn qualify(
        &mut self,
        id: &str,
        inner: &[SurfOrigin],
        start: usize,
        src: &[Option<usize>],
    ) {
        let from = src.iter().flatten().min().map_or(0, |m| *m);
        for (o, m) in self.map[start..].iter_mut().zip(src) {
            let Some(q) = m.and_then(|m| inner.get(m)) else {
                continue;
            };
            for b in q.blocks.iter().filter(|_| !id.is_empty()) {
                let p = format!("{id}/{b}");
                if !o.blocks.contains(&p) {
                    o.blocks.push(p);
                }
            }
            o.edit.inherit(id, q, inner, from);
        }
    }

    /// ファイルの取り込み（番号 inst、中身 inner）で sf の start から足した面に、中のブロックへの道を足す（[`Ctx::qualify`]）
    pub(crate) fn qualify_file(
        &mut self,
        id: &str,
        inner: &[SurfOrigin],
        inst: usize,
        start: usize,
    ) {
        let src: Vec<Option<usize>> = (self.map[start..].iter())
            .map(|o| o.zmx.filter(|z| z.0 == inst).map(|z| z.1))
            .collect();
        self.qualify(id, inner, start, &src);
    }

    /// カタログの品の枠を足し、品の面（範囲 own）に番号を付ける
    pub(crate) fn add_item_frame(&mut self, name: String, f: MechSpec, own: &[[usize; 2]]) {
        let k = self.frames.len();
        self.frames.push((name, f));
        for &[s, e] in own {
            self.map[s..e].iter_mut().for_each(|o| o.frame = Some(k));
        }
    }

    /// カタログの品の取り込み id で足した面（範囲 own。品の外へ出てたどった面は除く）に、品の中のブロックへの道 `id/中の id`
    /// を足す。g は品の中身
    pub(crate) fn qualify_item(&mut self, id: &str, g: &Block, own: &[[usize; 2]]) {
        fn turns(b: &Block) -> bool {
            matches!(b, Block::Splitter { .. } | Block::Mirror { back: true, .. })
                || crate::model::kids(b).into_iter().flatten().any(turns)
        }
        let made = || own.iter().flat_map(|&[s, e]| s..e);
        if turns(g) || made().any(|j| self.map[j].edit.turns) {
            made().for_each(|j| self.map[j].edit.turns = true);
        }
        if id.is_empty() {
            return;
        }
        for j in made() {
            let o = &mut self.map[j];
            let inner: Vec<String> = o
                .blocks
                .iter()
                .take_while(|b| *b != id)
                .filter(|b| !b.contains('/'))
                .map(|b| format!("{id}/{b}"))
                .collect();
            for p in inner {
                if !o.blocks.contains(&p) {
                    o.blocks.push(p);
                }
            }
        }
    }

    /// 光束の `turn` で取り込みの並び t をたどった面（start から）の、取り込んだ系での面番号
    pub(crate) fn turned_src(&self, t: &FileTurn, start: usize) -> Vec<Option<usize>> {
        self.map[start..]
            .iter()
            .map(|o| o.part.map(|(j, _)| t.from[j]))
            .collect()
    }
}

impl Ctx<'_, '_> {
    /// 鏡の `back`・光束の `turn` の戻る道で、ファイルの取り込みのブロック b（出どころ f、`stop: i`）を逆にたどる
    pub(crate) fn back_file(
        &mut self,
        b: &Block,
        f: &ImportFile,
        groups: &[crate::model::ZmxGroup],
        place: &Place,
        stop: Option<usize>,
    ) -> lensbench_core::Result<()> {
        if !groups.is_empty() {
            return Err("an import with groups on the return path is not supported".into());
        }
        let set = match b {
            Block::Import { set, .. } => set,
            _ => unreachable!("an import"),
        };
        // 復路の向きは往路の逆
        let t = (self.file_turn(block_id(b), f, set, stop)?).placed(-self.parity);
        let (trail, len) = (t.trail(), t.e.length());
        if !place.on {
            if place.off == OffMode::Air {
                self.keep_back(b, len);
            }
            return Ok(());
        }
        if place.moved() {
            return Err("a decentered or tilted import on the return path is not supported".into());
        }
        let mut r = elements::reverse_folded(&t.e)?;
        r.surfaces.iter_mut().for_each(|s| s.stop = false);
        self.gap(trail);
        let start = self.sf.len();
        self.back_placed(place, len - trail, &r.surfaces)?;
        if let Some(m) = &t.inner {
            // 戻る道は並びの逆の順
            let src: Vec<Option<usize>> = t.from.iter().rev().map(|&j| Some(j)).collect();
            self.qualify(block_id(b), m, start, &src);
        }
        Ok(())
    }
}
