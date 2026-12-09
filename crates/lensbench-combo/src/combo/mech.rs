//! 組合せに置く機構部品（[`MechPick`]）

use crate::fmt_num;
use crate::i18n::{tr, trf};
use lensbench_project::UserItem;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// 組合せに置く機構部品: カタログの品を、要素（ブロック id）の面に置く
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MechPick {
    pub name: String,
    /// 品: メーカー vendor があれば登録されたカタログの品（型番 item）、無ければユーザーカタログのファイル catalog の品 item
    pub vendor: String,
    pub catalog: String,
    pub item: String,
    /// 置く要素のブロック id（空なら系の最初の面）と、その要素の面（0 始まり）
    pub at: String,
    pub face: usize,
    /// 置いた面の局所座標でのずれ [mm] と傾き [deg]（x → y → z）
    pub offset: [f64; 3],
    pub tilt: [f64; 3],
    /// 保持する要素のブロック id
    pub holds: Vec<String>,
    /// 部品の座を保持する要素の前面に合わせて置く（置く要素・面の代わり）
    pub seat: bool,
    /// 前の機構部品（名前）の後ろの端につなぐ（置く要素・面・座の代わり。z はそこからのずれ）
    pub after: String,
    /// 裏返して置く（光が部品の z の大きい端から入る）
    pub reversed: bool,
}

impl MechPick {
    /// プロジェクトの mechanics の項目
    pub fn json(&self) -> Value {
        let on = (!self.at.is_empty()).then(|| json!({ "block": self.at, "surface": self.face }));
        if !self.after.is_empty() {
            let mut v = json!({ "name": self.name, "source": self.source(),
                "after": self.after, "offset": self.offset });
            if !self.holds.is_empty() {
                v["holds"] = json!(self.holds);
            }
            if self.reversed {
                v["reversed"] = json!(true);
            }
            return v;
        }
        let mut v = json!({ "name": self.name, "source": self.source(),
            "offset": self.offset, "tilt": self.tilt });
        if let Some(on) = on {
            v["on"] = on;
        }
        if !self.holds.is_empty() {
            v["holds"] = json!(self.holds);
            if self.seat {
                v["seat"] = json!(true);
            }
        }
        if self.reversed {
            v["reversed"] = json!(true);
        }
        v
    }
}

impl MechPick {
    /// プロジェクトの機構部品の `source`
    pub fn source(&self) -> lensbench_project::PartSource {
        use lensbench_project::{PartRef, PartSource, UserRef};
        match self.vendor.as_str() {
            "" => PartSource::User(UserRef {
                path: self.catalog.clone(),
                item: self.item.clone(),
            }),
            v => PartSource::Catalog(PartRef {
                vendor: v.to_string(),
                part: self.item.clone(),
            }),
        }
    }

    /// 品のカタログのファイル（登録されたカタログの品は最後に読んだ登録されたカタログから）
    pub fn catalog_file(&self) -> Option<std::path::PathBuf> {
        use lensbench_project::CatalogAccess;
        match self.vendor.as_str() {
            "" => Some(self.catalog.clone().into()),
            v => lensbench_project::Registered::last()?.item_file(v, &self.item),
        }
    }

    /// 部品の品をカタログ（更新時刻で覚えて読み直さない）から引く。Err は見つからない理由
    pub fn lookup(&self) -> Result<UserItem, String> {
        let f = self
            .catalog_file()
            .ok_or_else(|| trf("Item {} is not in {}", &[&self.item, &self.vendor]))?;
        let c = lensbench_project::UserCatalog::load_shared(&f)
            .map_err(|e| trf("Cannot read the catalog {} ({})", &[&f.display(), &e]))?;
        let k = self.item.trim().to_uppercase();
        c.items
            .iter()
            .find(|(n, _)| n.trim().to_uppercase() == k)
            .map(|(_, it)| it.clone())
            .ok_or_else(|| trf("Item {} is not in {}", &[&self.item, &f.display()]))
    }

    /// 置いた所の 1 行（要素・面・z、つなぎ・座・反転）
    pub fn placement(&self) -> String {
        let z = fmt_num(self.offset[2]);
        let mut t = if !self.after.is_empty() {
            trf("Connected after {}, z {} mm", &[&self.after, &z])
        } else if self.seat && !self.holds.is_empty() {
            trf("Seated on {}, z {} mm", &[&self.holds[0], &z])
        } else if self.at.is_empty() {
            trf("At the first surface, z {} mm", &[&z])
        } else {
            trf("At {} surface {}, z {} mm", &[&self.at, &self.face, &z])
        };
        if self.reversed {
            t.push_str(tr(", reversed"));
        }
        t
    }
}
