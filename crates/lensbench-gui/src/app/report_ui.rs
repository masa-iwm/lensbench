//! 系のまとめ（レポートと Excel のブック）の並びの窓: 節（シート）を足す・外す・上下に動かす。並びは文書（プロジェクトの
//! `design.report`）とアプリの設定の既定の 2 つを持ち、書き出しは文書の並び、無ければアプリの既定、それも無ければ
//! 同梱の並び（[`ReportLayout::with_analyses`]）。並びのファイル（CLI の `report --layout` と同じ JSON）を読み書きする

use super::*;
use lensbench_project::report_layout::{ReportItem, ReportLayout};

/// 窓で直す並び
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Target {
    /// 今の文書の並び（保存でプロジェクトの `design.report` に入る）
    #[default]
    Doc,
    /// アプリの設定の既定の並び（並びの無い文書が使う）
    App,
}

/// 並びの窓の欄
#[derive(Default)]
pub(super) struct ReportDlg {
    pub(super) target: Target,
    /// 解析の設定の欄（項目ごと: 欄を作ったときの設定と、欄の字。設定が欄の外で変われば作り直す）
    params: Vec<(Map<String, Value>, String)>,
}

/// 同梱の並び
pub(super) fn builtin() -> ReportLayout {
    ReportLayout::with_analyses(&[])
}

/// 並びの JSON を読む（形と、どの解析もレポートに載せられるか）
pub(crate) fn parse(v: &Value) -> Result<ReportLayout, String> {
    let l = ReportLayout::from_value(v)?;
    lensbench_engine::report::check_layout(&l)?;
    Ok(l)
}

/// 並びのファイル（JSON、末尾に改行）
pub(crate) fn file_text(l: &ReportLayout) -> String {
    serde_json::to_string_pretty(&l.to_value()).unwrap_or_default() + "\n"
}

/// 項目の名前（今の言語。節の見出しと同じ言葉）
pub(crate) fn item_label(it: &ReportItem) -> String {
    let en = match it {
        ReportItem::Summary => "System summary",
        ReportItem::States => "States",
        ReportItem::Layout { .. } => "Layout",
        ReportItem::Surfaces => "Surfaces",
        ReportItem::Lenses => "Lenses",
        ReportItem::Parts => "Parts list",
        ReportItem::Cardinal => "Cardinal points",
        ReportItem::Analysis(a) => return layout::analysis_label(&a.name),
    };
    tr(en).to_string()
}

/// 足せる節（解析のほか。同じ節は 1 つだけ載るので、並びにある節は足せない）
fn fixed_items() -> [ReportItem; 7] {
    [
        ReportItem::Summary,
        ReportItem::States,
        ReportItem::Layout {
            labels: false,
            dims: false,
        },
        ReportItem::Surfaces,
        ReportItem::Lenses,
        ReportItem::Parts,
        ReportItem::Cardinal,
    ]
}

