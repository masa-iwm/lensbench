//! serve の系の写し（文書モデルの 1 段目）。serve から読んだ結果で、GUI はこれを見て描く。
//! 書き換えるのは返事を受けたとき（[`Core::take`]）と、系を開き直す・新規にするときだけ

#[path = "paste_links.rs"]
pub(super) mod paste_links;
#[path = "row_edits.rs"]
mod row_edits;

use super::*;
use lensbench_docedit::trail::{follow, Trail};

/// serve の系の写し
#[derive(Default)]
pub(super) struct SysCopy {
    /// load の結果（系の概要）
    pub(super) summary: Option<Value>,
    /// info の結果
    pub(super) info: Option<Value>,
    /// パラメータの今の値
    pub(super) param_vals: HashMap<String, f64>,
    /// 面の表の行・玉と群・ブロック
    pub(super) ld_rows: Vec<lens_data::Row>,
    /// 行がまだ追いついていない、面の表で打った値
    pub(super) typed: crate::lens_data::TypedRows,
    pub(super) ld_units: Vec<lens_data::Unit>,
    pub(super) ld_blocks: Vec<lens_data::Block>,
    /// 組合せの要素のブロックの id と往路の面の範囲（load の `blocks`。要素の行の範囲）
    pub(super) elem_blocks: Vec<(String, Vec<[usize; 2]>)>,
    /// 同じブロックの復路の面の範囲（load の `blocks` の back。復路の行の値を往路の面へ書く）
    pub(super) elem_back: Vec<(String, Vec<[usize; 2]>)>,
    /// 光束の `turn` で玉の中で折り返しながらたどった面: [系の面, 要素の面の番号]（load の `blocks` の turned）
    pub(super) elem_turned: Vec<(String, Vec<[usize; 2]>)>,
    /// 文書と、その文書を組んだ面の表の行の厚み（最後にそろって分かったもの。行の厚みのうち空気の分を読む）。組合せから
    /// 組んだ系でなければ None で、今の文書と今の行から読む
    pub(super) gaps: Option<GapBase>,
    /// 頼んでいる読み込みの文書
    pub(super) loading: Loading,
    /// 読み込みの返事が来て、面の表の返事を待っている間の、読んだ文書
    pub(super) loaded: Loading,
    /// 行を組んだ文書から、面の表の変更だけで進んだ文書の版の範囲（最初, 最後）。この間は、行の並び・要素との対応・
    /// 空気のほかの分が変わらない（[`Core::rows_ready`]）
    pub(super) row_revs: (u64, u64),
    /// ソルブ・ピックアップなどを serve の write_back に頼んだときの文書の版
    pub(super) asked_back: Option<u64>,
    /// ズームカーブの設定の初めの値を頼んだときの文書の版
    pub(super) asked_zoom: Option<u64>,
    /// 状態から作る動きを頼んだときの文書の版
    pub(super) asked_motion: Option<u64>,
    /// 組み直しが終わるまで待たせている、面の表で打った値（[`super::held_rows`]）
    pub(super) held_rows: Vec<super::held_rows::Held>,
    /// 右の設定の面の欄に読んだ面
    pub(super) read_face: Option<super::held_rows::ReadFace>,
    /// 途中の、ソルブ・ピックアップつきの貼り付け（[`paste_links`]）
    pub(super) paste: Option<paste_links::Rest>,
    /// 面の表からの変更で、まだ組めていないもの（[`row_edits`]）
    pub(super) row_edits: Option<row_edits::RowEdits>,
    /// 面の範囲・ブロックの名前（[`SysCopy::elem_blocks`] など）が、どの付け替えまで済んだ文書のものか（[`Core::sync_names`]）
    pub(super) named: Trail,
    /// serve の系を組んだ文書の、名前の付け替えの跡（返事の名前はこの文書のもの）
    pub(super) built_named: Trail,
    /// 最後に頼んだ文書を組めなかった理由（組めたら消す）
    pub(super) build_failed: Option<String>,
    /// 当てられなかった理由と、そのときの文書（その文書の系を組み終わってから出し直す）
    pub(super) paste_refused: Option<(lensbench_docedit::doc::Doc, String)>,
    /// 選んだ機構部品の札に出す mech-check の結果: 頼んだときの系の世代と、結果（None は待っている）
    pub(super) mech_check: Option<(u64, Option<std::sync::Arc<Value>>)>,
    /// 文書の注意（[`super::notices_ui`]）
    pub(super) notices: super::notices_ui::Notices,
    /// 要素を全部消した文書に合わせて、画面を空にした（[`Core::show_emptied`]。元に戻したら組み直す）
    pub(super) emptied: bool,
    /// 同梱のカタログ（屈折率だけ）から取ったガラスの名前
    pub(super) builtin_glass: Vec<String>,
}

