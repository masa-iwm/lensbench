//! 1 つの文書の芯（[`DocCore`]）: 文書（正・見え方と、版ごとに覚える行 [`ComboDoc`]）・所在（[`DocLoc`]）・組んだ系の写し
//! （[`SysCopy`]）・元に戻す段（[`ComboHist`]・[`ServeHist`]）・解析のカードの結果（[`CardRes`]）。見比べて
//! 決めること（組んだ文書のままか、面の表の行が今の文書のものか、待たせた値をどの面に当てるか、組めなかった変更をどこへ
//! 戻すか、次にどの段を戻すか、どのカードをいつ計算し直すか）はここに置く。
//!
//! 計算は回さない。画面は、読み込みを頼む（[`DocCore::begin_load`]）・返事を受けた（[`DocCore::end_load`]・
//! [`DocCore::put_surfaces`]）を知らせ、答えのとおりに頼み・描く

mod back;
mod card_res;
mod cards;
mod held;
mod key;
mod load;
mod loc;
mod steps;
mod sys;
mod turn;

pub use back::{PasteRest, RowEdit, RowEdits, TakeBack};
pub use card_res::{Answer, CardRes, CmpRes};
pub use cards::{Card, Rerun, Round};
pub use held::{Held, ReadFace};
pub use key::{norm, norm_serialized, DocKey};
pub use load::{LoadPlan, PassedStep, StepsAs};
pub use loc::DocLoc;
pub use steps::{nothing_text, undone_text, Left, Moved, Next, Say};
pub use sys::{GapBase, Loading, SysCopy};

use std::collections::HashMap;
use std::path::Path;

use lensbench_docedit::doc::Doc;
use lensbench_docedit::face_edit::FaceWrite;
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::{Map, Value};

use crate::combo_doc::ComboDoc;
use crate::lens_data::{self, Row, Unit};
use crate::pace::DocTiming;
use crate::undo::{ComboHist, ServeHist};

/// 1 つの文書の芯
#[derive(Default)]
pub struct DocCore {
    /// 組合せ（画面が持つ文書）と、カタログから足す位置
    pub doc: ComboDoc,
    /// 文書の所在（開いた系のファイル・保存先・最後に作った組合せ）
    pub loc: DocLoc,
    /// serve の系の写し（概要・面の表など）
    pub sys: SysCopy,
    /// 文書の元に戻す・やり直す段（まだ serve に積んでいない段と、serve の段より前の段）
    pub combo_hist: ComboHist,
    /// serve の元に戻す段（文書の段は serve の 1 本。返事の history の写し）
    pub serve_hist: ServeHist,
    /// 頼んだ元に戻す・やり直す（back, 段の数）。前の組み直しを読み終えてから当てる（[`DocCore::send_undo`]）
    pub pending_undo: Option<(bool, usize)>,
    /// serve に送って返事を待っている元に戻す・やり直すと、その段の数（[`DocCore::undo_sent`]）
    sent_undo: Option<(bool, usize)>,
    /// その段の先の文書（[`ComboHist::end_of`]）
    undo_end: Option<Doc>,
    /// 次に文書が変わるのは、元に戻す・やり直す（名前を付いて行かせるとき、前の名前に戻す）
    pub name_undone: bool,
    /// 書いた文書の読み込みを、前の返事が来るまで待たせている（[`DocCore::reads_now`]）
    load_stale: bool,
    /// 系を変える要求（読込・値の変更・編集・元に戻す）の返事を受け取った回数（結果が今の系の物か）
    pub sys_gen: u64,
    /// 解析のカードの結果（カードの番号ごと）
    pub results: HashMap<u64, CardRes>,
    /// 計算し直すのを待っているカード
    waiting: cards::Waiting,
    /// 計測と、操作中に先に回した軽い解析
    tm: DocTiming,
    /// 前の画面の要素・状態・面の上書きの数（[`DocCore::lost_text`]）
    census: Option<[usize; 3]>,
}

