//! 条件の帯（文書のタブの行の右）: 状態か光束・BS の経路・視野・波長・像面を置く所。視野・波長・像面を置く所は文書に 1 つ持ち、留めていない解析のパネルが従う（[`lensbench_docedit::conditions`]）。
//! パネルは「留める」と自分の値を持つ。状態と光束は文書の見え方（`gui.view` の
//! `state`・`beam`）のまま全体で 1 つ（計算する系そのものが変わるので、パネルごとには留めない）

use super::*;
use lensbench_docedit::conditions::{effective, Takes};
use lensbench_gui_base::i18n::n_;
use lensbench_gui_model::overlay::Kind as OverlayKind;

impl Core {
    /// 解析のパネルが計算に使う視野・波長（留めた値か帯の値。系の外の番号は全部に戻す）
    pub(super) fn ana_conds(&self, cfg: &AnaCfg) -> Conds {
        self.fit(&effective(&self.d.ses.conds, cfg.pin.as_ref()))
    }

    /// 系の視野・波長の数に収めた値（系の外の番号は全部）。選びの表示も計算と同じこの値にする
    pub(super) fn fit(&self, c: &Conds) -> Conds {
        c.clone().within(self.n_fields(), self.waves_um().len())
    }

    /// 視野・波長の 2 つの選び（帯と、留めたパネル）。変えたら true
    pub(super) fn cond_combos(&self, ui: &mut Ui, salt: (&str, u64), c: &mut Conds) -> bool {
        let nf = self.n_fields();
        let waves = self.waves_um();
        let fields = self.field_labels();
        let before = (c.field, c.wave);
        let fname = |i: usize| match fields.get(i - 1) {
            Some(f) => trf("Field {} {}", &[&i, f]),
            None => trf("Field {}", &[&i]),
        };
        egui::ComboBox::from_id_salt((salt, "field"))
            .selected_text(if c.field == 0 {
                tr("All fields").to_string()
            } else {
                fname(c.field)
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut c.field, 0, tr("All fields"));
                for i in 1..=nf {
                    ui.selectable_value(&mut c.field, i, fname(i));
                }
            })
            .response
            .accessible_name(tr("Field"));
        let wname = |i: usize| match waves.get(i - 1) {
            Some(w) => trf("Wave {} {} µm", &[&i, &fmt_num(*w)]),
            None => trf("Wave {}", &[&i]),
        };
        egui::ComboBox::from_id_salt((salt, "wave"))
            .selected_text(if c.wave == 0 {
                tr("Polychromatic").to_string()
            } else {
                wname(c.wave)
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut c.wave, 0, tr("Polychromatic"));
                for (i, &w) in waves.iter().enumerate() {
                    ui.selectable_value(
                        &mut c.wave,
                        i + 1,
                        RichText::new(wname(i + 1)).color(theme::wave_color(w)),
                    );
                }
            })
            .response
            .accessible_name(tr("Wavelength"));
        (c.field, c.wave) != before
    }

    /// 解析 takes が受ける条件の選び（視野・波長、像面を置く所）。変えたら true
    fn cond_picks(
        &self,
        ui: &mut Ui,
        salt: (&'static str, u64),
        takes: Takes,
        c: &mut Conds,
    ) -> bool {
        let mut changed = takes.sel && self.cond_combos(ui, salt, c);
        if takes.image {
            changed |= self.image_chip(ui, salt, &mut c.image);
        }
        changed
    }

    /// 📌: 解析の条件を留める・外す。変えたら true
    pub(super) fn pin_button(&self, ui: &mut Ui, cfg: &mut AnaCfg) -> bool {
        let pinned = cfg.pin.is_some();
        let r = ui
            .selectable_label(pinned, "📌")
            .on_hover_text(tr(PIN_TIP))
            .accessible_name(pin_label(layout::takes(&cfg.cmd)));
        if r.clicked() {
            self.toggle_pin(cfg);
        }
        r.clicked()
    }

    /// 解析の視野・波長を留める（今の値で）・外す
    pub(super) fn toggle_pin(&self, cfg: &mut AnaCfg) {
        cfg.pin = match cfg.pin {
            Some(_) => None,
            None => Some(self.ana_conds(cfg).only(layout::takes(&cfg.cmd))),
        };
    }

    /// 解析の視野・波長: 📌 と、留めていれば選び、いなければ帯の値を薄く。変えたら true
    pub(super) fn pin_ui(&mut self, ui: &mut Ui, id: u64, cfg: &mut AnaCfg) -> bool {
        let takes = layout::takes(&cfg.cmd);
        let mut changed = self.pin_button(ui, cfg);
        match cfg.pin.as_mut() {
            Some(c) => {
                let mut v = self.fit(c);
                if self.cond_picks(ui, ("pin", id), takes, &mut v) {
                    *c = v;
                    changed = true;
                }
            }
            // 別の窓では、帯がその窓に無いのでここで変えられる
            None if self.in_window => self.conds_chip(ui, id, takes),
            None => {
                let c = self.ana_conds(cfg);
                ui.weak(lensbench_gui_model::ext::cond_text(&c, takes));
            }
        }
        changed
    }
}

