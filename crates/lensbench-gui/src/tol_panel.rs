//! モンテカルロ公差のパネル: 公差の組・玉や群ごとの上書き・個別の公差・補償子・評価関数を並べ、serve の
//! `tolerance` で回して、評価関数の統計・累積分布・寄与の大きい項目（感度）・補償子の動きを出す。
//!
//! 設定は `lensbench tolerance --spec` と同じ JSON（[`TolSet::spec`]）で、そのままファイルに保存・読込できる。
//! 補償子・評価関数・構成の欄は最適化のパネル（[`crate::optim_panel`]）と同じものを使う。
//! 走っている間は [`lensbench_engine::tolerance_progress`] で進み具合を読み、止めるのは
//! [`lensbench_engine::tolerance_cancel`]。

use egui::{RichText, Ui};
use egui_plot::{Line, Plot, PlotPoints};

use crate::argform::DescUi;
use crate::json_view::fmt_num;
use crate::optim_panel::{self as op, section};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_base::sheet::Sheet;
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::sheet::{self, SheetState};
use lensbench_gui_model::run_set::names::{names, Set};
use lensbench_gui_model::run_set::opt::sheets::Cands;
use lensbench_gui_model::run_set::tol::sheets::TolSheet;
use lensbench_gui_model::run_set::tol::{
    lenses, GroupRow, GroupSheet, LensSheet, TolRow, TolSet, DESC, PRESETS,
};

mod inverse;
mod surfaces;
use lensbench_design::tol_report::StatsInfo;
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

/// 結果の補償子の分布の図: 選んだ補償子（補償子、続いて傾きの大きさ）と、累積分布で出すか（false はヒストグラム）
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct TolView {
    pub sel: usize,
    pub cdf: bool,
}

/// 右の設定の欄（公差の組、既定の評価関数、試行）
pub(crate) fn settings(ui: &mut Ui, p: &mut TolSet) {
    let weak = theme::weak_text(ui.visuals());
    section(ui, "tol_set_sec", tr("Tolerance"), |ui| {
        preset_ui(ui, p, weak)
    });
    section(ui, "tol_merit_sec", tr("Merit function"), |ui| {
        op::merit_fields(ui, &mut p.opt)
    });
    section(ui, "tol_run_sec", tr("Settings"), |ui| run_ui(ui, p));
}

/// 結果を描く
pub(crate) fn result(ui: &mut Ui, v: &mut TolView, r: &ToleranceReport) {
    let weak = theme::weak_text(ui.visuals());
    result_ui(ui, r, &mut v.sel, &mut v.cdf, weak);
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
    let mut names = vec!["dist", "radial"];
    if d.on(&p.set, "radial") {
        names.push("radial.dist");
    }
    names.push("wedge_face");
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
            names: names(&c.sys, Set::Any),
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
    let d = &DESC;
    let mut names = vec![
        "trials",
        "seed",
        "comp_iters",
        "sensitivity",
        "comp_mode",
        "method",
    ];
    if d.val(&p.set, "method") == "surrogate" {
        names.push("surrogate_tol");
    }
    names.push("inverse");
    if d.on(&p.set, "inverse") {
        names.extend([
            "inverse.limit",
            "inverse.increment",
            "inverse.skip",
            "inverse.rtol",
        ]);
    }
    names.extend(["percentiles", "threads", "samples"]);
    d.ui(ui, "run", &mut p.set, &names);
    op::fields_ui(ui, &mut p.opt, "tol", &["configs"]);
    lensbench_gui_kit::widgets::fields::note(
        ui,
        tr("The same seed gives the same result (regardless of thread count). With several states, the same deviations are applied to all of them."),
    );
}

fn f(v: Option<f64>) -> String {
    v.map_or("—".into(), fmt_num)
}

/// 補償子の分布の 1 つ: 名前・公称・統計・試行の値（追跡できた試行だけ）
struct CompDist<'a> {
    name: String,
    nominal: Option<f64>,
    stats: &'a StatsInfo,
    values: Vec<f64>,
}