impl DocCore {
    /// 今の文書が、最後に系を作った文書のままか
    pub fn is_built(&self) -> bool {
        self.loc.built_combo.same(&self.doc)
    }

    /// 今の文書が serve の場の組合せ（読み込んだ系が組合せのファイル）
    pub fn serve_doc(&self) -> bool {
        self.loc.combo_path.is_some() && self.loc.file == self.loc.combo_path
    }

    /// 開いた・保存したファイルが無く、新しい文書のまま（保存する物が無い）。ファイルのある文書は、既定の値に戻しただけでも
    /// 保存できる
    pub fn untouched(&self) -> bool {
        self.loc.file.is_none() && self.loc.doc_path.is_none() && self.doc.is_new()
    }

    /// 組んだ文書から要素を全部消した（組合せでない系を開いているときの空の文書は違う）
    pub fn lost_all(&self) -> bool {
        let built = self.loc.built_combo.get();
        built.is_some_and(|m| !m.project.blocks.is_empty()) && self.doc.view().is_empty()
    }

    /// 文書に保存していない変更がある（unsaved は、文書のほかの物に保存していない変更があるか）
    pub fn dirty(&self, unsaved: bool) -> bool {
        let saved = &self.loc.saved_combo;
        lensbench_docedit::doc_save::dirty(
            unsaved,
            (!saved.is_none()).then(|| saved.same_content(&self.doc)),
            || self.doc.is_new(),
        )
    }

    /// 面の表の返事を置く。先に [`DocCore::sync_names`] を呼ぶ
    pub fn put_surfaces(&mut self, rows: Vec<Row>, units: Vec<Unit>) {
        self.sys.put_units(units, self.doc.trail());
        self.sys.put_rows(rows);
        self.doc.sync();
        if self.rows_at_doc() {
            self.sys.typed.clear();
        }
    }

    /// 今の文書で名前が付け替わっていれば、面の表・面の範囲・待たせた値の名前も付け替え、付け替え（前の名前、今の名前）を
    /// 返す（面は変わらないので、組み直しを待たずに同じ物を指す。前の名前のままだと、その名前を継いだほかの物に当たる）
    pub fn sync_names(&mut self) -> Vec<(String, String)> {
        let steps = self.sys.named.to(self.doc.trail());
        if !steps.is_empty() {
            self.sys.rename(&steps);
        }
        self.sys.named = self.doc.trail().clone();
        steps
    }

