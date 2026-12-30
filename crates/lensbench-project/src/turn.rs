//! 復路: 往路を戻る面の並び（鏡の `back`）と、光束の `turn`（玉の面の部分反射で来た道を戻る、[`Beam::turn`]）

use super::*;
use crate::import_turn::FileTurn;
use lensbench_core::surface::Reflect;
use splitter::Level;

/// 前の座標ブレーク（順序 0 で偏心 d・傾き t）で傾けた座標の z に l 進んだ点から、元の座標の z に l 進んだ点へ戻る
/// 座標ブレーク（順序 0 で −t、偏心 (dx2, dy2)、厚さ t2）の値: (dx2, dy2, t2) = l e_z − d − R e_z l（R = Rx Ry Rz）
pub(crate) fn cb_return(place: &Place, l: f64) -> (f64, f64, f64) {
    let [dx, dy] = place.decenter;
    let [x, y, t2] = lensbench_core::place_return::step_back(tilted_axis(place), l);
    (-dx + x, -dy + y, t2)
}

/// 傾けた座標の z の、元の座標での向き R e_z
pub(crate) fn tilted_axis(place: &Place) -> [f64; 3] {
    let [tx, ty, tz] = place.tilt;
    let r: M3 = lensbench_core::math::mm(
        &lensbench_core::math::mm(&rot(0, tx), &rot(1, ty)),
        &rot(2, tz),
    );
    mv(&r, [0.0, 0.0, 1.0])
}

/// 面の並びを逆向きに（厚さは 1 つ前の面のもの、曲率の符号を変える）。最後の面の厚さは 0。面の後の媒質も
/// 1 つ前の面のもの（座標ブレークは媒質なしのまま）で、最後の面の後は往路で並びの前にあった媒質 before。
/// z 軸まわりの回転だけの座標ブレークは逆の回転に、Jones 面の行列は転置にする（相反性: 同じ x・y の基底で
/// 逆向きに通る行列は転置。直線の波長板・偏光子は対称で変わらない）
pub(crate) fn reverse_surfaces(
    v: &[Surface],
    before: &Material,
) -> lensbench_core::Result<Vec<Surface>> {
    let n = v.len();
    // 往路の各面の前の媒質（屈折率・分散のずれ dn・disp・dnd・dvd も媒質と一緒に）
    let mut front = Vec::with_capacity(n);
    let mut cur = (before.clone(), [0.0; 4]);
    for s in v {
        front.push(cur.clone());
        if s.mat != Material::Inherit {
            cur = (s.mat.clone(), [s.dn, s.disp, s.dnd, s.dvd]);
        }
    }
    (0..n)
        .map(|i| {
            let mut s = v[n - 1 - i].clone();
            if s.mat != Material::Inherit {
                let (mat, [dn, disp, dnd, dvd]) = front[n - 1 - i].clone();
                (s.mat, s.dn, s.disp, s.dnd, s.dvd) = (mat, dn, disp, dnd, dvd);
            }
            if let Some((cb, _)) = s.cb_mut() {
                if cb[..4].iter().any(|&x| x != 0.0) {
                    return Err(
                        "a coordinate break with a decenter or a tilt about x or y on the return path (only rotations about z)"
                            .into(),
                    );
                }
                cb[4] = -cb[4];
            }
            if let Some(j) = s.jones_mut() {
                j.swap(2, 4);
                j.swap(3, 5);
            }
            s.flip_z()?;
            s.t = if i + 1 < n { v[n - 2 - i].t } else { 0.0 };
            s.stop = false;
            Ok(s)
        })
        .collect()
}

/// 折り返す面 g の後の座標: 面の前の偏心・傾きがあれば、反射の後で戻す（戻る道の面は往路と同じ座標に並ぶので、
/// 往路の面の後の書き方によらない）。無ければ何もしない
fn turned_after(g: &Surface) -> After {
    if g.before.is_some() {
        After::Reverse
    } else {
        After::None
    }
}

