//! 同じプロセスの serve の外から変わった場の文書を追う（app.rs から分けた）

use super::*;

impl Core {
    /// 文書が変わったら（id の変更・面の足し引き・要素を消した・元に戻した）、実行の設定の名前を同じ物に付いて行かせる
    /// （[`lensbench_gui_model::run_set::follow`]）。指していた物が無くなった名前は、残したまま知らせる
    pub(super) fn follow_names(&mut self) {
        self.sync_names();
        let ops = std::mem::take(&mut self.d.doc.renames);
        let dropped = std::mem::take(&mut self.d.doc.dropped);
        let motions = std::mem::take(&mut self.d.doc.dropped_motions);
        let gone = std::mem::take(&mut self.d.doc.lost);
        let groups = std::mem::take(&mut self.d.doc.lost_groups);
        // Web 版の別の窓のパネルは元のタブの写し（元のタブが付け替えて送る）
        if self.d.popup_doc.copies.follower {
            return;
        }
        let rev = self.d.doc.rev;
        if self.d.name_rev.replace(rev) == Some(rev) {
            return;
        }
        let truth = self.d.doc.mark_ref().project;
        let undone = std::mem::take(&mut self.d.name_undone);
        // 書き換えは利用者の変更でないので、その前までの変更を先に積む
        self.commit_sets();
        let got = (self.d.set_hist).follow(&ops, undone, &truth, self.d.p.sets_mut());
        let mut lost = self.follow_card_names(&ops, undone, &truth).lost;
        lost.extend(got.lost);
        lost.sort();
        lost.dedup();
        let mut notes: Vec<String> = Vec::new();
        if !gone.is_empty() {
            notes.push(lensbench_gui_model::run_set::sets::lost_elems(&gone));
        }
        if !dropped.is_empty() {
            notes.push(lensbench_gui_model::run_set::sets::dropped_mechs(&dropped));
        }
        notes.extend(lensbench_gui_model::run_set::sets::dropped_motions(
            &motions,
        ));
        if !groups.is_empty() {
            notes.push(lensbench_gui_model::run_set::sets::lost_groups(&groups));
        }
        if !lost.is_empty() {
            notes.push(self.lost_note(&lost));
        }
        if !notes.is_empty() {
            let note = notes.join(" · ");
            self.d.load_note = Some(note.clone());
            self.info(note);
        }
    }

    /// 名前 lost を持つ種類・カードの知らせ
    fn lost_note(&mut self, lost: &[String]) -> String {
        use lensbench_gui_model::run_set::sets::{gone_in, KINDS};
        let sys = self.param_sys();
        let mut sets = self.d.p.sets().to_sets();
        let hit = |k: &RunKind| {
            (sets.muts().lost(*k, &sys))
                .iter()
                .any(|x| lost.contains(x))
        };
        let kinds = KINDS.into_iter().filter(hit);
        let mut of: Vec<String> = kinds.map(|k| tr(k.label()).to_string()).collect();
        of.extend(self.cards_with(lost));
        gone_in(&of.iter().map(String::as_str).collect::<Vec<_>>(), lost)
    }

