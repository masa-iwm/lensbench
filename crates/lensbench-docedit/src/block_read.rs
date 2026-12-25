//! ブロックから読む見え方（図・一覧が行のブロックから読む値）。組合せの要素（[`crate::elem::Block`]）も同じ値を
//! ここから読む。読むだけで、書く口は持たない

use lensbench_project::{Block, PartSource, Semi, SurfSpec};
use serde_json::Value;

use crate::elem::{ApData, ApShape, Bs, ElemKind, SurfEdit, SurfRow};

/// ブロックから読む見え方
pub trait BlockRead {
    /// 要素の種類（[`crate::row_view::kind`]）
    fn elem_kind(&self) -> ElemKind;
    /// 面の上書き（面・項目・値の並び）
    fn edits(&self) -> Vec<SurfEdit>;
    /// 面の上書きのうち、面 surface の項目 key の最後の値
    fn face_set(&self, surface: usize, key: &str) -> Option<&Value>;
    /// 開口の形と寸法（開口の要素でなければ既定）
    fn ap(&self) -> ApData;
    /// 開口の偏心（`aperture` の dx・dy）
    fn ap_dec(&self) -> [f64; 2];
    /// 円の開口・遮蔽の外径、スパイダーの図の半径（面の semi から偏心を引いたもの）
    fn ap_semi(&self) -> f64;
    /// 開口・遮蔽の、図の縦の広がり（光軸から）。外の縁
    fn ap_extent(&self) -> f64;
    /// カタログの鏡の出どころ
    fn mirror_source(&self) -> Option<&PartSource>;
    /// 鏡の半直径（自動は 0）
    fn mirror_semi(&self) -> f64;
    /// 絞り・鏡のブロックの半直径（ほかの種類は 0）
    fn semi(&self) -> f64;
    /// カタログの BS の出どころ
    fn splitter_source(&self) -> Option<&PartSource>;
    /// BS の欄（BS でなければ既定）。カタログの BS は品の中身に、ブロックの使い方を重ねる
    fn bs(&self) -> Bs;
    /// 自作の玉・平板の面の表（ブロックの面。最後の面の後は要素の後の空気）
    fn lens_rows(&self) -> Vec<SurfRow>;
    /// 図に描く半径
    fn drawn_semi(&self) -> f64;
}

/// 開口の面（面の並びのブロックの最初の面）
fn ap_surf(b: &Block) -> Option<&SurfSpec> {
    match b {
        Block::Surfaces { surfaces, .. } => surfaces.first(),
        _ => None,
    }
}

/// 開口の面の `aperture`（JSON）
fn ap_json(b: &Block) -> Value {
    ap_surf(b)
        .and_then(|s| s.aperture.as_ref())
        .and_then(|a| serde_json::to_value(a).ok())
        .unwrap_or_default()
}

fn ap_f(b: &Block, k: &str) -> f64 {
    ap_json(b)[k].as_f64().unwrap_or(0.0)
}

/// 開口の形 ap・外径 semi・偏心 dec の、図の縦の広がり（光軸から）
pub(crate) fn extent(ap: ApData, semi: f64, dec: [f64; 2]) -> f64 {
    let h = match ap.shape {
        ApShape::Rect | ApShape::Ellipse => ap.half[0].hypot(ap.half[1]),
        // スパイダーの腕は無限に伸びるので、図では半径（semi）まで
        ApShape::Circle | ApShape::Obscuration | ApShape::Spider => semi,
    };
    h + dec[0].hypot(dec[1])
}

/// カタログの BS のブロックに書く使い方の項目
pub(crate) const USAGE: [&str; 6] = ["id", "source", "angle", "arm", "ports", "at"];

/// 品 src の中のブロック（ユーザーカタログのファイル、登録されたカタログは最後に読んだものから。読めなければ None）
pub(crate) fn item_blocks(src: &PartSource) -> Option<Vec<Block>> {
    item_file(src, None).map(|x| x.1)
}

