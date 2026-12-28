//! 設定の欄の並び（[`lensbench_gui_model::fields::Row`]）の egui の描き

use lensbench_gui_base::num::Step;
use lensbench_gui_kit::widgets::name_edit::name_edit;
use lensbench_gui_kit::widgets::{word as word_edit, Num};
use lensbench_gui_model::fields::{self as mf, Kind, List, Many, Row};
use lensbench_gui_model::lens_data::MatPlace;

use egui::{RichText, Ui};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::fields;

/// 欄の周り
pub(crate) struct RowCx<'a> {
    /// 経路の番号（欄の id）
    pub(crate) k: usize,
    /// 要素の id（誤りの控えの鍵）
    pub(crate) id: &'a str,
    /// 膜の候補
    pub(crate) coats: &'a [String],
}

/// 欄の並びを描く。選びを変えたら、その後ろの欄を新しい形の物にする
pub(crate) fn list<T>(ui: &mut Ui, v: &mut T, cx: &RowCx, rows: impl Fn(&T) -> Vec<Row<T>>) {
    let mut all = rows(v);
    let mut i = 0;
    while let Some(r) = all.get(i) {
        let picked = ui
            .add_enabled_ui(!r.fixed, |ui| draw(ui, v, r, cx, |_| ()))
            .inner;
        if picked {
            all = rows(v);
        }
        i += 1;
    }
}

/// 欄 r を描き、変えたら v に書く。mark は名前の後ろの印。一覧の選びを変えたら true
pub(crate) fn draw<T>(
    ui: &mut Ui,
    v: &mut T,
    r: &Row<T>,
    cx: &RowCx,
    mark: impl FnOnce(&mut Ui),
) -> bool {
    match &r.kind {
        Kind::Note => {
            let weak = theme::weak_text(ui.visuals());
            ui.label(RichText::new(r.name.as_ref()).small().color(weak));
        }
        Kind::Text => {
            ui.label(r.name.as_ref());
        }
        Kind::Num(n) => {
            // 整数の欄の説明は値の側に、ほかは名前の側に出す
            let (name, value) = if n.step == Step::Int {
                ("", &*r.hint)
            } else {
                (&*r.hint, "")
            };
            fields::row_marked(ui, &r.name, name, mark, |ui, lbl| {
                hover(num_edit(ui, v, r, n, &suffix(n.unit)), value).labelled_by(lbl);
            });
        }
        Kind::Check { get, set } => {
            let mut on = get(v, r.i);
            if hover(fields::check(ui, &mut on, &r.name), &r.hint).changed() {
                set(v, r.i, on);
            }
        }
        Kind::Pick { all, get, set } => {
            let (all, was) = (all(), get(v, r.i));
            let mut now = was;
            fields::row(ui, &r.name, |ui, _| {
                egui::ComboBox::from_id_salt((r.name.as_ref(), cx.k, r.i))
                    .selected_text(was.and_then(|j| all.get(j).copied()).unwrap_or_default())
                    .show_ui(ui, |ui| {
                        for (j, name) in all.iter().enumerate() {
                            ui.selectable_value(&mut now, Some(j), *name);
                        }
                    })
                    .response
                    .accessible_name(r.name.as_ref());
            });
            if let Some(j) = now.filter(|_| now != was) {
                set(v, r.i, j);
                return true;
            }
        }
        Kind::Word {
            list: List::Glass,
            empty,
            get,
            set,
        } => {
            let was = get(v, r.i);
            let mut t = was.clone();
            let look = crate::glass_edit::Look {
                place: MatPlace::Glass,
                name: &r.name,
                kind: &trf("{} type", &[&r.name]),
                hint: &r.hint,
                empty,
            };
            crate::glass_edit::material(ui, &mut t, &look, mark, &mut |_, _| ());
            if t != was {
                set(v, r.i, t);
            }
        }
        Kind::Word { .. } => {
            fields::row(ui, &r.name, |ui, lbl| word(ui, v, r, cx, lbl));
        }
        Kind::Button { label, about, run } => {
            if *about {
                about_button(ui, v, r, cx, label, *run);
                return false;
            }
            let hit = fields::row(ui, &r.name, |ui, _| {
                hover(ui.button(*label), &r.hint).clicked()
            });
            if hit {
                // 欄の名前を持つボタンの操作は断られない
                let _ = run(v);
            }
        }
        Kind::Many(how, all) => many(ui, v, r, *how, all),
    }
    false
}

fn hover(r: egui::Response, hint: &str) -> egui::Response {
    if hint.is_empty() {
        r
    } else {
        r.on_hover_text(hint)
    }
}

/// 単位を数の後ろの字に（度だけは空けない）
pub(crate) fn suffix(unit: &str) -> String {
    match unit {
        "" | "°" => unit.to_string(),
        _ => format!(" {unit}"),
    }
}

/// 字の欄の幅: 空のときの薄い字 hint が切れない幅（least 以上）。字の欄は使える幅に縮むので、足りなければ使える幅も
/// 広げる（値の列に入らない幅の値は、行の側が次の行に置く）
pub(crate) fn hint_width(ui: &mut Ui, hint: &str, least: f32) -> f32 {
    let w = (fields::text_width(ui, hint, egui::TextStyle::Body) + 20.0).max(least);
    ui.set_min_width(w);
    w
}

