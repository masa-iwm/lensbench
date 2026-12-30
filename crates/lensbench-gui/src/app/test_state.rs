//! 試験用の口: 画面の今の様子（待っている要求・開いている系・解析パネルの結果の有無）を JSON で返す。
//! Web 版の起動確認（scripts/web_smoke.mjs）が固定の時間で待たずに、要求が片付くまで待って結果を確かめる。
//! 画面は canvas なので DOM からは見えない

use super::*;

impl App {
    /// 今の様子。busy は、計算と下書きの要求（裏の文書の計算も）か、開けなかったタブの片付けを待っている間 true
    pub(crate) fn test_state(&self) -> Value {
        let c = &self.c;
        let behind = c.others.iter().any(|d| d.lanes.main.busy()) || c.unsettled();
        let name = |p: &Option<PathBuf>| {
            p.as_ref()
                .and_then(|p| p.file_name())
                .map(|x| x.to_string_lossy().into_owned())
        };
        let mut analyses: Vec<Value> =
            c.d.results
                .iter()
                .map(|(id, r)| {
                    json!({
                        "panel": id,
                        "cmd": r.cmd,
                        "ok": r.value.is_some() && r.error.is_none(),
                        "error": r.error,
                        "inflight": r.inflight,
                        // 計算の時間（設定の「計測を表示」と同じ値。Web 版とデスクトップ版の速さを比べるのに使う）
                        "ms": r.ms,
                    })
                })
                .collect();
        analyses.sort_by_key(|a| a["panel"].as_u64());
        json!({
            "busy": c.busy() || c.preview_busy() || c.catalog_busy() || behind,
            "pending": c.pending() + c.d.lanes.draft.pending() + c.catalog.pending(),
            // 開いた文書を待っている間に各区画が出す文（無ければ null）
            "opening": c.opening(),
            "file": name(&c.d.loc.file),
            "doc": name(&c.d.loc.doc_path),
            "system": c.d.sys.summary.is_some(),
            "sys_gen": c.d.sys_gen,
            "status": c.d.status.text,
            "status_error": c.d.status.error,
            "analyses": analyses,
            "calc_window": self.is_calc_window(),
            // 組合せ（写しを持つ別の窓は元のタブの写し）: 要素の数・前の絞りの間隔・版
            "combo": { "picks": c.d.doc.view().len(), "stop_gap": c.d.doc.view().stop_gap().unwrap_or(0.0) },
            "copy_ready": c.d.popup_doc.copies.recv.ready(),
            "sel": c.d.p.combo_view.sel(),
            "lenses": c.browser.list.lenses.len(),
            "glasses": c.browser.list.glasses.len(),
            // 一覧を出すまでの段ごとの時間 [ms]。fetch・unpack: 計算の側が同梱の束を取る・展開する（始まったとき）、
            // worker: 計算の側で一覧を作る、trip: 頼んでから届くまで（worker と、計算の側の起動の待ち・JSON にする分を含む）、
            // decode: 画面で返事を読む（bytes はその大きさ。trip に入る）、rows: 行にする。arrived: ページを開いてから返事を
            // 読み終えるまで（arrived − trip が一覧を頼んだ時刻）。画面が自分で一覧を取ったときは worker が 0 で、fetch・unpack は
            // その一覧だけの分
            "lenses_ms": { "load": crate::worker::list_ms(), "rows": c.browser.rows_ms },
            "hist": c.undo_list(true).len(),
            // 長い計算のパネル（別の窓は元のタブの写し）: 設定の 1 つと走り
            "zoom": {
                "steps": c.d.p.zoom.steps,
                "run": run_state(&c.d.p.runs, RunKind::Zoom),
                "ready": c.d.popup_doc.copies.recv.tool.set.is_some(),
            },
            // 狭い画面で 1 区画ずつ出しているか、最後に触った区画で選んでいるパネルの名前、パネルの数
            "narrow": self.areas_ui.tier == lensbench_gui_base::frame::Tier::One,
            "pane": self.focused_pane().map(|p| p.title()),
            "panes": self.c.d.lay.areas.tabs().count(),
            // 下のタブ（区画と場所）と、出している区画
            "tabs": self.areas_ui.tabs.iter().map(|(a, r)| json!([a, [r.min.x, r.min.y, r.max.x, r.max.y]])).collect::<Vec<_>>(),
            "area": self.areas_ui.placed.as_ref().and_then(|p| p.center),
            "layout_zoom": c.d.p.combo_view.zoom_pan().0,
            "layout_pan": [c.d.p.combo_view.zoom_pan().1.x, c.d.p.combo_view.zoom_pan().1.y],
            "layout_rect": c.d.p.combo_view.fig_rect.map(|r| [r.min.x, r.min.y, r.max.x, r.max.y]),
            "opt": {
                "iters": c.d.p.opt.val("iters"),
                "run": run_state(&c.d.p.runs, RunKind::Optimize),
            },
            // 実行のパネルの解析: 状態と、今の進み（[終えた数, 全体の数]。順番を待っている間は null）
            "nsc": {
                "id": c.d.p.runs.shown(RunKind::Nsc).map(|r| r.id),
                "state": c.d.p.runs.shown(RunKind::Nsc).map(|r| r.state.clone()),
                "progress": c.tool_progress(RunKind::Nsc),
            },
        })
    }

    /// このタブは解析のパネルを出した別の窓か（Web 版）
    fn is_calc_window(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        return self.calc.is_some();
        #[cfg(not(target_arch = "wasm32"))]
        false
    }

    /// 試験用: 種類 kind（[`Kind`] の JSON。`"LensData"` など）のパネルを別の窓に出す（無ければ足して出す。出したら true）
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn test_detach_panel(&mut self, kind: &str) -> bool {
        let Ok(k) = serde_json::from_str::<Kind>(kind) else {
            return false;
        };
        let id = match self.pane_of(|x| k.same(x)) {
            Some(id) => id,
            None => self.add_pane(k.clone()),
        };
        self.detach(id, None);
        true
    }

    /// 試験用: 操作（写しを持つ別の窓から元のタブへ送る形の JSON）をパネルから出したように列に入れる（入れたら true）
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn test_send(&mut self, op: &str) -> bool {
        match serde_json::from_str::<copy_panel::Fwd>(op) {
            Ok(f) => {
                self.c.take_fwd(0, f);
                true
            }
            Err(_) => false,
        }
    }

    /// 試験用: ドックの最初の解析のパネルを別の窓に出す（出したら true）
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn test_detach_analysis(&mut self) -> bool {
        let id = self
            .c
            .d
            .lay
            .areas
            .tabs()
            .find(|p| matches!(p.kind, Kind::Analysis(_)))
            .map(|p| p.id);
        if let Some(id) = id {
            self.detach(id, None);
        }
        id.is_some()
    }
}

/// 見ている実行の様子（実行が無ければ null）
fn run_state(runs: &crate::run_data::Runs, k: RunKind) -> Value {
    runs.shown(k).map_or(Value::Null, |r| {
        json!({
            "id": r.id,
            "running": r.running(),
            "result": r.result.result.is_some(),
            "error": r.error(),
            "applied": r.applied.is_some(),
        })
    })
}
