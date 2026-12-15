//! .zmx の玉（[`ElemKind::Zmx`]、玉のブロックの `source` の `zmx`・`lens`・`config`）と .zmx の取り込み
//! （[`ElemKind::ZmxRange`]、zmx のブロックの `path`・`from`・`to`・`config`）の要素: ブロックをそのまま持つ
//! （文書モデル 3 段目）。ファイル・何番目の玉か・面の範囲・構成の番号はブロックから読み書きする

use lensbench_project::{Block, LensSource};

use super::{ElemKind, Pick};

impl Pick {
    /// .zmx（file）の lens 番目の玉
    pub fn new_zmx_lens(file: &str, lens: usize) -> Pick {
        let mut p = Pick::new(ElemKind::Zmx);
        p.set_source_file(file.to_string());
        p.set_zmx_lens_no(lens);
        p
    }

    /// .zmx（file）の取り込み（既定の範囲: 面 1〜像面の手前）
    pub fn new_zmx_range(file: &str) -> Pick {
        let mut p = Pick::new(ElemKind::ZmxRange);
        p.set_source_file(file.to_string());
        // .zmx の絞りを使う
        p.set_stop(p.zmx_stop_face());
        p
    }

    /// 要素が読むファイル（.zmx の玉・取り込みの .zmx、ユーザーカタログの項目のファイル。ほかは空）
    pub fn source_file(&self) -> &str {
        match (&self.kind(), &self.block) {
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

    /// 要素が読むファイルを書く（ファイルを読まない種類では何もしない）
    pub fn set_source_file(&mut self, file: String) {
        match (&self.kind(), &mut self.block) {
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

    /// .zmx の玉: 何番目の玉か（1 始まり）
    pub fn zmx_lens_no(&self) -> usize {
        match &self.block {
            Block::Lens {
                source: LensSource::Zmx { lens, .. },
                ..
            } => (*lens).max(1),
            _ => 1,
        }
    }

    /// .zmx の玉の何番目の玉かを書く
    pub fn set_zmx_lens_no(&mut self, k: usize) {
        if let Block::Lens {
            source: LensSource::Zmx { lens, .. },
            ..
        } = &mut self.block
        {
            *lens = k.max(1);
        }
    }

    /// .zmx の玉・取り込みの基本のマルチコンフィグの番号（1 始まり。ほかの種類は 1）
    pub fn zmx_config(&self) -> usize {
        match (&self.kind(), &self.block) {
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

    /// .zmx の玉・取り込みの基本の構成の番号を書く
    pub fn set_zmx_config(&mut self, k: usize) {
        match (&self.kind(), &mut self.block) {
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

    /// .zmx の取り込みの面 from〜to（0 は既定: 面 1〜像面の手前。ほかの種類は [0, 0]）
    pub fn range(&self) -> [usize; 2] {
        match (&self.kind(), &self.block) {
            (ElemKind::ZmxRange, b) => b
                .import_file()
                .map_or([0, 0], |f| [f.from.unwrap_or(0), f.to.unwrap_or(0)]),
            _ => [0, 0],
        }
    }

    /// .zmx の取り込みの面の範囲を書く（0 は既定）
    /// .zmx の絞りを使っていれば、新しい範囲の .zmx の絞りの面に置き直す（範囲の外なら絞りは無くなる）
    pub fn set_range(&mut self, r: [usize; 2]) {
        if self.kind() != ElemKind::ZmxRange {
            return;
        }
        let zmx_stop = self.stop().is_some() && self.stop() == self.zmx_stop_face();
        if let Some(f) = self.block.import_file_mut() {
            f.from = (r[0] > 0).then_some(r[0]);
            f.to = (r[1] > 0).then_some(r[1]);
        }
        self.set_stop(if zmx_stop { self.zmx_stop_face() } else { None });
    }
}
