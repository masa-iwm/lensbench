//! 組合せに置く機構部品: プロジェクトの機構部品（[`MechPlacement`]）をそのまま持ち（文書の
//! `mechanics`）、品・置く所の読み書きは [`MechExt`]

use crate::i18n::{tr, trf};
use lensbench_core::text::fmt_num;
pub use lensbench_project::MechPlacement;
use lensbench_project::{MechOn, PartRef, PartSource, UserItem, UserRef};

/// 品（メーカー vendor があれば登録されたカタログの型番 item、無ければユーザーカタログのファイル catalog の品 item）
/// のプロジェクトの `source`
pub fn part_source(vendor: &str, catalog: &str, item: &str) -> PartSource {
    match vendor {
        "" => PartSource::User(UserRef {
            path: catalog.to_string(),
            item: item.to_string(),
        }),
        v => PartSource::Catalog(PartRef {
            vendor: v.to_string(),
            part: item.to_string(),
        }),
    }
}

/// カタログの品の機構部品（置く所は系の最初の面）
pub fn new_mech(name: &str, vendor: &str, catalog: &str, item: &str) -> MechPlacement {
    MechPlacement {
        name: name.to_string(),
        scatter: None,
        reflectance: None,
        source: Some(part_source(vendor, catalog, item)),
        mech: None,
        on: None,
        at: None,
        offset: [0.0; 3],
        tilt: [0.0; 3],
        holds: Vec::new(),
        seat: false,
        after: None,
        reversed: false,
        gap: None,
    }
}

/// 並び ms に無い、型番 item の部品の名前（`型番`・`型番 2`…。つなぐ相手を名前で選ぶので、名前は文書の中で別々に）
pub fn free_name(ms: &[MechPlacement], item: &str) -> String {
    let taken = |n: &String| (ms.iter().enumerate()).any(|(k, m)| m.called(k) == *n);
    std::iter::once(item.to_string())
        .chain((2..).map(|n| format!("{item} {n}")))
        .find(|n| !taken(n))
        .expect("name")
}

/// 名前 name が型番 item から付けたもの（[`free_name`] の `型番`・`型番 2`…）か。人が付けた名前と分ける
pub fn is_item_name(name: &str, item: &str) -> bool {
    let numbered = |rest: &str| {
        (rest.strip_prefix(' '))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
    };
    !item.is_empty()
        && name
            .strip_prefix(item)
            .is_some_and(|r| r.is_empty() || numbered(r))
}

/// 機構部品の品・置く所を読み書きする口
pub trait MechExt {
    /// 登録されたカタログのメーカー（ユーザーカタログの品は空）
    fn vendor(&self) -> &str;
    /// ユーザーカタログのファイル（登録されたカタログの品は空）
    fn catalog(&self) -> &str;
    /// 型番・品の名前
    fn item(&self) -> &str;
    /// 品を替える
    fn set_part(&mut self, vendor: &str, catalog: &str, item: &str);
    /// 置く要素のブロック id（空なら系の最初の面）
    fn at(&self) -> &str;
    /// 置く要素の面（0 始まり）
    fn face(&self) -> usize;
    /// 置く要素・面を替える（at が空なら系の最初の面）
    fn set_on(&mut self, at: &str, face: usize);
    /// つなぐ前の機構部品の名前（空はつながない）
    fn after_name(&self) -> &str;
    /// つなぐ前の機構部品を替える（空はつながない）
    fn set_after(&mut self, after: &str);
    /// 書き出す形（つなぐときは置く面・傾き・座を書かない、保持する要素が無ければ座を書かない）
    fn out(&self) -> MechPlacement;
    fn catalog_file(&self) -> Option<std::path::PathBuf>;
    fn lookup(&self) -> Result<UserItem, String>;
    fn placement(&self) -> String;
    /// カタログの品をカタログから外す: 品の寸法を部品の `mech` に写して `source` を消す（置き方・保持・つなぎ・反転は
    /// そのまま。名前が空なら品の名前にする）。寸法にねじの名前がどれも無ければ（`thread` も端のねじも無い）品の仕様の
    /// `thread` を写す（系列は寸法の `thread`・端のねじの名前から引くので、端のねじがあれば写さなくても同じ系列）。
    /// 品が読めない・機構部品でなければ誤りで、変えない
    fn detach(&mut self) -> Result<(), String>;
}

impl MechExt for MechPlacement {
    fn vendor(&self) -> &str {
        match &self.source {
            Some(PartSource::Catalog(r)) => &r.vendor,
            _ => "",
        }
    }

