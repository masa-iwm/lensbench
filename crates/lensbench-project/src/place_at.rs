//! 玉・鏡・機構部品を大域の座標に置く（`at`、[`crate::At`]）。BS の `at` と同じく、大域の座標は最初のブロックの頂点が
//! 原点で、z が最初の光軸の向き

use crate::splitter::Y180;
use crate::{cb, cb_return, At, Ctx, OffMode, Place};
use lensbench_core::math::{add, dot, mm, mv, scale, sub, transpose, xyz_angles, M3, V3};
use lensbench_core::surface::{After, Surface};
use lensbench_core::System;

/// 前に来た光軸と鏡の軸がなす角の余弦の下限（光が鏡へ向かうか）
const HEAD_INTO_MIN: f64 = 1e-6;

/// 2 つの座標の z 軸が同じ直線の上にあり、向きも同じか
fn same_axis(a: &(V3, M3), b: &(V3, M3)) -> bool {
    let z = |r: &M3| mv(r, [0.0, 0.0, 1.0]);
    let (za, zb, d) = (z(&a.1), z(&b.1), sub(b.0, a.0));
    let off = sub(d, scale(za, dot(d, za)));
    dot(za, zb) > 1.0 - 1e-12 && dot(off, off).sqrt() < 1e-9 * (1.0 + dot(d, d).sqrt())
}

impl Ctx<'_, '_> {
    /// 偏心・傾きをつけて body（ブロック id の中身。面の上書き・操作 faces）を入れる。戻りの座標ブレークで元の軸の、長さ L だけ進んだ点へ戻す
    pub(crate) fn placed(
        &mut self,
        place: &Place,
        (id, faces): (&str, Option<&crate::model::FaceMods>),
        body: &mut dyn FnMut(&mut Self) -> lensbench_core::Result<()>,
    ) -> lensbench_core::Result<()> {
        self.kept.last = None;
        let item = self.kept.item.take();
        if !place.on {
            if place.off == OffMode::Air {
                // 長さを測るため一度入れて、空気に置き換える
                // 中身が足した面の範囲・記録は全部巻き戻す（残すと後ろの別のブロックの面を指す）
                let start = self.sf.len();
                let (p0, n0, lead0) = (self.parity, self.nstop, self.lead);
                let lens = (self.noted.len(), self.gaps.len(), self.zpicks.len());
                let nkept = self.kept.inside.len();
                // 中身の先頭の空気は、前の面の厚さに入る
                let t0 = self.sf.last().map(|s| s.t);
                let before = self.current_frame();
                // 長さは、光が前（z の正）へ進む向きで測る（逆向きに置いた BS は、中の厚さの符号が進む長さと違う）
                self.parity = 1.0;
                self.moved_in += 1;
                self.kept.measuring += 1;
                let r = body(self);
                self.kept.measuring -= 1;
                self.moved_in -= 1;
                r?;
                if self.parity != 1.0
                    || self.has_mirror_since(start) && !same_axis(&before, &self.current_frame())
                {
                    return Err(crate::kept::MIRROR_KEPT.into());
                }
                self.note_item(item, start);
                let mut head = self.lead - lead0;
                if let (Some(t0), Some(s)) = (t0, self.sf[..start].last_mut()) {
                    head += s.t - t0;
                    s.t = t0;
                }
                let kept = self.measure_kept(id, faces, start, head, (lens.1, nkept));
                self.sf.truncate(start);
                self.map.truncate(start);
                self.noted.truncate(lens.0);
                self.gaps.truncate(lens.1);
                self.kept.inside.truncate(nkept);
                self.zpicks.truncate(lens.2);
                self.nstop = n0;
                self.lead = lead0;
                self.parity = p0;
                self.keep(kept);
            }
            return Ok(());
        }
        if !place.moved() {
            return body(self);
        }
        let [dx, dy] = place.decenter;
        let [tx, ty, tz] = place.tilt;
        self.push(cb([dx, dy, tx, ty, tz], 0, 0.0));
        self.mark_placed();
        let start = self.sf.len();
        let (gaps, nkept) = (self.gaps.len(), self.kept.inside.len());
        let p0 = self.parity;
        self.moved_in += 1;
        let r = body(self);
        self.moved_in -= 1;
        r?;
        // 光束の turn で戻る道が群の前へ出た: 置き方は群のブロックの展開が戻す
        if self.turn.exit {
            return Ok(());
        }
        if self.parity != p0 {
            return Err(
                "a mirror can't go in a decentered or tilted block (tilt the mirror itself)".into(),
            );
        }
        // 中身の最後の面の厚さを戻りの後へ回す。中身の最後が置き方の戻りの座標ブレーク（入れ子の群・偏心した玉）なら、
        // その戻りの厚さ t2 は傾けた座標の中の動きなので残し、後ろの空気だけを回す
        let keep = (self.sf.len() > start)
            .then(|| self.map.last().and_then(|m| m.ret.as_ref()))
            .flatten()
            .filter(|r| r.tail.is_some())
            .map(|r| r.t2)
            .unwrap_or(0.0);
        let tail = self.sf.last().map(|s| s.t).unwrap_or(0.0) - keep;
        if let Some(s) = self.sf.last_mut() {
            s.t = keep;
        }
        // 後ろへ回した空気は、名前も戻りの面の厚さを指す（空気で残した要素の中の名前も）
        let last = self.sf.len();
        let moved = self.gaps[gaps..].iter_mut();
        for g in (moved.chain(&mut self.kept.inside[nkept..])).filter(|g| g.1 == last) {
            g.1 = last + 1;
        }
        // 今の座標の z で。中身の先頭の空気（置き方の座標ブレークの厚さ）も傾けた座標で進む。中の置き方は戻りの
        // 厚さ t2 の分だけ厚さの和より z が短い（戻りの点は傾けた座標で進んだ長さの所）
        let inner: f64 = self.map[start..]
            .iter()
            .filter_map(|m| m.ret.as_ref().filter(|r| r.tail.is_some()))
            .map(|r| r.t2)
            .sum();
        let l: f64 = self.sf[start - 1..].iter().map(|s| s.t).sum::<f64>() - inner;
        let (dx2, dy2, t2) = cb_return(place, l);
        // 戻りの座標ブレークの x・y の偏心は傾きを戻したあとの（元の）座標で
        self.put(cb([dx2, dy2, -tx, -ty, -tz], 1, t2 + tail));
        self.mark_ret(place, self.sf.len() - start, t2, Some(tail));
        Ok(())
    }

