//! 上の帯のメニュー・コマンドパレット・操作の実行（app.rs から分けた）

use super::*;

impl App {
    /// パレットの項目
    pub(super) fn palette_items(&self) -> Vec<Item<Msg>> {
        let mut v = Vec::new();
        let mut push = |label: String, hint: &str, cmd: Msg| {
            v.push(Item {
                label,
                hint: hint.into(),
                danger: matches!(cmd, Msg::New | Msg::Reload),
                cmd,
            })
        };
        push(
            tr("New (clear the combination)").into(),
            "new ctrl+n",
            Msg::New,
        );
        push(
            tr("Open a system file…").into(),
            "open file ctrl+o",
            Msg::Open,
        );
        push(
            tr("New tab (Ctrl+T)").into(),
            "new tab document ctrl+t",
            Msg::Doc(super::doc::DocAct::New),
        );
        push(
            tr("Open in this tab…").into(),
            "open file tab replace",
            Msg::Doc(super::doc::DocAct::OpenHere),
        );
        if self.c.doc_count() > 1 {
            push(
                tr("Next tab").into(),
                "next tab document",
                Msg::Doc(super::doc::DocAct::Cycle(false)),
            );
            push(
                tr("Previous tab").into(),
                "previous tab document",
                Msg::Doc(super::doc::DocAct::Cycle(true)),
            );
        }
        push(
            tr("Close tab (Ctrl+W)").into(),
            "close tab document ctrl+w",
            Msg::Doc(super::doc::DocAct::Close(self.c.d.id)),
        );
        push(
            tr("Close all (Ctrl+Shift+W)").into(),
            "close all tabs files documents ctrl+shift+w",
            Msg::Doc(super::doc::DocAct::CloseAll),
        );
        push(
            tr("Undo (Ctrl+Z)").into(),
            "undo ctrl+z",
            Msg::Undo(true, 1),
        );
        push(
            tr("Redo (Ctrl+Y)").into(),
            "redo ctrl+y ctrl+shift+z",
            Msg::Undo(false, 1),
        );
        push(tr("Reload the system").into(), "reload", Msg::Reload);
        // 実行系。設定はそれぞれのパネルのまま
        if self.c.d.sys.summary.is_some() {
            for (k, words) in [
                (RunKind::Optimize, "run optimize opt"),
                (RunKind::Swap, "run swap search catalog"),
                (RunKind::Zoom, "run solve zoom track"),
                (
                    RunKind::Tolerance,
                    "run tolerance tolerancing tol monte carlo",
                ),
                (RunKind::Thermal, "run make thermal temperature"),
                (RunKind::Nsc, "run non-sequential trace nsc"),
                (RunKind::Pst, "run stray light pst"),
                (RunKind::Ghost, "run ghost double bounce"),
            ] {
                push(
                    trf("Run with the current settings: {}", &[&tr(k.label())]),
                    words,
                    Msg::Run(RunAct::Open(k)),
                );
            }
        }
        // 系を開いていなくても流せる
        #[cfg(not(target_arch = "wasm32"))]
        push(
            trf("Run with the current settings: {}", &[&tr("Script")]),
            "run script python macro",
            Msg::Run(RunAct::Open(RunKind::Script)),
        );
        if self.c.d.loc.file.is_some() && self.c.d.layout_data.is_some() {
            push(
                tr("Image at paraxial focus").into(),
                "focus image paraxial",
                Msg::FocusImage,
            );
        }
        push(
            tr("Recompute all open analyses").into(),
            "run all f5",
            Msg::RunAll,
        );
        push(
            tr("Export to .zmx…").into(),
            "write zmx export",
            Msg::WriteZmx,
        );
        push(
            tr("System report (HTML)…").into(),
            "report prescription print pdf html",
            Msg::Report,
        );
        push(
            tr("System summary (Excel)…").into(),
            "excel xlsx workbook spreadsheet report summary",
            Msg::ReportExcel,
        );
        push(
            tr("Report order…").into(),
            "report order layout sections sheets excel customize",
            Msg::ReportOrder,
        );
        push(
            tr("Element drawings (ISO 10110)…").into(),
            "drawing iso 10110 element asphere print",
            Msg::Drawing,
        );
        push(tr("Save (Ctrl+S)").into(), "save ctrl+s", Msg::Save(false));
        push(
            tr("Save As… (Ctrl+Shift+S)").into(),
            "save as ctrl+shift+s",
            Msg::Save(true),
        );
        push(
            record_label(self.c.rec.is_some()).into(),
            "record operations macro",
            Msg::Record,
        );
        push(
            tr("Replay recorded operations…").into(),
            "replay operations macro",
            Msg::Replay,
        );
        for k in add_kinds() {
            let t = Pane {
                id: 0,
                kind: k.clone(),
            }
            .title();
            let hint = match k.tool() {
                Some(t) => format!("add panel {}", t.keywords),
                None => match &k {
                    Kind::Analysis(a) => format!("add panel {}", a.cmd),
                    _ => String::new(),
                },
            };
            let label = if k.single() {
                trf("Show panel: {}", &[&t])
            } else {
                trf("Add panel: {}", &[&t])
            };
            push(label, &hint, Msg::Add(k));
        }
        for p in self.c.d.lay.areas.tabs() {
            let name = match (&p.kind, p.kind.tool()) {
                (Kind::Analysis(a), _) => a.cmd.clone(),
                (_, Some(t)) => t.name.to_string(),
                _ => String::new(),
            };
            push(
                trf("Go to panel: {}", &[&p.title()]),
                &format!("go focus panel {name}"),
                Msg::Focus(p.id),
            );
            push(
                format!(
                    "{}: {}",
                    detach_label(cfg!(target_arch = "wasm32")),
                    p.title()
                ),
                &format!("window monitor detach {name}"),
                Msg::ToWindow(p.id, None),
            );
        }
        for p in Preset::ALL {
            push(
                trf("Workspace: {}", &[&p.label()]),
                "layout preset",
                Msg::Preset(p),
            );
        }
        for a in layout::Area::ALL.into_iter().filter(|a| a.foldable()) {
            let folded = self.c.s.frame.is_folded(a);
            if !folded && !self.c.s.frame.can_fold(a) {
                continue;
            }
            let label = if folded {
                trf("Open area: {}", &[&tr(a.name())])
            } else {
                trf("Collapse area: {}", &[&tr(a.name())])
            };
            push(
                label,
                "area fold collapse open panel",
                Msg::FoldArea(a, !folded),
            );
        }
        for (k, t) in self.window_list() {
            push(
                trf("Go to window: {}", &[&t]),
                "go focus separate window",
                Msg::RaiseWindow(k),
            );
        }
        for a in layout::Area::ALL {
            let away = self.c.s.frame.is_away(a);
            let label = if away {
                trf("Area back to main window: {}", &[&tr(a.name())])
            } else {
                trf("Area to a separate window: {}", &[&tr(a.name())])
            };
            push(
                label,
                "area window separate detach main back",
                Msg::AreaWindow(a, !away),
            );
        }
        for a in layout::Area::ALL {
            if self.c.s.frame.is_away(a) {
                continue;
            }
            let label = if self.areas_ui.zoomed == Some(a) {
                trf("Restore area: {}", &[&tr(a.name())])
            } else {
                trf("Enlarge area: {}", &[&tr(a.name())])
            };
            push(
                label,
                "area enlarge maximize zoom restore",
                Msg::ZoomArea(a),
            );
        }
        push(
            tr("Reset area sizes").into(),
            "area size reset layout",
            Msg::ResetAreas,
        );
        push(
            tr("Theme: dark").into(),
            "theme dark",
            Msg::Theme(Mode::Dark),
        );
        push(
            tr("Theme: light").into(),
            "theme light",
            Msg::Theme(Mode::Light),
        );
        push(
            tr("Theme: follow the OS").into(),
            "theme system",
            Msg::Theme(Mode::System),
        );
        for i in 0..colors::ACCENTS.len() {
            push(
                trf("Accent color {}", &[&(i + 1)]),
                "accent color",
                Msg::Accent(i),
            );
        }
        for l in Lang::ALL {
            push(trf("Language: {}", &[&l.label()]), "language", Msg::Lang(l));
        }
        push(
            tr("Catalog folders…").into(),
            "folders settings",
            Msg::Folders,
        );
        push(tr("Keyboard shortcuts").into(), "help keys f1", Msg::Help);
        for f in &self.c.s.recent {
            push(
                trf("Recent file: {}", &[f]),
                "recent",
                Msg::OpenFile(PathBuf::from(f)),
            );
        }
        v
    }

