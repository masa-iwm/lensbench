//! 組合せの最後の検出器（プロジェクトの検出器のブロック [`DetectorBlock`] をそのまま持つ）

use serde_json::{json, Map, Value};

pub use lensbench_project::DetectorBlock;

/// 種類 kind の新しい検出器のブロック。項目は種類ごとの既定で、要る項目のある組み込みのカメラだけは、書ける形の
/// 仮の値（画素 5 µm・1000 × 1000・量子効率 1。どの機種でもない丸い値）で始める
pub fn new_detector(kind: &str) -> DetectorBlock {
    let params = if kind == lensbench_project::light::CAMERA {
        match json!({"sensor": {"pixel_um": 5, "pixels": [1000, 1000], "qe": 1}}) {
            Value::Object(m) => m,
            _ => Map::new(),
        }
    } else {
        Map::new()
    };
    DetectorBlock {
        kind: kind.to_string(),
        id: String::new(),
        params,
    }
}

/// 「.」でつないだ名前を入れ子のオブジェクトに（`mla.pitch` → {"mla": {"pitch": …}}）
pub fn nest(m: &Map<String, Value>) -> Value {
    let mut root = Map::new();
    for (k, v) in m {
        let parts: Vec<&str> = k.split('.').collect();
        let mut cur = &mut root;
        for p in &parts[..parts.len() - 1] {
            cur = cur
                .entry(p.to_string())
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .expect("入れ子はオブジェクト");
        }
        cur.insert(parts[parts.len() - 1].to_string(), v.clone());
    }
    Value::Object(root)
}
