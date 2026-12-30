//! 面・玉・群のピックアップ（面の範囲を、別の範囲の面から。反転・ダブルパスの戻りの向きも）

use lensbench_gui_base::i18n::{tr, trf};
use serde_json::{json, Value};

use super::{par_count, Block, Col, Row};

/// 面・玉・群のピックアップの向き
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RangePick {
    /// 同じ向き（元と同じ値）
    #[default]
    Same,
    /// 向きを変えた玉（面の順を逆にし、曲率・非球面の符号を変える。厚さはそのまま）
    Flip,
    /// 鏡の後の戻り（面の順を逆にし、曲率はそのまま、厚さの符号を変える。ダブルパス）
    Return,
}

/// 面・玉・群のピックアップの元の面: ブロックの名前ならその面、「a-b」なら a〜b、番号 s なら s から n 面
pub fn range_src(text: &str, blocks: &[Block], n: usize) -> Result<Vec<usize>, String> {
    let t = text.trim();
    if t.is_empty() {
        return Err(tr("A pickup source (surface number, range or block name) is needed").into());
    }
    if let Some(b) = blocks.iter().find(|b| b.name == t) {
        return Ok(b.surfs.clone());
    }
    let num = |x: &str| x.trim().parse::<usize>().ok();
    if let Some((a, b)) = t.split_once(['-', '~', '〜']) {
        if let (Some(a), Some(b)) = (num(a), num(b)) {
            if a <= b {
                return Ok((a..=b).collect());
            }
        }
    }
    match num(t) {
        Some(s) => Ok((s..s + n).collect()),
        None => Err(trf(
            "Unknown pickup source {} (surface number, 3-5 or block name)",
            &[&t],
        )),
    }
}

/// 面の並び dst を面の並び src からピックアップする操作（serve の edit の add_pickup）。形（曲率・コーニック・
/// 面タイプのパラメータ）と膜は対応する面（反転・戻りは逆の順）から、面の間のガラス・厚さは対応する間から。
/// 1 面だけ（面としてのピックアップ）を同じ向きでするときは、その面の後のガラスも
pub fn range_pick_ops(
    rows: &[Row],
    dst: &[usize],
    src: &[usize],
    mode: RangePick,
) -> Result<Vec<Value>, String> {
    let n = dst.len();
    if n == 0 || n != src.len() {
        return Err(trf(
            "Surface counts differ (target {}, source {})",
            &[&n, &src.len()],
        ));
    }
    if let Some(k) = dst.iter().chain(src).find(|&&k| k >= rows.len()) {
        return Err(trf("No surface {}", &[k]));
    }
    if dst.iter().any(|d| src.contains(d)) {
        return Err(tr("Pickup target and source surfaces overlap").into());
    }
    let rev = mode != RangePick::Same;
    if rev && dst.iter().chain(src).any(|&k| rows[k].is_cb()) {
        return Err(tr("A range with coordinate breaks cannot be picked up reversed").into());
    }
    let pick = |w: &str, d: usize, s: usize, sc: f64| json!({ "op": "add_pickup", "dst": d, "src": s, "what": w, "scale": sc, "offset": 0.0 });
    let flip = if mode == RangePick::Flip { -1.0 } else { 1.0 };
    let mut ops = Vec::new();
    for (i, &d) in dst.iter().enumerate() {
        let s = if rev { src[n - 1 - i] } else { src[i] };
        let (rd, rs) = (&rows[d], &rows[s]);
        if !rd.is_cb() && !rs.is_cb() {
            ops.push(pick("c", d, s, flip));
            ops.push(pick("k", d, s, 1.0));
        }
        if rd.typ == rs.typ && rd.typ != "JONESMAT" {
            // 反転すると面のサグの符号が変わる（非球面の係数も）。焦点距離（近軸面）はそのまま
            let sc = if rd.typ == "PARAXIAL" { 1.0 } else { flip };
            // XY 多項式の項は、面の向きと正規化半径の違いを倍率に（列に入りきらない項も）
            let (n, parms) = match (&rd.bic, &rs.bic) {
                (Some(b), Some(a)) => {
                    for k in 0..a.coef.len().max(b.coef.len()) {
                        let (x, y) = lensbench_core::biconic::term_powers(k);
                        let turn = if x % 2 == 0 { flip } else { 1.0 };
                        let sc = turn * (b.norm(rd) / a.norm(rs)).powi((x + y) as i32);
                        ops.push(pick(&lensbench_docedit::names::xy_name(k), d, s, sc));
                    }
                    let own = a.x.is_some() || b.x.is_some();
                    (if own { 2 } else { 0 }, [flip, 1.0])
                }
                _ => (par_count(rd), [sc; 2]),
            };
            for p in 1..=n {
                if let Some(w) = Col::Par(p).pick_what(&rd.typ) {
                    ops.push(pick(&w, d, s, parms[usize::from(p != 1)]));
                }
            }
        }
        ops.push(pick("coating", d, s, 1.0));
    }
    let mirror = |k: usize| rows[k].material.eq_ignore_ascii_case("MIRROR");
    let mut gap = |d: usize, s: usize, t: Option<f64>| {
        if !mirror(d) && !mirror(s) && !rows[d].is_cb() && !rows[s].is_cb() {
            ops.push(pick("dn", d, s, 1.0));
            ops.push(pick("disp", d, s, 1.0));
        }
        if let Some(sc) = t {
            ops.push(pick("t", d, s, sc));
        }
    };
    let tsc = if mode == RangePick::Return { -1.0 } else { 1.0 };
    for i in 0..n - 1 {
        let s = if rev { src[n - 2 - i] } else { src[i] };
        gap(dst[i], s, Some(tsc));
    }
    if n == 1 && !rev {
        gap(dst[0], src[0], None);
    }
    Ok(ops)
}
