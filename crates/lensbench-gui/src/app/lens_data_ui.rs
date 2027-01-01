//! レンズデータの表・状態の表のパネルと、組合せの系の面の書き換え（app.rs から分けた）

use super::*;
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::face_edit::FaceMap;

/// 組んだ系 d と文書 doc の、要素の面と系の面の番号の対応
pub(super) fn sys_faces(
    d: &SysCopy,
    doc: &crate::combo_doc::ComboDoc,
) -> lensbench_gui_model::state_table::SysFaces {
    lensbench_gui_model::state_table::SysFaces::new(&d.ld_rows, d.built(), &doc.view())
}

/// [`Core::doc_glasses`] の控え
#[derive(Default)]
pub(in crate::app) struct DocGlasses {
    all: Choices,
    catalogs: Vec<String>,
    made: Choices,
}

type Choices = std::sync::Arc<Vec<lens_data::GlassChoice>>;

impl Core {
    /// 今の文書の欄に入れる名前のガラスの候補（文書のガラスカタログに無いガラスは `名前@カタログ`）
    pub(in crate::app) fn doc_glasses(&mut self) -> Choices {
        let (now, catalogs) = (
            &mut self.doc_glasses,
            &self.d.doc.truth_ref().glass_catalogs,
        );
        if !std::sync::Arc::ptr_eq(&now.all, &self.ld_glasses) || now.catalogs != *catalogs {
            *now = DocGlasses {
                all: self.ld_glasses.clone(),
                catalogs: catalogs.clone(),
                made: std::sync::Arc::new(lens_data::doc_glasses(&self.ld_glasses, catalogs)),
            };
        }
        now.made.clone()
    }

    /// ガラスの候補を要素の欄（ガラス・媒質の補完）へ渡す。欄が頼んだら、まだ読んでいなければカタログを読む
    pub(super) fn share_glasses(&mut self, ctx: &egui::Context) {
        if crate::glass_edit::take_glass_request(ctx) && !self.browser.loaded {
            self.refresh_catalog();
        }
        let glasses = self.doc_glasses();
        crate::glass_edit::set_glasses(ctx, glasses);
        // カタログのカメラ・光源（検出器のセンサ・光源の欄）も同じ形で。パネルを描く前に呼ぶ（App::ui の始めの方）。
        // 最初のフレームで欄が先に読むと空の一覧（loaded が偽）で、頼みが出るだけ
        if crate::catalog::devices::take_request(ctx) && !self.browser.loaded {
            self.refresh_catalog();
        }
        crate::catalog::devices::share(ctx, self.browser.list.devices.clone());
    }

