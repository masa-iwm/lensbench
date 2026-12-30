//! 偏心・傾けたブロックの戻りの座標ブレークを、面の上書き（`surface_edits`）の後の中身の長さで置き直す。
//! 置き方は展開の中で上書きの前の長さから決まるので、厚さを上書きした玉は「中身を書き換えた玉」と
//! 違う所へ戻っていた

use super::*;

/// 置き方の戻りの座標ブレークを置いたときの値（[`SurfOrigin::ret`]）
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlacedRet {
    /// 入口の座標ブレークまでの面の数
    pub(crate) span: usize,
    pub(crate) place: Place,
    /// 置いたときの [`cb_return`] の厚さ
    pub(crate) t2: f64,
    /// 往路: 中身の最後の面から戻りの後へ回した厚さ（None は復路）
    pub(crate) tail: Option<f64>,
}

impl Ctx<'_, '_> {
    /// 取り込み inst の系にある偏心・傾けた範囲の戻り list のうち、面 start から後ろに範囲の全部を足したものを、置き方の
    /// 戻りにする（展開の終わりに [`replace_returns`] が今の向き・長さで置き直す）。sign は取り込んだ向き
    pub(crate) fn carry_returns(
        &mut self,
        list: &[lensbench_core::place_return::PlaceReturn],
        inst: usize,
        sign: f64,
        start: usize,
    ) {
        for r in list {
            let [a, b] = r.span;
            let at = |j: usize| {
                let of = |o: &SurfOrigin| o.zmx == Some((inst, j));
                self.map[start..].iter().position(of).map(|k| start + k)
            };
            let (Some(entry), Some(ret)) = (at(a), at(b + 1)) else {
                continue;
            };
            if ret - entry != b + 1 - a || self.map[ret].ret.is_some() {
                continue;
            }
            // 入口の座標ブレークが置き方そのもの（逆にたどる範囲は、偏心を出口が戻す）
            let ([.., tx, ty, tz], [dx, dy, ..]) = if r.back {
                (self.sf[entry].cb(), self.sf[ret].cb().map(|v| -v))
            } else {
                (self.sf[entry].cb(), self.sf[entry].cb())
            };
            self.map[ret].ret = Some(PlacedRet {
                span: ret - entry,
                place: Place {
                    decenter: [dx, dy],
                    tilt: [tx, ty, tz],
                    ..Default::default()
                },
                t2: r.thickness() * if r.back { -sign } else { sign },
                tail: (!r.back).then_some(0.0),
            });
        }
    }
}

/// 展開した面の番号・厚さと、同じ面の値を面の上書きで書くときの番号・厚さの違い（[`SurfOrigin::edit`]）
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct EditShift {
    /// 傾けた置き方の中身の最後の面から、戻りの座標ブレークの後へ回した厚さ（光が進む向きの符号。面の上書きの `t` と同じ）
    pub(crate) moved: f64,
    /// 取り込んだプロジェクトの面なら、取り込みの道（`T/`・`T/U/`、外から内へ）と、中の展開でのこの面の `t`。取り込みの
    /// 中のブロックの上書きは中の展開で当てるので、外で足した後ろの空気は入れない
    pub(crate) inner_t: Vec<(String, f64)>,
    /// 取り込みの中のブロックの道と、取り込みの範囲（`from`）より前にあって展開に無い面の数。上書きは中の展開で当てるので、
    /// 番号はこの分も数える
    pub(crate) cut: Vec<(String, usize)>,
    /// 中に BS か戻る鏡のあるカタログの品の面（品の中のブロックは木に無いので、通るたびの同じ面が番号から決まらない）
    pub(crate) turns: bool,
    /// 取り込んだプロジェクトの中で、偏心・傾けた置き方の中の面（外からは戻りを置き直せない）
    pub(crate) placed_inside: bool,
    /// 取り込んだプロジェクトの中で、光束がこの面のブロックを通る回数
    pub(crate) inside: Inside,
}

