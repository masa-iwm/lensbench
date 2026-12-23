//! 最適化のパネル: 変数・評価関数の項・設定を並べ、serve の `optimize` で減衰最小二乗を回す。
//!
//! 設定は serve の `optimize` の params と同じ JSON（[`OptSet::params`]）で、そのままファイルに保存・読込できる。
//! 項の種類とキーは `lensbench_design::merit`（CLI の `--term`）と同じ。走っている間は
//! [`lensbench_engine::optimize_progress`] で評価関数の履歴を読み、止めるのは
//! [`lensbench_engine::optimize_cancel`]。

use egui::{RichText, Ui};
use egui_plot::{Line, Plot};
use serde_json::Value;

use crate::json_view::fmt_num;
use crate::param_pick::{self as pp, Set};
use lensbench_gui_base::i18n::{n_, tr, trf};
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::{help, sheet::SheetState};

mod search;
mod sheets;
use crate::argform::DescUi;
use lensbench_engine::session::views::{OptimizeView, TermValue};
use lensbench_gui_model::run_set::opt::{
    int_list, keys, pair, term_json, type_hint, KeyKind, OptSet, TermRow, VarRow, DESC, TERM_TYPES,
};
pub(crate) use search::{plan_glass, result_glass_configs, result_resets, GlassApply};

/// 設定の欄を並べる（names の順）。値を変えたら true
pub(crate) fn fields_ui(ui: &mut Ui, p: &mut OptSet, salt: &str, names: &[&str]) -> bool {
    DESC.ui(ui, salt, &mut p.set, names)
}

/// 項の表の値の列: 結果 r を出した設定 params の項と同じ行なら、結果の（後の）値と寄与
pub(crate) fn term_vals(
    p: &OptSet,
    run: Option<(&OptimizeView, &Value)>,
) -> Vec<Option<(f64, f64)>> {
    let Some((r, params)) = run else {
        return vec![None; p.terms.len()];
    };
    let extra: Vec<&TermValue> = r.terms.iter().filter(|t| !t.default).collect();
    // 結果の項はコメントの行を飛ばした順
    let mut k = 0;
    p.terms
        .iter()
        .enumerate()
        .map(|(i, t)| {
            if t.ty == "comment" {
                return None;
            }
            k += 1;
            (term_json(t).ok().as_ref() == params["terms"].get(i))
                .then(|| extra.get(k - 1).map(|v| (v.value, v.contrib)))
                .flatten()
        })
        .collect()
}

/// 変数・項の表の選択と書き換え中の文字（設定とは別に持つ。設定を写しても残る）
#[derive(Default)]
pub(crate) struct OptSheets {
    pub vars: SheetState,
    pub terms: TermsState,
}

/// 変数の候補（面の表の行・玉と群）
pub(crate) struct Cands<'a> {
    /// 組合せの系（面の値は t・r・k だけ組合せに当てられる）
    pub combo: bool,
    /// 名前の欄の補完の候補
    pub sys: std::rc::Rc<crate::param_pick::Sys>,
    /// 面の表の行（変数の今の値を出す）
    pub rows: &'a [crate::lens_data::Row],
    /// 玉・群の面の範囲・形（公差のレンズと群の表に並べる）
    pub ld_units: &'a [crate::lens_data::Unit],
}

/// 変数の今の値（面の値 `<面>.<t|r|c|k>` だけ。玉・群・ほかは None）
pub(crate) fn var_value(rows: &[crate::lens_data::Row], name: &str) -> Option<f64> {
    let (j, f) = name.trim().split_once('.')?;
    let r = rows.get(j.parse::<usize>().ok()?)?;
    Some(match f {
        "t" => r.t,
        "r" => r.r,
        // 平面は r = ∞（0 で持つ行も平面）
        "c" if r.r == 0.0 => 0.0,
        "c" => 1.0 / r.r,
        "k" => r.k,
        _ => return None,
    })
    .filter(|x| x.is_finite() || f == "r")
}

