//! フォーカスカーブの設定。持つ形はプロジェクトの `design.focus_curve` と同じ（[`FocusSaved`]）

pub mod sheet;

use super::names::{names, Set, Sys};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::motions::{MotionAxis, MotionRole};
use lensbench_project::{FocusSaved, FocusVarRow, Project};
use serde_json::Value;

/// プロジェクトに残す形（既定のままなら None）
pub fn saved(s: &FocusSaved) -> Option<Value> {
    (*s != FocusSaved::default()).then(|| serde_json::to_value(s).ok())?
}

/// serve の focus_curve の params
pub fn params(s: &FocusSaved) -> Result<Value, String> {
    let p = s.params().map_err(|e| {
        let what = match e.what.as_str() {
            "near" => near_label(),
            "far" => far_label(),
            "distances" => distances_label(),
            "zoom" => zoom_label(),
            n => n,
        };
        trf("Value of {} is not a number: {}", &[&what, &e.text])
    })?;
    if p["vars"].as_array().is_none_or(Vec::is_empty) {
        return Err(tr("Add a value that moves for focusing (G2.shift, A3.t, etc.)").into());
    }
    if p.get("distances").is_none() && p["near"].is_null() {
        return Err(tr("Write the nearest object distance").into());
    }
    Ok(p)
}

pub fn near_label() -> &'static str {
    tr("Nearest object distance [mm]")
}

pub fn far_label() -> &'static str {
    tr("Farthest object distance [mm]")
}

pub fn distances_label() -> &'static str {
    tr("Object distances [mm]")
}

pub fn zoom_label() -> &'static str {
    tr("Zoom positions")
}

/// 物体距離の並びの欄の説明
pub fn distances_tip() -> &'static str {
    tr("Comma-separated distances to solve (inf, 2000, 500). The nearest and farthest distances and the number of distances are not used then")
}

/// 間隔の下限の欄の下の説明。別々に解く量が 2 つ以上なら下限が効くので None（計算の側と同じ）
pub fn gap_note(s: &FocusSaved) -> Option<&'static str> {
    let own = |v: &&FocusVarRow| !v.name.trim().is_empty() && v.ratio.trim().is_empty();
    let alone = s.vars.iter().filter(own).count() < 2;
    alone.then(|| {
        tr("Used only when two or more values are solved separately (rows without a ratio)")
    })
}

/// 「変数」の表の下の説明
pub fn vars_note() -> &'static str {
    tr("Group shifts (G2.shift) or gaps (A3.t). Each value without a ratio is solved separately; one with a ratio moves with the first value")
}

/// 動かせる量の候補（名前と説明）: 群の移動と、名前のある間隔
pub fn var_names(sys: &Sys) -> Vec<(String, String)> {
    let moves = |n: &str| match n.rsplit_once('.') {
        Some((_, "shift")) => true,
        Some((id, "t")) => !id.contains(':') && id.parse::<usize>().is_err(),
        _ => false,
    };
    let mut v = names(sys, Set::Var { combo: false });
    v.retain(|x| moves(&x.0));
    v
}

/// 文書 t のズームの動きの、設定の欄に出す説明（名前と位置の範囲）。ズームの動きが無ければ None
pub fn zoom_text(t: &Project) -> Option<String> {
    let m = t.motions.iter().find(|m| m.role == MotionRole::Zoom)?;
    let end = |x: Option<&Option<f64>>| match x.copied().flatten() {
        Some(x) => lensbench_core::text::fmt_num(x),
        None => "∞".into(),
    };
    let unit = match m.axis {
        MotionAxis::Efl | MotionAxis::ObjectDistance => " mm",
        MotionAxis::Pmag | MotionAxis::Free => "",
    };
    let (a, b) = (end(m.at.first()), end(m.at.last()));
    Some(trf(
        "Solved at each position of the zoom motion {} ({} to {})",
        &[&m.name, &a, &format!("{b}{unit}")],
    ))
}
