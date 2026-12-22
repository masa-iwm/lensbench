//! 上の帯: メニュー（中身は [`super::menu_items`]）・探す欄・計算・元に戻す

use super::history::UNDO_W;
use super::menu_items::{Entry, Mark, Menu, Own, Row};
use super::*;
use lensbench_gui_base::frame::Tier;
use lensbench_gui_kit::widgets::menu;

impl App {
    /// 携帯の幅の上の帯: メニュー・計算・元に戻す・やり直す・探すを 1 列にし、入らない分は横に送る。
    /// 開いているファイルの名前はブラウザのタブの題に出る
    fn header_narrow(&mut self, ctx: &egui::Context, ui: &mut Ui, cmd: &mut Option<Msg>) {
        let accent = theme::accent(&self.c.s.look);
        egui::ScrollArea::horizontal()
            .id_salt("narrow-header")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(36.0);
                    logo(ui, 22.0, accent);
                    self.menus_ui(ctx, ui, cmd);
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
                    self.undo_buttons(ui, 0.0, cmd);
                    let r = ui.button("🔍");
                    self.palette.anchor = Some(r.rect);
                    if r.clicked() {
                        self.open_palette(None);
                    }
                });
            });
    }

    /// 上の帯: ロゴ、ファイル、メニュー、探す、元に戻す、計算
    pub(super) fn header(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let accent = theme::accent(&self.c.s.look);
        let weak = theme::weak_text(ui.visuals());
        let mut cmd = None;
        self.history_at = None;
        if super::narrow::phone(ctx) {
            self.header_narrow(ctx, ui, &mut cmd);
            self.history_drawer(ui, &mut cmd);
            if let Some(c) = cmd {
                self.dispatch(ctx, c);
            }
            return;
        }
        ui.horizontal(|ui| {
            ui.set_min_height(36.0);
            logo(ui, 26.0, accent);
            ui.label(RichText::new("lensbench").strong().size(15.0).color(accent));
            self.menus_ui(ctx, ui, &mut cmd);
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
                // 元に戻す・やり直す・履歴。入らなければ出さない（左のメニューに重ねない。編集メニューとキーで戻せる）
                if ui.available_width() >= UNDO_W {
                    self.undo_buttons(ui, 28.0, &mut cmd);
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
                // 🔍 も入らなければ出さない（メニューに重ねない。Ctrl+K で開ける）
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
        self.history_drawer(ui, &mut cmd);
        if let Some(c) = cmd {
            self.dispatch(ctx, c);
        }
    }

    /// メニュー 8 つ。中身は開いている間だけ作る（[`super::menu_items`]）。1 区画ずつの幅の窓では「☰」の 1 つにまとめる
    fn menus_ui(&mut self, ctx: &egui::Context, ui: &mut Ui, cmd: &mut Option<Msg>) {
        if super::narrow::tier(ctx) == Tier::One {
            let r = menu::menu_button(ui, "☰", |ui| self.menu_list(ctx, ui, cmd));
            r.response
                .accessible_name(tr("Menu"))
                .on_hover_text(tr("Menu"));
        } else {
            self.menu_list(ctx, ui, cmd);
        }
    }

    fn menu_list(&mut self, ctx: &egui::Context, ui: &mut Ui, cmd: &mut Option<Msg>) {
        for m in Menu::ALL {
            menu::menu_button(ui, m.name(), |ui| {
                let rows = self.menu_rows(m);
                self.rows_ui(ctx, ui, rows, cmd);
            });
        }
    }

    /// メニューの行を描く。項目を押したら閉じる（印の付く項目は開いたまま）
    fn rows_ui(&mut self, ctx: &egui::Context, ui: &mut Ui, rows: Vec<Row>, cmd: &mut Option<Msg>) {
        let weak = theme::weak_text(ui.visuals());
        for r in rows {
            match r {
                Row::Sep => {
                    ui.separator();
                }
                Row::Head(t) => {
                    ui.label(RichText::new(t).small().color(weak));
                }
                Row::Sub(name, rows) => {
                    menu::menu_button(ui, name, |ui| self.rows_ui(ctx, ui, rows, cmd));
                }
                Row::Own(o) => self.own_ui(ctx, ui, o, cmd),
                Row::Item(e) => {
                    let Entry {
                        label,
                        tip,
                        on,
                        mark,
                        msg,
                        ..
                    } = *e;
                    let wrap = egui::TextWrapMode::Extend;
                    let r = ui.add_enabled_ui(on, |ui| match mark {
                        Mark::None => ui.add(egui::Button::new(label).wrap_mode(wrap)),
                        Mark::Check(mut v) => ui.checkbox(&mut v, label),
                        Mark::Radio(v) => ui.radio(v, label),
                    });
                    let r = match tip.is_empty() {
                        true => r.inner,
                        false => r.inner.on_hover_text(tip),
                    };
                    if r.clicked() {
                        if mark == Mark::None {
                            ui.close();
                        }
                        *cmd = Some(msg);
                    }
                }
            }
        }
    }

    /// 項目でない欄
    fn own_ui(&mut self, ctx: &egui::Context, ui: &mut Ui, o: Own, cmd: &mut Option<Msg>) {
        match o {
            Own::History => {
                if let Some(m) = self.c.history_list(ui) {
                    ui.close();
                    *cmd = Some(m);
                }
            }
            Own::Accent => self.accent_ui(ctx, ui, cmd),
            Own::Memory => self.memory_ui(ui),
            Own::Windows => self.windows_menu(ui, cmd),
            Own::Version => {
                let weak = theme::weak_text(ui.visuals());
                ui.label(RichText::new(version()).small().color(weak));
            }
            #[cfg(target_arch = "wasm32")]
            Own::Cloud => self.cloud_ui(ui, cmd),
            #[cfg(target_arch = "wasm32")]
            Own::Kept => self.kept_files_ui(ui),
        }
    }

    /// アクセントカラー: 決まった色の点と、自由に選ぶ欄
    fn accent_ui(&mut self, ctx: &egui::Context, ui: &mut Ui, cmd: &mut Option<Msg>) {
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
    }

    /// 解析に使うメモリの上限
    fn memory_ui(&mut self, ui: &mut Ui) {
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
    }

    /// Google Drive・OneDrive で開く・新しいファイルに保存する（クライアント ID があるときだけ）
    #[cfg(target_arch = "wasm32")]
    fn cloud_ui(&mut self, ui: &mut Ui, cmd: &mut Option<Msg>) {
        let can_save = self.c.d.loc.file.is_some() || !self.c.d.doc.view().is_empty();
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
    }

    /// ブラウザに残したファイルとユーザーカタログを消す
    #[cfg(target_arch = "wasm32")]
    fn kept_files_ui(&mut self, ui: &mut Ui) {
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
                        crate::web_store::prune_dirs(&mut c.s.glass_dirs, &mut c.s.lens_dirs);
                        c.refresh_catalog();
                    }
                },
            );
        }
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
