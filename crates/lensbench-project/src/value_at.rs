//! 値の住所（[`ValueAt`]）: プロジェクトの中の値 1 つを、ブロックの id と面・項目の名前で指す。状態のピックアップの行と、
//! 編集・最適化の変数などが同じ形で指す。JSON の形（`{"block", "surface", "field"}`・`{"block", "item"}`・
//! `{"system"}`）と文字の形（`L1:0.c`・`L1.t`・`wavelengths/1/um`）がある

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt;

/// ブロックの面の欄（`surface_edits` と同じ数え方の面の番号と欄の名前。`index` は並びの値の何番目か）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FaceAt {
    /// ブロックの id
    pub block: String,
    /// ブロックの面の番号（`surface_edits` と同じ数え方、座標ブレークを除いて 0 から）
    pub surface: usize,
    /// 面の欄の名前（`c`・`t`・`k` など、`surface_edits` の項目の名前）
    pub field: String,
    /// 並びの値（非球面係数など）の何番目か（0 始まり）。並びでない欄は省く
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<usize>,
}

/// ブロックの項目（状態の `set` と同じ項目の名前。並び・入れ子の中は `/` で区切る: `decenter/0`）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ItemAt {
    /// ブロックの id
    pub block: String,
    /// 項目の名前（`t`・`shift`・`decenter/0` など）
    pub item: String,
}

/// 系の値（状態の `system` と同じ項目の名前。並び・入れ子の中は `/` で区切る: `wavelengths/1/um`）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SystemAt {
    /// 系の値の名前（`wavelengths/1/um` など）
    pub system: String,
}

/// 値の住所
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ValueAt {
    Face(FaceAt),
    Item(ItemAt),
    System(SystemAt),
}

impl ValueAt {
    /// 指すブロックの id（系の値は None）
    pub fn block(&self) -> Option<&str> {
        match self {
            ValueAt::Face(f) => Some(&f.block),
            ValueAt::Item(i) => Some(&i.block),
            ValueAt::System(_) => None,
        }
    }
}

/// 文字の形: 面の欄は `ブロック:面.欄`（並びの値は `ブロック:面.欄/番号`）、ブロックの項目は `ブロック.項目`、
/// 系の値は項目の道（`.` を含まない）
impl fmt::Display for ValueAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ValueAt::Face(x) => {
                write!(f, "{}:{}.{}", x.block, x.surface, x.field)?;
                match x.index {
                    Some(i) => write!(f, "/{i}"),
                    None => Ok(()),
                }
            }
            ValueAt::Item(x) => write!(f, "{}.{}", x.block, x.item),
            ValueAt::System(x) => f.write_str(&x.system),
        }
    }
}

impl std::str::FromStr for ValueAt {
    type Err = String;

    /// [`fmt::Display`] の形を読む。欄・項目の名前は `.` を含まないので、最後の `.` で分ける（id に `.` があってもよい）
    fn from_str(s: &str) -> Result<ValueAt, String> {
        let s = s.trim();
        let bad = || {
            format!("{s}: not a value address (block:surface.field, block.item or a system item)")
        };
        let Some((left, name)) = s.rsplit_once('.') else {
            if s.is_empty() || s.contains(':') {
                return Err(bad());
            }
            return Ok(ValueAt::System(SystemAt { system: s.into() }));
        };
        if left.is_empty() || name.is_empty() {
            return Err(bad());
        }
        if let Some((block, n)) = left.rsplit_once(':') {
            if let (false, Ok(surface)) = (block.is_empty(), n.parse::<usize>()) {
                let (field, index) = match name.split_once('/') {
                    Some((f, i)) => (f, Some(i.parse::<usize>().map_err(|_| bad())?)),
                    None => (name, None),
                };
                if field.is_empty() {
                    return Err(bad());
                }
                return Ok(ValueAt::Face(FaceAt {
                    block: block.into(),
                    surface,
                    field: field.into(),
                    index,
                }));
            }
        }
        Ok(ValueAt::Item(ItemAt {
            block: left.into(),
            item: name.into(),
        }))
    }
}