/// 右の設定の欄（既定の評価関数、反復、大域の探索とガラスの置き換え）
pub(crate) fn settings(ui: &mut Ui, p: &mut OptSet) {
    section(ui, "opt_merit_sec", tr("Merit function"), |ui| {
        merit_fields(ui, p)
    });
    section(ui, "opt_settings_sec", tr("Settings"), |ui| {
        settings_ui(ui, p)
    });
    section(
        ui,
        "opt_search_sec",
        tr("Global search and glass substitution"),
        |ui| search::search_ui(ui, p),
    );
}

pub(crate) fn section(ui: &mut Ui, id: &str, title: &str, f: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(RichText::new(title).strong())
        .id_salt(id)
        .default_open(true)
        .show(ui, f);
}

fn fmt_g(x: f64) -> String {
    if x == 0.0 || !x.is_finite() {
        return format!("{x}");
    }
    format!("{x:.6e}")
}

/// 変数の表。上の 1 行に head（表の頭）と足す欄を並べ、note は「?」に足す説明
pub(crate) fn vars_ui(
    ui: &mut Ui,
    p: &mut OptSet,
    st: &mut SheetState,
    c: &Cands,
    note: Option<&str>,
    head: impl FnOnce(&mut Ui),
) {
    let set = Set::Var { combo: c.combo };
    ui.horizontal_wrapped(|ui| {
        head(ui);
        let (_, mut enter) = pp::edit(
            ui,
            &mut p.new_var,
            110.0,
            tr("7.t, lens2.tx, …"),
            || &*c.sys,
            set,
        );
        if let Some(n) = pp::menu_button(
            ui,
            || &*c.sys,
            set,
            tr("Pick from surfaces, lenses and groups and add"),
        ) {
            p.new_var = n;
            enter = true;
        }
        let name = p.new_var.trim().to_string();
        if (ui.button(tr("Add")).clicked() || enter) && !name.is_empty() {
            if !p.vars.iter().any(|v| v.name == name) {
                p.vars.push(VarRow {
                    name,
                    ..Default::default()
                });
            }
            p.new_var.clear();
        }
        let mut help: Vec<&str> = note.into_iter().collect();
        if c.combo {
            help.push(tr(
                "Variables are written by block (L1:0.c, L1_air.t, L1.decenter/0). Surface thickness (gaps), radius, conic, shape coefficients (aspheric terms etc.) and the decenter and tilt of elements and groups can be applied back to the system.",
            ));
        }
        help.push(tr(SHEET_KEYS));
        help::mark(ui, tr("About the variables"), &help.join("\n\n"));
    });
    if !p.vars.is_empty() {
        let multi = p.val("configs").as_array().is_some_and(|a| !a.is_empty());
        let mut vs = sheets::VarSheet {
            vars: &mut p.vars,
            rows: c.rows,
            sys: &c.sys,
            names: pp::names(&c.sys, set),
            multi,
        };
        lensbench_gui_kit::widgets::sheet::show(ui, "opt_vars", st, &mut vs);
    }
}

/// 既定の評価関数の欄（最適化・公差）
pub(crate) fn merit_fields(ui: &mut Ui, p: &mut OptSet) {
    fields_ui(ui, p, "merit", &["merit"]);
    if p.merit() != "none" {
        fields_ui(ui, p, "rings", &["rings", "reference"]);
        lensbench_gui_kit::widgets::fields::note(
            ui,
            tr("Adds the polychromatic RMS of every field (field weights) as terms."),
        );
    }
}

/// 評価関数の項の表の選択と、パラメータの列を畳んだか
#[derive(Debug, Clone, Default)]
pub(crate) struct TermsState {
    pub sheet: SheetState,
    /// P1..Pn の列を畳んで要約の 1 列にする
    pub fold: bool,
}

