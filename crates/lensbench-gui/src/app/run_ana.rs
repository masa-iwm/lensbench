//! 実行のパネルで回す解析（非順次の追跡・迷光の PST・ゴースト）: 設定の欄、結果の図・表、レイアウト図に重ねる枝、
//! 同じ設定のカードをボードに足す。計算は解析の登録簿の解析（serve の `analyze`）で、設定の欄と図は解析のパネルと同じ

use super::export_menu::{result_export_menu, ResOut};
use super::*;
use crate::run_data::{Run, RunResult};

/// 履歴に残す解析の結果の、JSON の葉の数の合計（見ている実行のほかは、超えた分の古い結果から捨てる。面の多い系の
/// ゴーストの表は 1 回で 10 万行になる）
const MAX_LEAVES: usize = 2_000_000;

/// パネルの設定（種類ごと。解析のパネルと同じ形）
pub(super) struct RunAna {
    nsc: AnaCfg,
    pst: AnaCfg,
    ghost: AnaCfg,
    /// 見ている非順次の実行が今の系のものか: 実行の番号、確かめたときの系の世代、答え
    fresh: Option<(u64, u64, bool)>,
}

impl Default for RunAna {
    fn default() -> Self {
        RunAna {
            nsc: AnaCfg::new("nsc"),
            pst: AnaCfg::new("pst"),
            ghost: AnaCfg::new("ghost"),
            fresh: None,
        }
    }
}

impl RunAna {
    /// 種類 k の設定（解析でない種類は None）
    pub(super) fn cfg(&self, k: RunKind) -> Option<&AnaCfg> {
        match k {
            RunKind::Nsc => Some(&self.nsc),
            RunKind::Pst => Some(&self.pst),
            RunKind::Ghost => Some(&self.ghost),
            _ => None,
        }
    }

    pub(super) fn cfg_mut(&mut self, k: RunKind) -> Option<&mut AnaCfg> {
        match k {
            RunKind::Nsc => Some(&mut self.nsc),
            RunKind::Pst => Some(&mut self.pst),
            RunKind::Ghost => Some(&mut self.ghost),
            _ => None,
        }
    }

    /// 写した設定 v を当てる（別の種類の解析の設定・読めないものは当てない）
    pub(super) fn set_copy(&mut self, k: RunKind, v: &Value) {
        if let (Some(c), Ok(n)) = (self.cfg_mut(k), AnaCfg::deserialize(v)) {
            if n.cmd == c.cmd {
                *c = n;
            }
        }
    }

    /// プロジェクトに残す設定（`design.analyses`。既定のままの解析は入れない）
    pub(super) fn saved(&self) -> Option<Value> {
        let m: Map<String, Value> = (RunKind::ALL.into_iter())
            .filter_map(|k| {
                let t = ana_menu::settings_json(self.cfg(k)?, None).ok()?;
                let v: Value = serde_json::from_str(&t).ok()?;
                (!v.as_object()?.is_empty()).then(|| (k.name().to_string(), v))
            })
            .collect();
        (!m.is_empty()).then_some(Value::Object(m))
    }

    /// [`RunAna::saved`] の形から（読めない項目は飛ばす）
    pub(super) fn restore(&mut self, v: &Value) {
        for k in RunKind::ALL {
            if let (Some(c), Some(x)) = (self.cfg_mut(k), v.get(k.name())) {
                let _ = ana_menu::load_settings_json(c, &x.to_string());
            }
        }
    }
}

/// 表・JSON・写しに出す結果（レイアウト図に重ねるために足した枝の点を除く。設定で頼んだときは残す）
fn without_rays(v: &Value) -> Value {
    let mut v = v.clone();
    if let Some(o) = v.as_object_mut() {
        o.remove("rays");
    }
    v
}

impl Core {
    /// 解析の種類 k の計算の引数（図で見せるときと同じ。表に切り替えても計算し直さない）
    pub(super) fn run_ana_params(&self, k: RunKind) -> Result<Value, String> {
        let Some(cfg) = self.d.p.ana.cfg(k) else {
            return Ok(Value::Null);
        };
        let mut c = cfg.clone();
        c.view = View::Figure;
        Self::analysis_params(&c, self.ana_conds(&c), self.cutoff())
    }

    /// 解析の種類 k の設定の欄
    pub(super) fn run_ana_settings(&mut self, ui: &mut Ui, k: RunKind) {
        let Some(cfg) = self.d.p.ana.cfg_mut(k) else {
            return;
        };
        let mut cfg = std::mem::take(cfg);
        crate::optim_panel::section(ui, "run_ana_sec", tr("Settings"), |ui| {
            if let Some(h) = lensbench_gui_base::analyses::help(&cfg.cmd) {
                ui.label(RichText::new(tr(h)).small().weak());
            }
            self.args_reset(ui, &mut cfg);
            self.figure_fields(ui, RUN_ID + k as u64, &mut cfg);
            // 欄を変えただけでは回さない
            self.args_body(ui, RUN_ID + k as u64, &mut cfg);
        });
        if let Some(c) = self.d.p.ana.cfg_mut(k) {
            *c = cfg;
        }
    }

