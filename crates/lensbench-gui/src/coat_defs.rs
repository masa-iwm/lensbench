//! 膜（フィルタ）の定義の描き: 欄と透過の曲線（0°・45°）の図（表のエリアのタブ「定義」の中身、`app/definitions_ui.rs`）。
//! 種類・数・曲線・表の読み書きの決まりは [`lensbench_gui_model::definitions`]

use std::collections::BTreeMap;

use egui::{RichText, Ui};
use egui_plot::{Legend, LineStyle, Plot};
use lensbench_project::filter::CoatSpec;

use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::widgets::fields;
use lensbench_gui_kit::{plot_tools, theme};
use lensbench_gui_model::definitions::{
    self, kind_label, kind_of, name_error, with_kind, CurveSheet, SysTable, KINDS,
};

/// 「システムの表から写す」の一覧。開くたびに系から読み直す
#[derive(Debug, Default)]
pub(crate) struct SysTables {
    pub(crate) open: bool,
    /// 系から一覧を読む（App が serve の coatings に `table_rows` を付けて頼む）
    pub(crate) want: bool,
    /// 読んだ一覧（None は読込中）か、読めなかった訳
    pub(crate) list: Option<Result<Vec<SysTable>, String>>,
    /// タブ「定義」を開く（システムの設定のボタン）
    pub(crate) show: bool,
    /// 系の設定の「光源から」（波長と重み）
    pub(crate) waves: crate::sysset::SourceWaves,
    /// 視野の種類を変えたときの値の換算（系の設定）
    pub(crate) field_kind: crate::sysset::FieldKindChange,
    /// 視野・開口の種類の変更の頼み
    pub(crate) kinds: crate::sysset::KindReq,
}

impl SysTables {
    /// serve の coatings の `tables` を受け取る
    pub(crate) fn took(&mut self, v: &serde_json::Value) {
        self.list = Some(Ok(SysTable::read(v)));
    }

    /// 読めなかった（開いて待っているときだけ）
    pub(crate) fn failed(&mut self, e: &str) {
        if self.open && self.list.is_none() {
            self.list = Some(Err(e.to_string()));
        }
    }

    /// 一覧の欄。「写す」を押した表を out に（同じ名前の定義は置き換わる）
    pub(crate) fn ui(
        &self,
        ui: &mut Ui,
        coatings: &BTreeMap<String, CoatSpec>,
        out: &mut Option<(String, CoatSpec)>,
    ) {
        let weak = theme::weak_text(ui.visuals());
        let l = match &self.list {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(tr("Reading the system")).color(weak));
                });
                return;
            }
            Some(Err(e)) => {
                ui.colored_label(theme::error(ui.visuals()), lensbench_core::i18n::tr(e));
                return;
            }
            Some(Ok(l)) => l,
        };
        if l.is_empty() {
            ui.label(RichText::new(tr("The system has no table coatings")).color(weak));
        }
        for t in l {
            ui.horizontal_wrapped(|ui| {
                let b = egui::Button::new(t.copy_label(coatings)).small();
                if ui.add_enabled(!t.copied(coatings), b).clicked() {
                    *out = Some((t.coat.clone(), t.spec()));
                }
                ui.label(&t.coat);
                ui.label(RichText::new(t.about()).small().color(weak));
            });
        }
    }
}

/// 1 つの定義への操作（値のほか）
pub(crate) enum Act {
    Rename(String),
    Remove,
}