    fn catalog(&self) -> &str {
        match &self.source {
            Some(PartSource::User(u)) => &u.path,
            _ => "",
        }
    }

    fn item(&self) -> &str {
        match &self.source {
            Some(PartSource::Catalog(r)) => &r.part,
            Some(PartSource::User(u)) => &u.item,
            None => "",
        }
    }

    fn set_part(&mut self, vendor: &str, catalog: &str, item: &str) {
        self.source = Some(part_source(vendor, catalog, item));
        self.mech = None;
    }

    fn at(&self) -> &str {
        self.on.as_ref().map_or("", |o| o.block.as_str())
    }

    fn face(&self) -> usize {
        self.on.as_ref().map_or(0, |o| o.surface)
    }

    fn set_on(&mut self, at: &str, face: usize) {
        self.on = (!at.is_empty()).then(|| MechOn {
            block: at.to_string(),
            surface: face,
        });
    }

    fn after_name(&self) -> &str {
        self.after.as_deref().unwrap_or("")
    }

    fn set_after(&mut self, after: &str) {
        self.after = (!after.is_empty()).then(|| after.to_string());
    }

    fn out(&self) -> MechPlacement {
        let mut m = self.clone();
        // 間隔環は空気の中に置く（置く面・つなぎ・座は使わない）
        if m.gap.is_some() {
            m.on = None;
            m.after = None;
            m.seat = false;
        }
        if m.after.is_some() {
            m.on = None;
            m.tilt = [0.0; 3];
            m.seat = false;
        }
        if m.holds.is_empty() {
            m.seat = false;
        }
        m
    }

    /// 品のカタログのファイル（登録されたカタログの品は最後に読んだ登録されたカタログから）
    fn catalog_file(&self) -> Option<std::path::PathBuf> {
        use lensbench_project::CatalogAccess;
        match self.vendor() {
            "" => Some(self.catalog().into()),
            v => lensbench_project::Registered::last()?.item_file(v, self.item()),
        }
    }

    /// 部品の品をカタログ（更新時刻で覚えて読み直さない）から引く（その場で書いた寸法はそれ）。Err は見つからない理由
    fn lookup(&self) -> Result<UserItem, String> {
        // その場で書いた寸法は、その寸法だけの品
        if let (None, Some(m)) = (&self.source, &self.mech) {
            return Ok(UserItem {
                body: lensbench_project::ItemBody::Mech(m.clone()),
                ..UserItem::default()
            });
        }
        let f = self
            .catalog_file()
            .ok_or_else(|| trf("Item {} is not in {}", &[&self.item(), &self.vendor()]))?;
        let c = lensbench_project::UserCatalog::load_shared(&f)
            .map_err(|e| trf("Cannot read the catalog {} ({})", &[&f.display(), &e]))?;
        let k = self.item().trim().to_uppercase();
        c.items
            .iter()
            .find(|(n, _)| n.trim().to_uppercase() == k)
            .map(|(_, it)| it.clone())
            .ok_or_else(|| trf("Item {} is not in {}", &[&self.item(), &f.display()]))
    }

    fn detach(&mut self) -> Result<(), String> {
        if self.source.is_none() {
            return Err(tr("This part is not from a catalog").into());
        }
        let it = self.lookup()?;
        let mut spec = it
            .mech()
            .cloned()
            .ok_or_else(|| trf("Item {} is not a mechanical part", &[&self.item()]))?;
        let ends = [&spec.front_thread, &spec.back_thread];
        if spec.thread.trim().is_empty() && ends.iter().all(|e| e.is_none()) {
            if let Some(t) = it.specs.get("thread").and_then(|v| v.as_str()) {
                spec.thread = t.to_string();
            }
        }
        if self.name.is_empty() {
            self.name = self.item().to_string();
        }
        self.source = None;
        self.mech = Some(spec);
        Ok(())
    }

    /// 置いた所の 1 行（要素・面・z、つなぎ・座・反転）
    fn placement(&self) -> String {
        let z = fmt_num(self.offset[2]);
        let mut t = if let Some(g) = &self.gap {
            trf("Spacer in air {}, z {} mm", &[g, &z])
        } else if !self.after_name().is_empty() {
            trf("Connected after {}, z {} mm", &[&self.after_name(), &z])
        } else if self.seat && !self.holds.is_empty() {
            trf("Seated on {}, z {} mm", &[&self.holds[0], &z])
        } else if self.at().is_empty() {
            trf("At the first surface, z {} mm", &[&z])
        } else {
            trf("At {} surface {}, z {} mm", &[&self.at(), &self.face(), &z])
        };
        if self.reversed {
            t.push_str(tr(", reversed"));
        }
        t
    }
}