/// 取り込んだプロジェクトの中のブロックを、光束が中で通る回数。外からは、通るたびの別の面に見える
#[derive(Debug, Clone, Copy, Default, PartialEq, PartialOrd)]
pub(crate) enum Inside {
    #[default]
    Once,
    /// 2 回以上。通るたびの同じ面は [`crate::twins`] のピックアップでつながっている（[`LINKED`] の値だけ）
    Linked,
    /// 2 回以上通る BS・中に BS か戻る鏡のある品。面の番号が通り方で変わるので、通るたびの同じ面を番号で指せない
    Apart,
}

/// [`Inside::Linked`] の面の値のうち、1 つを変えれば通るたびの面の全部に効くもの
const LINKED: &[&str] = &[
    "radius", "c", "conic", "t", "medium", "dn", "disp", "nd", "vd", "dpgf",
];

impl EditShift {
    /// ブロック block（`T/L2` は取り込みの中）の面の上書きに書く厚さ。t は展開した系の面の厚さ（光が進む向きの符号）
    pub(crate) fn t(&self, block: &str, t: f64) -> f64 {
        let inner = self.inner_t.iter().rev();
        (inner.into_iter().find(|x| block.starts_with(&x.0))).map_or(t + self.moved, |x| x.1)
    }

    /// ブロックの道 block の面のうち、取り込みの範囲より前の数
    pub(crate) fn cut(&self, block: &str) -> usize {
        self.cut.iter().find(|c| c.0 == block).map_or(0, |c| c.1)
    }

    /// 取り込みの外からこの面に欄 key を上書きできない理由
    pub(crate) fn refused(&self, key: &str) -> Option<&'static str> {
        if self.placed_inside && key == "t" {
            return Some("this thickness is inside a decentered or tilted block of the imported project, so it can't be changed from outside (change the block inside the import)");
        }
        let ok = match self.inside {
            Inside::Once => true,
            Inside::Linked => LINKED.contains(&key),
            Inside::Apart => false,
        };
        (!ok).then_some(
            "the beam passes this surface more than once inside the imported project, so this value can't be changed from outside (change the block inside the import)",
        )
    }

    /// 取り込み id の中の面 q（中の展開 inner の面）の違いを引き継ぐ。from は取り込んだ最初の面
    pub(crate) fn inherit(&mut self, id: &str, q: &SurfOrigin, inner: &[SurfOrigin], from: usize) {
        self.placed_inside |= q.edit.placed_inside;
        if q.edit.inside > self.inside {
            self.inside = q.edit.inside;
        }
        if id.is_empty() {
            return;
        }
        let inside = q.edit.inner_t.iter();
        (self.inner_t).extend(inside.map(|(at, t)| (format!("{id}/{at}"), *t)));
        for b in &q.blocks {
            let own =
                |o: &&SurfOrigin| o.is_in(b) && !o.back && o.face.as_ref().is_some_and(|f| !f.cb);
            let n = q.edit.cut(b) + inner[..from].iter().filter(own).count();
            if n > 0 {
                self.cut.push((format!("{id}/{b}"), n));
            }
        }
    }
}

/// 取り込むプロジェクトの展開 s の面ごとに、外から見たときの違いを map に残す（[`EditShift::inherit`] が引き継ぐ）
pub(crate) fn seen_from_outside(s: &System, map: &mut [SurfOrigin], blocks: &[Block]) {
    for (j, o) in map.iter_mut().enumerate() {
        let (_, st) = crate::surface_edit::signs_at(s, j);
        let t = o.edit.t("", st * s.surfaces[j].t);
        o.edit.inner_t.insert(0, (String::new(), t));
    }
    for (j, r) in returns(map) {
        for o in &mut map[j.saturating_sub(r.span)..=j] {
            o.edit.placed_inside = true;
        }
    }
    // ブロックごとの、通った回（向きと何回目か）
    let mut runs: HashMap<crate::NodePath, Vec<(bool, usize)>> = HashMap::new();
    for f in map.iter().filter_map(|o| o.face.as_ref()) {
        let v = runs.entry(f.node.clone()).or_default();
        if !v.contains(&(f.back, f.pass)) {
            v.push((f.back, f.pass));
        }
    }
    for o in map {
        let Some(f) = o.face.as_ref().filter(|f| runs[&f.node].len() > 1) else {
            continue;
        };
        let block = crate::writeback::node(blocks, &f.node);
        let apart = o.edit.turns || matches!(block, Some(Block::Splitter { .. }) | None);
        let now = if apart { Inside::Apart } else { Inside::Linked };
        if now > o.edit.inside {
            o.edit.inside = now;
        }
    }
}

