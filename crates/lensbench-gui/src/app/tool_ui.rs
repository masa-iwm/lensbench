//! 実行の結果（値・ガラス）を組合せに当てる、系の設定のパネル（app.rs から分けた）

use super::run_ops::Put;
use super::*;
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::sys_parts::SysParts;

impl Core {
    /// ズーム軌跡を解ける状態（.zmx の構成か、プロジェクトの状態）
    pub(super) fn zoom_cands(&self) -> Vec<lensbench_gui_model::run_set::zoom::Cand> {
        lensbench_gui_model::run_set::zoom::cands(&self.d.overlay)
    }

    /// 文字列をファイルに保存する（保存先はダイアログで選ぶ）
    pub(super) fn save_text(&mut self, filter: &str, ext: &str, name: &str, txt: String) {
        let d = crate::files::FileDialog::new()
            .add_filter(filter, &[ext])
            .set_file_name(name);
        self.save_as(d, move |c, p| c.write_reported(&p, txt));
    }

    /// 変数の値を組合せの要素に当てて作り直す。
    /// 途中で当てられない値があれば、それまでの分は当たったまま [`Put::Failed`]（呼ぶ側が文書ごと戻す）
    pub(super) fn apply_values(&mut self, vals: &[(String, f64)]) -> Put {
        if vals.is_empty() {
            return Put::Failed;
        }
        // 玉・群の動きは要素・群の置き方へ、ブロックの住所の面・空気は今の系の面の番号へ
        let vals = match self.apply_motions(vals) {
            Ok(x) => x,
            Err(e) => {
                self.fail(e);
                return Put::Failed;
            }
        };
        if vals.is_empty() {
            return Put::Done;
        }
        // 厚さ・半径・コーニックは要素の欄に。ほかの値（非球面係数・偏心など）があれば、serve の write_back で
        // 要素の面の上書きにする（返事で要素に入れて作り直す）
        let (edits, rest) =
            lensbench_gui_model::run_set::opt::combo_edits(&self.d.sys.ld_rows, &vals);
        let ids = self.d.doc.view().span_ids();
        let lead = self.d.doc.view().lead_stop;
        let spans = lens_data::elem_spans(&ids, &self.d.sys.elem_blocks, lead, &self.d.sys.ld_rows);
        for (j, key, value) in edits {
            if !self.combo_surface_edit(&spans, j, key, value) {
                return Put::Failed;
            }
        }
        if !rest.is_empty() {
            use lensbench_project::edit_spec::{EditOp, Num};
            let ops = rest
                .into_iter()
                .map(|(param, x)| EditOp::SetParam {
                    param,
                    value: Num(x),
                })
                .collect();
            if let Err(e) = self.ask_write_back(ops) {
                self.fail(e);
                return Put::Failed;
            }
            return Put::Asked;
        }
        Put::Done
    }

    /// 面の材料を組合せの要素に当てる（ガラスの置き換えの結果）。当てられなければ false
    pub(super) fn apply_materials(&mut self, mats: &[(usize, String)]) -> bool {
        if mats.is_empty() {
            return false;
        }
        let ids = self.d.doc.view().span_ids();
        let lead = self.d.doc.view().lead_stop;
        let spans = lens_data::elem_spans(&ids, &self.d.sys.elem_blocks, lead, &self.d.sys.ld_rows);
        for (j, m) in mats {
            if !self.combo_surface_edit(&spans, *j, "material", json!(m)) {
                return false;
            }
        }
        true
    }

