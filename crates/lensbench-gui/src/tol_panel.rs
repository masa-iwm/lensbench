//! モンテカルロ公差のパネル: 公差の組・玉や群ごとの上書き・個別の公差・補償子・評価関数を並べ、serve の
//! `tolerance` で回して、評価関数の統計・累積分布・寄与の大きい項目（感度）・補償子の動きを出す。
//!
//! 設定は `lensbench tolerance --spec` と同じ JSON（[`TolPanel::spec`]）で、そのままファイルに保存・読込できる。
//! 補償子・評価関数・構成の欄は最適化のパネル（[`crate::optim_panel`]）と同じものを使う。
//! 走っている間は [`lensbench_engine::tolerance_progress`] で進み具合を読み、止めるのは
//! [`lensbench_engine::tolerance_cancel`]。

use egui::{RichText, Ui};
use egui_plot::{Line, Plot, PlotPoints};
use serde_json::{json, Map, Value};

use crate::argform::DescUi;
use crate::json_view::fmt_num;
use crate::optim_panel::{self as op, section};
use crate::param_pick::{self as pp, Set};
use lensbench_gui_base::i18n::{n_, tr, trf};
use lensbench_gui_base::sheet::Sheet;
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::sheet::{self, SheetState};
use lensbench_gui_model::run_set::opt::{text_of, OptSet};
use lensbench_gui_model::run_set::tol as fields;

mod inverse;
mod listed;
mod sheets;
mod surfaces;
use lensbench_design::tol_report::StatsInfo;
use lensbench_design::tolerance::ToleranceReport;
pub(crate) use listed::LensRow;
use listed::{GroupSheet, LensSheet};
use sheets::TolSheet;

/// 公差の組の選択肢（"" は既定 = 全体の組）
const PRESETS: [(&str, &str); 5] = [
    ("commercial", n_("Commercial")),
    ("precision", n_("Precision")),
    ("high", n_("High")),
    ("none", n_("Off")),
    ("", n_("Default")),
];

const DISTS: [(&str, &str); 3] = [
    ("normal", n_("Normal (±2σ)")),
    ("uniform", n_("Uniform")),
    ("end", n_("End (± limits)")),
];

fn preset_label(k: &str) -> &'static str {
    PRESETS.iter().find(|x| x.0 == k).map_or("?", |x| tr(x.1))
}

fn dist_label(k: &str) -> &'static str {
    DISTS.iter().find(|x| x.0 == k).map_or("?", |x| tr(x.1))
}

/// 群・ブロックの公差（空は作らない）
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct GroupRow {
    pub name: String,
    pub decenter: String,
    pub tilt: String,
    pub shift: String,
}

/// 個別の公差
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct TolRow {
    /// パラメータ（カンマ区切りで複数: 同じずれを与える）
    pub param: String,
    /// 1 つでも params（並び）で書く
    pub multi: bool,
    pub pm: String,
    /// ± の代わりの範囲
    pub lo: String,
    pub hi: String,
    /// "" は既定の分布
    pub dist: String,
    pub relative: bool,
    /// パラメータごとにずれに掛ける数（カンマ区切り）
    pub scale: String,
    /// 結果での名前（空はパラメータの名前）
    pub label: String,
}

/// 設定は serde で往復する（Web 版の別の窓との写し）。走り・結果・表の選択は写さない
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct TolPanel {
    /// 設定の欄の値（[`fields::FIELDS`]。空の欄は持たない＝設定の型の既定）
    pub set: std::collections::BTreeMap<String, String>,
    /// メーカーごとのカタログの玉の公差（catalog_tols）
    pub catalog_tols: Vec<crate::tol_catalog::VendorTol>,
    pub lenses: Vec<LensRow>,
    pub groups: Vec<GroupRow>,
    pub tols: Vec<TolRow>,
    /// 補償子（vars）・評価関数（merit・terms）・構成（configs）
    pub opt: OptSet,
    /// 結果の補償子の分布の図: 選んだ補償子（補償子、続いて傾きの大きさ）と、累積分布で出すか（false はヒストグラム）
    pub comp_sel: usize,
    pub comp_cdf: bool,
    /// 設定の JSON にあってパネルに欄のない項目（読んだまま保存・実行に使う）
    pub extra: Map<String, Value>,
    /// 玉・群・個別の公差の表の選択と書き換え中の文字
    #[serde(skip)]
    pub lens_sheet: SheetState,
    #[serde(skip)]
    pub group_sheet: SheetState,
    #[serde(skip)]
    pub tol_sheet: SheetState,
}

