//! 処方の表から始める窓（中身は [`lensbench_gui_model::table_ask`]）: 文字を貼るか .txt を読み、読めた値を表に書いてある値と
//! 見比べてから、新しい文書に開く

use super::*;
use lensbench_gui_model::table_ask::{self, TableAsk};

/// ファイルを選ぶ窓の id
const PICK: &str = "prescription-table";

impl Core {
    /// 窓を出す（file があれば、その文字を入れて）
    pub(super) fn ask_table(&mut self, file: Option<&Path>) {
        let Some(p) = file else {
            self.table.get_or_insert_with(Default::default);
            return;
        };
        match lensbench_core::vfs::read(p) {
            Ok(b) => {
                let name = p.file_stem().unwrap_or_default().to_string_lossy();
                let text = lensbench_core::glass::decode_text(&b);
                self.table = Some(TableAsk::of(&name, text));
            }
            Err(e) => self.fail(format!("{}: {e}", waiting::file_name(p))),
        }
    }

    pub(super) fn table_window(&mut self, ctx: &egui::Context) {
        if let Some(p) = crate::files::picked(PICK).and_then(|l| l.into_iter().next()) {
            self.ask_table(Some(&p));
        }
        let Some(mut a) = self.table.take() else {
            return;
        };
        let (mut open, mut pick, mut go) = (true, false, false);
        egui::Window::new(table_ask::title())
            .open(&mut open)
            .default_width(620.0)
            .show(ctx, |ui| {
                pick = body(ui, &mut a);
                ui.add_space(6.0);
                let on = matches!(a.read(), Some(Ok(_)));
                go = ui
                    .add_enabled(on, egui::Button::new(tr("Open as a new document")))
                    .clicked();
                ui.label(RichText::new(table_ask::next()).small());
            });
        if pick {
            let d = crate::files::FileDialog::new().add_filter(tr("Text (.txt)"), &["txt"]);
            self.dialog(PICK, d);
        }
        if let Some(v) = go.then(|| a.answer()).flatten() {
            return self.open_made(&a.name, v);
        }
        if open {
            self.table = Some(a);
        }
    }

    /// 表から作った文書 v を開く（今の文書が空でなければ新しいタブに。まだどのファイルでもない）
    fn open_made(&mut self, name: &str, v: Value) {
        if !(self.doc_empty() && self.d.reading.is_none()) {
            self.add_doc(Session::default());
        }
        let name = match name.trim() {
            "" => table_ask::title(),
            n => n,
        };
        self.open_doc_peeked(Path::new(name), Some(&v));
    }
}

/// 文字と読み方の欄、読めた値。ファイルを読むボタンを押したら true
fn body(ui: &mut Ui, a: &mut TableAsk) -> bool {
    ui.label(table_ask::hint());
    let pick = ui.button(tr("Read a text file…")).clicked();
    egui::ScrollArea::both()
        .id_salt("text")
        .max_height(170.0)
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut a.text)
                    .code_editor()
                    .desired_rows(10)
                    .desired_width(f32::INFINITY),
            )
            .accessible_name(tr("Text of the tables"));
        });
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Name"));
        ui.add(egui::TextEdit::singleline(&mut a.name).desired_width(160.0))
            .accessible_name(tr("Name of the new document"));
        let mut on = !a.no_apertures;
        ui.checkbox(&mut on, tr("Use the diameters as apertures"));
        a.no_apertures = !on;
        ui.label(tr("Conic column"));
        let all = table_ask::conics();
        let now = all.iter().find(|x| x.0 == a.conic).map_or("", |x| x.1);
        egui::ComboBox::from_id_salt("conic")
            .selected_text(now)
            .show_ui(ui, |ui| {
                for (k, name) in all {
                    ui.selectable_value(&mut a.conic, k, name);
                }
            })
            .response
            .accessible_name(tr("Conic column"));
    });
    ui.separator();
    if let Some(t) = a.skipped_note() {
        ui.colored_label(ui.visuals().warn_fg_color, t);
    }
    match a.read() {
        None => {}
        Some(Err(e)) => {
            ui.colored_label(ui.visuals().error_fg_color, lensbench_core::i18n::tr(e));
        }
        Some(Ok(r)) => {
            ui.label(r.summary());
            // 読めない行や状態が多くても、開くボタンが画面の外に出ない
            egui::ScrollArea::vertical()
                .id_salt("warnings")
                .max_height(90.0)
                .show(ui, |ui| {
                    for w in r.warnings() {
                        ui.colored_label(ui.visuals().warn_fg_color, w);
                    }
                });
            egui::ScrollArea::vertical()
                .id_salt("checks")
                .max_height(200.0)
                .show(ui, |ui| checks(ui, &r.checks()));
        }
    }
    pick
}

/// 作った系の値と、表に書いてある値の表。ずれている行は色を変える
fn checks(ui: &mut Ui, rows: &[table_ask::CheckRow]) {
    let states = rows.iter().any(|r| !r.state.is_empty());
    egui::Grid::new("checks").striped(true).show(ui, |ui| {
        if states {
            ui.strong(tr("State"));
        }
        for t in [tr("Quantity"), tr("Table"), tr("This system")] {
            ui.strong(t);
        }
        ui.end_row();
        for r in rows {
            if states {
                ui.label(&r.state);
            }
            ui.label(&r.quantity);
            ui.label(&r.stated);
            match r.differs {
                true => {
                    let t = RichText::new(format!("⚠ {}", r.value));
                    ui.label(t.color(ui.visuals().warn_fg_color))
                        .on_hover_text(tr("Differs from the table: check the numbers"));
                }
                false => {
                    ui.label(&r.value);
                }
            }
            ui.end_row();
        }
    });
}