/// カタログの品 src を反転できない理由（中の品も調べる。反転できるか、品が引けなければ None）
pub(crate) fn item_refusal(src: &PartSource) -> Option<String> {
    /// base は品のファイルのフォルダ（中の品の相対パスの元）、left は入れ子の残り（輪になった品で止まるように）
    fn why(src: &PartSource, base: Option<&std::path::Path>, left: usize) -> Option<String> {
        let (file, blocks) = item_file(src, base)?;
        if let Err(e) = lensbench_project::reversed_blocks(&blocks) {
            return Some(e);
        }
        let left = left.checked_sub(1)?;
        (blocks.iter().filter_map(Block::item_source)).find_map(|s| why(&s, file.parent(), left))
    }
    why(src, None, 16)
}

/// カタログの品のファイルと中身
fn item_file(
    src: &PartSource,
    base: Option<&std::path::Path>,
) -> Option<(std::path::PathBuf, Vec<Block>)> {
    use lensbench_project::CatalogAccess;
    let (f, item) = match src {
        PartSource::User(u) => {
            let f = std::path::PathBuf::from(&u.path);
            (base.map_or(f.clone(), |b| b.join(&f)), &u.item)
        }
        PartSource::Catalog(r) => (
            lensbench_project::Registered::last()?.item_file(&r.vendor, &r.part)?,
            &r.part,
        ),
    };
    let c = lensbench_project::UserCatalog::load_shared(&f).ok()?;
    let blocks = c.items.get(item)?.blocks().to_vec();
    Some((f, blocks))
}

/// カタログの BS の品の中身（[`item_blocks`]）
pub(crate) fn splitter_item(b: &Block) -> Option<Value> {
    match &item_blocks(b.splitter_source()?)?[..] {
        [b @ Block::Splitter { .. }] => serde_json::to_value(b).ok(),
        _ => None,
    }
}

impl BlockRead for Block {
    fn elem_kind(&self) -> ElemKind {
        crate::row_view::kind(self)
    }

    fn edits(&self) -> Vec<SurfEdit> {
        let Some(f) = self.faces().filter(|f| !f.surface_edits.is_empty()) else {
            return Vec::new();
        };
        f.surface_edits
            .iter()
            .flat_map(|e| {
                crate::face_items::set_items(e.surface, e.coordbrk, &e.set).unwrap_or_default()
            })
            .map(|(surface, field, value)| SurfEdit {
                surface,
                field,
                value,
            })
            .collect()
    }

    fn face_set(&self, surface: usize, key: &str) -> Option<&Value> {
        self.faces()?
            .surface_edits
            .iter()
            .rev()
            .filter(|e| e.surface == surface && !e.coordbrk)
            .find_map(|e| e.set.get(key))
    }

    fn ap(&self) -> ApData {
        let a = ap_json(self);
        let d = ApData::DEFAULT;
        match a["type"].as_str() {
            Some(t @ ("circular" | "obscuration")) => ApData {
                shape: if t == "circular" {
                    ApShape::Circle
                } else {
                    ApShape::Obscuration
                },
                min: ap_f(self, "min"),
                ..d
            },
            Some(t @ ("rect" | "ellipse")) => ApData {
                shape: if t == "rect" {
                    ApShape::Rect
                } else {
                    ApShape::Ellipse
                },
                half: [ap_f(self, "hx"), ap_f(self, "hy")],
                ..d
            },
            Some("spider") => ApData {
                shape: ApShape::Spider,
                spider_width: ap_f(self, "width"),
                spider_arms: a["arms"].as_u64().unwrap_or(1) as u32,
                ..d
            },
            _ => d,
        }
    }

    fn ap_dec(&self) -> [f64; 2] {
        [ap_f(self, "dx"), ap_f(self, "dy")]
    }