/// 光束の `turn` の展開中の状態（[`Ctx::turn`]）
#[derive(Debug, Default)]
pub(crate) struct TurnState {
    /// 折り返す面（ブロックの id・面の番号・前の折り返しから何回目か）。順に往路・戻る道・往路…で折り返す
    pub(crate) at: Vec<crate::beams::TurnFace>,
    /// 次に折り返すブロックを、その向きで前の折り返しから通った回数
    pub(crate) seen: usize,
    /// 折り返した面（展開した面の並びの番号）と、その面の向こう側の元の媒質と屈折率のずれ [dn, disp]
    pub(crate) turned: Vec<(usize, Material, [f64; 2])>,
    /// 戻る道で玉の前へ出た: 玉のブロックを覚えた後で前のブロックを戻る
    pub(crate) pending: bool,
    /// 戻る道で群の前へ出た: 群の置き方を戻してから群の前のブロックを戻る（群のブロックの展開で）
    pub(crate) exit: bool,
    /// 戻る道で前へ出た群の面の終わり（面の数）。その後に足した群の前のブロックの戻りの面を、群の範囲に入れない
    pub(crate) left: Option<usize>,
    /// カタログの品（取り込み）で折り返す: 品の中の玉のブロック（展開中の品の群の中のアドレス）とその面
    pub(crate) redirect: Option<(*const Block, usize)>,
    /// カタログの品の取り込みで折り返している間: (取り込みの id, 品の中の玉の id)。同じ玉の中の次の折り返しを道でも引く
    pub(crate) alias: Option<(String, String)>,
    /// BS の面で折り返した（並びの最後の折り返し。[`Ctx::bs_turn`]）
    pub(crate) bs: bool,
}

/// 折り返す面（[`Ctx::turn_here`]）: ブロックの面の番号と、取り込みの中のブロック（道 `T/L2` の `T/` の後）
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TurnAt {
    pub(crate) surface: usize,
    pub(crate) inner: Option<String>,
}

impl TurnAt {
    /// 玉のブロックで折り返す面の番号（`inner` は取り込みにだけ書ける）
    pub(crate) fn lens(self, id: &str) -> lensbench_core::Result<usize> {
        match self.inner {
            None => Ok(self.surface),
            Some(x) => Err(format!(
                "turn: block {id} is a lens, so {id}/{x} can't be written (a path is for an import)"
            )
            .into()),
        }
    }
}

/// 光束の `turn` で折り返しながらたどったブロック id の玉の面: (系の面, 玉の面の番号)。偏心・傾きのある玉も
pub(crate) fn parts(map: &[crate::SurfOrigin], id: &str) -> Vec<(usize, usize)> {
    map.iter()
        .enumerate()
        .filter(|(_, o)| o.is_in(id))
        .filter_map(|(j, o)| Some((j, o.part?.0)))
        .collect()
}

impl TurnState {
    /// 展開の終わりに、たどれなかった折り返しの誤り
    pub(crate) fn left_over(&self) -> Option<String> {
        let t = self.next()?;
        let k = self.count();
        let (n, b, q) = (k + 1, &t.block, t.pass);
        if let Some(f) = t.face {
            return Some(format!(
                "turn {n}: BS {b} face {} (pass {q}) is not on the path (a BS face can be turned in only at a cube or a plate BS that the path passes)",
                f.name()
            ));
        }
        let f = t.surface.unwrap_or(0);
        Some(if k == 0 {
            format!("turn: block {} (pass {}) is not on the path", b, q)
        } else if k % 2 == 1 {
            format!(
                "turn {}: block {} surface {} (pass {}) is not on the way back",
                n, b, f, q
            )
        } else {
            format!(
                "turn {}: block {} surface {} (pass {}) is not on the way out",
                n, b, f, q
            )
        })
    }

    pub(crate) fn new(p: &Project) -> TurnState {
        TurnState {
            at: p.turn.clone(),
            ..Default::default()
        }
    }

