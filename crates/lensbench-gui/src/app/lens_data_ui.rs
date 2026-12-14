//! レンズデータの表・状態の表のパネルと、組合せの系の面の書き換え（app.rs から分けた）

use super::*;
use lensbench_combo::face_edit::{FaceAt, FaceMap};

impl Core {
    /// ガラスの候補を要素の欄（ガラス・媒質の補完）へ渡す。欄が頼んだら、まだ読んでいなければカタログを読む
    pub(super) fn share_glasses(&mut self, ctx: &egui::Context) {
        if crate::widgets::name_edit::take_glass_request(ctx) && !self.browser.loaded {
            self.refresh_catalog();
        }
        crate::widgets::name_edit::set_glasses(ctx, self.ld_glasses.clone());
    }

    /// 面の表: 組合せ（要素の後の空気・面の上書き）を変えて作り直す
    pub(super) fn lens_data_ui(&mut self, ui: &mut Ui) {
        use lens_data::Col;
        if self.d.sys.summary.is_none() || self.d.sys.ld_rows.is_empty() {
            ui.add_space(8.0);
            ui.label(tr(
                "Open a system or build one from the combination to see its surfaces here.",
            ));
            // 空の文書: 平面 1 枚から面を足していける（11/16 masa 決定: 表から自由に面を足す）
            if self.d.doc.view().is_empty() {
                ui.add_space(4.0);
                if ui
                    .button(tr("+ Add a surface"))
                    .on_hover_text(tr(
                        "Starts a surface list with one plane surface. Insert more surfaces from the table, and set a glass after a surface to make a lens",
                    ))
                    .clicked()
                {
                    use lensbench_combo::combo::{ElemKind, Pick};
                    use lensbench_combo::fig_edit::{fig_ops, FigEdit};
                    let e = FigEdit::Insert {
                        at: 0,
                        pick: Box::new(Pick::new(ElemKind::Surfaces)),
                        air: 0.0,
                        split: false,
                    };
                    let r = match self.d.doc.truth_ref() {
                        Some(t) => fig_ops(t, None, &e)
                            .ok_or_else(|| tr("This value cannot be changed here").to_string())
                            .and_then(|ops| ops.and_then(|ops| self.apply_doc_ops(&ops))),
                        None => {
                            Err(tr("The combination can't be written as a project").to_string())
                        }
                    };
                    if let Err(why) = r {
                        self.fail(format!("{}: {why}", tr("The change could not be applied")));
                    }
                }
            }
            return;
        }
        let view = self.d.doc.view();
        let ids = view.ids();
        // 図で選んだ要素を表でも選ぶ（最上位のとき）
        if self.d.p.ld.scope.is_empty() {
            if let Some(k) = self.d.p.combo_view.sel() {
                self.d.p.ld.sel = ids.get(k).cloned();
            }
        }
        // 今の経路に沿った要素（分岐の無い組合せは並びそのもの）
        let locked: BTreeSet<String> = ids
            .iter()
            .enumerate()
            .filter(|&(k, _)| view.locked(k))
            .map(|(_, i)| i.clone())
            .collect();
        let lead = view.lead_stop;
        let live = view.span_ids();
        // 面の上書きの印は要素の基本の上書き（状態の上書きは多重構成の表）
        let base_edits = |k: usize| view.base_edits(k).to_vec();
        let spans =
            lens_data::elem_spans(&live, &self.d.sys.elem_blocks, lead, &self.d.sys.ld_rows);
        // 図で別の要素を選んだら、その要素の外の今の面は外す（図の目立たせと表を合わせる）
        if self.d.p.combo_view.take_moved() {
            if let (Some(k), Some((j, _))) = (self.d.p.combo_view.sel(), self.d.p.ld.cur) {
                let inside = spans
                    .get(k)
                    .copied()
                    .flatten()
                    .is_some_and(|s| s[0] <= j && j <= s[1]);
                if !inside {
                    self.d.p.ld.cur = None;
                }
            }
            // 先頭に自動で置く絞りを選んだ: 絞りの面の行に印（今の面は外す）
            if self.d.p.combo_view.lead() {
                self.d.p.ld.cur = None;
            }
        }
        // 表のブロックで選べない要素（BS の面・先頭に自動で置く絞りの面は表のブロックの名前を持たない）は、
        // 要素の面の行を選んだ印にする。表で範囲の外の行を選んだら外す
        self.d.p.ld.hl = if !self.d.p.ld.scope.is_empty() {
            Vec::new()
        } else if self.d.p.combo_view.lead() && lead {
            self.d
                .sys
                .ld_rows
                .iter()
                .position(|r| r.stop)
                .map(|j| vec![[j, j]])
                .unwrap_or_default()
        } else {
            match self.d.p.combo_view.sel().and_then(|k| ids.get(k)) {
                Some(id) if !self.d.sys.ld_blocks.iter().any(|b| &b.name == id) => self
                    .d
                    .sys
                    .elem_blocks
                    .iter()
                    .find(|(b, _)| b == id)
                    .map(|(_, r)| r.clone())
                    .unwrap_or_default(),
                _ => Vec::new(),
            }
        };
        if let Some((j, _)) = self.d.p.ld.cur {
            if !self.d.p.ld.hl.iter().any(|r| r[0] <= j && j <= r[1]) {
                self.d.p.ld.hl.clear();
            }
        }
        let rows = &self.d.sys.ld_rows;
        // 往路の 2 回目以降・復路の行は、同じ面の往路の行で決める
        let fm = self.face_map(&spans);
        let passes: HashMap<usize, ld_combo::PassRow> = (0..rows.len())
            .filter_map(|j| Some((j, fm.pass_row(j)?)))
            .collect();
        let pass_to = |j: usize, col: Col| -> Result<usize, ()> {
            match passes.get(&j) {
                None => Ok(j),
                Some(p) => p.row_for(ld_combo::override_fields(col)[0]).ok_or(()),
            }
        };
        let read_only = |j: usize, col: Col| -> Option<String> {
            match pass_to(j, col) {
                Ok(r) if col == Col::T
                    && passes.get(&j).is_some_and(|p| !p.back)
                    && spans.iter().flatten().any(|s| s[1] == r) =>
                {
                    Some(tr("Change the spacing after an element on its first pass").into())
                }
                Ok(r) => ld_combo::read_only(rows, &spans, &view, lead, r, col),
                Err(()) => Some(tr("On the return pass, the medium and spacing after the first surface of an element are those in front of it (change them there)").into()),
            }
        };
        let overridden = |j: usize, col: Col| {
            pass_to(j, col).is_ok_and(|r| ld_combo::overridden(rows, &spans, &base_edits, r, col))
        };
        // 群（要素の名前と同じ名前は群にしない）と、解除で消える役割・移動
        let states = self
            .d
            .doc
            .truth_ref()
            .map_or(&[][..], |p| p.states.as_slice());
        let mut groups: Vec<(String, Option<String>)> = Vec::new();
        for g in self.d.doc.view().groups() {
            if ids.contains(&g.id) || groups.iter().any(|(n, _)| *n == g.id) {
                continue;
            }
            let lost = group_settings(g, states);
            groups.push((g.id.clone(), lost));
        }
        let coats = self.d.p.ld.coats.clone();
        let macros: Vec<String> = self
            .d
            .doc
            .truth_ref()
            .map(|p| p.macros.iter().map(|m| m.name.clone()).collect())
            .unwrap_or_default();
        let ctx = lens_data::Ctx {
            macros: &macros,
            groups: &groups,
            glasses: &self.ld_glasses,
            glasses_loaded: self.browser.loaded && !self.browser.glasses_pending,
            coats: &coats,
            rows,
            blocks: &self.d.sys.ld_blocks,
            locked: &locked,
            read_only: &read_only,
            overridden: &overridden,
            note: Some(tr(
                "Combination system: changes go into the combination elements (the trailing air is the element spacing). Catalog lenses and imported elements keep them as surface overrides, marked in the cell (right-click to remove). Set decenter, tilt and BS in the element settings. The object row's thickness is the object distance and its material the object-space medium.",
            )),
        };
        let (acts, mut bottom) = lens_data::ui(ui, &mut self.d.p.ld, &ctx);
        for a in acts {
            self.msgs.push(Msg::LensData(a));
        }
        // ブロックの設定（組合せの要素の設定）
        let view = self.d.p.ld.block_view.clone();
        if view.is_some() {
            egui::ScrollArea::vertical()
                .id_salt("block_edit")
                .auto_shrink([false, false])
                .show(&mut bottom, |ui| {
                    if let Some(name) = &view {
                        match ids.iter().position(|i| i == name) {
                            // 要素の欄は文書の下書きに描き、BS の分岐・群の欄は編集を返す（[`Core::apply_elem`]・[`Core::apply_fig`]）
                            Some(k) => {
                                let rows = self.d.doc.view();
                                let w = self.d.doc.win(&rows);
                                let r = combo::block_settings(ui, w, name, k);
                                match r {
                                    (Some(ch), _) => self.apply_elem(ch),
                                    (None, Some(a)) => self.apply_fig(a),
                                    (None, None) => {}
                                }
                            }
                            None => {
                                ui.weak(trf(
                                    "{} is not a combination element (select the element for its settings)",
                                    &[name],
                                ));
                            }
                        }
                    }
                });
        }
    }

