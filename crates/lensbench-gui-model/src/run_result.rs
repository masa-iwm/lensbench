//! 実行 1 回の、画面が持つ分: 結果（計算の側の型のまま）と、結果から決まる単位・大きさ。実行の状態と履歴は
//! [`lensbench_docedit::runs`]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use lensbench_design::swap::SwapReply;
use lensbench_design::tolerance::ToleranceReport;
use lensbench_design::views::{OptimizeView, ThermalView, ZoomView};
use lensbench_docedit::runs::{RunKind, Summary};
use lensbench_gui_base::i18n::tr;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::results::leaves;
use crate::run_set::opt::{merit_unit, OptSet};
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
    Tolerance(Arc<ToleranceReport>),
    Thermal(Arc<ThermalView>),
    /// 解析の登録簿の解析（結果の JSON のまま）
    Analysis(Arc<Value>),
    /// スクリプトの出した物（流している間から持ち、出力のたびに増える）
    #[cfg(not(target_arch = "wasm32"))]
    Script(Live),
}

impl RunResult {
    /// 種類 kind の結果の JSON を読む
    pub fn read(kind: RunKind, v: &Value) -> Result<RunResult, String> {
        Ok(match kind {
            RunKind::Optimize => RunResult::Optimize(Arc::new(read(v)?)),
            RunKind::Swap => RunResult::Swap(Arc::new(read(v)?)),
            RunKind::Zoom => RunResult::Zoom(Arc::new(read(v)?)),
            RunKind::Tolerance => RunResult::Tolerance(Arc::new(read(v)?)),
            RunKind::Thermal => RunResult::Thermal(Arc::new(read(v)?)),
            RunKind::Nsc | RunKind::Pst | RunKind::Ghost => {
                RunResult::Analysis(Arc::new(v.clone()))
            }
            RunKind::Script => return Err(tr("Scripts run only in the desktop app").into()),
        })
    }

    pub fn json(&self) -> Value {
        match self {
            RunResult::Optimize(r) => serde_json::to_value(&**r),
            RunResult::Swap(r) => serde_json::to_value(&**r),
            RunResult::Zoom(r) => serde_json::to_value(&**r),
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
    fn stopped(&self) -> bool {
        match self {
            RunResult::Optimize(r) => r.stop == "cancelled",
            RunResult::Swap(r) => r.cancelled == Some(true),
            RunResult::Tolerance(r) => r.cancelled,
            RunResult::Zoom(_) | RunResult::Thermal(_) | RunResult::Analysis(_) => false,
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
    let mut p = OptSet::new();
    match kind {
        RunKind::Optimize if p.set_params(params).is_ok() => merit_unit(&p),
        _ => (1.0, ""),
    }
}

impl RunData {
    /// 結果 r を入れる
    pub fn put(&mut self, kind: RunKind, params: &Value, r: RunResult) {
        static GEN: AtomicU64 = AtomicU64::new(1);
        self.unit = unit_of(kind, params);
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
    let json = r.json();
    d.put(run.kind, &run.params, r);
    let s = Summary::of(run.kind, &json, d.unit);
    (d, s, stopped)
}

/// JSON を結果の型に読む
fn read<T: DeserializeOwned>(v: &Value) -> Result<T, String> {
    T::deserialize(v).map_err(|e| e.to_string())
}
