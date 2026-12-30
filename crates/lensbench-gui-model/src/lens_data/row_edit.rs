//! 行の挿入・削除・写しを、表から頼む操作に（どの行・どのブロックに効くか、断る理由）

use std::collections::BTreeSet;

use lensbench_gui_base::i18n::{tr, trf};
use serde_json::json;

use super::{locked_at, Act, Block, Row};

/// 面 j の後で要素を分ける操作と、その名前（右クリックの欄）
pub fn split_item(j: usize) -> (&'static str, Act) {
    let op = json!({ "op": "split_after", "surface": j });
    let name = tr("Split the element after this surface");
    (name, Act::Ops(vec![op]))
}

/// 行にすること
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowEdit {
    InsertBefore,
    InsertAfter,
    Delete,
    Duplicate,
}

/// 行の編集の結果
#[derive(Debug, Clone, PartialEq)]
pub struct RowEdited {
    pub act: Act,
    /// 足した面が入る行（面の数が変わったら、今のセルをそこへ）
    pub added: Option<usize>,
    /// 消した後の今の行（範囲の選びもやめる）
    pub now: Option<usize>,
}

impl RowEdited {
    fn act(act: Act) -> RowEdited {
        RowEdited {
            act,
            added: None,
            now: None,
        }
    }

    fn refused(why: impl Into<String>) -> RowEdited {
        RowEdited::act(Act::Refused(why.into()))
    }
}

/// 行の編集を決めるときの表
#[derive(Clone, Copy)]
pub struct TableRows<'a> {
    pub rows: &'a [Row],
    pub blocks: &'a [Block],
    /// ロックしたブロックの名前
    pub locked: &'a BTreeSet<String>,
    /// 選んだ行
    pub selected: &'a [usize],
    /// 行 j がたたんだブロックなら (ブロック, 最初の面)
    pub fold: &'a dyn Fn(usize) -> Option<(usize, usize)>,
}

impl TableRows<'_> {
    /// 行 j（たたんだブロックの行の鍵は最後の面）に e をする操作
    pub fn edit(&self, j: usize, e: RowEdit) -> RowEdited {
        let fold = (self.fold)(j);
        // たたんだブロックの行は、ブロックの最初の面
        let first = fold.map_or(j, |(_, a)| a);
        // たたんだ行の写しは要素ごとなので、中身のロックでは止めない（木・図と同じ）。挿入は、足す所がロックした
        // ブロックの中のときだけ止める（端の前後は要素の外）。削除のロックは、要素ごとかどうかで変わるので後で見る
        let lock = match e {
            RowEdit::InsertBefore => self.locked_inside(first),
            RowEdit::InsertAfter => self.locked_inside(j + 1),
            RowEdit::Delete => None,
            RowEdit::Duplicate if fold.is_some() => None,
            _ => locked_at(self.blocks, self.locked, first),
        };
        if let Some(n) = lock {
            return RowEdited::refused(trf(
                "The contents of {} are locked (surfaces and glass)",
                &[&n],
            ));
        }
        match e {
            RowEdit::InsertBefore => self.insert(first.max(1), false),
            RowEdit::InsertAfter => {
                // たたんだブロックの行はブロックの最後の面の後。像面の後には足せないので像面の前
                let last = self.rows.len().saturating_sub(1);
                let at = (j + 1).min(last).max(1);
                self.insert(at, at == j + 1)
            }
            RowEdit::Duplicate => self.duplicate(j, fold),
            RowEdit::Delete => self.delete(j, fold),
        }
    }

    /// 面 at の前が、ロックしたブロックの中か（中ならその名前）
    fn locked_inside(&self, at: usize) -> Option<String> {
        let inside = |b: &&Block| {
            b.surfs.contains(&at) && at.checked_sub(1).is_some_and(|k| b.surfs.contains(&k))
        };
        let mut held = (self.blocks.iter()).filter(|b| self.locked.contains(&b.name));
        held.find(inside).map(|b| b.name.clone())
    }

    /// 面 at の前に足す。after は前の面の要素の中身に足す（要素の境目でどちらに足すか）
    fn insert(&self, at: usize, after: bool) -> RowEdited {
        let op = json!({ "op": "insert_surface", "at": at, "surface": {}, "after": after });
        RowEdited {
            added: Some(at),
            ..RowEdited::act(Act::Ops(vec![op]))
        }
    }

    /// 写しを後ろに足す: たたんだ行はブロック（要素）ごと、面は同じ値の面を
    fn duplicate(&self, j: usize, fold: Option<(usize, usize)>) -> RowEdited {
        if let Some((i, _)) = fold {
            return RowEdited::act(Act::Duplicate(self.blocks[i].name.clone()));
        }
        if j == 0 || j + 1 == self.rows.len() {
            return RowEdited::refused(tr("The object and image surfaces cannot be duplicated"));
        }
        let op = json!({ "op": "duplicate_surface", "surface": j });
        RowEdited {
            added: Some(j + 1),
            ..RowEdited::act(Act::Ops(vec![op]))
        }
    }

    /// 選んだ行（無ければ行 j）の面をまとめて消す。たたんだ行はブロックの面の全部。要素ごと消すか面だけを消すかと、
    /// 残す面（絞り・ロック）は [`super::SysOps::delete`] が決める
    fn delete(&self, j: usize, fold: Option<(usize, usize)>) -> RowEdited {
        let one = [j];
        let rows = match self.selected {
            [] | [_] => &one[..],
            all => all,
        };
        if let ([_], Some((i, _))) = (rows, fold) {
            let group = self.blocks.iter().any(|b| b.parent == Some(i));
            if !group {
                return RowEdited::act(Act::Remove(self.blocks[i].name.clone()));
            }
        }
        let faces: BTreeSet<usize> = (rows.iter())
            .flat_map(|&k| match (self.fold)(k) {
                Some((i, _)) => self.blocks[i].surfs.clone(),
                None => vec![k],
            })
            .filter(|&k| k != 0 && k + 1 != self.rows.len())
            .collect();
        let Some(&top) = faces.first() else {
            return RowEdited::refused(tr("The object and image surfaces cannot be deleted"));
        };
        let op = json!({ "op": "delete_surfaces", "surfaces": faces });
        RowEdited {
            now: Some(top.min(self.rows.len() - 2)),
            ..RowEdited::act(Act::Ops(vec![op]))
        }
    }
}
