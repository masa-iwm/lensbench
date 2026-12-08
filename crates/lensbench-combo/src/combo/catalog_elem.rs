//! カタログの玉の要素（[`ElemKind::Catalog`]）: 玉のブロック（`source` の `vendor`・`part`）か、ユーザーカタログの
//! 項目のブロック（`user` の `catalog`・`item`）をそのまま持つ（文書モデル 3 段目）。型番・ファイルはブロックから読む

use serde_json::{json, Value};

use super::{ElemKind, Pick};

impl Pick {
    /// 社のカタログの玉（vendor の part）
    pub fn new_catalog(vendor: &str, part: &str) -> Pick {
        let mut p = Pick::new(ElemKind::Catalog);
        p.extra = json!({ "type": "lens", "source": { "vendor": vendor, "part": part } });
        p
    }

    /// ユーザーカタログ（lensbench 形式のファイル file）の項目 item
    pub fn new_user_item(file: &str, item: &str) -> Pick {
        let mut p = Pick::new(ElemKind::Catalog);
        p.extra = json!({ "type": "user", "catalog": file, "item": item });
        p
    }

    /// ユーザーカタログの項目か（群として入るので、反転・前面の絞りを持たない）
    pub fn is_user_item(&self) -> bool {
        self.kind == ElemKind::Catalog && self.extra["type"] == "user"
    }

    /// 型番（カタログの玉はブロックの part・item、カタログの鏡・BS は欄）
    pub fn part_no(&self) -> &str {
        match self.kind {
            ElemKind::Catalog if self.is_user_item() => str_of(&self.extra["item"]),
            ElemKind::Catalog => str_of(&self.extra["source"]["part"]),
            _ => &self.part,
        }
    }

    /// 社の名前（カタログの玉はブロックの vendor。ユーザーカタログの項目はブロックに無いので欄
    /// （GUI の view.parts に保存する））
    pub fn part_vendor(&self) -> &str {
        match self.kind {
            ElemKind::Catalog if !self.is_user_item() => str_of(&self.extra["source"]["vendor"]),
            _ => &self.vendor,
        }
    }

    /// ユーザーカタログの項目のファイル（ほかは空）
    pub fn user_file(&self) -> &str {
        if self.is_user_item() {
            str_of(&self.extra["catalog"])
        } else {
            ""
        }
    }
}

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
