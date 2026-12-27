//! 解析のメニュー（題の行の「…」）: 設定・見せ方・留める・結果の保存、同じ設定のカードをもう 1 つ、印刷、カードの組として
//! 保存、レポートに足す、設定のファイル（CLI の `--params-file` と同じ JSON）の書き出し・読み込み、計算時間

use super::*;
use lensbench_gui_base::argform::value_text;
use lensbench_gui_model::print::{Of, PrintDoc};

impl Core {
    /// 題の行の「…」（ボードのカードなら card の項目も）。設定を替えて計算し直すなら true
    pub(super) fn ana_menu(
        &mut self,
        ui: &mut Ui,
        id: u64,
        cfg: &mut AnaCfg,
        card: Option<&mut board_ui::CardMenu>,
    ) -> bool {
        use lensbench_gui_kit::widgets::menu::menu_button;
        let mut rerun = false;
        let mut load = false;
        let r = menu_button(ui, "…", |ui| {
            ui.set_min_width(220.0);
            rerun |= self.result_items(ui, id, cfg, card.is_some());
            ui.separator();
            if let Some(card) = card {
                card.ui(ui, id, &mut cfg.size);
            }
            if ui
                .button(tr("Duplicate card"))
                .on_hover_text(tr(
                    "Add another card of this analysis with the same settings",
                ))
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
                .button(tr("Save as a card set…"))
                .on_hover_text(tr(
                    "Keep this card with its settings under a name (add it to any board from the card sets)",
                ))
                .clicked()
            {
                ui.close();
                match board_doc::card_of(cfg, self.cutoff()) {
                    Ok(c) => self.ask_set_name(vec![c]),
                    Err(e) => self.fail(e),
                }
            }
            if ui
                .add_enabled(
                    lensbench_engine::report::check_analysis(&cfg.cmd).is_ok(),
                    egui::Button::new(tr("Add to the system report")),
                )
                .on_hover_text(tr(
                    "Add this analysis with these settings to the report order of this document (File > Export > Report order…)",
                ))
                .clicked()
            {
                ui.close();
                match board_doc::card_of(cfg, self.cutoff()) {
                    Ok(c) => self.add_report_item(lensbench_project::report_layout::ReportItem::Analysis(
                        c.report_item(self.ana_conds(cfg), layout::takes_sel(&cfg.cmd)),
                    )),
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
            load = ui
                .button(tr("Load the settings from a file…"))
                .on_hover_text(tr(
                    "JSON with the analysis settings (the same as the CLI --params-file)",
                ))
                .clicked();
            if load {
                ui.close();
            }
            self.time_line(ui, id, cfg);
        });
        r.response
            .on_hover_text(tr(
                "Settings, table and JSON, save, size, duplicate, print, compute time",
            ))
            .accessible_name(tr("More actions"));
        // ファイルの窓の答えは、メニューを閉じた後のフレームで来る
        let key = format!("ana-settings-{id}");
        if let Some(p) = crate::files::open(&key, load, || {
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
        rerun
    }

    /// 「…」の頭: 設定を開く・見せ方（図・表・JSON）・留める・結果の保存。計算し直すなら true
    fn result_items(&mut self, ui: &mut Ui, id: u64, cfg: &mut AnaCfg, card: bool) -> bool {
        let n = self.args_set(cfg);
        let mut label = tr("⚙ Settings").to_string();
        if n > 0 {
            label = format!("{label} ({})", trf("{} changed", &[&n]));
        }
        if ui
            .button(label)
            .on_hover_text(tr("Show the settings of this analysis"))
            .clicked()
        {
            if card {
                let p = lensbench_docedit::selection::Pick::Card(id);
                self.msgs.push(Msg::Pick(p));
            } else {
                cfg.args_open = !cfg.args_open;
            }
            ui.close();
        }
        let fig = figures::has_figure(&cfg.cmd);
        // 図の無い解析は表で見せる
        let mut now = match cfg.view {
            View::Figure if !fig => View::Table,
            v => v,
        };
        let was = now;
        ui.horizontal(|ui| {
            ui.label(tr("View"));
            let views = [
                (View::Figure, tr("Figure")),
                (View::Table, tr("Table")),
                (View::Json, "JSON"),
            ];
            for (v, name) in views {
                if (v != View::Figure || fig) && ui.selectable_value(&mut now, v, name).clicked() {
                    ui.close();
                }
            }
        });
        if now != was {
            cfg.view = now;
        }
        let mut rerun = false;
        if layout::takes_sel(&cfg.cmd) {
            let mut on = cfg.pin.is_some();
            let r = ui
                .checkbox(&mut on, tr("Pin the field and wavelength"))
                .on_hover_text(tr(
                    "Pin: keep this analysis's own field and wavelength instead of following the conditions bar",
                ));
            if r.clicked() {
                self.toggle_pin(cfg);
                rerun = true;
                ui.close();
            }
        }
        let ready =
            (self.d.results.get(&id)).is_some_and(|r| r.cmd == cfg.cmd && r.value.is_some());
        let shot = fig && cfg.view == View::Figure;
        let out = ui
            .add_enabled_ui(ready && !self.coarse_shown(id), |ui| {
                lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Save the result"), |ui| {
                    save_items(ui, &cfg.cmd, || self.export_value(id, cfg), shot)
                })
                .inner
                .flatten()
            })
            .inner;
        if let Some(o) = out {
            self.save_result(ui.ctx(), id, &cfg.cmd, o);
        }
        rerun
    }

    /// 「…」の終わりの行: 計算にかかった時間と、Huygens の和を計算した装置
    fn time_line(&self, ui: &mut Ui, id: u64, cfg: &AnaCfg) {
        let Some(r) = self.d.results.get(&id).filter(|r| r.cmd == cfg.cmd) else {
            return;
        };
        let Some(v) = &r.value else {
            return;
        };
        ui.separator();
        let ms = fmt_num((r.ms * 10.0).round() / 10.0);
        let mut t = trf("Compute time {} ms", &[&ms]);
        if let Some(d) = v["device"].as_str() {
            t = format!("{t} · {d}");
        }
        ui.weak(t);
    }

    /// 印刷: 図なら次に描くときに紙の図にし、表・JSON の見せ方なら結果の表で、ブラウザの印刷の窓を出す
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
            // 次に図を描くとき、SVG にする（[`Core::print_page`]）か、明るいテーマで描いて写す（[`print_look`]）
            self.print_shot = Some(PrintShot {
                id,
                cmd: cfg.cmd.clone(),
                doc,
                asked: false,
                passes: 0,
            });
            ctx.request_repaint();
        } else {
            let mut doc = doc;
            doc.set_tables(&cfg.cmd, &v);
            self.finish_print(ctx, &cfg.cmd, doc);
        }
    }