/// 同じ種類の節か（解析は名前まで）
fn same_kind(a: &ReportItem, b: &ReportItem) -> bool {
    match (a, b) {
        (ReportItem::Analysis(x), ReportItem::Analysis(y)) => x.name == y.name,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

/// レポートに載せられる解析（図の記述を作る解析とスポット）: (名前, 表示名)
fn report_analyses() -> Vec<(&'static str, String)> {
    layout::analyses()
        .into_iter()
        .filter(|a| lensbench_engine::report::check_analysis(a.0).is_ok())
        .map(|a| (a.0, tr(a.1).to_string()))
        .collect()
}

/// 解析の設定の欄の字（空の設定は空の字）
fn params_text(m: &Map<String, Value>) -> String {
    if m.is_empty() {
        String::new()
    } else {
        Value::Object(m.clone()).to_string()
    }
}

/// 解析の設定の欄を読む（空は既定の設定）
fn read_params(t: &str) -> Result<Map<String, Value>, String> {
    if t.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(t) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(_) => Err(tr("The settings must be a JSON object").to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// 並びの 1 行への操作
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Up(usize),
    Down(usize),
    Remove(usize),
}

impl ReportDlg {
    /// 欄を並びに合わせる（設定が欄の外で変わった項目は作り直す）
    fn sync(&mut self, l: &ReportLayout) {
        self.params.resize_with(l.items.len(), Default::default);
        for (b, it) in self.params.iter_mut().zip(&l.items) {
            let m = match it {
                ReportItem::Analysis(a) => a.params.clone(),
                _ => Map::new(),
            };
            if b.0 != m || (b.1.is_empty() && !m.is_empty()) {
                b.1 = params_text(&m);
                b.0 = m;
            }
        }
    }

    /// 行を動かす・外す（欄も一緒に）
    fn apply(&mut self, l: &mut ReportLayout, op: Op) {
        let n = l.items.len();
        match op {
            Op::Up(i) if i > 0 && i < n => {
                l.items.swap(i - 1, i);
                if i < self.params.len() {
                    self.params.swap(i - 1, i);
                }
            }
            Op::Down(i) if i + 1 < n => {
                l.items.swap(i, i + 1);
                if i + 1 < self.params.len() {
                    self.params.swap(i, i + 1);
                }
            }
            Op::Remove(i) if i < n => {
                l.items.remove(i);
                if i < self.params.len() {
                    self.params.remove(i);
                }
            }
            _ => {}
        }
    }

    /// 並びの表と「追加」（変えたら true）。enabled が false なら見せるだけ
    fn edit(&mut self, ui: &mut Ui, l: &mut ReportLayout, enabled: bool) -> bool {
        self.sync(l);
        let mut changed = false;
        let mut op = None;
        let n = l.items.len();
        ui.add_enabled_ui(enabled, |ui| {
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    egui::Grid::new("report-layout-grid")
                        .num_columns(4)
                        .striped(true)
                        .show(ui, |ui| {
                            for (i, it) in l.items.iter_mut().enumerate() {
                                ui.label(format!("{}", i + 1));
                                ui.label(item_label(it));
                                ui.horizontal(|ui| match it {
                                    ReportItem::Layout { labels, dims } => {
                                        changed |= ui.checkbox(labels, tr("Part labels")).changed();
                                        changed |= ui.checkbox(dims, tr("Dimensions")).changed();
                                    }
                                    ReportItem::Analysis(lensbench_project::report_layout::AnalysisItem {
                                        name,
                                        params,
                                        title,
                                    }) => {
                                        changed |= ui
                                            .add(
                                                egui::TextEdit::singleline(title)
                                                    .desired_width(140.0)
                                                    .hint_text(layout::analysis_label(name)),
                                            )
                                            .on_hover_text(tr("Heading (empty: the analysis title)"))
                                            .changed();
                                        let b = &mut self.params[i];
                                        let r = read_params(&b.1);
                                        let mut te = egui::TextEdit::singleline(&mut b.1)
                                            .desired_width(200.0)
                                            .hint_text(tr("(default settings)"));
                                        if r.is_err() {
                                            te = te.text_color(ui.visuals().error_fg_color);
                                        }
                                        let resp = ui.add(te).on_hover_text(match &r {
                                            Ok(_) => tr("Settings changed from the defaults (JSON, the same as the CLI --params-file)").to_string(),
                                            Err(e) => e.clone(),
                                        });
                                        if resp.changed() {
                                            if let Ok(m) = read_params(&b.1) {
                                                *params = m.clone();
                                                b.0 = m;
                                                changed = true;
                                            }
                                        }
                                    }
                                    _ => {}
                                });
                                ui.horizontal(|ui| {
                                    if ui
                                        .add_enabled(i > 0, egui::Button::new("⏶").small())
                                        .on_hover_text(tr("Move up"))
                                        .clicked()
                                    {
                                        op = Some(Op::Up(i));
                                    }
                                    if ui
                                        .add_enabled(i + 1 < n, egui::Button::new("⏷").small())
                                        .on_hover_text(tr("Move down"))
                                        .clicked()
                                    {
                                        op = Some(Op::Down(i));
                                    }
                                    if ui
                                        .small_button("✖")
                                        .on_hover_text(tr("Remove"))
                                        .clicked()
                                    {
                                        op = Some(Op::Remove(i));
                                    }
                                });
                                ui.end_row();
                            }
                        });
                });
            let mut add = None;
            lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Add a section"), |ui| {
                for it in fixed_items() {
                    let have = l.items.iter().any(|x| same_kind(x, &it));
                    if ui
                        .add_enabled(!have, egui::Button::new(item_label(&it)))
                        .clicked()
                    {
                        add = Some(it);
                        ui.close();
                    }
                }
                ui.separator();
                lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Analysis"), |ui| {
                    for (cmd, label) in report_analyses() {
                        if ui.button(label).clicked() {
                            add = Some(ReportItem::analysis(cmd));
                            ui.close();
                        }
                    }
                });
            });
            if let Some(it) = add {
                l.items.push(it);
                changed = true;
            }
        });
        if let Some(op) = op {
            self.apply(l, op);
            changed = true;
        }
        changed
    }
}

impl Core {
    /// アプリの設定の既定の並び（無いか読めなければ None）
    pub(super) fn app_report_layout(&self) -> Option<ReportLayout> {
        self.app_report_layout_checked().ok().flatten()
    }