/// [`SysCopy::gaps`]
pub(super) struct GapBase {
    pub(super) mark: lensbench_docedit::doc::Doc,
    /// 文書の版
    pub(super) rev: Option<u64>,
    /// 面の表の行の厚み
    pub(super) t: Vec<f64>,
}

/// 読み込んだ中身がどの文書のものか
#[derive(Default)]
pub(super) enum Loading {
    /// 読み込みは無い、または前の文書のもの
    #[default]
    Unknown,
    /// 組合せの文書
    Combo(Box<lensbench_docedit::doc::Doc>, Option<u64>),
    /// 組合せでない系
    Other,
}

impl SysCopy {
    /// 組んだ系の要素のブロックの面の範囲
    pub(super) fn built(&self) -> lens_data::Built<'_> {
        lens_data::Built {
            fwd: &self.elem_blocks,
            back: &self.elem_back,
            turned: &self.elem_turned,
        }
    }

    /// 面の表の行を入れ替える。読み込みの後の最初の返事なら、読んだ文書と組にして覚える（文書だけ先に入れ替えると、
    /// 間に打った厚みの差が古い行から取られる）
    pub(super) fn put_rows(&mut self, rows: Vec<lens_data::Row>) {
        match std::mem::take(&mut self.loaded) {
            Loading::Unknown => {}
            Loading::Combo(mark, rev) => {
                self.gaps = Some(GapBase {
                    mark: *mark,
                    rev,
                    t: rows.iter().map(|r| r.t).collect(),
                });
            }
            Loading::Other => self.gaps = None,
        }
        self.ld_rows = rows;
    }

    /// mech-check の返事（誤りなら {"error": …}）を受ける
    pub(super) fn took_mech_check(&mut self, v: Value) {
        if let Some((_, r)) = &mut self.mech_check {
            *r = Some(std::sync::Arc::new(v));
        }
    }
}

impl SysCopy {
    /// 読み込んだ系（[`SysCopy::loaded`]）の面の範囲を置いた: 名前を、跡 `now` の今の文書のものにする
    pub(super) fn name_faces(&mut self, now: &Trail) {
        let mark = match &mut self.loaded {
            Loading::Combo(mark, _) => Some(mark),
            _ => None,
        };
        self.built_named = mark.as_ref().map_or(now, |m| &m.trail).clone();
        let steps = self.built_named.to(now);
        if let Some(m) = mark {
            if let Ok(d) = m.renamed(&steps) {
                **m = d;
            }
        }
        let faces = [&mut self.elem_blocks, &mut self.elem_back];
        (faces.into_iter().flatten()).for_each(|x| follow(&steps, &mut x.0));
        (self.elem_turned.iter_mut()).for_each(|x| follow(&steps, &mut x.0));
    }

    /// 面の表の返事のブロックを置く（名前は跡 `now` の今の文書のものに）
    pub(super) fn put_units(&mut self, mut units: Vec<lens_data::Unit>, now: &Trail) {
        let steps = self.built_named.to(now);
        units.iter_mut().for_each(|u| follow(&steps, &mut u.name));
        self.ld_blocks = lens_data::tree(&units);
        self.ld_units = units;
    }

    /// 文書の名前を `steps` で付け替えた: 系の写しの名前も同じに
    fn rename(&mut self, steps: &[(String, String)]) {
        let faces = [&mut self.elem_blocks, &mut self.elem_back];
        (faces.into_iter().flatten()).for_each(|x| follow(steps, &mut x.0));
        (self.elem_turned.iter_mut()).for_each(|x| follow(steps, &mut x.0));
        (self.ld_blocks.iter_mut()).for_each(|b| follow(steps, &mut b.name));
        (self.ld_units.iter_mut()).for_each(|u| follow(steps, &mut u.name));
        let marks = (self.gaps.iter_mut().map(|g| &mut g.mark))
            .chain(match &mut self.loaded {
                Loading::Combo(m, _) => Some(&mut **m),
                _ => None,
            })
            .chain(self.held_rows.iter_mut().filter_map(|h| h.rename(steps)))
            .chain(self.read_face.iter_mut().filter_map(|r| r.rename(steps)));
        for m in marks {
            if let Ok(d) = m.renamed(steps) {
                *m = d;
            }
        }
    }