/// 結果の補償子と傾きの大きさ（分）を並べる
fn comp_dists(r: &ToleranceReport) -> Vec<CompDist<'_>> {
    let vals = |v: &[Option<f64>]| -> Vec<f64> {
        v.iter()
            .flatten()
            .copied()
            .filter(|x| x.is_finite())
            .collect()
    };
    let comps = r.compensators.iter().map(|c| CompDist {
        name: c.name.clone(),
        nominal: c.nominal,
        stats: &c.stats,
        values: vals(&c.values),
    });
    let tilts = r.tilt_magnitudes.iter().map(|t| CompDist {
        name: format!("{} [′]", t.name),
        nominal: t.nominal,
        stats: &t.stats,
        values: vals(&t.values),
    });
    comps.chain(tilts).collect()
}

/// ヒストグラムの区間: (下端, 幅, 数)。区間の数は √n（5〜50）
fn histogram(v: &[f64]) -> Vec<(f64, f64, usize)> {
    let (lo, hi) = v
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &x| {
            (a.min(x), b.max(x))
        });
    if v.is_empty() || !lo.is_finite() {
        return Vec::new();
    }
    let nb = ((v.len() as f64).sqrt().round() as usize).clamp(5, 50);
    let w = if hi > lo {
        (hi - lo) / nb as f64
    } else {
        lo.abs().max(1e-12) * 1e-3
    };
    let mut cnt = vec![0usize; nb];
    for &x in v {
        let i = (((x - lo) / w) as usize).min(nb - 1);
        cnt[i] += 1;
    }
    cnt.into_iter()
        .enumerate()
        .map(|(i, c)| (lo + i as f64 * w, w, c))
        .collect()
}

/// 補償子の分布の表と図
fn comps_ui(
    ui: &mut Ui,
    r: &ToleranceReport,
    sel: &mut usize,
    cdf: &mut bool,
    weak: egui::Color32,
) {
    let ds = comp_dists(r);
    if ds.is_empty() {
        return;
    }
    ui.label(RichText::new(tr("Compensators")).strong());
    let pcts: Vec<String> = ds[0]
        .stats
        .percentiles
        .iter()
        .map(|x| format!("{}%", fmt_num(x.0)))
        .collect();
    egui::ScrollArea::horizontal()
        .id_salt("tol_comps_h")
        .show(ui, |ui| {
            egui::Grid::new("tol_comps").striped(true).show(ui, |ui| {
                for h in [
                    tr("Name"),
                    tr("Nominal"),
                    tr("Mean"),
                    tr("Std. dev."),
                    tr("Min"),
                    tr("Max"),
                ] {
                    ui.label(RichText::new(h).small().color(weak));
                }
                for p in &pcts {
                    ui.label(RichText::new(p).small().color(weak));
                }
                ui.end_row();
                for d in &ds {
                    ui.label(&d.name);
                    ui.label(f(d.nominal));
                    let st = d.stats;
                    for x in [st.mean, st.std, st.min, st.max] {
                        ui.label(f(x));
                    }
                    for x in &st.percentiles {
                        ui.label(f(x.1));
                    }
                    ui.end_row();
                }
            });
            lensbench_gui_kit::widgets::scroll_gap(ui);
        });
    if !r.tilt_magnitudes.is_empty() {
        ui.label(
            RichText::new(tr(
                "\".tilt [′]\" is the magnitude √(tx² + ty²) of the tilt pair tx, ty of the same lens, group or surface (arcmin).",
            ))
            .small()
            .color(weak),
        );
    }
    if ds.iter().all(|d| d.values.is_empty()) {
        return;
    }
    *sel = (*sel).min(ds.len() - 1);
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt("tol_comp_sel")
            .selected_text(ds[*sel].name.as_str())
            .show_ui(ui, |ui| {
                for (i, d) in ds.iter().enumerate() {
                    ui.selectable_value(sel, i, d.name.as_str());
                }
            })
            .response
            .accessible_name(tr("Compensator"));
        ui.selectable_value(cdf, false, tr("Histogram"));
        ui.selectable_value(cdf, true, tr("Cumulative distribution"));
    });
    let d = &ds[*sel];
    let nom = d.nominal;
    let plot = Plot::new("tol_comp_plot")
        .height(180.0)
        .x_axis_label(d.name.clone());
    if *cdf {
        let mut v = d.values.clone();
        v.sort_by(|a, b| a.total_cmp(b));
        let n = v.len() as f64;
        let pts: PlotPoints = v
            .iter()
            .enumerate()
            .map(|(i, &x)| [x, 100.0 * (i + 1) as f64 / n])
            .collect();
        lensbench_gui_kit::plot_tools::nav(
            ui,
            plot.y_axis_label(tr("Cumulative [%]")),
            true,
            |pu| {
                pu.line(Line::new(tr("Cumulative distribution"), pts));
                if let Some(x) = nom {
                    pu.vline(egui_plot::VLine::new(tr("Nominal"), x));
                }
            },
        );
    } else {
        let bars: Vec<egui_plot::Bar> = histogram(&d.values)
            .into_iter()
            .map(|(x0, w, c)| egui_plot::Bar::new(x0 + w / 2.0, c as f64).width(w))
            .collect();
        lensbench_gui_kit::plot_tools::nav(ui, plot.y_axis_label(tr("Trials")), true, |pu| {
            pu.bar_chart(egui_plot::BarChart::new(tr("Histogram"), bars));
            if let Some(x) = nom {
                pu.vline(egui_plot::VLine::new(tr("Nominal"), x));
            }
        });
    }
}

