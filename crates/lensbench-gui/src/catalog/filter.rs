//! カタログの一覧の絞り込み（品・ガラス）。catalog.rs から分けた

use super::*;

/// 品の種類の選択肢（serve の `category`、表示名）
pub(crate) const CATEGORIES: &[(&str, &str)] = &[
    ("lens", n_("Lenses")),
    ("mirror", n_("Mirror")),
    ("splitter", "BS"),
    ("polarizer", n_("Polarizer")),
    ("waveplate", n_("Waveplate")),
    ("window", n_("Window")),
    ("filter", n_("Filter")),
    ("prism", n_("Prism")),
    ("camera", n_("Camera")),
    ("source", n_("Light source")),
    ("stage", n_("Stage")),
    ("tube", n_("Tube")),
    ("cage_plate", n_("Cage plate")),
    ("mount", n_("Mount")),
    ("rod", n_("Rod")),
    ("spacer", n_("Spacer")),
    ("retaining_ring", n_("Retaining ring")),
    ("adapter", n_("Adapter")),
    ("other", n_("Other")),
];

/// 品の検索の対象の文字列（メーカー・品番・ガラス・説明・タグ・仕様を小文字で 1 本に）
fn lens_search_text(r: &LensRow) -> String {
    let mut h = format!(
        "{}\n{}\n{}\n{}",
        r.vendor,
        r.part,
        r.glasses.join(" "),
        r.description
    );
    if let Some(a) = r.raw["tags"].as_array() {
        for t in a.iter().filter_map(Value::as_str) {
            h.push('\n');
            h.push_str(t);
        }
    }
    for (_, v) in r.specs() {
        h.push('\n');
        h.push_str(&spec_text("", v));
    }
    h.to_lowercase()
}

/// 文字列の絞り込み: 空白で区切った語がすべて（大文字・小文字を区別せず）どこかに含まれる
pub(super) fn text_match(query: &str, fields: &[&str]) -> bool {
    let hay: Vec<String> = fields.iter().map(|x| x.to_lowercase()).collect();
    query.split_whitespace().all(|w| {
        let w = w.to_lowercase();
        hay.iter().any(|h| h.contains(&w))
    })
}

pub(crate) fn filter_lenses(
    rows: &[LensRow],
    q: &LensFilter,
    sort: LensSort,
    desc: bool,
) -> Vec<usize> {
    // 読めない仕様の条件は無視する（欄の横に誤りを出す）
    let specs = parse_spec_filters(&q.spec).unwrap_or_default();
    // 検索語は 1 度だけ小文字に。行の文字列は安い条件を通った行だけ、検索語があるときだけ作る
    let words: Vec<String> = q.text.split_whitespace().map(str::to_lowercase).collect();
    let mut v: Vec<usize> = (0..rows.len())
        .filter(|&i| {
            let r = &rows[i];
            (q.vendor.is_empty() || r.vendor == q.vendor)
                && q.category.as_ref().is_none_or(|c| &r.category == c)
                && q.efl.contains(r.efl)
                && q.diameter.contains(r.diameter)
                && match q.sign {
                    Sign::Any => true,
                    Sign::Positive => r.efl > 0.0,
                    Sign::Negative => r.efl < 0.0,
                }
                && match q.pieces {
                    0 => true,
                    3 => r.pieces >= 3,
                    n => r.pieces == n,
                }
                && q.kind.is_none_or(|k| r.kind == k)
                && q.kind_group.is_none_or(|m| (r.kind == RowKind::Mech) == m)
                && q.fit.as_ref().is_none_or(|f| match f.mode {
                    FitMode::MechFor => {
                        r.kind == RowKind::Mech && lensbench_catalog::spec::fits_row(&r.raw, f.d)
                    }
                    FitMode::OpticsFor => {
                        r.kind != RowKind::Mech
                            && r.diameter.is_finite()
                            && fits_hold(f.d, f.max, r.diameter)
                    }
                })
                && specs.iter().all(|f| f.matches(&r.spec_row))
                && (words.is_empty() || {
                    let hay = lens_search_text(r);
                    words.iter().all(|w| hay.contains(w.as_str()))
                })
        })
        .collect();
    let key = |i: &usize| {
        let r = &rows[*i];
        match sort {
            LensSort::Vendor | LensSort::Part => 0.0,
            LensSort::Efl => r.efl,
            LensSort::Diameter => r.diameter,
            LensSort::Thickness => r.thickness,
        }
    };
    v.sort_by(|a, b| {
        let o = match sort {
            LensSort::Vendor => {
                (&rows[*a].vendor, &rows[*a].part).cmp(&(&rows[*b].vendor, &rows[*b].part))
            }
            LensSort::Part => rows[*a].part.cmp(&rows[*b].part),
            // NaN は最後
            _ => key(a).total_cmp(&key(b)),
        };
        if desc {
            o.reverse()
        } else {
            o
        }
    });
    v
}