    /// 折り返した回数（玉の面と BS の面）
    pub(crate) fn count(&self) -> usize {
        self.turned.len() + self.bs as usize
    }

    /// 次に折り返す面
    pub(crate) fn next(&self) -> Option<&crate::beams::TurnFace> {
        self.at.get(self.count())
    }

    /// 次の折り返しが戻る道か（往路で 1 回目、戻る道で 2 回目…）
    fn next_back(&self) -> bool {
        self.count() % 2 == 1
    }
}

impl Ctx<'_, '_> {
    /// 鏡の `back`・`turn` の後: 前のブロックを戻る。BS で A 以外の口へ出たら止まり、並びの初めまで戻れば
    /// BS の分岐なら BS を通り、群の中なら群の前のブロックを戻る
    pub(crate) fn go_back(&mut self, siblings: &[Block], idx: usize) -> lensbench_core::Result<()> {
        if self.kept.measuring > 0 {
            return Err(crate::kept::MIRROR_KEPT.into());
        }
        self.split.stopped = false;
        self.back_seq(siblings, idx, None)?;
        if self.split.stopped {
            return Ok(());
        }
        let levels = self.split.levels.clone();
        self.return_at(&levels)
    }

    /// 戻る道で並び seq の upto より前のブロックを逆の順にたどる。戻る道で折り返す玉（光束の `turn`）があれば
    /// 折り返し、往路で玉を抜けたら seq の続きを往路でたどって経路を終える（stopped・done）。levels は seq を
    /// たどる段（今の段と違うとき: BS の腕から親の並びへ戻ったとき）
    pub(crate) fn back_seq(
        &mut self,
        seq: &[Block],
        upto: usize,
        levels: Option<&[Level]>,
    ) -> lensbench_core::Result<()> {
        for j in (0..upto).rev() {
            let x = &seq[j];
            let Some(at) = self.turn_back_here(x) else {
                self.back_block(x)?;
                if self.split.stopped {
                    return Ok(());
                }
                continue;
            };
            let id = block_id(x).to_string();
            let mut file: Option<FileTurn> = None;
            let (e, place, k) = match x {
                Block::Lens {
                    source,
                    reversed,
                    place,
                    ..
                } => {
                    let mut e = self.lens_element(source)?;
                    if *reversed {
                        e = elements::reverse(&e)?;
                    }
                    e.surfaces.iter_mut().for_each(|s| s.stop = false);
                    (e, place, at.lens(&id)?)
                }
                Block::Import {
                    source: ImportSource::File(f),
                    groups,
                    set,
                    place,
                    ..
                } => {
                    if !groups.is_empty() {
                        return Err(format!(
                            "turn: import {id} has groups, so it can't be turned in"
                        )
                        .into());
                    }
                    let t = self.file_turn(&id, f, set, None)?;
                    let k = t.face(&id, &at)?;
                    // 取り込みの後ろの空気は取り込みの中（玉のブロックでは後ろの空気のブロック）
                    if place.on {
                        self.gap(t.trail());
                    }
                    let e = t.e.clone();
                    file = Some(t);
                    (e, place, k)
                }
                Block::Import { .. } => {
                    return Err(format!(
                    "turn: import {id} is a catalog item, which is turned in only on the way out"
                )
                    .into())
                }
                _ => return Err("turn: only a lens or an import block can be turned in".into()),
            };
            if !place.on {
                return Err("turn: the block is OFF".into());
            }
            let start = self.sf.len();
            let out = self.in_node(x, |c| c.turn_walk(&id, &e, place, false, k, file.as_ref()))?;
            self.mark_flip(e.reversed, start);
            if let Some((t, m)) = file.as_ref().and_then(|t| Some((t, t.inner.as_ref()?))) {
                let src = self.turned_src(t, start);
                self.qualify(&id, m, start, &src);
            }
            self.note(&id, x.faces(), start);
            if !out {
                continue;
            }
            // 往路で玉を抜けた: 並びの続きを往路でたどり、経路を終える（群の中なら群の後へ出られない）
            if levels.is_none() && matches!(self.split.levels.last(), Some(Level::Group(_))) {
                return Err(
                    "turn: going out again from a lens in a group (put the turns outside the group, or turn once in it)"
                        .into(),
                );
            }
            let saved = levels.map(|l| std::mem::replace(&mut self.split.levels, l.to_vec()));
            let mut r = Ok(());
            for (i, y) in seq.iter().enumerate().skip(j + 1) {
                if self.split.done {
                    break;
                }
                r = self.block(y, seq, i);
                if r.is_err() {
                    break;
                }
            }
            if let Some(l) = saved {
                self.split.levels = l;
            }
            r?;
            self.split.done = true;
            self.split.stopped = true;
            return Ok(());
        }
        Ok(())
    }

