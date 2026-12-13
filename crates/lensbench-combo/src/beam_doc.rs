//! 組合せの窓の道具の列（光束・面の仕上げ）が描く文書の読み口と、変えた一覧の文書の操作。
//! 光束はプロジェクトの `beams`、仕上げは要素の面・玉の縁・機構部品の項目に書いたもの（一覧は
//! [`lensbench_project::finish_json`] の形で集めた見え方）

use lensbench_project::doc_ops::{self, DocOp};
use lensbench_project::finish::FinishSpec;
use lensbench_project::{Beam, Project};
use serde_json::{Map, Value};

/// 要素のブロックの種類（[`lensbench_project::Block`] の空気・群・検出器のほか）
const ELEMS: [&str; 9] = [
    "lens", "stop", "mirror", "surfaces", "import", "splitter", "prism", "join", "pass",
];

/// 文書 p の要素のブロック（空気・群・検出器を除き、群の中と BS の口の先も）の id と種類（`type`）を、id のある
/// ものだけ文書の順に
pub fn elem_types(p: &Project) -> Vec<(String, String)> {
    fn walk(bs: &Value, out: &mut Vec<(String, String)>) {
        for b in bs.as_array().into_iter().flatten() {
            let ty = b["type"].as_str().unwrap_or_default();
            // 検出器のブロックは登録した種類の名前を `type` に持つ（組合せでは要素でなく系の検出器）
            if ELEMS.contains(&ty) {
                if let Some(id) = b["id"].as_str().filter(|s| !s.is_empty()) {
                    out.push((id.to_string(), ty.to_string()));
                }
            }
            for k in lensbench_project::BLOCK_LISTS {
                if let Some(sub) = b.pointer(k) {
                    walk(sub, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    if let Ok(v) = serde_json::to_value(&p.blocks) {
        walk(&v, &mut out);
    }
    out
}

/// 文書 p の要素の id（[`elem_types`] の順）
pub fn elem_ids(p: &Project) -> Vec<String> {
    elem_types(p).into_iter().map(|(id, _)| id).collect()
}

/// 文書 p の玉のブロック（カタログ・自作・.zmx の玉。縁の仕上げと光束の折り返しの先）の id
pub fn lens_ids(p: &Project) -> Vec<String> {
    elem_types(p)
        .into_iter()
        .filter(|(_, ty)| ty == "lens")
        .map(|(id, _)| id)
        .collect()
}

/// 光束を v にする操作（同じなら空）
pub fn beam_ops(p: &Project, v: &[Beam]) -> Result<Vec<DocOp>, String> {
    if p.beams == v {
        return Ok(Vec::new());
    }
    let val = if v.is_empty() {
        Value::Null
    } else {
        serde_json::to_value(v).map_err(|e| e.to_string())?
    };
    let mut fields = Map::new();
    fields.insert("beams".into(), val);
    Ok(vec![DocOp::SetProject { fields }])
}

/// 文書 p の仕上げの一覧（要素の面・玉の縁・機構部品に書いたものを集めて）。読めない値は誤り
pub fn finishes(p: &Project) -> Result<Vec<FinishSpec>, String> {
    let mut v = serde_json::to_value(p).map_err(|e| e.to_string())?;
    let list = lensbench_project::finish_json::gather(&mut v);
    serde_json::from_value(Value::Array(list)).map_err(|e| e.to_string())
}

/// 仕上げを v にする操作（前の仕上げは消し、一覧の項目を要素のブロック・機構部品に書く）と、書いた後の一覧
/// （書けない項目は捨てる）。同じなら操作は空
pub fn finish_ops(p: &Project, v: &[FinishSpec]) -> Result<(Vec<DocOp>, Vec<FinishSpec>), String> {
    let mut j = serde_json::to_value(p).map_err(|e| e.to_string())?;
    lensbench_project::finish_json::gather(&mut j);
    let list = v
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    lensbench_project::finish_json::spread(&mut j, list);
    let q: Project = serde_json::from_value(j).map_err(|e| e.to_string())?;
    let ops = doc_ops::diff(p, &q)?;
    Ok((ops, finishes(&q)?))
}