/// 数の値の部品。変えたら v に書く
pub(crate) fn num_edit<T>(
    ui: &mut Ui,
    v: &mut T,
    r: &Row<T>,
    n: &mf::Num<T>,
    suffix: &str,
) -> egui::Response {
    let was = (n.get)(v, r.i);
    let mut x = was;
    let out = if n.step == Step::Int {
        let mut k = was as i64;
        let out = ui.add(Num::new(&mut k).range(n.min as i64..=n.max as i64));
        x = k as f64;
        out
    } else {
        let mut num = Num::new(&mut x)
            .range(n.min..=n.max)
            .step(n.step)
            .suffix(suffix);
        if let Some(d) = n.decimals {
            num = num.max_decimals(d);
        }
        ui.add(num)
    };
    if x != was {
        (n.set)(v, r.i, x);
    }
    out
}

/// 字の欄の値の部品
fn word<T>(ui: &mut Ui, v: &mut T, r: &Row<T>, cx: &RowCx, lbl: egui::Id) {
    let Kind::Word {
        list,
        empty,
        get,
        set,
    } = &r.kind
    else {
        return;
    };
    let was = get(v, r.i);
    let mut t = was.clone();
    let least = if *list == List::Free { 60.0 } else { 80.0 };
    let wide = hint_width(ui, empty, least);
    let out = match list {
        List::Coat => name_edit(ui, &mut t, wide, empty, cx.coats, |_| Ok(())),
        List::Free | List::Glass => {
            word_edit(ui, &mut t, |e| e.desired_width(wide).hint_text(*empty)).labelled_by(lbl)
        }
    };
    // 空のときの字が無い欄は、行の名前が欄の名前
    let out = if empty.is_empty() && *list != List::Free {
        out.labelled_by(lbl)
    } else {
        out
    };
    hover(out, &r.hint);
    if t != was {
        set(v, r.i, t);
    }
}

/// 断り書きとボタンの行。断られたら誤りを下に出す（要素ごとに覚える）
fn about_button<T>(
    ui: &mut Ui,
    v: &mut T,
    r: &Row<T>,
    cx: &RowCx,
    label: &str,
    run: fn(&mut T) -> Result<(), String>,
) {
    let err_id = egui::Id::unique(("row_button_err", cx.id, label));
    ui.horizontal_wrapped(|ui| {
        let weak = theme::weak_text(ui.visuals());
        ui.label(RichText::new(r.name.as_ref()).small().color(weak));
        if hover(ui.button(label), &r.hint).clicked() {
            let e = run(v).err();
            ui.data_mut(|d| match e {
                Some(e) => {
                    d.insert_temp(err_id, e);
                }
                None => d.remove::<String>(err_id),
            });
        }
    });
    if let Some(e) = ui.data(|d| d.get_temp::<String>(err_id)) {
        ui.colored_label(ui.visuals().error_fg_color, e);
    }
}

/// 1 行にまとめた欄
fn many<T>(ui: &mut Ui, v: &mut T, r: &Row<T>, how: Many, all: &[Row<T>]) {
    let [a, b] = all else { return };
    fields::row_marked(
        ui,
        &r.name,
        &r.hint,
        |_| (),
        |ui, lbl| match (how, &a.kind, &b.kind) {
            (Many::Auto, Kind::Num(n), Kind::Check { get, set }) => {
                let mut on = get(v, b.i);
                // 欄がもう止まっているときは、重ねて薄くしない
                let live = !on || !ui.is_enabled();
                ui.add_enabled_ui(live, |ui| {
                    hover(num_edit(ui, v, a, n, &suffix(n.unit)), &a.hint).labelled_by(lbl);
                });
                if hover(ui.checkbox(&mut on, tr("Auto")), &b.hint).changed() {
                    set(v, b.i, on);
                }
            }
            (Many::Range, Kind::Num(n), Kind::Num(m)) => {
                hover(num_edit(ui, v, a, n, ""), &a.hint).labelled_by(lbl);
                let lbl = ui.label("〜");
                hover(num_edit(ui, v, b, m, ""), &b.hint).labelled_by(lbl.id);
            }
            (Many::Complex, Kind::Num(n), Kind::Num(m)) => {
                num_edit(ui, v, a, n, "").labelled_by(lbl);
                let lbl = ui.label("+");
                num_edit(ui, v, b, m, "i").labelled_by(lbl.id);
            }
            (Many::Plate, Kind::Word { get, set, .. }, Kind::Num(n)) => {
                let was = get(v, a.i);
                let mut t = was.clone();
                word_edit(ui, &mut t, |e| e.desired_width(80.0)).accessible_name(r.name.as_ref());
                if t != was {
                    set(v, a.i, t);
                }
                let t = num_edit(ui, v, b, n, &suffix(n.unit));
                hover(t.accessible_name(tr("Thickness")), &b.hint);
            }
            _ => {}
        },
    );
}
