//! 面の表の操作（絞り・面の挿入と削除と写し）を、要素で組んだ系の文書の操作にする

use lensbench_core::system::ApertureKind;
use lensbench_docedit::doc_edit as de;
use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::elem::ElemKind;
use lensbench_docedit::face_edit::FaceWrite;
use lensbench_docedit::gui_view::GuiView;
use lensbench_gui_base::i18n::{tr, trf};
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

/// 要素の面でない行（要素の偏心・チルト、2 回目からの通過）だけを消そうとした
fn follows() -> String {
    tr("These rows follow from an element (its decenter or tilt, or a return pass). To delete the element, select its surfaces on the first pass").into()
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
                let mut ops = de::stop_ops(self.doc, Some((id, i))).ok_or_else(outside)?;
                ops.extend(self.stop_size(j, k, i)?);
                Ok(ops)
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

    /// 開口を絞りの大きさで決める系で、クリア半径が自動の面 j（要素 k の面 i）を絞りにするとき、今見えている半径を
    /// 固定の値として書く操作。絞りの半径は開口そのもので光線からは求まらず、自動のままだと開口が 0 になる
    fn stop_size(&self, j: usize, k: usize, i: usize) -> Result<Vec<DocOp>, String> {
        let float = self.doc.aperture.kind == ApertureKind::Float;
        let Some(r) = self.rows.get(j) else {
            return Ok(Vec::new());
        };
        if !float || !r.semi_auto || r.semi <= 0.0 {
            return Ok(Vec::new());
        }
        let w = FaceWrite::Face {
            k,
            rel: i,
            key: "semi".into(),
            value: r.semi.into(),
        };
        let doc = self.gui.on_path(self.doc);
        let counts = super::face_counts(self.rows, self.spans);
        de::face_ops(&doc, self.ids, &counts, self.gui.state.as_deref(), &[w])
            .ok_or_else(outside)?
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

    /// 面 js を消す。要素の面を全部選んでいれば、その要素を後の空気ごと外す（木・図で外すのと同じ。1 面だけの面の並びは、
    /// 間隔を前の行の後の空気に足す）。一部だけなら面を消す（自作のレンズ・面の並びの中だけ）。
    ///
    /// 絞りの要素・要素の途中の絞りの面・ロックした面（要素ごとなら、位置もロックした要素）は残す。1 つも消せなければ、
    /// その理由の誤り。当てられない面が 1 つでもあれば全部やめる
    pub fn delete(&self, js: &[usize]) -> Result<Vec<DocOp>, String> {
        let (mut doc, mut ops) = (self.doc.clone(), Vec::new());
        let mut kept = None;
        let on = |j: &usize| js.contains(j);
        let faces = |[a, b]: [usize; 2]| -> Vec<usize> {
            let face = |&j: &usize| self.rows.get(j).is_some_and(|r| !r.is_cb());
            (a..=b).filter(face).collect()
        };
        // 丸ごと外す要素
        let whole = |k: usize| {
            let faces = self.spans[k].map(faces).unwrap_or_default();
            !faces.is_empty() && faces.iter().all(on) && self.view.kind(k) != ElemKind::Stop
        };
        let gone: Vec<&Block> = (0..self.spans.len())
            .filter(|&k| whole(k) && !self.view.fixed(k))
            .filter_map(|k| de::find_block(&self.doc.blocks, self.id(k)?))
            .collect();
        // 丸ごと外す要素の中（BS の枝）の要素は、一緒に消える
        let inside = |k: usize| {
            self.id(k).is_some_and(|id| {
                gone.iter()
                    .any(|b| b.id() != id && de::find_block(std::slice::from_ref(*b), id).is_some())
            })
        };
        // 後ろから（消すと後ろの面・要素の番号がずれる）
        for (k, span) in self.spans.iter().enumerate().rev() {
            let Some([a, b]) = *span else { continue };
            let faces = faces([a, b]);
            if !faces.iter().any(on) || inside(k) {
                continue;
            }
            let steps = if whole(k) {
                if self.view.fixed(k) {
                    kept = Some(trf("{} is locked", &[&self.view.label(k)]));
                    continue;
                }
                vec![None]
            } else {
                let mut steps = Vec::new();
                for (i, j) in faces.iter().enumerate().rev().filter(|(_, j)| on(j)) {
                    if self.rows[*j].stop {
                        kept = Some(tr("The stop surface cannot be deleted (move the stop to another surface first)").into());
                    } else if self.view.locked(k) {
                        kept = Some(trf(
                            "The contents of {} are locked (surfaces and glass)",
                            &[&self.view.label(k)],
                        ));
                    } else {
                        steps.push(Some(i));
                    }
                }
                steps
            };
            for face in steps {
                let now = SysOps { doc: &doc, ..*self };
                let more = match face {
                    None => now.remove(k)?,
                    Some(i) => now.delete_face(k, i)?,
                };
                doc = lensbench_project::doc_ops::apply(&doc, &more)?;
                ops.extend(more);
            }
        }
        if !ops.is_empty() {
            return Ok(ops);
        }
        // 前の絞り（要素の外）
        let lead = |&j: &usize| self.rows.get(j).is_some_and(|r| r.stop);
        let middle = |&j: &usize| 0 < j && j + 1 < self.rows.len();
        Err(kept.unwrap_or_else(|| {
            if js.iter().any(lead) {
                tr("The stop surface cannot be deleted (move the stop to another surface first)")
                    .into()
            } else if js.iter().any(middle) {
                follows()
            } else {
                outside()
            }
        }))
    }

    /// 要素 k を外す
    fn remove(&self, k: usize) -> Result<Vec<DocOp>, String> {
        let id = self.id(k).ok_or_else(outside)?;
        let one = |b: &Block| matches!(b, Block::Surfaces { surfaces, .. } if surfaces.len() == 1);
        let plane = de::find_block(&self.doc.blocks, id).is_some_and(one);
        if plane && !self.view.locked(k) {
            return de::remove_plane_ops(self.doc, id).ok_or_else(outside)?;
        }
        de::remove_elem_ops(self.doc, id).ok_or_else(outside)?
    }

    /// 要素 k の面 i だけを消す
    fn delete_face(&self, k: usize, i: usize) -> Result<Vec<DocOp>, String> {
        if !matches!(self.view.kind(k), ElemKind::Lens | ElemKind::Surfaces) {
            return Err(tr("Single surfaces can be deleted only in a custom lens or a surface list (to delete the whole element, select all its surfaces)").into());
        }
        self.count(k, i, true)
    }

    /// 要素 k の中身の pos に面を足す・pos の面を消す（ほかの所の面の参照の番号も付け替える）
    fn count(&self, k: usize, pos: usize, remove: bool) -> Result<Vec<DocOp>, String> {
        let id = self.id(k).ok_or_else(outside)?;
        if self.gui.is_locked(id) {
            return Err(locked());
        }
        de::face_count_ops(self.doc, self.gui.state.as_deref(), id, pos, remove)
    }

    /// 面の並び・取り込んだ .zmx を面 j の後の空気で 2 つに分ける。取り込みの分は、当てる前に
    /// [`lensbench_project::doc_ops::measured`] でファイルの面の番号を入れる
    pub fn split(&self, j: usize) -> Result<Vec<DocOp>, String> {
        let (k, after) = face_of(self.rows, self.spans, j).ok_or_else(outside)?;
        let id = self.id(k).ok_or_else(outside)?;
        let import = self.view.kind(k) == ElemKind::ZmxRange;
        if !import && self.view.kind(k) != ElemKind::Surfaces {
            return Err(tr("Only a surface list or an imported .zmx can be split").into());
        }
        if self.gui.is_locked(id) || self.gui.place_locked(id) {
            return Err(locked());
        }
        let ops = vec![DocOp::SplitBlock {
            block: id.to_string(),
            after,
            to: de::find_block(&self.doc.blocks, id)
                .map(|b| lensbench_docedit::fig_edit::new_id(self.doc, b))
                .unwrap_or_default(),
            file: None,
        }];
        if !import {
            lensbench_project::doc_ops::apply(self.doc, &ops)
                .map_err(|e| lensbench_core::i18n::tr(&e).to_string())?;
        }
        Ok(ops)
    }

    /// 面 j の写しをすぐ後ろに足す（自作のレンズ・面の並びの中だけ）
    pub fn duplicate(&self, j: usize) -> Result<Vec<DocOp>, String> {
        let (k, i) = face_of(self.rows, self.spans, j).ok_or_else(outside)?;
        let id = self.id(k).ok_or_else(outside)?;
        if self.gui.is_locked(id) {
            return Err(locked());
        }
        de::face_copy_ops(self.doc, self.gui.state.as_deref(), id, i)
    }
}