/// 1 つの定義の欄: 名前・種類・値と、透過の曲線（幅があれば右に並べる）
pub(crate) fn detail(
    ui: &mut Ui,
    name: &str,
    spec: &mut CoatSpec,
    all: &BTreeMap<String, CoatSpec>,
) -> Option<Act> {
    /// 値の欄の幅と、曲線を右に並べる幅
    const FIELDS: f32 = 270.0;
    const WIDE: f32 = 480.0;
    let id = egui::Id::unique(("coat-def", name));
    let mut act = None;
    let mut left = |ui: &mut Ui, spec: &mut CoatSpec| {
        act = name_row(ui, id, name, all);
        let k = kind_of(spec);
        let mut k2 = k;
        fields::row(ui, tr("Type"), |ui, _| {
            egui::ComboBox::from_id_salt(id.with("kind"))
                .selected_text(kind_label(spec))
                .show_ui(ui, |ui| {
                    for (key, label) in KINDS {
                        ui.selectable_value(&mut k2, key, tr(label));
                    }
                })
                .response
                .accessible_name(tr("Type"));
        });
        if k2 != k {
            *spec = with_kind(spec, k2);
        }
        spec_fields(ui, id, spec);
    };
    if ui.available_width() >= WIDE {
        let h = ui.clip_rect().height().clamp(140.0, 260.0) - 16.0;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(FIELDS);
                left(ui, spec);
            });
            ui.vertical(|ui| curve_plot(ui, id.with("plot"), spec, h));
        });
    } else {
        left(ui, spec);
        curve_plot(ui, id.with("plot"), spec, 140.0);
    }
    act
}

/// 名前の行（打ち終わったら変える。Esc でやめる）と、消すボタン
fn name_row(
    ui: &mut Ui,
    id: egui::Id,
    name: &str,
    all: &BTreeMap<String, CoatSpec>,
) -> Option<Act> {
    let id = id.with("name");
    let mut n = ui
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| name.to_string());
    let (done, remove) = fields::row(ui, tr("Coating name"), |ui, lbl| {
        let r = ui
            .add(egui::TextEdit::singleline(&mut n).id(id).desired_width(100.0))
            .labelled_by(lbl)
            .on_hover_text(tr(
                "Use it by writing the name in the coating field of a mirror or BS, or the coating of a surface in the surface table. Takes precedence over the same name in coating files and user catalogs",
            ));
        let b = ui
            .small_button("✖")
            .accessible_name(tr("Delete this coating"));
        let b = b.on_hover_text(tr("Delete this coating"));
        (!r.has_focus(), b.clicked())
    });
    let to = n.trim().to_string();
    let taken = name_error(all, name, &to);
    if let Some(e) = &taken {
        ui.colored_label(theme::error(ui.visuals()), e);
    }
    if done {
        ui.data_mut(|d| d.remove::<String>(id));
    } else {
        ui.data_mut(|d| d.insert_temp(id, n));
    }
    if remove {
        return Some(Act::Remove);
    }
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    (done && !esc && taken.is_none() && !to.is_empty() && to != name).then_some(Act::Rename(to))
}

/// 実測表・モデルのファイル（プロジェクトの `coating_tables`、後のものが勝つ）: 足す・外す
pub(crate) fn table_files(ui: &mut Ui, s: &mut Vec<String>) {
    ui.label(
        RichText::new(tr(
            "Coating tables and models (LBCT, LBCM) with amplitudes and phases per angle and wavelength, used by polarization traces. Later files win",
        ))
        .small()
        .color(theme::weak_text(ui.visuals())),
    );
    let mut drop = None;
    for (k, p) in s.iter().enumerate() {
        ui.horizontal(|ui| {
            let b = ui
                .small_button("✖")
                .accessible_name(tr("Remove the file"))
                .on_hover_text(tr("Remove the file"));
            if b.clicked() {
                drop = Some(k);
            }
            ui.label(p);
        });
    }
    if let Some(k) = drop {
        s.remove(k);
    }
    let start = ui.button(tr("+ Add a file…")).clicked();
    if let Some(p) = crate::files::open("sysset-coat-table", start, || {
        crate::files::FileDialog::new().add_filter(
            tr("Coating table or model"),
            &["lbct", "ctab", "lbcm", "lbcb"],
        )
    }) {
        let p = p.display().to_string();
        if !s.contains(&p) {
            s.push(p);
        }
    }
}