/// 評価関数の項の表（最適化・差し替え探索・公差）。上の 1 行に head（表の頭）と足す欄を並べる。id は欄の id の頭（同時に
/// 出る表で分ける）、vals は値・寄与の列（出さなければ None）
pub(crate) fn terms_ui(
    ui: &mut Ui,
    id: &str,
    terms: &mut Vec<TermRow>,
    new_term: &mut String,
    st: &mut TermsState,
    vals: Option<&[Option<(f64, f64)>]>,
    head: impl FnOnce(&mut Ui),
) {
    if new_term.is_empty() {
        *new_term = "paraxial".into();
    }
    ui.horizontal_wrapped(|ui| {
        head(ui);
        egui::ComboBox::from_id_salt((id, "new_term"))
            .selected_text(new_term.clone())
            .width(90.0)
            .show_ui(ui, |ui| {
                for ty in TERM_TYPES {
                    ui.selectable_value(new_term, ty.to_string(), *ty)
                        .on_hover_text(type_hint(ty));
                }
            })
            .response
            .accessible_name(tr("Operand to add"));
        if ui.button(tr("Add term")).clicked() {
            terms.push(TermRow::new(new_term));
        }
        if !terms.is_empty() {
            let label = if st.fold {
                tr("▶ Show the parameter columns")
            } else {
                tr("◀ Fold the parameter columns")
            };
            if ui
                .button(label)
                .on_hover_text(tr(
                    "Folded, the parameters of each term are summarized in one column",
                ))
                .clicked()
            {
                st.fold = !st.fold;
            }
        }
        let about = tr(
            "Fields, wavelengths and states start at 1 (a field can also be \"hx, hy\"); surfaces are surface numbers. Empty boxes use the default.",
        );
        let text = format!("{about}\n\n{}", tr(SHEET_KEYS));
        help::mark(ui, tr("About the merit function terms"), &text);
    });
    if !terms.is_empty() {
        let mut ts = sheets::TermSheet {
            terms,
            new_ty: new_term.as_str(),
            npar: sheets::par_cols(),
            vals,
            fold: st.fold,
        };
        // 畳んだ表と開いた表で列の幅を別に覚える
        lensbench_gui_kit::widgets::sheet::show(ui, (id, "terms", st.fold), &mut st.sheet, &mut ts);
    }
}

/// 表の使い方（表の「?」に出す）
pub(crate) const SHEET_KEYS: &str = n_(
    "Click a cell and type, or press Enter/F2 or double-click to edit; arrows and Tab move. Dragging, Shift+click or Shift+arrows select a range; the row numbers, column headings and # select whole rows, columns and the table. Alt+drag, the grip at the right of a number, Alt+↑↓ or PageUp/PageDown changes a number. Insert adds a row, Ctrl+D duplicates; Delete deletes the selected whole rows, or empties the selected cells; Ctrl+C/V copy and paste.",
);

fn settings_ui(ui: &mut Ui, p: &mut OptSet) {
    fields_ui(
        ui,
        p,
        "settings",
        &[
            "iters",
            "jac",
            "qr",
            "active_set",
            "stopped_as_vignetted",
            "gtol",
            "configs",
        ],
    );
}

/// 評価関数の履歴（反復ごと）の図
pub(crate) fn history_plot(ui: &mut Ui, h: &[f64]) {
    let pts: Vec<[f64; 2]> = h
        .iter()
        .enumerate()
        .filter(|(_, v)| **v > 0.0)
        .map(|(i, v)| [i as f64, v.log10()])
        .collect();
    // 縦軸の名前は図の上に書く（縦書きの名前は図の高さより長く、上の行に重なる）
    ui.label(RichText::new(tr("Merit (log10)")).small().weak());
    let plot = Plot::new("opt_history")
        .height(140.0)
        .x_axis_label(tr("Iteration"));
    lensbench_gui_kit::plot_tools::nav(ui, plot, true, |pu| pu.line(Line::new("", pts)));
}

