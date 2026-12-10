//! 部品表の元: プロジェクトに置いた品（ブロックと機構部品）の一覧。
//!
//! 群・BS の口の先・取り込んだ lensbench のプロジェクトの中までたどり、置いた品ごとに 1 行を作る。カタログの品は
//! メーカー・型番・種類・製品ページを、カタログに無い品（特注の玉・その場で書いた鏡や機構部品）は出所「特注」で
//! 出す。大域の座標・質量は展開した系から呼ぶ側が足す（lensbench-engine の `bom` 解析）。
//! 空気・絞り・合流・面を足さない面の並び（ダミー面）は品でないので出さない。状態で外したブロック（`on: false`）も出さない

use crate::catalog_spec::ItemKind;
use crate::*;
use serde::{Deserialize, Serialize};

/// 品の出所
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// カタログの品（登録されたカタログ・ユーザーカタログ）
    Catalog,
    /// カタログに無い品（特注の玉・その場で書いた鏡・BS・機構部品、取り込んだ .zmx の系）
    Custom,
}

/// 置いた品 1 つ
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// 置いた所: ブロックの id（群・取り込みの中は `外の id/中の id`）か機構部品の名前。id の無いブロックは空
    pub at: String,
    /// 種類（[`ItemKind`] の名前と、`detector`・`paraxial`・`assembly`）
    pub kind: String,
    pub origin: Origin,
    /// メーカー（ユーザーカタログはそのメーカー、無ければファイルのあるフォルダの名前）。特注は空
    pub vendor: String,
    /// 型番。特注は空
    pub part: String,
    /// 品の名前・説明（カタログの title か description）。特注は空
    pub title: String,
    /// 製品ページ（カタログの url。メーカーの url_template・overlay は呼ぶ側が足す）
    pub url: String,
    /// 裏返して置いた
    pub reversed: bool,
    /// 系の面の範囲 [最初, 最後]（往路。id の無いブロック・取り込んだプロジェクトの中は空）
    pub spans: Vec<[usize; 2]>,
    /// 機構部品なら、展開した系の機構部品の名前（[`lensbench_core::mech::MechPart::name`]）
    pub mech: Option<String>,
}

/// プロジェクト p（状態を当てたもの）に置いた品の並び。`blocks` は同じ展開の [`BlockSpans`]、品の情報は env の
/// カタログ（`base` はユーザーカタログの相対パスの基準）から引く
pub fn items(p: &Project, env: &Env, blocks: &[BlockSpans]) -> Vec<Item> {
    let mut ids = std::collections::HashMap::new();
    count_ids(&p.blocks, &mut ids);
    let mut w = Walk {
        env,
        spans: blocks,
        out: Vec::new(),
        depth: 0,
        dup: ids
            .into_iter()
            .filter(|(_, n)| *n > 1)
            .map(|(k, _)| (k, 0))
            .collect(),
    };
    w.blocks(&p.blocks, &env.base, "");
    for (k, m) in p.mechanics.iter().enumerate() {
        let mut it = Item {
            at: String::new(),
            kind: "mount".into(),
            origin: Origin::Custom,
            vendor: String::new(),
            part: String::new(),
            title: String::new(),
            url: String::new(),
            reversed: m.reversed,
            spans: Vec::new(),
            mech: None,
        };
        let mut item_name = String::new();
        match &m.source {
            Some(src) => {
                w.catalog(&mut it, src, &env.base, ItemKind::Mount);
                item_name = it.part.clone();
            }
            None => {
                it.kind = mech_kind(m.mech.as_ref());
            }
        }
        // 展開の機構部品の名前と同じ決め方（expand::place_mechanics）
        let name = if !m.name.is_empty() {
            m.name.clone()
        } else if !item_name.is_empty() {
            item_name
        } else {
            format!("mech{}", k + 1)
        };
        it.at = name.clone();
        it.mech = Some(name);
        w.out.push(it);
    }
    w.out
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

struct Walk<'e, 'a, 's> {
    env: &'e Env<'a>,
    spans: &'s [BlockSpans],
    out: Vec<Item>,
    /// 取り込んだプロジェクトの深さ（循環を止める）
    depth: usize,
    /// 同じ id を持つブロック（id → 前に出た数）。k 番目のブロックに k 番目の範囲を当てる
    dup: std::collections::HashMap<String, usize>,
}

