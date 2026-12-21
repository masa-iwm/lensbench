//! 条件の帯（文書のタブの行の右）: 状態・視野・波長を文書に 1 つ持ち、留めていない解析のパネルが従う（[`lensbench_docedit::conditions`]）。
//! パネルは「留める」と自分の視野・波長を持つ。状態は文書の見え方（`gui.view` の `state`）のまま全体で 1 つ

use super::*;
use lensbench_docedit::conditions::effective;

impl Core {
    /// 解析のパネルが計算に使う視野・波長（留めた値か帯の値。系の外の番号は全部に戻す）
    pub(super) fn ana_conds(&self, cfg: &AnaCfg) -> Conds {
        self.fit(effective(self.d.ses.conds, cfg.pin))
    }

    /// 系の視野・波長の数に収めた値（系の外の番号は全部）。選びの表示も計算と同じこの値にする
    fn fit(&self, c: Conds) -> Conds {
        c.within(self.n_fields(), self.waves_um().len())
    }

    /// 視野・波長の 2 つの選び（帯と、留めたパネル）。変えたら true
    pub(super) fn cond_combos(&self, ui: &mut Ui, salt: (&str, u64), c: &mut Conds) -> bool {
        let nf = self.n_fields();
        let waves = self.waves_um();
        let fields = self.field_labels();
        let before = *c;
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
        *c != before
    }

    /// 解析のパネルの頭の視野・波長: 📌 で留める・外す。留めていれば選び、いなければ帯の値を薄く。変えたら true
    pub(super) fn pin_ui(&self, ui: &mut Ui, id: u64, cfg: &mut AnaCfg) -> bool {
        let pinned = cfg.pin.is_some();
        let r = ui
            .selectable_label(pinned, "📌")
            .on_hover_text(tr(
                "Pin: keep this panel's own field and wavelength instead of following the conditions bar",
            ))
            .accessible_name(tr("Pin the field and wavelength"));
        let mut changed = false;
        if r.clicked() {
            cfg.pin = if pinned {
                None
            } else {
                Some(self.ana_conds(cfg))
            };
            changed = true;
        }
        match cfg.pin.as_mut() {
            Some(c) => {
                let mut v = self.fit(*c);
                if self.cond_combos(ui, ("pin", id), &mut v) {
                    *c = v;
                    changed = true;
                }
            }
            None => {
                let c = self.ana_conds(cfg);
                ui.weak(cond_text(c));
            }
        }
        changed
    }
}

/// 視野・波長の短い字（帯に従うパネルの頭）
fn cond_text(c: Conds) -> String {
    let f = if c.field == 0 {
        tr("All fields").to_string()
    } else {
        trf("Field {}", &[&c.field])
    };
    let w = if c.wave == 0 {
        tr("Polychromatic").to_string()
    } else {
        trf("Wave {}", &[&c.wave])
    };
    format!("{f} · {w}")
}

impl App {
    /// 条件の帯（系を開いているときだけ）: 状態・視野・波長。変えたら、帯に従う解析のパネルを計算し直す
    pub(super) fn cond_bar(&mut self, ui: &mut Ui) {
        if self.c.d.sys.summary.is_none() {
            return;
        }
        ui.horizontal(|ui| {
            ui.separator();
            ui.weak(tr("Conditions"));
            // 状態（文書の見え方。選ぶのはレイアウトの札と同じ操作）
            let states: Vec<String> = (self.c.d.doc.truth_ref().states.iter())
                .map(|s| s.name.clone())
                .collect();
            if !states.is_empty() {
                let cur = self.c.d.doc.gui_view().state.clone();
                let mut sel = cur.clone();
                egui::ComboBox::from_id_salt("cond_state")
                    .selected_text(cur.clone().unwrap_or_else(|| tr("Base").into()))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut sel, None, tr("Base"));
                        for s in &states {
                            ui.selectable_value(&mut sel, Some(s.clone()), s);
                        }
                    })
                    .response
                    .accessible_name(tr("State"));
                if sel != cur {
                    self.c.apply_fig(crate::combo::FigAct::State(sel));
                }
            }
            let mut c = self.c.fit(self.c.d.ses.conds);
            if self.c.cond_combos(ui, ("cond_bar", 0), &mut c) {
                self.set_conds(c);
            }
        });
    }

    /// 帯の視野・波長を変え、帯に従う（留めていない）解析のパネルを計算し直す
    pub(super) fn set_conds(&mut self, c: Conds) {
        self.c.d.ses.conds = c;
        for (id, cfg) in self.analyses() {
            if cfg.pin.is_none() && layout::takes_sel(&cfg.cmd) {
                self.c.run(id, &cfg);
            }
        }
    }
}