    /// 文書の版が、面の表の変更で from から to に進んだ
    pub(super) fn row_step(&mut self, from: u64, to: u64) {
        if self.row_revs.1 == from {
            self.row_revs.1 = to;
        } else {
            self.row_revs = (from, to);
        }
    }
}

impl Core {
    /// 今の文書で名前が付け替わっていれば、面の表・面の範囲・待たせた値の名前も付け替える（面は変わらないので、組み直しを
    /// 待たずに同じ物を指す。前の名前のままだと、その名前を継いだほかの物に当たる）
    pub(super) fn sync_names(&mut self) {
        let (doc, sys) = (&self.d.doc, &mut self.d.sys);
        let steps = sys.named.to(doc.trail());
        if !steps.is_empty() {
            sys.rename(&steps);
            let pending = &mut self.d.p.states.pending;
            pending.iter_mut().for_each(|e| e.rename(&steps));
        }
        sys.named = doc.trail().clone();
    }

    /// 面の表の行の番号・厚みを、今の文書への書き込みに使えるか。行は最後に組んだ文書のもので、組み直しが終わるまでは
    /// 今の文書より古い。その間に進んだのが面の表の変更だけなら使える。要素の面の範囲は行より 1 つ前の返事で新しくなるので、
    /// 行を待っている間は、その読んだ文書も今の文書に合うこと（範囲と行が別の並びの物だと、番号が違う要素に当たる）
    pub(super) fn rows_current(&self) -> bool {
        let sys = &self.d.sys;
        let blocks = match &sys.loaded {
            Loading::Unknown => true,
            Loading::Combo(mark, rev) => sys.gaps.is_some() && self.is_now(mark, *rev),
            Loading::Other => sys.gaps.is_none(),
        };
        let rows = (sys.gaps.as_ref())
            .is_none_or(|g| g.t.len() == sys.ld_rows.len() && self.is_now(&g.mark, g.rev));
        blocks && rows
    }

    /// 組んだ文書 `mark`（版 `rev`）が今の文書と同じか、そこから面の表の変更だけで進んだか
    fn is_now(&self, mark: &lensbench_docedit::doc::Doc, rev: Option<u64>) -> bool {
        let (doc, revs) = (&self.d.doc, self.d.sys.row_revs);
        let linked =
            rev.is_some_and(|r| r == doc.rev || (revs.0 <= r && r <= revs.1 && revs.1 == doc.rev));
        mark.view.shown() == doc.gui_view().shown() && (linked || *mark.project == *doc.truth_ref())
    }

    /// 今の文書を組めず、結果が最後に組めた系の物のままか（直して組み直せるまで）
    pub(super) fn behind(&self) -> bool {
        self.d.sys.build_failed.is_some() && !self.rows_current()
    }

    /// 行の番号・値をもとに文書を書く前に呼ぶ: [`Core::rows_current`] でなければ断る
    pub(super) fn rows_ready(&mut self) -> Result<(), String> {
        self.d.doc.sync();
        if self.rows_current() {
            return Ok(());
        }
        let waiting = self.rebuilding();
        match &self.d.sys.build_failed {
            // 待っても行は新しくならない
            Some(why) if !waiting => Err(trf(
                "The system can't be built, so the table can't be edited. Undo the last change (Ctrl+Z) or correct it in the properties: {}",
                &[why],
            )),
            _ => Err(tr("The system is being rebuilt. Try again when it is done").into()),
        }
    }

    /// 待てば行が今の文書のものになるか（組み直しの途中か、これから組む）
    pub(super) fn rebuilding(&mut self) -> bool {
        let blocked = self.settings_problem().is_some();
        self.busy_core()
            || self.d.load_stale
            || !blocked && !self.d.loc.built_combo.same(&self.d.doc)
    }