    /// 解析の種類の実行 run の結果: 図か表か JSON、写し・保存
    pub(super) fn run_ana_result(&mut self, ui: &mut Ui, id: u64, run: u64) {
        let Some(r) = self.d.p.runs.get(run) else {
            return;
        };
        let Some(RunResult::Analysis(v)) = &r.result.result else {
            return;
        };
        let (k, v, gen) = (r.kind, v.clone(), r.result.gen);
        let asked = r.result.settings["args"].get("layout_rays").is_some();
        let here = r.base.is_some();
        let Some(cfg) = self.d.p.ana.cfg_mut(k) else {
            return;
        };
        let has_fig = figures::has_figure(&cfg.cmd);
        let bare = (k == RunKind::Nsc && !asked)
            .then(|| figures::memo(ui, ("run-bare", k), gen, || without_rays(&v)));
        let shown: &Value = bare.as_deref().unwrap_or(&v);
        let mut out = None;
        ui.horizontal_wrapped(|ui| {
            if has_fig {
                ui.selectable_value(&mut cfg.view, View::Figure, tr("Figure"));
                ui.selectable_value(&mut cfg.view, View::Table, tr("Table"));
                if cfg.view == View::Figure {
                    card_head::view_choice(ui, RUN_ID + k as u64, &cfg.cmd, &mut cfg.fig.view);
                }
                ui.separator();
            }
            out = result_export_menu(ui, &cfg.cmd, shown, has_fig && cfg.view == View::Figure);
        });
        let stale = k == RunKind::Nsc
            && here
            && cfg.fig.nsc.layout
            && !self.d.p.ana.fresh.is_some_and(|f| f.0 == run && f.2);
        if stale {
            let t = tr("The system changed after this run, so its branches are not drawn on the layout (run again)");
            let c = theme::warn(ui.visuals());
            ui.label(RichText::new(t).small().color(c));
        }
        let coat = result::coat_notes(&v);
        if !coat.is_empty() {
            ui.label(RichText::new(coat.join("\n")).small().weak());
        }
        let top = ui.cursor().min;
        let Some(cfg) = self.d.p.ana.cfg_mut(k) else {
            return;
        };
        let drawn = has_fig && cfg.view == View::Figure && {
            let o = figures::Out::new(&v, None);
            let uid = RUN_ID + k as u64;
            figures::show(ui, uid, gen, &cfg.cmd, o, None, None, &mut cfg.fig)
        };
        if !drawn {
            egui::ScrollArea::horizontal()
                .id_salt(("run-ana-table", k))
                .show(ui, |ui| {
                    json_view::show(ui, (RUN_ID + k as u64, gen), &cfg.cmd, shown)
                });
        }
        let end = egui::pos2(ui.max_rect().right(), ui.cursor().min.y);
        let rect = egui::Rect::from_min_max(top, end).intersect(ui.clip_rect());
        self.fig_rects.insert(id, rect);
        match out {
            Some(ResOut::Shot(copy)) => {
                self.shot = Some((id, copy, k.name().into()));
                lensbench_gui_kit::image_util::request_screenshot(ui.ctx());
            }
            Some(ResOut::Save(d, text)) => {
                self.save_as(d, move |c, p| c.write_reported(&p, text));
            }
            None => {}
        }
    }

    /// 実行 id と同じ設定の解析のカードをボードに足す（カードは今の系で計算し、系が変われば計算し直す）
    pub(super) fn run_to_board(&mut self, id: u64) {
        let cfg = (self.d.p.runs.get(id))
            .filter(|r| r.kind.is_analysis())
            .and_then(|r| AnaCfg::deserialize(&r.result.settings).ok());
        if let Some(mut cfg) = cfg {
            cfg.view = View::Figure;
            self.msgs.push(Msg::Add(Kind::Analysis(cfg)));
        }
    }

    /// レイアウト図に枝を重ねる非順次の実行（「レイアウト図に重ねる」を入れていて、今の系の結果のとき）: 結果の世代
    /// と見せ方・見ている経路
    pub(super) fn stray_run(&mut self) -> Option<(u64, crate::nsc_view::NscFig, usize)> {
        if !self.d.p.ana.nsc.fig.nsc.layout {
            return None;
        }
        let r = self.d.p.runs.shown(RunKind::Nsc)?;
        r.result.result.as_ref()?;
        let (id, gen, sys) = (r.id, r.result.gen, self.d.sys_gen);
        // 文書の比べは面の多い系で重いので、系が組み直されたときだけ。組み直しを待つ間は前の答えのまま
        // （レイアウト図も前の系）
        let known = self.d.p.ana.fresh.filter(|f| f.0 == id);
        let fresh = match known {
            Some((_, s, ok)) if s == sys || self.busy_core() => ok,
            _ => {
                let now = self.serve_base();
                let ok = (r.base.as_ref()).is_some_and(|b| now.is_of(b));
                self.d.p.ana.fresh = Some((id, sys, ok));
                ok
            }
        };
        let fig = &self.d.p.ana.nsc.fig;
        fresh.then(|| (gen, fig.nsc.clone(), fig.view))
    }
}

impl DocPanels {
    /// 履歴の解析・スクリプトの結果が多すぎれば、新しい順に [`MAX_LEAVES`] まで残して捨てる（見ている実行は残す）
    pub(super) fn trim_run_results(&mut self) {
        let shown: Vec<u64> = (RunKind::ALL.into_iter())
            .filter_map(|k| Some(self.runs.shown(k)?.id))
            .collect();
        let mut sizes: Vec<(u64, usize)> = (self.runs.list().iter())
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
        for (id, d) in self.runs.results_mut() {
            if gone.contains(&id) {
                d.result = None;
                d.leaves = 0;
            }
        }
    }
}

/// 欄・図の番号（解析のパネルの番号と重ならない）
const RUN_ID: u64 = 1 << 62;

/// 結果の無い終わった実行の理由（誤りのほか）
pub(super) fn no_result(r: &Run) -> Option<&'static str> {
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
