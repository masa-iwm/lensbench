//! Web 版: 実行（最適化・差し替え探索・ズーム軌跡・公差・熱の構成）のパネルも、別の窓が写しを持って自分で描く。
//!
//! - 設定（パネルの表の行・欄の値）は窓と元のタブの間で写し合う（[`DocPanels::tool_sets`]）。窓で変えた設定は
//!   [`super::copy_panel::Fwd::Tool`] で元のタブへ送り、元のタブで変えた設定（設定のファイルの読み込みなど）は窓へ
//!   送る。受けたものは送り返さない
//! - 実行の履歴（[`ToolRun`]）は元のタブだけが変え、窓へ写す。「始める」「止める」「反映する」などの操作は窓から
//!   元のタブへ送り、計算は元のタブだけで回す（二重に回さない）
//! - 進み具合は 0.2 秒より細かくは送らない。結果は見ている実行の分を 1 回だけ送る（大きいことがある）

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use super::*;
use crate::run_data::{RunResult, Runs};
use std::collections::BTreeMap;

/// 進み具合だけが変わったときに送る間 [s]
const PROGRESS_EVERY: f64 = 0.2;

/// 実行のカード・表か（設定と履歴を写す）
pub(super) fn is_tool(kind: &Kind) -> bool {
    matches!(kind, Kind::Run(_) | Kind::RunTable(_))
}

/// 写す設定の中の、今の種類の鍵
const KIND: &str = "kind";

/// 写す設定の中の、公差の結果の図の見方の鍵
const TOL_VIEW: &str = "tol_view";

/// 進み具合（種類ごとの [`crate::worker::progress::run`] の値）
type ProgressAll = BTreeMap<RunKind, Value>;

/// 元のタブから窓へ写す実行
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct ToolRun {
    /// 履歴（[`Runs`]。結果は入れない）。変わったときだけ入れる
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runs: Option<Value>,
    /// 回っている実行の進み具合
    pub progress: ProgressAll,
    /// まだ送っていない結果（履歴の番号と [`RunResult::json`]）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<(u64, Value)>,
}

/// 写した設定 v（設定の serde の形）を p に当てる。読めなければ何もしない
fn set_copy<T: serde::de::DeserializeOwned>(p: &mut T, v: &Value) {
    if let Ok(n) = serde_json::from_value(v.clone()) {
        *p = n;
    }
}

impl DocPanels {
    /// 実行 kind の設定（写す形）
    pub(super) fn tool_set(&self, kind: RunKind) -> Option<Value> {
        match kind {
            RunKind::Optimize => serde_json::to_value(&self.opt).ok(),
            RunKind::Tolerance => serde_json::to_value(&self.tol).ok(),
            RunKind::Swap => serde_json::to_value(&self.swap).ok(),
            RunKind::Zoom => serde_json::to_value(&self.zoom).ok(),
            RunKind::FocusCurve => serde_json::to_value(&self.focus).ok(),
            RunKind::Thermal => serde_json::to_value(&self.thermal).ok(),
            RunKind::Nsc | RunKind::Pst | RunKind::Ghost => {
                serde_json::to_value(self.ana.cfg(kind)?).ok()
            }
            // 設定は文書でなくアプリの設定に持つ
            RunKind::Script => None,
        }
    }

    /// 写した設定 v を当てる（表の選択は残す）
    pub(super) fn set_tool_set(&mut self, kind: RunKind, v: &Value) {
        match kind {
            RunKind::Optimize => set_copy(&mut self.opt, v),
            RunKind::Tolerance => set_copy(&mut self.tol, v),
            RunKind::Swap => set_copy(&mut self.swap, v),
            RunKind::Zoom => set_copy(&mut self.zoom, v),
            RunKind::FocusCurve => set_copy(&mut self.focus, v),
            RunKind::Thermal => set_copy(&mut self.thermal, v),
            RunKind::Nsc | RunKind::Pst | RunKind::Ghost => self.ana.set_copy(kind, v),
            RunKind::Script => {}
        }
    }

    /// 種類ごとの設定（種類の名前 → 設定）と、今の種類（[`KIND`]）、公差の結果の図の見方（[`TOL_VIEW`]）
    pub(super) fn tool_sets(&self) -> Value {
        RunKind::ALL
            .into_iter()
            .filter_map(|k| Some((k.name().to_string(), self.tool_set(k)?)))
            .chain([
                (KIND.to_string(), json!(self.run_kind)),
                (TOL_VIEW.to_string(), json!(self.tol_view)),
            ])
            .collect::<Map<String, Value>>()
            .into()
    }

