//! 熱の構成（OpticStudio の Make Thermal、serve の `thermal`）の設定の欄と結果。構成 1 が今の系、ほかが与えた温度の系で、
//! 読み込んだ系は変えない。.zmx への書き出しは [`crate::app`] の実行の操作（`write` の `thermal`）

use egui::{RichText, Ui};
use lensbench_engine::session::views::{ThermalPoint, ThermalView};
use lensbench_engine::ThermalReq;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::sheet::{self, Cell, Sheet, SheetState};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json_view::fmt_num;
use crate::optim_panel::section;

/// 設定の欄は書いたままの文字で持つ（Web 版の別の窓との写しは serde で。表の選択は写さない）
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ThermalPanel {
    /// 足す構成の温度 [°C]（コンマ区切り）
    pub temps: String,
    /// 足す構成の気圧 [atm]（コンマ区切り、空なら今の気圧）
    pub pressures: String,
    /// 結果の 2 つの表の選択
    #[serde(skip)]
    pub configs_sheet: SheetState,
    #[serde(skip)]
    pub rows_sheet: SheetState,
}

/// コンマ区切りの数（空は空の並び）
fn numbers(s: &str) -> Result<Vec<f64>, String> {
    s.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| {
            (x.parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .ok_or_else(|| trf("{} is not a number", &[&x]))
        })
        .collect()
}

/// 数の並びを欄の文字に
fn joined(v: &[f64]) -> String {
    let v: Vec<String> = v.iter().map(f64::to_string).collect();
    v.join(", ")
}

impl ThermalPanel {
    /// 何も書いていないか
    pub(crate) fn is_empty(&self) -> bool {
        self.temps.trim().is_empty() && self.pressures.trim().is_empty()
    }

    /// serve の `thermal` の params（保存するファイル・プロジェクトの `design.thermal` と同じ形）
    pub(crate) fn params(&self) -> Result<Value, String> {
        let r = ThermalReq {
            temps: numbers(&self.temps)?,
            pressures: numbers(&self.pressures)?,
        };
        if r.temps.is_empty() {
            return Err(tr("Give one or more temperatures").into());
        }
        if !r.pressures.is_empty() && r.pressures.len() != r.temps.len() {
            return Err(trf(
                "{} pressures for {} temperatures",
                &[&r.pressures.len(), &r.temps.len()],
            ));
        }
        serde_json::to_value(r).map_err(|e| e.to_string())
    }

    /// [`ThermalPanel::params`] の形から
    pub(crate) fn set_params(&mut self, v: &Value) -> Result<(), String> {
        let r: ThermalReq = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        self.temps = joined(&r.temps);
        self.pressures = joined(&r.pressures);
        Ok(())
    }

    /// 写した設定 v を当てる（表の選択は残す）。読めなければ何もしない
    pub(crate) fn set_copy(&mut self, v: &Value) {
        if let Ok(n) = ThermalPanel::deserialize(v) {
            self.temps = n.temps;
            self.pressures = n.pressures;
        }
    }
}

/// 設定の欄を描く
pub(crate) fn settings(ui: &mut Ui, p: &mut ThermalPanel) {
    section(ui, "thermal_sec", tr("Settings"), |ui| {
        egui::Grid::new("thermal-grid")
            .num_columns(2)
            .show(ui, |ui| {
                let lbl = ui.label(tr("Temperatures [°C]"));
                ui.add(egui::TextEdit::singleline(&mut p.temps).hint_text("-20, 60"))
                    .labelled_by(lbl.id);
                ui.end_row();
                let lbl = ui.label(tr("Pressures [atm]"));
                ui.add(
                    egui::TextEdit::singleline(&mut p.pressures)
                        .hint_text(tr("(current pressure)")),
                )
                .labelled_by(lbl.id);
                ui.end_row();
            });
        let weak = theme::weak_text(ui.visuals());
        ui.label(
            RichText::new(tr(
                "Configuration 1 is the current system and the others are the system at the given temperatures (curvatures, thicknesses, aspheric terms and sizes scaled with the thermal expansion, indices from the temperature). The opened system is not changed",
            ))
            .small()
            .color(weak),
        );
    });
}

