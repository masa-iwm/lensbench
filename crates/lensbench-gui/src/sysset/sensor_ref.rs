//! 検出器のセンサの出どころ: 欄に書いた値か、カタログのカメラの参照（`{"catalog": {"vendor", "part"}, "mode", "channel"}`）。
//! 参照ならセンサの欄は出さず、モード・色を選び、品の値を写して参照を外せる

use egui::{RichText, Ui};
use lensbench_project::device_ref::{sensor_ref, SensorRef};
use lensbench_project::light::Channel;
use serde_json::{Map, Value};

use crate::catalog::devices;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;
use lensbench_gui_model::catalog::{Device, Devices};

/// 参照 r を検出器の `sensor` の値に
fn ref_value(r: &SensorRef) -> Value {
    serde_json::to_value(r).unwrap_or(Value::Null)
}

/// 品 d の新しい参照（モードは品の既定、カラーは全部の色の画素）
fn new_ref(d: &Device) -> Value {
    let mut m = Map::new();
    m.insert("catalog".into(), d.part_ref());
    Value::Object(m)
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
                Some(d) => Some(new_ref(&d)),
                // 参照を外す: 品の値を写す。品が一覧に無ければ参照のまま（黙って仮の値にして型番を失わない。
                // 下に「カタログにありません」が出ている）。参照の形が読めなければ仮の値
                None => match copied(&devs, old) {
                    Some(v) => Some(v),
                    None if old.is_some() => None,
                    None => Some(placeholder()),
                },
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
            ui.colored_label(
                ui.visuals().warn_fg_color,
                trf("{} {} is not in the catalogs (add its catalog folder in File > Catalog folders…)", &[&r.catalog.vendor, &r.catalog.part]),
            );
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
            let name = |c: Option<Channel>| match c {
                Some(Channel::R) => tr("Red"),
                Some(Channel::G) => tr("Green"),
                Some(Channel::B) => tr("Blue"),
                None => tr("All (color pixel grid)"),
            };
            let resp = egui::ComboBox::from_id_salt(id.with("channel"))
                .selected_text(name(r.channel))
                .show_ui(ui, |ui| {
                    for c in [None, Some(Channel::R), Some(Channel::G), Some(Channel::B)] {
                        if ui.selectable_label(r.channel == c, name(c)).clicked() {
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
            if let Some(v) = copied(&devs, Some(&r)) {
                set = Some(v);
            }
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
            let t = trf(
                "Full well {} e⁻, read noise {} e⁻, {} bits",
                &[
                    &crate::json_view::fmt_num(s.full_well),
                    &crate::json_view::fmt_num(s.read_noise),
                    &s.bits,
                ],
            );
            ui.label(RichText::new(t).small().color(weak));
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

/// 参照 r の品の値（プロジェクトの `sensor` の形）。品が一覧に無いか読めなければ None
fn copied(devs: &Devices, r: Option<&SensorRef>) -> Option<Value> {
    let r = r?;
    let d = devs.find(&r.catalog.vendor, &r.catalog.part)?;
    let (s, _) = d.sensor(r.mode.as_deref(), r.channel).ok()?;
    serde_json::to_value(s).ok()
}

/// 仮のセンサ（新しいカメラと同じ値）
fn placeholder() -> Value {
    crate::combo::new_detector(lensbench_project::light::CAMERA)
        .params
        .get("sensor")
        .cloned()
        .unwrap_or(Value::Null)
}
