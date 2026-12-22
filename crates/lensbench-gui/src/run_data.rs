//! 実行（最適化・差し替え探索・ズーム軌跡・公差・熱の構成・非順次の追跡・迷光の PST・ゴースト・スクリプト）の、画面が持つ分: 結果の型と、パネルの操作。実行の状態と履歴は
//! 画面に依らない [`lensbench_docedit::runs`]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use lensbench_design::swap::SwapReply;
use lensbench_design::tolerance::ToleranceReport;
use lensbench_docedit::runs::{RunKind, Summary};
use lensbench_engine::session::views::{self, OptimizeView, ThermalView, ZoomView};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::optim_panel::{merit_unit, OptPanel};
use lensbench_gui_base::i18n::tr;

/// 文書の実行の履歴
pub(crate) type Runs = lensbench_docedit::runs::Runs<RunData>;
/// 1 回の実行
pub(crate) type Run = lensbench_docedit::runs::Run<RunData>;

/// 実行の結果（計算の側の型のまま）
#[derive(Clone, Debug)]
pub(crate) enum RunResult {
    Optimize(Arc<OptimizeView>),
    Swap(Arc<SwapReply>),
    Zoom(Arc<ZoomView>),
    Tolerance(Arc<ToleranceReport>),
    Thermal(Arc<ThermalView>),
    /// 解析の登録簿の解析（結果の JSON のまま）
    Analysis(Arc<Value>),
    /// スクリプトの出した物（流している間から持ち、出力のたびに増える）
    #[cfg(not(target_arch = "wasm32"))]
    Script(crate::scripts::Live),
}

impl RunResult {
    /// 種類 kind の結果の JSON を読む
    pub(crate) fn read(kind: RunKind, v: &Value) -> Result<RunResult, String> {
        Ok(match kind {
            RunKind::Optimize => RunResult::Optimize(Arc::new(views::read(v)?)),
            RunKind::Swap => RunResult::Swap(Arc::new(views::read(v)?)),
            RunKind::Zoom => RunResult::Zoom(Arc::new(views::read(v)?)),
            RunKind::Tolerance => RunResult::Tolerance(Arc::new(views::read(v)?)),
            RunKind::Thermal => RunResult::Thermal(Arc::new(views::read(v)?)),
            RunKind::Nsc | RunKind::Pst | RunKind::Ghost => {
                RunResult::Analysis(Arc::new(v.clone()))
            }
            RunKind::Script => return Err(tr("Scripts run only in the desktop app").into()),
        })
    }

    pub(crate) fn json(&self) -> Value {
        match self {
            RunResult::Optimize(r) => serde_json::to_value(&**r),
            RunResult::Swap(r) => serde_json::to_value(&**r),
            RunResult::Zoom(r) => serde_json::to_value(&**r),
            RunResult::Tolerance(r) => serde_json::to_value(&**r),
            RunResult::Thermal(r) => serde_json::to_value(&**r),
            RunResult::Analysis(r) => return (**r).clone(),
            #[cfg(not(target_arch = "wasm32"))]
            RunResult::Script(r) => return crate::scripts::lock(r).counts(),
        }
        .unwrap_or_default()
    }

    /// 途中で止めた結果か
    fn stopped(&self) -> bool {
        match self {
            RunResult::Optimize(r) => r.stop == "cancelled",
            RunResult::Swap(r) => r.cancelled == Some(true),
            RunResult::Tolerance(r) => r.cancelled,
            RunResult::Zoom(_) | RunResult::Thermal(_) | RunResult::Analysis(_) => false,
            // 止めたかは終わり方で分かる（[`crate::scripts::End`]）
            #[cfg(not(target_arch = "wasm32"))]
            RunResult::Script(_) => false,
        }
    }
}

