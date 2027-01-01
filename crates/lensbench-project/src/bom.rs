//! 部品表の元: プロジェクトに置いた品（ブロックと機構部品）の一覧。
//!
//! 群・BS の口の先・取り込んだ lensbench のプロジェクトの中までたどり、置いた品ごとに 1 行を作る。カタログの品は
//! メーカー・型番・種類・製品ページを、カタログに無い品（特注の玉・その場で書いた鏡や機構部品）は出所「特注」で
//! 出す。大域の座標・質量は展開した系から呼ぶ側が足す（lensbench-engine の `bom` 解析）。
//! 空気・絞り・合流・面を足さない面の並び（ダミー面）は品でないので出さない。状態で外したブロック（`on: false`）も出さない。
//! 検出器の `sensor` がカタログのカメラの参照なら、その行はカメラの品（種類 `camera`）。光源（`sources`）はカタログの品を
//! 引いたもの（`catalog`）だけを行にする（その場で書いた光源は品でない）

use crate::catalog_spec::ItemKind;
use crate::*;
use serde::{Deserialize, Serialize};

/// 部品表の種類の名前（訳す元の英語）
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "lens" => "Lens",
        "mirror" => "Mirror",
        "splitter" => "Beam splitter",
        "polarizer" => "Polarizer",
        "waveplate" => "Waveplate",
        "window" => "Window",
        "filter" => "Filter",
        "prism" => "Prism",
        "detector" => "Detector",
        "camera" => "Camera",
        "source" => "Light source",
        "paraxial" => "Paraxial lens",
        "assembly" => "Imported system",
        "tube" => "Lens tube",
        "cage_plate" => "Cage plate",
        "mount" => "Mount",
        "rod" => "Rod",
        "spacer" => "Spacer",
        "retaining_ring" => "Retaining ring",
        "adapter" => "Adapter",
        _ => "Other",
    }
}

/// 品の出所
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// カタログの品（登録されたカタログ・ユーザーカタログ）
    Catalog,
    /// カタログに無い品（特注の玉・その場で書いた鏡・BS・機構部品、取り込んだ .zmx の系）
    Custom,
}

impl Origin {
    /// 画面の名前（訳す元の英語）
    pub fn label(self) -> &'static str {
        match self {
            Origin::Catalog => "Catalog",
            Origin::Custom => "Custom",
        }
    }
}

/// 置いた品 1 つ
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// 置いた所: ブロックの id（取り込みの中は `外の id/中の id`）か機構部品の名前。id の無いブロックは木の中の位置
    /// （各段の id、id の無い段は「#番号」、BS の腕は口の名前 b・c・d。例 `#3`・`G1/#2`・`BS/c/#1`）
    pub at: String,
    /// `at` が id でなく木の中の位置（id の無いブロック）
    #[serde(default)]
    pub positional: bool,
    /// 種類（[`ItemKind`] の名前と、`detector`・`paraxial`・`assembly`）
    pub kind: String,
    pub origin: Origin,
    /// メーカー（ユーザーカタログはそのメーカー、無ければファイルのあるフォルダの名前）。特注は空
    pub vendor: String,
    /// 注文の型番（[`UserCatalog::part_number`]）。特注は空
    pub part: String,
    /// カタログの品の名前（品の仕様・リンクを引く鍵。特注は空）
    #[serde(default)]
    pub name: String,
    /// 品の名前・説明（カタログの title か description）。特注は空
    pub title: String,
    /// 製品ページ（カタログの url。メーカーの url_template・overlay は呼ぶ側が足す）
    pub url: String,
    /// 裏返して置いた
    pub reversed: bool,
    /// 系の面の範囲 [最初, 最後]（往路。取り込んだプロジェクトの中は空）
    pub spans: Vec<[usize; 2]>,
    /// 機構部品なら、展開した系の機構部品の名前（[`lensbench_core::mech::MechPart::name`]）
    pub mech: Option<String>,
    /// 利用者の欄（[`Project::parts`] の当たったもの。無ければ空）
    #[serde(default)]
    pub info: PartInfo,
}

