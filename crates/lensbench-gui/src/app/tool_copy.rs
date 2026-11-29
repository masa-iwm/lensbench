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
    matches!(kind, Kind::Zoom)
}

/// 元のタブから窓へ写す走り
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct ToolRun {
    pub running: bool,
    pub error: Option<String>,
    /// 進み具合（[`crate::worker::progress`] の値の JSON。走っていなければ null）
    pub progress: Value,
    /// 結果（[`ToolRun::result_key`] が変わったときだけ入れる。null は結果なし）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
}

/// 結果の Arc の指す先（同じ結果かを中身を比べずに見る。None は 0）
fn arc_key<T>(r: &Option<std::sync::Arc<T>>) -> usize {
    r.as_ref().map_or(0, |a| std::sync::Arc::as_ptr(a) as usize)
}

/// 結果の JSON を Arc に戻す（null・読めない形は None）
fn arc_of<T: serde::de::DeserializeOwned>(v: &Value) -> Option<std::sync::Arc<T>> {
    serde_json::from_value(v.clone())
        .ok()
        .map(std::sync::Arc::new)
}

impl Panels {
    /// 長い計算のパネル kind の設定（写す形）
    pub(super) fn tool_set(&self, kind: &Kind) -> Option<Value> {
        match kind {
            Kind::Zoom => serde_json::to_value(&self.zoom).ok(),
            _ => None,
        }
    }

    /// 写した設定 v を当てる（走り・表の選択は残す）
    pub(super) fn set_tool_set(&mut self, kind: &Kind, v: &Value) {
        if let Kind::Zoom = kind {
            self.zoom.set_copy(v);
        }
    }

    /// 長い計算のパネル kind の走り（結果は入れない。progress は進み具合）と、結果の印
    pub(super) fn tool_run(&self, kind: &Kind, progress: Value) -> Option<(ToolRun, usize)> {
        let (running, error, key) = match kind {
            Kind::Zoom => {
                let z = &self.zoom;
                (z.running, z.error.clone(), arc_key(&z.result))
            }
            _ => return None,
        };
        Some((
            ToolRun {
                running,
                error,
                progress,
                result: None,
            },
            key,
        ))
    }

    /// 走りに入れる結果の JSON
    fn tool_result(&self, kind: &Kind) -> Value {
        let r = match kind {
            Kind::Zoom => serde_json::to_value(&self.zoom.result),
            _ => return Value::Null,
        };
        r.unwrap_or_default()
    }

    /// 窓: 写した走りを当てる（進み具合は呼ぶ側が持つ）
    pub(super) fn set_tool_run(&mut self, kind: &Kind, r: &ToolRun) {
        if let Kind::Zoom = kind {
            let z = &mut self.zoom;
            z.running = r.running;
            z.error = r.error.clone();
            if let Some(v) = &r.result {
                z.result = arc_of(v);
            }
        }
    }
}

impl Core {
    /// 長い計算のパネル kind の今の進み具合（[`crate::worker::progress`]。窓では写し）
    pub(super) fn tool_progress(&self, kind: &Kind) -> Value {
        if self.popup_doc.copies.follower {
            return self.popup_doc.copies.recv.tool.progress.clone();
        }
        let _ = kind;
        Value::Null
    }
}

/// 元のタブ: 窓ごとに送った（窓から受けた）設定と走り
#[derive(Default)]
pub(super) struct ToolSync {
    /// 窓 id → 送った・受けた設定
    set: HashMap<u64, Value>,
    /// 窓 id → 送った走り（結果の印を含む）と送った時刻
    run: HashMap<u64, (ToolRun, usize, web_time::Instant)>,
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
        p: &Panels,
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
                    *k != key
                        || !same(r, &run)
                        || (r.progress != run.progress
                            && now.saturating_duration_since(*at).as_secs_f64() >= PROGRESS_EVERY)
                }
            };
            if send {
                let new_result = self.run.get(&id).is_none_or(|(_, k, _)| *k != key);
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

    fn panels() -> Panels {
        let mut p = Panels::default();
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
        let mut win = Panels::default();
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
        let mut win = Panels::default();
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
