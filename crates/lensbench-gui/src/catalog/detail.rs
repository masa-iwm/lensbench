//! カタログの一覧で選んだ品の 1 行の説明。catalog.rs から分けた

use super::*;

/// 選んだ品の 1 行の説明（誤り・未完の品は 2 行目に出すので空）
pub(super) fn row_detail(r: &LensRow) -> String {
    if r.error.is_some() || r.is_incomplete() {
        return String::new();
    }
    // カメラ・光源・ステージは焦点距離・径・厚さを持たない
    if r.is_device() {
        return r.spec_summary();
    }
    if r.kind == RowKind::Splitter {
        return splitter_detail(r);
    }
    if r.kind == RowKind::Prism {
        return prism_detail(r);
    }
    if r.kind == RowKind::Mech {
        // 簡易外形（丸は外径、角は一辺）と保持径
        let m = &r.raw["mech"];
        let od = fmt_num(m["outer_diameter"].as_f64().unwrap_or(0.0));
        let mut t = if m["outline"] == "square" {
            trf(
                "Mechanical part: length {} mm, square (side {} mm)",
                &[&fmt_num(r.thickness), &od],
            )
        } else {
            trf(
                "Mechanical part: length {} mm, round (outer diameter {} mm)",
                &[&fmt_num(r.thickness), &od],
            )
        };
        if let Some(h) = hold_diameter(r) {
            let max = hold_max(r);
            if max > 0.0 {
                t.push_str(&trf(
                    ", clamps optics of diameter {}–{} mm",
                    &[&fmt_num(h), &fmt_num(max)],
                ));
            } else {
                t.push_str(&trf(", holding diameter {} mm", &[&fmt_num(h)]));
            }
        }
        if let Some(rod) = m["rod_spacing"].as_f64().filter(|x| *x > 0.0) {
            t.push_str(&trf(", cage rods {} mm apart", &[&fmt_num(rod)]));
        }
        // 端のねじ（つなぐとき合うかを見る）
        for (key, front) in [("front_thread", true), ("back_thread", false)] {
            let e = &m[key];
            let Some(name) = e["thread"].as_str() else {
                continue;
            };
            let sex = if e["male"].as_bool().unwrap_or(false) {
                tr("male thread")
            } else {
                tr("female thread")
            };
            let len = fmt_num(e["length"].as_f64().unwrap_or(0.0));
            t.push_str(&if front {
                trf(", front end: {} {} ({} mm long)", &[&name, &sex, &len])
            } else {
                trf(", back end: {} {} ({} mm long)", &[&name, &sex, &len])
            });
            if let Some(rc) = e["recess"].as_f64().filter(|x| *x > 0.0) {
                t.push_str(&trf(", recessed {} mm", &[&fmt_num(rc)]));
            }
        }
        return t;
    }
    if let Some((radius, _)) = r.mirror {
        // 軸外放物面鏡だけが反射焦点距離と軸外角を持つ（一覧の行の off_axis_deg）。ほかの軸外の鏡は近軸の値に軸外の距離を足す
        let off = super::pick::off_axis_of(r);
        let deg = r.raw["off_axis_deg"].as_f64();
        let mut t = if let (Some(o), Some(deg)) = (off, deg) {
            trf(
                "Off-axis mirror: R = {} mm, off-axis {} mm ({}°), reflected focal length {} mm, diameter {} mm",
                &[
                    &fmt_num(radius),
                    &fmt_num(o[0].hypot(o[1])),
                    &fmt_num(deg),
                    &fmt_num(r.efl),
                    &fmt_num(r.diameter),
                ],
            )
        } else {
            let mut t = if radius == 0.0 {
                trf("Flat mirror: dia. {} mm", &[&fmt_num(r.diameter)])
            } else {
                trf(
                    "Mirror: R = {} mm, f = {} mm, diameter {} mm",
                    &[&fmt_num(radius), &fmt_num(r.efl), &fmt_num(r.diameter)],
                )
            };
            if let Some(o) = off {
                t.push_str(&trf(", off-axis {} mm", &[&fmt_num(o[0].hypot(o[1]))]));
            }
            t
        };
        if !r.coat.is_empty() {
            t.push_str("  ");
            t.push_str(&trf("coating {}", &[&r.coat]));
        }
        return t;
    }
    trf(
        "f = {} mm, diameter {} mm, thickness {} mm, {} element(s), glass {}",
        &[
            &fmt_num(r.efl),
            &fmt_num(r.diameter),
            &fmt_num(r.thickness),
            &r.pieces,
            &r.glasses.join(" / "),
        ],
    )
}

