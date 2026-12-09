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
                sf[j - 1].t = tail;
                sf[*j].t -= tail;
            }
        }
        Ok(())
    })?;
    Ok(before)
}

/// 系の全部の置き方の戻りを、今の中身の長さで置き直す（map は系の面ごとの出どころ）。展開の置き方と同じく内の
/// 置き方から順に、中身の最後の面の厚さを戻りの後へ回す
pub(crate) fn replace_returns(
    s: &mut System,
    map: &[SurfOrigin],
    before: &[f64],
) -> lensbench_core::Result<()> {
    let rets = returns(map);
    if rets.is_empty() {
        return Ok(());
    }
    s.edit_raw(|rx| {
        let sf = &mut rx.surfaces;
        for ((j, r), &was) in rets.into_iter().zip(before) {
            let Some(entry) = j.checked_sub(r.span) else {
                continue;
            };
            // 往路: 中身の最後の面の厚さ（[`unplace_returns`] で戻した値か、上書きした値）を戻りの後へ
            let tail = match r.tail {
                Some(_) => std::mem::take(&mut sf[j - 1].t),
                None => 0.0,
            };
            let sum: f64 = sf[entry + 1..j].iter().map(|f| f.t).sum();
            // 往路は今の座標の z の長さ、復路は往路の長さを逆向きに（[`Ctx::back_placed`]）
            let l = if r.tail.is_some() { sum } else { -sum };
            let (dx2, dy2, t2) = cb_return(&r.place, l);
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
    })
}
