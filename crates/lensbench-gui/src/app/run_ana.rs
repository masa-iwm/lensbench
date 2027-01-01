//! 実行のパネルで回す解析（非順次の追跡・迷光の PST・ゴースト）: 設定の欄、結果の図・表、レイアウト図に重ねる枝、
//! 同じ設定のカードをボードに足す。計算は解析の登録簿の解析（serve の `analyze`）で、設定の欄と図は解析のパネルと同じ

use super::*;
use crate::run_data::RunResult;
use lensbench_gui_kit::widgets::fig_nav;

/// パネルの設定（種類ごと。解析のパネルと同じ形）
#[derive(Clone)]
pub(super) struct RunAna {
    nsc: AnaCfg,
    pst: AnaCfg,
    ghost: AnaCfg,
}

impl Default for RunAna {
    fn default() -> Self {
        RunAna {
            nsc: AnaCfg::new("nsc"),
            pst: AnaCfg::new("pst"),
            ghost: AnaCfg::new("ghost"),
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

    /// 種類 k の設定（引数の JSON）。欄に使えない字があれば誤り
    pub(super) fn json(&self, k: RunKind) -> Result<Value, String> {
        let Some(c) = self.cfg(k) else {
            return Ok(Value::Null);
        };
        let t = ana_menu::settings_json(c, None)?;
        serde_json::from_str(&t).map_err(|e| e.to_string())
    }

    /// 種類 k の保存した設定 v を欄に読むと、使えない値があるか
    pub(super) fn check(k: RunKind, v: &Value) -> Result<(), String> {
        let mut a = RunAna::default();
        if let Some(c) = a.cfg_mut(k) {
            ana_menu::load_settings_json(c, &v.to_string())?;
        }
        a.json(k).map(drop)
    }

    /// プロジェクトに残す設定（`design.analyses`。既定のままの解析は入れない）
    pub(super) fn saved(&self) -> Option<Value> {
        let m: Map<String, Value> = (RunKind::ALL.into_iter())
            .filter_map(|k| {
                let v = self.json(k).ok()?;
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
pub(super) fn without_rays(v: &Value) -> Value {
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
        Self::analysis_params(&c, &self.ana_conds(&c), self.cutoff())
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

    /// 解析の種類の実行 run の結果: 図か表（写す・保存する・見方は題の行、[`super::run_head`]）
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
        let bare = (k == RunKind::Nsc && !asked).then(|| {
            figures::memo(ui, RUN_ID + k as u64, ("run-bare", k), gen, || {
                without_rays(&v)
            })
        });
        let shown: &Value = bare.as_deref().unwrap_or(&v);
        let stale = k == RunKind::Nsc && here && cfg.fig.nsc.layout && r.outdated.is_some();
        if stale {
            let t = tr("Its branches are not drawn on the layout");
            let c = theme::warn(ui.visuals());
            ui.label(RichText::new(t).small().color(c));
        }
        let top = ui.cursor().min;
        let picture = self.card_shot_notes(ui.ctx(), id);
        let Some(cfg) = self.d.p.ana.cfg_mut(k) else {
            return;
        };
        let drawn = has_fig && cfg.view == View::Figure && {
            let o = figures::Out::new(&v, None);
            let uid = RUN_ID + k as u64;
            fig_nav::set_owner(ui.ctx(), Some(id));
            let shot = (&mut self.card_shot, picture.as_deref());
            let drawn = card_shot::with_shot(ui, shot, |ui| {
                figures::show(ui, uid, gen, &cfg.cmd, o, None, None, &mut cfg.fig)
            });
            fig_nav::set_owner(ui.ctx(), None);
            drawn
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
        self.fig_runs.insert(id, run);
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
    pub(super) fn stray_run(&self) -> Option<(u64, crate::nsc_view::NscFig, usize)> {
        if !self.d.p.ana.nsc.fig.nsc.layout {
            return None;
        }
        let r = self.d.p.runs.shown(RunKind::Nsc)?;
        r.result.result.as_ref()?;
        let (gen, fresh) = (r.result.gen, r.base.is_some() && r.outdated.is_none());
        let fig = &self.d.p.ana.nsc.fig;
        fresh.then(|| (gen, fig.nsc.clone(), fig.view))
    }
}

/// 欄・図の番号（解析のパネルの番号と重ならない）
pub(super) const RUN_ID: u64 = 1 << 62;