fn result_ui(
    ui: &mut Ui,
    r: &ToleranceReport,
    sel: &mut usize,
    as_cdf: &mut bool,
    weak: egui::Color32,
) {
    ui.label(trf(
        "{} trials ({} failed to trace), seed {}",
        &[&r.trials, &r.failed, &r.seed],
    ));
    if r.cancelled {
        ui.label(RichText::new(tr("Stopped (finished trials only)")).color(weak));
    }
    for e in &r.errors {
        ui.colored_label(ui.visuals().warn_fg_color, e);
    }
    // 統計の表（評価関数と項）
    let nom_merit = r
        .nominal
        .as_ref()
        .map(|e| e.merit)
        .filter(|x| x.is_finite());
    let mut rows: Vec<(String, Option<f64>, &StatsInfo)> =
        vec![(tr("Merit function").into(), nom_merit, &r.merit)];
    for t in &r.terms {
        // 項の単位を名前に添える（spot・ray は mm、wavefront・opd は波）
        let label = t.label.clone();
        let unit = term_unit(&label);
        rows.push((
            if unit.is_empty() {
                label
            } else {
                format!("{label} [{unit}]")
            },
            t.nominal.filter(|x| x.is_finite()),
            &t.stats,
        ));
    }
    let pcts: Vec<String> = r
        .merit
        .percentiles
        .iter()
        .map(|x| format!("{}%", fmt_num(x.0)))
        .collect();
    egui::ScrollArea::horizontal()
        .id_salt("tol_stats_h")
        .show(ui, |ui| {
            egui::Grid::new("tol_stats").striped(true).show(ui, |ui| {
                for h in ["", tr("Nominal"), tr("Mean"), tr("Std. dev."), tr("Max")] {
                    ui.label(RichText::new(h).small().color(weak));
                }
                for p in &pcts {
                    ui.label(RichText::new(p).small().color(weak));
                }
                ui.end_row();
                for (name, nom, st) in &rows {
                    ui.label(name);
                    ui.label(f(*nom));
                    ui.label(f(st.mean));
                    ui.label(f(st.std));
                    ui.label(f(st.max));
                    for x in &st.percentiles {
                        ui.label(f(x.1));
                    }
                    ui.end_row();
                }
            });
            lensbench_gui_kit::widgets::scroll_gap(ui);
        });
    if let Some(e) = r.rss_estimate {
        ui.label(
            RichText::new(trf(
                "Estimate from sensitivities (nominal + √Σ change²): {}",
                &[&fmt_num(e)],
            ))
            .small()
            .color(weak),
        );
    }
    if r.comp_mode != "optimize" {
        let m = if r.comp_mode == "paraxial" {
            tr("Paraxial focus")
        } else {
            tr("None")
        };
        ui.label(
            RichText::new(trf("Compensation: {}", &[&m]))
                .small()
                .color(weak),
        );
    }
    inverse::surrogate_note(ui, r, weak);
    if let Some(inv) = &r.inverse {
        inverse::table(ui, inv, weak);
    }
    // 累積分布
    let cdf = &r.cdf;
    if !cdf.is_empty() {
        let n = cdf.len() as f64;
        let pts: PlotPoints = cdf
            .iter()
            .enumerate()
            .map(|(i, &x)| [x, 100.0 * (i + 1) as f64 / n])
            .collect();
        let plot = Plot::new("tol_cdf")
            .height(180.0)
            .x_axis_label(tr("Merit function"))
            .y_axis_label(tr("Cumulative [%]"));
        lensbench_gui_kit::plot_tools::nav(ui, plot, true, |pu| {
            pu.line(Line::new(tr("Cumulative distribution"), pts));
            if let Some(x) = nom_merit {
                pu.vline(egui_plot::VLine::new(tr("Nominal"), x));
            }
        });
    }
    comps_ui(ui, r, sel, as_cdf, weak);
    // 感度（悪い順）
    let sens = &r.sensitivity;
    if !sens.is_empty() {
        egui::CollapsingHeader::new(
            RichText::new(tr("Largest contributors (sensitivity, worst first)")).strong(),
        )
        .id_salt("tol_sens")
        .default_open(true)
        .show(ui, |ui| {
            egui::Grid::new("tol_sens_g").striped(true).show(ui, |ui| {
                for h in [
                    tr("Tolerance"),
                    tr("Min"),
                    tr("Max"),
                    tr("Change (min)"),
                    tr("Change (max)"),
                ] {
                    ui.label(RichText::new(h).small().color(weak));
                }
                ui.end_row();
                for s in sens.iter().take(20) {
                    ui.label(item_name(&s.label));
                    ui.label(f(Some(s.lo)));
                    ui.label(f(Some(s.hi)));
                    ui.label(f(s.change_lo));
                    ui.label(f(s.change_hi));
                    ui.end_row();
                }
            });
            if sens.len() > 20 {
                ui.label(
                    RichText::new(trf("{} more items", &[&(sens.len() - 20)]))
                        .small()
                        .color(weak),
                );
            }
        });
    }
    let corr = &r.correlation;
    if corr.iter().any(|c| c.r.is_some()) {
        egui::CollapsingHeader::new(RichText::new(tr("Correlation with trials")).strong())
            .id_salt("tol_corr")
            .default_open(false)
            .show(ui, |ui| {
                egui::Grid::new("tol_corr_g").striped(true).show(ui, |ui| {
                    for h in [
                        tr("Tolerance"),
                        tr("Correlation with deviation"),
                        tr("Correlation with |deviation|"),
                    ] {
                        ui.label(RichText::new(h).small().color(weak));
                    }
                    ui.end_row();
                    for c in corr.iter().take(15) {
                        ui.label(item_name(&c.label));
                        ui.label(f(c.r));
                        ui.label(f(c.r_abs));
                        ui.end_row();
                    }
                });
            });
    }
}

