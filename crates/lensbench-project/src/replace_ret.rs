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

/// 傾けた置き方の中身の最後の面から、戻りの座標ブレークの後へ回した厚さ（[`SurfOrigin::moved`]）
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Moved {
    /// 回した展開（このプロジェクトは空、取り込んだファイルの中は取り込みの道 `T/`・`T/U/`）
    pub(crate) within: String,
    /// 光が進む向きの符号の厚さ（面の上書きの `t` と同じ）
    pub(crate) t: f64,
}

impl SurfOrigin {
    /// ブロック block（`T/L2` は取り込みの中）の面として上書きする厚さのうち、この面の後へ回っている分
    pub(crate) fn moved_t(&self, block: &str) -> f64 {
        let of = self.moved.iter().filter(|m| block.starts_with(&m.within));
        of.map(|m| m.t).sum()
    }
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

/// 系の全部の置き方の戻りを、今の中身の長さで置き直す（map は系の面ごとの出どころ）。展開の置き方と同じく内の
/// 置き方から順に、中身の最後の面の厚さを戻りの後へ回す（回した厚さを map に残す）
pub(crate) fn replace_returns(
    s: &mut System,
    map: &mut [SurfOrigin],
    before: &[f64],
) -> lensbench_core::Result<()> {
    let rets = returns(map);
    if rets.is_empty() {
        return Ok(());
    }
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
            if r.tail.is_some() {
                if let Form::CoordBrk { cb, .. } = &mut sf[j].form {
                    cb[0] = dx2;
                    cb[1] = dy2;
                }
                sf[j].t = if dt == 0.0 && Some(tail) == r.tail {
                    was
                } else {
                    sf[j].t + dt + tail
                };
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
            map[last].moved.push(Moved {
                within: String::new(),
                t: st * tail,
            });
        }
    }
    Ok(())
}