    /// アプリの設定の既定の並びを読む（インポートと同じ [`parse`]。読めなければ理由）
    fn app_report_layout_checked(&self) -> Result<Option<ReportLayout>, String> {
        let t = self.s.report_order.trim();
        if t.is_empty() {
            return Ok(None);
        }
        let v = serde_json::from_str::<Value>(t).map_err(|e| e.to_string())?;
        parse(&v).map(Some)
    }

    fn set_app_report_layout(&mut self, l: Option<&ReportLayout>) {
        self.s.report_order = l.map(|l| l.to_value().to_string()).unwrap_or_default();
    }

    /// 文書の並び、無ければアプリの既定（どちらも無ければ None）
    pub(super) fn report_layout(&self) -> Option<ReportLayout> {
        self.d.p.report.clone().or_else(|| self.app_report_layout())
    }

    /// 書き出しに渡す並び（[`Core::report_layout`]、無ければ同梱の並び。系の側の `design.report` は読ませない:
    /// 文書の並びは GUI が持ち、外したら外れたまま）
    /// アプリの既定が読めなければ知らせて同梱の並びで書く
    pub(super) fn report_layout_to_write(&mut self) -> ReportLayout {
        if self.d.p.report.is_none() {
            if let Err(e) = self.app_report_layout_checked() {
                self.fail(trf(
                    "The app default report order can't be used ({}); the built-in order is written",
                    &[&e],
                ));
            }
        }
        self.report_layout().unwrap_or_else(builtin)
    }

    /// 文書の並び（無ければアプリの既定か同梱の並びから作る）に項目を足す
    pub(super) fn add_report_item(&mut self, it: ReportItem) {
        let label = item_label(&it);
        let mut l = self.report_layout().unwrap_or_else(builtin);
        l.items.push(it);
        self.d.p.report = Some(l);
        self.info(trf(
            "Added {} to the report order of this document",
            &[&label],
        ));
    }

    /// 並びの窓を開く
    pub(super) fn open_report_layout(&mut self) {
        if self.d.report_dlg.is_none() {
            self.d.report_dlg = Some(ReportDlg::default());
        }
    }