    /// serve の場の版が、この GUI の知らない変更で進んだら場の文書を頼む（同じプロセスの serve の外からの
    /// set・edit・doc_edit。返事は [`Core::followed`]）。組合せを組んでいるときだけ
    pub(super) fn follow_serve(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let r = self.d.worker.engine().rev();
            if r == self.d.follow_rev
                || self.d.following
                || self.busy_core()
                || self.d.loc.combo_path.is_none()
            {
                return;
            }
            self.d.follow_rev = r;
            self.d.following = true;
            self.d.follow_from = self.d.loc.built_key.clone();
            self.call(Tag::Follow, Call::json("doc_get", json!({})));
        }
    }

    /// 今の場の版を見たことにする（GUI 自身の要求の返事を受けたとき）
    pub(super) fn absorb_rev(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.d.follow_rev = self.d.worker.engine().rev();
        }
    }

    /// 場の文書（`doc_get` の返事 v）が、GUI が最後に組んだ文書と違えば（serve の外で変えた）、それを今の組合せにして
    /// 組み直す（組合せの段にも積む）。GUI が組んでいる途中・組んだ後に変えて組み直す前・頼んだ後に別の文書を組んだ
    /// （読み込みはこの返事を待っている）なら、GUI の方を残す
    pub(super) fn followed(&mut self, v: &Value) {
        self.d.following = false;
        let from = self.d.follow_from.take();
        if let Some(r) = v["rev"].as_u64() {
            self.d.follow_rev = r;
        }
        if self.busy_core()
            || !self.d.loc.built_combo.same(&self.d.doc)
            || from != self.d.loc.built_key
        {
            return;
        }
        // 組合せに書き戻せない変更（ブロックに当たらない面の値など）は追わない（窓は組合せのまま、図・表は場の系）
        if v["notes"].as_array().is_some_and(|n| !n.is_empty()) {
            self.info(tr(
                "Changed through serve in a way the elements can't hold; the window keeps the system built from elements",
            ));
            return;
        }
        let Some(m) = self.doc_mark(&v["project"], true) else {
            return;
        };
        self.d.combo_hist.commit(&mut self.d.doc);
        self.d.combo_hist.kind = Some(tr("From serve"));
        self.adopt_mark(m);
        // 場はもうこの組合せ（GUI の段には「serve から」で積み、serve の段には積まない）
        self.d.combo_hist.from_serve = true;
        self.d.combo_hist.commit(&mut self.d.doc);
        self.d.combo_hist.from_serve = false;
        self.d.combo_hist.serve_step = None;
        self.info(tr("The system was changed through serve"));
    }

    /// 文書の操作を正に当てる（見え方は今の見え方を操作に合わせる）
    pub(super) fn apply_doc_ops(
        &mut self,
        ops: &[lensbench_project::doc_ops::DocOp],
    ) -> Result<(), String> {
        // Web 版の別の窓は文書を自分では変えず、操作を元のタブへ送る（当てた結果が写しで戻る）
        if self.d.popup_doc.copies.follower {
            self.msgs.push(Msg::DocOps(ops.to_vec()));
            return Ok(());
        }
        self.d.doc.apply_ops(ops, None)
    }

    /// serve の場の文書 m を今の文書にする: 正との差を操作にして当てる（見え方は今のまま）。操作にできなければ、
    /// m をそのまま置く
    pub(super) fn adopt_mark(&mut self, m: lensbench_docedit::doc::Doc) {
        let ops = lensbench_project::doc_ops::diff(self.d.doc.truth_ref(), &m.project).ok();
        // 差の操作は行の動きを書かないので、前後の値から
        let rows = lensbench_project::row_refs::moves_between(self.d.doc.truth_ref(), &m.project);
        let done = match ops {
            Some(ops) if ops.is_empty() => true,
            Some(ops) => self.d.doc.apply_ops(&ops, None).is_ok(),
            None => false,
        };
        if done {
            self.d.doc.set_trail(m.trail);
        } else {
            if let Err(e) = self.d.doc.put_mark(m) {
                self.fail(e);
                return;
            }
        }
        (self.d.doc.renames).extend(lensbench_docedit::doc::moved_rows(rows));
    }

    /// 場の文書 p（プロジェクトの JSON）の写し（見え方は前にその文書を組んだときのもの、無ければ今のもの）。
    /// 文書が無い・組合せで書けない・changed で GUI の最後に組んだ文書と同じなら None
    pub(super) fn doc_mark(&self, p: &Value, changed: bool) -> Option<lensbench_docedit::doc::Doc> {
        if p.is_null() {
            return None;
        }
        let k = norm(p);
        if changed && k.as_ref() == self.d.loc.built_key.as_ref() && self.d.loc.built.is_some() {
            return None;
        }
        // 前に組んだ文書なら、そのときの見え方
        let made = self.d.loc.made.iter().find(|(x, _)| Some(x) == k.as_ref());
        let now = || (self.d.doc.gui_view().clone(), self.d.doc.trail().clone());
        let (view, trail) = made.map_or_else(now, |(_, v)| v.clone());
        // 開くのと同じく、id を付けた文書にする
        let truth = lensbench_docedit::doc_open::open(p, &self.d.work).ok()?;
        Some(lensbench_docedit::doc::Doc {
            trail,
            ..lensbench_docedit::doc::Doc::of(truth.into(), view)
        })
    }

    /// 組合せの文書からプロジェクトを組む（正規化済みの鍵を `Project::from_json` なしで作り直す）
    pub(super) fn build_doc(&mut self) {
        let p = self.d.doc.project();
        let k = norm_serialized(&p);
        self.build_combo_with(p, Some(k));
    }
}

/// 文書を比べる鍵: 型で読み直した JSON（書き方の違い（既定の値の有無・数の書き方・鍵の順）を比べない）を書き出した
/// 文字列とその hash。組むたびに [`super::doc_loc::DocLoc::made`] の履歴（[`super::doc_loc::MADE_MAX`] 個まで）と
/// 比べるので、JSON の木どうしではなく hash から比べる（面の多い系では、木の比べが値を変えた直後のフレームの大半を
/// 占めていた）
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DocKey {
    hash: u64,
    text: String,
}

