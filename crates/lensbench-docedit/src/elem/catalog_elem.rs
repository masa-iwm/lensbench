//! カタログの玉の要素（[`ElemKind::Catalog`]）: 玉のブロック（`source` の `vendor`・`part`）か、ユーザーカタログの
//! 項目のブロック（`user` の `catalog`・`item`）をそのまま持つ（文書モデル 3 段目）。型番・ファイルはブロックから読む

use crate::elem::prelude::*;
use lensbench_project::{Block, ImportSource, LensSource, PartRef, UserRef};

use super::ElemKind;

/// カタログの玉・品の要素の欄（要素のブロック [`lensbench_project::Block`] に）
pub trait CatalogEdit {
    /// 社のカタログの玉（vendor の part）
    fn new_catalog(vendor: &str, part: &str) -> Block;
    /// ユーザーカタログ（lensbench 形式のファイル file）の項目 item
    fn new_user_item(file: &str, item: &str) -> Block;
    /// 登録されたカタログの lensbench 形式の品（vendor の part。パスを書かない）
    fn new_catalog_item(vendor: &str, part: &str) -> Block;
    /// lensbench 形式の品（ユーザーカタログの項目か登録されたカタログの品）か（群として入るので、前面の
    /// 絞りを持たない）
    fn is_user_item(&self) -> bool;
    /// 型番（カタログの玉・品・鏡の出どころ。ほかとそのまま持つブロックは空）
    fn part_no(&self) -> String;
    /// 社の名前（カタログの玉・鏡はブロックの出どころ。ユーザーカタログの項目はカタログの vendor か無ければ
    /// フォルダの名前）
    fn part_vendor(&self) -> String;
    fn part(&self) -> (String, String);
    /// ユーザーカタログの項目のファイル（ほかは空）
    fn user_file(&self) -> &str;
}

impl CatalogEdit for Block {
    fn new_catalog(vendor: &str, part: &str) -> Block {
        let mut p = Block::new(ElemKind::Catalog);
        p.set_block(Block::Lens {
            id: String::new(),
            source: LensSource::Catalog {
                vendor: vendor.into(),
                part: part.into(),
            },
            reversed: false,
            edge: None,
            at: None,
            place: Default::default(),
            faces: Default::default(),
        });
        p
    }

    fn new_user_item(file: &str, item: &str) -> Block {
        let mut p = Block::new(ElemKind::Catalog);
        p.set_block(Block::Import {
            id: String::new(),
            source: ImportSource::User(UserRef {
                path: file.into(),
                item: item.into(),
            }),
            groups: Vec::new(),
            set: Default::default(),
            reversed: false,
            place: Default::default(),
            faces: Default::default(),
        });
        p
    }

    fn new_catalog_item(vendor: &str, part: &str) -> Block {
        let mut p = Block::new(ElemKind::Catalog);
        p.set_block(Block::Import {
            id: String::new(),
            source: ImportSource::Catalog(PartRef {
                vendor: vendor.into(),
                part: part.into(),
            }),
            groups: Vec::new(),
            set: Default::default(),
            reversed: false,
            place: Default::default(),
            faces: Default::default(),
        });
        p
    }

    fn is_user_item(&self) -> bool {
        self.kind() == ElemKind::Catalog && self.item_source().is_some()
    }

    fn part_no(&self) -> String {
        self.part().1
    }

    fn part_vendor(&self) -> String {
        self.part().0
    }

    fn part(&self) -> (String, String) {
        crate::row_view::part(self).unwrap_or_default()
    }

    fn user_file(&self) -> &str {
        match (&self.kind(), self) {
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
