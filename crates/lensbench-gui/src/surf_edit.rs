//! 面の詳細設定: 面の表で選んだ面の、表に無い項目を編集する欄（表の「詳細設定」で出す）。
//!
//! 種類・曲率半径・厚さ・ガラス・膜・半径・コーニック・面タイプのパラメータ・ソルブ・ピックアップ・絞り・無視は
//! 面の表で変える（OpticStudio の Lens Data のように。屈折率のずれ dn・分散の変化 disp・複屈折はガラスのセルの [...]）。
//! ここは表に出ない面タイプの非球面と、
//! 開口（種類と数）・面の前後の傾き偏心（5 つの数と順序）の専用の欄と、面タイプの形のデータ（Zernike・Grid Sag・Binary 2・
//! Cylinder Fresnel・GRIN・利用者定義の面）を JSON で。
//! 値は serve の `surface_data` で読み、「全項目（JSON）」では面のデータをそのまま書き換えられる。書き換えは [`Act`] で GUI に返す。
//!
//! どの欄を出すかと値の読み書きは [`lensbench_gui_model::surf_fields`]、ここは描きだけ。

use lensbench_gui_base::num::Step;
use std::collections::HashMap;

use egui::{RichText, Ui};
use serde_json::{Map, Value};

use crate::lens_data::Act;
use crate::state_table::mark;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::fields::{check, row, row_marked, section};
use lensbench_gui_model::surf_fields::{self as sf, After, Bire, TextKind, Tilt};

/// 面の設定の状態
#[derive(Debug, Clone, Default)]
pub(crate) struct Inspector {
    /// 読んだ面と、serve の surface_data の結果
    pub data: Option<(usize, Value)>,
    /// 頼んだ面（結果を待っている）
    pub asked: Option<usize>,
    /// 入力欄の文字（項目ごと。値を読み直したら捨てる）
    bufs: HashMap<String, String>,
    /// 全項目（JSON）の文字
    all: Option<String>,
}

impl Inspector {
    /// 面 j の値を読み直す（結果は [`Inspector::set`]）
    pub(crate) fn stale(&mut self) {
        self.data = None;
        self.asked = None;
    }

    pub(crate) fn set(&mut self, j: usize, v: Value) {
        self.data = Some((j, v));
        self.asked = None;
        self.bufs.clear();
        self.all = None;
    }
}

/// 開口の欄（種類と数）。変えたら新しい開口の値。d は面のデータ
fn ap_ui(ui: &mut Ui, dj: usize, d: &Value) -> Option<Value> {
    let mut cur = d["ap"].clone();
    let kind = sf::ap_parts(&cur).0;
    let mut k = kind;
    let mut changed = false;
    let mark = |ui: &mut Ui| mark::face(ui, "aperture");
    row_marked(ui, tr("Aperture type"), "", mark, |ui, _| {
        egui::ComboBox::from_id_salt(("ap_kind", dj))
            .selected_text(sf::ap_kind_label(k))
            .show_ui(ui, |ui| {
                for (name, _, _) in sf::AP_KINDS {
                    ui.selectable_value(&mut k, name, sf::ap_kind_label(name));
                }
            })
            .response
            .accessible_name(tr("Aperture"));
    });
    if k != kind {
        changed = true;
        cur = sf::ap_changed(d, k);
    }
    let vals = sf::ap_parts(&cur).1;
    for key in sf::ap_keys(k) {
        let mut x = vals.get(*key).and_then(Value::as_f64).unwrap_or(0.0);
        if num_row(ui, sf::ap_field_label(key), None, &mut x, "", Step::Digits).changed() {
            cur = sf::ap_with(&cur, key, x);
            changed = true;
        }
    }
    changed.then_some(cur)
}

/// 数の欄 1 行（読み上げの名前 full は、無ければ欄の名前）
fn num_row(
    ui: &mut Ui,
    name: &str,
    full: Option<&str>,
    x: &mut f64,
    unit: &str,
    step: Step,
) -> egui::Response {
    row(ui, name, |ui, _| {
        ui.add(
            lensbench_gui_kit::widgets::Num::new(x)
                .step(step)
                .max_decimals(8)
                .suffix(unit),
        )
        .accessible_name(full.unwrap_or(name))
    })
}

