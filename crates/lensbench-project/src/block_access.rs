//! ブロックの共通の項目を種類によらず読み書きする（id・置き方）

use crate::model::{Block, Place};

impl Block {
    /// 置き方（ON/OFF・偏心・傾き。持てる種類だけ）
    pub fn place(&self) -> Option<&Place> {
        match self {
            Block::Lens { place, .. }
            | Block::Surfaces { place, .. }
            | Block::Import { place, .. }
            | Block::Splitter { place, .. }
            | Block::Prism { place, .. }
            | Block::Stop { place, .. }
            | Block::Mirror { place, .. }
            | Block::Group { place, .. } => Some(place),
            _ => None,
        }
    }

    pub fn place_mut(&mut self) -> Option<&mut Place> {
        match self {
            Block::Lens { place, .. }
            | Block::Surfaces { place, .. }
            | Block::Import { place, .. }
            | Block::Splitter { place, .. }
            | Block::Prism { place, .. }
            | Block::Stop { place, .. }
            | Block::Mirror { place, .. }
            | Block::Group { place, .. } => Some(place),
            _ => None,
        }
    }

    /// id
    pub fn id(&self) -> &str {
        match self {
            Block::Lens { id, .. }
            | Block::Air { id, .. }
            | Block::Stop { id, .. }
            | Block::Mirror { id, .. }
            | Block::Surfaces { id, .. }
            | Block::Import { id, .. }
            | Block::Splitter { id, .. }
            | Block::Prism { id, .. }
            | Block::Group { id, .. }
            | Block::Join { id, .. }
            | Block::Pass { id, .. } => id,
            Block::Detector(d) => &d.id,
        }
    }

    pub fn id_mut(&mut self) -> &mut String {
        match self {
            Block::Lens { id, .. }
            | Block::Air { id, .. }
            | Block::Stop { id, .. }
            | Block::Mirror { id, .. }
            | Block::Surfaces { id, .. }
            | Block::Import { id, .. }
            | Block::Splitter { id, .. }
            | Block::Prism { id, .. }
            | Block::Group { id, .. }
            | Block::Join { id, .. }
            | Block::Pass { id, .. } => id,
            Block::Detector(d) => &mut d.id,
        }
    }

    /// 種類の名前（JSON の `type`）
    pub fn type_name(&self) -> &str {
        match self {
            Block::Lens { .. } => "lens",
            Block::Air { .. } => "air",
            Block::Stop { .. } => "stop",
            Block::Mirror { .. } => "mirror",
            Block::Surfaces { .. } => "surfaces",
            Block::Import { .. } => "import",
            Block::Splitter { .. } => "splitter",
            Block::Prism { .. } => "prism",
            Block::Group { .. } => "group",
            Block::Join { .. } => "join",
            Block::Pass { .. } => "pass",
            Block::Detector(d) => &d.kind,
        }
    }
}
