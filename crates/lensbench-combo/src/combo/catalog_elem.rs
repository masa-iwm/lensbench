//! カタログの玉の要素（[`ElemKind::Catalog`]）: 玉のブロック（`source` の `vendor`・`part`）か、ユーザーカタログの
//! 項目のブロック（`user` の `catalog`・`item`）をそのまま持つ（文書モデル 3 段目）。型番・ファイルはブロックから読む

use lensbench_project::{Block, LensSource};

use super::{ElemKind, Pick};

impl Pick {
    /// 社のカタログの玉（vendor の part）
    pub fn new_catalog(vendor: &str, part: &str) -> Pick {
        let mut p = Pick::new(ElemKind::Catalog);
        p.block = Block::Lens {
            id: String::new(),
            source: LensSource::Catalog {
                vendor: vendor.into(),
                part: part.into(),
            },
            reversed: false,
            stop: false,
            place: Default::default(),
            faces: Default::default(),
        };
        p
    }

    /// ユーザーカタログ（lensbench 形式のファイル file）の項目 item
    pub fn new_user_item(file: &str, item: &str) -> Pick {
        let mut p = Pick::new(ElemKind::Catalog);
        p.block = Block::User {
            id: String::new(),
            catalog: file.into(),
            item: item.into(),
            place: Default::default(),
            faces: Default::default(),
        };
        p
    }

    /// ユーザーカタログの項目か（群として入るので、反転・前面の絞りを持たない）
    pub fn is_user_item(&self) -> bool {
        self.kind == ElemKind::Catalog && matches!(self.block, Block::User { .. })
    }

    /// 型番（カタログの玉はブロックの part・item、カタログの鏡・BS は欄）
    pub fn part_no(&self) -> &str {
        match (&self.kind, &self.block) {
            (ElemKind::Catalog, Block::User { item, .. }) => item,
            (
                ElemKind::Catalog,
                Block::Lens {
                    source: LensSource::Catalog { part, .. },
                    ..
                },
            ) => part,
            (ElemKind::Catalog, _) => "",
            _ => &self.part,
        }
    }

    /// 社の名前（カタログの玉はブロックの vendor。ユーザーカタログの項目はブロックに無いので欄
    /// （GUI の view.parts に保存する））
    pub fn part_vendor(&self) -> &str {
        match (&self.kind, &self.block) {
            (
                ElemKind::Catalog,
                Block::Lens {
                    source: LensSource::Catalog { vendor, .. },
                    ..
                },
            ) => vendor,
            (ElemKind::Catalog, Block::Lens { .. }) => "",
            _ => &self.vendor,
        }
    }

    /// ユーザーカタログの項目のファイル（ほかは空）
    pub fn user_file(&self) -> &str {
        match (&self.kind, &self.block) {
            (ElemKind::Catalog, Block::User { catalog, .. }) => catalog,
            _ => "",
        }
    }
}