    /// ブロック b を往路でたどるとき、そこで折り返すならその面（ブロックの面、0 始まり）
    pub(crate) fn turn_here(&mut self, b: &Block) -> Option<TurnAt> {
        if self.turn.next_back() {
            return None;
        }
        self.turn_at(b)
    }

    /// ブロック b を戻る道でたどるとき、そこで折り返すならその面
    fn turn_back_here(&mut self, b: &Block) -> Option<TurnAt> {
        if !self.turn.next_back() {
            return None;
        }
        self.turn_at(b)
    }

    fn turn_at(&mut self, b: &Block) -> Option<TurnAt> {
        // カタログの品の中の玉へ振り替えた折り返し（[`Self::item_turn`]）
        if let Some((ptr, surface)) = self.turn.redirect {
            if std::ptr::eq(ptr, b) {
                self.turn.redirect = None;
                return Some(TurnAt {
                    surface,
                    inner: None,
                });
            }
        }
        // BS の面の折り返しは BS を通るときに数える（[`Self::bs_turn`]）
        if matches!(b, Block::Splitter { .. }) {
            return None;
        }
        let at = self.turn.next()?;
        let surface = at.surface?;
        // 取り込みの中のブロックは道 `取り込み/ブロック` で指す
        let (outer, inner) = match at.block.split_once('/') {
            Some((o, r)) => (o, Some(r.to_string())),
            None => (at.block.as_str(), None),
        };
        if outer.is_empty() || block_id(b) != outer {
            return None;
        }
        let at = TurnAt { surface, inner };
        let pass = self.turn.next()?.pass;
        let k = self.turn.seen;
        self.turn.seen += 1;
        (k == pass).then_some(at)
    }

    /// 折り返した玉 id の中で、次の折り返しがこの向き（back なら戻る道）の今のたどりにあればその面。from は
    /// このたどりで次に通る面（戻る道なら面 from から 0 へ、往路なら from から最後の面へ）。file は取り込みの並び
    /// （面を取り込みの番号・中のブロックへの道で引く）
    fn turn_in_lens(
        &mut self,
        id: &str,
        back: bool,
        from: i64,
        file: Option<&FileTurn>,
    ) -> lensbench_core::Result<Option<usize>> {
        let Some(t) = self.turn.next() else {
            return Ok(None);
        };
        let (outer, inner) = match t.block.split_once('/') {
            Some((o, r)) => (o, Some(r.to_string())),
            None => (t.block.as_str(), None),
        };
        // カタログの品の中の玉は、取り込みの id（`T`・`T/玉`）でも指す
        let alias = self.turn.alias.as_ref().is_some_and(|(imp, lens)| {
            imp == outer && lens == id && inner.as_deref().is_none_or(|x| x == lens)
        });
        if outer != id && !alias {
            return Ok(None);
        }
        let pass = t.pass;
        let Some(surface) = t.surface else {
            return Ok(None);
        };
        let at = TurnAt {
            surface,
            inner: if alias { None } else { inner },
        };
        let surface = match file {
            Some(f) => f.face(id, &at)?,
            None => at.lens(id)?,
        } as i64;
        // 玉の中を続けて通るのは、この向きで 0 回目
        self.turn.seen = 1;
        let reach = if back {
            surface <= from
        } else {
            surface >= from
        };
        Ok((pass == 0 && reach).then(|| {
            self.turn.seen = 0;
            surface as usize
        }))
    }