    /// 大域の座標の軸 (o, r)（光の進む向きが z）へ座標ブレークで移す。足した面は置き方の面にする
    fn go_frame(&mut self, o: V3, r: M3) {
        let n = self.sf.len();
        let r = if self.parity < 0.0 { mm(&r, &Y180) } else { r };
        self.goto(o, r);
        for m in &mut self.map[n..] {
            m.placed = true;
        }
    }

    /// 玉を大域の座標 at に置く: 玉の最初の面の頂点・軸へ移す（後ろのブロックは玉の軸の上に続く）
    pub(crate) fn lens_at(&mut self, at: &At, place: &Place) -> lensbench_core::Result<()> {
        if place.moved() {
            return Err("at can't be used with decenter or tilt".into());
        }
        if self.moved_in > 0 {
            return Err(
                "a lens placed in global coordinates (at) can't be inside a decentered or tilted block, or one kept as air".into(),
            );
        }
        let (o, r) = at.frame();
        self.go_frame(o, r);
        Ok(())
    }

    /// 鏡の面 m を大域の座標 at に置く: 鏡の頂点・軸へ移して鏡を足し、後ろの軸を、来た軸を鏡で反射した軸にする
    /// （来た軸の x・y を鏡の面で写し、z は反射した光の向きの逆。光は反転した向きで進む）。moved は鏡に折り曲げ・
    /// 軸外・戻り・偏心・傾きのどれかがあるか（at とは一緒に書けない）
    pub(crate) fn mirror_at(
        &mut self,
        at: &At,
        mut m: Surface,
        moved: bool,
    ) -> lensbench_core::Result<()> {
        if moved {
            return Err(
                "a mirror placed in global coordinates (at) can't have fold, off_axis, back, decenter or tilt".into(),
            );
        }
        if m.before.is_some() || m.after != After::None {
            return Err("a mirror placed in global coordinates (at) can't have before or after on its surface".into());
        }
        let (o, f) = at.frame();
        let (_, r) = self.current_frame();
        let dir = scale(mv(&r, [0.0, 0.0, 1.0]), self.parity);
        let n = mv(&f, [0.0, 0.0, 1.0]);
        if dot(dir, n) <= HEAD_INTO_MIN {
            return Err(
                "the beam doesn't head into the mirror placed in global coordinates (at)".into(),
            );
        }
        self.go_frame(o, f);
        if self.parity < 0.0 {
            self.flip(&mut m);
        }
        self.put(m);
        self.parity = -self.parity;
        // 鏡の面での鏡映 H = I − 2nnᵀ。後ろの軸は H·R·diag(1, 1, −1)（行列式 1）
        let mut out = r;
        for c in 0..3 {
            let col = [r[0][c], r[1][c], r[2][c]];
            let k = 2.0 * dot(col, n);
            let s = if c == 2 { -1.0 } else { 1.0 };
            for (i, ni) in n.iter().enumerate() {
                out[i][c] = s * (col[i] - k * ni);
            }
        }
        let n0 = self.sf.len();
        self.goto(o, out);
        for q in &mut self.map[n0..] {
            q.placed = true;
        }
        Ok(())
    }
}