    /// 組合せの次（back なら前）の状態にする（Ctrl+A・Ctrl+Shift+A、最後の次は最初）
    pub(super) fn cycle_config(&mut self, back: bool) {
        let names: Vec<String> = (self.d.doc.truth_ref().into_iter())
            .flat_map(|p| p.states.iter().map(|s| s.name.clone()))
            .collect();
        let n = names.len();
        if n < 2 {
            return;
        }
        let now = (self.d.doc.gui_view().state.as_deref())
            .and_then(|a| names.iter().position(|s| s == a))
            .unwrap_or(0);
        let k = if back {
            (now + n - 1) % n
        } else {
            (now + 1) % n
        };
        let name = names[k].clone();
        let mut v = self.d.doc.gui_view().clone();
        v.state = Some(name.clone());
        if let Err(e) = self.apply_doc_view(&[], v) {
            return self.fail(e);
        }
        self.info(trf("State {} ({} / {})", &[&name, &(k + 1), &n]));
    }

    /// 状態の表（変えた値は組合せの変更として組み直す）
    pub(super) fn config_ui(&mut self, ui: &mut Ui) {
        let (faces, cbs) = (self.face_index(), self.face_index_of(true));
        let rows = &self.d.sys.ld_rows;
        let now =
            |f: &crate::state_table::Face| -> Option<Value> { face_now(rows, &faces, &cbs, f) };
        // 絞りにできる面: 今の系の要素の面（経路の順、面の順）
        let mut stops: Vec<(String, usize)> = faces.keys().cloned().collect();
        stops.sort_by_key(|k| faces[k]);
        // 面の表の行の番号が系の通しの面番号（物体面が 0）
        let surf_no = |id: &str, i: usize, cb: bool| -> Option<usize> {
            let map = if cb { &cbs } else { &faces };
            map.get(&(id.to_string(), i)).copied()
        };
        // 動かす量の範囲（文書の正が持つ。組合せは持たない。数行なので写して表に渡す）
        let ranges = self.d.doc.ranges().to_vec();
        // 表の行と値は文書の正から読む（版が進むまで作り直さない）。正が無ければ理由だけ
        let Some(mc) = self.d.doc.mc_doc() else {
            ui.label(tr("The combination can't be written as a project"));
            return;
        };
        let st = &mut self.d.p.states;
        crate::state_table::ui(ui, &*mc, st, &now, &stops, &surf_no, &ranges);
        let _ = self.apply_mc_edits();
    }