    /// 面 start から後が、裏返して置いた玉の面なら、その印を付ける（[`SurfOrigin::flip`]）
    pub(crate) fn mark_flip(&mut self, reversed: bool, start: usize) {
        if !reversed || self.map.len() <= start {
            return;
        }
        self.nflip += 1;
        let k = Some(self.nflip);
        self.map[start..].iter_mut().for_each(|o| o.flip = k);
    }

    /// 最後に足した面を、面 n 枚の玉の面 j と覚える（[`SurfOrigin::part`]）
    fn mark_part(&mut self, j: usize, n: usize) {
        if let Some(o) = self.map.last_mut() {
            o.part = Some((j, n));
        }
    }

    /// 玉の面を足し、玉の面の番号を覚える（back なら戻る道）
    fn push_part(&mut self, s: Surface, j: usize, n: usize, back: bool, mirror: bool) {
        if mirror {
            self.push_mirror(s);
        } else {
            self.push(s);
        }
        self.mark_part(j, n);
        if let Some(o) = self.map.last_mut() {
            o.back = back;
        }
    }

    /// 玉 e（往路の面の並び、置き方 place、ブロックの id）を、面の部分反射で折り返しながらたどる。fwd なら往路で
    /// 面 0 から入り面 k で、でなければ戻る道で最後の面から入り面 k で反射する。反射の係数は面の境界（膜込み）の反射
    /// （ゴーストと同じ、反対側の媒質つき）。反射の後、同じ玉の中で次の折り返しがあればそこでも反射する。往路で玉の
    /// 後ろへ抜けたら true、戻る道で前へ抜けたら false（前のブロックを戻るのは呼び手）
    pub(crate) fn turn_walk(
        &mut self,
        id: &str,
        e: &Element,
        place: &Place,
        fwd: bool,
        k: usize,
        file: Option<&FileTurn>,
    ) -> lensbench_core::Result<bool> {
        if self.kept.measuring > 0 {
            return Err("turn: the block is OFF".into());
        }
        let n = e.surfaces.len();
        // 群の中の BS の腕は、戻る道で群の前へ出られない
        if self
            .split
            .levels
            .iter()
            .skip_while(|l| !matches!(l, Level::Group(_)))
            .any(|l| matches!(l, Level::Branch { .. }))
        {
            return Err("turn: a lens in a BS branch inside a group can't be turned in".into());
        }
        if k >= n {
            return Err(format!("turn: surface {k} ({n} surfaces in the block)").into());
        }
        if e.surfaces
            .iter()
            .any(|s| s.is_mirror() || s.is_coord_break())
        {
            return Err(
                "turn: a lens or an import with a mirror or a coordinate break can't be turned in"
                    .into(),
            );
        }
        if place.moved() {
            let again = self
                .turn
                .at
                .get(self.turn.count() + 1)
                .is_some_and(|t| t.block.split('/').next() == Some(id));
            if !fwd || again {
                return Err(
                    "turn: a lens with a decenter or tilt is turned in only once, on the way out"
                        .into(),
                );
            }
            self.turn_lens_moved(e, place, k)?;
            return Ok(false);
        }
        let rev = elements::reverse_folded(e)?.surfaces;
        let first = self.turn.turned.is_empty();
        let (mut fwd, mut from, mut target) = (fwd, if fwd { 0 } else { n as i64 - 1 }, Some(k));
        loop {
            if fwd {
                let end = target.unwrap_or(n);
                for j in from.max(0) as usize..end {
                    let mut s = e.surfaces[j].clone();
                    if !(first && from == 0) {
                        s.stop = false;
                    }
                    self.push_part(s, j, n, false, false);
                }
                let Some(t) = target else {
                    return Ok(true);
                };
                let mut g = e.surfaces[t].clone();
                g.stop &= first && from == 0;
                let after = std::mem::replace(&mut g.mat, Material::Mirror);
                g.reflect = Some(Reflect {
                    mat: after.label(),
                    n: Vec::new(),
                });
                let shift = [std::mem::take(&mut g.dn), std::mem::take(&mut g.disp)];
                g.t = 0.0;
                g.after = turned_after(&g);
                self.push_part(g, t, n, false, true);
                self.turn.turned.push((self.sf.len() - 1, after, shift));
                self.turn.seen = 0;
                if t > 0 {
                    self.gap(e.surfaces[t - 1].t);
                }
                fwd = false;
                from = t as i64 - 1;
                target = self.turn_in_lens(id, true, from, file)?;
            } else {
                let lo = target.map_or(0, |t| t as i64 + 1);
                let mut j = from;
                while j >= lo {
                    let mut s = rev[n - 1 - j as usize].clone();
                    s.stop = false;
                    self.push_part(s, j as usize, n, true, false);
                    j -= 1;
                }
                let Some(t) = target else {
                    return Ok(false);
                };
                let mut g = rev[n - 1 - t].clone();
                g.stop = false;
                let after = std::mem::replace(&mut g.mat, Material::Mirror);
                g.reflect = Some(Reflect {
                    mat: after.label(),
                    n: Vec::new(),
                });
                let shift = [std::mem::take(&mut g.dn), std::mem::take(&mut g.disp)];
                g.t = 0.0;
                g.after = turned_after(&g);
                self.push_part(g, t, n, true, true);
                self.turn.turned.push((self.sf.len() - 1, after, shift));
                self.turn.seen = 0;
                self.gap(e.surfaces[t].t);
                fwd = true;
                from = t as i64 + 1;
                target = self.turn_in_lens(id, false, from, file)?;
                // 往路の続きの折り返しも玉の面の中（1 つ目と同じ誤り）
                if let Some(k) = target.filter(|&k| k >= n) {
                    return Err(format!("turn: surface {k} ({n} surfaces in the block)").into());
                }
            }
        }
    }