pub(crate) fn filter_glasses(rows: &[GlassRow], q: &GlassFilter) -> Vec<usize> {
    (0..rows.len())
        .filter(|&i| {
            let r = &rows[i];
            (q.catalog.is_empty() || r.catalog == q.catalog)
                && text_match(&q.text, &[&r.name, &r.catalog])
                && q.nd.contains(r.nd)
                && q.vd.contains(r.vd)
        })
        .collect()
}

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

/// 種類の選択（「機構部品（すべて）」と、一覧にある品の種類）
pub(super) fn kind_combo(ui: &mut Ui, q: &mut LensFilter, kinds: &KindChoices) {
    let name = |k: &str| {
        CATEGORIES
            .iter()
            .find(|(c, _)| *c == k)
            .map_or(k.to_string(), |(_, n)| tr(n).to_string())
    };
    let mech_all = tr("Mechanics (all)");
    let optics_all = tr("Optics (all)");
    let selected = match (&q.category, q.kind_group) {
        (Some(c), _) => name(c),
        (None, Some(true)) => mech_all.to_string(),
        (None, Some(false)) => optics_all.to_string(),
        (None, None) => tr("All").to_string(),
    };
    let has_mech = kinds.has_mech;
    egui::ComboBox::from_id_salt("category")
        .selected_text(selected)
        .height(480.0)
        .show_ui(ui, |ui| {
            let mut pick = |ui: &mut Ui, cat: Option<&str>, group: Option<bool>, label: String| {
                let sel = q.category.as_deref() == cat && (cat.is_some() || q.kind_group == group);
                if ui.selectable_label(sel, label).clicked() {
                    q.category = cat.map(str::to_string);
                    q.kind_group = if cat.is_some() { None } else { group };
                }
            };
            pick(ui, None, None, tr("All").to_string());
            if has_mech {
                pick(ui, None, Some(false), optics_all.to_string());
                pick(ui, None, Some(true), mech_all.to_string());
            }
            // 光学素子の種類、続けて機構部品の種類
            for mech in [false, true] {
                let ks = if mech { &kinds.mech } else { &kinds.optics };
                if ks.is_empty() {
                    continue;
                }
                ui.separator();
                if has_mech {
                    ui.weak(if mech {
                        tr("Mechanical parts")
                    } else {
                        tr("Optics")
                    });
                }
                for &k in ks {
                    pick(ui, Some(k), None, format!("  {}", name(k)));
                }
            }
        })
        .response
        .accessible_name(tr("Type"));
}

