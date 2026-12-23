//! 面の表の操作（絞り・面の挿入と削除と写し）を、要素で組んだ系の文書の操作にする

use lensbench_docedit::doc_edit as de;
use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::elem::ElemKind;
use lensbench_docedit::gui_view::GuiView;
use lensbench_gui_base::i18n::tr;
use lensbench_project::doc_ops::DocOp;
use lensbench_project::{Block, Project};

use super::{face_of, Row};

/// 操作を作るときの、今の文書と組んだ系の行
#[derive(Clone, Copy)]
pub struct SysOps<'a> {
    pub doc: &'a Project,
    pub gui: &'a GuiView,
    pub view: &'a DocView,
    pub rows: &'a [Row],
    /// 要素ごとの面の範囲（[`super::elem_spans`]）と、経路に沿った要素の id
    pub spans: &'a [Option<[usize; 2]>],
    pub ids: &'a [String],
}

fn outside() -> String {
    tr("Surface outside the elements").into()
}

fn only_editable() -> String {
    tr("Surfaces can be added or removed only in a custom lens or a surface list").into()
}

fn locked() -> String {
    tr("A locked element cannot be changed").into()
}

/// 木に絞りの要素があるか（無ければ、絞りは前の絞りか要素の面）
fn has_stop(bs: &[Block]) -> bool {
    bs.iter().any(|b| match b {
        Block::Stop { id, .. } => !id.is_empty(),
        Block::Group { blocks, .. } => has_stop(blocks),
        Block::Splitter { spec, .. } => {
            let p = &spec.ports;
            has_stop(&p.b) || has_stop(&p.c) || has_stop(&p.d)
        }
        _ => false,
    })
}

/// 前の絞り（系の面 1）が出入りしたとき（有る無しが lead.0 → lead.1）の、要素の外の面 k の新しい番号。それより後ろの
/// 要素の外の面（像面など）の番号がずれる。物体（面 0）はずれない、消えた絞りの行は None
pub fn outside_face_after(lead: (bool, bool), k: usize) -> Option<usize> {
    match (lead, k) {
        ((a, b), k) if a == b => Some(k),
        (_, 0) => Some(0),
        ((_, true), k) => Some(k + 1),
        ((_, false), 1) => None,
        ((_, false), k) => Some(k - 1),
    }
}

impl<'a> SysOps<'a> {
    fn id(&self, k: usize) -> Option<&'a str> {
        let id = self.ids.get(k).map(String::as_str);
        id.filter(|id| !id.is_empty())
    }

    /// 要素の面の絞りをやめる（前の絞り・絞りの要素に戻る）
    pub fn unset_stop(&self) -> Result<Vec<DocOp>, String> {
        de::stop_ops(self.doc, None).ok_or_else(outside)
    }

    /// 系の面 j を絞りにする。絞りの要素の面なら、面の絞りをやめる（前の絞りの出入りも）
    pub fn set_stop(&self, j: usize) -> Result<Vec<DocOp>, String> {
        match face_of(self.rows, self.spans, j) {
            // 絞りの要素そのもの
            Some((k, _)) if self.view.kind(k) == ElemKind::Stop => self.unset_stop(),
            Some((k, i)) => {
                let id = self.id(k).ok_or_else(outside)?;
                de::stop_ops(self.doc, Some((id, i))).ok_or_else(outside)
            }
            // 前の絞り（要素の外）に戻す
            None if !has_stop(&self.doc.blocks)
                && self.rows.get(j).is_some_and(|r| r.comment == "STOP") =>
            {
                self.unset_stop()
            }
            None => Err(outside()),
        }
    }

    /// 自作のレンズか面の並びの面 j（要素の番号と、要素の面の番号）
    fn editable(&self, j: usize) -> Option<(usize, usize)> {
        face_of(self.rows, self.spans, j)
            .filter(|&(k, _)| matches!(self.view.kind(k), ElemKind::Lens | ElemKind::Surfaces))
    }

    /// 面 j の前に面を足す（after なら面 j−1 の後）。自作のレンズ・面の並びの中は面の数を変え、要素の外（前の絞り・像面の
    /// 前・要素の間の空気）や面を足せない要素の端には平面 1 枚の面の並びを置く。
    ///
    /// 2 つ目の返り値は、足した面が表の行 j と違う所に入るときの行（要素の外に足したとき。前の絞りの行の前に足しても、
    /// 面は絞りの後に入る）
    pub fn insert(&self, j: usize, after: bool) -> Result<(Vec<DocOp>, Option<usize>), String> {
        let at = if after { j.saturating_sub(1) } else { j };
        if let Some((k, i)) = self.editable(at) {
            return Ok((self.count(k, i + usize::from(after), false)?, None));
        }
        if j == 0 {
            return Err(only_editable());
        }
        let edge = |k: usize, n: usize| self.spans[k].map(|s| s[n]) == Some(at);
        let (pos, row) = match face_of(self.rows, self.spans, at) {
            Some((k, _)) if after && edge(k, 1) => (k + 1, None),
            Some((k, _)) if !after && edge(k, 0) => (k, None),
            Some(_) => return Err(only_editable()),
            None => {
                let pos = self
                    .spans
                    .iter()
                    .position(|s| s.is_some_and(|s| s[0] > at))
                    .unwrap_or(self.spans.len());
                // 足した面の行は、次の要素の最初の面の行（無ければ像面の行）
                let row = self.spans[pos..]
                    .iter()
                    .find_map(|s| s.map(|s| s[0]))
                    .unwrap_or(self.rows.len().saturating_sub(1));
                (pos, Some(row))
            }
        };
        // 要素の前か、像面の前（経路の最後の要素の後）
        let (ops, _) = match self.id(pos) {
            Some(id) => de::plane_ops(self.doc, id),
            None => de::plane_end_ops(&self.gui.on_path(self.doc)),
        }
        .ok_or_else(outside)?;
        Ok((ops, row))
    }

    /// 面 j を消す（自作のレンズ・面の並びの中だけ）。面の並びの最後の 1 面を消すと、要素ごと外す（間隔は前の行の後の
    /// 空気に足す）
    pub fn delete(&self, j: usize) -> Result<Vec<DocOp>, String> {
        let (k, i) = self.editable(j).ok_or_else(only_editable)?;
        let id = self.id(k).ok_or_else(outside)?;
        let one = |b: &Block| matches!(b, Block::Surfaces { surfaces, .. } if surfaces.len() == 1);
        if de::find_block(&self.doc.blocks, id).is_some_and(one) {
            return de::remove_plane_ops(self.doc, id).ok_or_else(outside)?;
        }
        self.count(k, i, true)
    }

    /// 要素 k の中身の pos に面を足す・pos の面を消す（ほかの所の面の参照の番号も付け替える）
    fn count(&self, k: usize, pos: usize, remove: bool) -> Result<Vec<DocOp>, String> {
        let id = self.id(k).ok_or_else(outside)?;
        if self.gui.is_locked(id) {
            return Err(locked());
        }
        de::face_count_ops(self.doc, id, pos, remove)
    }

    /// 面 j の写しをすぐ後ろに足す（自作のレンズ・面の並びの中だけ）
    pub fn duplicate(&self, j: usize) -> Result<Vec<DocOp>, String> {
        let (k, i) = face_of(self.rows, self.spans, j).ok_or_else(outside)?;
        let id = self.id(k).ok_or_else(outside)?;
        if self.gui.is_locked(id) {
            return Err(locked());
        }
        de::face_copy_ops(self.doc, id, i)
    }
}