impl Core {
    /// 状態・光束と BS の経路の選び（本体の帯と別の窓の札で同じ物）
    pub(super) fn state_chip(&mut self, ui: &mut Ui, salt: &str) {
        // 状態・光束（文書の見え方）
        let p = self.d.doc.truth_ref();
        if !p.states.is_empty() || !p.beams.is_empty() {
            let (r, act) = combo::beams::state_combo(ui, salt, p, self.d.doc.gui_view());
            r.accessible_name(combo::beams::state_label(p));
            if let Some(a) = act {
                self.apply_fig(a);
            }
        }
        // BS の経路（文書の値。基本・状態・光束のうち今計算している物の経路）
        let rows = self.d.doc.view();
        let paths: Vec<String> = (self.d.overlay.of(OverlayKind::Path))
            .map(|x| x.name.clone())
            .collect();
        if let Some(a) = combo::paths::path_select(ui, self.d.doc.win(&rows), &paths) {
            self.apply_fig(a);
        }
    }

    /// [`state_chip`](Self::state_chip) に出す物があるか
    pub(super) fn has_state_chip(&self) -> bool {
        let p = self.d.doc.truth_ref();
        !p.states.is_empty() || !p.beams.is_empty() || self.d.doc.view().has_bs()
    }

    /// 帯の条件の選び（別の窓の札。解析 takes が受ける物だけ。変えるのは帯の値で、当てるのは操作の列から）
    pub(super) fn conds_chip(&mut self, ui: &mut Ui, id: u64, takes: Takes) {
        let mut c = self.fit(&self.d.ses.conds);
        if self.cond_picks(ui, ("window-conds", id), takes, &mut c) {
            self.msgs.push(Msg::Conds(c));
        }
    }

    /// 別の窓の条件の札: 状態と、fields なら視野・波長（解析の 1 枚の窓は 📌 の横に出す）。本体では何も出さない
    pub(super) fn window_conds(&mut self, ui: &mut Ui, fields: bool) {
        if !self.in_window || self.d.sys.summary.is_none() {
            return;
        }
        if fields || self.has_state_chip() {
            ui.separator();
        }
        self.state_chip(ui, "window_state");
        if fields {
            self.conds_chip(ui, 0, ALL);
        }
        self.window_positions(ui);
    }

    /// 別の窓の、当てている動きと絞りの位置（スライダーは本体の帯だけにある）
    pub(super) fn window_positions(&self, ui: &mut Ui) {
        if let Some(t) = self.d.pos.at.summary(self.d.doc.truth_ref()) {
            ui.weak(t);
        }
    }

    /// 別の窓の計算中の輪
    pub(super) fn window_busy(&self, ui: &mut Ui, busy: bool) {
        if self.in_window && busy {
            ui.spinner().accessible_name(tr("Computing…"));
        }
    }

    /// 別の窓の計算の印: 計算中の輪と、誤りの数（押すと誤りの一覧）。本体では下の行に出るので何も出さない
    pub(super) fn window_marks<'a>(
        &self,
        ui: &mut Ui,
        cards: impl Iterator<Item = (u64, &'a str)>,
    ) {
        if !self.in_window {
            return;
        }
        let mut busy = false;
        let mut errors = Vec::new();
        for (id, cmd) in cards {
            let Some(r) = self.d.results.get(&id) else {
                continue;
            };
            busy |= r.computing();
            errors.extend(r.error.as_ref().map(|e| (layout::analysis_label(cmd), e)));
        }
        self.window_busy(ui, busy);
        if errors.is_empty() {
            return;
        }
        let red = theme::error(ui.visuals());
        let b = ui
            .button(RichText::new(format!("⚠ {}", errors.len())).color(red))
            .on_hover_text(tr("Analyses that failed (click for the list)"))
            .accessible_name(tr("Analyses that failed (click for the list)"));
        egui::Popup::menu(&b).show(|ui| {
            ui.set_max_width(420.0);
            for (t, e) in errors {
                ui.strong(t);
                ui.add(egui::Label::new(e).wrap());
            }
        });
    }
}