    /// 面の表: 組合せ（要素の後の空気・面の上書き）を変えて作り直す
    pub(super) fn lens_data_ui(&mut self, ui: &mut Ui) {
        if self.opening_ui(ui) {
            return;
        }
        if self.d.sys.summary.is_none() || self.d.sys.ld_rows.is_empty() {
            // 系は組めて、面の表の返事を待っている
            if self.d.sys.summary.is_some() && self.busy_core() {
                return waiting::show(ui, tr("Building the system…"));
            }
            ui.add_space(8.0);
            ui.label(tr(
                "Open a system or build one from elements to see its surfaces here.",
            ));
            // 空の文書: 平面 1 枚から面を足していける（11/16 決定: 表から自由に面を足す）
            if self.d.doc.view().is_empty() {
                ui.add_space(4.0);
                if ui
                    .button(tr("+ Add a surface"))
                    .on_hover_text(tr(
                        "Starts a surface list with one plane surface. Insert more surfaces from the table, and set a glass after a surface to make a lens",
                    ))
                    .clicked()
                {
                    use lensbench_docedit::elem::{ElemKind, Block};
                    use lensbench_docedit::fig_edit::{fig_ops, FigEdit};
                    let e = FigEdit::Insert {
                        at: 0,
                        pick: Box::new(Block::new(ElemKind::Surfaces)),
                        air: 0.0,
                        split: false,
                        lock: false,
                    };
                    let r = fig_ops(self.d.doc.truth_ref(), None, &e)
                        .ok_or_else(|| tr("This value cannot be changed here").to_string())
                        .and_then(|ops| ops.and_then(|ops| self.apply_doc_ops(&ops)));
                    if let Err(why) = r {
                        self.fail(format!("{}: {why}", tr("The change could not be applied")));
                    }
                }
            }
            return;
        }
        let view = self.d.doc.view();
        let ids = view.ids();
        let lead = view.lead_stop;
        // 表のブロックで選べない要素（BS の面・先頭に自動で置く絞りの面は表のブロックの名前を持たない）は、
        // 要素の面の行を選んだ印にする。表で範囲の外の行を選んだら外す
        self.d.p.ld.on_face = self.d.p.sel.shown_face().is_some();
        self.d.p.ld.hl = if self.d.p.combo_view.lead() && lead {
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
        let acts = self.with_ld_ctx(|ld, pf, ctx| lens_data::ui(ui, ld, pf, ctx));
        for a in acts {
            self.msgs.push(Msg::LensData(a));
        }
        if std::mem::take(&mut self.d.p.ld.show_settings) {
            self.msgs.push(Msg::SurfaceSettings);
        }
    }

    /// 右の設定の、選んだ面の詳細（開口・傾き偏心・形のデータ・全項目）。表を閉じていても描ける
    pub(super) fn surface_settings_ui(&mut self, ui: &mut Ui) {
        let at = (self.d.p.sel.pick().clone(), self.d.p.ld.cur.map(|c| c.0));
        let put = self.d.p.glass_put.take();
        let mut acts = Vec::new();
        let drawn = crate::glass_edit::fields_of(ui, at, put, |ui| {
            acts = self.with_ld_ctx(|ld, pf, ctx| lens_data::surface_settings(ui, ld, pf, ctx));
        });
        self.glass_drawn(drawn);
        for a in acts {
            self.msgs.push(Msg::LensData(a));
        }
    }

    /// 面の表の描き方（変えられない欄・ロック・群・ガラスの候補）を作って f に渡す（表と右の設定の面の詳細で同じ）
    pub(super) fn with_ld_ctx<R>(
        &mut self,
        f: impl FnOnce(&mut lens_data::LensData, &mut lens_data::LensTable, &lens_data::Ctx) -> R,
    ) -> R {
        let now = self.d.rows_now();
        // 読み直しを待つときだけ比べる（文書の全部を比べる）
        let built = self.d.p.ld.insp.is_old() && self.d.rows_built_now();
        let glasses = self.doc_glasses();
        let view = self.d.doc.view();
        let ids = view.ids();
        let locked: BTreeSet<String> = ids
            .iter()
            .enumerate()
            .filter(|&(k, _)| view.locked(k))
            .map(|(_, i)| i.clone())
            .collect();
        let lead = view.lead_stop;
        let live = view.span_ids();
        let spans =
            lens_data::elem_spans(&live, &self.d.sys.elem_blocks, lead, &self.d.sys.ld_rows);
        let rows = now.as_ref().unwrap_or(&self.d.core.sys.ld_rows);
        let truth = self.d.core.doc.truth_ref();
        let faces = lens_data::Faces::new(rows, &view, truth, self.face_map(&spans));
        let groups = lens_data::groups(&view, &truth.states);
        let coats = self.d.p.ld.coats.clone();
        let macros: Vec<String> = (self.d.doc.truth_ref().macros.iter())
            .map(|m| m.name.clone())
            .collect();
        let ctx = lens_data::Ctx {
            macros: &macros,
            groups: &groups,
            glasses: &glasses,
            glasses_loaded: self.browser.loaded && !self.browser.glasses_pending,
            coats: &coats,
            rows,
            built,
            blocks: &self.d.core.sys.ld_blocks,
            spans: &spans,
            locked: &locked,
            read_only: &|j, col| faces.read_only(j, col),
            derived: &|j, col, link| faces.derived(j, col, link),
            bare: &|j| faces.bare(j),
            overridden: &|j, col| faces.overridden(j, col),
            note: Some(tr(
                "System built from elements: changes go into the elements (the gap after is the element spacing). Catalog lenses and imported elements keep them as surface overrides, marked in the cell (right-click to remove). Set decenter, tilt and BS in the element properties. The object row's thickness is the object distance and its material the object-space medium.",
            )),
        };
        f(&mut self.d.p.ld, &mut self.s.lens_table, &ctx)
    }

    /// 組合せの次（back なら前）の状態にする（Ctrl+A・Ctrl+Shift+A、最後の次は最初）
    pub(super) fn cycle_config(&mut self, back: bool) {
        let names: Vec<String> = (self.d.doc.truth_ref().states.iter())
            .map(|s| s.name.clone())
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
        v.set_state(Some(name.clone()));
        if let Err(e) = self.apply_doc_view(&[], v) {
            return self.fail(e);
        }
        self.info(trf("State {} ({} / {})", &[&name, &(k + 1), &n]));
    }

    /// 状態の表（変えた値は組合せの変更として組み直す）
    pub(super) fn config_ui(&mut self, ui: &mut Ui) {
        let faces = self.sys_faces();
        let rows = &self.d.core.sys.ld_rows;
        let now = |f: &lensbench_gui_model::state_table::Face| faces.now(rows, f);
        let stops = faces.stops();
        let surf_no = |id: &str, i: usize, cb: bool| faces.surf_no(id, i, cb);
        // 動かす量の範囲（文書の正が持つ。組合せは持たない。数行なので写して表に渡す）
        let ranges = self.d.doc.ranges().to_vec();
        // 表の行と値は文書の正から読む（版が進むまで作り直さない）
        let mc = self.d.doc.mc_doc();
        let fresh = self.d.rows_current();
        let st = &mut self.d.p.states;
        st.fresh = fresh;
        let sel = self.d.p.sel.pick();
        let src = lensbench_gui_model::state_table::Source {
            read: &*mc,
            now: &now,
            stops: &stops,
            surf_no: &surf_no,
            sign: &|f| faces.sign(rows, f),
            refused: &|it| faces.refused(rows, it),
            row_now: &|it| faces.row_now(rows, it),
            ranges: &ranges,
            sel,
        };
        crate::state_table::ui(ui, st, &mut self.d.p.states_sheet, src);
        // 動かした行の要素を文書の選択に（レンズデータの表・図でも同じ要素が目立つ）
        if let Some(p) = self.d.p.states.picked.take() {
            self.d.p.sel.choose(p);
        }
        let _ = self.apply_mc_edits();
        if let Some(role) = self.d.p.states.make.take() {
            let (t, v) = (self.d.doc.truth_ref(), &self.d.p.states);
            let ask = lensbench_gui_model::run_apply::motion::from_states(t, role, v);
            self.ask_motion(ask);
        }
    }

    /// 値 it を状態ごとに変えられるようにする: 状態の表の「+ 行」と同じ編集を当て、表でその行を見せる
    pub(super) fn vary_by_state(&mut self, it: lensbench_gui_model::state_table::Item) {
        if let Some(why) = self.sys_faces().refused(&self.d.sys.ld_rows, &it) {
            return self.fail(why);
        }
        let st = &mut self.d.p.states;
        if !st.pinned.contains(&it) {
            st.pinned.push(it.clone());
        }
        let edit = lensbench_gui_model::state_table::McEdit::AddRow(it.clone());
        st.pending.push(edit);
        if !self.apply_mc_edits() {
            return;
        }
        self.d.p.states.show = Some(it);
        self.msgs.push(Msg::FocusKind(Kind::MultiConfig));
    }

    /// 状態の表の編集を文書の操作と見え方にして当てる（表の読み口 [`lensbench_gui_model::state_table::McDoc`] で行を引く）。
    /// 操作にできない編集は断る。どれも当たったか（当たらなければ理由を出してある）。視野・開口の種類を替える編集は、値の換算を
    /// serve に頼み、返ってから当てる（[`Core::take_type`]）
    pub(super) fn apply_mc_edits(&mut self) -> bool {
        let edits = std::mem::take(&mut self.d.p.states.pending);
        if edits.is_empty() {
            return true;
        }
        let types = lensbench_gui_model::state_table::TypeEdits::of(self.d.doc.truth_ref(), &edits);
        let Some(q) = types else {
            return self.run_mc_edits(edits);
        };
        let rev = self.d.doc.rev;
        let k = &mut self.d.p.sys_tables.kinds;
        // 待っている間の次の変更は取らない
        if !k.req.busy {
            k.ask_table(q, edits, rev);
        }
        self.info(tr(lensbench_gui_model::sys_fields::CONVERTING));
        true
    }

    /// 状態の表の編集を順に当てる（種類の変更も、値を換算せずに）
    pub(super) fn run_mc_edits(
        &mut self,
        edits: Vec<lensbench_gui_model::state_table::McEdit>,
    ) -> bool {
        let mut ok = true;
        let mut edits = edits.into_iter();
        while let Some(mut e) = edits.next() {
            // 材料は文書に入れる名前に（レンズデータの表と同じ）
            let glasses = self.doc_glasses();
            match e.name_glass(&glasses, &self.d.sys.ld_rows) {
                // 候補をまだ読んでいない（欄を開かずに打った・貼り付けた）: 次に書くときのために読む
                Ok(true) if glasses.is_empty() && !self.browser.loaded => self.refresh_catalog(),
                Ok(_) => {}
                Err(x) => {
                    ok = false;
                    self.fail(x);
                    continue;
                }
            }
            // 編集ごとに読み直す（前の編集で版が進む）
            let mc = self.d.doc.mc_doc();
            if let Some((ops, v)) = e.view_edit(self.d.doc.gui_view(), &*mc) {
                if let Err(x) = self.apply_doc_view(&ops, v) {
                    ok = false;
                    self.fail(x);
                }
                continue;
            }
            let t = self.d.doc.truth();
            let current = self.d.rows_current();
            let (ops, read) = {
                let faces = self.sys_faces();
                let rows = &self.d.sys.ld_rows;
                let read = std::cell::Cell::new(false);
                let now = |f: &lensbench_gui_model::state_table::Face| -> Option<Value> {
                    read.set(true);
                    faces.now(rows, f)
                };
                let ops = e.ops(&t, &*mc, self.d.doc.gui_view(), &self.d.p.states, &now);
                (ops, read.get())
            };
            // 今の系の値を書く編集は、行が今の文書のものになってから（自動で組み直さない設定なら、rows_ready が組み直す）。
            // 組み直しの途中なら、残りの編集と一緒に待たせる（[`Core::states_tick`]）
            let ops = match (ops, read) {
                (Some(Ok(_)), true) if !current => {
                    let ready = self.rows_ready();
                    if ready.is_ok() || self.rebuilding() {
                        self.d.p.states.pending = std::iter::once(e).chain(edits).collect();
                        return false;
                    }
                    Some(ready.map(|()| Default::default()))
                }
                (ops, _) => ops,
            };
            match ops {
                Some(Ok((ops, None))) if ops.is_empty() => {}
                Some(Ok((ops, v))) => {
                    // 状態の列を足す・消す・名前を変える編集は見え方（今の状態・コメント行）も一緒に。系の値の
                    // セルは「状態だけの系の値を使う」の印も
                    let v = v.or_else(|| e.view_after(self.d.doc.gui_view(), &*mc));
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
                // 操作にできない形（文書に id の無い行）は断る。開いた文書の要素はいつも id を持つ
                None => {
                    ok = false;
                    let why = tr("This value cannot be changed here");
                    self.fail(format!("{}: {why}", tr("The change could not be applied")));
                }
            }
        }
        ok
    }

    /// 組み直しを待たせた状態の表の編集を、組み直しが終わってから当てる。組めない系なら理由を出してやめる
    pub(super) fn states_tick(&mut self) {
        let waiting = self.busy_short() || self.load_pending();
        if self.d.p.states.pending.is_empty() || waiting {
            return;
        }
        let fails = self.fails;
        match self.rows_ready() {
            Ok(()) => _ = self.apply_mc_edits(),
            Err(_) if self.rebuilding() => {}
            Err(why) => {
                self.d.p.states.pending.clear();
                self.refuse_rows(why);
            }
        }
        // 書けなければ、待たせた保存・操作もやめる
        if self.fails != fails {
            self.drop_waiting();
        }
    }

    /// 今の系の要素の面と、系の面の番号の対応
    pub(super) fn sys_faces(&self) -> lensbench_gui_model::state_table::SysFaces {
        sys_faces(&self.d.sys, &self.d.doc)
    }

    /// 組合せの系の面 j の値を、組合せの要素に当てて作り直す
    pub(super) fn surface_fields(
        &mut self,
        spans: &[Option<[usize; 2]>],
        j: usize,
        fields: Map<String, Value>,
    ) {
        let before = self.d.typed_before(j, &fields);
        let after: Vec<(String, Value)> =
            fields.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let m = self.face_map(spans);
        let rows = &self.d.core.sys.ld_rows;
        let t = self.d.core.doc.truth();
        let (writes, out) = match lens_data::route(&t, &m, rows, j, fields) {
            Ok(x) => x,
            Err(e) => {
                self.fail(e);
                return;
            }
        };
        // 組み直すまで表に出す値（前の値は、元に戻したとき用）
        let typed: Vec<_> = (before.into_iter().chain(after))
            .filter_map(|(k, v)| {
                let one = Map::from_iter([(k.clone(), v.clone())]);
                let w = lens_data::route(&t, &m, rows, j, one).ok()?.0;
                Some((k, v, self.row_to_air(&m, j, w).ok()?))
            })
            .collect();
        let done = (self.row_to_air(&m, j, writes)).and_then(|w| self.apply_writes(&t, &m, w));
        // 当てても文書が変わらない値（文書が持てない値）は、文書の値として出さない
        if done.is_ok() && *self.d.doc.truth_ref() != t {
            self.d.typed(j, (&m.ids, &m.counts()), typed);
        }
        if let Err(e) = done {
            self.fail(e);
            return;
        }
        for n in out.notes {
            self.info(n);
        }
    }

    /// 面の表の行 j の厚さで作った間隔の当て先を、空気の値にする（[`FaceMap::to_air`]）
    fn row_to_air(
        &self,
        m: &FaceMap,
        j: usize,
        writes: Vec<lensbench_docedit::face_edit::FaceWrite>,
    ) -> Result<Vec<lensbench_docedit::face_edit::FaceWrite>, String> {
        let now = self.d.doc.gui_view();
        let (t, v, row) = match &self.d.sys.gaps {
            Some(g) => (&*g.mark.project, &g.mark.view, g.t.get(j).copied()),
            None => (self.d.doc.truth_ref(), now, m.rows.get(j).map(|r| r.t)),
        };
        m.to_air(
            j,
            row.unwrap_or(0.0),
            writes,
            &v.on_path(t),
            v.state.as_deref(),
        )
    }

    /// 面の表の値の変更の当て先 writes を、正 t の文書の操作にして当てる（[`lens_data::write_ops`]）
    pub(super) fn apply_writes(
        &mut self,
        t: &lensbench_project::Project,
        m: &FaceMap,
        writes: Vec<lensbench_docedit::face_edit::FaceWrite>,
    ) -> Result<(), String> {
        let gui = self.d.doc.gui_view();
        let e = lens_data::write_ops(t, gui, m, &self.d.sys.ld_rows, &writes)?;
        self.d.doc.sync();
        let from = self.d.doc.rev;
        match e.sys_own {
            None => self.apply_doc_ops(&e.ops)?,
            Some(own) => {
                let mut v = self.d.doc.gui_view().clone();
                v.sys_own = own;
                self.apply_doc_view(&e.ops, v)?;
            }
        }
        if e.same_rows {
            self.d.core.sys.row_step(from, self.d.core.doc.rev);
        }
        Ok(())
    }

    /// 像面までの空気（経路の最後の要素の後の間隔、状態を選んでいれば状態の値）を t にする。文書の操作で当てる
    /// （[`Core::apply_writes`]）。最後が最上位の往路を戻る鏡なら、鏡の後の空気（戻った後の空気。無ければ基本の値で
    /// 置く。状態を選んでいて空気が無いときは断る。前の当て方は組合せが状態の値を作っていた）
    pub(super) fn set_image_gap(&mut self, t: f64) -> Result<(), String> {
        use lensbench_project::Block;
        let truth = self.d.doc.truth();
        let on = self.d.doc.gui_view().on_path(&truth).into_owned();
        // 状態で外した物は経路を変えることがあるので、行は状態を当てた見え方から
        let v = self.d.doc.view();
        let Some(last) = v.rows.last() else {
            return Ok(());
        };
        if last.on()
            && matches!(
                last.block,
                Block::Mirror { back: true, .. } | Block::Join { .. }
            )
        {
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
            let ops =
                match lensbench_docedit::doc_edit::air_ops(&on, &last.id, st.as_deref(), Some(t)) {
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
        let k =
            (v.image_row()).ok_or_else(|| tr("This value cannot be changed here").to_string())?;
        let mut m = self.face_map(&[]);
        // 外した要素は面との対応に入らない（id が空）が、後ろの空気は像面までの間隔に入る
        if let (Some(id), Some(r)) = (m.ids.get_mut(k), v.rows.get(k)) {
            id.clone_from(&r.id);
        }
        let w = lensbench_docedit::face_edit::FaceWrite::Gap { k, t };
        let writes = self.row_to_air(&m, m.rows.len().saturating_sub(2), vec![w])?;
        self.apply_writes(&truth, &m, writes)
    }

    /// 今の系の面と組合せの要素の対応（spans は要素ごとの面の範囲、[`lens_data::elem_spans`]）
    pub(super) fn face_map(&self, spans: &[Option<[usize; 2]>]) -> FaceMap {
        let sys = &self.d.sys;
        let ids = self.d.doc.view().span_ids();
        lens_data::face_map(
            &sys.ld_rows,
            spans,
            ids,
            sys.built(),
            self.d.doc.truth_ref(),
        )
    }

    /// 組合せの系の面 j（系の面の番号）の要素と、要素の面の番号（座標ブレークを除く）
    pub(super) fn combo_face(
        &self,
        spans: &[Option<[usize; 2]>],
        j: usize,
    ) -> Option<(usize, usize)> {
        lens_data::face_of(&self.d.sys.ld_rows, spans, j)
    }

    /// 組合せの系の面 j の値 key を、組合せの要素に当てる。当てられなければ知らせて false
    pub(super) fn combo_surface_edit(
        &mut self,
        spans: &[Option<[usize; 2]>],
        j: usize,
        key: &str,
        value: Value,
    ) -> bool {
        let m = self.face_map(spans);
        let t = self.d.doc.truth();
        let r = m
            .write_of(j, key, value, &lens_data::kind_in(&t, &m))
            .and_then(|w| self.row_to_air(&m, j, vec![w]))
            .and_then(|w| self.apply_writes(&t, &m, w));
        match r {
            Ok(()) => true,
            Err(e) => {
                self.fail(e);
                false
            }
        }
    }
}
