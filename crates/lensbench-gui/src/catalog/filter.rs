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
                && specs.iter().all(|f| r.meets(f))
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

/// 文書で選んでいる要素 id（径 d）に合う機構部品だけを出す札。もう一度押すと外す
pub(super) fn fits_chip(ui: &mut Ui, q: &mut LensFilter, id: &str, d: f64) {
    let want = FitFilter {
        mode: FitMode::MechFor,
        d,
        max: 0.0,
        label: id.to_string(),
    };
    let on = q.fit.as_ref() == Some(&want);
    let r = ui
        .selectable_label(on, trf("Fits {}", &[&id]))
        .on_hover_text(trf(
            "Show only the mechanical parts that hold {} (diameter {} mm)",
            &[&id, &fmt_num(d)],
        ));
    if r.gained_focus() {
        r.scroll_to_me(None);
    }
    if r.clicked() {
        q.fit = (!on).then_some(want);
        // 種類の絞りが残っていると、合う部品が隠れる
        q.category = None;
        q.kind_group = None;
    }
}

/// 種類の札（すべて・光学素子・その種類・機構部品・その種類）。一覧にある種類だけ
pub(super) fn kind_chips(ui: &mut Ui, q: &mut LensFilter, kinds: &KindChoices) {
    let mut chip = |ui: &mut Ui, cat: Option<&str>, group: Option<bool>, label: &str| {
        let on = q.category.as_deref() == cat && (cat.is_some() || q.kind_group == group);
        let r = ui.selectable_label(on, label);
        // キーで移ったとき、端の外の札が見えるように
        if r.gained_focus() {
            r.scroll_to_me(None);
        }
        if r.clicked() {
            q.category = cat.map(str::to_string);
            q.kind_group = if cat.is_some() { None } else { group };
        }
    };
    chip(ui, None, None, tr("All"));
    for (mech, all, ks) in [
        (false, tr("Optics (all)"), &kinds.optics),
        (true, tr("Mechanics (all)"), &kinds.mech),
    ] {
        if kinds.has_mech {
            chip(ui, None, Some(mech), all);
        }
        for &k in ks {
            let name = (CATEGORIES.iter())
                .find(|(c, _)| *c == k)
                .map_or(k, |(_, n)| tr(n));
            chip(ui, Some(k), None, name);
        }
    }
}

/// 絞っている種類の名前（絞っていなければ「すべて」）
fn kind_name(q: &LensFilter) -> &str {
    match (&q.category, q.kind_group) {
        (Some(k), _) => (CATEGORIES.iter())
            .find(|(c, _)| c == k)
            .map_or(k, |(_, n)| tr(n)),
        (None, Some(false)) => tr("Optics (all)"),
        (None, Some(true)) => tr("Mechanics (all)"),
        (None, None) => tr("All"),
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

/// 「絞り込み」の欄: 種類・メーカー・符号・枚数・焦点距離・径・仕様（ボタン b で開き、外を押すか Esc で閉じる）。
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
    });
    ui.horizontal_wrapped(|ui| {
        range_ui(ui, tr("Focal length [mm]"), &mut q.efl, (10.0, 100.0));
    });
    ui.horizontal_wrapped(|ui| {
        range_ui(ui, tr("Diameter [mm]"), &mut q.diameter, (5.0, 25.4));
    });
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
        q.category = None;
        q.kind_group = None;
        for (c, _) in q.active() {
            q.clear(c);
        }
    }
}
