//! カタログの玉の要素（[`ElemKind::Catalog`]）: 玉のブロック（`source` の `vendor`・`part`）か、ユーザーカタログの
//! 項目のブロック（`user` の `catalog`・`item`）をそのまま持つ（文書モデル 3 段目）。型番・ファイルはブロックから読む

use lensbench_project::{Block, ImportSource, LensSource, PartRef, UserRef};

use super::{ElemKind, Pick};

impl Pick {
    /// 社のカタログの玉（vendor の part）
    pub fn new_catalog(vendor: &str, part: &str) -> Pick {
        let mut p = Pick::new(ElemKind::Catalog);
        p.set_block(Block::Lens {
            id: String::new(),
            source: LensSource::Catalog {
                vendor: vendor.into(),
                part: part.into(),
            },
            reversed: false,
            edge: None,
            place: Default::default(),
            faces: Default::default(),
        });
        p
    }

    /// ユーザーカタログ（lensbench 形式のファイル file）の項目 item
    pub fn new_user_item(file: &str, item: &str) -> Pick {
        let mut p = Pick::new(ElemKind::Catalog);
        p.set_block(Block::Import {
            id: String::new(),
            source: ImportSource::User(UserRef {
                path: file.into(),
                item: item.into(),
            }),
            groups: Vec::new(),
            place: Default::default(),
            faces: Default::default(),
        });
        p
    }

    /// 登録されたカタログの lensbench 形式の品（vendor の part。パスを書かない）
    pub fn new_catalog_item(vendor: &str, part: &str) -> Pick {
        let mut p = Pick::new(ElemKind::Catalog);
        p.set_block(Block::Import {
            id: String::new(),
            source: ImportSource::Catalog(PartRef {
                vendor: vendor.into(),
                part: part.into(),
            }),
            groups: Vec::new(),
            place: Default::default(),
            faces: Default::default(),
        });
        p
    }

    /// lensbench 形式の品（ユーザーカタログの項目か登録されたカタログの品）か（群として入るので、反転・前面の
    /// 絞りを持たない）
    pub fn is_user_item(&self) -> bool {
        self.kind == ElemKind::Catalog && self.block.item_source().is_some()
    }

    /// 型番（カタログの玉はブロックの part・item、カタログの鏡・BS は欄）
    pub fn part_no(&self) -> &str {
        match (&self.kind, &self.block) {
            (ElemKind::Catalog, b) if b.user_item().is_some() => &b.user_item().unwrap().item,
            (
                ElemKind::Catalog,
                Block::Import {
                    source: ImportSource::Catalog(PartRef { part, .. }),
                    ..
                },
            ) => part,
            (
                ElemKind::Catalog,
                Block::Lens {
                    source: LensSource::Catalog { part, .. },
                    ..
                },
            ) => part,
            (ElemKind::Catalog, _) => "",
            (
                ElemKind::Mirror,
                Block::Mirror {
                    source: Some(s), ..
                },
            ) => s.name().1,
            _ => &self.part,
        }
    }

    /// 社の名前（カタログの玉・鏡・BS はブロックの出どころ。ユーザーカタログの項目はカタログの vendor か無ければ
    /// フォルダの名前）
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
            (
                ElemKind::Catalog,
                Block::Import {
                    source: ImportSource::Catalog(PartRef { vendor, .. }),
                    ..
                },
            ) => vendor,
            (
                ElemKind::Mirror,
                Block::Mirror {
                    source: Some(s), ..
                },
            ) => s.name().0,
            _ => &self.vendor,
        }
    }

    /// ユーザーカタログの項目のファイル（ほかは空）
    pub fn user_file(&self) -> &str {
        match (&self.kind, &self.block) {
            (ElemKind::Catalog, b) => b.user_item().map_or("", |u| &u.path),
            _ => "",
        }
    }
}

/// ユーザーカタログのファイル path のメーカー（カタログの vendor、無ければファイルのあるフォルダの名前。読めなければ空）
pub fn catalog_vendor(path: &str) -> String {
    let p = std::path::Path::new(path);
    match lensbench_project::UserCatalog::load_shared(p) {
        Ok(c) if !c.vendor.is_empty() => c.vendor.clone(),
        Ok(_) => lensbench_project::folder_name(p),
        Err(_) => String::new(),
    }
}
