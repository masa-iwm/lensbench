//! 系の設定・物体・解析のパネル（app.rs から分けた）

use super::*;

impl Core {
    /// 視野の表示（`(x, y)`）。系の要約の視野が変わったときだけ作り直す（系・解析のパネルが毎フレーム使う。
    /// 比べるのは数だけなので、要約を差し替えた経路を問わない）
    pub(super) fn field_labels(&self) -> std::rc::Rc<[String]> {
        let xy = |f: &Value| [f[0].as_f64().unwrap_or(0.0), f[1].as_f64().unwrap_or(0.0)];
        let src: &[Value] = self
            .d
            .sys
            .summary
            .as_ref()
            .and_then(|s| s["fields"].as_array())
            .map_or(&[], Vec::as_slice);
        {
            let c = self.d.field_labels_cache.borrow();
            if c.0.len() == src.len() && c.0.iter().zip(src).all(|(a, f)| *a == xy(f)) {
                return c.1.clone();
            }
        }
        let pts: Vec<[f64; 2]> = src.iter().map(xy).collect();
        let labels: std::rc::Rc<[String]> = pts
            .iter()
            .map(|p| format!("({}, {})", fmt_num(p[0]), fmt_num(p[1])))
            .collect();
        *self.d.field_labels_cache.borrow_mut() = (pts, labels.clone());
        labels
    }

