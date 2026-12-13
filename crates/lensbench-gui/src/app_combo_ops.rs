//! 組合せの系の絞り・ソルブ・ピックアップ・面の挿入削除: 面の表の操作を組合せの要素の surface_ops・中身の面にする
//! （app.rs から分けた）

use super::*;
use lensbench_project::edit_ops::{EditOp, Ref};

impl Core {
    /// 組合せの系の面の操作（serve の edit の操作）を組合せの要素にする。絞り・面の挿入削除はここで、ソルブ・
    /// ピックアップは serve の write_back でブロックの面の操作にして、返事で要素に当てる（[`Self::take_write_back`]）。
    /// write_back を頼んだら true（組み直すのは返事の後）
    pub(super) fn combo_ops(
        &mut self,
        spans: &[Option<[usize; 2]>],
        ids: &[String],
        ops: &[Value],
    ) -> Result<bool, String> {
        let lead0 = self.d.doc.view().lead_stop;
        let r = self.combo_ops_inner(spans, ids, ops);
        // 前の絞りが出入りすると面の番号がずれるので、選んだ面も合わせる
        let lead1 = self.d.doc.view().lead_stop;
        if lead0 != lead1 {
            if let Some((j, c)) = self.d.p.ld.cur {
                self.d.p.ld.cur = Some(if lead1 {
                    (j + 1, c)
                } else {
                    (j.saturating_sub(1), c)
                });
            }
        }
        r
    }

    /// 組合せの欄の編集を文書の操作にして当てる。間隔は面の表と同じ当て先（[`Self::apply_writes`]）。操作にできない形
    /// （分岐した BS を裏返す・入れ替える）は断る
    pub(super) fn combo_edit(&mut self, e: crate::catalog::ComboEdit) -> Result<(), String> {
        use crate::catalog::ComboEdit as E;
        use lensbench_combo::doc_edit as de;
        let ids = self.d.doc.view().span_ids();
        let t = self
            .d
            .doc
            .truth()
            .ok_or_else(|| tr("The combination can't be written as a project").to_string())?;
        let id = |k: usize| ids.get(k).filter(|x| !x.is_empty()).map(String::as_str);
        let ops = match &e {
            E::Name(n) => Some(vec![lensbench_project::doc_ops::DocOp::SetProject {
                fields: Map::from_iter([("name".to_string(), json!(n))]),
            }]),
            E::Reverse(k, on) => id(*k).and_then(|i| de::reverse_ops(&t, i, *on)),
            E::Air(k, x) => {
                let w = lensbench_combo::face_edit::FaceWrite::Gap { k: *k, t: *x };
                let m = self.face_map(&[]);
                return self.apply_writes(&t, &m, vec![w]);
            }
            E::Remove(k) => id(*k).and_then(|i| de::remove_elem_ops(&t, i)),
            E::Swap(k, d) => id(*k).and_then(|i| de::swap_ops(&t, i, *d)),
            // 機構部品の並びは正の写しに置いた差の操作
            E::Mechanics(ms) => {
                let mut d = t.clone();
                d.mechanics = ms.clone();
                Some(lensbench_project::doc_ops::diff(&t, &d)?)
            }
        };
        let ops = ops.ok_or_else(|| tr("The element can't be written back").to_string())?;
        self.apply_doc_ops(&ops)
    }

    /// 系の絞りを経路の要素 k の面 i にする（None なら面の絞りをやめる）文書の操作（[`lensbench_combo::doc_edit::stop_ops`]。
    /// 前の絞りの出入りも）
    fn stop_to(&mut self, at: Option<(usize, usize)>, ids: &[String]) -> Result<(), String> {
        let outside = || tr("Surface outside the combination elements").to_string();
        let at = match at {
            Some((k, i)) => Some((
                ids.get(k)
                    .filter(|id| !id.is_empty())
                    .ok_or_else(outside)?
                    .clone(),
                i,
            )),
            None => None,
        };
        let t = self
            .d
            .doc
            .truth()
            .ok_or_else(|| tr("The combination can't be written as a project").to_string())?;
        let ops =
            lensbench_combo::doc_edit::stop_ops(&t, at.as_ref().map(|(id, i)| (id.as_str(), *i)))
                .ok_or_else(outside)?;
        self.apply_doc_ops(&ops)
    }

