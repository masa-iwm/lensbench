//! カタログレンズの差し替え探索のパネル: 差し替える所（玉）と候補の絞り込み、組ごとに最適化する間隔、
//! 設定を並べ、serve の `swap` で回して、評価関数の小さい順の組を表に出す。組合せの系なら、選んだ組を組合せに入れられる。
//!
//! 設定は `lensbench swap --spec` と同じ JSON（[`SwapSet::spec`]）で、そのままファイルに保存・読込できる。
//! 走っている間は [`lensbench_engine::swap_progress`] で進み具合を読み、止めるのは
//! [`lensbench_engine::swap_cancel`]。
//!
//! 組合せの系では、空気に id を付けたプロジェクト（[`doc_project`]）を serve に渡す: 絞りの後の空気が `d0`、
//! 要素 k（1 始まり）の後の空気が `dk`。

use egui::{RichText, Ui};

use crate::argform::DescUi;
use crate::optim_panel::{section, terms_ui};
use crate::param_pick as pp;
use lensbench_gui_base::i18n::tr;
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::sheet::{self, SheetState};
use lensbench_gui_model::run_set::names::{self, Set};
use lensbench_gui_model::run_set::swap::doc::Cands;
use lensbench_gui_model::run_set::swap::sheets::VarSheet;
use lensbench_gui_model::run_set::swap::{SlotRow, SwapSet, VarRow, DESC, METHODS};

mod slots;
mod starts;
use slots::slots_ui;

/// 表の選択と書き換え中の文字（設定とは別に持つ。設定を写しても残る）
#[derive(Default)]
pub(crate) struct SwapSheets {
    pub slots: SheetState,
    pub vars: SheetState,
    pub starts: SheetState,
    pub state_vars: SheetState,
    pub terms: crate::optim_panel::TermsState,
}

/// 動かす物の表: 差し替えるレンズ、組ごとに最適化する間隔、出発点と状態
pub(crate) fn tables(ui: &mut Ui, p: &mut SwapSet, st: &mut SwapSheets, c: &Cands) {
    let weak = theme::weak_text(ui.visuals());
    section(ui, "swap_slots_sec", tr("Lenses to swap"), |ui| {
        slots_ui(ui, p, &mut st.slots, c, weak)
    });
    section(ui, "swap_vars_sec", tr("Gaps optimized per set"), |ui| {
        vars_ui(ui, p, &mut st.vars, c, weak)
    });
    section(ui, "swap_states_sec", tr("Starts and states"), |ui| {
        starts::ui(ui, p, st, c, weak)
    });
}

/// 既定の評価関数に足す項の表
pub(crate) fn terms_table(
    ui: &mut Ui,
    p: &mut SwapSet,
    st: &mut SwapSheets,
    head: impl FnOnce(&mut Ui),
) {
    terms_ui(
        ui,
        "swap",
        &mut p.terms,
        &mut p.new_term,
        &mut st.terms,
        None,
        head,
    );
}

/// 右の設定の欄
pub(crate) fn settings(ui: &mut Ui, p: &mut SwapSet) {
    section(ui, "swap_settings_sec", tr("Settings"), |ui| {
        settings_ui(ui, p)
    });
}

fn vars_ui(ui: &mut Ui, p: &mut SwapSet, st: &mut SheetState, c: &Cands, weak: egui::Color32) {
    let set = Set::Swap { gaps: &c.gaps };
    let names = names::names(&c.sys, set);
    if !p.vars.is_empty() {
        let mut vs = VarSheet {
            vars: &mut p.vars,
            names: names.clone(),
            lo0: "0",
        };
        sheet::show(ui, "swap_vars", st, &mut vs);
        starts::unknown_note(ui, &p.vars, &names);
    }
    ui.horizontal_wrapped(|ui| {
        let (_, enter) = pp::edit_pick(
            ui,
            &mut p.new_var,
            90.0,
            tr("d1.t, G2.shift"),
            || &*c.sys,
            set,
        );
        if (ui.button(tr("Add")).clicked() || enter) && !p.new_var.trim().is_empty() {
            p.vars.push(VarRow {
                name: p.new_var.trim().into(),
                lo: "0".into(),
                hi: String::new(),
            });
            p.new_var.clear();
        }
        lensbench_gui_kit::widgets::menu::menu_button(ui, tr("Add from gaps"), |ui| {
            for (id, d) in &c.gaps {
                let name = format!("{id}.t");
                let have = p.vars.iter().any(|v| v.name == name);
                if ui
                    .add_enabled(!have, egui::Button::new(format!("{name}  {d}")))
                    .clicked()
                {
                    p.vars.push(VarRow {
                        name,
                        lo: "0".into(),
                        hi: String::new(),
                    });
                    ui.close();
                }
            }
        });
    });
    ui.label(
        RichText::new(tr(
            "System gaps are d0 (after the stop), d1 (after the first element), ... Only gaps can be put back into the system.",
        ))
        .small()
        .color(weak),
    );
}

fn settings_ui(ui: &mut Ui, p: &mut SwapSet) {
    let d = &DESC;
    d.ui(
        ui,
        "settings",
        &mut p.set,
        &[
            "merit",
            "reference",
            "rings",
            "iters",
            "efl",
            "max_count",
            "clear_aperture",
            "jac",
        ],
    );
    lensbench_gui_kit::widgets::fields::row(ui, tr("Table rows"), |ui, id| {
        ui.add(lensbench_gui_kit::widgets::Num::new(&mut p.top).range(0..=10_000))
            .on_hover_text(tr("0 = all"))
            .labelled_by(id);
    });
    // 粗いふるい・ビーム探索・Hammer は同時に使えない（入れたらほかを切る）
    let before = p.set.clone();
    for (sec, items) in [
        ("prescreen", &["prescreen.rings", "prescreen.keep"][..]),
        ("beam", &["beam.width", "beam.passes"][..]),
        (
            "hammer",
            &[
                "hammer.rounds",
                "hammer.seconds",
                "hammer.batch",
                "hammer.seed",
            ][..],
        ),
        ("paraxial", &["paraxial.efl_tol"][..]),
    ] {
        d.ui(ui, sec, &mut p.set, &[sec]);
        if d.on(&p.set, sec) {
            ui.indent(("swap_sec", sec), |ui| {
                d.ui(ui, &format!("{sec}."), &mut p.set, items);
            });
        }
    }
    d.exclusive(&before, &mut p.set, &METHODS);
    ui.label(
        RichText::new(tr(
            "Gaps are optimized per set by damped least squares and the sets are sorted by merit. A target focal length is added to the merit function.",
        ))
        .small()
        .color(theme::weak_text(ui.visuals())),
    );
}
