//! 組合せの並び（最上位の並び・BS の口の先の並び）を行の並びとして読み書きする。群は行の範囲で、群の最後の要素の
//! 後の空気は群の後に書く（組合せの書き方）。群の端の要素を外す・入れ替える、群の端の面の並びを外すのは、並びの
//! 形（群の中と外）が変わるので、行の並びで書き換えて元の文書との差の操作にする

use crate::doc_edit::{find_block, path_to};
use lensbench_project::doc_ops::{self, DocOp};
use lensbench_project::{Block, Project};

/// 行: 要素のブロックと後の空気
#[derive(Clone)]
pub(crate) struct Item {
    pub block: Block,
    pub airs: Vec<Block>,
}

/// 群（中の並びを空にしたブロック）と、行の範囲 lo..hi
#[derive(Clone)]
struct Span {
    head: Block,
    lo: usize,
    hi: usize,
    depth: usize,
}

/// 組合せの並び 1 つの行
#[derive(Clone)]
pub(crate) struct Rows {
    /// 最初の行の前（前の絞りとその後の空気、並びの頭の空気）
    pub lead: Vec<Block>,
    pub items: Vec<Item>,
    spans: Vec<Span>,
    /// 行にならないブロック（検出器。組合せは並びの最後に書く）
    tail: Vec<Block>,
}

impl Rows {
    /// 並び list の行（先頭の skip 個のブロックは行にしない: 前の絞り）
    pub(crate) fn read(list: &[Block], skip: usize) -> Rows {
        let mut r = Rows {
            lead: list[..skip.min(list.len())].to_vec(),
            items: Vec::new(),
            spans: Vec::new(),
            tail: Vec::new(),
        };
        r.walk(&list[skip.min(list.len())..], 0);
        r
    }

    fn walk(&mut self, list: &[Block], depth: usize) {
        for b in list {
            match b {
                Block::Detector(_) => self.tail.push(b.clone()),
                Block::Air { .. } => match self.items.last_mut() {
                    Some(it) => it.airs.push(b.clone()),
                    None => self.lead.push(b.clone()),
                },
                Block::Group { blocks, .. } => {
                    let at = self.spans.len();
                    let mut head = b.clone();
                    if let Block::Group { blocks, .. } = &mut head {
                        blocks.clear();
                    }
                    self.spans.push(Span {
                        head,
                        lo: self.items.len(),
                        hi: self.items.len(),
                        depth,
                    });
                    self.walk(blocks, depth + 1);
                    self.spans[at].hi = self.items.len();
                }
                _ => self.items.push(Item {
                    block: b.clone(),
                    airs: Vec::new(),
                }),
            }
        }
    }

    /// 行の番号（要素の id）
    pub(crate) fn find(&self, id: &str) -> Option<usize> {
        self.items.iter().position(|it| it.block.id() == id)
    }

    /// 行 i を後の空気ごと外す（空になった群も外れる）
    pub(crate) fn remove(&mut self, i: usize) {
        self.items.remove(i);
        for s in &mut self.spans {
            if s.lo > i {
                s.lo -= 1;
            }
            if s.hi > i {
                s.hi -= 1;
            }
        }
    }

    /// 要素と群のブロックを、同じ id の q のブロックにする（外す操作がほかの所の参照を消した後の値）
    pub(crate) fn refresh(&mut self, q: &Project) {
        for it in &mut self.items {
            if let Some(b) = find_block(&q.blocks, it.block.id()) {
                it.block = b.clone();
            }
        }
        for s in &mut self.spans {
            if let Some(b) = find_block(&q.blocks, s.head.id()) {
                s.head = b.clone();
                if let Block::Group { blocks, .. } = &mut s.head {
                    blocks.clear();
                }
            }
        }
    }

    /// 並びに書く（群の最後の行の後の空気は群の後）
    pub(crate) fn write(&self) -> Vec<Block> {
        let mut out = self.lead.clone();
        let (blocks, tail) = self.range(0, self.items.len(), 0);
        out.extend(blocks);
        out.extend(tail);
        out.extend(self.tail.iter().cloned());
        out
    }

    /// 行 lo..hi（深さ d の群の中）のブロックと、最後の行の後の空気
    fn range(&self, lo: usize, hi: usize, d: usize) -> (Vec<Block>, Vec<Block>) {
        let mut out = Vec::new();
        let mut tail: Vec<Block> = Vec::new();
        let mut i = lo;
        while i < hi {
            out.append(&mut tail);
            let span = self
                .spans
                .iter()
                .find(|s| s.depth == d && s.lo == i && s.lo < s.hi && s.hi <= hi);
            match span {
                Some(s) => {
                    let (inner, t) = self.range(s.lo, s.hi, d + 1);
                    let mut g = s.head.clone();
                    if let Block::Group { blocks, .. } = &mut g {
                        *blocks = inner;
                    }
                    out.push(g);
                    tail = t;
                    i = s.hi;
                }
                None => {
                    out.push(self.items[i].block.clone());
                    tail.clone_from(&self.items[i].airs);
                    i += 1;
                }
            }
        }
        (out, tail)
    }
}

/// id の要素を持つ組合せの並びの鍵（最上位は空、BS の口の先は `BS/b` など）と、その並びで id を含むブロックの id
pub(crate) fn home(p: &Project, id: &str) -> Option<(String, String)> {
    let path = path_to(&p.blocks, id)?;
    path.iter()
        .rev()
        .find(|(at, ..)| at.is_empty() || at.contains('/'))
        .map(|(at, b, ..)| (at.clone(), b.clone()))
}

