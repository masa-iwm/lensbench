//! 実行 1 回の、画面が持つ分: 結果（計算の側の型のまま）と、結果から決まる単位・大きさ。実行の状態と履歴は
//! [`lensbench_docedit::runs`]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use lensbench_design::swap::SwapReply;
use lensbench_design::tolerance::ToleranceReport;
use lensbench_design::views::{FocusView, OptimizeView, ThermalView, ZoomView};
use lensbench_docedit::runs::{RunKind, Summary};
use lensbench_gui_base::i18n::{tr, trf};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::results::leaves;
use crate::run_set::opt::{image_unit_of, merit_unit, swap_unit, OptSet};
#[cfg(not(target_arch = "wasm32"))]
use crate::script::{lock, Live};

/// 文書の実行の履歴
pub type Runs = lensbench_docedit::runs::Runs<RunData>;
/// 1 回の実行
pub type Run = lensbench_docedit::runs::Run<RunData>;

/// 実行の結果（計算の側の型のまま）
#[derive(Clone, Debug)]
pub enum RunResult {
    Optimize(Arc<OptimizeView>),
    Swap(Arc<SwapReply>),
    Zoom(Arc<ZoomView>),
    FocusCurve(Arc<FocusView>),
    Tolerance(Arc<ToleranceReport>),
    Thermal(Arc<ThermalView>),
    /// 解析の登録簿の解析（結果の JSON のまま）
    Analysis(Arc<Value>),
    /// スクリプトの出した物（流している間から持ち、出力のたびに増える）
    #[cfg(not(target_arch = "wasm32"))]
    Script(Live),
}

impl RunResult {
    /// 差し替え探索で、組を数えただけの答え
    pub fn counted(&self) -> bool {
        matches!(self, RunResult::Swap(r) if r.results.is_none())
    }

    /// 種類 kind の結果の JSON を読む
    pub fn read(kind: RunKind, v: &Value) -> Result<RunResult, String> {
        Ok(match kind {
            RunKind::Optimize => RunResult::Optimize(Arc::new(read(v)?)),
            RunKind::Swap => RunResult::Swap(Arc::new(read(v)?)),
            RunKind::Zoom => RunResult::Zoom(Arc::new(read(v)?)),
            RunKind::FocusCurve => RunResult::FocusCurve(Arc::new(read(v)?)),
            RunKind::Tolerance => RunResult::Tolerance(Arc::new(read(v)?)),
            RunKind::Thermal => RunResult::Thermal(Arc::new(read(v)?)),
            RunKind::Nsc | RunKind::Pst | RunKind::Ghost => {
                RunResult::Analysis(Arc::new(v.clone()))
            }
            RunKind::Script => return Err(tr("Scripts run only in the desktop app").into()),
        })
    }

    /// スポットの大きさの単位（結果に付いていない種類は空）
    fn spot_unit(&self) -> &str {
        match self {
            RunResult::Optimize(r) => &r.spot_unit,
            RunResult::Swap(r) => &r.spot_unit,
            RunResult::Zoom(r) => &r.spot_unit,
            RunResult::FocusCurve(r) => &r.spot_unit,
            RunResult::Tolerance(r) => &r.spot_unit,
            _ => "",
        }
    }

    pub fn json(&self) -> Value {
        match self {
            RunResult::Optimize(r) => serde_json::to_value(&**r),
            RunResult::Swap(r) => serde_json::to_value(&**r),
            RunResult::Zoom(r) => serde_json::to_value(&**r),
            RunResult::FocusCurve(r) => serde_json::to_value(&**r),
            RunResult::Tolerance(r) => serde_json::to_value(&**r),
            RunResult::Thermal(r) => serde_json::to_value(&**r),
            RunResult::Analysis(r) => return (**r).clone(),
            #[cfg(not(target_arch = "wasm32"))]
            RunResult::Script(r) => return lock(r).counts(),
        }
        .unwrap_or_default()
    }

    /// 試行ごとの評価関数・補償子の CSV（公差だけ）
    pub fn compensators_csv(&self) -> Option<Result<String, String>> {
        let RunResult::Tolerance(_) = self else {
            return None;
        };
        let t = lensbench_design::tolerance::compensators_csv(&self.json());
        Some(t.map_err(String::from))
    }