    fn combo_ops_inner(
        &mut self,
        spans: &[Option<[usize; 2]>],
        ids: &[String],
        ops: &[Value],
    ) -> Result<bool, String> {
        let outside = || tr("Surface outside the combination elements").to_string();
        let mut remote = Vec::new();
        for op in ops {
            // 絞りをやめる（GUI だけの操作）
            if op["op"] == "unset_stop" {
                self.stop_to(None, ids)?;
                continue;
            }
            // 面の挿入・削除: 自作の玉・面の並びの中身の面を足し引きする。"after" は面 at−1 の後に足す
            // （GUI だけの欄。要素の境目でどちらの要素に足すかを決める）
            if op["op"] == "insert_surface" || op["op"] == "delete_surface" {
                let ins = op["op"] == "insert_surface";
                let j = op[if ins { "at" } else { "surface" }]
                    .as_u64()
                    .ok_or_else(outside)? as usize;
                let after = ins && op["after"] == json!(true);
                self.face_count(spans, ids, j, ins, after)?;
                continue;
            }
            let name = op["op"].as_str().unwrap_or_default().to_string();
            let op = EditOp::deserialize(op).map_err(|e| format!("{name}: {e}"))?;
            match op {
                EditOp::SetStop(o) => {
                    let j = match o.surface {
                        Ref::Index(j) => j,
                        Ref::Name(_) => return Err(outside()),
                    };
                    // 絞りの要素が無い（前の絞りの系）
                    fn has_stop(bs: &[lensbench_project::Block]) -> bool {
                        use lensbench_project::Block as B;
                        bs.iter().any(|b| match b {
                            B::Stop { id, .. } => !id.is_empty(),
                            B::Group { blocks, .. } => has_stop(blocks),
                            B::Splitter { spec, .. } => {
                                has_stop(&spec.ports.b)
                                    || has_stop(&spec.ports.c)
                                    || has_stop(&spec.ports.d)
                            }
                            _ => false,
                        })
                    }
                    let lead = self.d.doc.truth_ref().is_some_and(|t| !has_stop(&t.blocks));
                    match self.combo_face(spans, j) {
                        Some((k, i)) => {
                            if self.d.doc.view().kind(k) == combo::ElemKind::Stop {
                                // 絞りの要素そのもの
                                self.stop_to(None, ids)?;
                            } else {
                                self.stop_to(Some((k, i)), ids)?;
                            }
                        }
                        // 前の絞り（要素の外）に戻す
                        None if lead
                            && self
                                .d
                                .sys
                                .ld_rows
                                .get(j)
                                .is_some_and(|r| r.comment == "STOP") =>
                        {
                            self.stop_to(None, ids)?
                        }
                        None => return Err(outside()),
                    }
                }
                // ソルブ・ピックアップ: serve で要素のブロックの面の操作にする（面の名前で要素と面を決める）
                o @ (EditOp::AddSolve(_)
                | EditOp::RemoveSolve { .. }
                | EditOp::AddMacroSolve(_)
                | EditOp::RemoveMacroSolve { .. }
                | EditOp::AddPickup(_)
                | EditOp::RemovePickup { .. }) => remote.push(o),
                _ => return Err(trf("{} is not available in a combination", &[&name])),
            }
        }
        if remote.is_empty() {
            return Ok(false);
        }
        self.call(Tag::WriteBack, Call::WriteBack { ops: remote });
        Ok(true)
    }