/// プリズムの詳細の行（種類と寸法・ガラス・膜。焦点距離は持たない）
fn prism_detail(r: &LensRow) -> String {
    use lensbench_project::prism::{PrismKind, PrismSpec};
    let Ok(s) = serde_json::from_value::<PrismSpec>(r.rest["prism"].clone()) else {
        return String::new();
    };
    let kind = lensbench_gui_model::elem_fields::prism_kind_label(s.kind);
    let mut v = vec![if s.kind == PrismKind::CornerCube {
        let depth = if s.depth > 0.0 {
            s.depth
        } else {
            s.size / std::f64::consts::SQRT_2
        };
        trf(
            "{}: dia. {} mm, depth {} mm",
            &[&kind, &fmt_num(s.size), &fmt_num(depth)],
        )
    } else {
        let len = if s.length > 0.0 { s.length } else { s.size };
        trf(
            "{}: leg {} mm, ridge length {} mm",
            &[&kind, &fmt_num(s.size), &fmt_num(len)],
        )
    }];
    if let Some(m) = s.mode {
        v.push(lensbench_gui_model::elem_fields::prism_use_label(m).to_string());
    }
    if !s.glass.is_empty() {
        v.push(trf("glass {}", &[&s.glass]));
    } else if s.kind == PrismKind::CornerCube {
        v.push(tr("hollow").to_string());
    }
    if !r.coat.is_empty() {
        v.push(trf("coating {}", &[&r.coat]));
    }
    v.join(tr(", "))
}

/// 分ける面が傾いた BS の形（平板・理想面。キューブ・六角柱は面が口に直交する）
pub(super) fn tilted(form: &str) -> bool {
    !matches!(form, "cube" | "hex")
}

/// BS の詳細の行
fn splitter_detail(r: &LensRow) -> String {
    let sp = r.splitter().cloned().unwrap_or_default();
    let form = sp["form"].as_str().unwrap_or("cube");
    let size = if form == "cube" {
        trf("cube, side {} mm", &[&fmt_num(r.diameter)])
    } else if form == "hex" {
        // 反射の振れは分ける面の傾き θ から 180° − 2θ（傾きが読めなければ振れを出さない）
        let th = sp["angle"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_f64())
                    .fold(0.0f64, |m, x| m.max(x.abs()))
            })
            .filter(|t| *t > 0.0);
        match th {
            Some(th) => trf(
                "hexagonal prism, port face {} mm, length {} mm, reflection {}°",
                &[
                    &fmt_num(r.diameter),
                    &fmt_num(r.thickness),
                    &fmt_num(180.0 - 2.0 * th),
                ],
            ),
            None => tr("Hexagonal prism").to_string(),
        }
    } else if form == "plate" {
        trf(
            "plate, thickness {} mm, dia. {} mm",
            &[&fmt_num(r.thickness), &fmt_num(r.diameter)],
        )
    } else {
        tr("ideal surface").to_string()
    };
    let split = if !r.coat.is_empty() {
        trf("coating {}", &[&r.coat])
    } else if sp["pbs"].is_object() {
        "PBS".to_string()
    } else {
        trf("T {}", &[&fmt_num(sp["ratio"].as_f64().unwrap_or(0.5))])
    };
    let mut v = vec![size, split];
    if !r.glasses.is_empty() {
        v.push(trf("glass {}", &[&r.glasses.join(" / ")]));
    }
    if let Some(ar) = sp["ar"].as_str().filter(|a| !a.is_empty()) {
        v.push(trf("AR {}", &[&ar]));
    }
    format!("BS: {}", v.join(tr(", ")))
}

/// 寸法の升: 見積りの値（仕様の `<名前>_source` が assumed）は「≈」を付けて注意の色にする
pub(super) fn dim_cell(ui: &mut Ui, x: f64, assumed: bool) {
    if !assumed || !x.is_finite() {
        return num_cell(ui, x);
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let t = RichText::new(format!("≈ {}", fmt_num((x * 1e3).round() / 1e3)));
        cell_label(ui, t.color(ui.visuals().warn_fg_color));
    });
}

pub(super) fn num_cell(ui: &mut Ui, x: f64) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        cell_label(
            ui,
            if x.is_finite() {
                fmt_num((x * 1e3).round() / 1e3)
            } else {
                "—".into()
            },
        );
    });
}

/// 一覧のマスの文字。切れても、その文字だけのツールチップは出さない（行のツールチップに全部の欄が出る）
pub(super) fn cell_label(ui: &mut Ui, t: impl Into<egui::WidgetText>) {
    ui.add(egui::Label::new(t).show_tooltip_when_elided(false));
}
