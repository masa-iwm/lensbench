//! 合流（`join`）の要素と、BS を大域の座標に置く（`at`）値

use lensbench_project::Block;
use serde_json::{json, Value};

use super::{Combo, ElemKind, Pick};
use crate::i18n::tr;

/// 合流の口（BS の口 A・B・C・D）
pub const PORTS: [&str; 4] = ["a", "b", "c", "d"];

impl Pick {
    /// 合流の要素（BS splitter の口 port へ入る）
    pub fn join(splitter: &str, port: &str) -> Pick {
        Pick::raw(&json!({ "type": "join", "splitter": splitter, "port": port }))
            .expect("join block")
    }

    /// 合流の入る BS の id と口（a〜d）
    pub fn join_target(&self) -> Option<(String, String)> {
        let Block::Join { splitter, port, .. } = &self.block else {
            return None;
        };
        let port = serde_json::to_value(port).ok()?.as_str()?.to_string();
        Some((splitter.clone(), port))
    }

    /// 合流の入る BS と口を変える（口は a〜d）
    pub fn set_join(&mut self, bs: &str, to: &str) {
        let to = serde_json::from_value(json!(to)).ok();
        if let Block::Join { splitter, port, .. } = &mut self.block {
            *splitter = bs.to_string();
            if let Some(q) = to {
                *port = q;
            }
        }
    }
}

/// BS の `at` を外す
pub fn clear_at(p: &mut Pick) {
    if let Block::Splitter { spec, .. } = &mut p.block {
        spec.at = None;
    }
}

/// 組合せの BS の id（木の順）
pub fn splitter_ids(combo: &Combo) -> Vec<String> {
    combo
        .ids_all()
        .into_iter()
        .filter(|(l, _)| combo.get(l).is_some_and(|p| p.kind == ElemKind::Splitter))
        .map(|(_, id)| id)
        .collect()
}

/// BS の `at`（大域の座標の置き方）の JSON の値: [原点 x・y・z, 傾き x・y・z]
pub fn at_values(p: &Pick) -> Option<[f64; 6]> {
    let Block::Splitter { spec, .. } = &p.block else {
        return None;
    };
    let a = serde_json::to_value(spec.at.as_ref()?).ok()?;
    let f = |v: &Value, i: usize| v.get(i).and_then(Value::as_f64).unwrap_or(0.0);
    Some([
        f(&a["o"], 0),
        f(&a["o"], 1),
        f(&a["o"], 2),
        f(&a["tilt"], 0),
        f(&a["tilt"], 1),
        f(&a["tilt"], 2),
    ])
}

pub fn set_at(p: &mut Pick, v: [f64; 6]) {
    let at = json!({ "o": [v[0], v[1], v[2]], "tilt": [v[3], v[4], v[5]] });
    if let (Block::Splitter { spec, .. }, Ok(at)) = (&mut p.block, serde_json::from_value(at)) {
        spec.at = Some(at);
    }
}

/// 場所 loc の BS を、今の置き方 frames（BS の id → 置き方）で大域に置く。BS の偏心・傾きは置き方に入っているので
/// 外す（`at` とは一緒に書けない）
pub fn place_at(
    combo: &mut Combo,
    loc: &[usize],
    frames: &std::collections::BTreeMap<String, lensbench_project::At>,
) -> Result<(), String> {
    let id = combo
        .ids_all()
        .into_iter()
        .find(|(l, _)| l == loc)
        .map(|(_, id)| id)
        .ok_or_else(|| tr("The beam splitter is no longer there").to_string())?;
    let f = frames
        .get(&id)
        .ok_or_else(|| format!("BS {id}: {}", tr("not on any path")))?;
    let p = combo
        .get_mut(loc)
        .filter(|p| p.kind == ElemKind::Splitter)
        .ok_or_else(|| tr("The beam splitter is no longer there").to_string())?;
    let r = |x: f64| (x * 1e9).round() / 1e9;
    set_at(
        p,
        [f.o[0], f.o[1], f.o[2], f.tilt[0], f.tilt[1], f.tilt[2]].map(r),
    );
    p.set_decenter([0.0; 2]);
    p.set_tilt([0.0; 3]);
    Ok(())
}