    /// 面の表の面 j の前に面を足す（after なら面 j−1 の後、ins でなければ面 j を消す）文書の操作。自作の玉・面の並びの
    /// 中は面の数を変え、要素の外（前の絞り・像面の前・要素の間の空気）や面を足せない要素の端には平面 1 枚の面の並びを
    /// 置く（11/16 masa 決定: 表から自由に面を足す）。面の並びの最後の 1 面を消すと要素ごと外す
    fn face_count(
        &mut self,
        spans: &[Option<[usize; 2]>],
        ids: &[String],
        j: usize,
        ins: bool,
        after: bool,
    ) -> Result<(), String> {
        use lensbench_combo::doc_edit as de;
        let outside = || tr("Surface outside the combination elements").to_string();
        let only = || {
            tr("Surfaces can be added or removed only in a custom lens or a surface list")
                .to_string()
        };
        let t = self
            .d
            .doc
            .truth()
            .ok_or_else(|| tr("The combination can't be written as a project").to_string())?;
        let at = if after { j.saturating_sub(1) } else { j };
        let view = self.d.doc.view();
        let editable = |k: usize| {
            matches!(
                view.kind(k),
                combo::ElemKind::Lens | combo::ElemKind::Surfaces
            )
        };
        let (k, i) = match self.combo_face(spans, at) {
            Some((k, i)) if editable(k) => (k, i),
            found if ins && j > 0 => {
                let last = |k: usize| spans[k].map(|s| s[1]) == Some(at);
                let first = |k: usize| spans[k].map(|s| s[0]) == Some(at);
                let pos = match found {
                    Some((k, _)) if after && last(k) => k + 1,
                    Some((k, _)) if !after && first(k) => k,
                    Some(_) => return Err(only()),
                    None => {
                        let pos = spans
                            .iter()
                            .position(|s| s.is_some_and(|s| s[0] > at))
                            .unwrap_or(spans.len());
                        // 足した面の行は、次の要素の最初の面の行（無ければ像面の行）。前の絞りの行の前に足したときも
                        // 面は絞りの後に入るので、今のセルをそちらへ
                        let row = spans[pos..]
                            .iter()
                            .find_map(|s| s.map(|s| s[0]))
                            .unwrap_or(self.d.sys.ld_rows.len().saturating_sub(1));
                        self.d.p.ld.insert_lands_at(row);
                        pos
                    }
                };
                // 要素の前か、像面の前（経路の最後の要素の後）
                let (ops, _) = match ids.get(pos).filter(|id| !id.is_empty()) {
                    Some(id) => de::plane_ops(&t, id),
                    None => de::plane_end_ops(&t),
                }
                .ok_or_else(outside)?;
                return self.apply_doc_ops(&ops);
            }
            _ => return Err(only()),
        };
        let id = ids.get(k).filter(|id| !id.is_empty()).ok_or_else(outside)?;
        let surfaces = |b: &lensbench_project::Block| match b {
            lensbench_project::Block::Surfaces { surfaces, .. } => Some(surfaces.len()),
            _ => None,
        };
        // 面の並びの最後の 1 面を消すと、要素ごと外す（間隔は前の行の後の空気に足す）
        if !ins && de::find_block(&t.blocks, id).and_then(surfaces) == Some(1) {
            let ops = de::remove_plane_ops(&t, id).ok_or_else(outside)??;
            return self.apply_doc_ops(&ops);
        }
        if self.d.doc.gui_view().is_locked(id) {
            return Err(tr("A locked element cannot be changed").into());
        }
        // ほかの所の面の参照の番号を付け替え（renumber_surfaces）、要素の中身を書く
        let pos = if ins { i + usize::from(after) } else { i };
        let ops = de::face_count_ops(&t, id, pos, !ins)?;
        self.apply_doc_ops(&ops)
    }

