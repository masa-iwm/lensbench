//! .zmx への書き出しと、熱の構成を作って .zmx に書き出す窓（OpticStudio の Make Thermal、[`lensbench_core::thermal`]）。
//! 読み込んだ系は変えず、今の構成を構成 1 にし、温度ごとに構成を足した系を書き出す

use super::*;
use lensbench_engine::ThermalReq;

/// 熱の構成の窓の欄
#[derive(Default)]
pub(super) struct ThermalDlg {
    /// 足す構成の温度 [°C]（コンマ区切り）
    temps: String,
    /// 足す構成の気圧 [atm]（コンマ区切り、空なら今の気圧）
    pressures: String,
    /// 欄を読めなかった理由
    error: Option<String>,
}

/// コンマ区切りの数（空は空の並び）
fn numbers(s: &str) -> Result<Vec<f64>, String> {
    s.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| {
            x.parse::<f64>()
                .map_err(|_| trf("{} is not a number", &[&x]))
        })
        .collect()
}

impl ThermalDlg {
    /// 欄から書き出しの熱の構成を作る
    fn req(&self) -> Result<ThermalReq, String> {
        let temps = numbers(&self.temps)?;
        if temps.is_empty() {
            return Err(tr("Give one or more temperatures").to_string());
        }
        Ok(ThermalReq {
            temps,
            pressures: numbers(&self.pressures)?,
        })
    }
}

impl Core {
    /// 今の系を .zmx に書き出す
    pub(super) fn write_zmx(&mut self) {
        let d = crate::files::FileDialog::new().add_filter("Zemax", &["zmx"]);
        self.save_as(d, |c, p| {
            c.call(
                Tag::Write,
                Call::Write {
                    path: p,
                    thermal: None,
                },
            )
        });
    }

    /// 系のレポート（HTML）か系のまとめの Excel のブックを書き出す（保存先を選ぶ）
    pub(super) fn write_report(&mut self, xlsx: bool) {
        let d = if xlsx {
            crate::files::FileDialog::new()
                .add_filter("Excel", &["xlsx"])
                .set_file_name("system.xlsx")
        } else {
            crate::files::FileDialog::new()
                .add_filter("HTML", &["html"])
                .set_file_name("report.html")
        };
        self.save_as(d, move |c, mut p| {
            // 拡張子で HTML と Excel を分けるので、無ければ付ける（Linux の窓は補わない）
            if p.extension().is_none() {
                p.set_extension(if xlsx { "xlsx" } else { "html" });
            }
            let layout = Some(c.report_layout_to_write());
            c.call(
                Tag::Report,
                Call::Report(Box::new(lensbench_engine::ReportReq {
                    file: p.display().to_string(),
                    layout,
                    ..Default::default()
                })),
            )
        });
    }

    /// 要素の図面（ISO 10110、特注の要素）を HTML に書き出す（保存先を選ぶ）
    pub(super) fn write_drawings(&mut self) {
        let d = crate::files::FileDialog::new()
            .add_filter("HTML", &["html"])
            .set_file_name("drawings.html");
        self.save_as(d, |c, p| {
            c.call(
                Tag::Drawing,
                Call::Drawing(Box::new(lensbench_engine::DrawingReq {
                    file: p.display().to_string(),
                    ..Default::default()
                })),
            )
        });
    }

    /// 熱の構成の窓を開く
    pub(super) fn open_thermal(&mut self) {
        if self.d.thermal.is_none() {
            self.d.thermal = Some(ThermalDlg::default());
        }
    }

    /// 熱の構成の窓
    pub(super) fn thermal_window(&mut self, ctx: &egui::Context) {
        let Some(dlg) = &mut self.d.thermal else {
            return;
        };
        let mut open = true;
        let mut go = None;
        egui::Window::new(tr("Make thermal configurations"))
            .open(&mut open)
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(tr(
                        "Writes a .zmx whose configuration 1 is the current system and the others are the system at the given temperatures (curvatures, thicknesses, aspheric terms and sizes scaled with the thermal expansion, indices from the temperature). The opened system is not changed",
                    ))
                    .small()
                    .weak(),
                );
                egui::Grid::new("thermal-grid").num_columns(2).show(ui, |ui| {
                    let lbl = ui.label(tr("Temperatures [°C]"));
                    ui.add(egui::TextEdit::singleline(&mut dlg.temps).hint_text("-20, 60")).labelled_by(lbl.id);
                    ui.end_row();
                    let lbl = ui.label(tr("Pressures [atm]"));
                    ui.add(
                        egui::TextEdit::singleline(&mut dlg.pressures)
                            .hint_text(tr("(current pressure)")),
                    ).labelled_by(lbl.id);
                    ui.end_row();
                });
                if let Some(e) = &dlg.error {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
                if ui.button(tr("Export to .zmx…")).clicked() {
                    match dlg.req() {
                        Ok(r) => go = Some(r),
                        Err(e) => dlg.error = Some(e),
                    }
                }
            });
        if !open {
            self.d.thermal = None;
        }
        if let Some(r) = go {
            if let Some(d) = &mut self.d.thermal {
                d.error = None;
            }
            let d = crate::files::FileDialog::new().add_filter("Zemax", &["zmx"]);
            self.save_as(d, move |c, p| {
                c.call(
                    Tag::Write,
                    Call::Write {
                        path: p,
                        thermal: Some(r),
                    },
                )
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thermal_fields_are_read() {
        let d = ThermalDlg {
            temps: " -20, 60 ".into(),
            pressures: "".into(),
            error: None,
        };
        let r = d.req().unwrap();
        assert_eq!((r.temps, r.pressures), (vec![-20.0, 60.0], vec![]));
        let d = ThermalDlg {
            temps: "".into(),
            ..Default::default()
        };
        assert!(d.req().is_err());
        let d = ThermalDlg {
            temps: "20, x".into(),
            ..Default::default()
        };
        assert!(d.req().is_err());
    }
}
