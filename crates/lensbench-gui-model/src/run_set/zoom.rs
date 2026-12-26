//! ズーム軌跡の設定。持つ形はプロジェクトの `design.zoom` と同じ（[`ZoomSaved`]）

pub mod sheets;

use crate::overlay::{Kind, Overlay};
use crate::run_set::names::Sys;
use crate::run_set::var_names::{light, to_block};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::doc_ops::find_block;
use lensbench_project::{Block, Project, ZoomSaved, ZoomStateRow, ZoomVarRow};
use serde_json::Value;

/// 選べる状態: (.zmx の構成の番号か, 名前)
pub type Cand = (bool, String);

/// 今の系で選べる状態（.zmx の構成か、プロジェクトの状態）
pub fn cands(o: &Overlay) -> Vec<Cand> {
    (o.items.iter())
        .filter(|x| matches!(x.kind, Kind::Cfg | Kind::State))
        .map(|x| (x.kind == Kind::Cfg, x.name.clone()))
        .collect()
}

/// プロジェクトに残す形（既定のままなら None）
pub fn saved(s: &ZoomSaved) -> Option<Value> {
    (*s != ZoomSaved::default()).then(|| serde_json::to_value(s).ok())?
}

/// serve の zoom の params。cands は選べる状態（並びの順に解く）
pub fn params(s: &ZoomSaved, cands: &[Cand]) -> Result<Value, String> {
    let p = s
        .params(cands)
        .map_err(|e| trf("Value of {} is not a number: {}", &[&e.what, &e.text]))?;
    if p["configs"].as_array().is_none_or(Vec::is_empty) {
        return Err(tr("Select at least one state").into());
    }
    if p["vars"].as_array().is_none_or(Vec::is_empty) {
        return Err(tr("Add parameters to solve (G2.shift, 7.t, etc.)").into());
    }
    Ok(p)
}

/// 「状態から入れる」の名前と説明
pub fn fill_label() -> &'static str {
    tr("Fill in from the states")
}

pub fn fill_tip() -> &'static str {
    tr("Select every state, set each target to the present value of the state, and list the group shifts (or the gaps) that differ between the states. Each state is always solved from its own present values")
}

/// 「状態から入れる」: serve の `zoom_from_states` の答え v を設定 z に入れ、したことの文を返す。パラメータの範囲は、同じ
/// 名前の行にあれば残す。状態で違うパラメータが無ければ、パラメータの行はそのまま
pub fn fill(z: &mut ZoomSaved, v: &Value) -> String {
    let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    let name = |x: &Value| x["name"].as_str().unwrap_or_default().to_string();
    z.pmag = v["quantity"] == "pmag";
    let states = list("states");
    z.states = (states.iter())
        .map(|s| {
            let target = s["value"].as_f64().map_or_else(String::new, target_text);
            (name(s), ZoomStateRow { on: true, target })
        })
        .collect();
    let vars = list("vars");
    let mut said = vec![if vars.is_empty() {
        tr("No group shift or gap differs between the states, so the parameters were left as they were").to_string()
    } else {
        let old = std::mem::take(&mut z.vars);
        z.vars = (vars.iter().map(name))
            .map(|n| {
                let kept = old.iter().find(|o| o.name.trim() == n).cloned();
                kept.unwrap_or(ZoomVarRow {
                    name: n,
                    ..Default::default()
                })
            })
            .collect();
        trf(
            "Filled in {} states and {} parameters",
            &[&states.len(), &vars.len()],
        )
    }];
    said.extend((list("notes").iter()).filter_map(|n| n.as_str().map(str::to_string)));
    said.join(" / ")
}

/// 目標の欄の字（有効 7 桁。焦点距離の目標の許し 1e-8 より粗いが、解き始めの値から 1e-7 しか動かない）
fn target_text(x: f64) -> String {
    let short: f64 = format!("{x:.6e}").parse().unwrap_or(x);
    short.to_string()
}

/// 空欄のままなら 0 で止まる範囲の欄が上限か（文書 t の間隔で、どの状態の値も負でないもの。計算の側の既定と同じ）。
/// ミラーの後ろの面の番号の名前だけ、面の表の値が負なので上限。止まらないパラメータは None
pub fn zero_is_max(t: &Project, sys: &Sys, name: &str) -> Option<bool> {
    let numbered = to_block(sys, name);
    let id = numbered.as_deref().unwrap_or(name.trim());
    let id = id.strip_suffix(".t")?;
    let Block::Air { t: base, .. } = find_block(&t.blocks, id)? else {
        return None;
    };
    let own = |s: &lensbench_project::State| s.set.get(id)?.get("t")?.as_f64();
    let open = *base >= 0.0 && t.states.iter().filter_map(own).all(|x| x >= 0.0);
    open.then(|| numbered.is_some() && light(sys, name.trim()) < 0.0)
}

/// 解くパラメータ name（群の移動か空気の厚み）の、状態ごとの解き始めの値の文（`wide 0, mid 2`）。文書 t の状態の値から。
/// 文書のブロックで引けない名前・ほかの値を写す値は出さない
pub fn starts(t: &Project, name: &str) -> Option<String> {
    let (id, k) = name.trim().rsplit_once('.')?;
    let base = match (k, find_block(&t.blocks, id)?) {
        ("shift", Block::Group { shift, .. }) => *shift,
        ("t", Block::Air { t, .. }) => *t,
        _ => return None,
    };
    let picked = |s: &lensbench_project::State| {
        use lensbench_project::value_at::ValueAt;
        (s.picks.iter()).any(|p| matches!(&p.to, ValueAt::Item(i) if i.block == id && i.item == k))
    };
    let one = |s: &lensbench_project::State| {
        let own = s.set.get(id).and_then(|m| m.get(k)).and_then(Value::as_f64);
        format!("{} {}", s.name, own.unwrap_or(base))
    };
    let all: Vec<String> = t.states.iter().filter(|s| !picked(s)).map(one).collect();
    (!all.is_empty()).then(|| trf("Solved from: {}", &[&all.join(", ")]))
}