    /// 並びの窓
    pub(super) fn report_layout_window(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.d.report_dlg.take() else {
            return;
        };
        let mut open = true;
        let mut export = None;
        let mut import = false;
        let mut write = None;
        egui::Window::new(tr("Report order"))
            .open(&mut open)
            .default_width(560.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(tr(
                        "Order of the sections of the system report (sheets of the Excel workbook). The order of the document is saved in the project and comes first; documents without one use the app default",
                    ))
                    .small()
                    .weak(),
                );
                ui.horizontal(|ui| {
                    let before = dlg.target;
                    ui.selectable_value(&mut dlg.target, Target::Doc, tr("This document"));
                    ui.selectable_value(&mut dlg.target, Target::App, tr("App default"));
                    if dlg.target != before {
                        dlg.params.clear();
                    }
                });
                ui.separator();
                let mut shown = match dlg.target {
                    Target::Doc => {
                        let own = self.d.p.report.is_some();
                        ui.horizontal(|ui| {
                            if own {
                                ui.label(tr("This document has its own order."));
                                if ui
                                    .button(tr("Use the app default"))
                                    .on_hover_text(tr("Remove the order of this document"))
                                    .clicked()
                                {
                                    self.d.p.report = None;
                                    dlg.params.clear();
                                }
                            } else {
                                ui.label(tr("This document uses the app default."));
                                if ui.button(tr("Customize for this document")).clicked() {
                                    self.d.p.report =
                                        Some(self.app_report_layout().unwrap_or_else(builtin));
                                }
                            }
                        });
                        self.report_layout().unwrap_or_else(builtin)
                    }
                    Target::App => {
                        // 読めない並びの字も戻せるように、字があるかで見る
                        let own = !self.s.report_order.trim().is_empty();
                        if let Err(e) = self.app_report_layout_checked() {
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                trf("The app default order can't be used: {}", &[&e]),
                            );
                        }
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(own, egui::Button::new(tr("Reset to the built-in order")))
                                .clicked()
                            {
                                self.set_app_report_layout(None);
                                dlg.params.clear();
                            }
                        });
                        self.app_report_layout().unwrap_or_else(builtin)
                    }
                };
                let enabled = dlg.target == Target::App || self.d.p.report.is_some();
                if dlg.edit(ui, &mut shown, enabled) {
                    match dlg.target {
                        Target::Doc => self.d.p.report = Some(shown.clone()),
                        Target::App => self.set_app_report_layout(Some(&shown)),
                    }
                }
                ui.separator();
                ui.horizontal(|ui| {
                    import = ui
                        .button(tr("Import…"))
                        .on_hover_text(tr("Read the order from a JSON file (the same as the CLI report --layout)"))
                        .clicked();
                    if ui
                        .button(tr("Export…"))
                        .on_hover_text(tr("Write the order to a JSON file (the same as the CLI report --layout)"))
                        .clicked()
                    {
                        export = Some(file_text(&shown));
                    }
                    ui.separator();
                    let can = self.d.sys.summary.is_some();
                    if ui.add_enabled(can, egui::Button::new(tr("System report (HTML)…"))).clicked() {
                        write = Some(false);
                    }
                    if ui.add_enabled(can, egui::Button::new(tr("System summary (Excel)…"))).clicked() {
                        write = Some(true);
                    }
                });
            });
        // 読み込み（窓は押したフレームに出し、選び終わった後のフレームで返る）
        if let Some(p) = crate::files::open("report-layout-load", import, || {
            crate::files::FileDialog::new().add_filter("JSON", &["json"])
        }) {
            let r = lensbench_core::vfs::read_to_string(&p)
                .map_err(|e| e.to_string())
                .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()))
                .and_then(|v| parse(&v));
            match r {
                Ok(l) => {
                    match dlg.target {
                        Target::Doc => self.d.p.report = Some(l),
                        Target::App => self.set_app_report_layout(Some(&l)),
                    }
                    dlg.params.clear();
                    self.info(trf("Loaded the report order from {}", &[&p.display()]));
                }
                Err(e) => self.fail(format!("{}: {e}", p.display())),
            }
        }
        if open {
            self.d.report_dlg = Some(dlg);
        }
        if let Some(t) = export {
            self.save_text("JSON", "json", "report-order.json", t);
        }
        if let Some(x) = write {
            self.write_report(x);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_move_and_remove_with_their_settings() {
        let mut l = builtin();
        let mut d = ReportDlg::default();
        d.sync(&l);
        let n = l.items.len();
        assert_eq!(l.items[n - 3], ReportItem::analysis("spot"));
        // 解析の設定の欄も行と一緒に動く
        if let ReportItem::Analysis(lensbench_project::report_layout::AnalysisItem {
            params, ..
        }) = &mut l.items[n - 3]
        {
            params.insert("rays".into(), json!(5));
        }
        d.sync(&l);
        assert_eq!(d.params[n - 3].1, r#"{"rays":5}"#);
        d.apply(&mut l, Op::Up(n - 3));
        assert!(matches!(&l.items[n - 4], ReportItem::Analysis(a) if a.name == "spot"));
        assert_eq!(d.params[n - 4].1, r#"{"rays":5}"#);
        d.apply(&mut l, Op::Remove(0));
        assert_eq!(l.items.len(), n - 1);
        assert_eq!(d.params.len(), n - 1);
        assert_eq!(d.params[n - 5].1, r#"{"rays":5}"#);
        // 端を越える操作はしない
        let before = l.clone();
        d.apply(&mut l, Op::Up(0));
        let last = l.items.len() - 1;
        d.apply(&mut l, Op::Down(last));
        d.apply(&mut l, Op::Remove(99));
        assert_eq!(l, before);
    }

    #[test]
    fn params_field_reads_objects_only() {
        assert_eq!(read_params("  ").unwrap(), Map::new());
        assert_eq!(read_params(r#"{"rays": 5}"#).unwrap()["rays"], json!(5));
        assert!(read_params("[1]").is_err());
        assert!(read_params("{").is_err());
    }

    #[test]
    fn order_file_round_trips_and_is_checked() {
        let mut l = builtin();
        l.items.insert(
            1,
            ReportItem::Layout {
                labels: true,
                dims: false,
            },
        );
        let v: Value = serde_json::from_str(&file_text(&l)).unwrap();
        assert_eq!(parse(&v).unwrap(), l);
        // 載せられない解析・知らない種類は読まない
        assert!(parse(&json!({"items": [{"kind": "analysis", "name": "no-such"}]})).is_err());
        assert!(parse(&json!({"items": [{"kind": "nope"}]})).is_err());
    }

    #[test]
    fn report_analyses_are_offered() {
        let a = report_analyses();
        for n in lensbench_project::report_layout::DEFAULT_ANALYSES {
            assert!(a.iter().any(|x| x.0 == n), "{n} is not offered");
        }
        assert!(!a.iter().any(|x| x.0 == "prescription"));
    }
}