impl App {
    /// 条件の帯の幅（文書のタブに残さない幅。系が無ければ 0）
    pub(super) fn cond_bar_width(&self, ui: &Ui) -> f32 {
        if self.c.d.sys.summary.is_none() {
            return 0.0;
        }
        let motion = if self.c.has_motions() { 60.0 } else { 0.0 };
        let n = 4 + usize::from(self.c.d.doc.view().has_bs());
        lensbench_gui_kit::widgets::combos_width(ui, n, 90.0 + 50.0 + motion)
    }

    /// 条件の帯（系を開いているときだけ）: 状態か光束・BS の経路・視野・波長。変えたら、帯に従う解析のパネルを計算し直す
    pub(super) fn cond_bar(&mut self, ui: &mut Ui) {
        if self.c.d.sys.summary.is_none() {
            return;
        }
        ui.horizontal(|ui| {
            ui.separator();
            ui.weak(tr("Conditions"));
            self.c.state_chip(ui, "cond_state");
            let mut c = self.c.fit(&self.c.d.ses.conds);
            if self.c.cond_picks(ui, ("cond_bar", 0), ALL, &mut c) {
                self.set_conds(c);
            }
            if self.c.has_motions() {
                let on = self.c.motions_shown();
                let r = ui
                    .add(egui::Button::new(tr("Motion")).selected(on))
                    .on_hover_text(tr(
                        "Move the zoom and focus with sliders, without changing the document",
                    ));
                if r.clicked() {
                    self.c.show_motions(!on);
                }
            }
            let on = self.c.iris_shown();
            let r = ui
                .add(egui::Button::new(tr("Iris")).selected(on))
                .on_hover_text(tr(
                    "Stop the system down with a slider, without changing the document",
                ));
            if r.clicked() {
                self.c.show_iris(!on);
            }
        });
    }

    /// 帯の条件を変え、帯に従う図と、変えた条件を受ける（留めていない）解析のパネルを作り直す
    pub(super) fn set_conds(&mut self, c: Conds) {
        let before = self.c.layout_params();
        let was = std::mem::replace(&mut self.c.d.ses.conds, c);
        if self.c.d.loc.file.is_some() && self.c.layout_params() != before {
            self.c.request_layout();
        }
        let now = self.c.d.ses.conds.clone();
        for (id, cfg) in self.analyses() {
            let takes = layout::takes(&cfg.cmd);
            if cfg.pin.is_none() && was.clone().only(takes) != now.clone().only(takes) {
                self.c.d.conds_after.insert(id);
            }
        }
        self.run_conds();
    }

    /// 帯を変えて計算し直すパネルのうち、前の計算の返事が来ているものを、今の帯で計算する
    pub(super) fn run_conds(&mut self) {
        if self.c.d.conds_after.is_empty() {
            return;
        }
        let asked = std::mem::take(&mut self.c.d.conds_after);
        for (id, cfg) in self.analyses() {
            if !asked.contains(&id) {
                continue;
            }
            if self.c.d.results.get(&id).is_some_and(|r| r.inflight > 0) {
                self.c.d.conds_after.insert(id);
            } else {
                self.c.run(id, &cfg);
            }
        }
    }
}

/// 帯に出す条件（全部）
const ALL: Takes = Takes {
    sel: true,
    image: true,
};

/// 留めるボタン・チェックの説明
pub(super) const PIN_TIP: &str = n_(
    "Pin: keep this analysis's own field, wavelength and image plane instead of following the conditions bar",
);

/// 留めるボタン・チェックの名前（解析 takes が受ける条件で）
pub(super) fn pin_label(takes: Takes) -> &'static str {
    match (takes.sel, takes.image) {
        (true, true) => tr("Pin the field, wavelength and image plane"),
        (false, true) => tr("Pin the image plane"),
        _ => tr("Pin the field and wavelength"),
    }
}
