//! 要素のブロックの種類と面の上書き・操作を読み書きする口
use crate::block_read::BlockRead;

use super::{Block, ElemKind, SurfEdit};
use lensbench_project::edit_ops::SurfaceOp;

/// 要素のブロックの種類と、面の上書き・操作の読み書き（要素のブロック [`lensbench_project::Block`] に）
pub trait ElemAccess {
    /// 要素の種類（ブロックから。欄で書けないブロックかは下書きを作るときに [`crate::combo_from::draft_of`]）
    fn kind(&self) -> ElemKind;
    /// 面の値の上書きがあるか
    fn has_edits(&self) -> bool;
    /// 面の値の上書きを f で変える（変わったときだけブロックに書き戻す）
    fn with_edits<R>(&mut self, f: impl FnOnce(&mut Vec<SurfEdit>) -> R) -> R;
    /// 面の値の上書きを es に（ブロックの `surface_edits` に書く。持てない種類＝BS などは何もしない）
    fn set_edits(&mut self, es: &[SurfEdit]);
    /// 面の絞り・ソルブ・ピックアップ（ブロックの `surface_ops`）。この要素の面（surface・dst）は要素の面の番号
    /// （座標ブレークを除く、`BlockRef::Sys(Ref::Index(i))`）、ほかの要素の面（src・other）は {"block": id, "surface": i}。
    /// 面の上書きを持てない種類（BS など）は空
    fn ops(&self) -> &[SurfaceOp];
    /// [`Block::ops`] を変える口（面の上書きを持てない種類は None）
    fn ops_mut(&mut self) -> Option<&mut Vec<SurfaceOp>>;
    /// 絞りにするこの要素の面（ブロックの `stop`。座標ブレークを除く番号、玉の前面は 0、.zmx の取り込みで .zmx の
    /// 絞りを使うときはその面）
    fn stop(&self) -> Option<usize>;
    /// [`Block::stop`] を書く（面の上書きを持てない種類は何もしない）
    fn set_stop(&mut self, v: Option<usize>);
}

impl ElemAccess for Block {
    fn kind(&self) -> ElemKind {
        crate::row_view::kind(self)
    }

    fn has_edits(&self) -> bool {
        self.faces().is_some_and(|f| !f.surface_edits.is_empty())
    }

    fn with_edits<R>(&mut self, f: impl FnOnce(&mut Vec<SurfEdit>) -> R) -> R {
        let before = self.edits();
        let mut v = before.clone();
        let r = f(&mut v);
        if v != before {
            self.set_edits(&v);
        }
        r
    }

    fn set_edits(&mut self, es: &[SurfEdit]) {
        let list = serde_json::from_value(crate::combo_tree::edits_json(es)).unwrap_or_default();
        if let Some(f) = self.faces_mut() {
            f.surface_edits = list;
        }
    }

    fn ops(&self) -> &[SurfaceOp] {
        self.faces().map_or(&[], |f| &f.surface_ops)
    }

    fn ops_mut(&mut self) -> Option<&mut Vec<SurfaceOp>> {
        self.faces_mut().map(|f| &mut f.surface_ops)
    }

    fn stop(&self) -> Option<usize> {
        self.faces().and_then(|f| f.stop)
    }

    fn set_stop(&mut self, v: Option<usize>) {
        if let Some(f) = self.faces_mut() {
            f.stop = v;
        }
    }
}