/// 並び（群・BS の口の先も）のブロックの id ごとの数
fn count_ids(v: &[Block], out: &mut std::collections::HashMap<String, usize>) {
    for b in v {
        let id = crate::model::block_id(b);
        if !id.is_empty() {
            *out.entry(id.to_string()).or_default() += 1;
        }
        match b {
            Block::Group { blocks, .. } => count_ids(blocks, out),
            Block::Splitter { spec, .. } => {
                for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    count_ids(l, out);
                }
            }
            _ => {}
        }
    }
}

impl Walk<'_, '_, '_> {
    fn item(&mut self, id: &str, prefix: &str, kind: &str) -> Item {
        let spans = if prefix.is_empty() && self.depth == 0 {
            self.span(id)
        } else {
            Vec::new()
        };
        Item {
            at: join(prefix, id),
            kind: kind.into(),
            origin: Origin::Custom,
            vendor: String::new(),
            part: String::new(),
            title: String::new(),
            url: String::new(),
            reversed: false,
            // 取り込んだプロジェクトの中の id は外の系の範囲に無い
            spans,
            mech: None,
        }
    }

    fn span(&mut self, id: &str) -> Vec<[usize; 2]> {
        if id.is_empty() {
            return Vec::new();
        }
        let all = self
            .spans
            .iter()
            .find(|x| x.id == id)
            .map(|x| x.forward.clone())
            .unwrap_or_default();
        match self.dup.get_mut(id) {
            // 同じ id のブロックが複数: 範囲は並びの順に 1 つずつ（往復するブロックは無い前提の近似）
            Some(k) => {
                let r = all.get(*k).map(|r| vec![*r]).unwrap_or_default();
                *k += 1;
                r
            }
            None => all,
        }
    }

    /// カタログの品の欄を埋める。カタログに無い（読めない）品も型番は書く（種類は dflt）
    fn catalog(&self, it: &mut Item, src: &PartSource, base: &Path, dflt: ItemKind) {
        it.origin = Origin::Catalog;
        let (v, p) = src.name();
        it.vendor = v.to_string();
        it.part = p.to_string();
        it.kind = dflt.as_str().into();
        if let Ok(Some((f, name, ui))) = crate::part_source::user_item(base, self.env, src) {
            it.part = name;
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
                it.vendor = UserCatalog::load_shared(&f)
                    .ok()
                    .map(|c| c.vendor.trim().to_string())
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| crate::folder_name(&f));
            }
        }
    }

    fn blocks(&mut self, v: &[Block], base: &Path, prefix: &str) {
        for b in v {
            self.block(b, base, prefix);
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
                for list in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    self.blocks(list, base, prefix);
                }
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
            Block::Group { blocks, place, .. } if place.on => self.blocks(blocks, base, prefix),
            Block::Import {
                id, source, place, ..
            } if place.on => match source {
                ImportSource::User(r) => {
                    let mut it = self.item(id, prefix, "lens");
                    self.catalog(&mut it, &PartSource::User(r.clone()), base, ItemKind::Lens);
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
                    self.out.push(it);
                }
                ImportSource::File(f) => self.import_file(id, &f.path, base, prefix),
            },
            Block::Detector(d) => {
                let mut it = self.item(&d.id, prefix, "detector");
                it.title = d.kind.clone();
                self.out.push(it);
            }
            _ => {}
        }
    }

    /// 取り込んだファイル: lensbench のプロジェクトなら中の品を、ほか（.zmx・系ファイル）は 1 行の特注の系
    fn import_file(&mut self, id: &str, path: &str, base: &Path, prefix: &str) {
        let file = base.join(path);
        let inner = (self.depth < 8)
            .then(|| crate::open::Source::read(&file).ok())
            .flatten()
            .and_then(|s| s.project().cloned());
        match inner {
            Some(q) => {
                let sub = join(prefix, if id.is_empty() { path } else { id });
                let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
                self.depth += 1;
                self.blocks(&q.blocks, &dir, &sub);
                self.depth -= 1;
            }
            None => {
                let mut it = self.item(id, prefix, "assembly");
                it.title = path.to_string();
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
        [Block::Surfaces { surfaces, .. }] => surfaces_kind(surfaces),
        _ => None,
    }
}

/// 面の並びのブロックの品の種類: 偏光子・波長板・鏡・理想レンズ、ガラスを挟めばウィンドウ、膜だけならフィルタ。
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
        return Some("window");
    }
    v.iter().any(|s| !s.coating.is_empty()).then_some("filter")
}
