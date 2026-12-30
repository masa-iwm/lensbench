//! ブロックの共通の項目を種類によらず読み書きする（id・置き方）

use crate::model::{kids, Block, Place};

impl Block {
    /// 置き方（ON/OFF・偏心・傾き。持てる種類だけ）
    pub fn place(&self) -> Option<&Place> {
        match self {
            Block::Lens { place, .. }
            | Block::Surfaces { place, .. }
            | Block::Import { place, .. }
            | Block::Splitter { place, .. }
            | Block::Prism { place, .. }
            | Block::Stop { place, .. }
            | Block::Mirror { place, .. }
            | Block::Group { place, .. } => Some(place),
            _ => None,
        }
    }

    pub fn place_mut(&mut self) -> Option<&mut Place> {
        match self {
            Block::Lens { place, .. }
            | Block::Surfaces { place, .. }
            | Block::Import { place, .. }
            | Block::Splitter { place, .. }
            | Block::Prism { place, .. }
            | Block::Stop { place, .. }
            | Block::Mirror { place, .. }
            | Block::Group { place, .. } => Some(place),
            _ => None,
        }
    }

    /// id
    pub fn id(&self) -> &str {
        match self {
            Block::Lens { id, .. }
            | Block::Air { id, .. }
            | Block::Stop { id, .. }
            | Block::Mirror { id, .. }
            | Block::Surfaces { id, .. }
            | Block::Import { id, .. }
            | Block::Splitter { id, .. }
            | Block::Prism { id, .. }
            | Block::Group { id, .. }
            | Block::Join { id, .. }
            | Block::Pass { id, .. } => id,
            Block::Detector(d) => &d.id,
        }
    }

    pub fn id_mut(&mut self) -> &mut String {
        match self {
            Block::Lens { id, .. }
            | Block::Air { id, .. }
            | Block::Stop { id, .. }
            | Block::Mirror { id, .. }
            | Block::Surfaces { id, .. }
            | Block::Import { id, .. }
            | Block::Splitter { id, .. }
            | Block::Prism { id, .. }
            | Block::Group { id, .. }
            | Block::Join { id, .. }
            | Block::Pass { id, .. } => id,
            Block::Detector(d) => &mut d.id,
        }
    }

    /// 種類の名前（JSON の `type`）
    pub fn type_name(&self) -> &str {
        match self {
            Block::Lens { .. } => "lens",
            Block::Air { .. } => "air",
            Block::Stop { .. } => "stop",
            Block::Mirror { .. } => "mirror",
            Block::Surfaces { .. } => "surfaces",
            Block::Import { .. } => "import",
            Block::Splitter { .. } => "splitter",
            Block::Prism { .. } => "prism",
            Block::Group { .. } => "group",
            Block::Join { .. } => "join",
            Block::Pass { .. } => "pass",
            Block::Detector(d) => &d.kind,
        }
    }
}

/// id の無い群のブロックに id を振る（`G1`・`G2` … の、文書のどの id とも重ならない最初の名前。並びの順）。
/// 開いた文書の群は必ず id を持ち、文書の操作は id で群を指す。振った数を返す
pub fn name_groups(blocks: &mut [Block]) -> usize {
    fn taken(bs: &[Block], out: &mut std::collections::BTreeSet<String>) {
        for b in bs {
            out.insert(b.id().to_string());
            if let Block::Import { groups, .. } = b {
                out.extend(groups.iter().map(|g| g.id.clone()));
            }
            match b {
                Block::Group { blocks, .. } => taken(blocks, out),
                Block::Splitter { spec, .. } => {
                    for k in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        taken(k, out);
                    }
                }
                _ => {}
            }
        }
    }
    fn go(bs: &mut [Block], used: &mut std::collections::BTreeSet<String>, n: &mut usize) {
        for b in bs {
            let kids: Vec<&mut Vec<Block>> = match b {
                Block::Group { id, blocks, .. } => {
                    if id.is_empty() {
                        *id = (1..)
                            .map(|k| format!("G{k}"))
                            .find(|x| !used.contains(x))
                            .expect("名前");
                        used.insert(id.clone());
                        *n += 1;
                    }
                    vec![blocks]
                }
                Block::Splitter { spec, .. } => {
                    vec![&mut spec.ports.b, &mut spec.ports.c, &mut spec.ports.d]
                }
                _ => Vec::new(),
            };
            for k in kids {
                go(k, used, n);
            }
        }
    }
    let mut used = std::collections::BTreeSet::new();
    taken(blocks, &mut used);
    let mut n = 0;
    go(blocks, &mut used, &mut n);
    n
}

/// ブロックを全部（群の中・BS の枝の中も）、書いた順に見る
pub fn each_block<'a>(blocks: &'a [Block], f: &mut impl FnMut(&'a Block)) {
    for b in blocks {
        f(b);
        for k in kids(b) {
            each_block(k, f);
        }
    }
}