fn spec_fields(ui: &mut Ui, id: egui::Id, spec: &mut CoatSpec) {
    let auto_at = definitions::auto_at(spec);
    let mut auto = definitions::auto_width(spec);
    for (i, n) in definitions::nums(spec).into_iter().enumerate() {
        if let Some(auto) = auto.as_mut().filter(|_| auto_at == Some(i)) {
            fields::check(ui, auto, tr("Automatic edge width")).on_hover_text(tr(
                "Width from 10 % to 90 % transmission. Automatic is 1 % of the edge wavelength, or 10 % of the FWHM for band filters",
            ));
        }
        if let Some(v) = (n.value)(spec) {
            fields::row(ui, n.name, |ui, lbl| {
                let v = lensbench_gui_kit::widgets::Num::new(v);
                ui.add(v.range(n.range.0..=n.range.1).max_decimals(6))
                    .labelled_by(lbl)
            });
        }
    }
    if let Some(auto) = auto {
        definitions::set_auto_width(spec, auto);
    }
    if let Some(on) = definitions::absorptive(spec) {
        fields::check(ui, on, tr("Absorptive (no reflection)"));
    }
    match spec {
        CoatSpec::Curve {
            wavelengths_nm,
            t,
            r,
        } => {
            // 行: 波長 [nm]・透過・反射（反射を使わなければ空）
            let mut on = !r.is_empty();
            let mut sh = CurveSheet {
                l: wavelengths_nm,
                t,
                r,
            };
            lensbench_gui_kit::widgets::sheet::show_temp(ui, id.with("curve"), &mut sh);
            if ui
                .checkbox(&mut on, tr("Also give reflection"))
                .on_hover_text(tr("Without it, reflection is 0 (absorptive)"))
                .changed()
            {
                definitions::set_reflection(spec, on);
            }
        }
        CoatSpec::Table { rows, .. } => {
            // 表は JSON の行で（[入射角 deg, 波長 µm, Rs, Rp, Ts, Tp]）
            let key = id.with("table_text");
            let mut txt: String = ui
                .ctx()
                .data(|d| d.get_temp(key))
                .unwrap_or_else(|| definitions::rows_text(rows));
            let lbl = ui.label(
                RichText::new(tr(
                    "One row per line: [incidence angle deg, wavelength µm, Rs, Rp, Ts, Tp] (e.g. a vendor table)",
                ))
                .small(),
            );
            let r = ui
                .add(
                    egui::TextEdit::multiline(&mut txt)
                        .code_editor()
                        .desired_rows(4)
                        .desired_width(f32::INFINITY),
                )
                .labelled_by(lbl.id);
            match definitions::read_rows(&txt) {
                Ok(v) if !v.is_empty() => {
                    if r.changed() {
                        definitions::set_rows(spec, v);
                    }
                }
                Ok(_) => {
                    ui.colored_label(ui.visuals().warn_fg_color, tr("No rows"));
                }
                Err(e) => {
                    ui.colored_label(ui.visuals().error_fg_color, lensbench_core::i18n::tr(&e));
                }
            }
            if r.has_focus() {
                ui.ctx().data_mut(|d| d.insert_temp(key, txt));
            } else {
                ui.ctx().data_mut(|d| d.remove::<String>(key));
            }
        }
        _ => {}
    }
}

fn curve_plot(ui: &mut Ui, id: egui::Id, spec: &CoatSpec, height: f32) {
    let c = match definitions::curves(spec) {
        Ok(c) => c,
        Err(e) => {
            ui.colored_label(ui.visuals().error_fg_color, lensbench_core::i18n::tr(&e));
            return;
        }
    };
    let ((lo, hi), [p0, p45]) = (c.range, c.lines);
    let plot = Plot::new(id)
        .height(height)
        .legend(Legend::default())
        .include_y(0.0)
        .include_y(1.0)
        .include_x(lo)
        .include_x(hi)
        .x_axis_label(tr("Wavelength [nm]"))
        .y_axis_label(tr("Transmission"));
    plot_tools::nav(ui, plot, true, |pl| {
        pl.line(plot_tools::line(trf("{}°", &[&0]), p0).color(theme::series(0)));
        if !p45.is_empty() {
            pl.line(
                plot_tools::line(trf("{}°", &[&45]), p45)
                    .color(theme::series(1))
                    .style(LineStyle::Dashed { length: 6.0 }),
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 読めなかったのは、開いて待っているときだけ出す
    #[test]
    fn a_failure_is_shown_only_while_waiting() {
        let mut t = SysTables::default();
        t.failed("x");
        assert!(t.list.is_none());
        t.open = true;
        t.failed("no system");
        assert_eq!(t.list, Some(Err("no system".to_string())));
    }
}
