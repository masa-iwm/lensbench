//! カタログの一覧の絞り込みの欄（条件と絞り込みは [`lensbench_gui_model::catalog`]）

use super::*;
use lensbench_gui_model::catalog::ASPHERIC_TIP;

/// 範囲の入力（チェックで有効にする）
pub(super) fn range_ui(ui: &mut Ui, label: &str, r: &mut Range, default: (f64, f64)) {
    ui.label(label);
    let mut on = r.min.is_some();
    let c = ui.checkbox(&mut on, tr("Min"));
    if c.changed() {
        r.min = on.then_some(default.0);
    }
    if let Some(m) = r.min.as_mut() {
        ui.add(lensbench_gui_kit::widgets::Num::new(m))
            .labelled_by(c.id);
    }
    let mut on = r.max.is_some();
    let c = ui.checkbox(&mut on, tr("Max"));
    if c.changed() {
        r.max = on.then_some(default.1);
    }
    if let Some(m) = r.max.as_mut() {
        ui.add(lensbench_gui_kit::widgets::Num::new(m))
            .labelled_by(c.id);
    }
}

/// 文書で選んでいる要素 id（径 d）に合う機構部品だけを出す札。もう一度押すと外す
pub(super) fn fits_chip(ui: &mut Ui, q: &mut LensFilter, id: &str, d: f64) {
    let want = mech_for(id, d);
    let on = q.fit.as_ref() == Some(&want);
    let r = ui
        .selectable_label(on, trf("Fits {}", &[&id]))
        .on_hover_text(fit_hint(&want));
    if r.gained_focus() {
        r.scroll_to_me(None);
    }
    if r.clicked() {
        q.set_fit((!on).then_some(want));
    }
}

/// 種類の札
pub(super) fn kind_chips(ui: &mut Ui, q: &mut LensFilter, kinds: &KindChoices) {
    for c in kinds.chips() {
        let r = ui.selectable_label(c.on(q), c.label);
        // キーで移ったとき、端の外の札が見えるように
        if r.gained_focus() {
            r.scroll_to_me(None);
        }
        if r.clicked() {
            c.apply(q);
        }
    }
}

/// 種類の札を並べる幅が無いとき: 今の種類の名前のボタンから、札を折り返して並べた欄を開く
pub(super) fn kind_menu(ui: &mut Ui, q: &mut LensFilter, kinds: &KindChoices) {
    let on = q.category.is_some() || q.kind_group.is_some();
    let b = ui
        .add(egui::Button::new(format!("{} ⏷", kind_name(q))).selected(on))
        .on_hover_text(tr("Kind"));
    egui::Popup::menu(&b).width(300.0).show(|ui| {
        lensbench_gui_kit::widgets::menu::dropdown(ui, |ui| {
            ui.horizontal_wrapped(|ui| kind_chips(ui, q, kinds));
        });
    });
}

/// 「絞り込み」の欄: 種類・メーカー・符号・枚数・焦点距離・径・仕様と、カメラならマウント・センサの対角（ボタン b で開き、外を押すか Esc で閉じる）。
/// 開いているか
pub(super) fn filter_popup(
    b: &egui::Response,
    q: &mut LensFilter,
    vendors: &[String],
    kinds: &KindChoices,
) -> bool {
    egui::Popup::from_toggle_button_response(b)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(340.0)
        .show(|ui| {
            lensbench_gui_kit::widgets::menu::scroll(ui, |ui| filter_rows(ui, q, vendors, kinds));
        })
        .is_some()
}

fn filter_rows(ui: &mut Ui, q: &mut LensFilter, vendors: &[String], kinds: &KindChoices) {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Kind"));
        kind_chips(ui, q, kinds);
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Vendor"));
        ui.selectable_value(&mut q.vendor, String::new(), tr("All vendors"));
        for v in vendors {
            ui.selectable_value(&mut q.vendor, v.clone(), v);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut q.sign, Sign::Any, tr("Both signs"));
        ui.selectable_value(&mut q.sign, Sign::Positive, tr("Positive"));
        ui.selectable_value(&mut q.sign, Sign::Negative, tr("Negative"));
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Lens count"));
        ui.selectable_value(&mut q.pieces, 0, tr("All"));
        ui.selectable_value(&mut q.pieces, 1, "1");
        ui.selectable_value(&mut q.pieces, 2, "2");
        ui.selectable_value(&mut q.pieces, 3, "3+");
        ui.checkbox(&mut q.aspheric, tr("Aspheric"))
            .on_hover_text(tr(ASPHERIC_TIP));
    });
    ui.horizontal_wrapped(|ui| {
        range_ui(ui, tr("Focal length [mm]"), &mut q.efl, (10.0, 100.0));
    });
    ui.horizontal_wrapped(|ui| {
        range_ui(ui, tr("Diameter [mm]"), &mut q.diameter, (5.0, 25.4));
    });
    if q.of_cameras() {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Mount"));
            ui.selectable_value(&mut q.mount, String::new(), tr("All mounts"));
            for m in &kinds.mounts {
                ui.selectable_value(&mut q.mount, m.clone(), m);
            }
        });
        ui.horizontal_wrapped(|ui| {
            range_ui(ui, tr("Sensor diagonal [mm]"), &mut q.sensor, (20.0, 45.0));
        });
    }
    ui.horizontal(|ui| {
        ui.label(tr("Specs"));
        let r = ui.add(
            egui::TextEdit::singleline(&mut q.spec)
                .hint_text(tr("e.g. wavelength_nm=633"))
                .desired_width(200.0),
        );
        lensbench_gui_kit::widgets::name_field(&r, tr("e.g. wavelength_nm=633"), &q.spec);
        r.on_hover_text(tr(
            "Spec conditions (space separated, all must hold): name (present), name=value (numbers equal, range specs contain, strings contain), name=a..b, name>=value, <=, >, <. efl, diameter and thickness also compare the list values. Example: wavelength_nm=633 extinction_ratio>=1000",
        ));
    });
    if let Err(e) = parse_spec_filters(&q.spec) {
        ui.colored_label(theme::error(ui.visuals()), lensbench_core::i18n::tr(&e));
    }
    let kind = q.category.is_some() || q.kind_group.is_some();
    if ui
        .add_enabled(
            kind || !q.active().is_empty(),
            egui::Button::new(tr("Clear all")),
        )
        .clicked()
    {
        q.set_kind(None, None);
        for (c, _) in q.active() {
            q.clear(c);
        }
    }
}