/// 機構部品を置く面の番号と、その面の局所座標でのずれ・傾き
pub(crate) type MechAt = (usize, [f64; 3], [f64; 3]);

/// 機構部品 m を大域の座標（`at`）に置くなら、系の最初の座標のある面の番号と、その面の局所座標でのずれ・傾き
/// （x → y → z の順）。置き方のほかの書き方とは一緒に書けない
pub(crate) fn mech_at(
    s: &System,
    m: &crate::MechPlacement,
) -> lensbench_core::Result<Option<MechAt>> {
    let Some(at) = &m.at else {
        return Ok(None);
    };
    if m.on.is_some() || m.seat || m.after.is_some() || m.gap.is_some() {
        return Err("at can't be used with on, seat, after or gap".into());
    }
    if m.offset != [0.0; 3] || m.tilt != [0.0; 3] {
        return Err("at can't be used with offset or tilt (write them in at)".into());
    }
    let fr = s.frames();
    let (j, f) = fr
        .surf
        .iter()
        .enumerate()
        .skip(1)
        .find_map(|(j, f)| f.map(|f| (j, f)))
        .ok_or("the system has no surface to place the part on")?;
    // 大域の座標（最初のブロックの頂点、面 1 の前）は fr.obj
    let (o, r) = at.frame();
    let og = add(fr.obj.o, mv(&fr.obj.r, o));
    let rg = mm(&fr.obj.r, &r);
    let ft = transpose(&f.r);
    let off = mv(&ft, sub(og, f.o));
    let tilt = xyz_angles(&mm(&ft, &rg)).map(|a| if a.abs() < 1e-12 { 0.0 } else { a });
    Ok(Some((j, off, tilt)))
}

/// プロジェクトの木の玉・鏡（id のあるもの。群・BS の口の先の中も）の今の大域の置き方（[`At`]、id → 置き方）。玉・鏡を
/// 大域に置く（`at`）ときに今の置き方から始めるため: 玉は偏心・傾きを含めた最初の面、鏡は折り曲げ・取り付けのずれを含めた
/// 鏡の面の座標（この値を `at` に書き、偏心・傾き・`fold` を外すと、面は同じ所に置かれる）。展開の既定の経路で通らない
/// ブロックは無い
pub fn block_frames(
    p: &crate::Project,
    env: &crate::Env,
    cache: Option<&crate::SourceCache>,
) -> lensbench_core::Result<std::collections::BTreeMap<String, At>> {
    fn ids(blocks: &[crate::Block], out: &mut Vec<String>) {
        for b in blocks {
            match b {
                crate::Block::Lens { id, .. } | crate::Block::Mirror { id, .. }
                    if !id.is_empty() =>
                {
                    out.push(id.clone())
                }
                crate::Block::Group { blocks, .. } => ids(blocks, out),
                crate::Block::Splitter { spec, .. } => {
                    for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        ids(l, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut want = Vec::new();
    ids(&p.blocks, &mut want);
    let mut out = std::collections::BTreeMap::new();
    if want.is_empty() {
        return Ok(out);
    }
    // BS の腕の中のブロックも引けるよう、経路を 1 本ずつ展開して、まだ見つけていないブロックを探す
    // BS の無い系の経路の一覧は空（既定の 1 本）
    let mut all = crate::paths(p, env)?;
    if all.is_empty() {
        all.push(String::new());
    }
    for q in all {
        if want.is_empty() {
            break;
        }
        let o = crate::ExpandOpts {
            cache,
            path: (!q.is_empty()).then_some(q.as_str()),
            ..Default::default()
        };
        let s = crate::expand(p, env, &o)?.system;
        want.retain(|id| !put_frame(&s, id, &mut out));
    }
    Ok(out)
}

/// 系 s の玉・鏡 id の最初の面の大域の置き方を out に足す（面が無ければ false）
fn put_frame(s: &System, id: &str, out: &mut std::collections::BTreeMap<String, At>) -> bool {
    let fr = s.frames();
    let Ok(j) = s.find_surface(&format!("{id}:0")) else {
        return false;
    };
    let Some(f) = fr.surf.get(j).copied().flatten() else {
        return false;
    };
    let ot = transpose(&fr.obj.r);
    // 鏡の後（反転した空間）では面の z は光の進む向きと逆
    let flips = s.surfaces[1..j].iter().filter(|q| q.is_mirror()).count();
    let mut r = mm(&ot, &f.r);
    if flips % 2 == 1 {
        r = mm(&r, &Y180);
    }
    let snap = |a: f64| if a.abs() < 1e-12 { 0.0 } else { a };
    out.insert(
        id.to_string(),
        At {
            o: mv(&ot, sub(f.o, fr.obj.o)).map(snap),
            tilt: xyz_angles(&r).map(snap),
        },
    );
    true
}
