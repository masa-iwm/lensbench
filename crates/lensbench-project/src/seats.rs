//! 展開中のブロックの鍵。並びは写され（BS・群）、カタログの品の中身は通るたびに読み直されるので、アドレスでは往路と復路の
//! 同じブロックを引けない。木の位置と、品の中なら品の所からの道で引く
use crate::blocks::Ctx;
use crate::Block;
use std::collections::HashMap;
use std::sync::Arc;

impl Ctx<'_, '_> {
    /// ブロックの鍵（往路と復路・写した並び・読み直した品の中でも同じ）
    pub(crate) fn block_key(&self, b: &Block) -> String {
        let a = b as *const Block as usize;
        match (self.nodes.get(&a), self.inside.get(&a)) {
            (Some(n), _) => format!("{n:?}"),
            (None, Some(k)) => k.clone(),
            (None, None) => format!("@{a}"),
        }
    }

    /// 取り込みのブロック b で読んだ品の中身 g の、中のブロックまでの全部に鍵を付ける
    pub(crate) fn seat_item(&mut self, b: &Block, g: &Block) {
        fn walk(b: &Block, key: String, out: &mut HashMap<usize, String>) {
            for (k, v) in crate::model::kids(b).into_iter().enumerate() {
                for (i, x) in v.iter().enumerate() {
                    walk(x, format!("{key}/{k}.{i}"), out);
                }
            }
            out.insert(b as *const Block as usize, key);
        }
        walk(g, format!("{}/item", self.block_key(b)), &mut self.inside);
    }

    /// 品を取り込むブロック b を置いた所（[`Self::item_at`]）
    pub(crate) fn item_place(&self, b: &Block) -> String {
        self.nodes
            .get(&(b as *const Block as usize))
            .map(|n| format!("{n:?}"))
            .unwrap_or_default()
    }

    /// 並び v のブロック（入れ子の群・BS の腕も）の木の位置を out に写す
    pub(crate) fn copy_nodes(
        &self,
        v: &[Block],
        out: &mut HashMap<usize, crate::expand::NodePath>,
    ) {
        for b in v {
            if let Some(n) = self.nodes.get(&(b as *const Block as usize)) {
                out.insert(b as *const Block as usize, n.clone());
            }
            match b {
                Block::Group { blocks, .. } => self.copy_nodes(blocks, out),
                Block::Splitter { spec, .. } => {
                    for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        self.copy_nodes(l, out);
                    }
                }
                _ => {}
            }
        }
    }

    /// 並びの写し（各ブロックの鍵・木の位置は元と同じ）
    pub(crate) fn copy_list(&mut self, v: &[Block]) -> Arc<Vec<Block>> {
        let copy = Arc::new(v.to_vec());
        self.alias_nodes(v, &copy);
        self.split.kept.push(copy.clone());
        copy
    }

    /// 写したブロックの並び copy（from の写し）の各ブロックを、元と同じ木の位置にする（入れ子の群・BS の腕も）
    pub(crate) fn alias_nodes(&mut self, from: &[Block], copy: &[Block]) {
        for (a, b) in from.iter().zip(copy) {
            if let Some(n) = self.nodes.get(&(a as *const Block as usize)).cloned() {
                self.nodes.insert(b as *const Block as usize, n);
            }
            if let Some(n) = self.inside.get(&(a as *const Block as usize)).cloned() {
                self.inside.insert(b as *const Block as usize, n);
            }
            match (a, b) {
                (Block::Group { blocks: x, .. }, Block::Group { blocks: y, .. }) => {
                    self.alias_nodes(x, y)
                }
                (Block::Splitter { spec: x, .. }, Block::Splitter { spec: y, .. }) => {
                    for (l, m) in [
                        (&x.ports.b, &y.ports.b),
                        (&x.ports.c, &y.ports.c),
                        (&x.ports.d, &y.ports.d),
                    ] {
                        self.alias_nodes(l, m);
                    }
                }
                _ => {}
            }
        }
    }
}
