//! 合流（`join`）の要素と、BS を大域の座標に置く（`at`）値

use crate::combo::prelude::*;
use lensbench_project::Block;
use serde_json::{json, Value};

/// 合流の口（BS の口 A・B・C・D）
pub const PORTS: [&str; 4] = ["a", "b", "c", "d"];

/// 合流のブロック（要素のブロック [`lensbench_project::Block`] に）
pub trait JoinEdit {
    /// 合流の要素（BS splitter の口 port へ入る）
    fn join(splitter: &str, port: &str) -> Block;
    /// 合流の入る BS の id と口（a〜d）
    fn join_target(&self) -> Option<(String, String)>;
    /// 合流の入る BS と口を変える（口は a〜d）
    fn set_join(&mut self, bs: &str, to: &str);
}

impl JoinEdit for Block {
    fn join(splitter: &str, port: &str) -> Block {
        super::raw::read_block(&json!({ "type": "join", "splitter": splitter, "port": port }))
            .expect("join block")
    }

    fn join_target(&self) -> Option<(String, String)> {
        let Block::Join { splitter, port, .. } = self else {
            return None;
        };
        let port = serde_json::to_value(port).ok()?.as_str()?.to_string();
        Some((splitter.clone(), port))
    }

    fn set_join(&mut self, bs: &str, to: &str) {
        let to = serde_json::from_value(json!(to)).ok();
        if let Block::Join { splitter, port, .. } = self {
            *splitter = bs.to_string();
            if let Some(q) = to {
                *port = q;
            }
        }
    }
}

/// BS の `at` を外す
pub fn clear_at(p: &mut Block) {
    if let Block::Splitter { spec, .. } = p {
        spec.at = None;
    }
}

/// BS の `at`（大域の座標の置き方）の JSON の値: [原点 x・y・z, 傾き x・y・z]
pub fn at_values(p: &Block) -> Option<[f64; 6]> {
    let Block::Splitter { spec, .. } = p else {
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

pub fn set_at(p: &mut Block, v: [f64; 6]) {
    let at = json!({ "o": [v[0], v[1], v[2]], "tilt": [v[3], v[4], v[5]] });
    if let (Block::Splitter { spec, .. }, Ok(at)) = (p, serde_json::from_value(at)) {
        spec.at = Some(at);
    }
}

/// BS の要素 p を、今の置き方 f（[`lensbench_project::splitter_frames`]）で大域に置く。BS の偏心・傾きは置き方に
/// 入っているので外す（`at` とは一緒に書けない）
pub fn put_at(p: &mut Block, f: &lensbench_project::At) {
    let r = |x: f64| (x * 1e9).round() / 1e9;
    set_at(
        p,
        [f.o[0], f.o[1], f.o[2], f.tilt[0], f.tilt[1], f.tilt[2]].map(r),
    );
    p.set_decenter([0.0; 2]);
    p.set_tilt([0.0; 3]);
}
