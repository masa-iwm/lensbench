//! 最適化のパネル: 変数・評価関数の項・設定を並べ、serve の `optimize` で減衰最小二乗を回す。
//!
//! 設定は serve の `optimize` の params と同じ JSON（[`OptSet::params`]）で、そのままファイルに保存・読込できる。
//! 項の種類とキーは `lensbench_design::merit`（CLI の `--term`）と同じ。走っている間は
//! [`lensbench_engine::optimize_progress`] で評価関数の履歴を読み、止めるのは
//! [`lensbench_engine::optimize_cancel`]。

use egui::{RichText, Ui};
use serde_json::Value;

use crate::param_pick as pp;
use crate::run_out_ui;
use lensbench_gui_base::i18n::{n_, tr};
use lensbench_gui_kit::widgets::{fields, help, sheet::SheetState};
use lensbench_gui_model::run_set::names::{self, Set};

mod search;
use crate::argform::DescUi;
use lensbench_design::views::OptimizeView;
use lensbench_gui_model::run_out;
use lensbench_gui_model::run_set::opt::sheets::{par_cols, Cands, StateList, TermSheet, VarSheet};
use lensbench_gui_model::run_set::opt::{
    no_compensators, type_hint, typed_vars, var_example, OptSet, TermRow, VarRow, DESC, RUN_FIELDS,
    TERM_TYPES,
};

/// 設定の欄を並べる（names の順）。値を変えたら true
pub(crate) fn fields_ui(ui: &mut Ui, p: &mut OptSet, salt: &str, names: &[&str]) -> bool {
    DESC.ui(ui, salt, &mut p.set, names)
}

/// 変数・項の表の選択と書き換え中の文字（設定とは別に持つ。設定を写しても残る）
#[derive(Default)]
pub(crate) struct OptSheets {
    pub vars: SheetState,
    pub terms: TermsState,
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
    let tol = note.is_some();
    ui.horizontal_wrapped(|ui| {
        head(ui);
        if tol {
            ui.strong(tr("Compensators"));
        }
        let (_, mut enter) = pp::edit(
            ui,
            &mut p.new_var,
            110.0,
            var_example(c.combo),
            || &*c.sys,
            set,
        );
        let pick = pp::menu_button(
            ui,
            || &*c.sys,
            set,
            tr("Pick from surfaces, lenses and groups and add"),
        );
        // 選んだ名前は分けない
        let picked = pick.is_some();
        if let Some(n) = pick {
            p.new_var = n;
            enter = true;
        }
        let some = !typed_vars(&p.new_var, |_| false).is_empty();
        let add = ui
            .add_enabled(some, egui::Button::new(tr("Add")))
            .on_disabled_hover_text(tr("Type a name, or pick one with […]"));
        if (add.clicked() || enter) && some {
            let all = names::names(&c.sys, set);
            for name in typed_vars(&p.new_var, |n| {
                picked || all.iter().any(|(a, _)| a == n)
            }) {
                if !p.vars.iter().any(|v| v.name == name) {
                    p.vars.push(VarRow {
                        name,
                        ..Default::default()
                    });
                }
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
    if tol && p.vars.is_empty() {
        fields::note(ui, no_compensators());
    }
    if !p.vars.is_empty() {
        let mut vs = VarSheet {
            vars: &mut p.vars,
            rows: c.rows,
            sys: &c.sys,
            names: names::names(&c.sys, set),
            states: StateList::Field(&mut p.set),
        };
        lensbench_gui_kit::widgets::sheet::show(ui, "opt_vars", st, &mut vs);
    }
}

/// 既定の評価関数の欄
fn merit_fields(ui: &mut Ui, p: &mut OptSet) {
    let names = p.merit_fields();
    fields_ui(ui, p, "merit", &names);
    merit_note(ui, p.has_merit());
}

/// 既定の評価関数を足すとき（on）の説明（最適化・公差）
pub(crate) fn merit_note(ui: &mut Ui, on: bool) {
    if on {
        fields::note(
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
/// 出る表で分ける）、sys は今の系の名前、states は並べる状態、vals は値・寄与の列（出さなければ None）
pub(crate) fn terms_ui(
    ui: &mut Ui,
    id: &str,
    (terms, sys, states): (&mut Vec<TermRow>, &names::Sys, StateList),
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
            "Fields, wavelengths and states start at 1 (a field can also be \"hx, hy\"); a surface is a name (L1:0, image) or a number, and a number turns into the name. Empty boxes use the default.",
        );
        let text = format!("{about}\n\n{}", tr(SHEET_KEYS));
        help::mark(ui, tr("About the merit function terms"), &text);
    });
    if !terms.is_empty() {
        let mut ts = TermSheet {
            terms,
            sys,
            states,
            new_ty: new_term.as_str(),
            npar: par_cols(),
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
    fields_ui(ui, p, "settings", RUN_FIELDS);
}

/// 結果を描く。params は回した設定、unit は評価関数の単位
pub(crate) fn result_ui(
    ui: &mut Ui,
    p: &mut OptSet,
    r: &OptimizeView,
    params: &Value,
    unit: (f64, &str),
) {
    run_out_ui::show(ui, &run_out::opt::parts(r, params, unit));
    search::glass_apply_ui(ui, p, r);
}
