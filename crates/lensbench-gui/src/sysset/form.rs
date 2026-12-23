//! 系の設定の共通の欄。
//!
//! 文書の系の値（`SysDoc`）を [`SysForm`] に移して欄で描き、描いた後に元へ書き戻す。系の窓にしかない項目は
//! [`Extra`] で差し込む。
//! 共通の項目: 開口の種類と値・エイミング・アフォーカル・テレセントリック・浮動開口・視野（種類・正規化・点・重み・
//! ケラレ係数）・波長（重み・主波長・既定の組）・環境（温度・気圧・屈折率の補正）。

use egui::{RichText, Ui};
use lensbench_core::system::{AfocalUnit, FieldNorm, VigInterp};
use lensbench_project::Environment;

use super::{section, ApertureField, Choice, Sec};
use super::{
    Aiming, ApertureKind, FieldKind, FieldPt, FieldSolve, SolveCond, Wave, AFOCAL_UNITS, PRESETS,
};
use crate::state_table::mark;
use lensbench_docedit::sys_parts::{SysHead, SysParts};
use lensbench_gui_base::i18n::tr;
use lensbench_gui_kit::theme;
use lensbench_gui_model::state_table::SysQ;

#[path = "form_sheets.rs"]
mod sheets;

/// 系の設定の共通の値
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SysForm {
    pub aperture: ApertureKind,
    /// 開口の値（F 値・NA など。Float の値は使わない）
    pub ap_value: f64,
    /// 入射瞳径 [mm]（種類を変えても残す）
    pub epd: f64,
    pub field_kind: FieldKind,
    /// 条件で定める視野の条件
    pub field_solve: FieldSolve,
    pub field_rect: bool,
    pub fields: Vec<FieldPt>,
    pub waves: Vec<Wave>,
    /// 主波長（1 から）
    pub primary: usize,
    pub telecentric: bool,
    pub aiming: Aiming,
    pub afocal: Option<AfocalUnit>,
    pub floating_clip: bool,
    pub mech_clip: bool,
    pub env: Environment,
    /// 定義した視野以外の点のケラレ係数を OpticStudio と同じ求め方にする（既定は連続）
    pub vig_os: bool,
}

/// 片方にしかない項目を共通の欄の間に差し込む
pub(crate) trait Extra {
    /// 開口の表の終わりの行（2 列の Grid の中）
    fn aperture_rows(&mut self, _ui: &mut Ui, _f: &mut SysForm) {}
    /// 開口の表の後
    fn after_aperture(&mut self, _ui: &mut Ui, _f: &SysForm) {}
    /// 視野の節の初めの行（物体。2 列の Grid の中）
    fn option_rows(&mut self, _ui: &mut Ui) {}
    /// 波長の表の後
    fn after_waves(&mut self, _ui: &mut Ui, _f: &mut SysForm) {}
    /// テレセントリックの欄を出すか
    fn telecentric(&self) -> bool {
        true
    }
}

impl SysForm {
    /// 組合せの値から
    pub(crate) fn of_combo<C: SysParts + SysHead>(c: &C) -> SysForm {
        SysForm {
            aperture: c.sys().aperture.kind,
            ap_value: if c.sys().aperture.kind.has_value() {
                c.sys().aperture.value
            } else {
                0.0
            },
            epd: 2.0 * SysParts::lead_semi(c),
            field_kind: c.sys().fields.kind,
            field_solve: c.field_solve().clone(),
            field_rect: c.sys().fields.norm == FieldNorm::Rect,
            fields: c.fields().clone(),
            waves: c.sys().wavelengths.clone(),
            primary: c.sys().primary,
            telecentric: c.sys().telecentric,
            aiming: c.sys().aiming,
            afocal: c.afocal(),
            floating_clip: c.sys().floating_clip,
            mech_clip: c.sys().mech_clip,
            env: c.sys().environment,
            vig_os: c.sys().vig_interp == Some(VigInterp::OpticStudio),
        }
    }