    /// 多重構成の表の編集を文書の操作と見え方にして当てる（表の読み口 [`crate::state_table::McDoc`] で行を引く）。
    /// 操作にできない編集と正が無いときは断る。どれも当たったか（当たらなければ理由を出してある）
    pub(super) fn apply_mc_edits(&mut self) -> bool {
        let mut ok = true;
        for e in std::mem::take(&mut self.d.p.states.pending) {
            // 編集ごとに読み直す（前の編集で版が進む）
            let mc = self.d.doc.mc_doc();
            if let Some(d) = &mc {
                if let Some((ops, v)) = e.view_edit(self.d.doc.gui_view(), &**d) {
                    if let Err(x) = self.apply_doc_view(&ops, v) {
                        ok = false;
                        self.fail(x);
                    }
                    continue;
                }
            }
            let ops = {
                let (faces, cbs) = (self.face_index(), self.face_index_of(true));
                let rows = &self.d.sys.ld_rows;
                let now = |f: &crate::state_table::Face| -> Option<Value> {
                    face_now(rows, &faces, &cbs, f)
                };
                match (self.d.doc.truth(), &mc) {
                    (Some(t), Some(d)) => {
                        e.ops(&t, &**d, self.d.doc.gui_view(), &self.d.p.states, &now)
                    }
                    _ => None,
                }
            };
            match ops {
                Some(Ok((ops, None))) if ops.is_empty() => {}
                Some(Ok((ops, v))) => {
                    // 状態の列を足す・消す・名前を変える編集は見え方（今の状態・コメント行）も一緒に。系の値の
                    // セルは「状態だけの系の値を使う」の印も
                    let v = v.or_else(|| {
                        let d = mc.as_deref()?;
                        e.view_after(self.d.doc.gui_view(), d)
                    });
                    let r = match v {
                        Some(v) => self.apply_doc_view(&ops, v),
                        None => self.apply_doc_ops(&ops),
                    };
                    if let Err(x) = r {
                        ok = false;
                        self.fail(x);
                    }
                }
                Some(Err(x)) => {
                    ok = false;
                    self.fail(x);
                }
                // 正が無い・操作にできない形（文書に id の無い行）は断る。開いた文書の要素はいつも id を持つ
                None => {
                    ok = false;
                    let why = if self.d.doc.truth().is_some() {
                        tr("This value cannot be changed here")
                    } else {
                        tr("The combination can't be written as a project")
                    };
                    self.fail(format!("{}: {why}", tr("The change could not be applied")));
                }
            }
        }
        ok
    }

