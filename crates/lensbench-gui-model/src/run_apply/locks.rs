//! 実行の結果を入れる所がロックされているか。中身（面の形・中の厚さ・ガラス）は要素のロックで、位置（偏心・チルト・群の移動・
//! 後ろの間隔）は「位置も」のロックで止まる。回してから断ると計算が無駄になるので、回す前にも見る。差し替え探索の組は、差し替えると
//! 決めて押すので、ロックしていても入る

use lensbench_docedit::doc_edit::can_name_air;
use lensbench_docedit::runs::RunKind;
use lensbench_gui_base::i18n::trf;
use lensbench_project::Block;
use serde_json::Value;
use std::cell::LazyCell;

use super::put::Now;
use crate::lens_data::gap_held;
use crate::run_set::names::Sys;
use crate::run_set::var_names::{motion, point, to_block};

/// 種類 k の設定 params の変数・置き換えるガラスのうち、文書 now でロックされていて結果を入れられない物の理由。sys は今の系の
/// 名前
pub fn refusal(now: Now, sys: &Sys, k: RunKind, params: &Value) -> Option<String> {
    if !matches!(k, RunKind::Optimize | RunKind::Zoom) {
        return None;
    }
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    // 文書の全部を読むので、間隔の変数があるときに 1 回だけ作る（設定の欄が描くたびに呼ぶ）
    let held = LazyCell::new(|| held_airs(now));
    let var = |v: &Value| {
        let name = v.as_str().or_else(|| v["name"].as_str())?;
        let name = name.split('=').next().unwrap_or_default().trim();
        let own = to_block(sys, name);
        let name = own.as_deref().unwrap_or(name);
        if let Some((id, _)) = motion(name) {
            return placed(now, id).then(|| trf("The position of {} is locked", &[&id]));
        }
        let (left, item) = name.rsplit_once('.')?;
        if item == "t" && held.iter().any(|a| a == left) {
            return Some(format!("{name}: {}", gap_held()));
        }
        contents(now, left)
    };
    let glass = |v: &Value| {
        let name = match v.as_u64() {
            Some(j) => point(sys, j as usize)?,
            None => v.as_str()?.to_string(),
        };
        contents(now, &name)
    };
    (list(&params["vars"]).iter().find_map(var))
        .or_else(|| list(&params["glass"]["surfaces"]).iter().find_map(glass))
}

/// 面の名前 face（`L1:0`、取り込みの中は `T/L:0`）の要素の中身を変えられない理由
fn contents(now: Now, face: &str) -> Option<String> {
    let id = face.split(':').next()?;
    let outer = id.split('/').next()?;
    let id = [id, outer].into_iter().find(|x| now.view.is_locked(x))?;
    Some(trf(
        "The contents of {} are locked (surfaces and glass)",
        &[&id],
    ))
}

/// 要素 id を位置もロックしているか
fn placed(now: Now, id: &str) -> bool {
    now.view.is_locked(id) && now.view.place_locked(id)
}

/// 位置もロックした要素の後の空気の名前（id の無い空気は、付ける名前）。今見ている経路に無い腕の空気も並べた状態の計算で
/// 変わるので、見ている行ではなく文書の木から引く
fn held_airs(now: Now) -> Vec<String> {
    let (mut elems, mut pairs) = (Vec::new(), Vec::new());
    gaps(&now.truth.blocks, &mut None, &mut elems, &mut pairs);
    elems.retain(|id| placed(now, id));
    if elems.is_empty() {
        return Vec::new();
    }
    pairs.retain(|(id, air)| !air.is_empty() && placed(now, id));
    let taken = serde_json::to_value(now.truth)
        .map(|v| lensbench_project::refs::ids(&v))
        .unwrap_or_default();
    let given = (elems.into_iter())
        .filter(|id| pairs.iter().all(|p| p.0 != *id) && can_name_air(now.truth, id))
        .map(|id| lensbench_project::air_name(&taken, id));
    let own = pairs.iter().map(|(_, air)| air.to_string());
    own.chain(given).collect()
}

/// 並び v の要素の id を elems に、要素とすぐ後ろの空気の id の組を out に足す。last は並びの前の要素（間に空気が無い）。
/// 群の境は続きとして見て、分岐のある BS の口の先の頭の空気は、BS の後ろの空気
fn gaps<'a>(
    v: &'a [Block],
    last: &mut Option<&'a str>,
    elems: &mut Vec<&'a str>,
    out: &mut Vec<(&'a str, &'a str)>,
) {
    for b in v {
        match b {
            Block::Air { id, .. } => out.extend(last.take().map(|e| (e, id.as_str()))),
            Block::Detector(_) => {}
            Block::Group { blocks, .. } => gaps(blocks, last, elems, out),
            _ => {
                elems.push(b.id());
                *last = Some(b.id());
                if let Block::Splitter { id, spec, .. } = b {
                    // 外した群の中の BS では光が口 B を素通りするので、口 B の並びの終わりを後に続ける
                    for port in [&spec.ports.d, &spec.ports.c, &spec.ports.b] {
                        *last = Some(id);
                        gaps(port, last, elems, out);
                    }
                }
            }
        }
    }
}
