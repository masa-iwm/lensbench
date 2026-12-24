//! 同じプロセスの serve の外から変わった場の文書を追う（app.rs から分けた）

use super::*;

/// 名前を付け替える長い計算のパネル
const TOOL_KINDS: [RunKind; RunKind::ALL.len()] = RunKind::ALL;
/// 覚えておく名前の段の数
const NAME_STEPS: usize = 50;

/// パネルの設定（[`TOOL_KINDS`] の順）
type NamePanels = [Option<Value>; RunKind::ALL.len()];

/// パネルの変数の名前を付け替えた 1 段: 前と後の文書の正とパネルの設定
pub(super) struct NameStep {
    before: NameSide,
    after: NameSide,
    /// 要素の id の変更（前, 後）
    renames: Vec<(String, String)>,
}

/// 段の片側: 文書の正とパネルの設定
type NameSide = (lensbench_project::Project, NamePanels);

/// i 番目の種類の設定 now から段 (今の側, 移る側) をたどって、文書が truth の側に着いたときの設定
fn name_side<'a>(
    i: usize,
    now: &Option<Value>,
    truth: &lensbench_project::Project,
    steps: impl Iterator<Item = (&'a NameSide, &'a NameSide)>,
) -> Option<Value> {
    let mut p = now;
    for (from, to) in steps {
        if *p == from.1[i] {
            p = &to.1[i];
            if *truth == to.0 {
                return p.clone();
            }
        }
    }
    None
}

/// 要素 id から id の変更 renames (今の id, 変えた id) をたどって、初めて ids にある id
fn present<'a>(
    id: &'a str,
    renames: impl Iterator<Item = (&'a String, &'a String)>,
    ids: &std::collections::BTreeSet<String>,
) -> Option<&'a str> {
    let mut at = id;
    for (from, to) in renames {
        if at == from {
            at = to;
            if ids.contains(at) {
                return Some(at);
            }
        }
    }
    None
}

impl Core {
    /// 長い計算のパネル（最適化・公差・差し替え探索・ズーム）の設定。足す前の名前を書く欄は比べないので空に
    fn name_panels(&self) -> NamePanels {
        TOOL_KINDS.map(|k| {
            let mut v = self.d.p.tool_set(k)?;
            let at = match k {
                RunKind::Tolerance => "/opt",
                _ => "",
            };
            if let Some(Value::Object(m)) = v.pointer_mut(at) {
                for draft in ["new_var", "new_term", "new_state_var"] {
                    m.remove(draft);
                }
            }
            Some(v)
        })
    }

    /// f で設定を書き換えても、足す前の名前を書く欄は残す
    fn keeping_drafts<T>(&mut self, f: impl FnOnce(&mut Core) -> T) -> T {
        let p = &self.d.p;
        let (opt, swap, tol) = (p.opt.clone(), p.swap.clone(), p.tol.opt.clone());
        let r = f(self);
        let p = &mut self.d.p;
        p.opt.keep_drafts(&opt);
        p.swap.keep_drafts(&swap);
        p.tol.opt.keep_drafts(&tol);
        r
    }

    fn put_name_panels(&mut self, v: &NamePanels) {
        for (k, x) in TOOL_KINDS.iter().zip(v) {
            if let Some(x) = x {
                self.d.p.set_tool_set(*k, x);
            }
        }
    }

    /// 文書で当てた id の変更・面の番号の付け替え（[`crate::combo_doc::ComboDoc::renames`]）を、長い計算のパネルの
    /// 設定の変数の名前と id に当てる。無くなった面の変数は外して知らせる。付け替えた前後の文書とパネルを段
    /// （[`NameStep`]）に覚え、元に戻す・やり直す（文書の写し・差の操作で戻るので付け替えの操作が来ない）で文書が
    /// 段の前・後になったらパネルもその側に戻す
    pub(super) fn follow_names(&mut self) {
        use lensbench_project::doc_ops::{surface_map, DocOp};
        use lensbench_project::var_refs::{map_names, rename_name, renumber_name};
        let ops = std::mem::take(&mut self.d.doc.renames);
        let from = self.d.doc.renames_from.take();
        // Web 版の別の窓のパネルは元のタブの写し（元のタブが付け替えて送る）
        if self.d.popup_doc.copies.follower {
            return;
        }
        let rev = self.d.doc.rev;
        if self.d.name_rev != Some(rev) && !self.d.name_steps.is_empty() {
            self.d.name_rev = Some(rev);
            // 付け替えの操作があれば手で変えた: 全部の種類が段の側に合わなければ、下で操作を当てる
            let side = self.name_step_side();
            if let Some((v, _)) = side.filter(|(_, all)| ops.is_empty() || *all) {
                self.quiet_sets(|c| c.keeping_drafts(|c| c.put_name_panels(&v)));
                self.fix_stray_names();
                return;
            }
            if ops.is_empty() {
                self.fix_stray_names();
            }
        }
        let Some(from) = from.filter(|_| !ops.is_empty()) else {
            return;
        };
        self.commit_sets();
        let before = self.name_panels();
        let mut gone = Vec::new();
        for (kind, x) in TOOL_KINDS.iter().zip(&before) {
            let Some(mut v) = x.clone() else {
                continue;
            };
            for op in &ops {
                match op {
                    DocOp::RenameBlock { block, to } => {
                        map_names(&mut v, &|s| rename_name(s, block, to).map(Some));
                    }
                    DocOp::RenumberSurfaces {
                        block, at, remove, ..
                    } => {
                        let map = surface_map(*at, *remove);
                        gone.extend(map_names(&mut v, &|s| renumber_name(s, block, &map)));
                    }
                    _ => {}
                }
            }
            if Some(&v) != x.as_ref() {
                self.keeping_drafts(|c| c.d.p.set_tool_set(*kind, &v));
            }
        }
        self.d.set_hist.settle(self.d.p.sets());
        let after = self.name_panels();
        self.d.name_rev = Some(self.d.doc.rev);
        if after != before {
            let steps = &mut self.d.name_steps;
            steps.push(NameStep {
                before: (from, before),
                after: (self.d.doc.truth_ref().clone(), after),
                renames: (ops.iter())
                    .filter_map(|op| match op {
                        DocOp::RenameBlock { block, to } => Some((block.clone(), to.clone())),
                        _ => None,
                    })
                    .collect(),
            });
            let over = steps.len().saturating_sub(NAME_STEPS);
            steps.drain(..over);
        }
        if !gone.is_empty() {
            let mut seen = std::collections::BTreeSet::new();
            gone.retain(|g| seen.insert(g.clone()));
            self.info(trf(
                "Removed the variables of the removed surface: {}",
                &[&gone.join(", ")],
            ));
        }
    }