    /// 偏心・傾きのある玉 e の面 k で往路から 1 回だけ折り返して来た道を戻る（置き方の座標ブレークで入り、戻りで
    /// 元の軸へ戻す）
    fn turn_lens_moved(
        &mut self,
        e: &Element,
        place: &Place,
        k: usize,
    ) -> lensbench_core::Result<()> {
        let n = e.surfaces.len();
        let [dx, dy] = place.decenter;
        let [tx, ty, tz] = place.tilt;
        self.push(crate::cb([dx, dy, tx, ty, tz], 0, 0.0));
        self.mark_placed();
        for (j, s) in e.surfaces[..k].iter().enumerate() {
            self.push(s.clone());
            self.mark_part(j, n);
        }
        let mut g = e.surfaces[k].clone();
        let after = std::mem::replace(&mut g.mat, Material::Mirror);
        g.reflect = Some(Reflect {
            mat: after.label(),
            n: Vec::new(),
        });
        let shift = [std::mem::take(&mut g.dn), std::mem::take(&mut g.disp)];
        g.t = 0.0;
        g.after = turned_after(&g);
        self.push_mirror(g);
        self.mark_part(k, n);
        self.turn.turned.push((self.sf.len() - 1, after, shift));
        self.turn.seen = 0;
        // 玉の中を面 k−1 … 0 と戻る。最後に戻る面の後ろは玉の外の媒質
        let start = self.sf.len();
        if k > 0 {
            self.gap(e.surfaces[k - 1].t);
            let mut part = Element {
                surfaces: e.surfaces[..k].to_vec(),
                n: e.n.iter().take(k).cloned().collect(),
                ..e.clone()
            };
            if let Some(l) = part.surfaces.last_mut() {
                let out = &e.surfaces[n - 1];
                l.mat = out.mat.clone();
                (l.dn, l.disp, l.dnd, l.dvd) = (out.dn, out.disp, out.dnd, out.dvd);
                l.t = 0.0;
            }
            if e.n.len() == n {
                part.n[k - 1] = e.n[n - 1].clone();
            }
            for (i, mut s) in elements::reverse_folded(&part)?
                .surfaces
                .into_iter()
                .enumerate()
            {
                s.stop = false;
                self.push(s);
                self.mark_part(k - 1 - i, n);
            }
        }
        if let Some(s) = self.sf.last_mut() {
            s.t = 0.0;
        }
        self.put(crate::cb([-dx, -dy, -tx, -ty, -tz], 1, 0.0));
        self.mark_placed();
        for o in &mut self.map[start..] {
            o.back = true;
        }
        Ok(())
    }