/// 系の置き方の戻りを、中の厚さに従う形で系に付ける（[`lensbench_core::place_return`]。後からパラメータ・ソルブ・
/// ピックアップで中の厚さが変わっても、展開し直した系と同じ所へ戻る）。傾きの無い置き方の戻りは長さによらない
pub(crate) fn link_returns(s: &mut System, map: &[SurfOrigin]) -> lensbench_core::Result<()> {
    let list = returns(map).into_iter().filter_map(|(j, r)| {
        let axis = tilted_axis(&r.place);
        let entry = j.checked_sub(r.span)?;
        (axis != [0.0, 0.0, 1.0]).then(|| {
            lensbench_core::place_return::PlaceReturn::new([entry, j - 1], r.tail.is_none(), axis)
        })
    });
    s.add_place_returns(list.collect())
}

/// 往路の、戻りのある置き方の入口の座標ブレーク（厚さは、置いた群の頭の空気）
pub(crate) fn entrances(map: &[SurfOrigin]) -> Vec<usize> {
    let fwd = |(j, o): (usize, &SurfOrigin)| {
        let r = o.ret.as_ref().filter(|r| r.tail.is_some())?;
        j.checked_sub(r.span)
    };
    map.iter().enumerate().filter_map(fwd).collect()
}

/// ブロック block の面 j（往路）の後ろで、ブロックの次の面までの間に置き方の入口・戻りがあれば、その間隔の全部（光が進む向きの
/// 符号）。面の上書きの厚さはこの間隔（空気は入口・戻りの座標ブレークの厚さにも入っている）
pub(crate) fn gap_to_next_face(
    s: &System,
    map: &[SurfOrigin],
    j: usize,
    block: &str,
) -> Option<f64> {
    let runs = crate::block_runs(map, block, Some(false));
    let [_, end] = runs.into_iter().find(|r| r[0] <= j && j <= r[1])?;
    let next = (j + 1..=end).find(|&k| !s.surfaces[k].is_coord_break())?;
    let enters = entrances(map);
    let air: Vec<usize> = (j + 1..next)
        .filter(|&k| map[k].ret.is_some() || enters.contains(&k))
        .collect();
    if air.is_empty() {
        return None;
    }
    let gap: f64 = std::iter::once(j)
        .chain(air)
        .map(|k| s.gap_thickness(k))
        .sum();
    Some(crate::surface_edit::signs_at(s, j).1 * gap)
}

fn returns(map: &[SurfOrigin]) -> Vec<(usize, PlacedRet)> {
    map.iter()
        .enumerate()
        .filter_map(|(j, o)| o.ret.clone().map(|r| (j, r)))
        .collect()
}

/// 往路の置き方の戻りの後へ回した厚さを、中身の最後の面へ戻す（[`replace_returns`] の前、面の上書きの前に）。
/// 外の置き方から順に（内の戻りの厚さは外の戻りへ回っている）。戻りの面の前の厚さを返す（変わらなかった戻りは
/// [`replace_returns`] がその値に戻すので、上書きの無い系は丸め誤差も変わらない）
pub(crate) fn unplace_returns(
    s: &mut System,
    map: &[SurfOrigin],
) -> lensbench_core::Result<Vec<f64>> {
    let rets = returns(map);
    let mut before: Vec<f64> = rets.iter().map(|(j, _)| s.surfaces[*j].t).collect();
    if rets.iter().all(|(_, r)| r.tail.is_none()) {
        return Ok(before);
    }
    s.edit_raw(|rx| {
        let sf = &mut rx.surfaces;
        for (k, (j, r)) in rets.iter().enumerate().rev() {
            // 外の戻りから戻した後の値（置き直しで変わらなければこの値に）
            before[k] = sf[*j].t;
            if let Some(tail) = r.tail.filter(|_| *j > 0) {
                sf[j - 1].t += tail;
                sf[*j].t -= tail;
            }
        }
        Ok(())
    })?;
    Ok(before)
}

