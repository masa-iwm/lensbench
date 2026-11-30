//! 視野の格子の図: MTF Map（mtf-map）・RMS Field Map（rms-map）

use egui::Ui;
use lensbench_analysis::defs::{MtfMapOut, RmsMapOut};

use crate::figures::{fig_height, heatmap, Cmap, FigState, Grid, Out};
use crate::i18n::tr;
use crate::plots::fmt_sig;

/// 地図（rows[iy][ix]、iy は y の小さい方から）を図の格子（行 0 = +y）に。x・y は点の中心の視野の値
fn grid(x: &[f64], y: &[f64], rows: &[Vec<f64>]) -> Grid {
    let (w, h) = (x.len(), y.len());
    let mut v = Vec::with_capacity(w * h);
    for r in rows.iter().rev() {
        v.extend((0..w).map(|i| r.get(i).copied().unwrap_or(f64::NAN)));
    }
    // 画素の端: 1 点の向きは幅 1
    let edge = |a: &[f64]| -> (f64, f64) {
        match a {
            [] => (-0.5, 0.5),
            [c] => (c - 0.5, c + 0.5),
            _ => {
                let d = (a[a.len() - 1] - a[0]) / (a.len() - 1) as f64;
                (a[0] - d / 2.0, a[a.len() - 1] + d / 2.0)
            }
        }
    };
    let ((x0, x1), (y0, y1)) = (edge(x), edge(y));
    Grid {
        w,
        h,
        v,
        extent: [x0, x1, y0, y1],
    }
}

/// 視野の軸の名前（単位つき）
fn axis_labels(unit: &str) -> (String, String) {
    let u = if unit.is_empty() {
        String::new()
    } else {
        format!(" [{unit}]")
    };
    (
        format!("{}{u}", tr("Field x")),
        format!("{}{u}", tr("Field y")),
    )
}

pub(crate) fn mtf_map(ui: &mut Ui, id: u64, m: &MtfMapOut, st: &mut FigState) -> bool {
    if m.maps.is_empty() || m.x.is_empty() || m.y.is_empty() {
        return false;
    }
    let mut k = st.pick.get("mtf-map").copied().unwrap_or(0);
    if k >= m.maps.len() {
        k = 0;
    }
    let mut tan = st.pick.get("mtf-map-dir").copied().unwrap_or(0) == 0;
    ui.horizontal_wrapped(|ui| {
        if m.maps.len() > 1 {
            for (i, g) in m.maps.iter().enumerate() {
                ui.selectable_value(&mut k, i, format!("{} {}", fmt_sig(g.freq, 4), m.unit));
            }
            ui.separator();
        }
        ui.selectable_value(&mut tan, true, tr("tangential"));
        ui.selectable_value(&mut tan, false, tr("sagittal"));
    });
    let g = &m.maps[k];
    st.pick.insert("mtf-map".into(), k);
    st.pick.insert("mtf-map-dir".into(), usize::from(!tan));
    let rows = if tan { &g.tangential } else { &g.sagittal };
    let (xl, yl) = axis_labels(&m.field_unit);
    let h = fig_height(ui, 8.0);
    heatmap(
        ui,
        ("mtf-map", id, k, tan),
        &grid(&m.x, &m.y, rows),
        Cmap::Viridis,
        0.0,
        1.0,
        (&xl, &yl, "MTF"),
        h,
    );
    true
}

pub(crate) fn rms_map(ui: &mut Ui, id: u64, r: &RmsMapOut, st: &mut FigState) -> bool {
    if r.x.is_empty() || r.y.is_empty() {
        return false;
    }
    let k = st.pick.entry("rms-map".into()).or_insert(0);
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(k, 0, tr("Spot radius"));
        ui.selectable_value(k, 1, tr("Wavefront"));
        ui.selectable_value(k, 2, tr("Strehl ratio"));
    });
    let (rows, unit) = match *k {
        1 => (&r.wfe, tr("waves").to_string()),
        2 => (&r.strehl, String::new()),
        _ => (&r.spot, r.unit.clone()),
    };
    let g = grid(&r.x, &r.y, rows);
    let (lo, hi) = if *k == 2 {
        (0.0, 1.0)
    } else {
        (0.0, g.range().map_or(1.0, |(_, b)| b))
    };
    let (xl, yl) = axis_labels(&r.field_unit);
    let h = fig_height(ui, 8.0);
    heatmap(
        ui,
        ("rms-map", id, *k),
        &g,
        Cmap::Viridis,
        lo,
        hi,
        (&xl, &yl, &unit),
        h,
    );
    true
}