    /// 組合せへ書き戻す
    pub(crate) fn apply_to<C: SysParts + SysHead>(&self, c: &mut C) {
        c.sys_mut().aperture = lensbench_project::ApertureSpec {
            kind: self.aperture,
            value: match self.aperture {
                ApertureKind::Epd => self.epd,
                ApertureKind::Float => 0.0,
                _ => self.ap_value,
            },
        };
        c.set_stop_semi(if self.aperture == ApertureKind::Epd {
            lensbench_docedit::elem::STOP_SEMI
        } else {
            self.epd / 2.0
        });
        c.sys_mut().fields.kind = self.field_kind;
        *c.field_solve_mut() = self.field_solve.clone();
        c.sys_mut().fields.norm = if self.field_rect {
            FieldNorm::Rect
        } else {
            FieldNorm::Radial
        };
        c.set_fields(&self.fields.clone());
        c.sys_mut().wavelengths = self.waves.clone();
        c.sys_mut().primary = self.primary;
        c.sys_mut().telecentric = self.telecentric;
        c.sys_mut().aiming = self.aiming;
        c.set_afocal(self.afocal);
        c.sys_mut().floating_clip = self.floating_clip;
        c.sys_mut().mech_clip = self.mech_clip;
        c.sys_mut().environment = self.env;
        c.sys_mut().vig_interp = self.vig_os.then_some(VigInterp::OpticStudio);
    }
}

/// 数の欄。ドラッグ中・入力中は busy に
fn drag(ui: &mut Ui, name: egui::Id, dv: lensbench_gui_kit::widgets::Num, busy: &mut bool) {
    let r = ui.add(dv).labelled_by(name);
    *busy |= r.dragged() || r.has_focus();
}

/// 名前と、その横の「状態ごとに変える」の印（2 列の表の左の列）
fn marked(ui: &mut Ui, name: String, q: SysQ) -> egui::Response {
    ui.horizontal(|ui| {
        let r = ui.label(name);
        mark::sys(ui, q);
        r
    })
    .inner
}

/// 共通の欄を描く。ドラッグ中・入力中なら true
pub(crate) fn ui(ui: &mut Ui, f: &mut SysForm, ex: &mut dyn Extra) -> bool {
    let weak = theme::weak_text(ui.visuals());
    let id = ui.scope_id().with("sysform");
    let mut busy = false;

    section(ui, Sec::Aperture, |ui| {
        egui::Grid::new(id.with("ap"))
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                let lbl = marked(ui, tr("Aperture type").into(), SysQ::ApType);
                let before = f.aperture;
                egui::ComboBox::from_id_salt(id.with("apk"))
                    .selected_text(f.aperture.label())
                    .show_ui(ui, |ui| {
                        for &k in ApertureKind::ALL {
                            ui.selectable_value(&mut f.aperture, k, k.label());
                        }
                    })
                    .response
                    .labelled_by(lbl.id);
                if f.aperture != before && f.aperture.has_value() {
                    f.ap_value = f.aperture.initial();
                }
                ui.end_row();
                if f.aperture.has_value() {
                    let lbl = marked(ui, f.aperture.label().into(), SysQ::ApValue);
                    drag(
                        ui,
                        lbl.id,
                        lensbench_gui_kit::widgets::Num::new(&mut f.ap_value)
                            .range(1e-6..=1e6)
                            .max_decimals(6)
                            .suffix(f.aperture.unit()),
                        &mut busy,
                    );
                    ui.end_row();
                } else if f.aperture == ApertureKind::Epd {
                    let lbl = marked(ui, tr("Entrance pupil diameter [mm]").into(), SysQ::ApValue);
                    drag(
                        ui,
                        lbl.id,
                        lensbench_gui_kit::widgets::Num::new(&mut f.epd)
                            .range(1e-3..=1e4)
                            .max_decimals(4),
                        &mut busy,
                    );
                    ui.end_row();
                }
                ex.aperture_rows(ui, f);
            });
        ex.after_aperture(ui, f);
        ui.separator();
        // 像空間・エイミング・浮動開口
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Ray aiming"));
            for &a in Aiming::ALL {
                ui.radio_value(&mut f.aiming, a, a.label());
            }
        });
        egui::Grid::new(id.with("opt"))
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                if ex.telecentric() {
                    ui.label("");
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut f.telecentric, tr("Telecentric in object space"));
                        mark::sys(ui, SysQ::Telecentric);
                    });
                    ui.end_row();
                }
                ui.label(tr("Image space"));
                ui.horizontal(|ui| {
                    let mut on = f.afocal.is_some();
                    if ui.checkbox(&mut on, tr("Afocal")).changed() {
                        f.afocal = on.then(AfocalUnit::default);
                    }
                    if let Some(u) = f.afocal.as_mut() {
                        egui::ComboBox::from_id_salt(id.with("afu"))
                            .selected_text(u.label())
                            .width(80.0)
                            .show_ui(ui, |ui| {
                                for x in AFOCAL_UNITS {
                                    ui.selectable_value(u, x, x.label());
                                }
                            })
                            .response
                            .accessible_name(tr("Afocal unit"));
                    }
                });
                ui.end_row();
            });
        // 長い字の欄は 2 列の表の外に置く（細いエリアでは折り返す。表の中では折り返さず、節の幅を広げてしまう）
        ui.checkbox(
            &mut f.floating_clip,
            tr("Vignette rays outside fixed semi-diameters"),
        )
        .on_hover_text(tr(super::FLOATING_CLIP_HINT));
        ui.checkbox(&mut f.mech_clip, tr("Vignette rays at mechanical parts"))
            .on_hover_text(tr(super::MECH_CLIP_HINT));
    });
    section(ui, Sec::Fields, |ui| {
        egui::Grid::new(id.with("obj"))
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| ex.option_rows(ui));
        fields_ui(ui, f, id, &mut busy);
    });
    section(ui, Sec::Waves, |ui| {
        waves_ui(ui, f, id, &mut busy);
        ex.after_waves(ui, f);
    });
    section(ui, Sec::Env, |ui| {
        ui.horizontal_wrapped(|ui| {
            let lbl = ui.label(RichText::new(tr("Temperature")).color(weak));
            drag(
                ui,
                lbl.id,
                lensbench_gui_kit::widgets::Num::new(&mut f.env.temperature_c)
                    .range(-273.15..=1e4)
                    .suffix(" °C"),
                &mut busy,
            );
            let lbl = ui.label(RichText::new(tr("Pressure")).color(weak));
            drag(
                ui,
                lbl.id,
                lensbench_gui_kit::widgets::Num::new(&mut f.env.pressure_atm)
                    .range(0.0..=1e3)
                    .suffix(" atm"),
                &mut busy,
            );
            ui.checkbox(
                &mut f.env.adjust_index,
                tr("Adjust index to temperature and pressure"),
            );
        });
    });
    busy
}