/// 品の一覧の絞り込みの欄（メーカー・種類・符号・枚数、焦点距離・径・仕様、対応の絞り込み）
/// `status` が偽なら、効いている絞り込みの印（対応の絞り込み・仕様の誤り）を描かない（呼ぶ側が畳む欄の外に
/// `filter_status` で描く）
pub(super) fn filter_rows(
    ui: &mut Ui,
    q: &mut LensFilter,
    vendors: &[String],
    kinds: &KindChoices,
    status: bool,
) {
    // 項目は平らに並べる（ui.horizontal で組にすると、組の中が折り返されずにパネルの外へはみ出す）
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt("vendor")
            .selected_text(if q.vendor.is_empty() {
                tr("All vendors")
            } else {
                &q.vendor
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut q.vendor, String::new(), tr("All vendors"));
                for v in vendors.iter() {
                    ui.selectable_value(&mut q.vendor, v.clone(), v);
                }
            })
            .response
            .accessible_name(tr("Vendor"));
        let w = lensbench_gui_kit::widgets::combos_width(ui, 1, 40.0);
        lensbench_gui_kit::widgets::wrap_before(ui, w);
        ui.label(tr("Type"));
        kind_combo(ui, q, kinds);
        ui.separator();
        ui.selectable_value(&mut q.sign, Sign::Any, tr("Both signs"));
        ui.selectable_value(&mut q.sign, Sign::Positive, tr("Positive"));
        ui.selectable_value(&mut q.sign, Sign::Negative, tr("Negative"));
        ui.separator();
        ui.label(tr("Lens count"));
        ui.selectable_value(&mut q.pieces, 0, tr("All"));
        ui.selectable_value(&mut q.pieces, 1, "1");
        ui.selectable_value(&mut q.pieces, 2, "2");
        ui.selectable_value(&mut q.pieces, 3, "3+");
    });
    ui.horizontal_wrapped(|ui| {
        range_ui(ui, tr("Focal length [mm]"), &mut q.efl, (10.0, 100.0));
        ui.separator();
        range_ui(ui, tr("Diameter [mm]"), &mut q.diameter, (5.0, 25.4));
        ui.separator();
        ui.label(tr("Specs"));
        let r = ui.add(
            egui::TextEdit::singleline(&mut q.spec)
                .hint_text(tr("e.g. wavelength_nm=633"))
                .desired_width(160.0),
        );
        lensbench_gui_kit::widgets::name_field(&r, tr("e.g. wavelength_nm=633"), &q.spec);
        r.on_hover_text(tr(
            "Spec conditions (space separated, all must hold): name (present), name=value (numbers equal, range specs contain, strings contain), name=a..b, name>=value, <=, >, <. efl, diameter and thickness also compare the list values. Example: wavelength_nm=633 extinction_ratio>=1000",
        ));
        if status {
            filter_status(ui, q);
        }
    });
}

/// 効いている絞り込みの印: 仕様の条件の誤りと、玉と機構部品の対応での絞り込み（✖ で外す）
pub(super) fn filter_status(ui: &mut Ui, q: &mut LensFilter) {
    if let Err(e) = parse_spec_filters(&q.spec) {
        ui.colored_label(theme::error(ui.visuals()), lensbench_core::i18n::tr(&e));
    }
    // 玉と機構部品の対応での絞り込み（「入る機構部品」「入る素子」から）
    if let Some(f) = &q.fit {
        let text = match f.mode {
            FitMode::MechFor => trf(
                "Mechanics that hold {} (diameter {} mm)",
                &[&f.label, &fmt_num(f.d)],
            ),
            FitMode::OpticsFor if f.max > f.d => trf(
                "Optics that {} clamps (diameter {}–{} mm)",
                &[&f.label, &fmt_num(f.d), &fmt_num(f.max)],
            ),
            FitMode::OpticsFor => trf(
                "Optics that fit {} (holding diameter {} mm)",
                &[&f.label, &fmt_num(f.d)],
            ),
        };
        if ui
            .button(format!("{text}  ✖"))
            .on_hover_text(tr("Remove this filter"))
            .clicked()
        {
            q.fit = None;
        }
    }
}

/// `filter_rows` の欄のうち既定から変えた数（畳んだ見出しに出す）
pub(super) fn changed_filters(q: &LensFilter) -> usize {
    [
        !q.vendor.is_empty(),
        q.kind.is_some() || q.category.is_some() || q.kind_group.is_some(),
        q.sign != Sign::Any,
        q.pieces != 0,
        q.efl != Range::default(),
        q.diameter != Range::default(),
        !q.spec.trim().is_empty(),
    ]
    .into_iter()
    .filter(|&b| b)
    .count()
}

/// これより低い一覧の欄では絞り込みの欄を畳む（絞り込みの欄・断面・表の 5 行が収まらない）
pub(super) const COMPACT_H: f32 = 380.0;