/// 公差の項目名（「L1 decenter x」など英語が元）を表示の言語で
fn item_name(label: &str) -> String {
    lensbench_core::i18n::tr_item(label)
}

/// 公差の項の名前（"spot #1"・"wavefront #2 (config 1)" など）から値の単位
fn term_unit(label: &str) -> &'static str {
    // ray は量（x・y の mm か l・m・n の方向余弦）で単位が違い、名前からは決まらないので添えない
    match label.split([' ', '#']).next().unwrap_or_default() {
        "spot" | "centroid" => "mm",
        "wavefront" | "opd" | "zernike" => tr("waves"),
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn term_units() {
        assert_eq!(term_unit("spot #1"), "mm");
        assert_eq!(term_unit("wavefront #2 (config 1)"), tr("waves"));
        assert_eq!(term_unit("mtf #3"), "");
        assert_eq!(term_unit("ray #4"), "");
    }

    #[test]
    fn comp_dists_and_histogram() {
        use lensbench_design::tol_report::{CompStats, TiltStats};
        let r = ToleranceReport {
            compensators: vec![CompStats {
                name: "M.tx".into(),
                values: vec![Some(0.1), None, Some(-0.2)],
                ..Default::default()
            }],
            tilt_magnitudes: vec![TiltStats {
                name: "M.tilt".into(),
                values: vec![Some(6.0), None, Some(12.0)],
                ..Default::default()
            }],
            ..Default::default()
        };
        let d = comp_dists(&r);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].values, vec![0.1, -0.2]);
        assert_eq!(d[1].name, "M.tilt [′]");
        let v: Vec<f64> = (0..100).map(|i| i as f64).collect();
        let h = histogram(&v);
        assert_eq!(h.len(), 10);
        assert_eq!(h.iter().map(|x| x.2).sum::<usize>(), 100);
        assert_eq!(h[9].2, 10);
        // 値がすべて同じでも区間を作る
        let h = histogram(&[2.0; 4]);
        assert_eq!(h.iter().map(|x| x.2).sum::<usize>(), 4);
        assert!(histogram(&[]).is_empty());
    }
}
