//! ブロックの id の決まり（[`check_ids`]）

use crate::model::block_id;
use crate::Block;

/// ブロックの id の決まり: `/`（取り込みの中のブロックへの道の区切り）・`:`（値の住所の面の区切り）を含まない、前後に
/// 空白が無い、木の全体（群の中・BS の口の先・取り込みの群）で重ならない。無名（空）は何個でもよい
pub(crate) fn check_ids(blocks: &[Block]) -> lensbench_core::Result<()> {
    fn walk<'x>(blocks: &'x [Block], out: &mut Vec<&'x str>) {
        for b in blocks {
            out.push(block_id(b));
            match b {
                Block::Group { blocks, .. } => walk(blocks, out),
                Block::Splitter { spec, .. } => {
                    for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(l, out);
                    }
                }
                Block::Import { groups, .. } => out.extend(groups.iter().map(|g| g.id.as_str())),
                _ => {}
            }
        }
    }
    let mut ids = Vec::new();
    walk(blocks, &mut ids);
    let bad = |m: String| {
        lensbench_core::Error::Invalid(m).with_code(lensbench_core::error::code::BAD_ID)
    };
    let mut seen = std::collections::HashSet::new();
    for id in ids.into_iter().filter(|id| !id.is_empty()) {
        if id.contains(['/', ':']) {
            return Err(bad(format!(
                "block id {id:?}: an id can't contain / or : (/ goes into an import, : separates a surface)"
            )));
        }
        if id.trim() != id {
            return Err(bad(format!(
                "block id {id:?}: an id can't start or end with a space"
            )));
        }
        if !seen.insert(id) {
            return Err(bad(format!("block id {id} is used twice or more")));
        }
    }
    Ok(())
}
