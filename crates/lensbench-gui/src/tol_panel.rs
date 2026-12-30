//! モンテカルロ公差のパネル: 公差の組・玉や群ごとの上書き・個別の公差・補償子・評価関数を並べ、serve の
//! `tolerance` で回して、評価関数の統計・累積分布・寄与の大きい項目（感度）・補償子の動きを出す。
//!
//! 設定は `lensbench tolerance --spec` と同じ JSON（[`TolSet::spec`]）で、そのままファイルに保存・読込できる。
//! 補償子・評価関数・構成の欄は最適化のパネル（[`crate::optim_panel`]）と同じものを使う。
//! 走っている間は [`lensbench_engine::tolerance_progress`] で進み具合を読み、止めるのは
//! [`lensbench_engine::tolerance_cancel`]。

use egui::{RichText, Ui};

use crate::argform::DescUi;
use crate::optim_panel::{self as op, section};
use crate::run_out_ui;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::sheet::Sheet;
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::sheet::{self, SheetState};
use lensbench_gui_kit::widgets::Num;
use lensbench_gui_model::run_out::tol::{self as out, Comps, TolView};
use lensbench_gui_model::run_set::names::{names, Set};
use lensbench_gui_model::run_set::opt::sheets::Cands;
use lensbench_gui_model::run_set::tol::sheets::TolSheet;
use lensbench_gui_model::run_set::tol::{
    lenses, GroupRow, GroupSheet, LensSheet, TolRow, TolSet, DESC, PRESETS,
};

mod surfaces;
use lensbench_design::tolerance::ToleranceReport;

/// 表の選択と書き換え中の文字（設定とは別に持つ。写した設定を当てても残る）
#[derive(Default)]
pub(crate) struct TolSheets {
    pub lenses: SheetState,
    pub groups: SheetState,
    pub tols: SheetState,
    /// 補償子・評価関数の表
    pub opt: op::OptSheets,
}

/// 右の設定の欄（公差の組、既定の評価関数、試行）
pub(crate) fn settings(ui: &mut Ui, p: &mut TolSet) {
    let weak = theme::weak_text(ui.visuals());
    section(ui, "tol_set_sec", tr("Tolerance"), |ui| {
        preset_ui(ui, p, weak)
    });
    section(ui, "tol_merit_sec", tr("Merit function"), |ui| {
        let names = p.merit_fields();
        DESC.ui(ui, "merit", &mut p.set, &names);
        op::merit_note(ui, p.has_merit());
    });
    section(ui, "tol_run_sec", tr("Settings"), |ui| run_ui(ui, p));
}

/// 結果を描く。v は補償子の分布の図の見方
pub(crate) fn result(ui: &mut Ui, v: &mut TolView, r: &ToleranceReport) {
    run_out_ui::show(ui, &out::head(r));
    if let Some(first) = out::first_pass(r) {
        ui.horizontal(|ui| {
            let mut on = v.pass.is_some();
            let tip = tr("Trials whose merit function is at or below this value pass. Trials that failed to trace count as not passing");
            let hit = ui.checkbox(&mut on, tr("Pass limit")).on_hover_text(tip);
            if hit.changed() {
                v.pass = on.then_some(first);
            }
            if let Some(x) = &mut v.pass {
                ui.add(Num::new(x)).accessible_name(tr("Pass limit"));
            }
        });
        run_out_ui::show(ui, &out::merit(r, v));
    }
    let comps = Comps::of(r);
    run_out_ui::show(ui, &comps.table());
    if comps.has_plot() {
        v.sel = comps.picked(v);
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("tol_comp_sel")
                .selected_text(comps.dists[v.sel].name.as_str())
                .show_ui(ui, |ui| {
                    for (i, d) in comps.dists.iter().enumerate() {
                        ui.selectable_value(&mut v.sel, i, d.name.as_str());
                    }
                })
                .response
                .accessible_name(tr("Compensator"));
            ui.selectable_value(&mut v.cdf, false, tr("Histogram"));
            ui.selectable_value(&mut v.cdf, true, tr("Cumulative distribution"));
        });
        run_out_ui::show(ui, comps.plot(v).as_slice());
    }
    run_out_ui::show(ui, &out::tail(r));
}