    /// 系の要約（大きな数）とパラメータ
    pub(super) fn system_ui(&mut self, ui: &mut Ui) {
        let weak = theme::weak_text(ui.visuals());
        let Some(sum) = self.d.sys.summary.as_ref().map(|s| {
            (
                s["name"].as_str().unwrap_or_default().to_string(),
                s["surfaces"].to_string(),
            )
        }) else {
            return self.system_empty_ui(ui, weak);
        };
        egui::ScrollArea::vertical().show(ui, |ui| {
            let (name, surfaces) = sum;
            if !name.is_empty() {
                ui.label(RichText::new(name).strong());
            }
            ui.add_space(4.0);
            let card = |ui: &mut Ui, label: &str, v: Option<f64>, unit: &str, digits: f64| {
                egui::Frame::group(ui.style())
                    .fill(ui.visuals().faint_bg_color)
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(label).small().color(weak));
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(
                                    v.map(|x| fmt_num((x * digits).round() / digits))
                                        .unwrap_or("—".into()),
                                )
                                .size(19.0)
                                .monospace()
                                .strong(),
                            );
                            if !unit.is_empty() {
                                ui.label(RichText::new(unit).small().color(weak));
                            }
                        });
                    });
            };
            for row in [
                [
                    (tr("Focal length"), self.info_num("effl"), "mm", 1e3),
                    (tr("Working F/#"), self.info_num("wfno"), "", 1e3),
                ],
                [
                    (tr("Image space NA"), self.info_num("image_na"), "", 1e4),
                    (tr("Total track"), self.info_num("total_track"), "mm", 1e3),
                ],
            ] {
                ui.columns(2, |cols| {
                    for (ui, (l, v, u, d)) in cols.iter_mut().zip(row) {
                        card(ui, l, v, u, d);
                    }
                });
            }
            ui.add_space(4.0);
            let fields = self.field_labels();
            egui::Grid::new("summary")
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    // 値は折り返す（視野が多くてもパネルの右で切れない）
                    let mut row = |k: &str, v: RichText| {
                        ui.label(RichText::new(k).color(weak));
                        ui.add(egui::Label::new(v).wrap());
                        ui.end_row();
                    };
                    let n = |x: Option<f64>| {
                        x.map(|x| fmt_num((x * 1e4).round() / 1e4))
                            .unwrap_or("—".into())
                    };
                    row(
                        tr("Entrance pupil diameter [mm]"),
                        RichText::new(n(self.info_num("epd"))),
                    );
                    row(
                        tr("Paraxial image height [mm]"),
                        RichText::new(n(self.info_num("paraxial_image_height"))),
                    );
                    row(tr("Number of surfaces"), RichText::new(surfaces));
                    row(tr("Fields"), RichText::new(fields.join(" ")));
                });
            // 波長（色付き）
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr("Wavelengths [µm]")).color(weak));
                let p = self.primary();
                for (i, w) in self.waves_um().iter().enumerate() {
                    let t = RichText::new(fmt_num(*w)).color(theme::wave_color(*w));
                    ui.label(if i + 1 == p {
                        t.strong().underline()
                    } else {
                        t
                    });
                }
            });
            ui.separator();
            self.params_ui(ui, weak);
        });
    }

    /// 系を開いていないときのシステムのパネル: 開く・最近のファイル
    fn system_empty_ui(&mut self, ui: &mut Ui, weak: Color32) {
        ui.add_space(8.0);
        ui.label(tr(
            "Open a system file (.zmx or project .json), or drop it onto the window.",
        ));
        ui.label(tr("To combine catalog lenses, go to the Catalog panel."));
        if ui.button(tr("Open… (Ctrl+O)")).clicked() {
            self.msgs.push(Msg::Open);
        }
        if !self.s.recent.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new(tr("Recent files")).small().color(weak));
            for f in self.s.recent.clone().iter().take(6) {
                // ファイル > 最近のファイルと同じ親のフォルダとファイルの名前（system.zmx だけでは見分けられない）
                if ui
                    .link(super::menus::recent_label(f))
                    .on_hover_text(f)
                    .clicked()
                {
                    self.msgs.push(Msg::OpenFile(PathBuf::from(f)));
                }
            }
        }
    }

    /// 見るパラメータ（値を変えると開いている解析を計算し直す）と読み直し
    fn params_ui(&mut self, ui: &mut Ui, weak: Color32) {
        ui.label(RichText::new(tr("Parameters")).small().strong().color(weak));
        ui.label(
            RichText::new(tr(
                "Changing a value recomputes the open analyses right away (↑↓ keys also work)",
            ))
            .small()
            .color(weak),
        );
        let mut remove = None;
        for (i, p) in self.d.ses.params.iter().enumerate() {
            ui.horizontal(|ui| {
                let lbl = ui.label(RichText::new(p).monospace());
                match self.d.sys.param_vals.get(p).copied() {
                    Some(mut x) => {
                        let r = ui
                            .add(lensbench_gui_kit::widgets::Num::new(&mut x).max_decimals(8))
                            .labelled_by(lbl.id);
                        if r.changed() {
                            self.msgs.push(Msg::SetParam(p.clone(), x));
                        }
                    }
                    None => {
                        ui.weak("—");
                    }
                }
                if ui.small_button("✖").on_hover_text(tr("Remove")).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.msgs.push(Msg::RemoveParam(i));
        }
        ui.horizontal_wrapped(|ui| {
            let sys = self.param_sys();
            let (_, enter) = crate::param_pick::edit_pick(
                ui,
                &mut self.d.new_param,
                120.0,
                "3.t · STOP.r · G1.shift",
                &sys,
                crate::param_pick::Set::Any,
            );
            if (ui.button(tr("+ Add parameter")).clicked() || enter)
                && !self.d.new_param.trim().is_empty()
            {
                let p = self.d.new_param.trim().to_string();
                self.msgs.push(Msg::AddParam(p));
                self.d.new_param.clear();
            }
        });
        ui.label(
            RichText::new(tr(
                "Names are the same as in Python and serve (3.t, STOP.r, G1.shift, …)",
            ))
            .small()
            .color(weak),
        );
        if ui
            .button(tr("Reload"))
            .on_hover_text(tr("Reload (discard changed values)"))
            .clicked()
        {
            self.msgs.push(Msg::Reload);
        }
    }

    /// 解析の引数の欄に並べる項目（視野・波長を上で選ぶ解析はそれを除く。図に要る引数は図のときは GUI が足すので除く）。
    /// 解析パネルごとに毎フレーム呼ぶので、引数の一覧は写さずに並べる項目の番号だけ持つ
    pub(super) fn shown_specs(&self, cfg: &AnaCfg) -> ShownSpecs {
        let object = crate::ext::get(&cfg.cmd).and_then(|a| a.object);
        let sel = layout::takes_sel(&cfg.cmd);
        let fig = cfg.view == View::Figure;
        let all = argform::analysis_specs(&cfg.cmd);
        let keep = all
            .iter()
            .enumerate()
            // 結果の書き出し（save）は「JSON をコピー」で足りるので出さない
            // 設定のオブジェクトの引数（とそのファイル）は下の欄（JSON を読む）で
            .filter(|(_, s)| s.name != "save" && !object.is_some_and(|o| o.covers(&s.name)))
            .filter(|(_, s)| !(sel && (s.name == "field" || s.name == "wave")))
            .filter(|(_, s)| {
                !(fig
                    && matches!(
                        (cfg.cmd.as_str(), s.name.as_str()),
                        ("wavefront", "map")
                            | ("interference" | "pop" | "pop-beam", "grid")
                            | ("pop-beam", "zernike")
                    ))
            })
            .map(|(i, _)| i)
            .collect();
        // GUI が既定で足す周波数は欄の薄い字に
        let freqs = matches!(cfg.cmd.as_str(), "mtf-field" | "mtf-focus")
            .then(|| all.iter().find(|s| s.name == "freqs"))
            .flatten()
            .map(|s| argform::ArgSpec {
                default: json!(figures::default_freqs(self.cutoff())),
                required: false,
                ..s.clone()
            });
        ShownSpecs { all, keep, freqs }
    }

    /// 上の行の「⚙ 設定」（開閉と変えた数）と「すべて既定に」。計算し直すなら true
    pub(super) fn args_head(&self, ui: &mut Ui, cfg: &mut AnaCfg) -> bool {
        let shown = self.shown_specs(cfg);
        let set = shown
            .iter()
            .filter(|s| cfg.args.contains_key(&s.name))
            .count()
            + cfg.sensor.len()
            + usize::from(!cfg.extra.trim().is_empty());
        // 変えた数はボタンの中の小さい印にして幅を変えない（押そうとした欄が動かない）
        let head = if set > 0 {
            format!("{} ●{set}", tr("⚙ Settings"))
        } else {
            tr("⚙ Settings").to_string()
        };
        let mut rerun = false;
        let font = egui::TextStyle::Button.resolve(ui.style());
        let w = ui.fonts_mut(|f| {
            f.layout_no_wrap(format!("{} ●99", tr("⚙ Settings")), font, Color32::WHITE)
                .size()
                .x
        }) + 2.0 * ui.spacing().button_padding.x;
        let tip = if set > 0 {
            trf("Open / close the analysis settings ({} changed)", &[&set])
        } else {
            tr("Show or hide the analysis settings").to_string()
        };
        if ui
            .add_sized(
                [w, ui.spacing().interact_size.y],
                egui::Button::selectable(cfg.args_open, head),
            )
            .on_hover_text(tip)
            .clicked()
        {
            cfg.args_open = !cfg.args_open;
        }
        if ui
            .add_enabled(set > 0, egui::Button::new("↺").small())
            .on_hover_text(tr("Reset all"))
            .clicked()
        {
            cfg.args.clear();
            cfg.sensor.clear();
            cfg.extra.clear();
            rerun = true;
        }
        rerun
    }

    /// 解析の設定の欄、拡張の解析なら設定のオブジェクトの欄、詳細（追加の引数の JSON）。計算し直すなら true
    pub(super) fn args_body(&mut self, ui: &mut Ui, id: u64, cfg: &mut AnaCfg) -> bool {
        let mut rerun = false;
        let specs = self.shown_specs(cfg);
        let shown: Vec<&argform::ArgSpec> = specs.iter().collect();
        let object = crate::ext::get(&cfg.cmd).and_then(|a| a.object);
        let weak = theme::weak_text(ui.visuals());
        if shown.is_empty() && object.is_none() {
            ui.weak(tr("This analysis has no settings"));
        } else if argform::form(ui, ("a", id), &shown, &mut cfg.args) {
            rerun = true;
        }
        if let Some(o) = object {
            if self.object_ui(ui, id, cfg, &o) {
                rerun = true;
            }
        }
        let extra_set = !cfg.extra.trim().is_empty();
        egui::CollapsingHeader::new(RichText::new(tr("Advanced (extra arguments as JSON)")).small().color(weak))
            .id_salt(("args-extra", id))
            .default_open(extra_set)
            .show(ui, |ui| {
                let r = ui
                    .add(
                        egui::TextEdit::singleline(&mut cfg.extra)
                            .hint_text("{\"freqs\": [10, 20]}")
                            .desired_width(f32::INFINITY),
                    )
                    .on_hover_text(tr(
                        "The CLI arguments as JSON (_ in keys becomes -; see analyze in docs/serve.md). Overrides the fields",
                    ));
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    rerun = true;
                }
            });
        rerun
    }

    /// 設定のオブジェクトの欄（拡張の解析の [`crate::ext::ObjectArg`]: センサの設定など）。JSON に保存・読込できる
    pub(super) fn object_ui(
        &mut self,
        ui: &mut Ui,
        id: u64,
        cfg: &mut AnaCfg,
        o: &crate::ext::ObjectArg,
    ) -> bool {
        let chosen = o.chosen_plugin(&cfg.cmd, &cfg.args);
        let specs = argform::object_specs(o, chosen.as_deref());
        let mut changed = false;
        ui.separator();
        ui.horizontal(|ui| {
            match &chosen {
                Some(p) => ui.strong(format!("{} ({p})", tr(o.title))),
                None => ui.strong(tr(o.title)),
            };
            let start = ui
                .small_button(tr("Load JSON…"))
                .on_hover_text(tr("JSON with the same items as the fields"))
                .clicked();
            // パネルの番号で区別する（ui.id() は兄弟の Ui で同じになる）
            let key = format!("object-{}-{id}", o.arg);
            {
                if let Some(p) = crate::files::open(&key, start, || {
                    crate::files::FileDialog::new().add_filter("JSON", &["json"])
                }) {
                    match lensbench_core::vfs::read_to_string(&p)
                        .map_err(|e| e.to_string())
                        .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()))
                    {
                        Ok(v) => {
                            let f = argform::flatten(&v);
                            let unknown: Vec<&str> = f
                                .keys()
                                .filter(|k| !specs.iter().any(|s| &s.name == *k))
                                .map(String::as_str)
                                .collect();
                            if unknown.is_empty() {
                                cfg.sensor = f;
                                changed = true;
                            } else {
                                self.fail(trf(
                                    "{}: unknown items {}",
                                    &[&p.display(), &unknown.join(", ")],
                                ));
                            }
                        }
                        Err(e) => self.fail(format!("{}: {e}", p.display())),
                    }
                }
            }
            if ui.small_button(tr("Save JSON…")).clicked() {
                match argform::to_map(&specs, &cfg.sensor) {
                    Ok(m) => {
                        let t =
                            serde_json::to_string_pretty(&argform::nest(&m)).unwrap_or_default();
                        let d = crate::files::FileDialog::new()
                            .add_filter("JSON", &["json"])
                            .set_file_name(o.file_name);
                        self.save_as(d, move |c, p| c.write_reported(&p, t + "\n"));
                    }
                    Err(e) => self.fail(e),
                }
            }
        });
        ui.label(
            RichText::new(tr(o.note))
                .small()
                .color(theme::weak_text(ui.visuals())),
        );
        let mut done = vec![false; specs.len()];
        let mut groups: Vec<(String, &str, Vec<usize>)> = Vec::new();
        for (prefix, title) in o.groups {
            let idx: Vec<usize> = (0..specs.len())
                .filter(|&k| !done[k] && specs[k].name.starts_with(prefix))
                .collect();
            for &k in &idx {
                done[k] = true;
            }
            groups.push((prefix.to_string(), tr(title), idx));
        }
        let rest: Vec<usize> = (0..specs.len()).filter(|&k| !done[k]).collect();
        groups.push((String::new(), tr("Other"), rest));
        for (gi, (prefix, title, idx)) in groups.iter().enumerate() {
            if idx.is_empty() {
                continue;
            }
            let group: Vec<&argform::ArgSpec> = idx.iter().map(|&k| &specs[k]).collect();
            let n = group
                .iter()
                .filter(|s| cfg.sensor.contains_key(&s.name))
                .count();
            let title = if n > 0 {
                format!("{title} ({n})")
            } else {
                title.to_string()
            };
            egui::CollapsingHeader::new(title)
                .id_salt(("object", id, prefix.as_str()))
                .default_open(gi == 0)
                .show(ui, |ui| {
                    if argform::form(ui, ("s", id, prefix.as_str()), &group, &mut cfg.sensor) {
                        changed = true;
                    }
                });
        }
        changed
    }

    /// 解析の種類の選択: 群に分けた一覧と、打って絞り込む欄（Enter で最初の候補）
    pub(super) fn analysis_picker(ui: &mut Ui, id: u64, cfg: &mut AnaCfg) {
        let fkey = egui::Id::unique(("ana-filter", id));
        let r = egui::ComboBox::from_id_salt(("cmd", id))
            .selected_text(layout::analysis_label(&cfg.cmd))
            .height(480.0)
            .show_ui(ui, |ui| {
                let mut q: String = ui.data(|d| d.get_temp(fkey)).unwrap_or_default();
                let te = ui.add(
                    egui::TextEdit::singleline(&mut q)
                        .hint_text(tr("Filter…"))
                        .desired_width(200.0),
                );
                // 開いたときに絞り込みの欄へ
                if !ui.data(|d| d.get_temp::<bool>(fkey.with("f")).unwrap_or(false)) {
                    te.request_focus();
                    ui.data_mut(|d| d.insert_temp(fkey.with("f"), true));
                }
                let ql = q.to_lowercase();
                let hit = |c: &str, l: &'static str| {
                    ql.is_empty()
                        || c.to_lowercase().contains(&ql)
                        || tr(l).to_lowercase().contains(&ql)
                        || layout::analysis_help(c)
                            .is_some_and(|h| tr(h).to_lowercase().contains(&ql))
                };
                let mut list: Vec<(&str, &str)> = layout::analyses()
                    .into_iter()
                    .filter(|(c, l, _)| hit(c, l))
                    .map(|(c, l, _)| (c, l))
                    .collect();
                list.sort_by_key(|(c, _)| {
                    let g = layout::analysis_group(c);
                    layout::ANALYSIS_GROUPS.iter().position(|x| *x == g)
                });
                if te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    if let Some((c, _)) = list.first() {
                        cfg.cmd = c.to_string();
                        egui::Popup::close_all(ui.ctx());
                    }
                }
                ui.data_mut(|d| d.insert_temp(fkey, q.clone()));
                let weak = theme::weak_text(ui.visuals());
                let mut last = "";
                for (c, l) in &list {
                    let g = layout::analysis_group(c);
                    if g != last {
                        ui.label(RichText::new(tr(g)).small().color(weak));
                        last = g;
                    }
                    let r = ui.selectable_value(&mut cfg.cmd, c.to_string(), tr(l));
                    if let Some(h) = layout::analysis_help(c) {
                        r.on_hover_text(tr(h));
                    }
                }
                if list.is_empty() {
                    ui.weak(tr("No matching analysis"));
                }
            });
        let r = {
            // 閉じたら絞り込みを忘れる
            if r.inner.is_none() {
                ui.data_mut(|d| {
                    d.remove::<String>(fkey);
                    d.remove::<bool>(fkey.with("f"));
                });
            }
            r.response.accessible_name(tr("Analysis"))
        };
        if let Some(h) = layout::analysis_help(&cfg.cmd) {
            r.on_hover_text(tr(h));
        }
    }

    pub(super) fn analysis_ui(&mut self, ui: &mut Ui, id: u64, cfg: &mut AnaCfg) {
        if self.d.sys.summary.is_none() {
            ui.weak(tr("Open a system to analyze it."));
            return;
        }
        let nf = self.n_fields();
        let waves = self.waves_um();
        let fields = self.field_labels();
        let before = cfg.clone();
        let mut rerun = false;
        ui.horizontal_wrapped(|ui| {
            Self::analysis_picker(ui, id, cfg);
            // 視野・波長の 2 つの選択は 1 つの塊なので、行の残りに入らなければ先に折り返す（塊の中で折り返すと右が切れる）
            let need = lensbench_gui_kit::widgets::combos_width(ui, 2, 60.0);
            lensbench_gui_kit::widgets::wrap_before(ui, need);
            ui.add_enabled_ui(layout::takes_sel(&cfg.cmd), |ui| {
                let fname = |i: usize| match fields.get(i - 1) {
                    Some(f) => trf("Field {} {}", &[&i, f]),
                    None => trf("Field {}", &[&i]),
                };
                egui::ComboBox::from_id_salt(("field", id))
                    .selected_text(if cfg.field == 0 {
                        tr("All fields").to_string()
                    } else {
                        fname(cfg.field)
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut cfg.field, 0, tr("All fields"));
                        for i in 1..=nf {
                            ui.selectable_value(&mut cfg.field, i, fname(i));
                        }
                    }).response.accessible_name(tr("Field"));
                let wname = |i: usize| match waves.get(i - 1) {
                    Some(w) => trf("Wave {} {} µm", &[&i, &fmt_num(*w)]),
                    None => trf("Wave {}", &[&i]),
                };
                egui::ComboBox::from_id_salt(("wave", id))
                    .selected_text(if cfg.wave == 0 {
                        tr("Polychromatic").to_string()
                    } else {
                        wname(cfg.wave)
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut cfg.wave, 0, tr("Polychromatic"));
                        for i in 1..=waves.len() {
                            let w = waves[i - 1];
                            ui.selectable_value(
                                &mut cfg.wave,
                                i,
                                RichText::new(wname(i)).color(theme::wave_color(w)),
                            );
                        }
                    }).response.accessible_name(tr("Wavelength"));
            });
            ui.checkbox(&mut cfg.live, tr("Auto"))
                .on_hover_text(tr("Recompute when the system changes"));
            // 比べる相手（ほかの文書が開いているときだけ。相手を閉じたら無しに戻す）
            let choices = self.compare_choices();
            if cfg.compare.is_some_and(|o| !choices.iter().any(|c| c.0 == o)) {
                cfg.compare = None;
            }
            if !choices.is_empty() {
                let name = cfg
                    .compare
                    .and_then(|o| choices.iter().find(|c| c.0 == o))
                    .map_or_else(|| tr("None").to_string(), |c| c.1.clone());
                egui::ComboBox::from_id_salt(("compare", id))
                    .selected_text(trf("Compare: {}", &[&name]))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut cfg.compare, None, tr("None"));
                        for (o, n) in &choices {
                            ui.selectable_value(&mut cfg.compare, Some(*o), n);
                        }
                    })
                    .response
                    .on_hover_text(tr(
                        "Overlay the same analysis of another open document (its curves are dotted)",
                    ))
                    .accessible_name(tr("Compare with"));
            }
            if ui
                .button(tr("▶ Compute"))
                .on_hover_text(tr(
                    "Compute this analysis with the current settings (F5 computes all open analyses)",
                ))
                .clicked()
            {
                rerun = true;
            }
            rerun |= self.args_head(ui, cfg);
            rerun |= self.ana_menu(ui, id, cfg);
        });
        ui.separator();
        if cfg.args_open {
            let rect = ui.available_rect_before_wrap();
            if split::side_by_side(rect.width(), rect.height()) {
                // 横に広いパネル: 設定を左、結果を右に（境はドラッグ）
                let (mut a, mut b) = split::two(ui, ("ana-args", id), (0.4, 0.35), 220.0);
                egui::ScrollArea::vertical()
                    .id_salt(("args", id))
                    .auto_shrink([false, false])
                    .show(&mut a, |ui| rerun |= self.args_body(ui, id, cfg));
                self.result_ui(&mut b, id, cfg);
            } else {
                egui::ScrollArea::vertical()
                    .id_salt(("args", id))
                    .max_height(ui.available_height() * 0.45)
                    .show(ui, |ui| rerun |= self.args_body(ui, id, cfg));
                ui.separator();
                self.result_ui(ui, id, cfg);
            }
        } else {
            self.result_ui(ui, id, cfg);
        }
        // 設定を変えたら計算し直す（追加の引数は Enter か計算ボタン）
        if rerun
            || cfg.cmd != before.cmd
            || cfg.field != before.field
            || cfg.wave != before.wave
            || (cfg.view != before.view
                && (cfg.cmd == "spot" || crate::figures::needs_figure_params(&cfg.cmd)))
            || (cfg.cmd == "spot" && cfg.compare.is_some() != before.compare.is_some())
        {
            self.msgs.push(Msg::Analyze(id));
        }
    }
}

/// [`Core::shown_specs`] の答え: 解析の引数の一覧（共有）と、並べる項目の番号。周波数は既定を GUI のものに変えた写し
pub(super) struct ShownSpecs {
    all: std::sync::Arc<[argform::ArgSpec]>,
    keep: Vec<usize>,
    freqs: Option<argform::ArgSpec>,
}

impl ShownSpecs {
    pub(super) fn iter(&self) -> impl Iterator<Item = &argform::ArgSpec> {
        self.keep.iter().map(|&i| {
            let s = &self.all[i];
            match &self.freqs {
                Some(f) if s.name == "freqs" => f,
                _ => s,
            }
        })
    }
}

/// 視野の表示の写し（元の視野の座標と、表示の文字列）
pub(super) type FieldLabels = (Vec<[f64; 2]>, std::rc::Rc<[String]>);
