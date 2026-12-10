//! BS（ビームスプリッター）の要素（[`ElemKind::Splitter`]）: splitter のブロックをそのまま持つ（文書モデル 3 段目）。
//! 欄（[`Bs`]）はブロックの項目から読み、変えたら項目に書き戻す（欄の無い項目は残す）

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{ElemKind, Pick};
use crate::i18n::tr;

/// BS の欄の値（[`Pick::bs`]。ブロックの項目から読む）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bs {
    /// 形
    pub form: BsForm,
    /// キューブの一辺・平板の厚さ [mm]
    pub size: f64,
    /// キューブ・平板の硝材
    pub glass: String,
    /// 透過率
    pub ratio: f64,
    /// 分ける面の向きを逆に（反射を反対側へ。キューブの分ける面の傾き −45°）
    pub bs_flip: bool,
    /// 平板: くさび。裏面を表面に対して傾ける角 x・y [deg]
    pub wedge: [f64; 2],
    /// 平板: 裏の面で分ける
    pub split_back: bool,
    /// 平板・理想面: 分ける面の傾き x・y [deg]。反射を逆向きにすると x の符号が変わる（キューブは 45° のまま）
    pub bs_angle: [f64; 2],
    /// 分ける面の分け方（None は前の保存: 膜があれば膜、無ければ分岐比）
    pub split: Option<BsSplit>,
    /// 理想の偏光 BS の p・s の強度の透過率
    pub pbs: [f64; 2],
    /// 分ける面以外の面の膜の既定（空なら膜なし）
    pub ar: String,
    /// 面ごとの膜（キューブは a〜d、平板は front・back）
    pub faces: std::collections::BTreeMap<String, String>,
    /// 分ける面の膜（分け方が膜のとき）
    pub coat: String,
    /// 経路に文字が無いときに反射側へ進む
    pub arm_r: bool,
    /// 平板・理想面の半直径 [mm]
    pub semi: f64,
}

impl Bs {
    /// 既定（BS でない要素が読むときもこの値）
    pub const DEFAULT: Bs = Bs {
        form: BsForm::Cube,
        size: 12.7,
        glass: String::new(),
        ratio: 0.5,
        bs_flip: false,
        wedge: [0.0; 2],
        split_back: false,
        bs_angle: [45.0, 0.0],
        split: None,
        pbs: [1.0, 0.0],
        ar: String::new(),
        faces: std::collections::BTreeMap::new(),
        coat: String::new(),
        arm_r: false,
        semi: 12.7,
    };
}

impl Default for Bs {
    fn default() -> Self {
        Bs::DEFAULT
    }
}

/// BS の形
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BsForm {
    /// キューブ（斜面が 45°）
    #[default]
    Cube,
    /// 平板（表裏の 2 面、くさびも可）
    Plate,
    /// 厚さのない理想の面
    Ideal,
}

impl BsForm {
    pub fn label(self) -> &'static str {
        match self {
            BsForm::Cube => tr("Cube"),
            BsForm::Plate => tr("Plate"),
            BsForm::Ideal => tr("ideal surface"),
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            BsForm::Cube => "cube",
            BsForm::Plate => "plate",
            BsForm::Ideal => "ideal",
        }
    }
    /// 面ごとの膜を付ける面（分ける面を除く）
    pub fn faces(self) -> &'static [&'static str] {
        match self {
            BsForm::Cube => &["a", "b", "c", "d"],
            BsForm::Plate => &["front", "back"],
            BsForm::Ideal => &[],
        }
    }
}

/// BS の分ける面の分け方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BsSplit {
    /// 偏光によらない理想の分岐比
    Ratio,
    /// 膜（膜ファイル・膜モデル）
    Coat,
    /// 理想の偏光 BS
    Pbs,
}

impl BsSplit {
    pub fn label(self) -> &'static str {
        match self {
            BsSplit::Ratio => tr("Split ratio"),
            BsSplit::Coat => tr("Coating"),
            BsSplit::Pbs => tr("Ideal PBS"),
        }
    }
}

/// ブロックの欄の項目（[`Bs::write`] が書き直す。ほかの項目は残す）
const BS_KEYS: [&str; 14] = [
    "form",
    "size",
    "thickness",
    "glass",
    "semi",
    "wedge",
    "split_face",
    "angle",
    "arm",
    "coat",
    "pbs",
    "ratio",
    "ar",
    "faces",
];