    /// 面の表の行の番号・厚みを、今の文書への書き込みに使えるか。行は最後に組んだ文書のもので、組み直しが終わるまでは
    /// 今の文書より古い。その間に進んだのが面の表の変更だけなら使える。要素の面の範囲は行より 1 つ前の返事で新しくなるので、
    /// 行を待っている間は、その読んだ文書も今の文書に合うこと（範囲と行が別の並びの物だと、番号が違う要素に当たる）
    pub fn rows_current(&self) -> bool {
        let sys = &self.sys;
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
    fn is_now(&self, mark: &Doc, rev: Option<u64>) -> bool {
        let (doc, revs) = (&self.doc, self.sys.row_revs);
        let linked =
            rev.is_some_and(|r| r == doc.rev || (revs.0 <= r && r <= revs.1 && revs.1 == doc.rev));
        mark.view.shown() == doc.gui_view().shown() && (linked || *mark.project == *doc.truth_ref())
    }

    /// 今の文書を組めず、結果が最後に組めた系の物のままか（直して組み直せるまで）
    pub fn behind(&self) -> bool {
        self.sys.build_failed.is_some() && !self.rows_current()
    }

    /// 行が今の文書のものでない間（[`DocCore::rows_current`]）の、行の番号・値から文書を書く操作を断る理由。waiting は、
    /// 待てば行が今の文書のものになるか
    pub fn rows_refusal(&self, waiting: bool) -> String {
        match &self.sys.build_failed {
            // 待っても行は新しくならない
            Some(why) if !waiting => trf(
                "The system can't be built, so the table can't be edited. Undo the last change (Ctrl+Z) or correct it in the properties: {}",
                &[why],
            ),
            _ => tr("The system is being rebuilt. Try again when it is done").into(),
        }
    }

    /// 場の文書 p（プロジェクトの JSON）の写し（見え方は前にその文書を組んだときのもの、無ければ今のもの）。work は相対
    /// パスの元。文書が無い・組合せで書けない・changed で最後に組んだ文書と同じなら None
    pub fn mark_of(&self, p: &Value, work: &Path, changed: bool) -> Option<Doc> {
        if p.is_null() {
            return None;
        }
        let k = norm(p);
        if changed && k == self.loc.built_key && self.loc.built.is_some() {
            return None;
        }
        // 前に組んだ文書なら、そのときの見え方
        let made = self.loc.made(k.as_ref());
        let now = || (self.doc.gui_view().clone(), self.doc.trail().clone());
        let (view, trail) = made.cloned().unwrap_or_else(now);
        // 開くのと同じく、id を付けた文書にする
        let truth = lensbench_docedit::doc_open::open(p, work).ok()?;
        Some(Doc {
            trail,
            ..Doc::of(truth.into(), view)
        })
    }

    /// 場の文書 m を今の文書にする: 正との差を操作にして当てる（見え方は今のまま）。操作にできなければ、m をそのまま置く
    pub fn adopt(&mut self, m: Doc) -> Result<(), String> {
        let ops = lensbench_project::doc_ops::diff(self.doc.truth_ref(), &m.project).ok();
        // 差の操作は行の動きを書かないので、前後の値から
        let rows = lensbench_project::row_refs::moves_between(self.doc.truth_ref(), &m.project);
        let done = match ops {
            Some(ops) => ops.is_empty() || self.doc.apply_ops(&ops, None).is_ok(),
            None => false,
        };
        if done {
            self.doc.set_trail(m.trail);
        } else {
            self.doc.put_mark(m)?;
        }
        (self.doc.renames).extend(lensbench_docedit::doc::moved_rows(rows));
        Ok(())
    }

    /// 続けて打つ値をまとめる: 前の値は、始めの行（今の表に出ている行）から読む
    pub fn typed_batch(&mut self, on: bool) {
        let base = on.then(|| {
            let rows = self.rows_now();
            rows.unwrap_or_else(|| self.sys.ld_rows.clone())
        });
        self.sys.typed.batch(base);
    }

    /// 面 j の行で打つ値 fields のうち、前の値も覚える列とその前の値（今の表に出ている値）
    pub fn typed_before(&mut self, j: usize, fields: &Map<String, Value>) -> Vec<(String, Value)> {
        let now = match self.sys.typed.base() {
            Some(_) => None,
            None => self.rows_now(),
        };
        let sys = &self.sys;
        let rows = now.as_deref().or(sys.typed.base());
        let row = rows.unwrap_or(&sys.ld_rows).get(j);
        row.map_or_else(Vec::new, |r| lens_data::typed_before(r, fields))
    }

    /// 面 j の行の値（列・値・文書での当て先）を覚える。ids は要素の id（経路に沿った並び）と面の数
    pub fn typed(
        &mut self,
        j: usize,
        ids: (&[String], &[usize]),
        cells: Vec<(String, Value, Vec<FaceWrite>)>,
    ) {
        let rows = self.sys.ld_rows.len();
        self.sys.typed.push(j, ids, rows, cells);
    }

    /// 面の表に出す行: 行がまだ追いついていない値を重ねたもの。重ねる値が無ければ None（行のまま）
    pub fn rows_now(&mut self) -> Option<Vec<Row>> {
        if self.sys.typed.is_empty() {
            return None;
        }
        self.doc.sync();
        let (doc, sys) = (&self.doc, &mut self.sys);
        let ids = || doc.view().span_ids();
        let truth = doc.truth_ref();
        sys.typed
            .over(&sys.ld_rows, doc.rev, truth, doc.gui_view(), ids)
    }
}