/// 鍵の並び（[`home`]）
pub(crate) fn list_mut<'x>(blocks: &'x mut Vec<Block>, key: &str) -> Option<&'x mut Vec<Block>> {
    let Some((bs, port)) = key.split_once('/') else {
        return key.is_empty().then_some(blocks);
    };
    match lensbench_project::find_block_mut(blocks, bs)? {
        Block::Splitter { spec, .. } => match port {
            "b" => Some(&mut spec.ports.b),
            "c" => Some(&mut spec.ports.c),
            "d" => Some(&mut spec.ports.d),
            _ => None,
        },
        _ => None,
    }
}

/// 鍵の並びの行（最上位の前の絞りは行にしない）
pub(crate) fn rows_at(p: &Project, key: &str) -> Option<Rows> {
    let mut blocks = p.blocks.clone();
    let list = list_mut(&mut blocks, key)?;
    let skip = usize::from(key.is_empty() && lensbench_project::rows::lead_stop(p));
    Some(Rows::read(list, skip))
}

/// p の鍵の並びを rows にした文書
pub(crate) fn with_rows(p: &Project, key: &str, rows: &Rows) -> Option<Project> {
    let mut q = p.clone();
    *list_mut(&mut q.blocks, key)? = rows.write();
    Some(q)
}

/// 要素 id を後の空気ごと外す操作（組合せの `remove_chain`: 群は行の範囲なので、群の最後の要素なら群の後の空気を
/// 外し、群の中の前の要素の後の空気が群の後に出る。空になった群は群ごと）。外す前に rows を書き換える edit を当てる
/// （面の並びを外すときの間隔の足し込み）
pub(crate) fn remove_ops(
    p: &Project,
    id: &str,
    edit: impl FnOnce(&mut Rows, usize),
) -> Option<Vec<DocOp>> {
    let (key, _) = home(p, id)?;
    let mut rows = rows_at(p, &key)?;
    let i = rows.find(id)?;
    // 消すブロック: 要素、空になる群は外の群まで、id のある後の空気（指す参照も消す）
    let path = path_to(&p.blocks, id)?;
    let mut target = path.len() - 1;
    while path[target].2 && path[target].3 {
        let at = &path[target].0;
        if at.is_empty() || at.contains('/') {
            break;
        }
        match path.iter().position(|e| &e.1 == at) {
            Some(g) => target = g,
            None => break,
        }
    }
    let mut ops = vec![DocOp::RemoveBlock {
        block: path[target].1.clone(),
        air: false,
    }];
    for a in &rows.items[i].airs {
        if !a.id().is_empty() {
            ops.push(DocOp::RemoveBlock {
                block: a.id().to_string(),
                air: false,
            });
        }
    }
    edit(&mut rows, i);
    rows.remove(i);
    let q1 = doc_ops::apply(p, &ops).ok()?;
    rows.refresh(&q1);
    let q2 = with_rows(&q1, &key, &rows)?;
    ops.extend(doc_ops::diff(&q1, &q2).ok()?);
    Some(ops)
}

/// 要素 id を同じ組合せの並びの前（dir < 0）・後の行と後の空気ごと入れ替える操作（組合せの `swap_chain`: 群は行の
/// 範囲なので、群の端の要素は隣の行と群を入れ替わる）。並びの端・分岐した BS は None
pub(crate) fn swap_rows_ops(p: &Project, id: &str, dir: i32) -> Option<Vec<DocOp>> {
    let (key, _) = home(p, id)?;
    let mut rows = rows_at(p, &key)?;
    let i = rows.find(id)?;
    let j = if dir < 0 { i.checked_sub(1)? } else { i + 1 };
    let branched = |b: &Block| matches!(b, Block::Splitter { spec, .. } if !spec.ports.is_empty());
    if branched(&rows.items.get(j)?.block) || branched(&rows.items[i].block) {
        return None;
    }
    rows.items.swap(i, j);
    let q = with_rows(p, &key, &rows)?;
    doc_ops::diff(p, &q).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 例題の組合せの文書の並び（最上位・BS の口の先）は、行の並びに読んで書き戻すと同じ（群の最後の要素の後の空気は
    /// 群の後に書く形）
    #[test]
    fn rows_write_back_the_combination_lists() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
        let mut n = 0;
        for e in std::fs::read_dir(&dir).unwrap() {
            let f = e.unwrap().path();
            let Ok(v) = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()) else {
                continue;
            };
            let Ok(mut c) = crate::combo::Combo::from_project(&v, &dir) else {
                continue;
            };
            c.freeze_ids();
            let Ok(p) = c.to_project() else { continue };
            let mut keys = vec![String::new()];
            let mut stack: Vec<&Block> = p.blocks.iter().collect();
            while let Some(b) = stack.pop() {
                match b {
                    Block::Group { blocks, .. } => stack.extend(blocks),
                    Block::Splitter { spec, .. } if !spec.ports.is_empty() => {
                        keys.extend(["b", "c", "d"].map(|k| format!("{}/{k}", b.id())));
                        stack.extend(
                            spec.ports
                                .b
                                .iter()
                                .chain(&spec.ports.c)
                                .chain(&spec.ports.d),
                        );
                    }
                    _ => {}
                }
            }
            for k in keys {
                let r = rows_at(&p, &k).unwrap();
                let q = with_rows(&p, &k, &r).unwrap();
                assert_eq!(
                    serde_json::to_value(&q).unwrap(),
                    serde_json::to_value(&p).unwrap(),
                    "{} {k}",
                    f.display()
                );
                n += 1;
            }
        }
        assert!(n > 40, "{n}");
    }
}
