//! Web 版: 長い計算のパネル（最適化・公差・差し替え探索・ズーム）も、別の窓が写しを持って自分で描く。
//!
//! - 設定（表の行・欄の値）は窓と元のタブの間で写し合う（[`Core::tool_set`]）。窓で変えた設定は [`super::copy_panel::Fwd::Tool`]
//!   で元のタブへ送り、元のタブで変えた設定（設定のファイルの読み込みなど）は窓へ送る。受けたものは送り返さない
//! - 走り（走っているか・進み具合・結果・誤り・元に戻せるか。[`ToolRun`]）は元のタブだけが変え、窓へ写す。
//!   「始める」「止める」「当てる」などの操作は窓から元のタブへ送り、計算は元のタブだけで回す（二重に回さない）
//! - 進み具合は 0.2 秒より細かくは送らない。結果は変わったときだけ送る（大きいことがあるので、毎回は比べない）

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use super::*;

/// 進み具合だけが変わったときに送る間 [s]
const PROGRESS_EVERY: f64 = 0.2;

/// 長い計算のパネルか（設定と走りを写す）
pub(super) fn is_tool(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::Optimize | Kind::Tolerance | Kind::Swap | Kind::Zoom
    )
}

/// 元のタブから窓へ写す走り
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct ToolRun {
    pub running: bool,
    pub error: Option<String>,
    /// 進み具合（[`crate::worker::progress`] の値の JSON。走っていなければ null）
    pub progress: Value,
    /// 元に戻せる（最適化で当てた値・差し替え探索で入れた組）
    #[serde(default)]
    pub undo: bool,
    /// 差し替え探索で組合せに入れた結果の行
    #[serde(default)]
    pub inserted: Option<usize>,
    /// 結果（結果の印が変わったときだけ入れる。null は結果なし）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
}

/// 結果の印: 結果の Arc そのもの（同じ結果かを中身を比べずに指す先で見る。印を持つ間は同じ番地が別の結果に
/// 使い回されない）
type ResultKey = Option<std::sync::Arc<dyn std::any::Any>>;

fn arc_key<T: 'static>(r: &Option<std::sync::Arc<T>>) -> ResultKey {
    r.clone().map(|a| a as std::sync::Arc<dyn std::any::Any>)
}

fn same_key(a: &ResultKey, b: &ResultKey) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            std::ptr::addr_eq(std::sync::Arc::as_ptr(x), std::sync::Arc::as_ptr(y))
        }
        _ => false,
    }
}

/// 結果の JSON を Arc に戻す（null・読めない形は None）
fn arc_of<T: serde::de::DeserializeOwned>(v: &Value) -> Option<std::sync::Arc<T>> {
    serde_json::from_value(v.clone())
        .ok()
        .map(std::sync::Arc::new)
}

/// 写した設定 v（パネルの serde の形）を p に当てる。keep(新, 旧) で写さない欄（走り・表の選択）を旧から移す。
/// 読めなければ何もしない
fn set_copy<T: serde::de::DeserializeOwned>(p: &mut T, v: &Value, keep: fn(&mut T, &mut T)) {
    if let Ok(mut n) = serde_json::from_value::<T>(v.clone()) {
        keep(&mut n, p);
        *p = n;
    }
}

/// 最適化のパネルの写さない欄を旧 o から新 n へ（公差のパネルの補償子の欄も同じ）
fn keep_opt(n: &mut crate::optim_panel::OptPanel, o: &mut crate::optim_panel::OptPanel) {
    use std::mem::take;
    n.run_unit = o.run_unit;
    n.undo_glass = o.undo_glass.take();
    n.run_configs = take(&mut o.run_configs);
    n.running = o.running;
    n.result = o.result.take();
    n.error = o.error.take();
    n.undo = o.undo.take();
    n.gen = o.gen;
    n.vars_sheet = take(&mut o.vars_sheet);
    n.terms_sheet = take(&mut o.terms_sheet);
    n.eval_asked = o.eval_asked;
}