    /// 組合せの要素の面（場所・要素の面の番号）→ 今の系の面の番号（今の経路の要素だけ）
    pub(super) fn face_index(&self) -> HashMap<(String, usize), usize> {
        self.face_index_of(false)
    }

    /// 今の系の要素の面（cb なら座標ブレークだけを数えた番号、でなければ座標ブレークを除いた番号）→ 系の面
    fn face_index_of(&self, cb: bool) -> HashMap<(String, usize), usize> {
        let mut out = HashMap::new();
        let rows = &self.d.sys.ld_rows;
        if rows.is_empty() {
            return out;
        }
        let view = self.d.doc.view();
        let lead = view.lead_stop;
        let live = view.span_ids();
        let spans = lens_data::elem_spans(&live, &self.d.sys.elem_blocks, lead, rows);
        for (k, span) in spans.into_iter().enumerate() {
            let Some([a, b]) = span else { continue };
            let Some(id) = live.get(k).filter(|id| !id.is_empty()) else {
                continue;
            };
            let mut js: Vec<usize> = (a..=b)
                .filter(|&j| rows.get(j).is_some_and(|r| r.is_cb() == cb))
                .collect();
            // 偏心・傾きを付けた要素の入口・戻りの座標ブレークは要素の面ではない（要素の座標ブレークの番号に数えない）。
            // 鏡の座標ブレークは傾きのものだけ
            if cb && view.kind(k) == crate::combo::ElemKind::Mirror {
                continue;
            }
            // 行のブロックは今の状態を当てたもの
            let moved = (view.rows.get(k).and_then(|r| r.block.place()))
                .filter(|_| lensbench_combo::combo::place_fields(view.kind(k)))
                .is_some_and(|pl| pl.decenter.iter().chain(&pl.tilt).any(|v| *v != 0.0));
            if cb && moved {
                if js.len() < 2 {
                    continue;
                }
                js.pop();
                js.remove(0);
            }
            for (i, j) in js.into_iter().enumerate() {
                out.insert((id.clone(), i), j);
            }
        }
        out
    }