    /// 狭い画面の上の帯: 計算・元に戻す・やり直す・探す・メニューを 1 列にし、入らない分は横に送る。
    /// 開いているファイルの名前はブラウザのタブの題に出る
    fn header_narrow(&mut self, ctx: &egui::Context, ui: &mut Ui, cmd: &mut Option<Msg>) {
        let accent = theme::accent(&self.c.s.look);
        egui::ScrollArea::horizontal()
            .id_salt("narrow-header")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(36.0);
                    logo(ui, 22.0, accent);
                    let run = egui::Button::new(
                        RichText::new(tr("▶ Compute"))
                            .strong()
                            .color(Color32::from_rgb(6, 18, 28)),
                    )
                    .fill(accent);
                    if ui
                        .add_enabled(self.c.d.sys.summary.is_some(), run)
                        .clicked()
                    {
                        *cmd = Some(Msg::RunAll);
                    }
                    self.c.run_button(ui, 0.0, None);
                    for (back, icon) in [(true, ["↶", "<"]), (false, ["↷", ">"])] {
                        let b = egui::Button::new(
                            RichText::new(lensbench_gui_kit::fonts::glyph_or(ui, icon[0], icon[1]))
                                .size(16.0),
                        );
                        if ui.add_enabled(self.c.can_undo(back), b).clicked() {
                            *cmd = Some(Msg::Undo(back, 1));
                        }
                    }
                    let r = ui.button("🔍");
                    self.palette.anchor = Some(r.rect);
                    if r.clicked() {
                        self.open_palette(None);
                    }
                    self.file_menu(ctx, ui, cmd);
                    self.edit_menu(ui, cmd);
                    self.panels_menu(ui, cmd);
                    self.workspace_menu(ui, cmd);
                    self.view_menu(ctx, ui, cmd);
                    self.help_menu(ctx, ui, cmd);
                });
            });
    }

    /// 上の帯: ロゴ、ファイル、メニュー、探す、元に戻す、計算
    pub(super) fn header(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let accent = theme::accent(&self.c.s.look);
        let weak = theme::weak_text(ui.visuals());
        let mut cmd = None;
        if super::narrow::narrow(ctx) {
            self.header_narrow(ctx, ui, &mut cmd);
            if let Some(c) = cmd {
                self.dispatch(ctx, c);
            }
            return;
        }
        ui.horizontal(|ui| {
            ui.set_min_height(36.0);
            logo(ui, 26.0, accent);
            ui.label(RichText::new("lensbench").strong().size(15.0).color(accent));
            {
                self.file_menu(ctx, ui, &mut cmd);
                self.edit_menu(ui, &mut cmd);
                self.panels_menu(ui, &mut cmd);
                self.workspace_menu(ui, &mut cmd);
                self.view_menu(ctx, ui, &mut cmd);
                self.help_menu(ctx, ui, &mut cmd);
            }
            let shown = self.c.d.loc.shown().cloned();
            let dirty = self.c.dirty();
            // 狭い窓では出さない（文書のタブにも同じ名前と印がある）
            if (shown.is_some() || dirty) && ui.available_width() > NAME_ROOM {
                let name = shown
                    .as_ref()
                    .and_then(|f| f.file_name())
                    .map(|x| x.to_string_lossy().into_owned())
                    .unwrap_or_else(|| tr("(unsaved)").to_string());
                let mark = if dirty { " ●" } else { "" };
                let r = ui.label(RichText::new(format!("{name}{mark}")).strong());
                let tip = shown.map(|f| f.display().to_string()).unwrap_or_default();
                if dirty {
                    r.on_hover_text(format!(
                        "{tip}\n{}",
                        tr("● Unsaved changes (Ctrl+S to save)")
                    ));
                } else {
                    r.on_hover_text(tip);
                }
            }
            let custom = crate::chrome::custom(self.c.s.os_titlebar);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if custom {
                    crate::chrome::window_buttons(ui);
                }
                let run = egui::Button::new(
                    RichText::new(tr("▶ Compute (F5)"))
                        .strong()
                        .color(Color32::from_rgb(6, 18, 28)),
                )
                .fill(accent)
                .min_size(egui::vec2(0.0, 28.0));
                if ui
                    .add_enabled(self.c.d.sys.summary.is_some(), run)
                    .clicked()
                {
                    cmd = Some(Msg::RunAll);
                }
                self.c.run_button(ui, 28.0, Some(UNDO_W + 32.0));
                // 入らなければ出さない（左のメニューに重ねない。編集メニューとキーで戻せる）
                let undo = ui.available_width() >= UNDO_W;
                // 1 段の元に戻す・やり直す（読み直すはファイルのメニュー）。押すと何を戻すかをホバーで
                for (back, icon, key) in
                    [(false, ["↷", ">"], "Ctrl+Y"), (true, ["↶", "<"], "Ctrl+Z")]
                        .into_iter()
                        .filter(|_| undo)
                {
                    let next = self.c.undo_list(back).into_iter().next();
                    let tip = match (&next, back) {
                        (Some(n), true) => trf("Undo ({}): {}", &[&key, &n.tip()]),
                        (Some(n), false) => trf("Redo ({}): {}", &[&key, &n.tip()]),
                        (None, true) => tr("Nothing to undo").to_string(),
                        (None, false) => tr("Nothing to redo").to_string(),
                    };
                    if ui
                        .add_enabled(
                            self.c.can_undo(back),
                            egui::Button::new(
                                RichText::new(lensbench_gui_kit::fonts::glyph_or(
                                    ui, icon[0], icon[1],
                                ))
                                .size(16.0),
                            )
                            .min_size(egui::vec2(28.0, 28.0)),
                        )
                        .on_hover_text(tip.clone())
                        .on_disabled_hover_text(tip)
                        .clicked()
                    {
                        cmd = Some(Msg::Undo(back, 1));
                    }
                }
                // 探す欄は残りの幅に合わせて縮める（狭ければ 🔍 だけ。左のメニューに重ねない）
                let room = ui.available_width() - 8.0;
                let label = if room >= 300.0 {
                    format!("🔍  {}    Ctrl K", tr("Search analyses, panels, actions"))
                } else if room >= 150.0 {
                    format!("🔍  {}", tr("Search"))
                } else {
                    "🔍".to_string()
                };
                // 🔍 も入らなければ出さない（ファイル名に重ねない。Ctrl+K で開ける）
                if room >= 32.0 {
                    let search = egui::Button::new(RichText::new(label).color(weak))
                        .min_size(egui::vec2(room.min(300.0), 28.0));
                    let r = ui
                        .add(search)
                        .on_hover_text(tr("Search analyses, panels and commands (Ctrl+K)"));
                    self.palette.anchor = Some(r.rect);
                    if r.clicked() {
                        self.open_palette(None);
                    }
                } else {
                    self.palette.anchor = None;
                }
                if custom {
                    crate::chrome::drag_area(ui);
                }
            });
        });
        if let Some(c) = cmd {
            self.dispatch(ctx, c);
        }
    }

    /// 上の帯の「File」メニュー
    fn file_menu(&mut self, ctx: &egui::Context, ui: &mut Ui, cmd: &mut Option<Msg>) {
        lensbench_gui_kit::widgets::menu::menu_button(ui, tr("File"), |ui| {
            if ui.button(tr("New (Ctrl+N)")).clicked() {
                ui.close();
                *cmd = Some(Msg::New);
            }
            if ui.button(tr("Open… (Ctrl+O)")).clicked() {
                ui.close();
                *cmd = Some(Msg::Open);
            }
            if ui
                .button(tr("Open in this tab…"))
                .on_hover_text(tr("Replace the document of this tab (Open uses a new tab unless this one is empty)"))
                .clicked()
            {
                ui.close();
                *cmd = Some(Msg::Doc(super::doc::DocAct::OpenHere));
            }
            if ui.button(tr("New tab (Ctrl+T)")).clicked() {
                ui.close();
                *cmd = Some(Msg::Doc(super::doc::DocAct::New));
            }
            if ui.button(tr("Close tab (Ctrl+W)")).clicked() {
                ui.close();
                *cmd = Some(Msg::Doc(super::doc::DocAct::Close(self.c.d.id)));
            }
            if ui.button(tr("Close all (Ctrl+Shift+W)")).clicked() {
                ui.close();
                *cmd = Some(Msg::Doc(super::doc::DocAct::CloseAll));
            }
            if !self.c.samples.is_empty() {
                lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Samples"), |ui| {
                    // 見本が多く、窓の下を超えた分は送って選ぶ（menu_button が送る）
                    {
                        // 組合せ・プロジェクト・.zmx の系の間に区切り
                        let group = |f: &str| {
                            if f.contains("/examples/combos/") {
                                0
                            } else if f.ends_with(".json") {
                                1
                            } else {
                                2
                            }
                        };
                        let mut last = None;
                        for f in &self.c.samples {
                            let g = group(f);
                            if last.is_some_and(|l| l != g) {
                                ui.separator();
                            }
                            if last != Some(g) && g == 0 {
                                ui.weak(tr("Combinations (open as a combination)"));
                            }
                            last = Some(g);
                            let name = sample_name(f);
                            if ui.button(name).on_hover_text(f).clicked() {
                                ui.close();
                                *cmd = Some(Msg::OpenFile(PathBuf::from(f)));
                            }
                        }
                    }
                });
            }
            lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Recent files"), |ui| {
                if self.c.s.recent.is_empty() {
                    ui.label(tr("(none)"));
                }
                // 親のフォルダとファイルの名前だけを 1 行で出し、フルパスはホバーで（フルパスはメニューの幅で
                // 区切りごとに折れて縦に長くなる）
                for f in &self.c.s.recent {
                    let b =
                        egui::Button::new(recent_label(f)).wrap_mode(egui::TextWrapMode::Extend);
                    if ui.add(b).on_hover_text(f).clicked() {
                        ui.close();
                        *cmd = Some(Msg::OpenFile(PathBuf::from(f)));
                    }
                }
                if !self.c.s.recent.is_empty() {
                    ui.separator();
                    if ui.button(tr("Clear recent files")).clicked() {
                        ui.close();
                        *cmd = Some(Msg::ClearRecent);
                    }
                }
            });
            if ui
                .add_enabled(
                    self.c.d.loc.file.is_some(),
                    egui::Button::new(tr("Reload (Ctrl+R)")),
                )
                .clicked()
            {
                ui.close();
                *cmd = Some(Msg::Reload);
            }
            ui.separator();
            if ui
                .add_enabled(
                    self.c.d.sys.summary.is_some(),
                    egui::Button::new(tr("Export to .zmx…")),
                )
                .clicked()
            {
                ui.close();
                *cmd = Some(Msg::WriteZmx);
            }
            if ui
                .add_enabled(
                    self.c.d.sys.summary.is_some(),
                    egui::Button::new(tr("System report (HTML)…")),
                )
                .on_hover_text(tr(
                    "Writes the prescription, lenses, catalog parts, cardinal points, layout and main analyses as one HTML file (print it to PDF from a browser)",
                ))
                .clicked()
            {
                ui.close();
                *cmd = Some(Msg::Report);
            }
            if ui
                .add_enabled(
                    self.c.d.sys.summary.is_some(),
                    egui::Button::new(tr("System summary (Excel)…")),
                )
                .on_hover_text(tr(
                    "Writes the system data, states, surfaces, lenses, parts list, cardinal points and analysis tables as one Excel workbook, one sheet each, values at full precision",
                ))
                .clicked()
            {
                ui.close();
                *cmd = Some(Msg::ReportExcel);
            }
            if ui
                .button(tr("Report order…"))
                .on_hover_text(tr(
                    "Choose and order the sections of the system report and the sheets of the Excel workbook, for this document or as the app default",
                ))
                .clicked()
            {
                ui.close();
                *cmd = Some(Msg::ReportOrder);
            }
            if ui
                .add_enabled(
                    self.c.d.sys.summary.is_some(),
                    egui::Button::new(tr("Element drawings (ISO 10110)…")),
                )
                .on_hover_text(tr(
                    "Writes an ISO 10110 drawing of each custom element (catalog parts are left out) as one HTML file: section with dimensions, surface and material table, aspheric terms and departure from the best-fit sphere",
                ))
                .clicked()
            {
                ui.close();
                *cmd = Some(Msg::Drawing);
            }
            if ui
                .add_enabled(
                    self.c.d.sys.summary.is_some(),
                    egui::Button::new(tr("Make thermal configurations…")),
                )
                .on_hover_text(tr(
                    "Makes configurations at other temperatures in the Run panel and exports them as a .zmx (OpticStudio's Make Thermal)",
                ))
                .clicked()
            {
                ui.close();
                *cmd = Some(Msg::FocusKind(Kind::Run(RunKind::Thermal)));
            }
            let can_save = self.c.d.loc.file.is_some() || !self.c.d.doc.view().is_empty();
            // Web 版で Drive・OneDrive から開いたプロジェクトは、保存でそこへ書き戻す（ほかはダウンロード）
            #[cfg(target_arch = "wasm32")]
            let to = (self.c.d.loc.doc_path.as_deref()).and_then(crate::web_cloud::linked_to);
            #[cfg(not(target_arch = "wasm32"))]
            let to: Option<&str> = None;
            let save_label = match to {
                Some(l) => trf("Save to {} (Ctrl+S)", &[&l]),
                None => tr("Save (Ctrl+S)").to_string(),
            };
            if ui
                .add_enabled(can_save, egui::Button::new(save_label))
                .on_hover_text(tr(
                    "A combination is saved with the combination in a project .json (opening it restores the combination). An opened system is saved as a system file",
                ))
                .clicked()
            {
                ui.close();
                *cmd = Some(Msg::Save(false));
            }
            if ui
                .add_enabled(can_save, egui::Button::new(tr("Save As… (Ctrl+Shift+S)")))
                .clicked()
            {
                ui.close();
                *cmd = Some(Msg::Save(true));
            }
            // Web 版: Google Drive・OneDrive（クライアント ID があるときだけ）
            #[cfg(target_arch = "wasm32")]
            for p in crate::web_cloud::providers() {
                let hint = tr(
                    "Signs in within this browser. The app reads and writes only the files you pick or save here",
                );
                if ui
                    .button(trf("Open from {}…", &[&p.label]))
                    .on_hover_text(hint)
                    .clicked()
                {
                    ui.close();
                    crate::web_cloud::open(p);
                }
                if ui
                    .add_enabled(
                        can_save,
                        egui::Button::new(trf("Save as a new file in {}…", &[&p.label])),
                    )
                    .on_hover_text(hint)
                    .clicked()
                {
                    ui.close();
                    crate::web_cloud::set_save_target(p);
                    *cmd = Some(Msg::Save(true));
                }
            }
            ui.separator();
            if ui
                .button(record_label(self.c.rec.is_some()))
                .on_hover_text(tr(
                    "Records the operations that change the document, to replay them later in the same order",
                ))
                .clicked()
            {
                ui.close();
                *cmd = Some(Msg::Record);
            }
            if ui.button(tr("Replay recorded operations…")).clicked() {
                ui.close();
                *cmd = Some(Msg::Replay);
            }
            ui.separator();
            if ui.button(tr("Catalog folders…")).clicked() {
                ui.close();
                *cmd = Some(Msg::Folders);
            }
            #[cfg(target_arch = "wasm32")]
            {
                let (n, b) = crate::web_store::usage();
                if ui
                    .add_enabled(
                        n > 0,
                        egui::Button::new(trf(
                            "Clear files kept in the browser ({} files, {} MB)…",
                            &[&n, &format!("{:.1}", b as f64 / 1e6)],
                        )),
                    )
                    .on_hover_text(tr(
                        "Loaded files and user catalogs stay in the browser after the page is closed",
                    ))
                    .clicked()
                {
                    ui.close();
                    self.c.ask(
                        "lensbench",
                        tr("Delete all loaded files and user catalogs kept in the browser?"),
                        |c, yes| {
                            if yes {
                                crate::web_store::clear();
                                crate::web_store::prune_dirs(
                                    &mut c.s.glass_dirs,
                                    &mut c.s.lens_dirs,
                                );
                                c.refresh_catalog();
                            }
                        },
                    );
                }
            }
            // ブラウザ（Web 版）では閉じられないので出さない
            if cfg!(not(target_arch = "wasm32")) {
                ui.separator();
                if ui.button(tr("Quit")).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        });
    }

    /// 上の帯の「Edit」メニュー
    fn edit_menu(&mut self, ui: &mut Ui, cmd: &mut Option<Msg>) {
        lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Edit"), |ui| {
            let (u, r) = (self.c.can_undo(true), self.c.can_undo(false));
            if ui
                .add_enabled(u, egui::Button::new(tr("Undo (Ctrl+Z)")))
                .clicked()
            {
                ui.close();
                *cmd = Some(Msg::Undo(true, 1));
            }
            if ui
                .add_enabled(r, egui::Button::new(tr("Redo (Ctrl+Y)")))
                .clicked()
            {
                ui.close();
                *cmd = Some(Msg::Undo(false, 1));
            }
            let can = self.c.d.loc.file.is_some() && !self.c.d.doc.view().is_empty();
            if ui
                .add_enabled(can, egui::Button::new(tr("Image at paraxial focus")))
                .on_hover_text(tr(
                    "Set the last air gap to where a thin on-axis ray crosses the axis",
                ))
                .clicked()
            {
                ui.close();
                *cmd = Some(Msg::FocusImage);
            }
            ui.separator();
            // 段の一覧: 選んだ段まで（その段を含めて）まとめて戻す・やり直す
            for (back, title) in [(true, tr("Undo up to")), (false, tr("Redo up to"))] {
                let list = self.c.undo_list(back);
                ui.add_enabled_ui(!list.is_empty(), |ui| {
                    lensbench_gui_kit::widgets::menu::menu_button(ui, title, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(400.0)
                            .show(ui, |ui| {
                                for (i, l) in list.iter().enumerate() {
                                    // 文書を替えた段（新規・開く）の前で区切る（その先は前の文書）
                                    if l.doc && i > 0 {
                                        ui.separator();
                                    }
                                    let label = format!("{}. {}   {}", i + 1, l.title, l.age());
                                    let r = ui.button(label);
                                    let r = if l.details.len() > 1 {
                                        r.on_hover_text(l.tip())
                                    } else {
                                        r
                                    };
                                    if r.clicked() {
                                        ui.close();
                                        *cmd = Some(Msg::Undo(back, i + 1));
                                    }
                                }
                            });
                    });
                });
            }
            ui.label(
                RichText::new(tr(
                    "System changes (lens data, multi-config, optimization results, combination) and open, reload and new, up to 100 steps",
                ))
                .small()
                .weak(),
            );
        });
    }

    /// 上の帯の「Panels」メニュー
    fn panels_menu(&mut self, ui: &mut Ui, cmd: &mut Option<Msg>) {
        // 1 枚だけのパネルは「出す」（あれば表に）、解析は「足す」を下の段に分ける
        lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Panels"), |ui| {
            let (single, many): (Vec<Kind>, Vec<Kind>) =
                add_kinds().into_iter().partition(Kind::single);
            for k in single {
                let t = Pane {
                    id: 0,
                    kind: k.clone(),
                }
                .title();
                if ui
                    .button(t)
                    .on_hover_text(tr("Single panel; brings it to the front if already open"))
                    .clicked()
                {
                    ui.close();
                    *cmd = Some(Msg::Add(k));
                }
            }
            ui.separator();
            lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Add analysis"), |ui| {
                // 解析が多く、低い画面では下が切れるので送れるように（menu_button が送る）
                {
                    for k in many {
                        let t = Pane {
                            id: 0,
                            kind: k.clone(),
                        }
                        .title();
                        if ui.button(trf("+ {}", &[&t])).clicked() {
                            ui.close();
                            *cmd = Some(Msg::Add(k));
                        }
                    }
                }
            });
        });
    }

    /// 上の帯の「Workspace」メニュー
    fn workspace_menu(&mut self, ui: &mut Ui, cmd: &mut Option<Msg>) {
        let weak = theme::weak_text(ui.visuals());
        lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Workspace"), |ui| {
            ui.label(RichText::new(tr("Preset workspaces")).small().color(weak));
            for p in Preset::ALL {
                if ui.button(p.label()).clicked() {
                    ui.close();
                    *cmd = Some(Msg::Preset(p));
                }
            }
            ui.separator();
            ui.label(RichText::new(tr("Areas")).small().color(weak));
            for a in layout::Area::ALL.into_iter().filter(|a| a.foldable()) {
                let mut open = !self.c.s.frame.is_folded(a);
                let can = self.c.s.frame.can_fold(a) || !open;
                if ui
                    .add_enabled(can, egui::Checkbox::new(&mut open, tr(a.name())))
                    .changed()
                {
                    *cmd = Some(Msg::FoldArea(a, !open));
                }
            }
            ui.label(
                RichText::new(tr("In a separate window"))
                    .small()
                    .color(weak),
            );
            for a in layout::Area::ALL {
                let mut away = self.c.s.frame.is_away(a);
                if ui.checkbox(&mut away, tr(a.name())).changed() {
                    *cmd = Some(Msg::AreaWindow(a, away));
                }
            }
            if ui.button(tr("Reset area sizes")).clicked() {
                ui.close();
                *cmd = Some(Msg::ResetAreas);
            }
        });
    }

    /// 上の帯の「View」メニュー
    fn view_menu(&mut self, ctx: &egui::Context, ui: &mut Ui, cmd: &mut Option<Msg>) {
        let weak = theme::weak_text(ui.visuals());
        lensbench_gui_kit::widgets::menu::menu_button(ui, tr("View"), |ui| {
            ui.label(RichText::new(tr("Theme")).small().color(weak));
            for (m, l) in [
                (Mode::Dark, tr("Dark")),
                (Mode::Light, tr("Light")),
                (Mode::System, tr("Follow the OS")),
            ] {
                if ui.radio(self.c.s.look.mode == m, l).clicked() {
                    *cmd = Some(Msg::Theme(m));
                }
            }
            ui.label(RichText::new(tr("Accent color")).small().color(weak));
            ui.horizontal(|ui| {
                for (i, a) in colors::ACCENTS.iter().enumerate() {
                    let c = Color32::from_rgb(a[0], a[1], a[2]);
                    let on = self.c.s.look.accent == *a;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(if on { "●" } else { "○" })
                                    .color(c)
                                    .size(18.0),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        *cmd = Some(Msg::Accent(i));
                    }
                }
                let mut c = Color32::from_rgb(
                    self.c.s.look.accent[0],
                    self.c.s.look.accent[1],
                    self.c.s.look.accent[2],
                );
                if ui.color_edit_button_srgba(&mut c).changed() {
                    self.c.s.look.accent = [c.r(), c.g(), c.b()];
                    theme::apply(ctx, &self.c.s.look);
                }
            });
            if cfg!(not(target_arch = "wasm32")) {
                ui.checkbox(&mut self.c.s.os_titlebar, tr("Use the OS title bar"))
                    .on_hover_text(tr(
                        "When off, the top bar acts as the title bar (drag to move, double-click to maximize, drag edges to resize)",
                    ));
            }
            ui.horizontal(|ui| {
                ui.label(tr("Memory for analyses"));
                // 打っている途中の値（8G の 8 など）は当てず、Enter・フォーカスが外れたときに当てる
                let ok = lensbench_core::mem::parse(&self.c.s.max_memory).is_ok();
                let mut e = egui::TextEdit::singleline(&mut self.c.s.max_memory)
                    .hint_text(lensbench_core::mem::show(crate::mem_setting::empty_value()))
                    .desired_width(80.0);
                if !ok {
                    e = e.text_color(ui.visuals().error_fg_color);
                }
                let r = ui.add(e).on_hover_text(tr(
                    "Memory the analyses may use: a size such as 8G or 512M, or a percentage of the physical memory such as 50%. Empty uses the default (half of the physical memory; 1 GB in the web version). An analysis that would need more stops with an error, and sweeps run fewer points at a time",
                ));
                if r.lost_focus() {
                    crate::mem_setting::apply(&self.c.s.max_memory);
                }
            });
            ui.checkbox(&mut self.c.s.show_timing, tr("Show timings")).on_hover_text(tr(
                "Show the time to build one frame in the status bar, and on each analysis the computation time and the time from the last change to its result",
            ));
            ui.separator();
            self.windows_menu(ui, cmd);
            ui.separator();
            ui.label(RichText::new(tr("Language")).small().color(weak));
            for l in Lang::ALL {
                if ui.radio(self.c.s.lang == l, l.label()).clicked() {
                    *cmd = Some(Msg::Lang(l));
                }
            }
            ui.separator();
            if ui.button(tr("Keyboard shortcuts (F1)")).clicked() {
                ui.close();
                *cmd = Some(Msg::Help);
            }
        });
    }

    /// 上の帯の「Help」メニュー
    fn help_menu(&mut self, ctx: &egui::Context, ui: &mut Ui, cmd: &mut Option<Msg>) {
        let weak = theme::weak_text(ui.visuals());
        lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Help"), |ui| {
            for (label, page, tip) in HELP_PAGES {
                if ui.button(tr(label)).on_hover_text(tr(tip)).clicked() {
                    ui.close();
                    ctx.open_url(egui::OpenUrl::new_tab(docs_url(page)));
                }
            }
            ui.separator();
            if ui.button(tr("Keyboard shortcuts (F1)")).clicked() {
                ui.close();
                *cmd = Some(Msg::Help);
            }
            ui.separator();
            ui.label(RichText::new(version()).small().color(weak));
        });
    }
}