    fn ap_semi(&self) -> f64 {
        match self.ap().shape {
            ApShape::Circle | ApShape::Obscuration => ap_f(self, "max"),
            ApShape::Spider => {
                let [dx, dy] = self.ap_dec();
                let semi = match ap_surf(self).and_then(|s| s.semi) {
                    Some(Semi::Value(v)) => v,
                    _ => 0.0,
                };
                semi - dx.hypot(dy)
            }
            ApShape::Rect | ApShape::Ellipse => 0.0,
        }
    }

    fn ap_extent(&self) -> f64 {
        extent(self.ap(), self.ap_semi(), self.ap_dec())
    }

    fn mirror_source(&self) -> Option<&PartSource> {
        match self {
            Block::Mirror { source, .. } => source.as_ref(),
            _ => None,
        }
    }

    fn mirror_semi(&self) -> f64 {
        if self.mirror_source().is_some() {
            return self
                .face_set(0, "semi")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
        }
        match self {
            Block::Mirror { surface, .. } => match surface.semi {
                Some(Semi::Value(v)) => v,
                _ => 0.0,
            },
            _ => 0.0,
        }
    }

    fn semi(&self) -> f64 {
        match self {
            Block::Stop { semi, .. } => *semi,
            Block::Mirror { .. } => self.mirror_semi(),
            _ => 0.0,
        }
    }

    fn splitter_source(&self) -> Option<&PartSource> {
        match self {
            Block::Splitter { source, .. } => source.as_ref(),
            _ => None,
        }
    }

    fn bs(&self) -> Bs {
        if !matches!(self, Block::Splitter { .. }) {
            return Bs::DEFAULT;
        }
        let mut v = serde_json::to_value(self).unwrap_or_default();
        if let Some(mut m) = splitter_item(self) {
            // 六角柱の傾きの大きさは品の形（展開と同じに、ブロックの傾きからは軸と符号だけ）
            let a2 = |x: &Value| -> Option<[f64; 2]> {
                Some([x.get(0)?.as_f64()?, x.get(1)?.as_f64()?])
            };
            let hex = m["form"] == "hex";
            let item_angle = a2(&m["angle"]);
            for k in USAGE {
                if let Some(x) = v.get(k) {
                    m[k] = x.clone();
                }
            }
            if let (true, Some(ia)) = (hex, item_angle) {
                let ba = a2(&m["angle"]).unwrap_or([45.0, 0.0]);
                m["angle"] = serde_json::json!(lensbench_project::usage_angle(
                    lensbench_project::SplitForm::Hex,
                    ia,
                    ba
                ));
            }
            v = m;
        }
        Bs::from_block(&v)
    }

    fn lens_rows(&self) -> Vec<SurfRow> {
        match self {
            Block::Lens {
                source: lensbench_project::LensSource::Surfaces { surfaces },
                ..
            } => surfaces
                .iter()
                .map(|q| crate::doc_from::row(&serde_json::to_value(q).unwrap_or_default()))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn drawn_semi(&self) -> f64 {
        match self.elem_kind() {
            ElemKind::Aperture => self.ap_semi(),
            ElemKind::Stop => self.semi(),
            // カタログの鏡は径を品が持つ（上書きが無ければ 1 インチの半分で描く）
            ElemKind::Mirror if self.mirror_semi() == 0.0 && self.mirror_source().is_some() => 12.7,
            ElemKind::Mirror => self.mirror_semi(),
            // 面の半直径の最大（"auto" は 0）。図が毎画面読むので、面を JSON の行にしない
            ElemKind::Lens | ElemKind::Plate => match self {
                Block::Lens {
                    source: lensbench_project::LensSource::Surfaces { surfaces },
                    ..
                } => surfaces
                    .iter()
                    .map(|q| match q.semi {
                        Some(Semi::Value(v)) => v,
                        _ => 0.0,
                    })
                    .fold(0.0, f64::max),
                _ => 0.0,
            },
            ElemKind::Splitter => self.bs().semi,
            _ => 12.7,
        }
    }
}
