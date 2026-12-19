//! 組合せの窓の道具の列（光束・面の仕上げ）が描く文書の読み口と、変えた一覧の文書の操作。
//! 光束はプロジェクトの `beams`、仕上げは要素の面・玉の縁・機構部品の項目に書いたもの（一覧は
//! [`lensbench_project::finish_json`] の形で集めた見え方）

use lensbench_project::doc_ops::{self, DocOp};
use lensbench_project::finish::FinishSpec;
use lensbench_project::{Beam, Block, Project};
use serde_json::{Map, Value};

/// 要素のブロックの `type`（[`lensbench_project::Block`] の空気・群・検出器のほか）
pub const ELEMS: [&str; 9] = [
    "lens", "stop", "mirror", "surfaces", "import", "splitter", "prism", "join", "pass",
];

/// 文書 p の要素のブロック（空気・群・検出器を除き、群の中と BS の口の先も）の id と種類（`type`）を、id のある
/// ものだけ文書の順に
pub fn elem_types(p: &Project) -> Vec<(String, String)> {
    // 型のまま辿る（図・欄が毎画面読むので、ブロックを JSON にしない）。順は JSON の
    // `lensbench_project::BLOCK_LISTS`（群の中、BS の口 B・C・D の先）と同じ
    fn walk(bs: &[Block], out: &mut Vec<(String, String)>) {
        for b in bs {
            // 検出器のブロックは登録した種類の名前を `type` に持つ（組合せでは要素でなく系の検出器）
            let ty = b.type_name();
            if ELEMS.contains(&ty) && !b.id().is_empty() {
                out.push((b.id().to_string(), ty.to_string()));
            }
            match b {
                Block::Group { blocks, .. } => walk(blocks, out),
                Block::Splitter { spec, .. } => {
                    for k in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(k, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&p.blocks, &mut out);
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

/// 光束の `turn` で面を折り返せる BS の id とその面（群の外の BS。群の中の BS では折り返せない）
pub fn bs_faces(p: &Project) -> Vec<(String, Vec<lensbench_project::BsFace>)> {
    fn walk(bs: &[Block], out: &mut Vec<(String, Vec<lensbench_project::BsFace>)>) {
        for b in bs {
            if let Block::Splitter { id, spec, .. } = b {
                let f = spec.turn_faces();
                if !id.is_empty() && !f.is_empty() {
                    out.push((id.clone(), f));
                }
                for k in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    walk(k, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(&p.blocks, &mut out);
    out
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