/// 傾き偏心の 5 つの数と順序の欄（salt で区別）。変えたら新しい値
fn tilt_fields(ui: &mut Ui, salt: (&'static str, usize), mut t: Tilt) -> Option<Tilt> {
    let was = t.order;
    let mut changed = false;
    for (i, n) in sf::TILT_NAMES.iter().enumerate() {
        let full = format!("{} {n}", tr(salt.0));
        let unit = if i < 2 { " mm" } else { "°" };
        changed |= num_row(ui, n, Some(&full), &mut t.d[i], unit, Step::Offset).changed();
    }
    row(ui, tr("Tilt order"), |ui, _| {
        let labels = sf::tilt_orders();
        egui::ComboBox::from_id_salt((salt.0, salt.1, "order"))
            .selected_text(labels[usize::from(t.order != 0)])
            .show_ui(ui, |ui| {
                for (o, label) in (0u8..).zip(labels) {
                    ui.selectable_value(&mut t.order, o, label);
                }
            })
            .response
            .accessible_name(format!("{} {}", tr(salt.0), tr("Tilt order")));
    });
    (changed || t.order != was).then_some(t)
}

/// 面の前の傾き偏心の欄（無し・有り）。変えたら新しい before の値（無しは null）
fn before_ui(ui: &mut Ui, dj: usize, d: &Value) -> Option<Value> {
    let cur = sf::before(d);
    let mut on = cur.is_some();
    if check(ui, &mut on, tr("Tilt/decenter before the surface")).changed() {
        return Some(sf::before_value(on.then(Tilt::default)));
    }
    let t = tilt_fields(ui, ("Tilt/decenter before", dj), cur?)?;
    Some(sf::before_value(Some(t)))
}

/// 面の後の傾き偏心の欄（無し・前を戻す・値）。変えたら新しい after の値
fn after_ui(ui: &mut Ui, dj: usize, d: &Value) -> Option<Value> {
    let cur = After::of(d);
    let mut k = cur.index();
    row(ui, tr("After the surface"), |ui, _| {
        for (i, a) in After::ALL.iter().enumerate() {
            ui.selectable_value(&mut k, i, a.label());
        }
    });
    if k != cur.index() {
        return Some(After::ALL[k].value());
    }
    let After::Tilt(t) = cur else {
        return None;
    };
    let t = tilt_fields(ui, ("Tilt/decenter after", dj), t)?;
    Some(After::Tilt(t).value())
}

/// 複屈折材の板の欄（入口: mode・結晶軸、出口）。変えたら面のデータの bire の値
pub(crate) fn bire_ui(ui: &mut Ui, dj: usize, cur: &Value) -> Option<Value> {
    let was = Bire::of(cur);
    let mut now = was;
    ui.vertical(|ui| {
        let mut k = was.index();
        ui.horizontal(|ui| {
            for (i, b) in Bire::ALL.iter().enumerate() {
                ui.selectable_value(&mut k, i, b.label());
            }
        });
        if k != was.index() {
            now = Bire::ALL[k];
        }
        if let Bire::In { mode, axis } = &mut now {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Mode"));
                for (m, l) in sf::bire_modes() {
                    ui.selectable_value(mode, m, l);
                }
                ui.label(tr("Crystal axis"));
                for (i, a) in axis.iter_mut().enumerate() {
                    ui.add(
                        lensbench_gui_kit::widgets::Num::new(a)
                            .max_decimals(6)
                            .prefix(["x ", "y ", "z "][i]),
                    )
                    .accessible_name(format!("{} {}", tr("Crystal axis"), ["x", "y", "z"][i]));
                }
            });
            ui.label(
                RichText::new(trf(
                    "The material after surface {} is the ordinary ray and material-E the extraordinary ray (must be in the catalog). Use with an Out surface.",
                    &[&dj],
                ))
                .small()
                .color(theme::weak_text(ui.visuals())),
            );
        }
    });
    (now != was).then(|| now.value())
}