    /// 戻る道で玉の前へ出た玉のブロックを覚えた後: 前のブロックを戻る。戻ったまま終われば展開を終える
    pub(crate) fn finish_turn(
        &mut self,
        siblings: &[Block],
        idx: usize,
    ) -> lensbench_core::Result<()> {
        self.turn.pending = false;
        self.split.loose = false;
        if matches!(self.split.levels.last(), Some(Level::Group(_))) {
            // 群の中: 群の中の前のブロックを戻り、群の前へ出たら群のブロックの展開が続きを戻る
            self.split.stopped = false;
            self.back_seq(siblings, idx, None)?;
            self.turn.exit = !self.split.stopped;
        } else {
            self.go_back(siblings, idx)?;
        }
        if self.split.loose {
            return Err("turn: the return path leaves a BS without branches (write the arms as the BS ports b, c and d)".into());
        }
        self.split.stopped = false;
        // 群の前へ出たときは、群のブロックの展開が群の前を戻って経路を終える（ここで終えると、群が BS の腕の中に
        // あるとき BS の後の口の並びをたどらない）
        if !self.turn.exit {
            self.split.done = true;
        }
        Ok(())
    }
}

/// 折り返した面の反射の反対側の媒質の屈折率（波長ごと）を入れる。媒質は元の面の後ろのもので、屈折率のずれ
/// dn・disp（[`TurnState::turned`] の 3 つ目）も元の面のもの
pub(crate) fn fill_turned(
    s: &mut System,
    turned: &[(usize, Material, [f64; 2])],
) -> lensbench_core::Result<()> {
    for (j, mat, [dn, disp]) in turned {
        let j = *j + 1;
        // 折り返す面までの往路だけの系で、元の面の後ろの媒質を解く（ガラスの名前から引いた値があっても置き換える。
        // 名前からはずれ dn・disp・dnd・dvd が入らない）
        let mut rx = s.prescription().clone();
        rx.surfaces.truncate(j + 1);
        rx.surfaces[j].mat = mat.clone();
        (rx.surfaces[j].dn, rx.surfaces[j].disp) = (*dn, *disp);
        rx.surfaces[j].reflect = None;
        rx.surfaces.push(Surface::default());
        // 絞りが折り返しより後ろにあれば、切った系には無い（屈折率には効かないので最初の面に置く）
        if !rx.surfaces.iter().any(|d| d.stop) {
            rx.surfaces[1].stop = true;
        }
        rx.place_returns = Default::default();
        rx.pickups.clear();
        rx.solves.clear();
        rx.units.clear();
        rx.field_type = FieldType::Angle;
        let n = rx.build_raw()?.n(j).to_vec();
        s.edit_raw(|rx| {
            if let Some(r) = rx.surfaces[j].reflect.as_mut() {
                r.n = n;
            }
            Ok(())
        })?;
    }
    Ok(())
}