/// 足せるパネルの一覧（`area` があればその区画に入る種類だけ。種類が多く、窓の下を超えた分は送って選ぶ）。選んだ種類
pub(super) fn add_list(ui: &mut Ui, area: Option<layout::Area>) -> Option<Kind> {
    let mut picked = None;
    lensbench_gui_kit::widgets::menu::scroll(ui, |ui| {
        for k in add_kinds()
            .into_iter()
            .filter(|k| area.is_none_or(|a| k.area() == a))
            // 実行のカードは回すと出るので、足す一覧には並べない
            .filter(|k| area.is_none() || !matches!(k, Kind::Run(_)))
        {
            let label = Pane {
                id: 0,
                kind: k.clone(),
            }
            .title();
            if ui.button(label).clicked() {
                picked = Some(k);
                ui.close();
            }
        }
    });
    picked
}

/// 上の帯の、元に戻す・やり直すの 2 つの幅と、ファイルの名前を出すのに要る幅（名前とその右のボタンの分）
const UNDO_W: f32 = 76.0;
const NAME_ROOM: f32 = 700.0;

/// ファイルの「見本」の一覧: Web 版は置き場に入れたもの（引数）、アプリ版は exe に同梱したもの
pub(super) fn samples(args: &Args) -> Vec<String> {
    #[cfg(not(target_arch = "wasm32"))]
    if args.samples.is_empty() {
        return crate::samples::list();
    }
    args.samples.clone()
}