impl DocKey {
    pub(super) fn text(&self) -> &str {
        &self.text
    }
}

/// 型で書き出した直後のプロジェクト JSON（すでに既定値が省かれた正規の形）から比べの鍵を作る
pub(super) fn norm_serialized(v: &Value) -> DocKey {
    use std::hash::{Hash as _, Hasher as _};
    let mut v = v.clone();
    // 型の中の自由な表（Map）は読んだ順のまま。木の比べ（順によらない）と同じになるように並べる
    v.sort_all_objects();
    let text = v.to_string();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    DocKey {
        hash: h.finish(),
        text,
    }
}

/// 文書 v（プロジェクトの JSON）の比べの鍵。プロジェクトとして読めなければ None
pub(super) fn norm(v: &Value) -> Option<DocKey> {
    // doc_mark 比較用の正規化鍵であり、未知の鍵などがあっても同じ構造なら同じ鍵を返す意図で型を通す
    let p: lensbench_project::Project = serde_json::from_value(v.clone()).ok()?;
    let v = serde_json::to_value(p).ok()?;
    Some(norm_serialized(&v))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 比べの鍵は自由な表（状態の系の値）の鍵の順によらず、値が違えば違う（木どうしの比べと同じ）
    #[test]
    fn doc_key_ignores_key_order() {
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/projects/P17_zoom_three_groups.json");
        let p: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
        let with = |sys: Value| {
            let mut q = p.clone();
            q["states"][0]["system"] = sys;
            norm(&q).unwrap()
        };
        let ab = with(json!({ "object_distance": 100.0, "wavelengths": [{ "um": 0.55 }] }));
        let ba = with(json!({ "wavelengths": [{ "um": 0.55 }], "object_distance": 100.0 }));
        let other = with(json!({ "wavelengths": [{ "um": 0.55 }], "object_distance": 100.5 }));
        assert_eq!(ab, ba);
        assert_ne!(ab, other);
        assert_eq!(norm(&p), norm(&p.clone()));
    }

    #[test]
    fn norm_serialized_matches_norm() {
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/projects/P17_zoom_three_groups.json");
        let p =
            lensbench_project::Project::from_json(&std::fs::read_to_string(f).unwrap()).unwrap();
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(Some(norm_serialized(&v)), norm(&v));
    }

    /// 群・BS・検出器・surface_edits を含む構成でも、norm_serialized(&doc.project()) と norm が一致する
    #[test]
    fn norm_serialized_matches_norm_with_complex_blocks() {
        let raw = json!({
            "wavelengths": [{ "um": 0.5875618 }],
            "aperture": { "type": "epd", "value": 4.0 },
            "blocks": [
                { "type": "stop", "semi": 2.0 },
                { "type": "air", "t": 5.0 },
                {
                    "type": "group",
                    "id": "G1",
                    "blocks": [
                        {
                            "type": "lens",
                            "id": "L1",
                            "source": {
                                "surfaces": [
                                    { "radius": 40.0, "t": 4.0, "medium": "N-BK7", "semi": 8.0 },
                                    { "radius": -60.0, "semi": 8.0 }
                                ]
                            },
                            "surface_edits": [
                                { "surface": 0, "set": { "radius": 42.0 } }
                            ]
                        },
                        { "type": "air", "id": "A1", "t": 3.0 }
                    ]
                },
                {
                    "type": "splitter",
                    "id": "BS1",
                    "form": "cube",
                    "size": 20.0,
                    "glass": "N-BK7",
                    "angle": [45.0, 0.0],
                    "arm": "r",
                    "ports": {
                        "b": [
                            { "type": "air", "t": 15.0 },
                            {
                                "type": "camera",
                                "id": "DET_B",
                                "sensor": { "pixel_um": 5.0, "pixels": [16, 16], "qe": 0.6 }
                            }
                        ],
                        "c": [
                            { "type": "air", "t": 25.0 },
                            {
                                "type": "camera",
                                "id": "DET_MAIN",
                                "sensor": { "pixel_um": 5.0, "pixels": [32, 32], "qe": 0.6 }
                            }
                        ]
                    }
                }
            ]
        });
        let mut doc = crate::combo_doc::ComboDoc::of_json(&raw, std::path::Path::new("."));
        let proj_val = doc.project();
        assert_eq!(Some(norm_serialized(&proj_val)), norm(&proj_val));
        let mut with_extra = proj_val.clone();
        with_extra["blocks"][2]["blocks"][0]["unknown_extra"] = json!(123);
        assert_eq!(norm(&proj_val), norm(&with_extra));
    }
}