    /// 組合せの系の面 j の値を、組合せの要素に当てて作り直す
    pub(super) fn surface_fields(
        &mut self,
        spans: &[Option<[usize; 2]>],
        j: usize,
        fields: Map<String, Value>,
    ) {
        let m = self.face_map(spans);
        let rows = &self.d.sys.ld_rows;
        let solved = |row: usize, k: &str| ld_combo::solved_reason(rows.get(row)?, k);
        let Some(t) = self.d.doc.truth() else {
            self.fail(tr("The combination can't be written as a project"));
            return;
        };
        let kind = |k: usize| {
            use lensbench_combo::block_read::BlockRead;
            lensbench_combo::doc_edit::find_block(&t.blocks, m.ids.get(k)?).map(|b| b.elem_kind())
        };
        let (writes, out) = match m.route(j, fields, &solved, &kind) {
            Ok(x) => x,
            Err(e) => {
                self.fail(e);
                return;
            }
        };
        if let Err(e) = self.apply_writes(&t, &m, writes) {
            self.fail(e);
            return;
        }
        for n in out.notes {
            self.info(n);
        }
        if !self.s.auto_build {
            {
                let p = self.d.doc.project();
                self.build_combo(p);
            }
        }
    }

    /// 面の表の値の変更の当て先 writes を、正 t の文書の操作にして当てる（[`lensbench_combo::doc_edit::face_ops`]）。
    /// ブロックの操作にならない当て先（物体距離・前の絞りの後の間隔・要素の分け直し）は正の写しに当てた差で
    /// （[`lensbench_combo::doc_edit::face_doc`]）。どちらにもできない形は断る
    pub(super) fn apply_writes(
        &mut self,
        t: &lensbench_project::Project,
        m: &FaceMap,
        writes: Vec<lensbench_combo::face_edit::FaceWrite>,
    ) -> Result<(), String> {
        use lensbench_combo::doc_edit::{face_doc, face_ops};
        let v = self.d.doc.gui_view().clone();
        let state = v.state.as_deref();
        if let Some(ops) = face_ops(t, &m.ids, state, &writes) {
            return ops.and_then(|ops| self.apply_doc_ops(&ops));
        }
        let locked = |id: &str| v.is_locked(id);
        if let Some(sd) = face_doc(t, &m.ids, state, &v.sys_own, &locked, &writes) {
            return sd.and_then(|sd| self.apply_sys_doc(&sd));
        }
        Err(tr("This value cannot be changed here").into())
    }

    /// 像面までの空気（経路の最後の要素の後の間隔、状態を選んでいれば状態の値）を t にする。文書の操作で当てる
    /// （[`Core::apply_writes`]）。最後が最上位の往路を戻る鏡なら、鏡の後の空気（戻った後の空気。無ければ基本の値で
    /// 置く。状態を選んでいて空気が無いときは断る。前の当て方は組合せが状態の値を作っていた）
    pub(super) fn set_image_gap(&mut self, t: f64) -> Result<(), String> {
        use lensbench_project::Block;
        let truth = self
            .d
            .doc
            .truth()
            .ok_or_else(|| tr("The combination can't be written as a project").to_string())?;
        let rs = lensbench_project::rows::rows(&truth);
        let Some(last) = rs.last() else {
            return Ok(());
        };
        if matches!(
            last.block,
            Block::Mirror { back: true, .. } | Block::Join { .. }
        ) {
            // BS の口の先の中の鏡の後は像面までの間隔ではない（前の当て方と同じく何もしない）。群の中の鏡は群の後の空気
            if last
                .node
                .0
                .iter()
                .any(|s| matches!(s, lensbench_project::expand::NodeStep::Arm(..)))
            {
                return Ok(());
            }
            // 鏡の後に空気が無ければ置く（基本の値。前の当て方と同じ）
            let st = self.d.doc.gui_view().state.clone();
            let ops = match lensbench_combo::doc_edit::air_ops(
                &truth,
                &last.id,
                st.as_deref(),
                Some(t),
            ) {
                Some(ops) => ops,
                None if st.is_none() => {
                    let mut f = serde_json::Map::new();
                    f.insert("t".into(), t.into());
                    // 群の最後の鏡は群の後ろ（いちばん外の群）
                    let after = last.groups.first().unwrap_or(&last.id).clone();
                    vec![lensbench_project::doc_ops::DocOp::SetAir {
                        after: Some(after),
                        fields: f,
                    }]
                }
                None => return Err(tr("This value cannot be changed here").to_string()),
            };
            return self.apply_doc_ops(&ops);
        }
        let k = rs.len() - 1;
        let m = self.face_map(&[]);
        let w = lensbench_combo::face_edit::FaceWrite::Gap { k, t };
        self.apply_writes(&truth, &m, vec![w])
    }

