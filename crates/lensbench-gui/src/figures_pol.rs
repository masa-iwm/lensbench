//! 偏光の解析の図: 瞳の偏光の図（pol-pupil-map）・透過率（transmission）・透過の扇（transmission-fan）・
//! 偏光による位相収差（pol-phase）

use egui::Ui;
use egui_plot::{Legend, Plot};
use lensbench_analysis::defs::{PolPhaseOut, PolPupilMapOut, TransFanOut, TransmissionOut};

use crate::figures::{weak, Out};
use crate::figures_aber::{draw, row_height, segments, warn_text};
use crate::i18n::{tr, trf};
use crate::plot_tools::{self, Series};
use crate::plots::fmt_sig;
use crate::theme;

/// この図の解析
pub(crate) const CMDS: &[&str] = &[
    "pol-pupil-map",
    "transmission",
    "transmission-fan",
    "pol-phase",
];

/// 図を描く。cmd がこの図でなければ None、描けない結果なら Some(false)
pub(crate) fn show(ui: &mut Ui, id: u64, gen: u64, cmd: &str, out: Out<'_>) -> Option<bool> {
    Some(match cmd {
        "pol-pupil-map" => out
            .get::<PolPupilMapOut>(ui, (id, cmd, "now"), gen)
            .is_some_and(|v| pupil_map(ui, id, &v)),
        "transmission" => out
            .get::<TransmissionOut>(ui, (id, cmd, "now"), gen)
            .is_some_and(|v| transmission(ui, id, &v)),
        "transmission-fan" => out
            .get::<TransFanOut>(ui, (id, cmd, "now"), gen)
            .is_some_and(|v| trans_fan(ui, id, &v)),
        "pol-phase" => out
            .get::<PolPhaseOut>(ui, (id, cmd, "now"), gen)
            .is_some_and(|v| phase(ui, id, &v)),
        _ => return None,
    })
}

fn warnings(ui: &mut Ui, w: &[String]) {
    if !w.is_empty() {
        ui.label(weak(ui, warn_text(w)));
    }
}

/// 瞳の偏光の図: 瞳の点ごとに偏光の楕円（大きさは電場の振幅、最大の楕円が点の間隔に収まる）
fn pupil_map(ui: &mut Ui, id: u64, v: &PolPupilMapOut) -> bool {
    if v.px.is_empty() {
        return false;
    }
    ui.label(weak(
        ui,
        trf(
            "Surface {} · transmission {} %",
            &[&v.surface, &fmt_sig(100.0 * v.transmission, 6)],
        ),
    ));
    warnings(ui, &v.warnings);
    let step =
        v.py.iter()
            .zip(&v.px)
            .filter(|(_, &x)| x == v.px[0])
            .map(|(&y, _)| y)
            .collect::<Vec<_>>()
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(f64::INFINITY, f64::min);
    let step = if step.is_finite() && step > 0.0 {
        step
    } else {
        0.25
    };
    let top = v
        .major
        .iter()
        .copied()
        .filter(|x| x.is_finite())
        .fold(0.0, f64::max);
    let k = if top > 0.0 { 0.45 * step / top } else { 0.0 };
    let h = row_height(ui, 1, 240.0);
    let plot = Plot::new(("pol-pupil-map", id))
        .height(h)
        .data_aspect(1.0)
        .x_axis_label("Px")
        .y_axis_label("Py");
    plot_tools::show(ui, plot, "", |p, _reg| {
        let col = theme::series(0);
        for i in 0..v.px.len() {
            let (a, b, t) = (v.major[i], v.minor[i], v.orientation[i].to_radians());
            if !(a.is_finite() && b.is_finite() && t.is_finite()) {
                continue;
            }
            let (c, s) = (t.cos(), t.sin());
            let pts: Vec<[f64; 2]> = (0..=32)
                .map(|m| {
                    let u = std::f64::consts::TAU * m as f64 / 32.0;
                    let (x, y) = (a * k * u.cos(), b * k * u.sin());
                    [v.px[i] + c * x - s * y, v.py[i] + s * x + c * y]
                })
                .collect();
            draw(p, vec![pts], col, false, "");
        }
    });
    true
}