    /// 設定の変数の名前が今の文書に無い要素を指し、その要素の id を変えた段をたどると今ある要素に当たるなら、その名前に
    /// 直す。返事を待つ間に変えた設定・文書は段のどちらの側とも一致しないので、[`Self::name_step_side`] では直らない
    pub(super) fn fix_stray_names(&mut self) {
        use lensbench_project::var_refs::{map_names, rename_name};
        let renames = || self.d.name_steps.iter().flat_map(|s| &s.renames);
        if self.d.popup_doc.copies.follower || renames().next().is_none() {
            return;
        }
        let ids = lensbench_project::refs::ids(&json!({ "blocks": self.d.doc.truth_ref().blocks }));
        let mut fix: std::collections::BTreeMap<&str, &str> = Default::default();
        for id in renames().flat_map(|(a, b)| [a, b]) {
            if ids.contains(id) {
                continue;
            }
            let back = renames().map(|(a, b)| (b, a)).collect::<Vec<_>>();
            let back = present(id, back.into_iter().rev(), &ids);
            if let Some(to) = back.or_else(|| present(id, renames().map(|(a, b)| (a, b)), &ids)) {
                fix.insert(id, to);
            }
        }
        if fix.is_empty() {
            return;
        }
        let find = |s: &str| fix.iter().find_map(|(a, b)| rename_name(s, a, b).map(Some));
        let before = self.name_panels();
        let after = before.clone().map(|x| {
            x.map(|mut v| {
                map_names(&mut v, &find);
                v
            })
        });
        if after != before {
            self.quiet_sets(|c| c.keeping_drafts(|c| c.put_name_panels(&after)));
        }
    }

    /// 元に戻す・やり直すで文書が名前の段の前・後の側になったときの、パネルの設定（段を続けて戻す・進めるのもたどる）。
    /// 種類ごとに見て、段の反対側のままでない種類（設定の段が先に戻った・書き換えた）は None（今のまま）。
    /// (設定, 全部の種類が合ったか)。合う種類が無ければ None
    fn name_step_side(&self) -> Option<(NamePanels, bool)> {
        let truth = self.d.doc.truth_ref();
        let steps = &self.d.name_steps;
        let now = self.name_panels();
        let mut out = now.clone();
        for (i, x) in out.iter_mut().enumerate() {
            // 戻す向き（新しい段から）・進める向き（古い段から）
            let back = steps.iter().rev().map(|s| (&s.after, &s.before));
            let forth = steps.iter().map(|s| (&s.before, &s.after));
            *x = name_side(i, x, truth, back).or_else(|| name_side(i, x, truth, forth));
        }
        let all = now
            .iter()
            .zip(&out)
            .all(|(n, o)| n.is_some() == o.is_some());
        out.iter().any(Option::is_some).then_some((out, all))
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
        if !self.s.auto_build {
            self.build_doc();
        }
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
        let done = match ops {
            Some(ops) if ops.is_empty() => true,
            Some(ops) => self.d.doc.apply_ops(&ops, None).is_ok(),
            None => false,
        };
        if !done {
            if let Err(e) = self.d.doc.put_mark(m) {
                self.fail(e);
            }
        }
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
        let view = made.map_or_else(|| self.d.doc.gui_view().clone(), |(_, v)| v.clone());
        // 開くのと同じく、id を付けた文書にする
        let truth = lensbench_docedit::doc_open::open(p, &self.d.work).ok()?;
        Some(lensbench_docedit::doc::Doc {
            project: truth.into(),
            view,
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