    /// serve の write_back の返事: 面の操作が変わったブロックを、同じ id の要素の edits・ops にする。固定した要素は
    /// 変えない
    pub(super) fn take_write_back(&mut self, v: &Value) -> Result<bool, String> {
        let t = self
            .d
            .doc
            .truth()
            .ok_or_else(|| tr("The combination can't be written as a project").to_string())?;
        let (ops, locked) = lensbench_combo::doc_edit::write_back_ops(&t, v)?;
        let changed = !ops.is_empty();
        if changed {
            self.apply_doc_ops(&ops)?;
        }
        if locked {
            return Err(tr("A locked element cannot be changed").into());
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lensbench_project::edit_ops::{BlockRef, SolveOp, SolveWhat};
    use lensbench_project::surface_ops;

    /// .zmx を取り込んだ要素（A0）の、元の .zmx にある最後の厚さのソルブを外せる。置き直したソルブを外しても
    /// 元のソルブには戻らない（1 回で外れる）。保存して開き直しても同じ
    #[test]
    fn drop_source_solve_of_zmx_element() {
        let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let glass = vec![root.join("tests/glass")];
        let zmx = root.join("tests/refs/A0/system.zmx");
        let p = json!({ "wavelengths": [{ "um": 0.5875618 }], "aperture": { "type": "epd", "value": 10 },
            "blocks": [{ "type": "import", "id": "zmx", "source": {"file": {"path": zmx.display().to_string()}}, "stop": 4 }, { "type": "air", "t": 0 }] });
        let mut c = combo::Combo::from_project(&p, &root).unwrap();
        assert_eq!(c.elems()[0].kind(), combo::ElemKind::ZmxRange);
        let solves = |c: &combo::Combo| {
            let t = lensbench_project::Project::from_json(&c.project().to_string())
                .and_then(|q| {
                    lensbench_project::expand(
                        &q,
                        &lensbench_project::Env::in_dir(&root, &glass, None),
                        &Default::default(),
                    )
                    .map_err(lensbench_core::Error::from)
                })
                .map(|x| x.system)
                .unwrap();
            t.solves.iter().map(|q| q.surf).collect::<Vec<_>>()
        };
        assert_eq!(solves(&c), [7]);
        // 面 7 は要素の面 6
        surface_ops::drop_solve(c.elem_mut(0).ops_mut().unwrap(), 6, SolveWhat::T);
        assert_eq!(solves(&c), Vec::<usize>::new());
        let back = combo::Combo::from_project(&c.project(), &root).unwrap();
        assert_eq!(back.elems()[0].ops(), c.elems()[0].ops());
        // 元のソルブが出ている面に置き直して外すと、1 回で外れる（外す操作は残る）
        let add = || SolveOp {
            surface: BlockRef::Sys(Ref::Index(6)),
            other: None,
            kind: Some("marginal_height".into()),
            value: None,
            param: None,
            macro_ref: None,
        };
        let mut d = combo::Combo::from_project(&p, &root).unwrap();
        surface_ops::put_solve(d.elem_mut(0).ops_mut().unwrap(), add(), true);
        assert_eq!(d.elems()[0].ops().len(), 2);
        assert_eq!(solves(&d), [7]);
        surface_ops::drop_solve(d.elem_mut(0).ops_mut().unwrap(), 6, SolveWhat::T);
        assert_eq!(solves(&d), Vec::<usize>::new());
        // 外したあとに置いて外しても同じ
        surface_ops::put_solve(c.elem_mut(0).ops_mut().unwrap(), add(), false);
        assert_eq!(solves(&c), [7]);
        surface_ops::drop_solve(c.elem_mut(0).ops_mut().unwrap(), 6, SolveWhat::T);
        assert_eq!(solves(&c), Vec::<usize>::new());
        assert_eq!(c.elems()[0].ops().len(), 1);
        // 外したあとにピックアップも外す操作を置ける（同じ面・量の操作は 1 つ）
        surface_ops::drop_pickup(c.elem_mut(0).ops_mut().unwrap(), 6, "t".into());
        surface_ops::drop_pickup(c.elem_mut(0).ops_mut().unwrap(), 6, "t".into());
        assert_eq!(c.elems()[0].ops().len(), 2);
    }
}