impl Ctx<'_, '_> {
    /// 往路で偏心・傾きをつけた群 b を置き終えた後: 戻りの座標ブレークの (dx2, dy2, t2, tail) を覚える（復路で群を
    /// 逆にたどるとき同じ点へ戻る、[`Self::back_group_enter`]）。空気で残した群なら、その長さを覚える
    pub(crate) fn note_group_ret(&mut self, b: &Block, place: &Place) {
        self.keep_for_return(b);
        if !(place.on && place.moved()) {
            return;
        }
        if let (Some(s), Some(r)) = (self.sf.last(), self.map.last().and_then(|m| m.ret.as_ref())) {
            let [dx2, dy2, ..] = s.cb();
            let v = [dx2, dy2, r.t2, r.tail.unwrap_or(0.0)];
            self.group_ret.insert(self.block_key(b), v);
        }
    }

    /// 復路で偏心・傾きをつけた群 b に入る: 往路の戻りの座標ブレーク（順序 1、(dx2, dy2)・−t、厚さ t2 + tail）を逆に
    /// たどる。元の軸で t2 + tail 戻り、傾けた座標の中身の終わりへ（順序 0、−(dx2, dy2)・t）。往路では中身の最後の
    /// 厚さ tail を戻りの後へ回したので、中身の終わりの間隔の分を先に引いておく。動かしていない群は None
    pub(crate) fn back_group_enter(
        &mut self,
        b: &Block,
        place: &Place,
    ) -> lensbench_core::Result<Option<(usize, f64)>> {
        if !place.moved() {
            return Ok(None);
        }
        let Some(&[dx2, dy2, t2, tail]) = self.group_ret.get(&self.block_key(b)) else {
            return Err(
                "a decentered or tilted group on the return path that the forward path did not pass"
                    .into(),
            );
        };
        let [tx, ty, tz] = place.tilt;
        self.gap(-(t2 + tail) * self.parity);
        self.put(crate::cb([-dx2, -dy2, tx, ty, tz], 0, 0.0));
        self.mark_placed();
        self.gap(tail * self.parity);
        Ok(Some((self.sf.len() - 1, t2)))
    }

    /// 群の終わりの空気は、復路でも群の入口の座標ブレークの前の厚さに入る（往路で戻りの後へ回した分、
    /// [`Self::back_group_enter`]）。gaps 番目から後ろの空気の名前のうち、入口の座標ブレークを指すものを、その前の面へ
    pub(crate) fn name_tail_before(&mut self, gaps: usize, moved: Option<(usize, f64)>) {
        let Some((start, _)) = moved else { return };
        for g in self.gaps[gaps..].iter_mut().filter(|g| g.1 == start + 1) {
            g.1 = start;
        }
    }

    /// 復路で群の中身を逆にたどった後: 置き方を逆にして群の前の元の軸へ（[`Self::back_group_enter`] の答え moved）
    pub(crate) fn back_group_leave(&mut self, place: &Place, moved: Option<(usize, f64)>) {
        if let Some((start, t2)) = moved {
            let [dx, dy] = place.decenter;
            let [tx, ty, tz] = place.tilt;
            self.put(crate::cb([-dx, -dy, -tx, -ty, -tz], 1, 0.0));
            self.mark_ret(place, self.sf.len() - 1 - start, t2, None);
        }
    }
}

/// 面の範囲 r が、裏返して置いた玉か（偏心・傾きの座標ブレークを除いた面が、ちょうど 1 つの裏返した玉の面すべて。
/// 光束の `turn` で折り返しながらたどった玉は面が何回も並ぶので、どの面も裏返した玉の面ならよい）
pub(crate) fn is_flipped(s: &System, map: &[SurfOrigin], r: &[usize; 2]) -> bool {
    let faces: Vec<usize> = (r[0]..=r[1].min(map.len() - 1))
        .filter(|&j| !s.surfaces[j].is_coord_break())
        .collect();
    let Some(k) = faces.first().and_then(|&j| map[j].flip) else {
        return false;
    };
    let turned = (faces.iter()).all(|&j| map[j].part.is_some() && map[j].flip.is_some());
    turned
        || (faces.iter().all(|&j| map[j].flip == Some(k))
            && map.iter().filter(|o| o.flip == Some(k)).count() == faces.len())
}