/// プロジェクト p（状態を当てたもの）に置いた品の並び。`faces` は同じ展開の面ごとの名前（[`SurfOrigin::face`]。
/// 品の面の範囲を木の中の位置で引く）、品の情報は env のカタログ（`base` はユーザーカタログの相対パスの基準）から引く
pub fn items(p: &Project, env: &Env, faces: &[Option<FaceId>]) -> Vec<Item> {
    let mut w = Walk {
        env,
        faces,
        out: Vec::new(),
        depth: 0,
        node: Vec::new(),
        names: Vec::new(),
    };
    w.blocks(&p.blocks, &env.base, "", None);
    for s in &p.sources {
        let Some(r) = &s.catalog else { continue };
        let mut it = w.item(&s.id, "", "source");
        it.spans.clear();
        w.catalog(
            &mut it,
            &PartSource::Catalog(r.clone()),
            &env.base,
            ItemKind::Source,
        );
        w.out.push(it);
    }
    // 範囲を引くステージ（置いた所は範囲の量）
    for r in &p.ranges {
        let Some(st) = &r.stage else { continue };
        let mut it = w.item(&r.value, "", "stage");
        it.spans.clear();
        w.catalog(
            &mut it,
            &PartSource::Catalog(st.clone()),
            &env.base,
            ItemKind::Stage,
        );
        w.out.push(it);
    }
    for (k, m) in p.mechanics.iter().enumerate() {
        let mut it = Item {
            at: String::new(),
            positional: false,
            kind: "mount".into(),
            origin: Origin::Custom,
            vendor: String::new(),
            part: String::new(),
            name: String::new(),
            title: String::new(),
            url: String::new(),
            reversed: m.reversed,
            spans: Vec::new(),
            mech: None,
            info: PartInfo::default(),
        };
        let mut item_name = String::new();
        match &m.source {
            Some(src) => {
                w.catalog(&mut it, src, &env.base, ItemKind::Mount);
                item_name = it.name.clone();
            }
            None => {
                it.kind = mech_kind(m.mech.as_ref());
            }
        }
        // 展開の機構部品の名前と同じ決め方（expand::place_mechanics）
        let name = crate::mech_source::called(&m.name, &item_name, k);
        it.at = name.clone();
        it.mech = Some(name);
        w.out.push(it);
    }
    for it in &mut w.out {
        if let Some(i) = info_for(&p.parts, it) {
            it.info = PartInfo {
                vendor: String::new(),
                part: String::new(),
                at: String::new(),
                ..i.clone()
            };
        }
    }
    w.out
}

/// 品 it に当たる利用者の欄（[`Project::parts`]）: `at` の同じものが先、無ければカタログの品の型番（とメーカー）の同じもの。
/// 同じ品に当たるものが複数なら前のもの
pub fn info_for<'p>(parts: &'p [PartInfo], it: &Item) -> Option<&'p PartInfo> {
    let by_at = parts.iter().find(|i| !i.at.is_empty() && i.at == it.at);
    by_at.or_else(|| {
        (it.origin == Origin::Catalog)
            .then(|| {
                parts.iter().find(|i| {
                    i.at.is_empty()
                        && !i.part.is_empty()
                        && i.part.eq_ignore_ascii_case(&it.part)
                        && (i.vendor.is_empty() || i.vendor.eq_ignore_ascii_case(&it.vendor))
                })
            })
            .flatten()
    })
}

/// その場で書いた機構部品の種類（ロッドの間隔があればケージ板、長いものはチューブ、ほかはマウント）
fn mech_kind(m: Option<&MechSpec>) -> String {
    let Some(m) = m else {
        return "mount".into();
    };
    if m.rod_spacing > 0.0 {
        "cage_plate"
    } else if m.length > m.outer_diameter && m.outer_diameter > 0.0 {
        "tube"
    } else {
        "mount"
    }
    .into()
}

struct Walk<'e, 'a, 'f> {
    env: &'e Env<'a>,
    faces: &'f [Option<FaceId>],
    out: Vec<Item>,
    /// 取り込んだプロジェクトの深さ（循環を止める）
    depth: usize,
    /// たどっているブロックの木の中の位置（[`FaceId::node`] と同じ。取り込んだプロジェクトの中はその木の中の位置）
    node: Vec<NodeStep>,
    /// node の各段の表示の名前（id か「#番号」、BS の腕の段は前に口の名前）
    names: Vec<String>,
}