/// 視野の種類・正規化・点の表
fn fields_ui(ui: &mut Ui, f: &mut SysForm, id: egui::Id, busy: &mut bool) {
    let weak = theme::weak_text(ui.visuals());
    ui.horizontal_wrapped(|ui| {
        let lbl = ui.label(RichText::new(tr("Field type")).color(weak));
        egui::ComboBox::from_id_salt(id.with("fk"))
            .selected_text(f.field_kind.label())
            .show_ui(ui, |ui| {
                for &k in FieldKind::ALL {
                    ui.selectable_value(&mut f.field_kind, k, k.label());
                }
            })
            .response
            .labelled_by(lbl.id);
        mark::sys(ui, SysQ::FieldType);
        ui.label(RichText::new(tr("Normalization")).color(weak));
        ui.radio_value(&mut f.field_rect, false, tr("Radial"));
        ui.radio_value(&mut f.field_rect, true, tr("Rectangular"));
    });
    if f.field_kind == FieldKind::Solve {
        let s = &mut f.field_solve;
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt(id.with("sc"))
                .selected_text(s.cond.label())
                .show_ui(ui, |ui| {
                    for k in SolveCond::ALL {
                        ui.selectable_value(&mut s.cond, k, k.label());
                    }
                })
                .response
                .accessible_name(tr("Condition"));
            let two = s.cond != SolveCond::Position;
            let lbl = ui.label(if two { tr("Surface 1") } else { tr("Surface") });
            ui.add(
                egui::TextEdit::singleline(&mut s.s1)
                    .hint_text(tr("id:surface, object or image"))
                    .desired_width(70.0),
            )
            .labelled_by(lbl.id);
            if two {
                let lbl = ui.label(tr("Surface 2"));
                ui.add(
                    egui::TextEdit::singleline(&mut s.s2)
                        .hint_text(tr("id:surface, object or image"))
                        .desired_width(70.0),
                )
                .labelled_by(lbl.id);
            }
        });
        ui.label(
            RichText::new(tr(
                "Solves the object so the primary-wavelength chief ray meets the condition (x, y below). Cannot be written to .zmx",
            ))
            .small()
            .color(weak),
        );
    }
    // ケラレ係数の列は持っているときか、選んだときだけ出す
    let vid = id.with("show_vig");
    let mut show_vig = ui
        .data(|d| d.get_temp::<bool>(vid))
        .unwrap_or_else(|| f.fields.iter().any(FieldPt::has_vig));
    if ui
        .checkbox(&mut show_vig, tr("Vignetting factors"))
        .changed()
    {
        ui.data_mut(|d| d.insert_temp(vid, show_vig));
    }
    if show_vig || f.vig_os {
        ui.checkbox(&mut f.vig_os, tr("OpticStudio-compatible interpolation"))
            .on_hover_text(tr(
                "Vignetting factors at points between the defined fields: as OpticStudio (steps between fields) instead of continuous. Use it to compare with OpticStudio",
            ));
    }
    let unit = super::field_unit(f.field_kind);
    let mut sh = sheets::FieldUi(sheets::FieldSheet {
        fields: &mut f.fields,
        vig: show_vig,
        unit,
    });
    let (_, b) = lensbench_gui_kit::widgets::sheet::show_temp(ui, id.with("fields"), &mut sh);
    *busy |= b;
}