/// 実行ごとに画面が持つもの（別の窓への写しには入れない）
#[derive(Clone, Debug)]
pub(crate) struct RunData {
    pub result: Option<RunResult>,
    /// 結果の世代（入れるたびに変わり、ほかの文書の実行とも重ならない。図を作り直す目安）
    pub gen: u64,
    /// 解析の結果の JSON の葉の数・スクリプトの出した値の数（ほかの種類は 0）
    pub leaves: usize,
    /// 評価関数の値の倍率と単位（最適化。ほかは単位なし）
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

/// 回した設定 params の評価関数の単位
fn unit_of(kind: RunKind, params: &Value) -> (f64, &'static str) {
    let mut p = OptPanel::new();
    match kind {
        RunKind::Optimize if p.set_params(params).is_ok() => merit_unit(&p),
        _ => (1.0, ""),
    }
}

impl RunData {
    /// 結果 r を入れる
    pub(crate) fn put(&mut self, kind: RunKind, params: &Value, r: RunResult) {
        static GEN: AtomicU64 = AtomicU64::new(1);
        self.unit = unit_of(kind, params);
        self.gen = GEN.fetch_add(1, Ordering::Relaxed);
        self.leaves = match &r {
            RunResult::Analysis(v) => leaves(v),
            #[cfg(not(target_arch = "wasm32"))]
            RunResult::Script(r) => crate::scripts::lock(r).size(),
            _ => 0,
        };
        self.result = Some(r);
    }
}

/// JSON の葉の数
pub(crate) fn leaves(v: &Value) -> usize {
    match v {
        Value::Array(a) => a.iter().map(leaves).sum(),
        Value::Object(m) => m.values().map(leaves).sum(),
        _ => 1,
    }
}

/// この版で回せる種類（画面に並べる順。スクリプトはアプリ版だけ）
pub(crate) fn kinds() -> impl Iterator<Item = RunKind> {
    (RunKind::ALL.into_iter())
        .filter(|k| *k != RunKind::Script || cfg!(not(target_arch = "wasm32")))
}

/// 終わった実行に入れるもの: 結果、要点、途中で止めたか
pub(crate) fn finished(run: &Run, r: RunResult) -> (RunData, Summary, bool) {
    let mut d = run.result.clone();
    let stopped = r.stopped();
    let json = r.json();
    d.put(run.kind, &run.params, r);
    let s = Summary::of(run.kind, &json, d.unit);
    (d, s, stopped)
}

/// 「実行」のパネルの操作（id は履歴の番号）
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RunAct {
    /// パネルを出して今の設定で回す（コマンドパレット）
    Open(RunKind),
    /// パネルに出ている種類を回す・回っていれば止める（F9）
    Toggle,
    /// 今の設定で回す
    Start(RunKind),
    /// 系を変えずに評価関数と項の値だけ求める（最適化）
    Evaluate,
    /// 組の数と候補だけ数える（差し替え探索）
    Count,
    /// 止める（そこまでの結果が出る）
    Stop(RunKind),
    /// 履歴の実行を見る
    Show(u64),
    /// 見ている実行と比べる（None はやめる）
    Compare(Option<u64>),
    /// 履歴から消す
    Remove(u64),
    /// 終わった実行を消す
    Clear,
    /// 結果を文書に反映する（row は差し替え探索の結果の行）
    Apply(u64, Option<usize>),
    /// 反映を戻す
    Revert(u64),
    /// 回したときの設定をパネルに戻す
    UseSettings(u64),
    /// 今の設定をファイルに保存する・読む
    Save(RunKind),
    Load(RunKind),
    /// 結果の JSON・試行ごとの補償子の CSV を保存する（公差）
    SaveResult(u64),
    SaveCsv(u64),
    /// 結果の系を .zmx に書き出す（熱の構成）
    Export(u64),
    /// 同じ設定の解析のカードをボードに足す（非順次・迷光・ゴースト）
    Board(u64),
    /// フォルダに書いた実行の束を開いて履歴に足す（スクリプト）
    OpenBundle(std::path::PathBuf),
    /// 流しているスクリプトを、始めた文書のタブのカードで見る
    ShowScript,
}

impl RunAct {
    /// 文書も実行も変えない操作か（Web 版の別の窓は自分の写しでする）
    pub(crate) fn local(&self) -> bool {
        matches!(
            self,
            RunAct::Save(_) | RunAct::Load(_) | RunAct::SaveResult(_) | RunAct::SaveCsv(_)
        )
    }
}
