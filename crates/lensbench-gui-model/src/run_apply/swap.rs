//! 差し替え探索の結果の組を文書に入れる

use lensbench_design::swap::SwapResult;
use lensbench_docedit::runs::Runs;
use lensbench_gui_base::i18n::tr;
use lensbench_project::doc_ops::{self, DocOp};
use lensbench_project::Project;

use crate::run_set::swap::insert_row_ops;

/// 実行 `id` を始めてから系が変わっていて、組を今の文書 `now` に入れられないか（[`apply_ops`] が断る。元に戻せば入れられる）
pub fn changed<R>(runs: &Runs<R>, id: u64, now: &Project) -> bool {
    // 別の窓の写しは始めた文書を持たないので、分からない
    let base = runs.get(id).and_then(|r| r.base.as_ref());
    base.is_some_and(|b| !b.same_system(now)) && runs.before_of(id, now).is_none()
}

/// 実行 `id` の組 `row` を今の文書 `now` に入れる操作。探索を始めたときと違う系には入れない。同じ実行の別の組を続けて
/// 入れるのは、入れた後に変えていなければ（入れる前の系から入れ直す）
pub fn apply_ops<R>(
    runs: &Runs<R>,
    id: u64,
    row: &SwapResult,
    now: &Project,
) -> Result<Vec<DocOp>, String> {
    let first = runs.before_of(id, now);
    let base = runs.get(id).and_then(|r| r.base.as_ref());
    if first.is_none() && !base.is_some_and(|b| b.same_system(now)) {
        return Err(tr("The system changed after the lens swap started, so the set was not put in (undo the changes, or search again)").into());
    }
    let on = first.as_deref().unwrap_or(now);
    // 置く先の空気が前のブロックで指せない形は断る
    let state = base.and_then(|b| b.state());
    let ops =
        insert_row_ops(on, row, state).ok_or_else(|| tr("This value cannot be changed here"))??;
    doc_ops::diff(now, &doc_ops::apply(on, &ops)?)
}
