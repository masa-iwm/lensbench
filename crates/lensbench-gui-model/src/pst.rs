//! 迷光の PST（`pst`）の結果の見せ方: 要約の行、角度ごとの PST の点（log10）と、カードに出す図（[`figure`]）

use lensbench_analysis::figure::{Axis, Figure, Panel, Series, Text, Tone, View};
use lensbench_core::text::fmt_sig;
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::Value;

use crate::nsc::{n4, path_panel};

/// 角度ごとの (角度 [deg], log10 PST)。PST が 0（何も届かない）の角度は抜く
pub fn points(v: &Value) -> Vec<[f64; 2]> {
    v["angles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let t = a["angle_deg"].as_f64()?;
            let p = a["pst"].as_f64()?;
            (p > 0.0 && p.is_finite()).then(|| [t, p.log10()])
        })
        .collect()
}

/// 縦軸（log10）の目盛の文字: 整数の目盛は 1eN、桁の間の目盛（範囲が 1 桁より狭いとき）は値そのもの
pub fn log_tick(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("1e{}", v.round())
    } else {
        fmt_sig(10f64.powf(v), 3)
    }
}

/// 要約の行
pub fn head_line(v: &Value) -> String {
    let d = &v["detector"];
    trf(
        "{} µm · azimuth {}° · source radius {} mm · detector {} ({} mm²)",
        &[
            &n4(&v["wavelength_um"]),
            &n4(&v["azimuth_deg"]),
            &n4(&v["source_radius_mm"]),
            &d["label"].as_str().unwrap_or_default(),
            &n4(&d["area_mm2"]),
        ],
    )
}

/// 角度の見方の名前
pub fn angle_name(a: &Value) -> String {
    format!("{}°", n4(&a["angle_deg"]))
}

/// 選んだ角度の行
pub fn angle_line(a: &Value) -> String {
    trf(
        "Source angle {}° · PST {} · detected {} W ({} of the source) · {} source rays",
        &[
            &n4(&a["angle_deg"]),
            &n4(&a["pst"]),
            &n4(&a["detected_w"]),
            &n4(&a["fraction"]),
            &a["source_rays"],
        ],
    )
}

/// カードの図: 見方は角度 1 つずつで、どれも PST のグラフ（その角度に印）と、その角度の経路の表
pub fn figure(v: &Value) -> Option<Figure> {
    let angles = v["angles"].as_array().filter(|a| !a.is_empty())?;
    let pts = points(v);
    let one = |a: &Value| {
        let x = Axis::new(Text::raw(tr("Source angle [deg]")));
        let y = Axis::new(Text::raw(tr("PST (log scale)"))).log();
        let line = Series::new(Text::raw("PST"), Tone::Index(0), pts.clone());
        let dots = line.clone().dots().hidden();
        let hit = a["angle_deg"].as_f64();
        let hit = pts.iter().filter(|p| Some(p[0]) == hit).copied().collect();
        let mark = Series::new(Text::raw(angle_name(a)), Tone::Index(1), hit)
            .dots()
            .hidden();
        let mut panels = vec![Panel {
            series: vec![line, dots, mark],
            legend: false,
            ..Panel::new(x, y)
        }];
        let rows = a["paths"].as_array().filter(|r| !r.is_empty());
        panels.extend(rows.map(|r| Panel {
            title: Some(Text::raw(angle_line(a))),
            ..path_panel(r, false)
        }));
        View {
            label: Text::raw(angle_name(a)),
            columns: 1,
            panels,
            notes: match rows {
                Some(_) => Vec::new(),
                None => vec![Text::raw(angle_line(a))],
            },
            ..Default::default()
        }
    };
    let mut notes = vec![Text::raw(head_line(v))];
    if pts.len() < angles.len() {
        let t = tr("Angles where no light reaches the detector are left out");
        notes.push(Text::raw(t));
    }
    Some(Figure {
        notes,
        views: angles.iter().map(one).collect(),
        ..Default::default()
    })
}
