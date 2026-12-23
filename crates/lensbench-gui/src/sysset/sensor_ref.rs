//! 検出器のセンサの出どころ: 欄に書いた値か、カタログのカメラの参照（`{"catalog": {"vendor", "part"}, "mode", "channel"}`）。
//! 参照ならセンサの欄は出さず、モード・色を選び、品の値を写して参照を外せる

use egui::{RichText, Ui};
use lensbench_project::device_ref::{sensor_ref, SensorRef};
use serde_json::{Map, Value};

use crate::catalog::devices;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;
use lensbench_gui_model::catalog::{channel_name, not_listed_text, sensor_text, CHANNELS};

/// 参照 r を検出器の `sensor` の値に
fn ref_value(r: &SensorRef) -> Value {
    serde_json::to_value(r).unwrap_or(Value::Null)
}

/// 検出器 det の項目 params のセンサの欄の出どころ。書き換えたら params を直す。返すのはセンサがカタログの参照か
pub(super) fn ui(ui: &mut Ui, det: &str, params: &mut Map<String, Value>, id: egui::Id) -> bool {
    let weak = theme::weak_text(ui.visuals());
    let devs = devices::get(ui);
    let cur: Option<Result<SensorRef, String>> = params.get("sensor").and_then(sensor_ref);
    let shown = match &cur {
        Some(Ok(r)) => Some((r.catalog.vendor.as_str(), r.catalog.part.as_str())),
        _ => None,
    };
    let mut set: Option<Value> = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Sensor from"));
        crate::state_table::mark::sensor(ui, det);
        let label = tr("Catalog camera");
        if let Some(p) = devices::pick(
            ui,
            id.with("cam"),
            label,
            &devs,
            true,
            shown,
            Some(tr("Values below")),
        ) {
            let old = cur.as_ref().and_then(|r| r.as_ref().ok());
            set = match p {
                Some(d) => Some(d.sensor_ref()),
                None => devs.sensor_without_ref(old),
            };
        }
    });
    if let Some(v) = set.take() {
        params.insert("sensor".into(), v);
        return params.get("sensor").and_then(sensor_ref).is_some();
    }
    let r = match cur {
        None => return false,
        Some(Err(e)) => {
            ui.colored_label(theme::error(ui.visuals()), e);
            return true;
        }
        Some(Ok(r)) => r,
    };
    let Some(d) = devs.find(&r.catalog.vendor, &r.catalog.part).cloned() else {
        if devs.loaded {
            ui.colored_label(ui.visuals().warn_fg_color, not_listed_text(&r.catalog));
        }
        return true;
    };
    let mut next = r.clone();
    ui.horizontal_wrapped(|ui| {
        let (modes, def) = d.modes();
        if !modes.is_empty() {
            ui.label(tr("Mode"));
            let def_text = trf("Default ({})", &[&def]);
            let shown = r.mode.clone().unwrap_or_else(|| def_text.clone());
            let resp = egui::ComboBox::from_id_salt(id.with("mode"))
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(r.mode.is_none(), &def_text).clicked() {
                        next.mode = None;
                    }
                    for m in &modes {
                        if ui.selectable_label(r.mode.as_ref() == Some(m), m).clicked() {
                            next.mode = Some(m.clone());
                        }
                    }
                });
            resp.response.accessible_name(tr("Mode"));
        }
        if d.color() {
            ui.label(tr("Color"));
            let resp = egui::ComboBox::from_id_salt(id.with("channel"))
                .selected_text(channel_name(r.channel))
                .show_ui(ui, |ui| {
                    for c in CHANNELS {
                        if ui.selectable_label(r.channel == c, channel_name(c)).clicked() {
                            next.channel = c;
                        }
                    }
                });
            resp.response.accessible_name(tr("Color"));
        }
        if ui
            .button(tr("Copy values"))
            .on_hover_text(tr("Writes the camera's values into the sensor fields to change them (the project no longer refers to the catalog item)"))
            .clicked()
        {
            set = devs.sensor_value(&r);
        }
    });
    if let Some(v) = set {
        params.insert("sensor".into(), v);
        return false;
    }
    if next != r {
        params.insert("sensor".into(), ref_value(&next));
    }
    ui.label(RichText::new(d.summary()).small().color(weak));
    match d.sensor(r.mode.as_deref(), r.channel) {
        Ok((s, notes)) => {
            ui.label(RichText::new(sensor_text(&s)).small().color(weak));
            for n in notes {
                ui.label(
                    RichText::new(lensbench_core::i18n::tr(&n))
                        .small()
                        .color(weak),
                );
            }
        }
        Err(e) => {
            ui.colored_label(theme::error(ui.visuals()), lensbench_core::i18n::tr(&e));
        }
    }
    true
}