impl Walk<'_, '_, '_> {
    fn item(&mut self, id: &str, prefix: &str, kind: &str) -> Item {
        // 取り込んだプロジェクトの中の品は外の系の面の名前に無い
        let spans = if self.depth == 0 {
            self.span()
        } else {
            Vec::new()
        };
        let positional = id.is_empty();
        let at = if positional {
            self.names.join("/")
        } else {
            id.to_string()
        };
        Item {
            at: join(prefix, &at),
            positional,
            kind: kind.into(),
            origin: Origin::Custom,
            vendor: String::new(),
            part: String::new(),
            name: String::new(),
            title: String::new(),
            url: String::new(),
            reversed: false,
            // 取り込んだプロジェクトの中の id は外の系の範囲に無い
            spans,
            mech: None,
            info: PartInfo::default(),
        }
    }

    /// たどっているブロック（いちばん内の木のブロックとして面を足したもの）の往路の面の範囲。続けてたどった範囲ごとに、たどった順
    fn span(&self) -> Vec<[usize; 2]> {
        let mut out: Vec<[usize; 2]> = Vec::new();
        for (j, f) in self.faces.iter().enumerate() {
            let mine = f.as_ref().is_some_and(|f| !f.back && f.node.0 == self.node);
            if !mine {
                continue;
            }
            match out.last_mut() {
                Some(r) if r[1] + 1 == j => r[1] = j,
                _ => out.push([j, j]),
            }
        }
        out
    }

    /// カタログの品の欄を埋める。カタログに無い（読めない）品も型番は書く（種類は dflt）
    fn catalog(&self, it: &mut Item, src: &PartSource, base: &Path, dflt: ItemKind) {
        it.origin = Origin::Catalog;
        let (v, p) = src.name();
        it.vendor = v.to_string();
        it.name = p.to_string();
        it.part = p.to_string();
        it.kind = dflt.as_str().into();
        if let Ok(Some((f, name, ui))) = crate::part_source::user_item(base, self.env, src) {
            let cat = UserCatalog::load_shared(&f).ok();
            it.part = cat.as_ref().map_or(name.clone(), |c| c.part_number(&name));
            it.name = name;
            if let Some(k) = ui.kind {
                it.kind = k.as_str().into();
            } else if let Some(k) = item_kind_of(ui.blocks()) {
                it.kind = k.into();
            }
            it.url = ui.url.clone();
            it.title = if ui.title.is_empty() {
                ui.description.clone()
            } else {
                ui.title.clone()
            };
            if it.vendor.is_empty() {
                it.vendor = cat
                    .map(|c| c.vendor.trim().to_string())
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| crate::folder_name(&f));
            }
        }
    }

    /// 並び v（arm が Some なら BS の腕 0 b・1 c・2 d の並び）
    fn blocks(&mut self, v: &[Block], base: &Path, prefix: &str, arm: Option<u8>) {
        for (i, b) in v.iter().enumerate() {
            let id = crate::model::block_id(b);
            let mut name = String::new();
            if let Some(a) = arm {
                name = format!("{}/", ["b", "c", "d"][usize::from(a).min(2)]);
            }
            if id.is_empty() {
                name.push_str(&format!("#{}", i + 1));
            } else {
                name.push_str(id);
            }
            self.node.push(match arm {
                Some(a) => NodeStep::Arm(a, i),
                None => NodeStep::Block(i),
            });
            self.names.push(name);
            self.block(b, base, prefix);
            self.node.pop();
            self.names.pop();
        }
    }

    fn block(&mut self, b: &Block, base: &Path, prefix: &str) {
        match b {
            Block::Lens {
                id,
                source,
                reversed,
                place,
                ..
            } if place.on => {
                let mut it = self.item(id, prefix, "lens");
                it.reversed = *reversed;
                if let LensSource::Catalog { vendor, part } = source {
                    let src = PartSource::Catalog(PartRef {
                        vendor: vendor.clone(),
                        part: part.clone(),
                    });
                    self.catalog(&mut it, &src, base, ItemKind::Lens);
                }
                self.out.push(it);
            }
            Block::Mirror {
                id, source, place, ..
            } if place.on => {
                let mut it = self.item(id, prefix, "mirror");
                if let Some(src) = source {
                    self.catalog(&mut it, src, base, ItemKind::Mirror);
                }
                self.out.push(it);
            }
            Block::Splitter {
                id,
                source,
                spec,
                place,
            } if place.on => {
                let mut it = self.item(id, prefix, "splitter");
                if let Some(src) = source {
                    self.catalog(&mut it, src, base, ItemKind::Splitter);
                }
                self.out.push(it);
                for (a, list) in [&spec.ports.b, &spec.ports.c, &spec.ports.d]
                    .into_iter()
                    .enumerate()
                {
                    self.blocks(list, base, prefix, Some(a as u8));
                }
            }
            Block::Prism {
                id, source, place, ..
            } if place.on => {
                let mut it = self.item(id, prefix, "prism");
                if let Some(src) = source {
                    self.catalog(&mut it, src, base, ItemKind::Prism);
                }
                self.out.push(it);
            }
            Block::Surfaces {
                id,
                surfaces,
                place,
                ..
            } if place.on => {
                if let Some(k) = surfaces_kind(surfaces) {
                    let it = self.item(id, prefix, k);
                    self.out.push(it);
                }
            }
            Block::Group { blocks, place, .. } if place.on => {
                self.blocks(blocks, base, prefix, None)
            }
            Block::Import {
                id,
                source,
                place,
                reversed,
                ..
            } if place.on => match source {
                ImportSource::User(r) => {
                    let mut it = self.item(id, prefix, "lens");
                    self.catalog(&mut it, &PartSource::User(r.clone()), base, ItemKind::Lens);
                    it.reversed = *reversed;
                    self.out.push(it);
                }
                ImportSource::Catalog(r) => {
                    let mut it = self.item(id, prefix, "lens");
                    self.catalog(
                        &mut it,
                        &PartSource::Catalog(r.clone()),
                        base,
                        ItemKind::Lens,
                    );
                    it.reversed = *reversed;
                    self.out.push(it);
                }
                ImportSource::File(f) => self.import_file(id, &f.path, base, prefix),
            },
            Block::Detector(d) => {
                let mut it = self.item(&d.id, prefix, "detector");
                it.title = d.kind.clone();
                // カタログのカメラを引いた検出器はカメラの品（形の誤りの参照は特注の検出器のまま。誤りは系を開くときに出る）
                let r = d
                    .params
                    .get("sensor")
                    .and_then(crate::device_ref::sensor_ref)
                    .and_then(Result::ok);
                if let Some(r) = r {
                    self.catalog(
                        &mut it,
                        &PartSource::Catalog(r.catalog),
                        base,
                        ItemKind::Camera,
                    );
                }
                self.out.push(it);
            }
            _ => {}
        }
    }

    /// 取り込んだファイル: lensbench のプロジェクトなら中の品を、ほか（.zmx・系ファイル）は 1 行の特注の系
    fn import_file(&mut self, id: &str, path: &str, base: &Path, prefix: &str) {
        let file = base.join(path);
        // 部品表は人に渡すので、フォルダ（PC の利用者の名前が入りうる）は書かず、ファイルの名前だけ
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let inner = (self.depth < 8)
            .then(|| crate::open::Source::read(&file).ok())
            .flatten()
            .and_then(|s| s.project().cloned());
        match inner {
            Some(q) => {
                let sub = join(prefix, if id.is_empty() { name } else { id });
                let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
                // 中の品の位置は取り込んだプロジェクトの木の中で数える
                let node = std::mem::take(&mut self.node);
                let names = std::mem::take(&mut self.names);
                self.depth += 1;
                self.blocks(&q.blocks, &dir, &sub, None);
                self.depth -= 1;
                self.node = node;
                self.names = names;
            }
            None => {
                let mut it = self.item(id, prefix, "assembly");
                it.title = name.to_string();
                self.out.push(it);
            }
        }
    }
}

