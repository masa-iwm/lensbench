//! 文書に id の無い空気の名前: 前の要素の id に `_air` を付ける（`L1_air`。ほかの id と重なれば `L1_air#2` …）。
//! 画面・設定・コマンドの引数はこの名前で空気を指す。画面が空気に id を付けるときも同じ名前にする

use std::collections::{BTreeSet, HashMap};

use crate::expand::node_paths;
use crate::{Block, NodePath};

/// 要素 owner の後の空気の名前の候補のうち、taken に無い最初のもの
pub fn air_name(taken: &BTreeSet<String>, owner: &str) -> String {
    let base = format!("{owner}_air");
    std::iter::once(base.clone())
        .chain((2..).map(|j| format!("{base}#{j}")))
        .find(|x| !taken.contains(x))
        .unwrap_or(base)
}

/// ブロックの木の id の全部（取り込みの群も。[`crate::refs::ids`] と同じ）
fn ids(v: &[Block], out: &mut BTreeSet<String>) {
    for b in v {
        out.insert(b.id().to_string());
        match b {
            Block::Group { blocks, .. } => ids(blocks, out),
            Block::Import { groups, .. } => out.extend(groups.iter().map(|g| g.id.clone())),
            Block::Splitter { spec, .. } => {
                for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    ids(l, out);
                }
            }
            _ => {}
        }
    }
}

/// ブロック b の後の空気が属する要素の id。群なら、群の中の最後の要素
fn owner(b: &Block) -> Option<&str> {
    let id = Some(b.id()).filter(|x| !x.is_empty())?;
    match b {
        Block::Air { .. } => None,
        Block::Group { blocks, .. } => owner(blocks.last()?),
        Block::Splitter { spec, .. } if !spec.ports.is_empty() => None,
        _ => Some(id),
    }
}

/// 前の要素に id が無く、名前で引けない空気の印（id に使えない字で始める）。往復の同じ空気をつなぐためだけに使う
pub(crate) const NAMELESS: char = ':';

/// 木 blocks の、id の無い空気の名前。前の要素に id が無ければ [`NAMELESS`] で始まる印
pub(crate) fn names(blocks: &[Block]) -> HashMap<NodePath, String> {
    fn walk<'a>(v: &'a [Block], out: &mut Vec<(usize, Option<&'a str>)>) {
        for (i, b) in v.iter().enumerate() {
            match b {
                Block::Air { id, .. } if id.is_empty() => {
                    let before = i.checked_sub(1).and_then(|k| owner(&v[k]));
                    out.push((b as *const Block as usize, before));
                }
                Block::Group { blocks, .. } => walk(blocks, out),
                Block::Splitter { spec, .. } => {
                    for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(l, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    walk(blocks, &mut found);
    if found.is_empty() {
        return HashMap::new();
    }
    let (mut taken, paths) = (BTreeSet::new(), node_paths(blocks));
    ids(blocks, &mut taken);
    (found.into_iter().enumerate())
        .filter_map(|(i, (k, x))| {
            let name = x.map_or_else(|| format!("{NAMELESS}{i}"), |x| air_name(&taken, x));
            Some((paths.get(&k)?.clone(), name))
        })
        .collect()
}
