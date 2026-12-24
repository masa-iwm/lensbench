//! ズーム軌跡の設定。持つ形はプロジェクトの `design.zoom` と同じ（[`ZoomSaved`]）

pub mod sheets;

use crate::overlay::{Kind, Overlay};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::ZoomSaved;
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