impl Default for TolPanel {
    fn default() -> TolPanel {
        let mut opt = OptSet::new();
        opt.set.insert("merit".into(), "wavefront".into());
        TolPanel {
            set: Default::default(),
            catalog_tols: Vec::new(),
            lenses: Vec::new(),
            groups: Vec::new(),
            tols: Vec::new(),
            opt,
            comp_sel: 0,
            comp_cdf: false,
            extra: Map::new(),
            lens_sheet: SheetState::default(),
            group_sheet: SheetState::default(),
            tol_sheet: SheetState::default(),
        }
    }
}

impl TolPanel {
    /// serve の tolerance の params（保存するファイルと同じ。configs も入る）
    pub(crate) fn spec(&self) -> Result<Value, String> {
        let op = self.opt.params()?;
        let mut m = self.extra.clone();
        let set = fields::DESC.to_params(&self.set)?;
        if let Some(i) = set.get("inverse") {
            if i.get("limit").is_some() == i.get("increment").is_some() {
                return Err(tr("Inverse sensitivity: give either a limit or an increment").into());
            }
        }
        m.extend(set);
        // 空なら extra の分（欄で表せない読んだ値）があればそれを使う
        if let Some(v) = crate::tol_catalog::to_json(&self.catalog_tols)? {
            m.insert("catalog_tols".into(), v);
        }
        // 欄のない上書き（読んだファイルの項目ごとの上書き）に欄の分を足す
        let mut lenses = self
            .extra
            .get("lenses")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for l in &self.lenses {
            let n = l.name.trim();
            if let Some(v) = l.to_json()?.filter(|_| !n.is_empty()) {
                lenses.insert(n.into(), v);
            }
        }
        if !lenses.is_empty() {
            m.insert("lenses".into(), Value::Object(lenses));
        }
        let mut groups = Map::new();
        for g in &self.groups {
            let n = g.name.trim();
            if n.is_empty() {
                continue;
            }
            let mut o = Map::new();
            for (k, v) in [
                ("decenter", &g.decenter),
                ("tilt", &g.tilt),
                ("shift", &g.shift),
            ] {
                if let Some(x) = lensbench_gui_base::num::parse_num(v, &format!("{n} {k}"))? {
                    o.insert(k.into(), json!(x));
                }
            }
            if !o.is_empty() {
                groups.insert(n.into(), Value::Object(o));
            }
        }
        if !groups.is_empty() {
            m.insert("groups".into(), Value::Object(groups));
        }
        let mut tols = self
            .extra
            .get("tols")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for t in &self.tols {
            tols.extend(t.to_json()?);
        }
        if !tols.is_empty() {
            m.insert("tols".into(), json!(tols));
        }
        // 最適化のパネルの欄から
        let comps: Vec<Value> = op["vars"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|v| {
                let mut o = json!({ "param": v["name"] });
                for k in ["lo", "hi"] {
                    if let Some(x) = v.get(k) {
                        o[k] = x.clone();
                    }
                }
                o
            })
            .collect();
        if !comps.is_empty() {
            m.insert("compensators".into(), json!(comps));
        }
        for k in ["merit", "rings", "terms", "configs"] {
            if let Some(v) = op.get(k).filter(|v| !v.is_null()) {
                m.insert(k.into(), v.clone());
            }
        }
        if let Some(r) = op.get("reference") {
            m.insert("reference".into(), r.clone());
        }
        Ok(Value::Object(m))
    }

