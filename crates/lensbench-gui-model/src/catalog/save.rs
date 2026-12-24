//! 組合せの要素・範囲か機構部品をユーザーカタログ（lensbench 形式の .json）に保存する窓の欄と、serve への頼み
//! （`catalog_add`・`catalog_items`・`catalog_edit` の params）。窓を描く・頼む・答えを渡すのは使う側

use lensbench_docedit::doc_view::DocView;
use lensbench_gui_base::i18n::tr;
use lensbench_project::catalog_spec::ItemKind;
use serde_json::{json, Value};

use super::category_label;

/// カタログの項目（一覧の 1 行）
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub name: String,
    pub description: String,
    pub blocks: usize,
    /// 名前・説明を書き換え中の値
    pub new_name: String,
    pub new_desc: String,
}

impl Item {
    /// 名前・説明を変えて、保存できるか
    pub fn changed(&self) -> bool {
        let name = self.new_name.trim();
        !name.is_empty() && (name != self.name || self.new_desc != self.description)
    }

    /// カタログ `catalog` のこの項目の名前・説明を変える `catalog_edit` の params
    pub fn change(&self, catalog: &str) -> Value {
        let mut v = self.edit(catalog, false);
        v["rename"] = json!(self.new_name.trim());
        v["description"] = json!(self.new_desc);
        v
    }

    /// この項目を消す `catalog_edit` の params
    pub fn delete(&self, catalog: &str) -> Value {
        self.edit(catalog, true)
    }

    fn edit(&self, catalog: &str, delete: bool) -> Value {
        json!({ "catalog": catalog, "name": self.name, "delete": delete })
    }
}

/// 保存の窓の欄
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SaveDraft {
    /// 範囲（要素の番号、両端を含む）
    pub from: usize,
    pub to: usize,
    pub catalog: String,
    pub name: String,
    pub description: String,
    pub vendor: String,
    pub replace: bool,
    /// 機構部品を保存する（部品の名前。None は要素の範囲）
    pub mech: Option<String>,
    /// 機構部品の品の種類
    pub kind: Option<ItemKind>,
    /// 読んだカタログの項目（`listed` の一覧）
    pub items: Vec<Item>,
    /// items を読んだカタログ
    pub listed: String,
}

impl SaveDraft {
    /// 要素 k を保存する
    pub fn element(&mut self, k: usize, view: &DocView) {
        (self.from, self.to) = (k, k);
        self.mech = None;
        if k < view.len() {
            self.name = view.label(k);
        }
    }

    /// 機構部品 name を品として保存する（種類 kind は今の品の種類）
    pub fn part(&mut self, name: &str, kind: Option<ItemKind>) {
        self.mech = Some(name.to_string());
        self.kind = kind;
        self.name = name.to_string();
    }

    /// 範囲を、保存できる並び（最上位。BS の口の先は除く）の `n` 個に収める
    pub fn clamp(&mut self, n: usize) {
        self.from = self.from.min(n.saturating_sub(1));
        self.to = self.to.clamp(self.from, n.saturating_sub(1).max(self.from));
    }

    /// カタログのファイル
    pub fn file(&self) -> &str {
        self.catalog.trim()
    }

    /// カタログの項目をまだ読んでいなければ、`catalog_items` の params
    pub fn unread(&self) -> Option<Value> {
        (!self.file().is_empty() && self.listed != self.file()).then(|| self.list())
    }

    /// 項目を読む `catalog_items` の params
    pub fn list(&self) -> Value {
        json!({ "catalog": self.file() })
    }

    /// 項目を読んだカタログか
    pub fn is_listed(&self) -> bool {
        !self.listed.is_empty() && self.listed == self.file()
    }

    /// serve の一覧・保存・変更の結果（`catalog_items` と同じ形）を受け取る
    pub fn take(&mut self, v: &Value) {
        self.listed = v["catalog"].as_str().unwrap_or_default().to_string();
        if let Some(x) = v["vendor"].as_str() {
            self.vendor = x.to_string();
        }
        let item = |x: &Value| {
            let name = x["name"].as_str().unwrap_or_default().to_string();
            let description = x["description"].as_str().unwrap_or_default().to_string();
            Item {
                new_name: name.clone(),
                new_desc: description.clone(),
                name,
                description,
                blocks: x["blocks"].as_u64().unwrap_or(0) as usize,
            }
        };
        let items = v["items"].as_array().into_iter().flatten();
        self.items = items.map(item).collect();
    }

    /// 同じ名前の項目がある
    pub fn exists(&self) -> bool {
        self.is_listed() && self.items.iter().any(|i| i.name == self.name.trim())
    }

    /// 保存する `catalog_add` の params（欄が足りないか、同じ名前の項目を置き換えないなら None）。`ids` は要素の id
    pub fn request(&self, ids: &[String]) -> Option<Value> {
        let ok = !self.file().is_empty()
            && !self.name.trim().is_empty()
            && (!self.exists() || self.replace);
        let blocks = match (&self.mech, self.from == self.to) {
            (Some(_), _) => Vec::new(),
            (None, true) => vec![ids.get(self.from)?],
            (None, false) => vec![ids.get(self.from)?, ids.get(self.to)?],
        };
        ok.then(|| {
            json!({
                "catalog": self.file(),
                "name": self.name.trim(),
                "blocks": blocks,
                "description": self.description,
                "replace": self.replace,
                "vendor": self.vendor.trim(),
                "mech": self.mech,
                "kind": self.kind.filter(|_| self.mech.is_some()),
            })
        })
    }

    /// 面の表で変えた値のうち、品に焼き込む数
    pub fn baked(&self, view: &DocView) -> usize {
        if self.mech.is_some() {
            return 0;
        }
        (self.from..=self.to)
            .map(|k| view.base_edits(k).len())
            .sum()
    }
}

/// 機構部品の品の種類の名前（None は種類なし）
pub fn kind_text(k: Option<ItemKind>) -> &'static str {
    k.map_or(tr("(none)"), |k| {
        category_label(k.as_str()).unwrap_or(k.as_str())
    })
}

/// 選べる機構部品の品の種類
pub fn mech_kinds() -> impl Iterator<Item = Option<ItemKind>> {
    let kinds = ItemKind::ALL.into_iter().filter(|k| k.is_mech());
    std::iter::once(None).chain(kinds.map(Some))
}