fn keep_tol(n: &mut crate::tol_panel::TolPanel, o: &mut crate::tol_panel::TolPanel) {
    use std::mem::take;
    keep_opt(&mut n.opt, &mut o.opt);
    n.running = o.running;
    n.result = o.result.take();
    n.error = o.error.take();
    n.lens_sheet = take(&mut o.lens_sheet);
    n.group_sheet = take(&mut o.group_sheet);
    n.tol_sheet = take(&mut o.tol_sheet);
}

fn keep_swap(n: &mut crate::swap_panel::SwapPanel, o: &mut crate::swap_panel::SwapPanel) {
    use std::mem::take;
    n.running = o.running;
    n.result = o.result.take();
    n.error = o.error.take();
    n.inserted = o.inserted;
    n.undo = o.undo.take();
    n.slots_sheet = take(&mut o.slots_sheet);
    n.vars_sheet = take(&mut o.vars_sheet);
    n.starts_sheet = take(&mut o.starts_sheet);
    n.state_vars_sheet = take(&mut o.state_vars_sheet);
    n.terms_sheet = take(&mut o.terms_sheet);
}

impl DocPanels {
    /// 長い計算のパネル kind の設定（写す形）
    pub(super) fn tool_set(&self, kind: &Kind) -> Option<Value> {
        match kind {
            Kind::Optimize => serde_json::to_value(&self.opt).ok(),
            Kind::Tolerance => serde_json::to_value(&self.tol).ok(),
            Kind::Swap => serde_json::to_value(&self.swap).ok(),
            Kind::Zoom => serde_json::to_value(&self.zoom).ok(),
            _ => None,
        }
    }

    /// 写した設定 v を当てる（走り・表の選択は残す）
    pub(super) fn set_tool_set(&mut self, kind: &Kind, v: &Value) {
        match kind {
            Kind::Optimize => set_copy(&mut self.opt, v, keep_opt),
            Kind::Tolerance => set_copy(&mut self.tol, v, keep_tol),
            Kind::Swap => set_copy(&mut self.swap, v, keep_swap),
            Kind::Zoom => self.zoom.set_copy(v),
            _ => {}
        }
    }

    /// 長い計算のパネル kind の走り（結果は入れない。progress は進み具合）と、結果の印
    pub(super) fn tool_run(&self, kind: &Kind, progress: Value) -> Option<(ToolRun, ResultKey)> {
        let mut r = ToolRun {
            progress,
            ..Default::default()
        };
        let key = match kind {
            Kind::Optimize => {
                let p = &self.opt;
                (r.running, r.error) = (p.running, p.error.clone());
                r.undo = p.undo.is_some() || p.undo_glass.is_some();
                arc_key(&p.result)
            }
            Kind::Tolerance => {
                let p = &self.tol;
                (r.running, r.error) = (p.running, p.error.clone());
                arc_key(&p.result)
            }
            Kind::Swap => {
                let p = &self.swap;
                (r.running, r.error) = (p.running, p.error.clone());
                r.undo = p.undo.is_some();
                r.inserted = p.inserted;
                arc_key(&p.result)
            }
            Kind::Zoom => {
                let p = &self.zoom;
                (r.running, r.error) = (p.running, p.error.clone());
                arc_key(&p.result)
            }
            _ => return None,
        };
        Some((r, key))
    }

    /// 走りに入れる結果の JSON
    fn tool_result(&self, kind: &Kind) -> Value {
        let r = match kind {
            Kind::Optimize => serde_json::to_value(&self.opt.result),
            Kind::Tolerance => serde_json::to_value(&self.tol.result),
            Kind::Swap => serde_json::to_value(&self.swap.result),
            Kind::Zoom => serde_json::to_value(&self.zoom.result),
            _ => return Value::Null,
        };
        r.unwrap_or_default()
    }