/// 透過率: 横軸が視野の番号、波長ごとの線と重みの平均（破線）
fn transmission(ui: &mut Ui, id: u64, v: &TransmissionOut) -> bool {
    if v.fields.is_empty() {
        return false;
    }
    warnings(ui, &v.warnings);
    let h = row_height(ui, 1, 200.0);
    let plot = Plot::new(("transmission", id))
        .height(h)
        .legend(Legend::default())
        .x_axis_label(tr("Field"))
        .y_axis_label(tr("Transmission"));
    plot_tools::show(ui, plot, "", |p, reg| {
        let x: Vec<f64> = v.fields.iter().map(|f| f.field as f64).collect();
        for (w, wl) in v.wavelengths.iter().enumerate() {
            let col = theme::series(w);
            let y: Vec<f64> = v
                .fields
                .iter()
                .map(|f| f.waves.get(w).copied().unwrap_or(f64::NAN))
                .collect();
            let segs = segments(&x, &y);
            let name = format!("{} µm", fmt_sig(*wl, 4));
            reg.push(Series::new(name.clone(), col, &segs.concat()));
            draw(p, segs, col, false, &name);
        }
        let col = theme::series(v.wavelengths.len());
        let y: Vec<f64> = v.fields.iter().map(|f| f.total).collect();
        let segs = segments(&x, &y);
        let name = tr("Total").to_string();
        reg.push(Series::new(name.clone(), col, &segs.concat()));
        draw(p, segs, col, true, &name);
    });
    true
}

/// 透過の扇: 左が子午、右が球欠。線は視野 × 波長
fn trans_fan(ui: &mut Ui, id: u64, v: &TransFanOut) -> bool {
    if v.fans.is_empty() {
        return false;
    }
    warnings(ui, &v.warnings);
    let h = row_height(ui, 1, 200.0);
    ui.columns(2, |cols| {
        for (c, (title, tan)) in [(tr("Tangential"), true), (tr("Sagittal"), false)]
            .into_iter()
            .enumerate()
        {
            let ui = &mut cols[c];
            let plot = Plot::new(("transmission-fan", id, c))
                .height(h)
                .legend(Legend::default())
                .x_axis_label(if tan { "Py" } else { "Px" })
                .y_axis_label(title);
            plot_tools::show(ui, plot, "", |p, reg| {
                for (i, r) in v.fans.iter().enumerate() {
                    let col = theme::series(i);
                    let segs = segments(&v.p, if tan { &r.tangential } else { &r.sagittal });
                    let name = trf("Field {}, wavelength {}", &[&r.field, &r.wave]);
                    reg.push(Series::new(name.clone(), col, &segs.concat()));
                    draw(p, segs, col, false, &name);
                }
            });
        }
    });
    true
}

/// 位相収差: Ex・Ey の位相の、球欠（実線）・子午（破線）の扇
fn phase(ui: &mut Ui, id: u64, v: &PolPhaseOut) -> bool {
    if v.p.is_empty() {
        return false;
    }
    warnings(ui, &v.warnings);
    let h = row_height(ui, 1, 200.0);
    let plot = Plot::new(("pol-phase", id))
        .height(h)
        .legend(Legend::default())
        .x_axis_label(tr("Pupil coordinate"))
        .y_axis_label(tr("Phase [waves]"));
    plot_tools::show(ui, plot, "", |p, reg| {
        for (i, (name, y, dashed)) in [
            (tr("Sagittal x"), &v.sagittal_x, false),
            (tr("Sagittal y"), &v.sagittal_y, false),
            (tr("Tangential x"), &v.tangential_x, true),
            (tr("Tangential y"), &v.tangential_y, true),
        ]
        .into_iter()
        .enumerate()
        {
            let col = theme::series(i % 2);
            let segs = segments(&v.p, y);
            let name = name.to_string();
            reg.push(Series::new(name.clone(), col, &segs.concat()));
            draw(p, segs, col, dashed, &name);
        }
    });
    true
}