/// 入力欄（Enter・フォーカスを外したときに、今の値と違えば新しい文字を返す。Esc で元の字に戻す）
fn text_field(
    ui: &mut Ui,
    bufs: &mut HashMap<String, String>,
    key: &str,
    name: &str,
    cur: String,
) -> Option<String> {
    let buf = bufs.entry(key.to_string()).or_insert_with(|| cur.clone());
    let r = ui
        .add(egui::TextEdit::singleline(buf).desired_width(f32::INFINITY))
        .accessible_name(name);
    if !r.lost_focus() || buf.trim() == cur.trim() {
        return None;
    }
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        *buf = cur;
        return None;
    }
    Some(buf.clone())
}

/// 面 j の設定の欄。read_only は変えられない理由（ロック・組合せの要素の設定で変える面など）
pub(crate) fn ui(ui: &mut Ui, st: &mut Inspector, j: usize, read_only: Option<String>) -> Vec<Act> {
    let mut acts = Vec::new();
    let weak = theme::weak_text(ui.visuals());
    let Some((dj, v)) = st.data.clone().filter(|(dj, _)| *dj == j) else {
        ui.weak(tr("Reading the surface…"));
        return acts;
    };
    let d = &v["data"];
    if let Some(why) = &read_only {
        ui.label(RichText::new(why).color(ui.visuals().warn_fg_color));
    }
    if read_only.is_some() {
        ui.disable();
    }
    let mut fields = Map::new();
    let mut data = Map::new();
    let mut err: Option<String> = None;
    let bufs = &mut st.bufs;
    section(ui, "surf-shape", tr("Surface"), true, |ui| {
        row(ui, tr("Type"), |ui, _| ui.label(sf::type_name(d)));
        for f in sf::text_fields(d) {
            let name = tr(f.name);
            let t = row(ui, name, |ui, _| {
                text_field(ui, bufs, f.key, name, f.text(&d[f.key]))
            });
            match t.as_deref().map(|t| f.read(t)) {
                Some(Ok(v)) => match f.act(dj, v) {
                    Act::Fields { fields: m, .. } => fields.extend(m),
                    Act::Data { data: m, .. } => data.extend(m),
                    _ => {}
                },
                Some(Err(e)) if f.kind == TextKind::Json => err = Some(format!("{name}: {e}")),
                Some(Err(e)) => err = Some(e),
                None => {}
            }
        }
    });
    section(ui, "surf-aperture", tr("Aperture"), true, |ui| {
        if let Some(x) = ap_ui(ui, dj, d) {
            data.insert("ap".into(), x);
        }
    });
    section(ui, "surf-tilt", tr("Tilt/decenter"), true, |ui| {
        if let Some(x) = before_ui(ui, dj, d) {
            data.insert("before".into(), x);
        }
        if let Some(x) = after_ui(ui, dj, d) {
            data.insert("after".into(), x);
        }
    });
    ui.label(
        RichText::new(tr(
            "Press Enter or click outside to apply the text fields. Shape data is JSON (see All fields)",
        ))
        .small()
        .color(weak),
    );

    // 全項目（JSON）
    section(ui, "surf-json", tr("All fields (JSON)"), false, |ui| {
        let pretty = sf::all_fields(d);
        let text = st
            .all
            .get_or_insert_with(|| serde_json::to_string_pretty(&pretty).unwrap_or_default());
        ui.add(
            egui::TextEdit::multiline(text)
                .code_editor()
                .desired_rows(8)
                .desired_width(f32::INFINITY),
        )
        .accessible_name(tr("All fields (JSON)"));
        let (apply, reset) = ui
            .horizontal(|ui| {
                (
                    ui.button(tr("Apply")).clicked(),
                    ui.button(tr("Revert")).clicked(),
                )
            })
            .inner;
        if apply {
            match sf::changed_fields(&pretty, text) {
                Ok(m) => data.extend(m),
                Err(e) => err = Some(e),
            }
        }
        if reset {
            st.all = None;
        }
    });

    if let Some(e) = err {
        acts.push(Act::Refused(e));
    }
    if !fields.is_empty() {
        acts.push(Act::Fields { j: dj, fields });
    }
    if !data.is_empty() {
        acts.push(Act::Data { j: dj, data });
    }
    acts
}
