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
        // 前の絞り（系の面 1）が出入りすると、それより後ろの要素の外の面（像面など）の番号がずれるので、選んだ面も
        // 合わせる。物体（面 0）はずれない、消えた絞りの行は外す（要素の中の面は要素の中の何枚目かで持つのでずれない）
        let lead1 = self.d.doc.view().lead_stop;
        if lead0 != lead1 {
            use lensbench_docedit::selection::Face;
            if let Some(Face { elem: None, k }) = self.d.p.sel.face().cloned() {
                let f = match (lead1, k) {
                    (_, 0) => Some(0),
                    (true, k) => Some(k + 1),
                    (false, 1) => None,
                    (false, k) => Some(k - 1),
                };
                self.d.p.sel.set_face(f.map(|k| Face { elem: None, k }));
            }
        }
        r
    }

    /// 機構部品の並びを ms にする（文書の正との差の操作で）
    pub(super) fn set_mechanics(
        &mut self,
        ms: Vec<crate::combo::MechPlacement>,
    ) -> Result<(), String> {
        let t = self.d.doc.truth();
        let mut d = t.clone();
        d.mechanics = ms;
        self.apply_doc_ops(&lensbench_project::doc_ops::diff(&t, &d)?)
    }

    /// 機構部品 name の名前を n にする。選択・ほかの部品の「後ろ」は名前で指すので、空・ほかの部品と重なる名前は断る
    pub(super) fn rename_mech(&mut self, name: &str, n: String) {
        if n.is_empty() {
            return self.fail(tr("Give the mechanical part a name"));
        }
        if self.d.doc.truth_ref().mechanics.iter().any(|m| m.name == n) {
            return self.fail(trf("Another mechanical part is named {}", &[&n]));
        }
        self.edit_mech(name, |m| {
            m.name = n;
            true
        });
    }

    /// 打ちかけの名前の部品から選択が替わっていれば、その名前を当てる（木・図は右の設定より先に描くので、欄は
    /// フォーカスが外れたのを受け取らないまま消える）
    pub(super) fn settle_mech_name(&mut self) {
        let p = &mut self.d.p;
        let sel = &p.sel;
        let left = p
            .mech_name
            .take_if(|d| sel.shown_mech() != Some(d.0.as_str()));
        if let Some((name, n)) = left.filter(|(name, n)| n.trim() != name) {
            self.rename_mech(&name, n.trim().to_string());
        }
    }

    /// 機構部品 name を f で変える（f が false なら外す）。当てられなければ誤りを出す
    pub(super) fn edit_mech(
        &mut self,
        name: &str,
        f: impl FnOnce(&mut crate::combo::MechPlacement) -> bool,
    ) {
        let mut ms = self.d.doc.truth_ref().mechanics.clone();
        let Some(k) = ms.iter().position(|m| m.name == name) else {
            return;
        };
        if !f(&mut ms[k]) {
            ms.remove(k);
        }
        if let Err(e) = self.set_mechanics(ms) {
            self.fail(e);
        }
    }

    /// 系の絞りを経路の要素 k の面 i にする（None なら面の絞りをやめる）文書の操作（[`lensbench_docedit::doc_edit::stop_ops`]。
    /// 前の絞りの出入りも）
    fn stop_to(&mut self, at: Option<(usize, usize)>, ids: &[String]) -> Result<(), String> {
        let outside = || tr("Surface outside the elements").to_string();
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
        let t = self.d.doc.truth();
        let ops =
            lensbench_docedit::doc_edit::stop_ops(&t, at.as_ref().map(|(id, i)| (id.as_str(), *i)))
                .ok_or_else(outside)?;
        self.apply_doc_ops(&ops)
    }

    fn combo_ops_inner(
        &mut self,
        spans: &[Option<[usize; 2]>],
        ids: &[String],
        ops: &[Value],
    ) -> Result<bool, String> {
        let outside = || tr("Surface outside the elements").to_string();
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
            // 面の写し（GUI だけの操作）
            if op["op"] == "duplicate_surface" {
                let j = op["surface"].as_u64().ok_or_else(outside)? as usize;
                self.copy_face(spans, ids, j)?;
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
                    let lead = !has_stop(&self.d.doc.truth_ref().blocks);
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
                _ => {
                    return Err(trf(
                        "{} is not available in a system built from elements",
                        &[&name],
                    ))
                }
            }
        }
        if remote.is_empty() {
            return Ok(false);
        }
        self.ask_write_back(remote)?;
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
        use lensbench_docedit::doc_edit as de;
        let outside = || tr("Surface outside the elements").to_string();
        let only = || {
            tr("Surfaces can be added or removed only in a custom lens or a surface list")
                .to_string()
        };
        let t = self.d.doc.truth();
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
                    None => de::plane_end_ops(&self.d.doc.gui_view().on_path(&t)),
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

    /// 面の表の面 j の写しをすぐ後ろに足す（自作のレンズ・面の並びの中だけ）
    fn copy_face(
        &mut self,
        spans: &[Option<[usize; 2]>],
        ids: &[String],
        j: usize,
    ) -> Result<(), String> {
        let outside = || tr("Surface outside the elements").to_string();
        let (k, i) = self.combo_face(spans, j).ok_or_else(outside)?;
        let id = ids.get(k).filter(|id| !id.is_empty()).ok_or_else(outside)?;
        if self.d.doc.gui_view().is_locked(id) {
            return Err(tr("A locked element cannot be changed").into());
        }
        let ops = lensbench_docedit::doc_edit::face_copy_ops(&self.d.doc.truth(), id, i)?;
        self.apply_doc_ops(&ops)
    }

    /// serve の write_back の返事: 面の操作が変わったブロックを、同じ id の要素の edits・ops にする。固定した要素は
    /// 変えない
    pub(super) fn take_write_back(&mut self, v: &Value) -> Result<bool, String> {
        let t = self.d.doc.truth();
        // 返事は面の上書き・操作の全部なので、頼んだ後に変えた文書に当てると、その変更を消す
        if (self.d.sys.asked_back.take()).is_some_and(|r| r != self.d.doc.rev) {
            return Err(tr("The system changed before the edit was finished, so the edit was not applied. Try again").into());
        }
        let (ops, locked) = lensbench_docedit::doc_edit::write_back_ops(&t, v)?;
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
    use lensbench_docedit::elem::prelude::*;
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
        // 要素は文書の .zmx の取り込みのブロック（開いた文書のまま）
        let z0 = lensbench_docedit::doc_from::block_of(&p["blocks"][0]).unwrap();
        assert_eq!(z0.kind(), combo::ElemKind::ZmxRange);
        let solves = |z: &combo::Block| {
            let mut q = p.clone();
            q["blocks"][0] = z.block("zmx");
            let t = lensbench_project::Project::from_json(&q.to_string())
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
        let mut c = z0.clone();
        assert_eq!(solves(&c), [7]);
        // 面 7 は要素の面 6
        surface_ops::drop_solve(c.ops_mut().unwrap(), 6, SolveWhat::T);
        assert_eq!(solves(&c), Vec::<usize>::new());
        let back = lensbench_docedit::doc_from::block_of(&c.block("zmx")).unwrap();
        assert_eq!(back.ops(), c.ops());
        // 元のソルブが出ている面に置き直して外すと、1 回で外れる（外す操作は残る）
        let add = || SolveOp {
            surface: BlockRef::Sys(Ref::Index(6)),
            other: None,
            kind: Some("marginal_height".into()),
            value: None,
            param: None,
            macro_ref: None,
        };
        let mut d = z0.clone();
        surface_ops::put_solve(d.ops_mut().unwrap(), add(), true);
        assert_eq!(d.ops().len(), 2);
        assert_eq!(solves(&d), [7]);
        surface_ops::drop_solve(d.ops_mut().unwrap(), 6, SolveWhat::T);
        assert_eq!(solves(&d), Vec::<usize>::new());
        // 外したあとに置いて外しても同じ
        surface_ops::put_solve(c.ops_mut().unwrap(), add(), false);
        assert_eq!(solves(&c), [7]);
        surface_ops::drop_solve(c.ops_mut().unwrap(), 6, SolveWhat::T);
        assert_eq!(solves(&c), Vec::<usize>::new());
        assert_eq!(c.ops().len(), 1);
        // 外したあとにピックアップも外す操作を置ける（同じ面・量の操作は 1 つ）
        surface_ops::drop_pickup(c.ops_mut().unwrap(), 6, "t".into());
        surface_ops::drop_pickup(c.ops_mut().unwrap(), 6, "t".into());
        assert_eq!(c.ops().len(), 2);
    }
}