fn join(prefix: &str, id: &str) -> String {
    match (prefix.is_empty(), id.is_empty()) {
        (true, _) => id.to_string(),
        (false, true) => prefix.to_string(),
        (false, false) => format!("{prefix}/{id}"),
    }
}

/// ユーザーカタログの品の種類を中身のブロックから（鏡・BS のブロック 1 つならそれ）
fn item_kind_of(v: &[Block]) -> Option<&'static str> {
    match v {
        [Block::Mirror { .. }] => Some("mirror"),
        [Block::Splitter { .. }] => Some("splitter"),
        [Block::Prism { .. }] => Some("prism"),
        [Block::Surfaces { surfaces, .. }] => surfaces_kind(surfaces),
        _ => None,
    }
}

/// 面の並びのブロックの品の種類: 偏光子・波長板・鏡・理想レンズ、ガラスを挟めばウィンドウ（曲がった面があればレンズ）、膜だけならフィルタ。
/// どれでもない（ダミー面だけ）なら None
fn surfaces_kind(v: &[SurfSpec]) -> Option<&'static str> {
    use crate::surface::SurfAction as A;
    for s in v {
        match &s.action {
            Some(A::Polarizer(_)) => return Some("polarizer"),
            Some(A::Waveplate(_)) => return Some("waveplate"),
            Some(A::Jones {
                retarder: Some(_), ..
            }) => return Some("waveplate"),
            Some(A::Jones { .. }) => return Some("polarizer"),
            Some(A::Reflect) => return Some("mirror"),
            Some(A::Paraxial { .. }) => return Some("paraxial"),
            _ => {}
        }
    }
    let glass = v
        .iter()
        .any(|s| s.medium.as_ref().is_some_and(|m| !m.is_air()));
    if glass {
        // 曲がった面があればレンズ（続いた要素をまとめた並びなど）
        let flat = |s: &SurfSpec| s.curv().is_ok_and(|c| c == 0.0) && s.asph.is_empty();
        return Some(if v.iter().all(flat) { "window" } else { "lens" });
    }
    v.iter().any(|s| !s.coating.is_empty()).then_some("filter")
}