    /// 今の系の面の番号から、要素の id と要素の面の番号を引く
    pub(super) fn faces(&self) -> impl Fn(usize) -> Option<(String, usize, usize)> + '_ {
        let view = self.d.doc.view();
        let rows = &self.d.sys.ld_rows;
        let (ids, lead) = (view.span_ids(), view.lead_stop);
        let spans = lens_data::elem_spans(&ids, &self.d.sys.elem_blocks, lead, rows);
        let counts = lens_data::face_counts(rows, &spans);
        move |j| {
            let (k, i) = lens_data::face_of(rows, &spans, j)?;
            Some((view.rows.get(k)?.id.clone(), i, counts[k]))
        }
    }

    /// 今の系での、経路に沿った要素 k の面の係数の並び（[`lens_data::face_coefs`]）
    fn face_coefs(&self, k: usize) -> Option<Vec<lensbench_project::turn_edits::FaceCoefs>> {
        let view = self.d.doc.view();
        let rows = &self.d.sys.ld_rows;
        let blocks = &self.d.sys.elem_blocks;
        let spans = lens_data::elem_spans(&view.span_ids(), blocks, view.lead_stop, rows);
        lens_data::face_coefs(rows, &spans, k)
    }

    /// 組合せの系の設定
    pub(super) fn sysset_ui(&mut self, ui: &mut Ui) {
        self.ask_folders();
        self.doc_name_ui(ui);
        let v = self.d.doc.gui_view();
        let here =
            |b: Option<&str>| b.is_none() || b == v.beam.as_deref() || b == v.state.as_deref();
        let marks = self.d.doc.truth_ref().fitted.iter();
        let mut marks: Vec<_> = marks.filter(|m| here(m.beam())).cloned().collect();
        // 欄は最初の印から始まる: 光束の印、状態の印、基本の印の順
        marks.sort_by_key(|m| match m.beam() {
            None => 2,
            b => usize::from(b != v.beam.as_deref()),
        });
        self.d.p.sys_tables.waves.set_marks(marks);
        self.sysset_doc_ui(ui);
        crate::sysset::section(ui, crate::sysset::Sec::Params, |ui| self.params_ui(ui));
        if std::mem::take(&mut self.d.p.sys_tables.show) {
            self.msgs.push(Msg::FocusKind(Kind::Definitions));
        }
        // ボタンで合わせた値が今の光源・カメラに合っているか: 合わせた印がある間、文書が変わるたびに 1 回
        // （系の設定の窓を開いているときだけ。配置図・編集の画面の時間は変えない）。確かめは系を変える要求を
        // 待たずに回るので、文書の変更が場に届いてから頼む（先に回ると前の系の答えが残る）
        let rev = self.d.doc.rev;
        // 場の系がまだ今の文書でない（組み直しを待つ・読み込み中）
        let behind = !self.d.caught_up(self.busy_core());
        let w = &mut self.d.p.sys_tables.waves;
        if self.d.core.doc.truth_ref().fitted.is_empty() {
            w.check = None;
            w.check_rev = None;
        } else if w.check_rev != Some(rev) && !behind {
            w.check_rev = Some(rev);
            self.calc(Tag::FitCheck, serde_json::json!({}));
        }
    }

    /// 「光源から」「開口を光源から」「カメラに合わせる」を頼む。答えは場の系（組んだ文書）の光源・カメラから作るので、
    /// 組んでいない変更があれば先に組み、組み終わってから頼む（足したばかりの光源が「無い」と断られない）。視野・開口の種類の
    /// 換算も同じ。頼んだ欄を描いているかによらず、フレームの終わりに文書ごとに呼ぶ（[`super::App::flush_fx`]）
    pub(super) fn ask_fits(&mut self) {
        let t = &self.d.p.sys_tables;
        if !(t.waves.wants() || t.kinds.req.want.is_some()) || self.load_pending() {
            return;
        }
        if !self.d.is_built() {
            if !std::mem::replace(&mut self.d.p.sys_tables.waves.rebuilt, true) {
                return self.build_doc();
            }
            // 組めなかった（理由は組み直しの誤りに出ている）
            let w = &mut self.d.p.sys_tables.waves;
            w.rebuilt = false;
            w.give_up(tr(
                "The system could not be updated, so the values were not set",
            ));
            let rev = self.d.doc.rev;
            if self.d.p.sys_tables.kinds.req.send(rev).is_some() {
                self.type_failed(tr("The system could not be updated"));
            }
            return;
        }
        let rev = self.d.doc.rev;
        let w = &mut self.d.p.sys_tables.waves;
        w.rebuilt = false;
        let asks = [
            (Tag::SourceWaves, w.waves.send(rev)),
            (Tag::SourceAperture, w.ap.send(rev)),
            (Tag::FitCamera, w.cam.send(rev)),
        ];
        let kind = self.d.p.sys_tables.kinds.req.send(rev);
        for (tag, p) in asks.into_iter().chain([(Tag::ChangeType, kind)]) {
            if let Some(p) = p {
                self.calc(tag, p);
            }
        }
    }

    /// 「光源から」「開口を光源から」「カメラに合わせる」の返事 v を文書に当てる。待つ間に文書が変わっていれば、前の
    /// 文書の値なので当てない（後の編集を消さない）
    pub(super) fn take_fit(&mut self, tag: &Tag, v: &serde_json::Value) {
        let rev = self.d.doc.rev;
        let r = if self.d.p.sys_tables.waves.of(tag).is_for(rev) {
            self.apply_fit(tag, v)
        } else {
            Err(tr("The document has changed; try again").to_string())
        };
        let notes = r.map(|()| lensbench_gui_model::sys_fields::notes_of(v));
        self.d.p.sys_tables.waves.of(tag).done(notes);
    }

    /// 種類の変更の返事 v を文書に当てる
    pub(super) fn take_type(&mut self, v: &serde_json::Value) {
        let rev = self.d.doc.rev;
        let t = &mut self.d.p.sys_tables;
        if !t.kinds.req.is_for(rev) {
            return self.type_failed("");
        }
        if let Some((q, edits)) = t.kinds.table.take() {
            t.kinds.req.done(Ok(Vec::new()));
            let done = q.done(v).and_then(|(ops, said)| {
                self.apply_doc_ops(&ops)?;
                Ok(said)
            });
            return match done {
                Ok(said) => self.types_done(edits, &said),
                Err(e) => self.fail(e),
            };
        }
        let Some((q, _)) = t.kinds.draft.take() else {
            return;
        };
        let r = serde_json::from_value::<Vec<lensbench_project::doc_ops::DocOp>>(v["ops"].clone())
            .map_err(|e| e.to_string())
            .and_then(|ops| self.apply_doc_ops(&ops));
        let k = &mut self.d.p.sys_tables.kinds;
        k.req.done(Ok(Vec::new()));
        match r {
            Ok(()) => k.note = Some(q.done(v)),
            Err(e) => self.fail(e),
        }
    }

    /// 種類の変更を理由 why で頼めなかった: 欄だけを替え、換算していない所を知らせる。待つ間に文書が変わっていれば、
    /// 写しは前の文書の物なので当てない
    pub(super) fn type_failed(&mut self, why: &str) {
        let rev = self.d.doc.rev;
        let same = self.d.p.sys_tables.kinds.req.is_for(rev);
        let k = &mut self.d.p.sys_tables.kinds;
        if !same {
            if k.table.take().is_some() {
                k.req.done(Ok(Vec::new()));
                return self.fail(tr("The document has changed; try again"));
            }
            return (k.req).done(Err(tr("The document has changed; try again").to_string()));
        }
        k.req.done(Ok(Vec::new()));
        if let Some((q, edits)) = k.table.take() {
            return self.types_done(edits, &q.failed(why));
        }
        let Some((q, sd)) = k.draft.take() else {
            return;
        };
        let note = q.failed(self.d.doc.truth_ref(), why);
        match self.apply_sys_doc(&sd, Vec::new()) {
            Ok(()) => self.d.p.sys_tables.kinds.note = Some(note),
            Err(e) => self.fail(e),
        }
    }

    /// 状態の表で替えた種類の換算が済んだ: 表の編集 edits をその上に当て、知らせ said を下の行に出す
    fn types_done(
        &mut self,
        edits: Vec<lensbench_gui_model::state_table::McEdit>,
        said: &lensbench_gui_model::state_table::TypesSaid,
    ) {
        if !self.run_mc_edits(edits) {
            return;
        }
        match said.bad {
            true => self.fail(said.text()),
            false => self.info(said.text()),
        }
    }

    fn apply_fit(&mut self, tag: &Tag, v: &serde_json::Value) -> Result<(), String> {
        use lensbench_gui_model::sys_fields::{use_waves, SysForm};
        use lensbench_project::doc_ops::DocOp;
        let bad = |e: serde_json::Error| e.to_string();
        let mut ops: Vec<DocOp> = serde_json::from_value(v["ops"].clone()).map_err(bad)?;
        if *tag != Tag::SourceWaves {
            return self.apply_doc_ops(&ops);
        }
        // 波長は欄に打ったのと同じ所（基本か、自分の値を使う状態）に書く。返事の操作からは合わせた印だけを使う
        ops.retain(
            |o| matches!(o, DocOp::SetProject { fields, .. } if fields.contains_key("fitted")),
        );
        let waves = serde_json::from_value(v["wavelengths"].clone()).map_err(bad)?;
        let primary = serde_json::from_value(v["primary"].clone()).map_err(bad)?;
        let mut sd = self.new_sys_doc();
        let mut f = SysForm::of_combo(&sd);
        use_waves(&mut f, waves, primary);
        f.apply_to(&mut sd);
        self.apply_sys_doc(&sd, ops)
    }

    /// 今の文書の、系の設定の窓の写し
    fn new_sys_doc(&self) -> lensbench_docedit::sys_doc::SysDoc {
        let v = self.d.doc.gui_view();
        lensbench_docedit::sys_doc::SysDoc::new(
            self.d.doc.truth_ref(),
            v.state.as_deref(),
            &v.sys_own,
        )
        .on_beam(v.beam.as_deref())
    }

    /// 文書の名前（プロジェクトの `name`。システムを作るファイル・レポートの名前になる）
    fn doc_name_ui(&mut self, ui: &mut Ui) {
        let mut name = self.d.doc.name().to_string();
        let r = ui.horizontal(|ui| {
            let lbl = ui.label(tr("Name"));
            let w = (ui.available_width() - 2.0 * ui.spacing().button_padding.x).clamp(60.0, 260.0);
            lensbench_gui_kit::widgets::word(ui, &mut name, |t| t.desired_width(w))
                .labelled_by(lbl.id)
        });
        if r.inner.changed() {
            let fields = serde_json::Map::from_iter([("name".to_string(), name.into())]);
            let op = lensbench_project::doc_ops::DocOp::SetProject { fields, rows: None };
            if let Err(e) = self.apply_doc_ops(&[op]) {
                self.fail(e);
            }
        }
    }

    /// 系の設定の窓を文書の写し（[`SysDoc`]）に描き、変えたら正との差を文書の操作で当てる。写しは文書の版が
    /// 進むまで持つ（条件の視野の打ちかけの面は、読めるまで写しの下書きにだけある）
    ///
    /// [`SysDoc`]: lensbench_docedit::sys_doc::SysDoc
    fn sysset_doc_ui(&mut self, ui: &mut Ui) {
        let rev = self.d.doc.rev;
        let mut sd = match self.d.p.sys_doc.take() {
            Some((r, sd)) if r == rev => sd,
            old => {
                let mut sd = self.new_sys_doc();
                // 打ちかけ（読めない）の視野の条件は作り直しても残す
                if let Some((_, o)) = old.filter(|(_, o)| o.field_solve.spec().is_err()) {
                    sd.field_solve = o.field_solve;
                }
                sd
            }
        };
        sd.front_inside = self.d.doc.view().inside_gap(crate::combo::STOP_GAP);
        let before = sd.clone();
        let cats = &self.folders.agf;
        let (sys, doc) = (&self.d.core.sys, &self.d.core.doc);
        let faces = || super::lens_data_ui::sys_faces(sys, doc);
        let tables = &mut self.d.p.sys_tables;
        let info = self.d.core.sys.info.as_ref();
        tables.waves.defocus = info.and_then(lensbench_gui_model::key_numbers::defocus);
        tables.field_kind.by = info
            .map(lensbench_gui_model::sys_fields::KindValues::of)
            .unwrap_or_default();
        // 右の設定の中（設定の欄がまとめて送る）
        crate::sysset::ui(ui, &mut sd, cats, &faces, tables);
        if std::mem::take(&mut tables.waves.focus) {
            let how = lensbench_gui_model::refocus::Refocus::Asked;
            self.msgs.push(Msg::FocusImage(how));
        }
        if let Some(left) = self.d.p.sys_tables.kinds.remove.take() {
            let op = lensbench_gui_model::sys_fields::remove_left(self.d.doc.truth_ref(), &left);
            if let Err(e) = self.apply_doc_ops(&[op]) {
                self.fail(e);
            }
            return;
        }
        if sd == before {
            self.d.p.sys_doc = Some((rev, sd));
            return;
        }
        // 種類の変更は、ほかの状態と動きの表の値も換算する（待っている間の次の変更は取らない）
        if let Some(q) = self.type_request(&before, &sd) {
            let k = &mut self.d.p.sys_tables.kinds;
            if !k.req.busy {
                k.ask(q, sd, rev);
            }
            self.d.p.sys_doc = Some((rev, before));
            return;
        }
        let r = self.apply_sys_doc(&sd, Vec::new());
        match r {
            // 当てたら版が進むので、次の画面で正から作り直す（下書きは残る）
            Ok(()) => {
                sd.settle_rows();
                self.d.p.sys_doc = Some((self.d.doc.rev, sd));
            }
            Err(e) => self.fail(e),
        }
    }

    /// 写しを was から now に変えたのが、serve に頼む種類の変更なら、その頼み
    fn type_request(
        &self,
        was: &lensbench_docedit::sys_doc::SysDoc,
        now: &lensbench_docedit::sys_doc::SysDoc,
    ) -> Option<lensbench_gui_model::sys_fields::TypeRequest> {
        use lensbench_docedit::sys_parts::SysParts;
        use lensbench_gui_model::sys_fields::{type_request, SysForm};
        let own = was.state.as_deref().filter(|n| was.state_has_sys(n));
        // 状態の値を変えているときは、その状態の値を当てた写しどうしで比べる
        let form = |d: &lensbench_docedit::sys_doc::SysDoc| {
            let mut d = d.clone();
            if let Some(s) = own.and_then(|n| d.state_snap(n)) {
                d.apply_snap(&s);
            }
            SysForm::of_combo(&d)
        };
        type_request(self.d.doc.truth_ref(), own, &form(was), &form(now))
    }

    /// 系の設定の窓の下書き sd を当てる: 系の値と状態の系の値は正との差の文書の操作で、この状態だけの値を使う
    /// 状態は見え方で。more は一緒に当てる操作
    pub(super) fn apply_sys_doc(
        &mut self,
        sd: &lensbench_docedit::sys_doc::SysDoc,
        more: Vec<lensbench_project::doc_ops::DocOp>,
    ) -> Result<(), String> {
        let t = self.d.doc.truth_ref();
        let mut v = self.d.doc.gui_view().clone();
        let own = |n: &&str| v.sys_own.contains(*n) || sd.state_has_sys(n);
        let mut ops = sd.change(t, sd.state.as_deref().filter(own))?;
        ops.extend(more);
        v.sys_own.clone_from(&sd.sys_own);
        self.apply_doc_view(&ops, v)
    }

    /// 組合せの窓を当てる: 要素の欄の下書き elem は文書の操作で（[`Core::apply_elem`]）、図・キー・並びの編集
    /// （[`crate::combo::View::edits`]）も文書の操作で（[`Core::apply_fig`]）。窓は組合せを読むだけ
    pub(super) fn apply_window(&mut self, elem: Option<crate::combo::ElemChange>) {
        if let Some(ch) = elem {
            self.apply_elem(ch);
        }
        if let Some((k, r)) = self.d.p.combo_view.mech_drop.take() {
            self.add_part(lensbench_docedit::selection::Place::After(k), &r);
        }
        for a in std::mem::take(&mut self.d.p.combo_view.edits) {
            self.apply_fig(a);
        }
    }

    /// 図・キーの編集を当てる: 文書の操作で、ロックは見え方で
    pub(super) fn apply_fig(&mut self, a: crate::combo::FigAct) {
        use lensbench_docedit::elem::Block;
        use lensbench_docedit::fig_edit::{fig_ops_of, new_id, FigEdit};
        let cant = || tr("This value cannot be changed here").to_string();
        // 動きの位置が決めている群の移動は、文書を変えても効かない
        if let crate::combo::FigAct::Bar(lensbench_docedit::bar_edit::BarEdit::GroupShift {
            group,
            ..
        }) = &a
        {
            if self.d.pos.at.moved(&format!("{group}.shift")).is_some() {
                return self.fail(lensbench_gui_model::position::moved_reason());
            }
        }
        let e = match a {
            crate::combo::FigAct::Lock(k) => {
                let Some(id) = self.d.doc.view().ids().get(k).cloned() else {
                    return;
                };
                let mut v = self.d.doc.gui_view().clone();
                let (l, p) = (v.is_locked(&id), v.place_locked(&id));
                v.set_lock(&id, !l, p);
                self.apply_doc_view(&[], v)
            }
            crate::combo::FigAct::Doc(r) => r.and_then(|ops| {
                if ops.is_empty() {
                    Ok(())
                } else {
                    self.apply_doc_ops(&ops)
                }
            }),
            // 当てる先が無い（BS が無い）編集は断る
            crate::combo::FigAct::Port(e) => {
                lensbench_docedit::port_edit::port_ops(self.d.doc.truth_ref(), &e)
                    .ok_or_else(cant)
                    .and_then(|ops| {
                        let gone =
                            lensbench_docedit::port_edit::lost_elems(self.d.doc.truth_ref(), &e);
                        self.apply_doc_ops(&ops?)?;
                        // Web 版の別の窓は文書を当てず、元のタブへ送る（知らせはこの窓に出す）
                        if !gone.is_empty() && self.d.popup_doc.copies.follower {
                            self.info(lensbench_gui_model::run_set::sets::lost_elems(&gone));
                        } else {
                            self.d.doc.lost.extend(gone);
                        }
                        Ok(())
                    })
            }
            crate::combo::FigAct::State(st) => {
                let mut v = self.d.doc.gui_view().clone();
                v.set_state(st);
                self.apply_doc_view(&[], v)
            }
            crate::combo::FigAct::Beam(n) => {
                let mut v = self.d.doc.gui_view().clone();
                v.set_beam(self.d.doc.truth_ref(), &n);
                self.apply_doc_view(&[], v)
            }
            crate::combo::FigAct::Bar(e) => {
                use lensbench_docedit::bar_edit::bar_ops;
                // 経路を変えたら、選んでいた要素を新しい経路の中で探し直す（無ければ外す）
                // 経路を変えても選択は id のまま（新しい経路に無ければ描く前に外れる）
                let ops = bar_ops(self.d.doc.truth_ref(), &e);
                self.apply_doc_ops(&ops)
            }
            crate::combo::FigAct::Edit(mut e) => {
                if let FigEdit::Reverse { k, faces } = &mut e {
                    *faces = self.face_coefs(*k);
                }
                let t = self.d.doc.truth();
                let st = self.d.doc.gui_view().state.clone();
                // 足した・入れ替えた要素は、当てた後に id で選び直す
                let sel = match &e {
                    FigEdit::Insert { pick, .. } => Some(new_id(&t, pick)),
                    FigEdit::MakeStop => Some(new_id(
                        &t,
                        &Block::new(lensbench_docedit::elem::ElemKind::Stop),
                    )),
                    FigEdit::Swap { k, .. } => self.d.doc.view().ids().get(*k).cloned(),
                    _ => None,
                };
                // カタログの玉を足したら中身をロックする（見え方）
                let locks: Vec<String> = match &e {
                    FigEdit::Insert { lock: true, .. } => sel.iter().cloned().collect(),
                    _ => Vec::new(),
                };
                let v = self.d.doc.gui_view().locking(&locks);
                // 当てる先が無い（行が無い・間隔の無い所）編集は断る
                let r = fig_ops_of(&t, &v.on_path(&t), st.as_deref(), &e)
                    .ok_or_else(cant)
                    .and_then(|ops| ops.and_then(|ops| self.apply_doc_view(&ops, v)));
                if let (Ok(()), Some(id)) = (&r, sel) {
                    self.select_id(id);
                }
                r
            }
        };
        if let Err(e) = e {
            self.fail(format!("{}: {e}", tr("The change could not be applied")));
        }
    }

    /// 図・木に落としたカタログの行 r を、所 at に足す
    pub(super) fn add_part(
        &mut self,
        at: lensbench_docedit::selection::Place,
        r: &lensbench_gui_model::catalog::LensRow,
    ) {
        let e = self
            .d
            .doc
            .target()
            .add_row_at(at, r, &self.browser.list.lenses);
        self.apply_cat(e);
    }

    /// カタログのパネルの編集を当てる（[`lensbench_gui_model::catalog::Target::ops`] の操作を 1 回で、元に戻すの段も 1 つ）。
    /// 足した要素は id で選ぶ
    pub(super) fn apply_cat(&mut self, e: lensbench_gui_model::catalog::CatEdit) {
        use lensbench_gui_model::{catalog::CatEdit, refocus::gap_before_added};
        // 足した・差し替えた機構部品
        let new_mech = match &e {
            CatEdit::Mech(_, name) => Some(name.clone()),
            _ => None,
        };
        let waits = self.d.doc.refocus.is_some() || self.d.doc.focusing.is_some();
        let before = self.d.doc.view();
        let truth = self.d.doc.truth();
        let on = self.d.doc.gui_view().on_path(&truth);
        let r = self.d.doc.target().ops(&e).and_then(|(ops, sel, locks)| {
            let v = self.d.doc.gui_view().locking(&locks);
            self.apply_doc_view(&ops, v)?;
            // 右の設定にその欄を出す。要素の選びは残す（続けて足すと同じ要素に置く）
            if let Some(n) = &new_mech {
                self.d.p.sel.set_mech(Some(n));
            }
            if let Some(id) = sel {
                self.select_id(id);
            }
            Ok(())
        });
        match r {
            Ok(()) => {
                if let CatEdit::Fig { refocus: true, .. } = e {
                    self.d.doc.refocus = Some(lensbench_gui_model::refocus::Refocus::Added);
                    // 続けて足したときは、最初に足す前の間隔
                    if !waits {
                        self.d.doc.gap_was = gap_before_added(&on, &before, &self.d.doc.view());
                    }
                }
            }
            Err(e) => self.fail(format!("{}: {e}", tr("The change could not be applied"))),
        }
    }

    /// 要素の欄で変えた下書き（前, 後）を当てる: 中身・状態の値・空気・群の道は文書の操作で、ロックは見え方で
    pub(super) fn apply_elem(&mut self, (before, mut after): crate::combo::ElemChange) {
        let k = (self.d.doc.view().ids().iter()).position(|x| *x == after.id);
        after.faces = k.and_then(|k| self.face_coefs(k));
        let t = self.d.doc.truth();
        let mut v = self.d.doc.gui_view().clone();
        let r = after.ops(&before, &t, v.state.as_deref()).and_then(|ops| {
            let id = &after.id;
            v.set_lock(id, after.locked, after.lock_place);
            self.apply_doc_view(&ops, v)
        });
        if let Err(e) = r {
            self.fail(format!("{}: {e}", tr("The change could not be applied")));
        }
    }

    /// 前に写した文書 m に戻す（今の正から m の正への差の操作と、m の見え方で）
    pub(super) fn back_to_doc(&mut self, m: lensbench_docedit::doc::Doc) -> Result<(), String> {
        let ops = lensbench_project::doc_ops::diff(self.d.doc.truth_ref(), &m.project)?;
        self.apply_doc_view(&ops, m.view)
    }

    /// 文書の操作 ops と見え方 v を当てる（どちらかが変わらなければその分は何もしない）
    pub(super) fn apply_doc_view(
        &mut self,
        ops: &[lensbench_project::doc_ops::DocOp],
        v: lensbench_docedit::gui_view::GuiView,
    ) -> Result<(), String> {
        let same = v == *self.d.doc.gui_view();
        if ops.is_empty() && same {
            return Ok(());
        }
        // Web 版の別の窓は操作と見え方を元のタブへ送る
        if self.d.popup_doc.copies.follower {
            self.msgs.push(Msg::Edit(super::edit::Edit {
                ops: ops.to_vec(),
                view: (!same).then_some(v),
            }));
            return Ok(());
        }
        self.d.doc.apply_ops(ops, Some(&v))
    }
}