    /// 途中で止めた結果か
    pub fn stopped(&self) -> bool {
        match self {
            RunResult::Optimize(r) => r.stop == "cancelled",
            RunResult::Swap(r) => r.cancelled == Some(true),
            RunResult::Tolerance(r) => r.cancelled,
            RunResult::Zoom(_)
            | RunResult::FocusCurve(_)
            | RunResult::Thermal(_)
            | RunResult::Analysis(_) => false,
            // 止めたかは、使う側がプロセスの終わり方で知る
            #[cfg(not(target_arch = "wasm32"))]
            RunResult::Script(_) => false,
        }
    }
}

/// 実行ごとに画面が持つもの（別の窓への写しには入れない）
#[derive(Clone, Debug)]
pub struct RunData {
    pub result: Option<RunResult>,
    /// 結果の世代（入れるたびに変わり、ほかの文書の実行とも重ならない。図を作り直す目安）
    pub gen: u64,
    /// 解析の結果の JSON の葉の数・スクリプトの出した値の数（ほかの種類は 0）
    pub leaves: usize,
    /// 評価関数の値の倍率と単位（最適化・差し替え探索・ズーム・フォーカスカーブ。ほかは単位なし）
    pub unit: (f64, &'static str),
    /// 始めたときのパネルの設定（「この設定を使う」で戻す）
    pub settings: Value,
    /// 始めた時刻
    pub started: web_time::Instant,
}

impl Default for RunData {
    fn default() -> Self {
        RunData {
            result: None,
            gen: 0,
            leaves: 0,
            unit: (1.0, ""),
            settings: Value::Null,
            started: web_time::Instant::now(),
        }
    }
}

/// 回した設定 params と結果 r の評価関数の単位
fn unit_of(kind: RunKind, params: &Value, r: &RunResult) -> (f64, &'static str) {
    let mut p = OptSet::new();
    let spot = r.spot_unit();
    match kind {
        RunKind::Optimize if p.set_params(params).is_ok() => merit_unit(&p, spot),
        RunKind::Swap => swap_unit(params, spot),
        RunKind::Zoom | RunKind::FocusCurve => image_unit_of(params, spot),
        _ => (1.0, ""),
    }
}

impl RunData {
    /// 結果 r を入れる
    pub fn put(&mut self, kind: RunKind, params: &Value, r: RunResult) {
        static GEN: AtomicU64 = AtomicU64::new(1);
        self.unit = unit_of(kind, params, &r);
        self.gen = GEN.fetch_add(1, Ordering::Relaxed);
        self.leaves = match &r {
            RunResult::Analysis(v) => leaves(v),
            #[cfg(not(target_arch = "wasm32"))]
            RunResult::Script(r) => lock(r).size(),
            _ => 0,
        };
        self.result = Some(r);
    }
}

/// 終わった実行に入れるもの: 結果、要点、途中で止めたか
pub fn finished(run: &Run, r: RunResult) -> (RunData, Summary, bool) {
    let mut d = run.result.clone();
    let stopped = r.stopped();
    let mut json = r.json();
    // 状態ごとの変数は同じ名前で並ぶので、状態の名前を付けて分ける
    if let RunResult::Optimize(o) = &r {
        json["names"] = crate::run_out::opt::var_labels(o, &run.params).into();
    }
    d.put(run.kind, &run.params, r);
    let s = Summary::of(run.kind, &json, d.unit);
    (d, s, stopped)
}

/// 実行 `k` が結果 `r`（読めなければ None）で終わったときの下の行の文（`ms` はかかった時間）
pub fn done_text(k: RunKind, ms: f64, r: Option<&RunResult>) -> String {
    let t = lensbench_core::text::fmt_num((ms * 10.0).round() / 10.0);
    if r.is_some_and(RunResult::stopped) {
        return trf(
            "{}: stopped partway. The result so far is kept ({} ms)",
            &[&tr(k.label()), &t],
        );
    }
    match k {
        RunKind::Swap if r.is_some_and(RunResult::counted) => {
            trf("{} done ({} ms)", &[&tr("Swap"), &t])
        }
        RunKind::Swap => trf("Lens swap done ({} ms)", &[&t]),
        RunKind::Optimize => trf("Optimization done ({} ms)", &[&t]),
        RunKind::Tolerance => trf("Tolerance done ({} ms)", &[&t]),
        RunKind::Zoom => trf("Zoom curves done ({} ms)", &[&t]),
        RunKind::FocusCurve => trf("Focus curve done ({} ms)", &[&t]),
        RunKind::Thermal => trf("Thermal states made ({} ms)", &[&t]),
        RunKind::Nsc | RunKind::Pst | RunKind::Ghost | RunKind::Script => {
            trf("{} done ({} ms)", &[&tr(k.label()), &t])
        }
    }
}

/// 履歴に残す解析の結果の、JSON の葉の数の合計（見ている実行のほかは、超えた分の古い結果から捨てる。面の多い系の
/// ゴーストの表は 1 回で 10 万行になる）
const MAX_LEAVES: usize = 2_000_000;

/// 履歴の解析・スクリプトの結果が多すぎれば、新しい順に [`MAX_LEAVES`] まで残して捨てる（見ている実行は残す）
pub fn trim(runs: &mut Runs) {
    let shown: Vec<u64> = (RunKind::ALL.into_iter())
        .filter_map(|k| Some(runs.shown(k)?.id))
        .collect();
    let mut sizes: Vec<(u64, usize)> = (runs.list().iter())
        .map(|r| (r.id, r.result.leaves))
        .collect();
    // 見ている実行を先に数える
    sizes.sort_by_key(|(id, _)| (!shown.contains(id), std::cmp::Reverse(*id)));
    let mut sum = 0;
    let gone: Vec<u64> = (sizes.into_iter())
        .filter(|(id, n)| {
            sum += n;
            sum > MAX_LEAVES && *n > 0 && !shown.contains(id)
        })
        .map(|x| x.0)
        .collect();
    for (id, d) in runs.results_mut() {
        if gone.contains(&id) {
            d.result = None;
            d.leaves = 0;
        }
    }
}

/// 結果が出ていて、まだ文書に入れていないか（入れるボタンがカードに 1 つの種類だけ。差し替え探索の組は表の行で入れる）
pub fn unapplied(r: &Run) -> bool {
    let whole = matches!(
        r.kind,
        RunKind::Optimize | RunKind::Zoom | RunKind::FocusCurve
    );
    // 前のシステムの結果は入れられないので、その断りだけを出す
    let now = r.outdated.is_none() && r.applied.is_none();
    whole && now && !r.running() && !r.check && r.result.result.is_some()
}

/// 終わったときに自動で文書に入れてよいか: 途中で止めていない最適化
pub fn applies_itself(r: &Run) -> bool {
    let done = r.state == lensbench_docedit::runs::RunState::Done;
    r.kind == RunKind::Optimize && done && unapplied(r)
}

/// 終わったが、一部が解けていないときの知らせ（履歴の行・カードの一番上に注意の色で出す）
pub fn incomplete(r: &Run) -> Option<String> {
    match &r.result.result {
        Some(RunResult::FocusCurve(f)) if f.skipped > 0 => {
            Some(trf("{} object distances not solved", &[&f.skipped]))
        }
        _ => None,
    }
}

/// 終わった実行の知らせ: 計算に使わなかったスライダーの位置と、解けなかった分
pub fn heads(r: &Run) -> impl Iterator<Item = String> + '_ {
    r.left_out.clone().into_iter().chain(incomplete(r))
}

/// [`unapplied`] の実行の結果の一番上に出す文
pub fn unapplied_text() -> &'static str {
    tr("Not applied yet: the system still has the values from before this run")
}

/// 「終わったら自動で適用」の設定の (名前, 説明)
pub fn auto_apply_label() -> (&'static str, &'static str) {
    (
        tr("Apply when finished"),
        tr("Puts the optimized values into the system as soon as an optimization finishes (Undo apply takes them back). A run stopped before the end is not applied"),
    )
}

/// 結果の無い終わった実行の理由（誤りのほか）
pub fn no_result(r: &Run) -> Option<&'static str> {
    use lensbench_docedit::runs::RunState;
    if r.result.result.is_some() {
        return None;
    }
    match r.state {
        RunState::Stopped => Some(tr("Stopped before the end, so there is no result")),
        RunState::Done if r.kind.is_analysis() || r.kind == RunKind::Script => Some(tr(
            "This result was dropped to save memory (run again with its settings)",
        )),
        _ => None,
    }
}

/// JSON を結果の型に読む
fn read<T: DeserializeOwned>(v: &Value) -> Result<T, String> {
    T::deserialize(v).map_err(|e| e.to_string())
}
