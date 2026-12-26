//! 選んだ品の説明（1 行の説明・仕様の表・出典）

use lensbench_core::text::fmt_num;
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::Value;

use super::pick::off_axis_of;
use super::rows::{hold_diameter, hold_max, s, LensRow, RowKind};

/// 選んだ品の 1 行の説明（誤り・未完の品は 2 行目に出すので空）
pub fn row_detail(r: &LensRow) -> String {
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
        let off = off_axis_of(r);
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
    // 焦点距離の無い品（窓・フィルターなど）は「f = NaN mm」と書かず、焦点距離を省く
    if !r.efl.is_finite() {
        return trf(
            "diameter {} mm, thickness {} mm, {} element(s), glass {}",
            &[
                &fmt_num(r.diameter),
                &fmt_num(r.thickness),
                &r.pieces,
                &r.glasses.join(" / "),
            ],
        );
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
    let kind = crate::elem_fields::prism_kind_label(s.kind);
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
        v.push(crate::elem_fields::prism_use_label(m).to_string());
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

/// 分ける面が傾いた BS の形（平板・理想面。キューブ・六角柱は面が口に直交する）
pub(super) fn tilted(form: &str) -> bool {
    !matches!(form, "cube" | "hex")
}

/// 未完の品の印（「⚠ 未完（厚さ）」）
pub fn incomplete_text(r: &LensRow) -> String {
    trf("⚠ Incomplete ({})", &[&r.missing_text()])
}

/// 仕様の表の下に出す行（タグ・枠・出典）と、薄い字にするか
pub fn notes(r: &LensRow) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    if let Some(t) = r.raw["tags"].as_array().filter(|a| !a.is_empty()) {
        let t: Vec<&str> = t.iter().filter_map(Value::as_str).collect();
        out.push((trf("Tags {}", &[&t.join(", ")]), false));
    }
    // 枠付きの品: 置くと枠が機構部品として付く
    if let Some(f) = Some(&r.rest["frame"]).filter(|f| f.is_object()) {
        let num = |v: &Value| v.as_f64().map_or("—".to_string(), fmt_num);
        let clear = f["bores"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|b| b["diameter"].as_f64())
                    .fold(f64::INFINITY, f64::min)
            })
            .filter(|x| x.is_finite());
        let t = trf(
            "Mounted: mount length {} mm, outer diameter {} mm, smallest bore {} mm (added as a mechanical part when placed)",
            &[
                &num(&f["length"]),
                &num(&f["outer_diameter"]),
                &clear.map_or("—".to_string(), fmt_num),
            ],
        );
        out.push((t, false));
    }
    let (src, checked) = (s(&r.rest["spec_source"]), s(&r.rest["checked"]));
    if !src.is_empty() || !checked.is_empty() {
        out.push((trf("Source {} ({})", &[&src, &checked]), true));
    }
    out
}