impl Core {
    /// アプリ版で同梱の見本を開く前に: 書き出し、見本のガラス・レンズのフォルダを設定に足す
    pub(super) fn prepare_sample(&mut self, _f: &str) {
        #[cfg(not(target_arch = "wasm32"))]
        if crate::samples::is_sample(_f) {
            match crate::samples::extract() {
                Ok((g, l)) => {
                    let mut added = false;
                    for (d, v) in [(g, &mut self.s.glass_dirs), (l, &mut self.s.lens_dirs)] {
                        added |= super::folders::add_dir(v, &d);
                    }
                    if added {
                        self.refresh_catalog();
                    }
                }
                Err(e) => {
                    self.fail(trf("Cannot write the samples: {}", &[&e]));
                }
            }
        }
    }
}

/// ヘルプのメニューのページ（名前、マニュアルの中のページ、説明）
const HELP_PAGES: &[(&str, &str, &str)] = &[
    (
        n_("Manual"),
        "",
        n_("Table of contents (opens in the browser)"),
    ),
    (
        n_("Using the GUI"),
        "gui.html",
        n_("Screens and panels, with pictures"),
    ),
    (
        n_("Analyses and CLI"),
        "cli.html",
        n_("Analysis types, arguments and example outputs"),
    ),
    (
        n_("Project file"),
        "project-file.html",
        n_("Building systems from blocks in JSON (states, groups, beam splitters)"),
    ),
    (
        n_("Optimize"),
        "optimize.html",
        n_("Merit function, variables and DLS"),
    ),
    (
        n_("Tolerance"),
        "tolerance.html",
        n_("Monte Carlo tolerancing settings"),
    ),
];