    /// 保存したファイル（spec と同じ形）から
    pub(crate) fn set_spec(&mut self, v: &Value) -> Result<(), String> {
        let m = v.as_object().ok_or(tr("Settings are not an object"))?;
        let mut n = TolPanel {
            set: fields::DESC.vals_of(v),
            ..Default::default()
        };
        // 最適化のパネルの欄（vars・merit・terms・configs）
        let mut op = json!({});
        let vars: Vec<Value> = match m.get("compensators") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(a)) => a.clone(),
            Some(x) => vec![x.clone()],
        }
        .into_iter()
        .map(|c| match c {
            Value::String(s) => match s.split_once('=') {
                Some((a, r)) => {
                    let (lo, hi) = r.split_once(':').unwrap_or((r, ""));
                    let f = |x: &str| {
                        x.trim()
                            .parse::<f64>()
                            .ok()
                            .map_or(Value::Null, |x| json!(x))
                    };
                    json!({ "name": a.trim(), "lo": f(lo), "hi": f(hi) })
                }
                None => json!(s),
            },
            Value::Object(o) => {
                let mut x = json!({ "name": o.get("param").cloned().unwrap_or(Value::Null) });
                for k in ["lo", "hi"] {
                    if let Some(y) = o.get(k) {
                        x[k] = y.clone();
                    }
                }
                x
            }
            x => x,
        })
        .collect();
        op["vars"] = json!(vars);
        for k in ["merit", "rings", "terms", "configs"] {
            if let Some(x) = m.get(k) {
                op[k] = x.clone();
            }
        }
        if m.get("merit").is_none() {
            op["merit"] = json!("wavefront");
        }
        if let Some(x) = m.get("reference") {
            op["reference"] = x.clone();
        }
        n.opt.set_params(&op)?;
        for (k, x) in m {
            match k.as_str() {
                // 欄で表せない書き方（範囲の式など）はそのまま残す
                "catalog_tols" => match crate::tol_catalog::from_json(x) {
                    Ok(v) => n.catalog_tols = v,
                    Err(_) => {
                        n.extra.insert(k.clone(), x.clone());
                    }
                },
                "lenses" => {
                    for (name, p) in x.as_object().into_iter().flatten() {
                        match LensRow::from_json(name, p) {
                            // 全部のレンズの組は、設定の組（preset）と同じ
                            Some(mut r) if name == lensbench_design::tolerance::ALL => {
                                if !r.preset.is_empty() {
                                    n.set.insert("preset".into(), std::mem::take(&mut r.preset));
                                }
                                n.lenses.push(r);
                            }
                            Some(r) => n.lenses.push(r),
                            // 欄で書けない形はそのまま残す
                            None => {
                                if let Some(o) = n
                                    .extra
                                    .entry("lenses")
                                    .or_insert_with(|| json!({}))
                                    .as_object_mut()
                                {
                                    o.insert(name.clone(), p.clone());
                                }
                            }
                        }
                    }
                }
                "groups" => {
                    for (name, g) in x.as_object().into_iter().flatten() {
                        let f = |k: &str| g.get(k).map(text_of).unwrap_or_default();
                        n.groups.push(GroupRow {
                            name: name.clone(),
                            decenter: f("decenter"),
                            tilt: f("tilt"),
                            shift: f("shift"),
                        });
                    }
                }
                "tols" => {
                    for t in x.as_array().into_iter().flatten() {
                        // 欄で表せない書き方はそのまま残す
                        match TolRow::from_json(t) {
                            Some(r) => n.tols.push(r),
                            _ => {
                                if let Some(a) = n
                                    .extra
                                    .entry("tols")
                                    .or_insert_with(|| json!([]))
                                    .as_array_mut()
                                {
                                    a.push(t.clone());
                                }
                            }
                        }
                    }
                }
                // $schema はエディタの検査用（保存するときに付け直す）
                "compensators" | "merit" | "rings" | "terms" | "configs" | "reference"
                | "$schema" => {}
                // 設定の欄（上の vals_of で読んだ）
                k if fields::DESC
                    .specs()
                    .iter()
                    .any(|s| s.name.split('.').next() == Some(k)) => {}
                _ => {
                    n.extra.insert(k.clone(), x.clone());
                }
            }
        }
        // 欄に出ていない lenses・tols の項目は extra に残し、spec で欄の分と合わせて送る
        n.comp_sel = self.comp_sel;
        n.comp_cdf = self.comp_cdf;
        *self = n;
        Ok(())
    }
}