    /// 写した設定のうち違うものを当てる
    pub(super) fn set_tool_sets(&mut self, v: &Value) {
        if let Ok(k) = RunKind::deserialize(&v[KIND]) {
            self.run_kind = k;
        }
        set_copy(&mut self.tol_view, &v[TOL_VIEW]);
        for k in RunKind::ALL {
            let Some(x) = v.get(k.name()) else {
                continue;
            };
            if self.tool_set(k).as_ref() != Some(x) {
                self.set_tool_set(k, x);
            }
        }
    }

    /// 窓: 写した実行を当てる（進み具合は呼ぶ側が持つ）。前に受けた結果は残す
    pub(super) fn set_tool_run(&mut self, r: &ToolRun) {
        if let Some(mut n) = (r.runs.as_ref()).and_then(|v| Runs::deserialize(v).ok()) {
            let mut old: HashMap<u64, _> = (self.runs.results_mut())
                .map(|(id, d)| (id, std::mem::take(d)))
                .collect();
            for (id, d) in n.results_mut() {
                if let Some(o) = old.remove(&id) {
                    *d = o;
                }
            }
            self.runs = n;
        }
        for (id, v) in &r.results {
            let Some((kind, params)) = self.runs.get(*id).map(|r| (r.kind, r.params.clone()))
            else {
                continue;
            };
            if let Ok(res) = RunResult::read(kind, v) {
                for (i, d) in self.runs.results_mut() {
                    if i == *id {
                        d.put(kind, &params, res.clone());
                    }
                }
            }
        }
    }
}

impl Core {
    /// 実行 kind の今の進み具合（[`crate::worker::progress::run`] の値。窓では写し。走っていなければ null）
    pub(super) fn tool_progress(&self, kind: RunKind) -> Value {
        if self.d.popup_doc.copies.follower {
            let p = &self.d.popup_doc.copies.recv.tool.progress;
            return p.get(&kind).cloned().unwrap_or_default();
        }
        if self.d.p.runs.running(kind).is_none() {
            return Value::Null;
        }
        crate::worker::progress::run(&self.d.lanes.main, kind)
    }

    /// 回っている実行の進み具合
    pub(super) fn tool_progress_all(&self) -> ProgressAll {
        RunKind::ALL
            .into_iter()
            .map(|k| (k, self.tool_progress(k)))
            .filter(|(_, v)| !v.is_null())
            .collect()
    }
}

/// 窓に送った履歴
struct SentRuns {
    /// 履歴の版（[`Runs::rev`]）
    rev: u64,
    /// 結果を送った実行の番号
    results: Vec<u64>,
    progress: ProgressAll,
    at: web_time::Instant,
}

/// 元のタブ: 窓ごとに送った（窓から受けた）設定と実行
#[derive(Default)]
pub(super) struct ToolSync {
    /// 窓 id → 送った・受けた設定
    set: HashMap<u64, Value>,
    /// 窓 id → 送った実行
    run: HashMap<u64, SentRuns>,
}

impl ToolSync {
    pub(super) fn retain(&mut self, keep: &[u64]) {
        self.set.retain(|id, _| keep.contains(id));
        self.run.retain(|id, _| keep.contains(id));
    }

    pub(super) fn restart(&mut self, id: u64) {
        self.set.remove(&id);
        self.run.remove(&id);
    }

    /// 窓 id から設定 v を受けた（送り返さない）
    pub(super) fn got(&mut self, id: u64, v: Value) {
        self.set.insert(id, v);
    }

    /// 窓 id に送るもの（`{set, run}` の JSON。送るものが無ければ None）
    pub(super) fn copy_for(
        &mut self,
        id: u64,
        p: &DocPanels,
        progress: ProgressAll,
    ) -> Option<Value> {
        let mut out = Map::new();
        let s = p.tool_sets();
        if self.set.get(&id) != Some(&s) {
            self.set.insert(id, s.clone());
            out.insert("set".into(), s);
        }
        if let Some(run) = self.run_for(id, &p.runs, progress) {
            if let Ok(v) = serde_json::to_value(run) {
                out.insert("run".into(), v);
            }
        }
        (!out.is_empty()).then(|| Value::Object(out))
    }

