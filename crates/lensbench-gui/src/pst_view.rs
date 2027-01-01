//! 迷光の PST（`pst`）の図: 入射角ごとの PST の対数グラフと、選んだ角度の経路ごとのパワーの表

use egui::Ui;
use egui_plot::{Line, Plot, Points};
use serde_json::Value;

use crate::figures::weak;
use lensbench_core::text::fmt_sig;
use lensbench_gui_base::i18n::tr;
use lensbench_gui_kit::theme;
use lensbench_gui_model::pst;

/// PST の図。sel は経路の表を出す角度の番号（0 始まり。図の見方として選ぶ）
pub(crate) fn show(ui: &mut Ui, id: u64, v: &Value, sel: &mut usize) -> bool {
    let Some(angles) = v["angles"].as_array() else {
        return false;
    };
    ui.label(weak(ui, pst::head_line(v)));
    let pts = pst::points(v);
    if *sel >= angles.len() {
        *sel = 0;
    }
    let mut views = Vec::new();
    if angles.len() > 1 {
        views.extend(angles.iter().map(pst::angle_name));
    }
    crate::figure_view::set_head(
        ui,
        id,
        crate::figure_view::Head {
            cmd: "pst".into(),
            views,
            ..Default::default()
        },
    );
    let chosen = angles
        .get(*sel)
        .and_then(|a| Some([a["angle_deg"].as_f64()?, a["pst"].as_f64()?]))
        .filter(|p| p[1] > 0.0)
        .map(|p| [p[0], p[1].log10()]);
    let h = (ui.available_height() * 0.45).clamp(180.0, 420.0);
    let plot = Plot::new(("pst", id))
        .height(h)
        .x_axis_label(tr("Source angle [deg]"))
        .y_axis_label(tr("PST (log scale)"))
        .y_axis_formatter(|m, _| pst::log_tick(m.value));
    let accent = theme::series(0);
    lensbench_gui_kit::plot_tools::show(ui, plot, "°", |p, reg| {
        reg.push(lensbench_gui_kit::plot_tools::Series::new(
            "PST".to_string(),
            accent,
            &pts,
        ));
        p.line(Line::new("PST", pts.clone()).color(accent).width(1.6_f32));
        p.points(Points::new("", pts.clone()).color(accent).radius(3.0));
        if let Some(c) = chosen {
            p.points(Points::new("", vec![c]).color(theme::series(1)).radius(5.5));
        }
    });
    if pts.len() < angles.len() {
        ui.label(weak(
            ui,
            tr("Angles where no light reaches the detector are left out"),
        ));
    }
    if let Some(a) = angles.get(*sel) {
        ui.label(weak(ui, pst::angle_line(a)));
    }
    let n = |x: &Value| fmt_sig(x.as_f64().unwrap_or(f64::NAN), 4);
    let empty = Vec::new();
    let rows = angles
        .get(*sel)
        .and_then(|a| a["paths"].as_array())
        .unwrap_or(&empty);
    if rows.is_empty() {
        return true;
    }
    egui::ScrollArea::horizontal()
        .id_salt(("pst-paths", id))
        .show(ui, |ui| {
            egui::Grid::new(("pst-paths-grid", id))
                .striped(true)
                .spacing([14.0, 4.0])
                .show(ui, |ui| {
                    for h in [
                        "#",
                        tr("Reflections"),
                        tr("Power [W]"),
                        tr("Fraction"),
                        tr("Rays"),
                        tr("Events"),
                    ] {
                        ui.strong(h);
                    }
                    ui.end_row();
                    for r in rows {
                        ui.label(r["rank"].to_string());
                        ui.label(r["reflections"].to_string());
                        ui.label(n(&r["power_w"]));
                        ui.label(n(&r["fraction"]));
                        ui.label(r["rays"].to_string());
                        ui.label(r["events"].as_str().unwrap_or_default());
                        ui.end_row();
                    }
                });
        });
    true
}