fn stop_label(s: &str) -> &'static str {
    match s {
        "converged" => tr("Converged"),
        "small_step" => tr("Variables barely move"),
        "no_progress" => tr("No further decrease (local minimum)"),
        "max_iter" => tr("Max iterations"),
        "cancelled" => tr("Stopped"),
        "no_vars" => tr("No variables"),
        _ => "",
    }
}

/// 結果を描く。params は回した設定、(scale, unit) は評価関数の単位（項の単位が混ざると単位なし）
pub(crate) fn result_ui(
    ui: &mut Ui,
    p: &mut OptSet,
    r: &OptimizeView,
    params: &Value,
    (scale, unit): (f64, &str),
) {
    let weak = theme::weak_text(ui.visuals());
    let v = |x: f64| {
        if unit.is_empty() {
            fmt_g(x)
        } else {
            format!("{} {unit}", fmt_g(x * scale))
        }
    };
    let res = ui.label(trf(
        "Merit {} → {} ({} iterations, {})",
        &[
            &v(r.merit0),
            &v(r.merit),
            &r.iterations,
            &stop_label(&r.stop),
        ],
    ));
    if unit.is_empty() {
        res.on_hover_text(tr(
            "The merit is √(Σ weight × residual² / Σ weight). Its terms have different units, so it has none",
        ));
    }
    if !r.history.is_empty() {
        let h: Vec<f64> = r
            .history
            .iter()
            .copied()
            .filter(|x| x.is_finite())
            .collect();
        history_plot(ui, &h);
    }
    let at = |v: &[f64], i: usize| v.get(i).copied().unwrap_or(f64::NAN);
    egui::Grid::new("opt_res_vars")
        .striped(true)
        .show(ui, |ui| {
            ui.label(RichText::new(tr("Variables")).small().color(weak));
            ui.label(RichText::new(tr("Before")).small().color(weak));
            ui.label(RichText::new(tr("After")).small().color(weak));
            ui.end_row();
            for (i, n) in r.names.iter().enumerate() {
                ui.label(n);
                ui.monospace(fmt_num(at(&r.x0, i)));
                ui.monospace(fmt_num(at(&r.x, i)));
                if r.applicable.get(i) == Some(&false) {
                    ui.label(
                        RichText::new(tr("Does not apply to the open system's state"))
                            .small()
                            .color(weak),
                    );
                }
                ui.end_row();
            }
        });
    search::result_ui(ui, r, &v, weak);
    let extra: Vec<&TermValue> = r.terms.iter().filter(|t| !t.default).collect();
    if !extra.is_empty() {
        egui::Grid::new("opt_res_terms")
            .striped(true)
            .show(ui, |ui| {
                ui.label(RichText::new(tr("Term")).small().color(weak));
                ui.label(RichText::new(tr("Before")).small().color(weak));
                ui.label(RichText::new(tr("After")).small().color(weak));
                ui.end_row();
                for (i, t) in extra.iter().enumerate() {
                    let ty = params["terms"][i]["type"].as_str().unwrap_or("");
                    ui.label(format!("{} {ty}", i + 1));
                    ui.monospace(fmt_g(t.value0));
                    ui.monospace(fmt_g(t.value));
                    ui.end_row();
                }
            });
    }
    for n in &r.notes {
        ui.label(
            RichText::new(lensbench_core::i18n::tr(n))
                .small()
                .color(weak),
        );
    }
    search::glass_apply_ui(ui, p, r);
}

/// 結果の (名前, 値) のうち開いている系に当てられるもの
pub(crate) fn result_values(r: &OptimizeView) -> Vec<(String, f64)> {
    r.names
        .iter()
        .enumerate()
        .filter(|(i, _)| r.applicable.get(*i) != Some(&false))
        .filter_map(|(i, n)| Some((n.clone(), *r.x.get(i).filter(|v| v.is_finite())?)))
        .collect()
}

#[cfg(test)]
mod tests;