    fn run_for(&mut self, id: u64, runs: &Runs, progress: ProgressAll) -> Option<ToolRun> {
        let now = web_time::Instant::now();
        let old = self.run.get(&id);
        let new_runs = old.is_none_or(|o| o.rev != runs.rev());
        let due = old.is_some_and(|o| {
            o.progress != progress
                && now.saturating_duration_since(o.at).as_secs_f64() >= PROGRESS_EVERY
        });
        if !new_runs && !due {
            return None;
        }
        // 履歴に無くなった実行（文書を替えた）の結果は窓も捨てるので、戻ってきたら送り直す
        let mut sent = old.map(|o| o.results.clone()).unwrap_or_default();
        sent.retain(|i| runs.get(*i).is_some());
        let mut results = Vec::new();
        for r in RunKind::ALL.into_iter().filter_map(|k| runs.shown(k)) {
            if let Some(x) = r.result.result.as_ref().filter(|_| !sent.contains(&r.id)) {
                sent.push(r.id);
                results.push((r.id, x.json()));
            }
        }
        self.run.insert(
            id,
            SentRuns {
                rev: runs.rev(),
                results: sent,
                progress: progress.clone(),
                at: now,
            },
        );
        Some(ToolRun {
            runs: new_runs.then(|| serde_json::to_value(runs).ok()).flatten(),
            progress,
            results,
        })
    }
}

/// 窓: 元のタブと揃っている設定（受けたか、送ったもの）。受けるまでは None（パネルを描かずに待つ）
#[derive(Default)]
pub(super) struct ToolRecv {
    pub set: Option<Value>,
    /// 受けた進み具合
    pub progress: ProgressAll,
    /// パネルが届く前に受けた写し（`{set, run}`。パネルが届いたら順に当てる）
    pub pending: Vec<Value>,
}

