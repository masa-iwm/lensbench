//! 組合せの欄で書けないブロックをそのまま持つ要素（[`ElemKind::Raw`]）。開いたプロジェクトのブロックを失わない
//! ために使う（文書モデル 1 段目）。中身は [`Block::block`]

use crate::elem::prelude::*;
use lensbench_project::{Block, LensSource};
use serde_json::{json, Value};

use super::ElemKind;
use crate::i18n::trf;

/// 既定の要素（カタログの玉）の空のブロック
pub fn empty_catalog() -> Block {
    Block::Lens {
        id: String::new(),
        source: LensSource::Catalog {
            vendor: String::new(),
            part: String::new(),
        },
        reversed: false,
        edge: None,
        at: None,
        place: Default::default(),
        faces: Default::default(),
    }
}

/// ブロックの JSON（id を除く）を型で読む
pub fn read_block(v: &Value) -> Result<Block, String> {
    let mut v = v.clone();
    if let Some(o) = v.as_object_mut() {
        o.insert("id".into(), json!(""));
    }
    serde_json::from_value(v).map_err(|e| e.to_string())
}

/// ブロックをそのまま持つ要素（欄で書けないブロック）と、ブロックの差し替え（要素のブロック [`lensbench_project::Block`] に）
pub trait RawEdit {
    /// 持つブロックを b に（絞りの面・操作もブロックの値）。要素の id は今のまま（b の id は使わない）
    fn set_block(&mut self, b: Block);
    /// 絞り・鏡のブロックの半直径を書く（ほかの種類は何もしない）
    fn set_semi(&mut self, v: f64);
    /// 持っているブロック（id 付き）の JSON
    fn raw_block(&self, id: &str) -> Value;
    /// 持っているブロックの JSON（id なし）
    fn block_json(&self) -> Value;
    /// そのまま持つ合流のブロック（並びの最後に置き、後に空気を置かない）
    fn is_join(&self) -> bool;
    /// そのまま持つブロックが絞りか（絞りのブロック・前面を絞りにした玉・絞りを残す取り込み）
    fn raw_is_stop(&self) -> bool;
    /// 一覧・図の名前（ブロックの種類）
    fn raw_label(&self) -> String;
}

impl RawEdit for Block {
    fn set_block(&mut self, mut b: Block) {
        *b.id_mut() = std::mem::take(self.id_mut());
        *self = b;
    }

    fn set_semi(&mut self, v: f64) {
        match self {
            Block::Stop { semi, .. } => *semi = v,
            Block::Mirror { .. } => self.set_mirror_semi(v),
            _ => {}
        }
    }

    fn raw_block(&self, id: &str) -> Value {
        let mut b = self.clone();
        *b.id_mut() = id.to_string();
        serde_json::to_value(&b).unwrap_or_default()
    }

    fn block_json(&self) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or_default();
        if let Some(o) = v.as_object_mut() {
            o.remove("id");
        }
        v
    }

    fn is_join(&self) -> bool {
        self.kind() == ElemKind::Raw && matches!(*self, Block::Join { .. })
    }

    fn raw_is_stop(&self) -> bool {
        match self {
            Block::Stop { .. } => true,
            Block::Lens { .. } | Block::Import { .. } => self.stop().is_some(),
            _ => false,
        }
    }

    fn raw_label(&self) -> String {
        if let Block::Join { splitter, port, .. } = self {
            let port = serde_json::to_value(port)
                .ok()
                .and_then(|v| v.as_str().map(str::to_uppercase))
                .unwrap_or_default();
            return trf("Join {} port {}", &[splitter, &port]);
        }
        trf("Block ({})", &[&self.type_name()])
    }
}