pub(crate) fn surface_mtf(
    ui: &mut Ui,
    id: u64,
    m: &lensbench_analysis::defs::SurfaceMtfOut,
    st: &mut FigState,
) -> bool {
    if m.surfaces.is_empty() {
        return false;
    }
    let fields: Vec<usize> = m.surfaces.iter().map(|r| r.field).collect();
    let k = crate::figures::pick_state(ui, st, "surface-mtf", &fields);
    let r = &m.surfaces[k];
    let g = grid(&r.fx, &r.fy, &r.values);
    let (lo, hi) = match m.part {
        lensbench_analysis::defs::OtfType::Modulus => (0.0, 1.0),
        lensbench_analysis::defs::OtfType::Phase => (-std::f64::consts::PI, std::f64::consts::PI),
        _ => (-1.0, 1.0),
    };
    let c = if lo < 0.0 {
        Cmap::CoolWarm
    } else {
        Cmap::Viridis
    };
    let u = format!(" [{}]", m.unit);
    let (xl, yl) = (
        format!("{}{u}", tr("Frequency x")),
        format!("{}{u}", tr("Frequency y")),
    );
    let h = fig_height(ui, 8.0);
    heatmap(
        ui,
        ("surface-mtf", id, k),
        &g,
        c,
        lo,
        hi,
        (&xl, &yl, "OTF"),
        h,
    );
    true
}

/// full-field-aberration の図: 係数・大きさ（非点・コマは向きも選べる）の地図
pub(crate) fn full_field(
    ui: &mut Ui,
    id: u64,
    r: &lensbench_analysis::defs::FullFieldOut,
    st: &mut FigState,
) -> bool {
    if r.x.is_empty() || r.y.is_empty() {
        return false;
    }
    let vector = !r.angle.is_empty();
    let k = st.pick.entry("full-field-aberration".into()).or_insert(0);
    if vector {
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(k, 0, tr("Magnitude"));
            ui.selectable_value(k, 1, tr("Angle"));
        });
    } else {
        *k = 0;
    }
    let (rows, unit) = if *k == 1 && vector {
        (&r.angle, "deg".to_string())
    } else {
        (&r.value, tr("waves").to_string())
    };
    let g = grid(&r.x, &r.y, rows);
    let (lo, hi) = g.range().unwrap_or((0.0, 1.0));
    let (c, lo, hi) = if vector && *k == 0 {
        (Cmap::Viridis, 0.0, hi.max(1e-12))
    } else {
        let m = lo.abs().max(hi.abs()).max(1e-12);
        (Cmap::CoolWarm, -m, m)
    };
    let (xl, yl) = axis_labels(&r.field_unit);
    let h = fig_height(ui, 8.0);
    heatmap(
        ui,
        ("full-field-aberration", id, *k),
        &g,
        c,
        lo,
        hi,
        (&xl, &yl, &unit),
        h,
    );
    true
}

/// 地図の図の解析（[`show`] が描く）
pub(crate) const MAPS: &[&str] = &["mtf-map", "rms-map", "surface-mtf", "full-field-aberration"];

/// mtf-map・rms-map・surface-mtf・full-field-aberration の図（[`crate::figures::show`] から）
pub(crate) fn show(
    ui: &mut Ui,
    id: u64,
    gen: u64,
    cmd: &str,
    out: Out<'_>,
    st: &mut FigState,
) -> bool {
    match cmd {
        "mtf-map" => out
            .get::<MtfMapOut>(ui, (id, cmd, "now"), gen)
            .is_some_and(|m| mtf_map(ui, id, &m, st)),
        "rms-map" => out
            .get::<RmsMapOut>(ui, (id, cmd, "now"), gen)
            .is_some_and(|r| rms_map(ui, id, &r, st)),
        "surface-mtf" => out
            .get::<lensbench_analysis::defs::SurfaceMtfOut>(ui, (id, cmd, "now"), gen)
            .is_some_and(|m| surface_mtf(ui, id, &m, st)),
        "full-field-aberration" => out
            .get::<lensbench_analysis::defs::FullFieldOut>(ui, (id, cmd, "now"), gen)
            .is_some_and(|r| full_field(ui, id, &r, st)),
        _ => false,
    }
}
