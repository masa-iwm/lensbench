//! .zmx の玉（[`ElemKind::Zmx`]、玉のブロックの `source` の `zmx`・`lens`・`config`）と .zmx の取り込み
//! （[`ElemKind::ZmxRange`]、zmx のブロックの `path`・`from`・`to`・`config`）の要素: ブロックをそのまま持つ
//! （文書モデル 3 段目）。ファイル・何番目の玉か・面の範囲・構成の番号はブロックから読み書きする

use crate::combo::prelude::*;
use lensbench_project::{Block, LensSource};

use super::ElemKind;

/// .zmx の玉・取り込みの要素の欄（要素のブロック [`lensbench_project::Block`] に）
pub trait ZmxEdit {
    /// .zmx（file）の lens 番目の玉
    fn new_zmx_lens(file: &str, lens: usize) -> Block;
    /// .zmx（file）の取り込み（既定の範囲: 面 1〜像面の手前）
    fn new_zmx_range(file: &str) -> Block;
    /// 要素が読むファイル（.zmx の玉・取り込みの .zmx、ユーザーカタログの項目のファイル。ほかは空）
    fn source_file(&self) -> &str;
    /// 要素が読むファイルを書く（ファイルを読まない種類では何もしない）
    fn set_source_file(&mut self, file: String);
    /// .zmx の玉: 何番目の玉か（1 始まり）
    fn zmx_lens_no(&self) -> usize;
    /// .zmx の玉の何番目の玉かを書く
    fn set_zmx_lens_no(&mut self, k: usize);
    /// .zmx の玉・取り込みの基本のマルチコンフィグの番号（1 始まり。ほかの種類は 1）
    fn zmx_config(&self) -> usize;
    /// .zmx の玉・取り込みの基本の構成の番号を書く
    fn set_zmx_config(&mut self, k: usize);
    /// .zmx の取り込みの面 from〜to（0 は既定: 面 1〜像面の手前。ほかの種類は [0, 0]）
    fn range(&self) -> [usize; 2];
    /// .zmx の取り込みの面の範囲を書く（0 は既定）
    /// .zmx の絞りを使っていれば、新しい範囲の .zmx の絞りの面に置き直す（範囲の外なら絞りは無くなる）
    fn set_range(&mut self, r: [usize; 2]);
}

impl ZmxEdit for Block {
    fn new_zmx_lens(file: &str, lens: usize) -> Block {
        let mut p = Block::new(ElemKind::Zmx);
        p.set_source_file(file.to_string());
        p.set_zmx_lens_no(lens);
        p
    }

    fn new_zmx_range(file: &str) -> Block {
        let mut p = Block::new(ElemKind::ZmxRange);
        p.set_source_file(file.to_string());
        // .zmx の絞りを使う
        p.set_stop(p.zmx_stop_face());
        p
    }

    fn source_file(&self) -> &str {
        match (&self.kind(), self) {
            (
                ElemKind::Zmx,
                Block::Lens {
                    source: LensSource::Zmx { zmx, .. },
                    ..
                },
            ) => zmx,
            (ElemKind::ZmxRange, b) => b.import_file().map_or("", |f| &f.path),
            (ElemKind::Catalog, b) => b.user_item().map_or("", |u| &u.path),
            _ => "",
        }
    }

    fn set_source_file(&mut self, file: String) {
        match (&self.kind(), self) {
            (
                ElemKind::Zmx,
                Block::Lens {
                    source: LensSource::Zmx { zmx, .. },
                    ..
                },
            ) => *zmx = file,
            (ElemKind::ZmxRange, b) => {
                if let Some(f) = b.import_file_mut() {
                    f.path = file;
                }
            }
            (ElemKind::Catalog, b) => {
                if let Some(u) = b.user_item_mut() {
                    u.path = file;
                }
            }
            _ => {}
        }
    }

    fn zmx_lens_no(&self) -> usize {
        match self {
            Block::Lens {
                source: LensSource::Zmx { lens, .. },
                ..
            } => (*lens).max(1),
            _ => 1,
        }
    }

    fn set_zmx_lens_no(&mut self, k: usize) {
        if let Block::Lens {
            source: LensSource::Zmx { lens, .. },
            ..
        } = self
        {
            *lens = k.max(1);
        }
    }

    fn zmx_config(&self) -> usize {
        match (&self.kind(), self) {
            (
                ElemKind::Zmx,
                Block::Lens {
                    source: LensSource::Zmx { config, .. },
                    ..
                },
            ) => (*config).max(1),
            (ElemKind::ZmxRange, b) => b.import_file().map_or(1, |f| f.config.max(1)),
            _ => 1,
        }
    }

    fn set_zmx_config(&mut self, k: usize) {
        match (&self.kind(), self) {
            (
                ElemKind::Zmx,
                Block::Lens {
                    source: LensSource::Zmx { config, .. },
                    ..
                },
            ) => *config = k.max(1),
            (ElemKind::ZmxRange, b) => {
                if let Some(f) = b.import_file_mut() {
                    f.config = k.max(1);
                }
            }
            _ => {}
        }
    }

    fn range(&self) -> [usize; 2] {
        match (&self.kind(), self) {
            (ElemKind::ZmxRange, b) => b
                .import_file()
                .map_or([0, 0], |f| [f.from.unwrap_or(0), f.to.unwrap_or(0)]),
            _ => [0, 0],
        }
    }

    fn set_range(&mut self, r: [usize; 2]) {
        if self.kind() != ElemKind::ZmxRange {
            return;
        }
        let zmx_stop = self.stop().is_some() && self.stop() == self.zmx_stop_face();
        if let Some(f) = self.import_file_mut() {
            f.from = (r[0] > 0).then_some(r[0]);
            f.to = (r[1] > 0).then_some(r[1]);
        }
        self.set_stop(if zmx_stop { self.zmx_stop_face() } else { None });
    }
}
