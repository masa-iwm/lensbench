//! 解析の窓のメニュー（☰）: 同じ設定の窓をもう 1 つ（Clone）、印刷、設定に名前を付けて保存・呼び出し、
//! 設定のファイル（CLI の `--params-file` と同じ JSON）の書き出し・読み込み

use super::*;
use crate::layout::AnaPreset;
use crate::print::PrintDoc;
use lensbench_gui_base::argform::value_text;

impl Core {
    /// 解析の上の行の ☰ メニュー（ボードのカードなら card の項目も）。設定を替えて計算し直すなら true
    pub(super) fn ana_menu(
        &mut self,
        ui: &mut Ui,
        id: u64,
        cfg: &mut AnaCfg,
        card: Option<&mut board_ui::CardMenu>,
    ) -> bool {
        let mut rerun = false;
        lensbench_gui_kit::widgets::menu::menu_button(ui, "☰", |ui| {
            ui.set_min_width(220.0);
            if let Some(card) = card {
                card.ui(ui, id, cfg);
            }
            if ui
                .button(tr("Duplicate card"))
                .on_hover_text(tr("Add another card of this analysis with the same settings"))
                .clicked()
            {
                self.msgs.push(Msg::Add(Kind::Analysis(cfg.clone())));
                ui.close();
            }
            if ui
                .button(tr("Print…"))
                .on_hover_text(tr(
                    "Open the figure (or the tables) with the settings in the browser and print it (or save it as PDF)",
                ))
                .clicked()
            {
                ui.close();
                self.print(ui.ctx(), id, cfg);
            }
            ui.separator();
            if ui
                .button(tr("Save the settings as…"))
                .on_hover_text(tr(
                    "Keep these settings under a name to load them in any window of this analysis",
                ))
                .clicked()
            {
                self.preset_save = Some((cfg.clone(), String::new()));
                ui.close();
            }
            let mut del = None;
            let mut load = None;
            lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Load settings"), |ui| {
                let mine: Vec<usize> = (0..self.s.ana_presets.len())
                    .filter(|&i| self.s.ana_presets[i].cfg.cmd == cfg.cmd)
                    .collect();
                if mine.is_empty() {
                    ui.weak(tr("No saved settings for this analysis"));
                }
                for i in mine {
                    ui.horizontal(|ui| {
                        if ui.button(&self.s.ana_presets[i].name).clicked() {
                            load = Some(i);
                            ui.close();
                        }
                        if ui.small_button("✖").on_hover_text(tr("Delete")).clicked() {
                            del = Some(i);
                        }
                    });
                }
                // ほかの解析の設定（選ぶと解析の種類も替わる）
                let others: Vec<usize> = (0..self.s.ana_presets.len())
                    .filter(|&i| self.s.ana_presets[i].cfg.cmd != cfg.cmd)
                    .collect();
                if !others.is_empty() {
                    ui.separator();
                    lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Other analyses"), |ui| {
                        for i in others {
                            let p = &self.s.ana_presets[i];
                            let label = format!(
                                "{} — {}",
                                p.name,
                                layout::analysis_label(&p.cfg.cmd)
                            );
                            if ui.button(label).clicked() {
                                load = Some(i);
                                ui.close();
                            }
                        }
                    });
                }
            });
            if let Some(i) = del {
                self.s.ana_presets.remove(i);
            }
            if let Some(i) = load {
                let p = self.s.ana_presets[i].clone();
                apply_preset(cfg, &p);
                self.info(trf("Loaded the settings {}", &[&p.name]));
                rerun = true;
            }
            ui.separator();
            if ui
                .add_enabled(
                    lensbench_engine::report::check_analysis(&cfg.cmd).is_ok(),
                    egui::Button::new(tr("Add to the system report")),
                )
                .on_hover_text(tr(
                    "Add this analysis with these settings to the report order of this document (File > Report order…)",
                ))
                .clicked()
            {
                ui.close();
                match settings_json(cfg, self.cutoff())
                    .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()))
                {
                    Ok(Value::Object(params)) => {
                        self.add_report_item(lensbench_project::report_layout::ReportItem::Analysis(
                            lensbench_project::report_layout::AnalysisItem {
                                name: cfg.cmd.clone(),
                                params,
                                title: String::new(),
                            },
                        ))
                    }
                    Ok(_) => self.fail(tr("The settings must be a JSON object")),
                    Err(e) => self.fail(e),
                }
            }
            if ui
                .button(tr("Save the settings to a file…"))
                .on_hover_text(tr(
                    "JSON with the analysis settings; the CLI reads it with --params-file",
                ))
                .clicked()
            {
                ui.close();
                match settings_json(cfg, self.cutoff()) {
                    Ok(t) => {
                        let d = crate::files::FileDialog::new()
                            .add_filter("JSON", &["json"])
                            .set_file_name(format!("{}-settings.json", cfg.cmd));
                        self.save_as(d, move |c, p| c.write_reported(&p, t));
                    }
                    Err(e) => self.fail(e),
                }
            }
            let start = ui
                .button(tr("Load the settings from a file…"))
                .on_hover_text(tr("JSON with the analysis settings (the same as the CLI --params-file)"))
                .clicked();
            if start {
                ui.close();
            }
            let key = format!("ana-settings-{id}");
            if let Some(p) = crate::files::open(&key, start, || {
                crate::files::FileDialog::new().add_filter("JSON", &["json"])
            }) {
                match lensbench_core::vfs::read_to_string(&p)
                    .map_err(|e| e.to_string())
                    .and_then(|t| load_settings_json(cfg, &t))
                {
                    Ok(()) => {
                        self.info(trf("Loaded the settings from {}", &[&p.display()]));
                        rerun = true;
                    }
                    Err(e) => self.fail(format!("{}: {e}", p.display())),
                }
            }
        })
        .response
        .on_hover_text(tr("Card: duplicate, print, save and load the settings"));
        rerun
    }

    /// 設定に名前を付けて保存する窓（☰ の「設定に名前を付けて保存…」。すべてのパネルを描いた後に出す）
    pub(super) fn preset_save_window(&mut self, ctx: &egui::Context) {
        let Some((cfg, mut name)) = self.preset_save.take() else {
            return;
        };
        let mut open = true;
        let mut done = false;
        egui::Window::new(tr("Save the analysis settings"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(layout::analysis_label(&cfg.cmd));
                let lbl = ui.label(tr("Name (the same name of this analysis is overwritten)"));
                let r = ui
                    .add(egui::TextEdit::singleline(&mut name).desired_width(240.0))
                    .labelled_by(lbl.id)
                    .accessible_name(tr("Settings name"));
                r.request_focus();
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                let ok = !name.trim().is_empty();
                if (ui.add_enabled(ok, egui::Button::new(tr("Save"))).clicked() || enter) && ok {
                    save_preset(&mut self.s.ana_presets, name.trim(), &cfg);
                    self.info(trf("Saved the settings {}", &[&name.trim()]));
                    done = true;
                }
            });
        if !(done || !open || ctx.input(|i| i.key_pressed(Key::Escape))) {
            self.preset_save = Some((cfg, name));
        }
    }

    /// 印刷: 図なら図の所の画面の写しを待って画像にし、表・JSON の見せ方なら結果の表で、ブラウザの印刷の窓を出す
    fn print(&mut self, ctx: &egui::Context, id: u64, cfg: &AnaCfg) {
        let Some(r) = self.d.results.get(&id) else {
            return self.fail(tr("Nothing to print yet (compute the analysis first)"));
        };
        let Some(v) = r.value.clone() else {
            return self.fail(tr("Nothing to print yet (compute the analysis first)"));
        };
        if r.coarse.shown.is_some() {
            return self.fail(tr(
                "Coarse grid while editing: copy, save and print wait for the full result",
            ));
        }
        let doc = self.print_doc(cfg);
        if cfg.view == View::Figure && figures::has_figure(&r.cmd) {
            self.print_shot = Some((id, cfg.cmd.clone(), doc));
            lensbench_gui_kit::image_util::request_screenshot(ctx);
        } else {
            let mut doc = doc;
            doc.tables = crate::export_table::tables(&v);
            self.finish_print(ctx, &cfg.cmd, doc);
        }
    }

    /// 印刷の見出し: 系・視野・波長・変えた設定
    pub(super) fn print_doc(&self, cfg: &AnaCfg) -> PrintDoc {
        let mut lines = Vec::new();
        let name = self
            .d
            .sys
            .summary
            .as_ref()
            .and_then(|s| s["name"].as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let file = self
            .d
            .loc
            .shown()
            .and_then(|p| p.file_name())
            .map(|f| f.to_string_lossy().into_owned());
        let sys = match (name, file) {
            (Some(n), Some(f)) => format!("{n} ({f})"),
            (Some(x), None) | (None, Some(x)) => x,
            (None, None) => String::new(),
        };
        if !sys.is_empty() {
            lines.push((tr("System").to_string(), sys));
        }
        if layout::takes_sel(&cfg.cmd) {
            let c = self.ana_conds(cfg);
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
            lines.push((tr("Field / wavelength").to_string(), format!("{f} · {w}")));
        }
        let mut set: Vec<String> = cfg.args.iter().map(|(k, v)| format!("{k} = {v}")).collect();
        set.extend(cfg.sensor.iter().map(|(k, v)| format!("{k} = {v}")));
        if !cfg.extra.trim().is_empty() {
            set.push(cfg.extra.trim().to_string());
        }
        lines.push((
            tr("Settings").to_string(),
            if set.is_empty() {
                tr("(default)").to_string()
            } else {
                set.join(", ")
            },
        ));
        lines.push(("lensbench".into(), lensbench_core::VERSION.to_string()));
        PrintDoc {
            title: layout::analysis_label(&cfg.cmd),
            lines,
            png: None,
            tables: Vec::new(),
        }
    }

    /// 印刷の HTML を開く
    pub(super) fn finish_print(&mut self, ctx: &egui::Context, cmd: &str, doc: PrintDoc) {
        let html = doc.html(tr("Printed"));
        match crate::print::open(ctx, cmd, html) {
            Ok(Some(p)) => self.info(trf("Opened the print page {}", &[&p.display()])),
            Ok(None) => self.info(tr("Opened the print page")),
            Err(e) => self.fail(e),
        }
    }
}

