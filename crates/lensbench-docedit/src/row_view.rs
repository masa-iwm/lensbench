//! 文書の行（[`lensbench_project::rows`]）の見え方: 要素の種類と、一覧・図に出す名前。ブロックだけから決める
//! （組合せの要素を作らない）

use crate::elem::{ApShape, ElemKind};
use crate::i18n::trf;
use lensbench_project::rows::Row;
use lensbench_project::{Block, ImportFile, ImportSource, LensSource, SurfAperture, UserRef};

/// 開口の要素で持てる面のブロック（面 1 つ、厚さ 0、知っている形の開口）なら、その形。開口の要素が書くのは
/// 厚さ 0・開口・半径だけなので、曲率・ガラス・膜などほかの項目があれば面の並び
pub fn ap_shape(b: &Block) -> Option<ApShape> {
    let Block::Surfaces { surfaces, .. } = b else {
        return None;
    };
    let [s] = surfaces.as_slice() else {
        return None;
    };
    if s.t != 0.0 || s.curv() != Ok(0.0) || s.medium.is_some() {
        return None;
    }
    let shape = match s.aperture.as_ref()? {
        SurfAperture::Circular { .. } => ApShape::Circle,
        SurfAperture::Rect { .. } => ApShape::Rect,
        SurfAperture::Ellipse { .. } => ApShape::Ellipse,
        SurfAperture::Obscuration { .. } => ApShape::Obscuration,
        SurfAperture::Spider { .. } => ApShape::Spider,
        SurfAperture::Floating { .. } => return None,
    };
    // 書く項目は面の JSON で見る（形の種類が増えても、欄の無い項目を落とさない）
    let only_ap = serde_json::to_value(s).is_ok_and(|v| {
        v.as_object().is_some_and(|o| {
            o.keys()
                .all(|k| matches!(k.as_str(), "t" | "aperture" | "semi"))
        })
    });
    only_ap.then_some(shape)
}

/// ブロックの要素の種類（合流・検出器・群・プリズムは [`ElemKind::Raw`]）
pub fn kind(b: &Block) -> ElemKind {
    match b {
        Block::Lens { source, .. } => match source {
            LensSource::Catalog { .. } => ElemKind::Catalog,
            LensSource::Zmx { .. } => ElemKind::Zmx,
            LensSource::Surfaces { surfaces } => {
                if crate::elem::custom_lens::is_plate(surfaces) {
                    ElemKind::Plate
                } else {
                    ElemKind::Lens
                }
            }
        },
        Block::Import {
            source: ImportSource::User(_) | ImportSource::Catalog(_),
            ..
        } => ElemKind::Catalog,
        Block::Stop { .. } => ElemKind::Stop,
        Block::Mirror { .. } => ElemKind::Mirror,
        Block::Surfaces { .. } if ap_shape(b).is_some() => ElemKind::Aperture,
        Block::Surfaces { .. } => ElemKind::Surfaces,
        Block::Import {
            source: ImportSource::File(_),
            ..
        } => ElemKind::ZmxRange,
        Block::Splitter { .. } => ElemKind::Splitter,
        Block::Air { .. }
        | Block::Group { .. }
        | Block::Join { .. }
        | Block::Detector(_)
        | Block::Pass { .. } => ElemKind::Raw,
        Block::Prism { .. } => ElemKind::Prism,
    }
}

fn file_name(p: &str) -> String {
    std::path::Path::new(p)
        .file_name()
        .map(|x| x.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// カタログの品（社の名前と型番）: カタログの玉・登録されたカタログとユーザーカタログの品・カタログの鏡。
/// ユーザーカタログの社名はカタログの vendor（無ければフォルダの名前）。品でなければ None
pub fn part(b: &Block) -> Option<(String, String)> {
    match b {
        Block::Lens {
            source: LensSource::Catalog { vendor, part },
            ..
        } => Some((vendor.clone(), part.clone())),
        Block::Import {
            source: ImportSource::User(UserRef { path, item }),
            ..
        } => Some((crate::elem::catalog_vendor(path), item.clone())),
        Block::Import {
            source: ImportSource::Catalog(r),
            ..
        } => Some((r.vendor.clone(), r.part.clone())),
        Block::Mirror {
            source: Some(src), ..
        } => {
            let (v, p) = src.name();
            Some((v.to_string(), p.to_string()))
        }
        _ => None,
    }
}

/// 一覧・図に出す名前。part はブロックに書かないカタログの品名（鏡・BS など。保存の `gui.view.parts`）
pub fn label(r: &Row) -> String {
    block_label(&r.block)
}

/// ブロック b の名前（[`label`]。行にならないブロックも）
pub fn block_label(b: &Block) -> String {
    match b {
        Block::Lens { source, .. } => match source {
            LensSource::Catalog { vendor, part } => format!("{vendor} {part}"),
            LensSource::Zmx { zmx, lens, .. } => format!("{} #{lens}", file_name(zmx)),
            LensSource::Surfaces { .. } => kind(b).label().to_string(),
        },
        // ユーザーカタログの品の社名はカタログの vendor（無ければフォルダの名前）
        Block::Import {
            source: ImportSource::User(UserRef { path, item }),
            ..
        } => match crate::elem::catalog_vendor(path) {
            v if v.is_empty() => item.clone(),
            v => format!("{v} {item}"),
        },
        Block::Import {
            source: ImportSource::Catalog(r),
            ..
        } => format!("{} {}", r.vendor, r.part),
        Block::Mirror {
            source: Some(src), ..
        }
        | Block::Splitter {
            source: Some(src), ..
        }
        | Block::Prism {
            source: Some(src), ..
        } => match src.name() {
            ("", p) => p.to_string(),
            (v, p) => format!("{v} {p}"),
        },
        Block::Mirror { .. } => ElemKind::Mirror.label().to_string(),
        Block::Splitter { .. } => ElemKind::Splitter.label().to_string(),
        Block::Prism { .. } => ElemKind::Prism.label().to_string(),
        b @ Block::Surfaces { .. } => match ap_shape(b) {
            Some(s) => s.label().to_string(),
            None => ElemKind::Surfaces.label().to_string(),
        },
        Block::Import {
            source: ImportSource::File(ImportFile { path, from, to, .. }),
            ..
        } => {
            let f = file_name(path);
            match (from.unwrap_or(0), to.unwrap_or(0)) {
                (0, 0) => f,
                (a, b) => format!(
                    "{f} {}〜{}",
                    if a == 0 { "1".into() } else { a.to_string() },
                    if b == 0 { "".into() } else { b.to_string() }
                ),
            }
        }
        Block::Join { splitter, port, .. } => {
            let port = format!("{port:?}").to_uppercase();
            trf("Join {} port {}", &[splitter, &port])
        }
        Block::Stop { .. } => ElemKind::Stop.label().to_string(),
        b => trf(
            "Block ({})",
            &[&serde_json::to_value(b)
                .ok()
                .and_then(|v| v["type"].as_str().map(str::to_string))
                .unwrap_or_else(|| "?".into())],
        ),
    }
}