/// 波長の表と既定の組
fn waves_ui(ui: &mut Ui, f: &mut SysForm, id: egui::Id, busy: &mut bool) {
    let weak = theme::weak_text(ui.visuals());
    let (_, b) = lensbench_gui_kit::widgets::sheet::show_temp(
        ui,
        id.with("waves"),
        &mut sheets::WaveUi(sheets::WaveSheet { f }),
    );
    *busy |= b;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tr("Presets:")).small().color(weak));
        for (name, set) in PRESETS {
            if ui.small_button(*name).clicked() {
                f.waves = set.iter().map(|&u| Wave::um(u)).collect();
                f.primary = if set.len() == 3 { 2 } else { 1 };
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use lensbench_docedit::sys_doc::SysDoc;
    use serde_json::json;

    /// 前の絞り（半径 semi）だけの文書の系の値
    fn lead_only(aperture: serde_json::Value, semi: f64) -> SysDoc {
        let doc = crate::combo::test_doc(
            aperture,
            vec![
                json!({"type": "stop", "semi": semi}),
                json!({"type": "air", "t": 5.0}),
            ],
        );
        SysDoc::new(&doc, None, &Default::default())
    }

    #[test]
    fn combo_round_trips() {
        let mut c = lead_only(json!({"type": "float", "value": 0.0}), 1.5);
        c.set_afocal(Some(AfocalUnit::Degrees));
        let f = SysForm::of_combo(&c);
        assert_eq!(f.epd, 3.0);
        let mut t = c.clone();
        f.apply_to(&mut t);
        assert_eq!(t, c);
        // 種類を変えて戻しても入射瞳径は残る（EPD 10 → F 値 → EPD。前の絞りの径が入射瞳径を覚えている）
        let mut c = lead_only(json!({"type": "epd", "value": 10.0}), 5.0);
        let mut f = SysForm::of_combo(&c);
        f.aperture = ApertureKind::FNum;
        f.ap_value = 5.0;
        f.apply_to(&mut c);
        let mut f = SysForm::of_combo(&c);
        f.aperture = ApertureKind::Epd;
        f.apply_to(&mut c);
        assert_eq!(
            (2.0 * SysParts::lead_semi(&c), c.sys().aperture.value),
            (10.0, 10.0)
        );
        // ケラレ係数の求め方はプロジェクトの vig_interp（既定の連続は書かない）
        let doc = |c: &SysDoc| serde_json::to_value(c.doc()).unwrap();
        let mut f = SysForm::of_combo(&c);
        f.vig_os = true;
        f.apply_to(&mut c);
        assert_eq!(doc(&c)["vig_interp"], "opticstudio");
        f.vig_os = false;
        f.apply_to(&mut c);
        assert!(doc(&c).get("vig_interp").is_none());
    }
}