/// 系の全部の置き方の戻りを、今の中身の長さで置き直し、動いた戻りがあったかを返す（map は系の面ごとの出どころ）。展開の置き方と同じく内の
/// 置き方から順に、中身の最後の面の厚さを戻りの後へ回す（回した厚さを map に残す）
pub(crate) fn replace_returns(
    s: &mut System,
    map: &mut [SurfOrigin],
    before: &[f64],
) -> lensbench_core::Result<bool> {
    let rets = returns(map);
    if rets.is_empty() {
        return Ok(false);
    }
    let mut moved = false;
    s.edit_raw(|rx| {
        let sf = &mut rx.surfaces;
        // 置き直した往路の戻りの t2（面の番号ごと）。外の置き方の中身の最後が内の戻りなら、その t2 は残す
        let mut fwd_t2: HashMap<usize, f64> = HashMap::new();
        let mut back_t2: HashMap<usize, f64> = HashMap::new();
        for ((j, r), &was) in rets.into_iter().zip(before) {
            let Some(entry) = j.checked_sub(r.span) else {
                continue;
            };
            // 往路: 中身の最後の面の厚さ（[`unplace_returns`] で戻した値か、上書きした値）を戻りの後へ。
            // 中身の先頭の空気（入口の座標ブレークの厚さ）も傾けた座標で進む（[`Ctx::placed`]）
            let (tail, sum) = match r.tail {
                Some(_) => {
                    let keep = fwd_t2.get(&(j - 1)).copied().unwrap_or(0.0);
                    let tail = sf[j - 1].t - keep;
                    if let Some(now) = map[j].ret.as_mut() {
                        now.tail = Some(tail);
                    }
                    sf[j - 1].t = keep;
                    // 中の置き方は戻りの厚さ t2 の分だけ z が短い（[`Ctx::placed`]）
                    let inner: f64 = (entry + 1..j).filter_map(|i| fwd_t2.get(&i)).sum();
                    (tail, sf[entry..j].iter().map(|f| f.t).sum::<f64>() - inner)
                }
                // 復路: 入口の厚さは逆にたどる中身の始まり（群の [`Ctx::back_group_enter`]。玉は 0）。中の置き方の
                // t2 の分だけ厚さの和が長い（符号は逆）
                None => {
                    let inner: f64 = (entry + 1..j).filter_map(|i| back_t2.get(&i)).sum();
                    (0.0, sf[entry..j].iter().map(|f| f.t).sum::<f64>() + inner)
                }
            };
            // 往路は今の座標の z の長さ、復路は往路の長さを逆向きに（[`Ctx::back_placed`]）
            let l = if r.tail.is_some() { sum } else { -sum };
            let (dx2, dy2, t2) = cb_return(&r.place, l);
            if r.tail.is_some() {
                fwd_t2.insert(j, t2);
            } else {
                back_t2.insert(j, t2);
            }
            let dt = t2 - r.t2;
            // 後ろの空気も中身の厚さも変わっていない（空気だけが上書きで変わることもある）
            let same = dt == 0.0 && r.tail.is_none_or(|t| t == tail && sf[j].t == was - t);
            moved |= !same;
            if r.tail.is_some() {
                if let Form::CoordBrk { cb, .. } = &mut sf[j].form {
                    cb[0] = dx2;
                    cb[1] = dy2;
                }
                sf[j].t = if same { was } else { sf[j].t + dt + tail };
            } else {
                if let Form::CoordBrk { cb, .. } = &mut sf[entry].form {
                    cb[0] = -dx2;
                    cb[1] = -dy2;
                }
                // 入口の前で元の軸を t2 戻った（今の座標の長さは −t2・偶奇で、厚さは −t2）
                if let Some(pre) = entry.checked_sub(1) {
                    sf[pre].t -= dt;
                }
            }
        }
        Ok(())
    })?;
    for (j, r) in returns(map) {
        if let (Some(tail), Some(last)) = (r.tail.filter(|t| *t != 0.0), j.checked_sub(1)) {
            let (_, st) = crate::surface_edit::signs_at(s, last);
            map[last].edit.moved = st * tail;
        }
    }
    Ok(moved)
}
