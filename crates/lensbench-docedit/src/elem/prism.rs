//! プリズムの要素（[`ElemKind::Prism`]）: prism のブロックをそのまま持つ。欄は中身（[`PrismSpec`]）を読み書きする。
//! カタログのプリズム（`source`）は形を品から引き、ブロックには使い方（mode・roll・rotate・offset・order・clip）だけを書く

use crate::elem::prelude::*;
use lensbench_project::prism::PrismSpec;
use lensbench_project::{Block, PartSource};
use serde_json::json;

use super::ElemKind;

/// 使い方の項目（カタログのプリズムのブロックに書けるもの）だけを b から a に写す（b が使い方を書いていなければ a のまま）
fn usage_into(a: &mut PrismSpec, b: &PrismSpec) {
    a.mode = b.mode.or(a.mode);
    a.roll = b.roll;
    a.rotate = b.rotate;
    a.offset = b.offset;
    a.order = b.order.clone();
    a.clip = b.clip;
}

/// プリズムの要素の欄（要素のブロック [`lensbench_project::Block`] に）
pub trait PrismEdit {
    /// カタログのプリズム: 形は品から引き、ブロックには使い方だけを書く
    fn catalog_prism(src: PartSource) -> Block;
    /// カタログのプリズムの出どころ
    fn prism_source(&self) -> Option<&PartSource>;
    /// プリズムの欄の値（プリズムでなければ None）。カタログのプリズムは品の形にブロックの使い方を重ねる
    /// （品が読めなければブロックのまま）
    fn prism(&self) -> Option<PrismSpec>;
    /// プリズムの欄をブロックに書く（変わらなければ書かない）。カタログのプリズムは使い方の項目だけ
    fn set_prism(&mut self, s: &PrismSpec);
    /// カタログのプリズムをカタログから外す: 品の形をブロックに写して `source` を消す（使い方・置き方はそのまま）。
    /// 品が読めなければ誤りで、変えない
    fn detach_prism(&mut self) -> Result<(), String>;
}

impl PrismEdit for Block {
    fn catalog_prism(src: PartSource) -> Block {
        let mut p = Block::new(ElemKind::Prism);
        if let Ok(x) = super::raw::read_block(&json!({"type": "prism", "source": src})) {
            p.set_block(x);
        }
        // ナイフエッジは光軸が稜に当たると展開が誤りになる: 稜をずらして光軸を面 a の中ほどに当てる（roll 0 で +y へ
        // 曲げる。面 a は稜から +y へ脚の幅の 1/√2 まで広がる）
        if let Block::Prism {
            spec,
            source: Some(s),
            ..
        } = &mut p
        {
            if let Some(item) =
                item_spec(s).filter(|i| i.kind == lensbench_project::prism::PrismKind::KnifeEdge)
            {
                spec.offset = [0.0, -item.size * std::f64::consts::SQRT_2 / 4.0];
            }
        }
        p
    }

    fn prism_source(&self) -> Option<&PartSource> {
        match self {
            Block::Prism { source, .. } => source.as_ref(),
            _ => None,
        }
    }

    fn prism(&self) -> Option<PrismSpec> {
        let Block::Prism { spec, source, .. } = self else {
            return None;
        };
        match source.as_ref().and_then(item_spec) {
            Some(mut s) => {
                usage_into(&mut s, spec);
                Some(s)
            }
            None => Some(spec.clone()),
        }
    }

    fn set_prism(&mut self, s: &PrismSpec) {
        if self.kind() != ElemKind::Prism || self.prism().as_ref() == Some(s) {
            return;
        }
        if let Block::Prism { spec, source, .. } = self {
            if let Some(src) = source.as_ref() {
                // 品と同じ使い方はブロックに書かない（品の既定に従う）
                let item = item_spec(src).map(|i| i.use_mode());
                usage_into(spec, s);
                spec.mode = s.mode.filter(|m| Some(*m) != item);
            } else {
                *spec = s.clone();
            }
        }
    }

    fn detach_prism(&mut self) -> Result<(), String> {
        let Some(full) = self
            .prism_source()
            .and_then(item_spec)
            .zip(self.prism())
            .map(|(_, s)| s)
        else {
            return Err(crate::i18n::tr("The catalog item of this prism can't be read").into());
        };
        if let Block::Prism { spec, source, .. } = self {
            *spec = full;
            *source = None;
        }
        Ok(())
    }
}

/// カタログの品のプリズムの形（読めなければ None）
fn item_spec(src: &PartSource) -> Option<PrismSpec> {
    use lensbench_project::CatalogAccess;
    let (f, item) = match src {
        PartSource::User(u) => (std::path::PathBuf::from(&u.path), &u.item),
        PartSource::Catalog(r) => (
            lensbench_project::Registered::last()?.item_file(&r.vendor, &r.part)?,
            &r.part,
        ),
    };
    let c = lensbench_project::UserCatalog::load_shared(&f).ok()?;
    let it = c.items.get(item).or_else(|| {
        let k = item.trim().to_uppercase();
        c.items
            .iter()
            .find(|(n, _)| n.trim().to_uppercase() == k)
            .map(|(_, v)| v)
    })?;
    match it.blocks() {
        [Block::Prism {
            spec, source: None, ..
        }] => Some(spec.clone()),
        _ => None,
    }
}