/// パネルを外に出す操作の名前。Web 版はブラウザの別の窓（ポップアップ）に出し、元のタブで描いた画面を送って
/// 別の窓で操作する
pub(super) fn detach_label(web: bool) -> &'static str {
    if web {
        tr("Move to another window")
    } else {
        tr("Move to separate window (another monitor)")
    }
}

#[test]
fn detach_label_web() {
    assert_eq!(detach_label(true), "Move to another window");
    assert_eq!(
        detach_label(false),
        "Move to separate window (another monitor)"
    );
}

/// 操作の記録の項目の文言（記録中はやめて保存する）
fn record_label(on: bool) -> &'static str {
    if on {
        tr("Stop recording and save…")
    } else {
        tr("Record operations")
    }
}

/// 最近のファイルの欄の文字: 親のフォルダとファイルの名前（`A0\system.zmx`）。区切りは `/` と `\` のどちらでも
/// （Windows のパスを別の OS で読んでも）、元の区切りのまま出す。上にまだフォルダがあれば前に `…`
pub(crate) fn recent_label(f: &str) -> String {
    let parts: Vec<&str> = f.split(['/', '\\']).filter(|x| !x.is_empty()).collect();
    if parts.len() <= 2 {
        return f.to_string();
    }
    let n = parts.len();
    let sep = if f.contains('\\') { '\\' } else { '/' };
    format!("…{sep}{}{sep}{}", parts[n - 2], parts[n - 1])
}

/// 見本の名前（例題のプロジェクトはファイル名、tests/refs の系はフォルダの名前）
fn sample_name(f: &str) -> String {
    let p = Path::new(f);
    let stem = p
        .file_stem()
        .map(|x| x.to_string_lossy().into_owned())
        .unwrap_or_default();
    match p.parent().and_then(|d| d.file_name()) {
        Some(d) if stem == "system" => d.to_string_lossy().into_owned(),
        _ => stem,
    }
}