impl Bs {
    /// splitter ブロックの項目から読む（無い項目は既定）
    pub fn from_block(m: &Value) -> Bs {
        let mut b = Bs::DEFAULT;
        let num2 =
            |v: &Value| -> Option<[f64; 2]> { Some([v.get(0)?.as_f64()?, v.get(1)?.as_f64()?]) };
        let st = |v: &Value| v.as_str().map(str::to_string);
        b.form = match m["form"].as_str() {
            Some("plate") => BsForm::Plate,
            Some("ideal") => BsForm::Ideal,
            _ => BsForm::Cube,
        };
        match b.form {
            BsForm::Plate => {
                if let Some(x) = m["thickness"].as_f64() {
                    b.size = x;
                }
            }
            BsForm::Cube => {
                if let Some(x) = m["size"].as_f64().filter(|x| *x > 0.0) {
                    b.size = x;
                }
            }
            BsForm::Ideal => {}
        }
        if let Some(x) = m["semi"].as_f64() {
            b.semi = x;
        }
        if let Some(x) = num2(&m["wedge"]) {
            b.wedge = x;
        }
        b.split_back = m["split_face"] == "back";
        if let Some(a) = num2(&m["angle"]) {
            b.bs_flip = a[0] < 0.0;
            b.bs_angle = [a[0].abs(), a[1]];
        }
        b.arm_r = m["arm"] == "r";
        if let Some(p) = m.get("pbs").filter(|p| p.is_object()) {
            b.pbs = [
                p["tp"].as_f64().unwrap_or(1.0),
                p["ts"].as_f64().unwrap_or(0.0),
            ];
            b.split = Some(BsSplit::Pbs);
        }
        if let Some(x) = m["ratio"].as_f64() {
            b.ratio = x;
        }
        // 膜の項目があれば分け方は膜（空の膜は膜を選んで、まだ決めていないもの）
        if let Some(c) = st(&m["coat"]) {
            b.coat = c;
            b.split.get_or_insert(BsSplit::Coat);
        }
        if let Some(a) = st(&m["ar"]) {
            b.ar = a;
        }
        for (k, v) in m["faces"].as_object().into_iter().flatten() {
            if let Some(v) = v.as_str() {
                b.faces.insert(k.clone(), v.to_string());
            }
        }
        if let Some(g) = st(&m["glass"]) {
            b.glass = g;
        }
        b
    }

    /// 分ける面の分け方（決めていなければ、膜があれば膜、無ければ分岐比）
    pub fn split_mode(&self) -> BsSplit {
        self.split.unwrap_or(if self.coat.trim().is_empty() {
            BsSplit::Ratio
        } else {
            BsSplit::Coat
        })
    }

    /// 分ける面の傾き（反射を逆向きにすると x の符号が変わる）
    pub fn split_angle(&self) -> [f64; 2] {
        let a = match self.form {
            BsForm::Cube => [45.0, 0.0],
            _ => self.bs_angle,
        };
        if self.bs_flip {
            [-a[0], a[1]]
        } else {
            a
        }
    }

    /// splitter ブロックの欄の項目を書き直す（ほかの項目は残す）
    pub fn write(&self, m: &mut serde_json::Map<String, Value>) {
        for k in BS_KEYS {
            m.remove(k);
        }
        m.insert("form".into(), json!(self.form.key()));
        m.insert("arm".into(), json!(if self.arm_r { "r" } else { "t" }));
        m.insert("angle".into(), json!(self.split_angle()));
        match self.form {
            BsForm::Cube => {
                m.insert("size".into(), json!(self.size));
                m.insert("glass".into(), json!(self.glass));
            }
            BsForm::Plate => {
                m.insert("thickness".into(), json!(self.size));
                m.insert("glass".into(), json!(self.glass));
                m.insert("semi".into(), json!(self.semi));
                if self.wedge != [0.0; 2] {
                    m.insert("wedge".into(), json!(self.wedge));
                }
                if self.split_back {
                    m.insert("split_face".into(), json!("back"));
                }
            }
            BsForm::Ideal => {
                m.insert("semi".into(), json!(self.semi));
            }
        }
        match self.split_mode() {
            BsSplit::Coat if !self.coat.trim().is_empty() => {
                m.insert("coat".into(), json!(self.coat.trim()));
            }
            // 膜を選んでまだ決めていない: 空の膜（分け方を残す）と分岐比
            BsSplit::Coat => {
                m.insert("coat".into(), json!(""));
                m.insert("ratio".into(), json!(self.ratio));
            }
            BsSplit::Pbs => {
                m.insert(
                    "pbs".into(),
                    json!({ "tp": self.pbs[0], "ts": self.pbs[1] }),
                );
            }
            _ => {
                m.insert("ratio".into(), json!(self.ratio));
            }
        }
        if self.form != BsForm::Ideal {
            if !self.ar.trim().is_empty() {
                m.insert("ar".into(), json!(self.ar.trim()));
            }
            let faces: serde_json::Map<String, Value> = self
                .faces
                .iter()
                .filter(|(k, v)| !v.trim().is_empty() && self.form.faces().contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), json!(v.trim())))
                .collect();
            if !faces.is_empty() {
                m.insert("faces".into(), Value::Object(faces));
            }
        }
    }
}

/// カタログの BS のブロックに書く使い方の項目
const USAGE: [&str; 6] = ["id", "source", "angle", "arm", "ports", "at"];