    /// 窓: 写した走りを当てる（進み具合は呼ぶ側が持つ）。元に戻す値・前の組合せは元のタブだけが持つので、窓には
    /// 「元に戻せる」の印（空の値）だけを置く
    pub(super) fn set_tool_run(&mut self, kind: &Kind, r: &ToolRun) {
        match kind {
            Kind::Optimize => {
                let p = &mut self.opt;
                (p.running, p.error) = (r.running, r.error.clone());
                p.undo = r.undo.then(Vec::new);
                p.undo_glass = None;
                if let Some(v) = &r.result {
                    p.result = arc_of(v);
                }
            }
            Kind::Tolerance => {
                let p = &mut self.tol;
                (p.running, p.error) = (r.running, r.error.clone());
                if let Some(v) = &r.result {
                    p.result = arc_of(v);
                }
            }
            Kind::Swap => {
                let p = &mut self.swap;
                (p.running, p.error) = (r.running, r.error.clone());
                p.undo = r.undo.then(Default::default);
                p.inserted = r.inserted;
                if let Some(v) = &r.result {
                    p.result = arc_of(v);
                }
            }
            Kind::Zoom => {
                let p = &mut self.zoom;
                (p.running, p.error) = (r.running, r.error.clone());
                if let Some(v) = &r.result {
                    p.result = arc_of(v);
                }
            }
            _ => {}
        }
    }
}

impl Core {
    /// 長い計算のパネル kind の今の進み具合（[`crate::worker::progress`] の値の JSON。窓では写し）
    pub(super) fn tool_progress(&self, kind: &Kind) -> Value {
        use crate::worker::progress;
        if self.d.popup_doc.copies.follower {
            return self.d.popup_doc.copies.recv.tool.progress.clone();
        }
        let v = match kind {
            Kind::Optimize if self.d.p.opt.running => {
                serde_json::to_value(progress::optimize(&self.d.worker))
            }
            Kind::Tolerance if self.d.p.tol.running => {
                serde_json::to_value(progress::tolerance(&self.d.worker))
            }
            Kind::Swap if self.d.p.swap.running => {
                serde_json::to_value(progress::swap(&self.d.worker))
            }
            _ => return Value::Null,
        };
        v.unwrap_or_default()
    }

    /// [`Self::tool_progress`] を型に（走っていない・まだ無ければ None）
    pub(super) fn tool_progress_as<T: serde::de::DeserializeOwned>(
        &self,
        kind: &Kind,
    ) -> Option<T> {
        serde_json::from_value(self.tool_progress(kind)).ok()
    }
}

/// 元のタブ: 窓ごとに送った（窓から受けた）設定と走り
#[derive(Default)]
pub(super) struct ToolSync {
    /// 窓 id → 送った・受けた設定
    set: HashMap<u64, Value>,
    /// 窓 id → 送った走り（結果の印を含む）と送った時刻
    run: HashMap<u64, (ToolRun, ResultKey, web_time::Instant)>,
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
        kind: &Kind,
        progress: Value,
    ) -> Option<Value> {
        let now = web_time::Instant::now();
        let mut out = serde_json::Map::new();
        if let Some(s) = p.tool_set(kind) {
            if self.set.get(&id) != Some(&s) {
                self.set.insert(id, s.clone());
                out.insert("set".into(), s);
            }
        }
        if let Some((run, key)) = p.tool_run(kind, progress) {
            let send = match self.run.get(&id) {
                None => true,
                Some((r, k, at)) => {
                    let same =
                        |a: &ToolRun, b: &ToolRun| a.running == b.running && a.error == b.error;
                    !same_key(k, &key)
                        || !same(r, &run)
                        || (r.progress != run.progress
                            && now.saturating_duration_since(*at).as_secs_f64() >= PROGRESS_EVERY)
                }
            };
            if send {
                let new_result = self.run.get(&id).is_none_or(|(_, k, _)| !same_key(k, &key));
                self.run.insert(id, (run.clone(), key, now));
                let mut run = run;
                if new_result {
                    run.result = Some(p.tool_result(kind));
                }
                if let Ok(v) = serde_json::to_value(run) {
                    out.insert("run".into(), v);
                }
            }
        }
        (!out.is_empty()).then(|| Value::Object(out))
    }
}

/// 窓: 元のタブと揃っている設定（受けたか、送ったもの）。受けるまでは None（パネルを描かずに待つ）
#[derive(Default)]
pub(super) struct ToolRecv {
    pub set: Option<Value>,
    /// 受けた進み具合
    pub progress: Value,
    /// パネルが届く前に受けた写し（`{set, run}`。パネルが届いたら順に当てる）
    pub pending: Vec<Value>,
}

