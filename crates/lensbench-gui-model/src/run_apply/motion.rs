//! 動き（`motions`）を文書に入れる: 状態から作る動きの頼み方（serve の `motion_from_states` の引数）と、できた動きの入れ方

use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::motions::{Motion, MotionRole};
use lensbench_project::Project;
use serde_json::{json, Map, Value};

use crate::state_table::View;

/// 動き m を文書 t に入れる操作（同じ役の動きは 1 つだけなので、あれば置き換える）
pub fn put(t: &Project, m: &Motion) -> Vec<DocOp> {
    let mut all = t.motions.clone();
    match all.iter_mut().find(|x| x.role == m.role) {
        Some(x) => *x = m.clone(),
        None => all.push(m.clone()),
    }
    vec![DocOp::SetProject {
        fields: Map::from_iter([("motions".to_string(), json!(all))]),
        rows: None,
    }]
}

/// 文書 t の状態から役 role の動きを作る頼み（使う状態と、間の点を解くか・間隔の下限は表の表示の設定 v から）。名前は、同じ役の動きが
/// あればそのまま
pub fn from_states(t: &Project, role: MotionRole, v: &View) -> Value {
    let names = t.states.iter().map(|s| &s.name);
    let used: Vec<&String> = names.filter(|n| !v.unused.contains(n)).collect();
    json!({"role": role, "name": name(t, role), "states": used, "solve": !v.interpolate, "min_gap": v.min_gap})
}

/// 状態の名前 states から動きを作れるか（使う状態が 2 つ以上あるか）
pub fn enough(states: &[String], v: &View) -> bool {
    states.iter().filter(|n| !v.unused.contains(n)).count() > 1
}

/// ズームカーブの実行（設定 p）が解いた状態から、ズームの動きを作る頼み。解くパラメータ・間隔の下限・像の測り方は実行と同じ。
/// 間の点なしで回した結果なら、点の数は計算の側の既定
pub fn from_zoom(t: &Project, p: &Value) -> Value {
    let role = MotionRole::Zoom;
    let mut out = json!({"role": role, "name": name(t, role)});
    out["states"] = p["configs"].clone();
    if p["steps"].as_u64().is_some_and(|n| n > 0) {
        out["steps"] = p["steps"].clone();
    }
    for k in [
        "vars",
        "min_gap",
        "merit",
        "reference",
        "rings",
        "stopped_as_vignetted",
    ] {
        if !p[k].is_null() {
            out[k] = p[k].clone();
        }
    }
    out
}

fn name(t: &Project, role: MotionRole) -> Option<&str> {
    let old = t.motions.iter().find(|m| m.role == role)?;
    Some(&old.name)
}

/// 答え v の動きを文書 t に入れる操作と、したことの文（計算の注意も）
pub fn take(t: &Project, v: &Value) -> Result<(Vec<DocOp>, String), String> {
    let m: Motion = serde_json::from_value(v["motion"].clone()).map_err(|e| e.to_string())?;
    let mut said = vec![trf(
        "Made the motion {} from {} states ({} points)",
        &[&m.name, &m.marks.len(), &m.at.len()],
    )];
    let notes = v["notes"].as_array().into_iter().flatten();
    said.extend(notes.filter_map(|n| n.as_str().map(lensbench_core::i18n::tr)));
    Ok((put(t, &m), said.join(" / ")))
}

/// 「状態から動きを作る」の項目の名前
pub fn label(role: MotionRole) -> &'static str {
    match role {
        MotionRole::Zoom => tr("Make a zoom motion from the states"),
        MotionRole::Focus => tr("Make a focus motion from the states"),
    }
}

/// その説明
pub fn tip(role: MotionRole) -> &'static str {
    match role {
        MotionRole::Zoom => tr("Puts a table of the values between the states into the document, by focal length (or magnification). It replaces the zoom motion the document has"),
        MotionRole::Focus => tr("Puts a table of the values between the states into the document, by object distance. It replaces the focus motion the document has"),
    }
}

/// 使う状態を選ぶ欄の名前
pub fn used_label() -> &'static str {
    tr("States the motion passes")
}

/// 間の点を解くかの項目の名前と説明
pub fn solve_label() -> (&'static str, &'static str) {
    (
        tr("Keep the focus between the states"),
        tr("Corrects the points between the states so that the focus and the focal length are held. Off: only interpolates the values of the states"),
    )
}

/// ズームカーブの結果から動きを作る項目の名前と説明
pub fn zoom_label() -> (&'static str, &'static str) {
    (
        tr("Make a zoom motion"),
        tr("Makes a zoom motion of the document from the states this run solved. Apply the result first"),
    )
}