    /// 面の操作 ops を serve の write_back に頼む（返事は [`Core::take_write_back`]）。serve の系が今の文書になってから
    /// 読むように、組んでいない変更があれば先に組む
    pub(super) fn ask_write_back(
        &mut self,
        ops: Vec<lensbench_project::edit_spec::EditOp>,
    ) -> Result<(), String> {
        self.d.doc.sync();
        // 前に頼んだ分を当てる前の文書から作った返事は、その分を消す
        if self.d.sys.asked_back.is_some() {
            return Err(
                tr("The previous edit is still being applied. Try again when it is done").into(),
            );
        }
        self.build_waiting()?;
        self.d.sys.asked_back = Some(self.d.doc.rev);
        self.call(Tag::WriteBack, Call::WriteBack { ops });
        Ok(())
    }

    /// 組んでいない変更があれば先に組む（この後に出す要求は今の文書の系で答える）。組み直しの途中なら断る
    fn build_waiting(&mut self) -> Result<(), String> {
        let built = self.d.loc.built_combo.same(&self.d.doc);
        if self.d.load_stale || (!built && self.busy_core()) {
            return Err(tr("The system is being rebuilt. Try again when it is done").into());
        }
        if !built {
            self.build_doc();
        }
        Ok(())
    }

    /// 今の文書の状態から動きを作るよう頼む（ask は [`lensbench_gui_model::run_apply::motion`] の頼み。返事は
    /// [`Core::take_motion`]）
    pub(super) fn ask_motion(&mut self, ask: serde_json::Value) {
        self.d.doc.sync();
        if let Err(e) = self.build_waiting() {
            return self.fail(e);
        }
        self.d.sys.asked_motion = Some(self.d.doc.rev);
        self.calc(Tag::MotionFromStates, ask);
    }

    /// できた動きを文書に入れる。待つ間に文書が変わっていれば、前の文書の状態から作った物なので入れない
    pub(super) fn take_motion(&mut self, v: &serde_json::Value) {
        self.d.doc.sync();
        if self.d.sys.asked_motion != Some(self.d.doc.rev) {
            return self.fail(tr("The document has changed; try again"));
        }
        let put = lensbench_gui_model::run_apply::motion::take(self.d.doc.truth_ref(), v)
            .and_then(|(ops, said)| self.apply_doc_ops(&ops).map(|()| said));
        match put {
            Ok(said) => self.info_built(said),
            Err(e) => self.fail(e),
        }
    }

    /// ズームカーブの設定の初めの値を、今の文書の状態から頼む（返事は [`Core::take_zoom_fill`]）
    pub(super) fn ask_zoom_fill(&mut self) {
        self.d.doc.sync();
        if let Err(e) = self.build_waiting() {
            return self.fail(e);
        }
        self.d.sys.asked_zoom = Some(self.d.doc.rev);
        self.calc(Tag::ZoomFromStates, serde_json::json!({}));
    }

    /// 頼んだ値を設定に入れる。待つ間に文書が変わっていれば、前の文書の値なので入れない
    pub(super) fn take_zoom_fill(&mut self, v: &serde_json::Value) {
        self.d.doc.sync();
        if self.d.sys.asked_zoom != Some(self.d.doc.rev) {
            return self.fail(tr("The document has changed; try again"));
        }
        let said = lensbench_gui_model::run_set::zoom::fill(&mut self.d.p.zoom, v);
        self.info(said);
    }

    /// 機構部品を選んでいる間、今の系の mech-check を（無ければ）頼み、結果を図の札へ渡す（[`crate::combo::mech::check`]）
    pub(super) fn mech_check_tick(&mut self, ctx: &egui::Context) {
        let want = crate::combo::mech::selected(ctx).is_some()
            && !self.d.doc.truth_ref().mechanics.is_empty()
            && self.d.sys.summary.is_some();
        if !want {
            return;
        }
        if self
            .d
            .sys
            .mech_check
            .as_ref()
            .is_none_or(|(g, _)| *g != self.d.sys_gen)
        {
            self.d.sys.mech_check = Some((self.d.sys_gen, None));
            self.calc(Tag::MechCheck, serde_json::json!({ "cmd": "mech-check" }));
        }
        let r = self.d.sys.mech_check.as_ref().and_then(|(_, r)| r.clone());
        crate::combo::mech::put_check(ctx, r);
    }
}