/// 見るだけのセル（写せる）
fn show_num(x: f64) -> Cell {
    let t = if x.is_finite() {
        fmt_num(x)
    } else {
        "—".into()
    };
    Cell::text(t).ro(Some(String::new()))
}

/// 構成ごとの近軸量の表
struct Configs<'a>(&'a [ThermalPoint]);

impl Sheet for Configs<'_> {
    fn rows(&self) -> usize {
        self.0.len()
    }
    fn cols(&self) -> usize {
        7
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        [
            tr("Config"),
            tr("Temperature [°C]"),
            tr("Pressure [atm]"),
            tr("Focal length [mm]"),
            tr("Working F/#"),
            tr("Paraxial focus [mm]"),
            tr("Focus shift [mm]"),
        ][col]
            .into()
    }
    fn header_tip(&self, col: usize, _cur: Option<usize>) -> String {
        match col {
            5 => tr("Paraxial image position from the image surface of that configuration").into(),
            6 => tr("Change of the paraxial focus from configuration 1").into(),
            _ => String::new(),
        }
    }
    fn width(&self, col: usize) -> f32 {
        [46.0, 96.0, 90.0, 110.0, 80.0, 124.0, 110.0][col]
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let p = &self.0[row];
        show_num(match col {
            0 => (row + 1) as f64,
            1 => p.temperature,
            2 => p.pressure,
            3 => p.efl,
            4 => p.wfno,
            5 => p.focus,
            _ => p.focus - self.0[0].focus,
        })
    }
    fn set(&mut self, _row: usize, _col: usize, _text: &str) -> Result<(), String> {
        Err(String::new())
    }
    fn can_insert(&self) -> bool {
        false
    }
}

/// マルチコンフィグの表（行がパラメータ、列が構成）
struct Rows<'a>(&'a ThermalView);

impl Sheet for Rows<'_> {
    fn rows(&self) -> usize {
        self.0.rows.len()
    }
    fn cols(&self) -> usize {
        1 + self.0.configs.len()
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        match col {
            0 => tr("Parameter").into(),
            k => trf("Config {}", &[&k]),
        }
    }
    fn width(&self, _col: usize) -> f32 {
        100.0
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let r = &self.0.rows[row];
        match col {
            0 => Cell::text(r.param.clone()).ro(Some(String::new())),
            k => show_num(r.values.get(k - 1).copied().unwrap_or(f64::NAN)),
        }
    }
    fn set(&mut self, _row: usize, _col: usize, _text: &str) -> Result<(), String> {
        Err(String::new())
    }
    fn can_insert(&self) -> bool {
        false
    }
}

/// 結果を描く
pub(crate) fn result_ui(ui: &mut Ui, p: &mut ThermalPanel, r: &ThermalView) {
    sheet::show(
        ui,
        "thermal_configs",
        &mut p.configs_sheet,
        &mut Configs(&r.configs),
    );
    egui::CollapsingHeader::new(trf("Values of the configurations ({})", &[&r.rows.len()]))
        .id_salt("thermal_rows_sec")
        .show(ui, |ui| {
            sheet::show(ui, "thermal_rows", &mut p.rows_sheet, &mut Rows(r));
        });
    let warn = theme::warn(ui.visuals());
    for w in &r.warnings {
        ui.label(
            RichText::new(format!("⚠ {}", lensbench_core::i18n::tr(w)))
                .small()
                .color(warn),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fields_make_the_request_and_come_back() {
        let set = |t: &str, p: &str| ThermalPanel {
            temps: t.into(),
            pressures: p.into(),
            ..Default::default()
        };
        let p = set(" -20, 60 ", "");
        let v = p.params().unwrap();
        assert_eq!(v, json!({ "temps": [-20.0, 60.0] }));
        let mut q = ThermalPanel::default();
        assert!(q.is_empty());
        q.set_params(&v).unwrap();
        assert_eq!((q.temps.as_str(), q.pressures.as_str()), ("-20, 60", ""));
        assert_eq!(q.params().unwrap(), v);
        for bad in [
            set("", ""),
            set("20, x", ""),
            set("20, inf", ""),
            set("20, 30", "1"),
        ] {
            assert!(bad.params().is_err(), "{} / {}", bad.temps, bad.pressures);
        }
        assert!(q.set_params(&json!({ "temp": [1] })).is_err());
    }
}