impl ToolRecv {
    /// 窓: 今の設定 now が揃っているものと違えば、元のタブへ送る操作（受ける前は送らない）
    pub(super) fn changed(
        &mut self,
        kind: &Kind,
        now: Option<Value>,
    ) -> Option<super::copy_panel::Fwd> {
        let (Some(have), Some(now)) = (self.set.as_ref(), now) else {
            return None;
        };
        if *have == now {
            return None;
        }
        self.set = Some(now.clone());
        Some(super::copy_panel::Fwd::Tool {
            kind: kind.clone(),
            set: now,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panels() -> DocPanels {
        let mut p = DocPanels::default();
        p.zoom.steps = 4;
        p
    }

    /// 設定は変わったときだけ送り、窓から受けたものは送り返さない。窓は写しを当てても走りを残す
    #[test]
    fn zoom_settings_copy_both_ways() {
        let mut main = panels();
        let mut sync = ToolSync::default();
        let v = sync.copy_for(3, &main, &Kind::Zoom, Value::Null).unwrap();
        assert!(v["set"].is_object() && v["run"].is_object());
        assert_eq!(sync.copy_for(3, &main, &Kind::Zoom, Value::Null), None);
        // 窓: 受けた設定を当て、表を書き換えたら送る
        let mut win = DocPanels::default();
        win.zoom.running = true;
        win.set_tool_set(&Kind::Zoom, &v["set"]);
        assert_eq!(win.zoom.steps, 4);
        assert!(
            win.zoom.running,
            "the run state is not part of the settings"
        );
        let mut recv = ToolRecv {
            set: win.tool_set(&Kind::Zoom),
            ..Default::default()
        };
        assert!(recv
            .changed(&Kind::Zoom, win.tool_set(&Kind::Zoom))
            .is_none());
        win.zoom.steps = 7;
        let f = recv
            .changed(&Kind::Zoom, win.tool_set(&Kind::Zoom))
            .unwrap();
        let super::super::copy_panel::Fwd::Tool { set, .. } = f else {
            panic!("{f:?}")
        };
        // 元のタブ: 当てて、送り返さない
        main.set_tool_set(&Kind::Zoom, &set);
        sync.got(3, set);
        assert_eq!(main.zoom.steps, 7);
        assert_eq!(sync.copy_for(3, &main, &Kind::Zoom, Value::Null), None);
        // 元のタブで変えた設定は送る
        main.zoom.steps = 9;
        let v = sync.copy_for(3, &main, &Kind::Zoom, Value::Null).unwrap();
        assert!(v["set"].is_object() && v.get("run").is_none());
    }

    /// 走りは元のタブから窓へ。結果は変わったときだけ入れる。進み具合だけの変化は間を空ける
    #[test]
    fn zoom_run_is_copied_with_new_results_only() {
        let mut main = panels();
        let mut sync = ToolSync::default();
        let v = sync.copy_for(1, &main, &Kind::Zoom, Value::Null).unwrap();
        assert_eq!(v["run"]["result"], Value::Null);
        main.zoom.running = true;
        let v = sync.copy_for(1, &main, &Kind::Zoom, Value::Null).unwrap();
        assert!(v["run"].get("result").is_none());
        assert_eq!(v["run"]["running"], true);
        // 進み具合だけが変わった: 0.2 秒たつまで送らない
        assert_eq!(sync.copy_for(1, &main, &Kind::Zoom, json!([1.0])), None);
        main.zoom.running = false;
        main.zoom.result = Some(std::sync::Arc::new(Default::default()));
        let v = sync.copy_for(1, &main, &Kind::Zoom, Value::Null).unwrap();
        assert!(v["run"]["result"].is_object());
        let mut win = DocPanels::default();
        let r: ToolRun = serde_json::from_value(v["run"].clone()).unwrap();
        win.set_tool_run(&Kind::Zoom, &r);
        assert!(win.zoom.result.is_some() && !win.zoom.running);
        // 結果の入らない走りは窓の結果を消さない
        win.set_tool_run(&Kind::Zoom, &ToolRun::default());
        assert!(win.zoom.result.is_some());
        // 窓を開き直した: 全部を送り直す
        sync.restart(1);
        let v = sync.copy_for(1, &main, &Kind::Zoom, Value::Null).unwrap();
        assert!(v["set"].is_object() && v["run"]["result"].is_object());
    }
}