impl Pick {
    /// カタログの BS: 中身は品から引き、ブロックには使い方（傾き・腕・口の先）だけを書く
    pub fn catalog_splitter(src: lensbench_project::PartSource) -> Pick {
        let mut p = Pick::new(ElemKind::Splitter);
        if let Ok(x) = super::raw::read_block(&json!({"type": "splitter", "source": src})) {
            p.set_block(x);
        }
        p
    }

    /// カタログの BS の出どころ
    pub fn splitter_source(&self) -> Option<&lensbench_project::PartSource> {
        match &self.block {
            lensbench_project::Block::Splitter { source, .. } => source.as_ref(),
            _ => None,
        }
    }

    /// カタログの BS の品の中身（ユーザーカタログのファイル、登録されたカタログは最後に読んだものから。読めなければ None）
    fn splitter_item(&self) -> Option<Value> {
        use lensbench_project::{CatalogAccess, PartSource};
        let (f, item) = match self.splitter_source()? {
            PartSource::User(u) => (std::path::PathBuf::from(&u.path), &u.item),
            PartSource::Catalog(r) => (
                lensbench_project::Registered::last()?.item_file(&r.vendor, &r.part)?,
                &r.part,
            ),
        };
        let c = lensbench_project::UserCatalog::load_shared(&f).ok()?;
        match c.items.get(item)?.blocks() {
            [b @ lensbench_project::Block::Splitter { .. }] => serde_json::to_value(b).ok(),
            _ => None,
        }
    }

    /// カタログの BS をカタログから外す: 品の中身（形・寸法・硝材・分け方・膜）をブロックに写して `source` を消す。
    /// 使い方の項目（id・傾き・腕・口の先・置き方）と、ブロックに書いたほかの項目はそのまま。品が読めなければ誤りで、変えない
    pub fn detach_splitter(&mut self) -> Result<(), String> {
        if self.splitter_source().is_none() {
            return Err(crate::i18n::tr("This beam splitter is not from a catalog").into());
        }
        let item = self.splitter_item().ok_or_else(|| {
            crate::i18n::tr(
                "The catalog item of this beam splitter cannot be read (check the catalog folders)",
            )
            .to_string()
        })?;
        let mut v = serde_json::to_value(&self.block).map_err(|e| e.to_string())?;
        let (Some(m), Some(item)) = (v.as_object_mut(), item.as_object()) else {
            return Err(crate::i18n::tr(
                "The catalog item of this beam splitter cannot be read (check the catalog folders)",
            )
            .into());
        };
        m.remove("source");
        for (k, x) in item {
            // 使い方はブロックの値（書いていなければ品の値）、中身は品の値
            if k == "source" || (USAGE.contains(&k.as_str()) && m.contains_key(k)) {
                continue;
            }
            m.insert(k.clone(), x.clone());
        }
        self.set_block(super::raw::read_block(&v)?);
        Ok(())
    }

    /// BS の欄（BS でなければ既定）。カタログの BS は品の中身に、ブロックの使い方を重ねる
    pub fn bs(&self) -> Bs {
        if self.kind != ElemKind::Splitter {
            return Bs::DEFAULT;
        }
        let mut v = serde_json::to_value(&self.block).unwrap_or_default();
        if let Some(mut m) = self.splitter_item() {
            for k in USAGE {
                if let Some(x) = v.get(k) {
                    m[k] = x.clone();
                }
            }
            v = m;
        }
        Bs::from_block(&v)
    }

    /// BS の欄をブロックに書く（変わらなければ書かない。読んだブロックの形を残す）
    pub fn set_bs(&mut self, b: &Bs) {
        if self.kind != ElemKind::Splitter || self.bs() == *b {
            return;
        }
        let mut v = serde_json::to_value(&self.block).unwrap_or_else(|_| json!({}));
        if let Some(m) = v.as_object_mut() {
            m.insert("type".into(), json!("splitter"));
            if self.splitter_source().is_some() {
                // カタログの BS は使い方の項目だけ
                let mut all = m.clone();
                b.write(&mut all);
                for k in ["angle", "arm"] {
                    match all.remove(k) {
                        Some(x) => m.insert(k.into(), x),
                        None => m.remove(k),
                    };
                }
            } else {
                b.write(m);
            }
        }
        if let Ok(x) = super::raw::read_block(&v) {
            self.set_block(x);
        }
    }

    /// BS の欄を f で変える
    pub fn edit_bs(&mut self, f: impl FnOnce(&mut Bs)) {
        let mut b = self.bs();
        f(&mut b);
        self.set_bs(&b);
    }

    /// BS の分ける面の分け方
    pub fn split_mode(&self) -> BsSplit {
        self.bs().split_mode()
    }

    /// BS の分ける面の傾き（反射を逆向きにすると x の符号が変わる）
    pub fn split_angle(&self) -> [f64; 2] {
        self.bs().split_angle()
    }
}