/// 設定を名前 name で保存する（同じ解析の同じ名前は置き換える）。開閉の状態は保存しない
pub(crate) fn save_preset(list: &mut Vec<AnaPreset>, name: &str, cfg: &AnaCfg) {
    let mut c = cfg.clone();
    c.args_open = false;
    let p = AnaPreset {
        name: name.to_string(),
        cfg: c,
    };
    match list
        .iter_mut()
        .find(|x| x.name == name && x.cfg.cmd == cfg.cmd)
    {
        Some(x) => *x = p,
        None => list.push(p),
    }
}

/// 保存した設定を窓に当てる（設定の欄の開閉はそのまま）
pub(crate) fn apply_preset(cfg: &mut AnaCfg, p: &AnaPreset) {
    let open = cfg.args_open;
    *cfg = p.cfg.clone();
    cfg.args_open = open;
}

/// 設定のファイルの中身（解析に渡す設定の JSON。図のために足す引数は入れない）。視野・波長は留めたときだけ書く
pub(crate) fn settings_json(cfg: &AnaCfg, cutoff: Option<f64>) -> Result<String, String> {
    let mut c = cfg.clone();
    c.view = View::Table;
    let mut v = Core::analysis_params(&c, cfg.pin.unwrap_or_default(), cutoff)?;
    if let Some(m) = v.as_object_mut() {
        m.remove("cmd");
    }
    Ok(serde_json::to_string_pretty(&v).unwrap_or_default() + "\n")
}

