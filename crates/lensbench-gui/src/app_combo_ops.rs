//! 組合せの系の絞り・ソルブ・ピックアップ・面の挿入削除: 面の表の操作を組合せの要素の surface_ops・中身の面にする
//! （app.rs から分けた）

use super::*;
use lensbench_project::doc_ops::{measured, needs_measure, DocOp};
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
        // 前の絞りが出入りすると、要素の外の面の番号がずれるので、選んだ面も合わせる（要素の中の面は要素の中の何枚目かで
        // 持つのでずれない）
        let lead1 = self.d.doc.view().lead_stop;
        if lead0 != lead1 {
            use lensbench_docedit::selection::Face;
            if let Some(Face { elem: None, k }) = self.d.p.sel.face().cloned() {
                let f = lens_data::outside_face_after((lead0, lead1), k);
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

    /// 機構部品 name の名前を n にする（名前で指す所も付け替える）。空・ほかの部品と重なる名前は断る
    pub(super) fn rename_mech(&mut self, name: &str, n: String) {
        let t = self.d.doc.truth();
        let Some(i) = t.mechanics.iter().position(|m| m.name == name) else {
            return;
        };
        let mut d = t.clone();
        let done = lensbench_gui_model::mech::place::rename(&mut d, i, &n)
            .and_then(|()| lensbench_project::doc_ops::diff(&t, &d))
            .and_then(|ops| self.apply_doc_ops(&ops));
        if let Err(e) = done {
            self.fail(e);
        }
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

    /// 面の表の操作を今の文書の操作にして（f）当てる。足した面が別の行に入れば、今のセルの行き先を直す
    fn sys_ops(
        &mut self,
        spans: &[Option<[usize; 2]>],
        ids: &[String],
        f: impl FnOnce(&lens_data::SysOps) -> Result<(Vec<DocOp>, Option<usize>), String>,
    ) -> Result<(), String> {
        self.d.doc.sync();
        let doc = &self.d.doc;
        let (ops, row) = f(&lens_data::SysOps {
            doc: doc.truth_ref(),
            gui: doc.gui_view(),
            view: &doc.view(),
            rows: &self.d.sys.ld_rows,
            spans,
            ids,
        })?;
        if let Some(row) = row {
            self.d.p.ld.insert_lands_at(row);
        }
        // ファイルの面の番号が要る操作（取り込みの分割）
        let ops = match ops.iter().any(needs_measure) {
            true => self.with_env(|p, env| {
                let fill = |o| measured(p, env, o).map_err(|e| e.to_string());
                ops.into_iter().map(fill).collect::<Result<Vec<_>, _>>()
            })?,
            false => ops,
        };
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
                self.sys_ops(spans, ids, |s| Ok((s.unset_stop()?, None)))?;
                continue;
            }
            // 面の挿入・削除: 自作の玉・面の並びの中身の面を足し引きする。"after" は面 at−1 の後に足す
            // （GUI だけの欄。要素の境目でどちらの要素に足すかを決める）
            if op["op"] == "insert_surface" {
                let j = op["at"].as_u64().ok_or_else(outside)? as usize;
                let after = op["after"] == json!(true);
                self.sys_ops(spans, ids, |s| s.insert(j, after))?;
                continue;
            }
            // 選んだ面を消す（要素の面の全部なら要素ごと。GUI だけの操作）
            if op["op"] == "delete_surfaces" {
                let js = Vec::<usize>::deserialize(&op["surfaces"]).map_err(|_| outside())?;
                self.sys_ops(spans, ids, |s| Ok((s.delete(&js)?, None)))?;
                continue;
            }
            // 面の並び・取り込みを面の後で分ける（GUI だけの操作）
            if op["op"] == "split_after" {
                let j = op["surface"].as_u64().ok_or_else(outside)? as usize;
                self.sys_ops(spans, ids, |s| Ok((s.split(j)?, None)))?;
                continue;
            }
            // 面の写し（GUI だけの操作）
            if op["op"] == "duplicate_surface" {
                let j = op["surface"].as_u64().ok_or_else(outside)? as usize;
                self.sys_ops(spans, ids, |s| Ok((s.duplicate(j)?, None)))?;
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
                    self.sys_ops(spans, ids, |s| Ok((s.set_stop(j)?, None)))?;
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

    /// serve の write_back の返事: 面の操作が変わったブロックを、同じ id の要素の edits・ops にする。固定した要素が
    /// 1 つでも変わるなら、何も当てずに断る
    pub(super) fn take_write_back(&mut self, v: &Value) -> Result<bool, String> {
        let t = self.d.doc.truth();
        self.d.take_asked_back()?;
        let ops = lensbench_docedit::doc_edit::write_back_ops(&t, self.d.doc.gui_view(), v)?;
        if !ops.is_empty() {
            self.apply_doc_ops(&ops)?;
        }
        Ok(!ops.is_empty())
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
