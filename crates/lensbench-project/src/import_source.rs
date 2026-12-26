//! 取り込みのブロック（[`Block::Import`]）の出どころ: .zmx・lensbench の系のファイルか、ユーザーカタログの項目

use crate::defaults::one;
use crate::Block;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 取り込みの出どころ（[`Block::Import`]）。種類は鍵で見分ける
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ImportSource {
    File(ImportFile),
    User(UserRef),
    /// 登録されたカタログの lensbench 形式の品（メーカーと型番で引く。パスを書かない）
    Catalog(PartRef),
}

/// .zmx から取り込む系（面 from〜to、既定は面 1 から像面の手前まで。空気間隔も含む）。`path` は lensbench の系
/// （系ファイル・プロジェクトの .json、構成は 1 だけ）でもよい
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ImportFile {
    /// ファイルのパス（.zmx・系ファイル・プロジェクトの .json）
    pub path: String,
    /// 取り込む最初の面の番号（省略は 1）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub from: Option<usize>,
    /// 取り込む最後の面の番号（省略は像面の手前の面）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub to: Option<usize>,
    /// .zmx・システムの .json のマルチコンフィグの番号（1 始まり）
    #[serde(default = "one", skip_serializing_if = "crate::defaults::is_first")]
    pub config: usize,
    /// 取り込むプロジェクト（.json）の状態（省略なら状態の変更なし）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// 取り込むプロジェクト（.json）の BS の経路（T・R の文字列。省略なら状態・プロジェクトの path）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beam_path: Option<String>,
}

impl ImportFile {
    /// ファイル path の全体（範囲・構成・状態は既定）
    pub fn new(path: impl Into<String>) -> Self {
        ImportFile {
            path: path.into(),
            from: None,
            to: None,
            config: 1,
            state: None,
            beam_path: None,
        }
    }
}

/// ユーザーカタログの項目
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct UserRef {
    /// ユーザーカタログのファイル（プロジェクトのフォルダから）
    pub path: String,
    /// 項目の名前
    pub item: String,
}

impl Block {
    /// .zmx・系の取り込みなら、その出どころ
    pub fn import_file(&self) -> Option<&ImportFile> {
        match self {
            Block::Import {
                source: ImportSource::File(f),
                ..
            } => Some(f),
            _ => None,
        }
    }

    /// [`Block::import_file`] の書き換えられるもの
    pub fn import_file_mut(&mut self) -> Option<&mut ImportFile> {
        match self {
            Block::Import {
                source: ImportSource::File(f),
                ..
            } => Some(f),
            _ => None,
        }
    }

    /// ユーザーカタログの項目なら、その出どころ
    pub fn user_item(&self) -> Option<&UserRef> {
        match self {
            Block::Import {
                source: ImportSource::User(u),
                ..
            } => Some(u),
            _ => None,
        }
    }

    /// カタログの品（ユーザーカタログの項目か、登録されたカタログの品）なら、その出どころ
    pub fn item_source(&self) -> Option<PartSource> {
        match self {
            Block::Import {
                source: ImportSource::User(u),
                ..
            } => Some(PartSource::User(u.clone())),
            Block::Import {
                source: ImportSource::Catalog(r),
                ..
            } => Some(PartSource::Catalog(r.clone())),
            _ => None,
        }
    }

    /// [`Block::user_item`] の書き換えられるもの
    pub fn user_item_mut(&mut self) -> Option<&mut UserRef> {
        match self {
            Block::Import {
                source: ImportSource::User(u),
                ..
            } => Some(u),
            _ => None,
        }
    }
}

/// カタログの品の出どころ（鏡・BS）。種類は鍵で見分ける: `{"catalog": {"vendor", "part"}}` は登録されたカタログの品
/// （メーカーと型番で引く）、`{"user": {"path", "item"}}` はプロジェクトのフォルダからのユーザーカタログの品
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum PartSource {
    Catalog(PartRef),
    User(UserRef),
}

/// 登録されたカタログの品（メーカーと型番）
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PartRef {
    /// メーカー
    pub vendor: String,
    /// 型番
    pub part: String,
}

impl PartSource {
    /// (メーカー, 型番)。ユーザーカタログの品はメーカーが空
    pub fn name(&self) -> (&str, &str) {
        match self {
            PartSource::Catalog(r) => (&r.vendor, &r.part),
            PartSource::User(u) => ("", &u.item),
        }
    }
}

/// .zmx の取り込み（範囲 from・to、省略は物体面の次から像面の前まで）の .zmx の絞りの面の、ブロックの面の番号
/// （座標ブレークを除いて 0 から）。範囲に絞りが無ければ None
pub fn zmx_stop_face(
    file: &std::path::Path,
    from: Option<usize>,
    to: Option<usize>,
) -> Result<Option<usize>, String> {
    if !file
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("zmx"))
    {
        return Err(format!("{} is not a .zmx", file.display()));
    }
    let txt =
        lensbench_core::glass::read_text(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let raw = lensbench_formats::zmx::parse_text(&txt).map_err(|e| e.to_string())?;
    let image = raw.surfs.len().saturating_sub(1);
    let a = from.unwrap_or(1);
    let z = to.unwrap_or(image.saturating_sub(1));
    let Some(stop) = raw.surfs.iter().position(|x| x.stop) else {
        return Ok(None);
    };
    if stop < a || stop > z {
        return Ok(None);
    }
    let cb = |j: usize| raw.surfs[j].typ.as_deref() == Some("COORDBRK");
    Ok(Some((a..stop).filter(|&j| !cb(j)).count()))
}