/// 公差の組と、組から決まる公差の欄
fn preset_ui(ui: &mut Ui, p: &mut TolSet, weak: egui::Color32) {
    let d = &DESC;
    d.ui(ui, "set", &mut p.set, &["preset", "catalog"]);
    if d.on(&p.set, "catalog") {
        egui::CollapsingHeader::new(tr("Tolerances by vendor"))
            .id_salt("tol_catalog_tols")
            .default_open(!p.catalog_tols.is_empty())
            .show(ui, |ui| {
                if p.extra.contains_key("catalog_tols") {
                    ui.label(
                        RichText::new(tr("The loaded catalog_tols cannot be shown in these fields, so it is used as is (adding here replaces it)."))
                            .small()
                            .color(weak),
                    );
                }
                let before = p.catalog_tols.len();
                crate::tol_catalog::ui(ui, &mut p.catalog_tols, &PRESETS[..4], weak);
                if p.catalog_tols.len() != before {
                    p.extra.remove("catalog_tols");
                }
            });
    }
    let names = p.dist_fields();
    d.ui(ui, "dist", &mut p.set, &names);
    if !p.extra.is_empty() {
        ui.label(
            RichText::new(trf(
                "Settings without fields (used as is): {}",
                &[&p.extra.keys().cloned().collect::<Vec<_>>().join(", ")],
            ))
            .small()
            .color(weak),
        );
    }
}

/// 公差の表: レンズ、群・ブロック、面ごとの公差
pub(crate) fn tables(ui: &mut Ui, p: &mut TolSet, st: &mut TolSheets, c: &Cands) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Lens tolerances")).strong());
        lensbench_gui_kit::widgets::help::mark(
            ui,
            tr("How to use the tolerance tables"),
            tr("Gray values are the ones in effect (from the set or the catalog). Type a value to change it, delete it to go back. \"All lenses\" changes an item for the whole system. To give several cells the same value, select them (drag, Shift+click, or a column heading), type the value and press Ctrl+Enter."),
        );
    });
    sheet::show(
        ui,
        "tol_lenses",
        &mut st.lenses,
        &mut LensSheet::new(p, c.ld_units),
    );
    // 群・ブロック
    ui.label(RichText::new(tr("Group and element tolerances (assembly)")).strong());
    let mut gs = GroupSheet::new(&mut p.groups, c.ld_units);
    if gs.rows() > 0 {
        sheet::show(ui, "tol_groups", &mut st.groups, &mut gs);
    }
    // レンズ 1 つの要素の組立の公差は、レンズの公差に足すときだけ
    let more: Vec<&str> = (lenses(c.ld_units))
        .filter(|(u, _)| !u.auto && !p.groups.iter().any(|g| g.name == u.name))
        .map(|(u, _)| u.name.as_str())
        .collect();
    ui.add_enabled_ui(!more.is_empty(), |ui| {
        lensbench_gui_kit::widgets::menu::menu_button(
            ui,
            tr("Add assembly tolerance of a lens"),
            |ui| {
                for u in more {
                    if ui.button(u).clicked() {
                        p.groups.push(GroupRow {
                            name: u.into(),
                            ..Default::default()
                        });
                        ui.close();
                    }
                }
            },
        );
    });
    // 個別の公差
    ui.label(RichText::new(tr("Individual tolerances (per surface)")).strong());
    if !p.tols.is_empty() {
        let mut ts = TolSheet {
            tols: &mut p.tols,
            sys: &c.sys,
            names: names(&c.sys, Set::Tol),
        };
        sheet::show(ui, "tol_tols", &mut st.tols, &mut ts);
    }
    ui.horizontal_wrapped(|ui| {
        surfaces::menu(ui, p, &mut st.tols, c);
        if ui.button(tr("Add a tolerance")).clicked() {
            p.tols.push(TolRow::default());
        }
        if ui
            .button(tr("Add wavelength shift"))
            .on_hover_text(tr(
                "Source wavelength shift (± µm, all wavelengths shifted by the same amount; wave1 etc. for a single wavelength)",
            ))
            .clicked()
        {
            p.tols.push(TolRow {
                param: "wave".into(),
                pm: "0.01".into(),
                ..Default::default()
            });
        }
    });
}

fn run_ui(ui: &mut Ui, p: &mut TolSet) {
    let names = p.run_fields();
    DESC.ui(ui, "run", &mut p.set, &names);
    let names = p.state_fields();
    op::fields_ui(ui, &mut p.opt, "tol", &names);
    lensbench_gui_kit::widgets::fields::note(
        ui,
        tr("The same seed gives the same result (regardless of thread count). With several states, the same deviations are applied to all of them."),
    );
}