/// 設定のファイルを窓に読む: 欄のある鍵は欄に、視野・波長は留めた値に（無ければ帯に従う）、ほかは「詳細（追加の引数の JSON）」に
pub(crate) fn load_settings_json(cfg: &mut AnaCfg, text: &str) -> Result<(), String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let Value::Object(m) = v else {
        return Err(tr("The settings file must be a JSON object").into());
    };
    let specs = argform::analysis_specs(&cfg.cmd);
    let sel = layout::takes_sel(&cfg.cmd);
    let mut args = std::collections::BTreeMap::new();
    let mut extra = Map::new();
    let mut pin: Option<lensbench_docedit::conditions::Conds> = None;
    for (k, x) in m {
        match (k.as_str(), x.as_u64()) {
            ("field", Some(n)) if sel => {
                pin.get_or_insert_with(Default::default).field = n as usize
            }
            ("wave", Some(n)) if sel => pin.get_or_insert_with(Default::default).wave = n as usize,
            _ => match specs.iter().find(|s| s.name == k) {
                Some(s) if !x.is_object() && s.ty != "json" => {
                    let t = value_text(&x);
                    if !t.is_empty() {
                        args.insert(k, t);
                    }
                }
                _ => {
                    extra.insert(k, x);
                }
            },
        }
    }
    cfg.args = args;
    cfg.sensor.clear();
    cfg.pin = pin;
    cfg.extra = if extra.is_empty() {
        String::new()
    } else {
        Value::Object(extra).to_string()
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 同じ解析の同じ名前は置き換え、ほかの解析の同じ名前は別に持つ
    #[test]
    fn presets_replace_by_name_and_analysis() {
        let mut l = Vec::new();
        let mut a = AnaCfg::new("spot");
        a.args.insert("rings".into(), "4".into());
        a.args_open = true;
        save_preset(&mut l, "fine", &a);
        a.args.insert("rings".into(), "8".into());
        save_preset(&mut l, "fine", &a);
        save_preset(&mut l, "fine", &AnaCfg::new("mtf"));
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].cfg.args["rings"], "8");
        assert!(!l[0].cfg.args_open);
        let mut c = AnaCfg::new("mtf");
        c.args_open = true;
        apply_preset(&mut c, &l[0]);
        assert_eq!(c.cmd, "spot");
        assert!(c.args_open);
    }

    /// 書いた設定のファイルを読み直すと同じ欄・視野・波長になる。欄の無い鍵は追加の引数に
    #[test]
    fn settings_file_round_trip() {
        let _g = crate::serve_lock();
        let mut a = AnaCfg::new("spot");
        a.pin = Some(lensbench_docedit::conditions::Conds { field: 2, wave: 1 });
        a.args.insert("rings".into(), "5".into());
        let t = settings_json(&a, None).unwrap();
        let v: Value = serde_json::from_str(&t).unwrap();
        assert_eq!(v, json!({"field": 2, "wave": 1, "rings": 5}));
        let mut b = AnaCfg::new("spot");
        load_settings_json(&mut b, &t).unwrap();
        assert_eq!(b.pin.map(|c| (c.field, c.wave)), Some((2, 1)));
        assert_eq!(b.args.get("rings").map(String::as_str), Some("5"));
        load_settings_json(&mut b, r#"{"rings": 3, "zzz": [1, 2]}"#).unwrap();
        assert_eq!(b.pin, None);
        assert_eq!(b.extra, r#"{"zzz":[1,2]}"#);
        assert!(load_settings_json(&mut b, "[1]").is_err());
    }
}
