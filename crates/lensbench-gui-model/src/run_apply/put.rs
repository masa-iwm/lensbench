//! 実行の結果を文書に入れる入口: 入れてよいか（[`refusal`]）と、入れる物（[`plan`]）。文書に当てるのは使う側で、断る理由は
//! [`Runs::refuse`](lensbench_docedit::runs::Runs::refuse) でその実行に出し、当てた後は `applied` と `settle` で印を付ける

use lensbench_design::views::OptimizeView;
use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::runs::RunKind;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::Project;

use super::opt::{glass_writes, problem_states, result_glass_configs, GlassApply, GlassWrites};
use super::opt_states::state_values;
use super::{focus, locks, swap, zoom};
use crate::run_result::{Run, RunResult, Runs};
use crate::run_set::names::Sys;

/// 今の文書と見え方
#[derive(Clone, Copy)]
pub struct Now<'a> {
    pub truth: &'a Project,
    pub view: &'a GuiView,
}

/// 文書に入れる物
#[derive(Debug)]
pub enum Put {
    /// 最適化の値とガラス（今の系の面を読んで当てる）
    Values(Values),
    /// 決まった文書の操作
    Ops(Vec<DocOp>),
}

/// 入れる最適化の結果
#[derive(Debug)]
pub struct Values {
    /// 群の移動・間隔を、基本の値と状態の値に書く操作
    ops: Vec<DocOp>,
    /// 今の系を通して書く (名前, 要素の値)
    pub rest: Vec<(String, f64)>,
    glasses: Vec<GlassApply>,
    /// 問題の構成の状態（空は開いている系）
    states: Vec<String>,
    /// 置き換えたガラスを状態だけに書く
    glass_states_only: bool,
}

impl Values {
    /// 設定 `params` で回した結果 `r` を文書 `now` に入れる物。入れられなければ理由（一部だけは入れない）
    pub fn of(
        now: Now,
        r: &OptimizeView,
        params: &serde_json::Value,
        glass_states_only: bool,
    ) -> Result<Values, String> {
        let states = problem_states(params);
        let to = state_values(now.truth, r, &states, now.view.state.as_deref())?;
        let glasses = result_glass_configs(r, states.len());
        if to.is_empty() && glasses.is_empty() {
            return Err(trf(
                "None of the variables can be changed in the open state ({}), so nothing was applied. Open a state where their elements are part of the system and optimize again, or choose other variables",
                &[&now.view.state.as_deref().unwrap_or(tr("Base"))],
            ));
        }
        Ok(Values {
            ops: to.ops,
            rest: to.rest,
            glasses,
            states,
            glass_states_only,
        })
    }

    /// 先に文書 `now` に当てる物: 状態の値と置き換えたガラスの操作、面の材料。[`Self::rest`] はその後に当てる。`face` は系の
    /// 面の番号から、要素の id・要素の面の番号・面の数
    pub fn writes(
        &self,
        now: Now,
        face: &dyn Fn(usize) -> Option<(String, usize, usize)>,
    ) -> Result<GlassWrites, String> {
        let shown = now.view.state.as_deref();
        let (gs, only) = (&self.glasses, self.glass_states_only);
        let mut w = glass_writes(now.truth, gs, &self.states, shown, only, face)?;
        w.ops.extend(self.ops.iter().cloned());
        Ok(w)
    }
}

/// 種類 `k` の結果を入れるのに、今の文書から作った系の行が要るか（組み直しを待つ間は入れられない）
pub fn needs_rows(k: RunKind) -> bool {
    matches!(k, RunKind::Optimize | RunKind::Zoom)
}

/// 実行 `r` を始めた後に系が変わっていて、結果を今の文書に入れられない理由。`busy` は、頼んだ変更がまだ済んでいないか。反映を
/// 戻した後なら入れられる。差し替え探索の組は、続けて別の組を入れられるので [`plan`] が見る
pub fn refusal(r: &Run, now: Now, busy: bool) -> Option<&'static str> {
    let base = r.base.as_ref();
    let same = |k| base.is_some_and(|b| b.same_for(k, now.truth));
    let (same, why) = match r.kind {
        RunKind::Optimize => (
            base.is_some_and(|b| b.is(now.truth, now.view)),
            tr("The system changed after the optimization started, so the result was not applied (optimize again)"),
        ),
        // 状態に書くだけなので、見ている状態は問わない
        RunKind::Zoom => (
            same(r.kind),
            tr("The system changed after the zoom curves were solved, so the values were not applied (solve again)"),
        ),
        RunKind::FocusCurve => (
            same(r.kind),
            tr("The system changed after the focus curve was solved, so it was not applied (solve again)"),
        ),
        _ => return None,
    };
    (!same || busy).then_some(why)
}

/// 実行 `id` の結果（差し替え探索なら `row` 行目の組）を文書 `now` に入れる物。入れられなければ理由、入れる物の無い種類・組なら
/// None。`sys` は今の系の名前、`glass_states_only` は置き換えたガラスを状態だけに書く設定
pub fn plan(
    runs: &Runs,
    id: u64,
    row: Option<usize>,
    now: Now,
    sys: &Sys,
    glass_states_only: bool,
) -> Option<Result<Put, String>> {
    let run = runs.get(id)?;
    let result = run.result.result.as_ref()?;
    // 回した後にロックした
    if let Some(why) = locks::refusal(now, sys, run.kind, &run.params) {
        return Some(Err(why));
    }
    let ops = match result {
        RunResult::Optimize(r) => {
            let v = Values::of(now, r, &run.params, glass_states_only);
            return Some(v.map(Put::Values));
        }
        RunResult::Swap(r) => {
            let row = r.results.as_ref()?.get(row?)?;
            swap::apply_ops(runs, id, row, now.truth)
        }
        RunResult::Zoom(r) => zoom::apply_ops(now.truth, sys, r),
        RunResult::FocusCurve(r) => Ok(focus::apply_ops(now.truth, r)),
        _ => return None,
    };
    Some(ops.map(Put::Ops))
}

/// 適用のボタンの説明（文書に入れない種類・表の行から入れる差し替え探索は None）
pub fn tip(k: RunKind) -> Option<&'static str> {
    match k {
        RunKind::Optimize => Some(tr("Put the optimized values into the system")),
        RunKind::Zoom => Some(tr("Put the solved values into the states of the system")),
        RunKind::FocusCurve => Some(tr(
            "Put the curve into the document as its focus motion (replaces the one it has)",
        )),
        _ => None,
    }
}