    /// 今の系の面と組合せの要素の対応（spans は要素ごとの面の範囲、[`lens_data::elem_spans`]）
    pub(super) fn face_map(&self, spans: &[Option<[usize; 2]>]) -> FaceMap {
        let rows = self
            .d
            .sys
            .ld_rows
            .iter()
            .map(|r| FaceAt {
                cb: r.is_cb(),
                stop: r.stop,
                t: r.t,
                mirror: r.material.eq_ignore_ascii_case("MIRROR"),
            })
            .collect();
        FaceMap {
            rows,
            spans: spans.to_vec(),
            ids: self.d.doc.view().span_ids(),
            fwd: self.d.sys.elem_blocks.clone(),
            back: self.d.sys.elem_back.clone(),
        }
    }

    /// 組合せの系の面 j（系の面の番号）の要素と、要素の面の番号（座標ブレークを除く）
    pub(super) fn combo_face(
        &self,
        spans: &[Option<[usize; 2]>],
        j: usize,
    ) -> Option<(usize, usize)> {
        ld_combo::face_of(&self.d.sys.ld_rows, spans, j)
    }

    /// 組合せの系の面 j の値 key を、組合せの要素に当てる（[`lensbench_combo::combo::Combo::system_face`]）。当てられなければ知らせて false
    pub(super) fn combo_surface_edit(
        &mut self,
        spans: &[Option<[usize; 2]>],
        j: usize,
        key: &str,
        value: Value,
    ) -> bool {
        let m = self.face_map(spans);
        let Some(t) = self.d.doc.truth() else {
            self.fail(tr("The combination can't be written as a project"));
            return false;
        };
        let kind = |k: usize| {
            use lensbench_combo::block_read::BlockRead;
            lensbench_combo::doc_edit::find_block(&t.blocks, m.ids.get(k)?).map(|b| b.elem_kind())
        };
        let r = m
            .write_of(j, key, value, &kind)
            .and_then(|w| self.apply_writes(&t, &m, vec![w]));
        match r {
            Ok(()) => true,
            Err(e) => {
                self.fail(e);
                false
            }
        }
    }
}

/// 状態の表の面の行の今の系の値（座標ブレークの項目は座標ブレークの番号で引く）
fn face_now(
    rows: &[crate::lens_data::Row],
    faces: &HashMap<(String, usize), usize>,
    cbs: &HashMap<(String, usize), usize>,
    f: &crate::state_table::Face,
) -> Option<Value> {
    let (map, field) = match f.field.strip_prefix(crate::combo_tree::CB_FIELD) {
        Some(k) => (cbs, k),
        None => (faces, f.field.as_str()),
    };
    let j = *map.get(&(f.id.clone(), f.surf))?;
    ld_combo::face_value(rows.get(j)?, field)
}

/// 群 g を解除すると消える役割・移動（状態の移動も。状態の並び states から数える）
fn group_settings(
    g: &crate::doc_view::DocGroup,
    states: &[lensbench_project::State],
) -> Option<String> {
    let mut v: Vec<String> = Vec::new();
    if !g.role.is_empty() {
        v.push(trf("role {}", &[&g.role]));
    }
    if g.shift != 0.0 {
        v.push(trf("shift {} mm", &[&g.shift]));
    }
    let k = states
        .iter()
        .filter(|s| s.set.get(&g.id).is_some_and(|x| x.get("shift").is_some()))
        .count();
    if k > 0 {
        v.push(trf("shift in {} states", &[&k]));
    }
    (!v.is_empty()).then(|| v.join(", "))
}