impl ToolRecv {
    /// 窓: 今の設定 now が揃っているものと違えば、元のタブへ送る操作（受ける前は送らない）
    pub(super) fn changed(&mut self, now: Value) -> Option<super::copy_panel::Fwd> {
        if self.set.as_ref().is_none_or(|have| *have == now) {
            return None;
        }
        self.set = Some(now.clone());
        Some(super::copy_panel::Fwd::Tool { set: now })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_data::{finished, RunResult};

    fn panels() -> DocPanels {
        let mut p = DocPanels::default();
        p.zoom.steps = 4;
        p
    }

    fn none() -> ProgressAll {
        Default::default()
    }

    /// 設定は変わったときだけ送り、窓から受けたものは送り返さない
    #[test]
    fn settings_copy_both_ways() {
        let mut main = panels();
        let mut sync = ToolSync::default();
        let v = sync.copy_for(3, &main, none()).unwrap();
        assert!(v["set"].is_object() && v["run"].is_object());
        assert_eq!(sync.copy_for(3, &main, none()), None);
        // 窓: 受けた設定を当て、表を書き換えたら送る
        let mut win = DocPanels::default();
        win.set_tool_sets(&v["set"]);
        assert_eq!(win.zoom.steps, 4);
        let mut recv = ToolRecv {
            set: Some(win.tool_sets()),
            ..Default::default()
        };
        assert!(recv.changed(win.tool_sets()).is_none());
        win.zoom.steps = 7;
        let f = recv.changed(win.tool_sets()).unwrap();
        let super::super::copy_panel::Fwd::Tool { set } = f else {
            panic!("{f:?}")
        };
        // 元のタブ: 当てて、送り返さない
        main.set_tool_sets(&set);
        sync.got(3, set);
        assert_eq!(main.zoom.steps, 7);
        assert_eq!(sync.copy_for(3, &main, none()), None);
        // 元のタブで変えた設定は送る
        main.zoom.steps = 9;
        let v = sync.copy_for(3, &main, none()).unwrap();
        assert!(v["set"].is_object() && v.get("run").is_none());
        win.set_tool_sets(&v["set"]);
        recv.set = Some(win.tool_sets());
        // 公差の結果の図の見方も両向きに写る
        win.tol_view = lensbench_gui_model::run_out::tol::TolView {
            sel: 2,
            cdf: true,
            pass: Some(0.1),
        };
        let f = recv.changed(win.tool_sets()).unwrap();
        let super::super::copy_panel::Fwd::Tool { set } = f else {
            panic!("{f:?}")
        };
        main.set_tool_sets(&set);
        sync.got(3, set);
        assert_eq!(main.tol_view, win.tol_view);
        assert_eq!(sync.copy_for(3, &main, none()), None);
        main.tol_view.sel = 1;
        let v = sync.copy_for(3, &main, none()).unwrap();
        win.set_tool_sets(&v["set"]);
        assert_eq!(
            win.tol_view,
            lensbench_gui_model::run_out::tol::TolView {
                sel: 1,
                cdf: true,
                pass: Some(0.1)
            }
        );
    }

    /// 設定のファイル・プロジェクトを読むと行が入れ替わるので表の選択と畳みは始めに戻り、読めなければ何も変わらない。
    /// 写した設定（別の窓・「この設定を使う」）を当てても残る
    #[test]
    fn table_state_resets_on_load_and_stays_on_copy() {
        let mut p = DocPanels::default();
        let fold = |p: &DocPanels| {
            let s = &p.run_sheets;
            [s.opt.terms.fold, s.swap.terms.fold, s.tol.opt.terms.fold]
        };
        let kinds = [RunKind::Optimize, RunKind::Swap, RunKind::Tolerance];
        p.run_sheets.opt.terms.fold = true;
        p.run_sheets.swap.terms.fold = true;
        p.run_sheets.tol.opt.terms.fold = true;
        for k in kinds {
            let v = p.tool_set(k).unwrap();
            p.set_tool_set(k, &v);
            assert!(p.load_set(k, &json!({"terms": [1]})).is_err());
        }
        assert_eq!(fold(&p), [true; 3]);
        for (i, k) in kinds.into_iter().enumerate() {
            p.load_set(k, &json!({"rings": 7})).unwrap();
            assert_eq!(fold(&p), [false, i < 1, i < 2], "{k:?}");
        }
    }

    /// 実行は元のタブから窓へ。結果は 1 回だけ入れ、窓は前の結果を残す。進み具合だけの変化は間を空ける
    #[test]
    fn runs_are_copied_with_new_results_only() {
        let k = RunKind::Zoom;
        let mut main = panels();
        let mut win = DocPanels::default();
        let mut sync = ToolSync::default();
        let send = |sync: &mut ToolSync, main: &DocPanels, win: &mut DocPanels| {
            let v = sync.copy_for(1, main, none())?;
            let r: ToolRun = serde_json::from_value(v["run"].clone()).unwrap();
            win.set_tool_run(&r);
            Some(r)
        };
        assert!(send(&mut sync, &main, &mut win).unwrap().results.is_empty());
        let a = main.runs.begin(k, json!({}), false, None);
        send(&mut sync, &main, &mut win).unwrap();
        assert!(win.runs.running(k).is_some());
        // 進み具合だけが変わった: 0.2 秒たつまで送らない
        assert_eq!(sync.copy_for(1, &main, [(k, json!([1, 2]))].into()), None);
        let done = finished(
            main.runs.get(a).unwrap(),
            RunResult::Zoom(std::sync::Arc::new(Default::default())),
        );
        main.runs.finish(k, 1.0, Ok(done));
        let r = send(&mut sync, &main, &mut win).unwrap();
        assert_eq!(r.results.len(), 1);
        assert!(win.runs.get(a).unwrap().result.result.is_some());
        assert!(win.runs.running(k).is_none());
        // 次の実行が始まっても、窓の前の結果は残る（送り直さない）
        main.runs.begin(k, json!({}), false, None);
        let r = send(&mut sync, &main, &mut win).unwrap();
        assert!(r.results.is_empty());
        assert!(win.runs.get(a).unwrap().result.result.is_some());
        // 窓を開き直した: 全部を送り直す
        sync.restart(1);
        main.runs.show(a);
        let r = send(&mut sync, &main, &mut DocPanels::default()).unwrap();
        assert!(r.runs.is_some() && r.results.len() == 1);
    }

    /// 文書を替えて戻ると、窓が捨てた前の結果を送り直す
    #[test]
    fn results_come_back_after_new_and_undo() {
        let k = RunKind::Zoom;
        let (mut main, mut win, mut sync) = (panels(), DocPanels::default(), ToolSync::default());
        let mut send = |main: &DocPanels, win: &mut DocPanels| {
            if let Some(v) = sync.copy_for(1, main, none()) {
                win.set_tool_run(&serde_json::from_value(v["run"].clone()).unwrap());
            }
        };
        let a = main.runs.begin(k, json!({}), false, None);
        let done = finished(
            main.runs.get(a).unwrap(),
            RunResult::Zoom(std::sync::Arc::new(Default::default())),
        );
        main.runs.finish(k, 1.0, Ok(done));
        send(&main, &mut win);
        let old = main.runs.leave();
        send(&main, &mut win);
        assert!(win.runs.get(a).is_none());
        main.runs.rejoin(old);
        send(&main, &mut win);
        assert!(win.runs.get(a).unwrap().result.result.is_some());
    }
}