/// 右の設定の欄（公差の組、既定の評価関数、試行）
pub(crate) fn settings(ui: &mut Ui, p: &mut TolPanel) {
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
pub(crate) fn result(ui: &mut Ui, p: &mut TolPanel, r: &ToleranceReport) {
    let weak = theme::weak_text(ui.visuals());
    result_ui(ui, r, &mut p.comp_sel, &mut p.comp_cdf, weak);
}

/// 公差の組と、組から決まる公差の欄
fn preset_ui(ui: &mut Ui, p: &mut TolPanel, weak: egui::Color32) {
    let d = &fields::DESC;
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
pub(crate) fn tables(ui: &mut Ui, p: &mut TolPanel, c: &op::Cands) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Lens tolerances")).strong());
        lensbench_gui_kit::widgets::help::mark(
            ui,
            tr("How to use the tolerance tables"),
            tr("Gray values are the ones in effect (from the set or the catalog). Type a value to change it, delete it to go back. \"All lenses\" changes an item for the whole system. To give several cells the same value, select them (drag, Shift+click, or a column heading), type the value and press Ctrl+Enter."),
        );
    });
    let mut st = std::mem::take(&mut p.lens_sheet);
    sheet::show(
        ui,
        "tol_lenses",
        &mut st,
        &mut LensSheet::new(p, c.ld_units),
    );
    p.lens_sheet = st;
    // 群・ブロック
    ui.label(RichText::new(tr("Group and element tolerances (assembly)")).strong());
    let mut gs = GroupSheet::new(&mut p.groups, c.ld_units);
    if gs.rows() > 0 {
        sheet::show(ui, "tol_groups", &mut p.group_sheet, &mut gs);
    }
    // レンズ 1 つの要素の組立の公差は、レンズの公差に足すときだけ
    let more: Vec<&str> = (listed::lenses(c.ld_units))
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
            names: pp::names(&c.sys, Set::Any),
        };
        sheet::show(ui, "tol_tols", &mut p.tol_sheet, &mut ts);
    }
    ui.horizontal_wrapped(|ui| {
        surfaces::menu(ui, p, c);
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

fn run_ui(ui: &mut Ui, p: &mut TolPanel) {
    let d = &fields::DESC;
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
    use std::collections::BTreeMap;

    /// 個別の公差の数は丸めずに欄に出す（表を通して保存しても細かい値が変わらない）
    #[test]
    fn tolerance_numbers_are_not_rounded() {
        let t = json!({"param": "3.t", "lo": -0.0123456789, "hi": 1.000000001, "pm": 0.1,
            "scale": [1.23456789e-7, 2.0]});
        let r = TolRow::from_json(&t).unwrap();
        assert_eq!(r.lo, "-0.0123456789");
        assert_eq!(r.hi, "1.000000001");
        assert_eq!(r.pm, "0.1");
        assert_eq!(r.scale, "0.000000123456789, 2");
    }

    #[test]
    fn term_units() {
        assert_eq!(term_unit("spot #1"), "mm");
        assert_eq!(term_unit("wavefront #2 (config 1)"), tr("waves"));
        assert_eq!(term_unit("mtf #3"), "");
        assert_eq!(term_unit("ray #4"), "");
    }

    /// 設定の欄に値を入れたパネル
    fn with(kv: &[(&str, &str)]) -> TolPanel {
        TolPanel {
            set: kv
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            ..Default::default()
        }
    }

    /// 欄は TolSpec のスキーマにみなあり、既定は型の Default から取る（GUI に既定値を書かない）
    #[test]
    fn fields_take_defaults_from_the_type() {
        let d = &fields::DESC;
        let t = lensbench_design::tol_spec::TolSpec::default();
        assert_eq!(d.val(&BTreeMap::new(), "trials"), json!(t.trials));
        assert_eq!(d.val(&BTreeMap::new(), "dist"), json!("normal"));
        assert_eq!(d.val(&BTreeMap::new(), "radial.dist"), json!("uniform"));
        assert_eq!(
            d.val(&BTreeMap::new(), "surrogate_tol"),
            json!(t.surrogate_tol)
        );
        assert_eq!(d.val(&BTreeMap::new(), "percentiles"), json!(t.percentiles));
        assert!(d.on(&BTreeMap::new(), "catalog") && !d.on(&BTreeMap::new(), "radial"));
        // 既定のパネルは設定に何も書かない（読む側の既定と同じ）
        assert_eq!(
            TolPanel::default().spec().unwrap(),
            json!({"merit": "wavefront", "terms": []})
        );
    }

    #[test]
    fn method_and_surrogate_tol_round_trip() {
        let v = with(&[("surrogate_tol", "0.05")]).spec().unwrap();
        assert!(v.get("method").is_none());
        assert_eq!(v["surrogate_tol"], json!(0.05));
        let mut q = TolPanel::default();
        q.set_spec(&v).unwrap();
        assert_eq!(q.set.get("surrogate_tol").map(String::as_str), Some("0.05"));
        assert!(q.extra.is_empty(), "{:?}", q.extra);
        let v = with(&[("method", "full")]).spec().unwrap();
        assert_eq!(v["method"], json!("full"));
        let mut q = TolPanel::default();
        q.set_spec(&v).unwrap();
        assert_eq!(q.spec().unwrap(), v);
    }

    #[test]
    fn inverse_and_comp_mode_round_trip() {
        let p = with(&[
            ("comp_mode", "paraxial"),
            ("inverse", "true"),
            ("inverse.increment", "0.003"),
            ("inverse.skip", "lens1 dx, 3.t"),
        ]);
        let v = p.spec().unwrap();
        assert_eq!(v["comp_mode"], json!("paraxial"));
        assert_eq!(
            v["inverse"],
            json!({"increment": 0.003, "skip": ["lens1 dx", "3.t"]})
        );
        let mut q = TolPanel::default();
        q.set_spec(&v).unwrap();
        assert_eq!(q.set, p.set);
        assert_eq!(q.spec().unwrap(), v);
        // 上限と増分はどちらか一方。値が数でなければ誤り
        assert!(with(&[("inverse", "true")]).spec().is_err());
        assert!(with(&[
            ("inverse", "true"),
            ("inverse.limit", "1"),
            ("inverse.increment", "1")
        ])
        .spec()
        .is_err());
        assert!(with(&[("inverse", "true"), ("inverse.limit", "x")])
            .spec()
            .is_err());
        // 切った組の欄は書かない
        let v = with(&[("inverse.limit", "0.02")]).spec().unwrap();
        assert!(v.get("inverse").is_none());
        // rtol も欄に
        let w = json!({"inverse": {"limit": 0.02, "rtol": 1e-6}, "trials": 0});
        let mut r = TolPanel::default();
        r.set_spec(&w).unwrap();
        assert!(r.extra.is_empty(), "{:?}", r.extra);
        assert_eq!(r.spec().unwrap()["inverse"], w["inverse"]);
    }

    #[test]
    fn spec_round_trip() {
        let mut p = with(&[
            ("trials", "50"),
            ("preset", "precision"),
            ("radial", "true"),
        ]);
        p.lenses.push(LensRow {
            name: "L1".into(),
            preset: "none".into(),
            ..Default::default()
        });
        p.lenses.push(LensRow {
            name: "L2".into(),
            preset: "high".into(),
            ..Default::default()
        });
        p.groups.push(GroupRow {
            name: "G1".into(),
            decenter: "0.05".into(),
            ..Default::default()
        });
        p.tols.push(TolRow {
            param: "3.t".into(),
            pm: "0.02".into(),
            dist: "end".into(),
            ..Default::default()
        });
        p.opt.vars.push(lensbench_gui_model::run_set::opt::VarRow {
            name: "9.t".into(),
            lo: "-1".into(),
            ..Default::default()
        });
        let v = p.spec().unwrap();
        assert_eq!(v["trials"], json!(50));
        assert_eq!(v["preset"], json!("precision"));
        assert_eq!(v["lenses"], json!({"L1": null, "L2": "high"}));
        assert_eq!(v["groups"], json!({"G1": {"decenter": 0.05}}));
        assert_eq!(
            v["tols"],
            json!([{"param": "3.t", "pm": 0.02, "dist": "end"}])
        );
        assert_eq!(v["compensators"], json!([{"param": "9.t", "lo": -1.0}]));
        assert_eq!(v["merit"], json!("wavefront"));
        assert_eq!(v["radial"], json!({}));
        // 計算の側が読める
        lensbench_design::tolerance::read_spec(&v).unwrap();
        let mut q = TolPanel::default();
        q.set_spec(&v).unwrap();
        assert_eq!(q.spec().unwrap(), v);
        // 保存するファイル（先頭に $schema）を読み戻しても同じ。$schema は計算の設定に入れない
        let saved = lensbench_project::schema::pretty_with_schema(&v, "tolerance");
        let file: Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(
            file["$schema"],
            lensbench_project::schema::url("tolerance").as_str()
        );
        let mut q = TolPanel::default();
        q.set_spec(&file).unwrap();
        assert_eq!(q.spec().unwrap(), v);
        // 円の中の正規分布（σ の数つきは選択肢に無くてもそのまま）
        let mut r = v.clone();
        r["radial"] = json!({"dist": "normal:3"});
        let mut q = TolPanel::default();
        q.set_spec(&r).unwrap();
        assert!(fields::DESC.on(&q.set, "radial"));
        assert_eq!(q.spec().unwrap(), r);
        // 欄のない項目は残す
        let mut w = v.clone();
        w["percentiles"] = json!([50, 99]);
        w["tols"]
            .as_array_mut()
            .unwrap()
            .push(json!({"params": ["1.r", "2.r"], "pm": 0.01, "relative": true}));
        q.set_spec(&w).unwrap();
        let back = q.spec().unwrap();
        assert_eq!(back["percentiles"], json!([50, 99]));
        // 複数のパラメータの公差も欄に出す（並びの順のまま）
        assert_eq!(back["tols"], w["tols"]);
        assert!(!q.extra.contains_key("tols"));
        assert_eq!(q.set.get("percentiles").map(String::as_str), Some("50, 99"));
        // catalog_tols・samples・threads は欄に。欄で書けない catalog_tols はそのまま残す
        let mut w = v.clone();
        w["catalog_tols"] = json!({"Edmund": {"thickness": 0.05}, "*": "precision"});
        w["samples"] = json!(true);
        w["threads"] = json!(4);
        q.set_spec(&w).unwrap();
        assert_eq!(q.catalog_tols.len(), 2);
        assert!(fields::DESC.on(&q.set, "samples"));
        assert_eq!(fields::DESC.val(&q.set, "threads"), json!(4));
        assert_eq!(q.spec().unwrap(), w);
        w["catalog_tols"] = json!({"A": {"rules": [{"dia_lt": 5, "dia_le": 6}]}});
        q.set_spec(&w).unwrap();
        assert!(q.catalog_tols.is_empty());
        assert_eq!(q.spec().unwrap()["catalog_tols"], w["catalog_tols"]);
    }

    #[test]
    fn tol_rows_cover_items() {
        // 個別の公差の項目（lo・hi・params・scale・label・分布の書き方）は欄で読み書きして元に戻る
        let items = [
            json!({"param": "3.t", "lo": -0.01, "hi": 0.03}),
            json!({"params": ["1.r", "2.r"], "pm": 0.01, "relative": true, "scale": [1.0, -1.0], "label": "R pair"}),
            json!({"params": ["5.t"], "pm": 0.02, "dist": "normal:3"}),
            json!({"param": "4.tx", "pm": 0.1, "dist": "disc_x"}),
        ];
        for t in &items {
            let r = TolRow::from_json(t).unwrap();
            assert_eq!(r.to_json().unwrap().as_ref(), Some(t), "{t}");
        }
        // 欄で表せない書き方は None（そのまま残す）
        assert!(TolRow::from_json(&json!({"param": "3.t", "pm": "x"})).is_none());
        assert!(TolRow::from_json(&json!({"param": "3.t", "pm": 1, "other": 1})).is_none());
        // ± と範囲の両方、範囲の片方だけは誤り
        let mut r = TolRow::from_json(&items[0]).unwrap();
        r.pm = "0.1".into();
        assert!(r.to_json().is_err());
        r.pm.clear();
        r.hi.clear();
        assert!(r.to_json().is_err());
        assert_eq!(TolRow::default().to_json(), Ok(None));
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

    /// レンズ L1（カタログの玉）・L2 と群 G の系
    fn units() -> Vec<crate::lens_data::Unit> {
        use lensbench_project::surface_view::LensView;
        let u = |name: &str, lens| crate::lens_data::Unit {
            name: name.into(),
            lens,
            ..Default::default()
        };
        let lens = |vendor: Option<&str>| LensView {
            dia: Some(20.0),
            efl: Some(50.0),
            glasses: 1,
            vendor: vendor.map(Into::into),
            aliases: vec![if vendor.is_some() { "lens1" } else { "lens2" }.into()],
        };
        vec![
            u("L1", Some(lens(Some("Acme Optics")))),
            u("L2", Some(lens(None))),
            u("G", None),
        ]
    }

    /// レンズの表: システムのレンズが足さなくても並び、当たっている値が薄く出る。書いた項目だけ設定に入る
    #[test]
    fn lens_sheet_lists_all_lenses_with_values_in_effect() {
        let us = units();
        let mut p = TolPanel::default();
        let hint = |p: &mut TolPanel, r, c| LensSheet::new(p, &us).cell(r, c).hint;
        let sh = LensSheet::new(&mut p, &us);
        assert_eq!((sh.rows(), sh.cols()), (3, 12));
        assert_eq!(sh.cell(1, 0).text, "L1");
        // 一般の組と、カタログの玉の公差（曲率半径 0・焦点距離 2 %）
        assert_eq!(hint(&mut p, 2, 2), "0.002");
        assert_eq!(hint(&mut p, 1, 2), "0");
        // 小さい値も指数にしない（列の幅で切れると違う値に見える）
        assert_eq!(hint(&mut p, 2, 6), "0.001");
        p.set.insert("preset".into(), "precision".into());
        assert_eq!(hint(&mut p, 2, 6), "0.0005");
        assert_eq!(hint(&mut p, 2, 5), "0.01667");
        p.set.clear();
        assert_eq!(hint(&mut p, 1, 3), "0.02");
        // 見るだけでは設定は変わらない
        assert_eq!(p.spec().unwrap(), TolPanel::default().spec().unwrap());
        // 全部のレンズの行: 組と、項目
        LensSheet::new(&mut p, &us).set(0, 1, "high").unwrap();
        LensSheet::new(&mut p, &us).set(0, 8, "0.3").unwrap();
        LensSheet::new(&mut p, &us).set(2, 4, "0.07").unwrap();
        LensSheet::new(&mut p, &us).set(2, 1, "precision").unwrap();
        assert_eq!(hint(&mut p, 1, 8), "0.3");
        assert_eq!(hint(&mut p, 2, 2), "0.001");
        let v = p.spec().unwrap();
        assert_eq!(v["preset"], json!("high"));
        assert_eq!(
            v["lenses"],
            json!({"*": {"decenter": 0.3}, "L2": {"preset": "precision", "thickness": 0.07}})
        );
        lensbench_design::tolerance::read_spec(&v).unwrap();
        let mut q = TolPanel::default();
        q.set_spec(&v).unwrap();
        assert_eq!(q.spec().unwrap(), v);
        // 全部のレンズの組を "*" に書いたファイルは、設定の組として読む
        q.set_spec(&json!({"lenses": {"*": {"preset": "high", "tilt": 0.1}}}))
            .unwrap();
        assert_eq!(
            LensSheet::new(&mut q, &us).cell(0, 1).text,
            "high",
            "{:?}",
            q.set
        );
        // 負の値は断る。行を消すと書いた値だけ消え、システムのレンズは残る
        assert!(LensSheet::new(&mut p, &us).set(2, 4, "-1").is_err());
        let mut sh = LensSheet::new(&mut p, &us);
        sh.remove(0..=2).unwrap();
        assert_eq!(sh.rows(), 3);
        assert_eq!(p.spec().unwrap(), TolPanel::default().spec().unwrap());
        // システムに無い名前の行は注意つきで残り、消せる
        p.lenses.push(LensRow {
            name: "X".into(),
            preset: "high".into(),
            ..Default::default()
        });
        let mut sh = LensSheet::new(&mut p, &us);
        assert!(sh.cell(3, 0).warn && sh.can_remove(3) && !sh.can_remove(2));
        // 行の全体を選んだ Delete: 決まった行は値を空に、足した行があれば行ごと
        use lensbench_gui_base::sheet::{deleting, Deleting};
        assert!(matches!(
            deleting(&sh, (1..=2, 0..=11), true),
            Deleting::Cells(_)
        ));
        assert_eq!(deleting(&sh, (2..=3, 0..=11), true), Deleting::Rows(2..=3));
        sh.remove(3..=3).unwrap();
        assert!(p.lenses.is_empty());
    }

    /// lens1 … の名前で書いた設定は、そのレンズの行に出る。同じレンズを別の名前で 2 回書いた行は注意つきで並べる
    #[test]
    fn lens_sheet_shows_alias_rows_on_their_lens() {
        let us = units();
        let mut p = TolPanel::default();
        let v = json!({"lenses": {"lens2": {"thickness": 0.07}}});
        p.set_spec(&v).unwrap();
        let mut sh = LensSheet::new(&mut p, &us);
        assert_eq!((sh.rows(), sh.cell(2, 4).text.as_str()), (3, "0.07"));
        sh.set(2, 5, "0.2").unwrap();
        assert_eq!(p.lenses.len(), 1);
        p.set_spec(&json!({"lenses": {"L2": "high", "lens2": "precision"}}))
            .unwrap();
        let sh = LensSheet::new(&mut p, &us);
        assert_eq!((sh.rows(), sh.cell(2, 1).text.as_str()), (4, "high"));
        assert!(sh.cell(3, 0).warn && sh.can_remove(3));
    }

    #[test]
    fn tolerance_sheets_round_trip() {
        let us = units();
        let mut p = TolPanel::default();
        LensSheet::new(&mut p, &us)
            .set(1, 4, "0.0123456789")
            .unwrap();
        LensSheet::new(&mut p, &us).set(1, 11, "front").unwrap();
        lensbench_gui_base::sheet::round_trip_check(&LensSheet::new(&mut p, &us)).unwrap();
        let mut groups = Vec::new();
        let mut gs = GroupSheet::new(&mut groups, &us);
        assert_eq!(gs.rows(), 1);
        gs.set(0, 1, "0.01").unwrap();
        lensbench_gui_base::sheet::round_trip_check(&gs).unwrap();
        assert_eq!(groups[0].name, "G");
        // 分布（見せる字は訳した名前、写す字は鍵）・相対・係数の入った行も
        let t = json!({"param": "3.t", "lo": -0.0123456789, "hi": 1.000000001});
        let u = json!({"param": "5.r", "pm": 0.01, "relative": true, "dist": "uniform",
            "scale": [1.23456789e-7, 2.0]});
        let mut tols = vec![
            TolRow::from_json(&t).unwrap(),
            TolRow::from_json(&u).unwrap(),
        ];
        assert_eq!(tols[1].dist, "uniform");
        lensbench_gui_base::sheet::round_trip_check(&sheets::TolSheet {
            tols: &mut tols,
            names: Vec::new(),
        })
        .unwrap();
    }
}