    /// 印刷の見出し: 系・視野・波長・変えた設定
    pub(super) fn print_doc(&self, cfg: &AnaCfg) -> PrintDoc {
        let name = self.d.sys.summary.as_ref();
        let file = self.d.loc.shown().and_then(|p| p.file_name());
        let mut set: Vec<String> = cfg.args.iter().map(|(k, v)| format!("{k} = {v}")).collect();
        set.extend(cfg.sensor.iter().map(|(k, v)| format!("{k} = {v}")));
        if !cfg.extra.trim().is_empty() {
            set.push(cfg.extra.trim().to_string());
        }
        let of = Of {
            name: name.and_then(|s| s["name"].as_str()).unwrap_or(""),
            file: file.map(|f| f.to_string_lossy().into_owned()),
            conds: self.ana_conds(cfg),
            positions: self.d.pos.at.lines(self.d.doc.truth_ref()),
        };
        PrintDoc::new(&cfg.cmd, of, &set)
    }

    /// 印刷を頼んだ図を [`crate::figure_view`] が紙の図（SVG）にしていれば、ページを開く
    pub(super) fn print_page(&mut self, ctx: &egui::Context, id: u64) {
        let Some(svg) = crate::figure_view::take_page(ctx, id) else {
            return;
        };
        if let Some(s) = self.print_shot.take_if(|s| s.id == id) {
            let mut doc = s.doc;
            doc.svg = Some(svg);
            doc.notes = self.figure_notes(ctx, id);
            self.finish_print(ctx, &s.cmd, doc);
        }
    }

    /// 印刷の HTML を開く
    pub(super) fn finish_print(&mut self, ctx: &egui::Context, cmd: &str, doc: PrintDoc) {
        let html = doc.html();
        match crate::print::open(ctx, cmd, html) {
            Ok(Some(p)) => self.info(trf("Opened the print page {}", &[&p.display()])),
            Ok(None) => self.info(tr("Opened the print page")),
            Err(e) => self.fail(e),
        }
    }
}

/// 印刷を頼んだ図（パネル id）なら、写しが届くまで明るいテーマで描く（紙に刷るので）。写しは図を描く窓に頼む
pub(super) fn print_look(shot: &mut Option<PrintShot>, ui: &mut Ui, id: u64) {
    let Some(s) = shot.as_mut().filter(|s| s.id == id) else {
        return;
    };
    if !std::mem::replace(&mut s.asked, true) {
        s.passes = 0;
        lensbench_gui_kit::image_util::request_screenshot(ui.ctx());
    }
    *ui.visuals_mut() = ui.ctx().style_of(egui::Theme::Light).visuals.clone();
    // 指している所の値や道具を写し込まない（色は薄めない）
    ui.visuals_mut().disabled_alpha = 1.0;
    ui.disable();
    let r = ui.available_rect_before_wrap();
    ui.painter().rect_filled(r, 0.0, ui.visuals().window_fill());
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
