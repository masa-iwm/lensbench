//! 組合せの欄で書けないブロックをそのまま持つ要素（[`ElemKind::Raw`]）。開いたプロジェクトのブロックを失わない
//! ために使う（文書モデル 1 段目）。中身は [`Pick::block`]

use lensbench_project::{Block, LensSource};
use serde_json::{json, Value};

use super::{ElemKind, Pick};
use crate::i18n::trf;

/// ブロックを [`Pick::block`] に持つ種類（文書モデル 3 段目で移した種類。欄はブロックの項目を
/// 直接書き、組合せの欄から書き直さない）
pub fn holds_block(kind: ElemKind) -> bool {
    matches!(
        kind,
        ElemKind::Raw
            | ElemKind::Stop
            | ElemKind::Aperture
            | ElemKind::Mirror
            | ElemKind::Lens
            | ElemKind::Plate
            | ElemKind::Catalog
            | ElemKind::Zmx
            | ElemKind::ZmxRange
            | ElemKind::Surfaces
            | ElemKind::Splitter
    )
}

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

impl Pick {
    /// ブロックの JSON をそのまま持つ要素
    pub fn raw(block: &Value) -> Result<Pick, String> {
        Pick::held(ElemKind::Raw, block)
    }

    /// 種類 kind の要素で、ブロック（id を除く）を持つもの
    pub fn held(kind: ElemKind, block: &Value) -> Result<Pick, String> {
        let b = read_block(block)?;
        let mut p = Pick::new(kind);
        p.set_block(b);
        Ok(p)
    }

    /// 持つブロックを b に（絞りの面・操作もブロックの値）。要素の id は今のまま（b の id は使わない）
    pub fn set_block(&mut self, mut b: Block) {
        *b.id_mut() = std::mem::take(self.block.id_mut());
        self.block = b;
    }

    /// 絞り・鏡のブロックの半直径（ほかの種類は 0）
    pub fn semi(&self) -> f64 {
        match &self.block {
            Block::Stop { semi, .. } => *semi,
            Block::Mirror { .. } => self.mirror_semi(),
            _ => 0.0,
        }
    }

    /// 絞り・鏡のブロックの半直径を書く（ほかの種類は何もしない）
    pub fn set_semi(&mut self, v: f64) {
        match &mut self.block {
            Block::Stop { semi, .. } => *semi = v,
            Block::Mirror { .. } => self.set_mirror_semi(v),
            _ => {}
        }
    }

    /// 図に描く半径（ブロックを持つ種類はブロックの semi）
    pub fn drawn_semi(&self) -> f64 {
        match self.kind {
            ElemKind::Aperture => self.ap_semi(),
            ElemKind::Stop => self.semi(),
            // カタログの鏡は径を品が持つ（上書きが無ければ 1 インチの半分で描く）
            ElemKind::Mirror if self.mirror_semi() == 0.0 && self.mirror_source().is_some() => 12.7,
            ElemKind::Mirror => self.mirror_semi(),
            ElemKind::Lens | ElemKind::Plate => {
                self.lens_rows().iter().map(|r| r.semi).fold(0.0, f64::max)
            }
            ElemKind::Splitter => self.bs().semi,
            _ => 12.7,
        }
    }

    /// 持っているブロック（id 付き）の JSON
    pub fn raw_block(&self, id: &str) -> Value {
        let mut b = self.block.clone();
        *b.id_mut() = id.to_string();
        serde_json::to_value(&b).unwrap_or_default()
    }

    /// 持っているブロックの JSON（id なし）
    pub fn block_json(&self) -> Value {
        let mut v = serde_json::to_value(&self.block).unwrap_or_default();
        if let Some(o) = v.as_object_mut() {
            o.remove("id");
        }
        v
    }

    /// そのまま持つ合流のブロック（並びの最後に置き、後に空気を置かない）
    pub fn is_join(&self) -> bool {
        self.kind == ElemKind::Raw && matches!(self.block, Block::Join { .. })
    }

    /// そのまま持つブロックが絞りか（絞りのブロック・前面を絞りにした玉・絞りを残す取り込み）
    pub fn raw_is_stop(&self) -> bool {
        match &self.block {
            Block::Stop { .. } => true,
            Block::Lens { .. } | Block::Import { .. } => self.stop().is_some(),
            _ => false,
        }
    }

    /// 一覧・図の名前（ブロックの種類）
    pub fn raw_label(&self) -> String {
        if let Block::Join { splitter, port, .. } = &self.block {
            let port = serde_json::to_value(port)
                .ok()
                .and_then(|v| v.as_str().map(str::to_uppercase))
                .unwrap_or_default();
            return trf("Join {} port {}", &[splitter, &port]);
        }
        trf("Block ({})", &[&self.block.type_name()])
    }
}

/// [`Pick::block`] をブロックの JSON の値で保存する（型のままでは untagged の項目が RON で読み戻せない）
pub mod block_value {
    use super::{read_block, Block};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use serde_json::Value;

    pub fn serialize<S: Serializer>(b: &Block, s: S) -> Result<S::Ok, S::Error> {
        serde_json::to_value(b)
            .map_err(serde::ser::Error::custom)?
            .serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Block, D::Error> {
        let v = Value::deserialize(d)?;
        let id = v["id"].as_str().unwrap_or_default().to_string();
        let mut b = read_block(&v).map_err(serde::de::Error::custom)?;
        *b.id_mut() = id;
        Ok(b)
    }
}
