//! カタログレンズの差し替え探索のパネル: 差し替える所（玉）と候補の絞り込み、組ごとに最適化する間隔、
//! 設定を並べ、serve の `swap` で回して、評価関数の小さい順の組を表に出す。組合せの系なら、選んだ組を組合せに入れられる。
//!
//! 設定は `lensbench swap --spec` と同じ JSON（[`SwapPanel::spec`]）で、そのままファイルに保存・読込できる。
//! 走っている間は [`lensbench_engine::swap_progress`] で進み具合を読み、止めるのは
//! [`lensbench_engine::swap_cancel`]。
//!
//! 組合せの系では、空気に id を付けたプロジェクト（[`doc_project`]）を serve に渡す: 絞りの後の空気が `d0`、
//! 要素 k（1 始まり）の後の空気が `dk`。

use egui::{RichText, Ui};
use serde_json::{json, Value};

use lensbench_design::swap::{SwapCand, SwapPart, SwapReply};

use crate::combo::ElemKind;
use crate::json_view::fmt_num;
use crate::optim_panel::{section, term_rows, terms_json, terms_ui, text_of, TermRow};
use crate::param_pick::{self as pp, Set};
pub(crate) use crate::swap_insert::insert_row_ops;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;
use lensbench_gui_kit::widgets::sheet::{self, Cell, Sheet, SheetState};

mod fields;
#[cfg(test)]
pub(crate) use fields::FIELDS;
mod starts;
pub(crate) use starts::Start;
mod slots;
use slots::slots_ui;
pub(crate) use slots::SlotRow;

/// 組ごとに最適化する変数の行
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct VarRow {
    pub name: String,
    pub lo: String,
    pub hi: String,
}

/// パネルの操作（app が serve に送る）
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Action {
    /// 組の数と候補だけ数える（spec）
    Count(Value),
    /// 回す（spec）
    Run(Value),
    Stop,
    /// 結果の行 i の組を組合せに入れる
    Insert(usize),
    /// 入れる前の組合せに戻す
    Undo,
    Save(Value),
    Load,
}

/// 候補（差し替えられる玉・間隔）
#[derive(Default)]
pub(crate) struct Cands {
    /// 玉のブロック (id, 説明)
    pub blocks: Vec<(String, String)>,
    /// id のある空気 (id, 説明)
    pub gaps: Vec<(String, String)>,
    /// プロジェクトの状態の名前（複数の状態で同時に評価するときに選ぶ）
    pub states: Vec<String>,
    /// 名前の欄の補完の候補
    pub sys: std::rc::Rc<crate::param_pick::Sys>,
    /// 変数のプロジェクトの値（出発点の表の空のセルに薄く出す。間隔 `dk.t` の厚さ）
    pub base: Vec<(String, f64)>,
}

/// 設定は serde で往復する（Web 版の別の窓との写し）。走り・結果・入れた組・表の選択は写さない
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct SwapPanel {
    pub slots: Vec<SlotRow>,
    pub vars: Vec<VarRow>,
    /// 設定の欄の値（[`fields::FIELDS`]。空の欄は持たない＝設定の型の既定）
    pub set: std::collections::BTreeMap<String, String>,
    /// 評価関数に足す項（optimize と同じ）
    pub terms: Vec<TermRow>,
    pub new_term: String,
    /// 出発点（変数の名前 → 初期値。書かない変数はプロジェクトの値）
    pub starts: Vec<Start>,
    /// 同時に評価する状態（空は今の状態だけ）と、状態ごとに解く変数
    pub states: Vec<String>,
    pub state_vars: Vec<VarRow>,
    pub new_state_var: String,
    /// 表に出す組の数
    pub top: usize,
    pub new_var: String,
    #[serde(skip)]
    pub running: bool,
    /// serve の swap の結果（count_only なら組の数と候補だけ）
    #[serde(skip)]
    pub result: Option<std::sync::Arc<SwapReply>>,
    #[serde(skip)]
    pub error: Option<String>,
    /// 組合せに入れた行（表で印を付ける）
    #[serde(skip)]
    pub inserted: Option<usize>,
    /// 入れる前の文書（元に戻す）
    #[serde(skip)]
    pub undo: Option<crate::combo_doc::DocMark>,
    /// レンズ・変数・項の表の選択と書き換え中の文字
    #[serde(skip)]
    pub slots_sheet: SheetState,
    #[serde(skip)]
    pub vars_sheet: SheetState,
    #[serde(skip)]
    pub starts_sheet: SheetState,
    #[serde(skip)]
    pub state_vars_sheet: SheetState,
    #[serde(skip)]
    pub terms_sheet: crate::optim_panel::TermsState,
}

impl Default for SwapPanel {
    fn default() -> SwapPanel {
        SwapPanel {
            slots: Vec::new(),
            vars: Vec::new(),
            set: Default::default(),
            terms: Vec::new(),
            new_term: "paraxial".into(),
            starts: Vec::new(),
            states: Vec::new(),
            state_vars: Vec::new(),
            new_state_var: String::new(),
            top: 50,
            new_var: String::new(),
            running: false,
            result: None,
            error: None,
            inserted: None,
            undo: None,
            slots_sheet: SheetState::default(),
            vars_sheet: SheetState::default(),
            starts_sheet: SheetState::default(),
            state_vars_sheet: SheetState::default(),
            terms_sheet: Default::default(),
        }
    }
}

/// 数の欄の文字列（整数の値は小数点なし）
fn num_text(v: &Value) -> String {
    match v.as_f64() {
        Some(x) if x.fract() == 0.0 && x.abs() < 1e15 => format!("{}", x as i64),
        Some(x) => x.to_string(),
        None => text_of(v),
    }
}

impl SwapPanel {
    /// `lensbench swap --spec` の JSON（保存するファイルと同じ）
    pub(crate) fn spec(&self) -> Result<Value, String> {
        let slots = slots::slots_json(&self.slots)?;
        let mut p = Value::Object(fields::DESC.to_params(&self.set)?);
        p["slots"] = json!(slots);
        p["vars"] = json!(vars_json(&self.vars)?);
        let terms = terms_json(&self.terms)?;
        if !terms.is_empty() {
            p["terms"] = json!(terms);
        }
        if !self.starts.is_empty() {
            p["starts"] = json!(self.starts);
        }
        if !self.states.is_empty() {
            p["states"] = json!(self.states);
            let sv = vars_json(&self.state_vars)?;
            if !sv.is_empty() {
                p["state_vars"] = json!(sv);
            }
        }
        Ok(p)
    }

    /// 保存したファイル（spec と同じ形）から
    pub(crate) fn set_spec(&mut self, p: &Value) -> Result<(), String> {
        let o = p
            .as_object()
            .ok_or_else(|| tr("Swap search settings are not an object").to_string())?;
        let mut n = SwapPanel {
            top: self.top,
            set: fields::DESC.vals_of(p),
            ..Default::default()
        };
        for (k, v) in o {
            match k.as_str() {
                // エディタの検査用（保存するときに付け直す）
                "$schema" => {}
                "slots" => n.slots = slots::slot_rows(v),
                "vars" => n.vars = var_rows(v),
                "terms" => n.terms = term_rows(v)?,
                "starts" => {
                    n.starts = serde_json::from_value(v.clone())
                        .map_err(|e| trf("Starting points: {}", &[&e]))?
                }
                "states" => {
                    n.states = v
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                }
                "state_vars" => n.state_vars = var_rows(v),
                // 設定の欄（上の from_params で読んだ）
                k if fields::DESC.specs().iter().any(|s| s.name == k) => {}
                // GUI では今の系の状態を使う
                "state" => {}
                k => return Err(trf("Unknown key in swap search settings: {}", &[&k])),
            }
        }
        *self = n;
        Ok(())
    }
}

/// 変数の行を spec の形（「名前」か「名前=下限:上限」）に。名前の空の行は飛ばす
fn vars_json(rows: &[VarRow]) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for v in rows {
        let n = v.name.trim();
        if n.is_empty() {
            continue;
        }
        let lo = lensbench_gui_kit::widgets::parse_num(&v.lo, n)?;
        let hi = lensbench_gui_kit::widgets::parse_num(&v.hi, n)?;
        out.push(json!(if lo.is_none() && hi.is_none() {
            n.to_string()
        } else {
            let s = |x: Option<f64>| x.map(|x| x.to_string()).unwrap_or_default();
            format!("{n}={}:{}", s(lo), s(hi))
        }));
    }
    Ok(out)
}

/// spec の変数の並び（「名前=下限:上限」の文字か、オブジェクトの形 {name, min, max}）を行に
fn var_rows(v: &Value) -> Vec<VarRow> {
    let mut out = Vec::new();
    for x in v.as_array().into_iter().flatten() {
        if x.is_object() {
            out.push(VarRow {
                name: x["name"].as_str().unwrap_or_default().trim().into(),
                lo: num_text(&x["min"]),
                hi: num_text(&x["max"]),
            });
            continue;
        }
        let s = x.as_str().unwrap_or_default();
        let (name, r) = s.split_once('=').unwrap_or((s, ""));
        let (lo, hi) = r.split_once(':').unwrap_or(("", ""));
        out.push(VarRow {
            name: name.trim().into(),
            lo: lo.trim().into(),
            hi: hi.trim().into(),
        });
    }
    out
}

/// 最上位の並びの、id の空気の厚さ
fn air_t(p: &Value, id: &str) -> Option<f64> {
    p["blocks"].as_array()?.iter().find(|b| b["id"] == id)?["t"].as_f64()
}

/// 文書の正 t の JSON の空気に id（d0・d1…）を付けたもの、玉の候補（最上位の並びのカタログの玉と理想レンズ）、
/// 間隔の候補、状態の名前
pub(crate) fn doc_project(t: &lensbench_project::Project) -> (Value, Cands) {
    use lensbench_docedit::row_view;
    let mut p = serde_json::to_value(t).unwrap_or_default();
    // 最上位の並び（BS の口の先でない）の経路の行
    let rows: Vec<_> = lensbench_project::rows::rows(t)
        .into_iter()
        .take_while(|r| {
            !r.node
                .0
                .iter()
                .any(|s| matches!(s, lensbench_project::NodeStep::Arm(..)))
        })
        .collect();
    let mut cands = Cands {
        states: t.states.iter().map(|s| s.name.clone()).collect(),
        ..Default::default()
    };
    let n = rows.len();
    for (k, id) in lensbench_project::swap_gaps(&mut p) {
        if k > n {
            continue;
        }
        if let Some(x) = air_t(&p, &id) {
            cands.base.push((format!("{id}.t"), x));
        }
        let desc = if k == 0 {
            tr("Stop → first element").to_string()
        } else if k == n {
            trf("{} → image", &[&rows[k - 1].id])
        } else {
            trf("after {}", &[&rows[k - 1].id])
        };
        cands.gaps.push((id, desc));
    }
    for r in &rows {
        let kind = row_view::kind(&r.block);
        let ideal = kind == ElemKind::Surfaces && lensbench_design::swap::is_ideal_lens(&r.block);
        if (kind == ElemKind::Catalog && r.block.item_source().is_none()) || ideal {
            cands.blocks.push((r.id.clone(), row_view::label(r)));
        }
    }
    (p, cands)
}

/// パネルを描く。`progress` は走っている間の (終えた組, 組の数)
pub(crate) fn ui(
    ui: &mut Ui,
    p: &mut SwapPanel,
    c: &Cands,
    progress: Option<(usize, usize)>,
) -> Vec<Action> {
    let mut acts = Vec::new();
    let weak = theme::weak_text(ui.visuals());
    egui::ScrollArea::vertical()
        .id_salt("swap_scroll")
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if p.running {
                    if ui.button(tr("Stop")).clicked() {
                        acts.push(Action::Stop);
                    }
                    ui.spinner();
                } else {
                    let ok = p.slots.iter().any(|s| !s.block.trim().is_empty());
                    let run = ui.add_enabled(
                        ok,
                        egui::Button::new(RichText::new(tr("Run search")).strong()),
                    );
                    let count = ui.add_enabled(ok, egui::Button::new(tr("Count sets")));
                    for (r, f) in [
                        (run, Action::Run as fn(Value) -> Action),
                        (count, Action::Count),
                    ] {
                        if r.clicked() {
                            match p.spec() {
                                Ok(v) => {
                                    p.error = None;
                                    acts.push(f(v));
                                }
                                Err(e) => p.error = Some(e),
                            }
                        }
                    }
                }
                ui.add_enabled_ui(!p.running, |ui| {
                    if ui.button(tr("Save settings…")).clicked() {
                        match p.spec() {
                            Ok(v) => acts.push(Action::Save(v)),
                            Err(e) => p.error = Some(e),
                        }
                    }
                    if ui.button(tr("Load settings…")).clicked() {
                        acts.push(Action::Load);
                    }
                });
            });
            if let Some(e) = &p.error {
                ui.colored_label(ui.visuals().error_fg_color, lensbench_core::i18n::tr(e));
            }
            if let Some((d, n)) = progress {
                ui.add(
                    egui::ProgressBar::new(if n > 0 { d as f32 / n as f32 } else { 0.0 })
                        .text(trf("Set {}/{}", &[&d, &n])),
                );
            } else if let Some(r) = p.result.clone() {
                egui::CollapsingHeader::new(RichText::new(tr("Result")).strong())
                    .id_salt("swap_result")
                    .default_open(true)
                    .show(ui, |ui| result_ui(ui, p, &r, &mut acts, weak));
            }
            ui.separator();
            ui.add_enabled_ui(!p.running, |ui| {
                section(ui, "swap_slots_sec", tr("Lenses to swap"), |ui| {
                    slots_ui(ui, p, c, weak)
                });
                section(ui, "swap_vars_sec", tr("Gaps optimized per set"), |ui| {
                    vars_ui(ui, p, c, weak)
                });
                section(ui, "swap_terms_sec", tr("Extra merit terms"), |ui| {
                    terms_ui(
                        ui,
                        "swap",
                        &mut p.terms,
                        &mut p.new_term,
                        &mut p.terms_sheet,
                        None,
                        weak,
                    );
                });
                section(ui, "swap_states_sec", tr("Starts and states"), |ui| {
                    starts::ui(ui, p, c, weak)
                });
                section(ui, "swap_settings_sec", tr("Settings"), |ui| {
                    settings_ui(ui, p)
                });
            });
        });
    acts
}

/// 組ごとに最適化する変数の表
struct VarSheet<'a> {
    vars: &'a mut Vec<VarRow>,
    names: Vec<(String, String)>,
    /// 足した行の下限（間隔は 0、群の移動などは空）
    lo0: &'static str,
}

impl Sheet for VarSheet<'_> {
    /// 変数の名前で行を合わせる（表計算から貼り戻すとき）
    fn key_col(&self) -> Option<usize> {
        Some(0)
    }
    fn rows(&self) -> usize {
        self.vars.len()
    }
    fn cols(&self) -> usize {
        3
    }
    fn header(&self, col: usize, _cur: Option<usize>) -> String {
        [tr("Name"), tr("Min"), tr("Max")][col].into()
    }
    fn width(&self, col: usize) -> f32 {
        [110.0, 64.0, 64.0][col]
    }
    fn cell(&self, row: usize, col: usize) -> Cell {
        let v = &self.vars[row];
        match col {
            0 => {
                let d = self
                    .names
                    .iter()
                    .find(|n| n.0 == v.name)
                    .map(|n| n.1.clone())
                    .unwrap_or_default();
                Cell::list(v.name.clone(), self.names.clone(), true)
                    .hint("d1.t")
                    .tip(d)
            }
            1 => Cell::num(v.lo.clone()).hint("−∞"),
            _ => Cell::num(v.hi.clone()).hint("∞"),
        }
    }
    fn set(&mut self, row: usize, col: usize, text: &str) -> Result<(), String> {
        let t = text.trim();
        let v = &mut self.vars[row];
        match col {
            0 => v.name = t.into(),
            _ => {
                lensbench_gui_kit::widgets::parse_num(t, &v.name)?;
                if col == 1 {
                    v.lo = t.into();
                } else {
                    v.hi = t.into();
                }
            }
        }
        Ok(())
    }
    /// 最後の空の行（左端に書くと行を足す）
    fn new_row(&self, full: bool) -> Option<Cell> {
        Some(Cell::list(
            "",
            if full { self.names.clone() } else { Vec::new() },
            true,
        ))
    }
    fn insert(&mut self, at: usize) -> bool {
        self.vars.insert(
            at,
            VarRow {
                lo: self.lo0.into(),
                ..Default::default()
            },
        );
        true
    }
    fn remove(&mut self, rows: std::ops::RangeInclusive<usize>) {
        self.vars.drain(rows);
    }
    fn swap(&mut self, a: usize) -> bool {
        self.vars.swap(a, a + 1);
        true
    }
}

fn vars_ui(ui: &mut Ui, p: &mut SwapPanel, c: &Cands, weak: egui::Color32) {
    let set = Set::Swap { gaps: &c.gaps };
    let names = pp::names(&c.sys, set);
    if !p.vars.is_empty() {
        let mut vs = VarSheet {
            vars: &mut p.vars,
            names: names.clone(),
            lo0: "0",
        };
        sheet::show(ui, "swap_vars", &mut p.vars_sheet, &mut vs);
        starts::unknown_note(ui, &p.vars, &names);
    }
    ui.horizontal_wrapped(|ui| {
        let (_, enter) = pp::edit_pick(ui, &mut p.new_var, 90.0, tr("d1.t, G2.shift"), &c.sys, set);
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
            "Combination gaps are d0 (after the stop), d1 (after the first element), ... Only gaps can be put back into the combination.",
        ))
        .small()
        .color(weak),
    );
}

fn settings_ui(ui: &mut Ui, p: &mut SwapPanel) {
    let d = &fields::DESC;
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
    ui.horizontal_wrapped(|ui| {
        let lbl = ui.label(tr("Table rows"));
        ui.add(lensbench_gui_kit::widgets::Num::new(&mut p.top).range(0..=10_000))
            .on_hover_text(tr("0 = all"))
            .labelled_by(lbl.id);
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
    d.exclusive(&before, &mut p.set, &fields::METHODS);
    ui.label(
        RichText::new(tr(
            "Gaps are optimized per set by damped least squares and the sets are sorted by merit. A target focal length is added to the merit function.",
        ))
        .small()
        .color(theme::weak_text(ui.visuals())),
    );
}

fn lens_text(vendor: &str, part: &str, reversed: bool) -> String {
    format!("{vendor} {part}{}", if reversed { " ↺" } else { "" })
}

/// 玉（2 枚組なら「前 + 後」）
fn pair_text(vendor: &str, part: &str, reversed: bool, second: Option<&SwapPart>) -> String {
    let a = lens_text(vendor, part, reversed);
    match second {
        Some(b) => format!("{a} + {}", lens_text(&b.vendor, &b.part, b.reversed)),
        None => a,
    }
}

fn cand_text(l: &SwapCand) -> String {
    pair_text(&l.vendor, &l.part, l.reversed, l.second.as_ref())
}

fn result_ui(
    ui: &mut Ui,
    p: &mut SwapPanel,
    r: &SwapReply,
    acts: &mut Vec<Action>,
    weak: egui::Color32,
) {
    let count = r.count;
    let Some(rows) = &r.results else {
        // 数えただけ
        let per: Vec<String> = r.slots.iter().map(|s| s.len().to_string()).collect();
        ui.label(trf(
            "{} sets (candidates per lens {})",
            &[&count, &per.join(" × ")],
        ));
        for (k, s) in r.slots.iter().enumerate() {
            let names: Vec<String> = s.iter().map(cand_text).collect();
            let b = p.slots.get(k).map(|s| s.block.as_str()).unwrap_or("");
            egui::CollapsingHeader::new(format!("{b}: {}", names.len()))
                .id_salt(("swap_cands", k))
                .show(ui, |ui| {
                    ui.label(RichText::new(names.join(lensbench_gui_base::i18n::tr(", "))).small());
                });
        }
        return;
    };
    ui.label(trf(
        "{} sets ({} evaluated, {} failed, {} s){}",
        &[
            &count,
            &r.done.unwrap_or(0),
            &r.failed.unwrap_or(0),
            &fmt_num((r.seconds.unwrap_or(0.0) * 10.0).round() / 10.0),
            &if r.cancelled == Some(true) {
                tr(", stopped")
            } else {
                ""
            },
        ],
    ));
    // 焦点距離の目標があれば、評価関数と像だけの値が違う
    let with_efl = rows
        .iter()
        .filter_map(|x| x.fit.as_ref())
        .any(|f| f.image_merit.is_some() && f.image_merit != f.merit);
    let vars = rows.iter().find_map(|x| x.fit.as_ref().map(|f| &f.vars));
    let nvars = vars.map_or(0, Vec::len);
    egui::ScrollArea::horizontal()
        .id_salt("swap_res_h")
        .show(ui, |ui| {
            egui::Grid::new("swap_res").striped(true).show(ui, |ui| {
                let mut hs = vec![tr("Rank").to_string(), String::new()];
                hs.push(tr("Lens").into());
                hs.push(tr("Merit function").into());
                if with_efl {
                    hs.push(tr("Image merit").into());
                }
                hs.push("EFL".into());
                hs.push(tr("Total track").into());
                hs.extend(vars.into_iter().flatten().map(|x| x.name.clone()));
                for h in &hs {
                    ui.label(RichText::new(h).small().color(weak));
                }
                ui.end_row();
                for (i, x) in rows.iter().enumerate() {
                    let mark = if p.inserted == Some(i) { " ✔" } else { "" };
                    ui.label(format!("{}{mark}", i + 1));
                    if ui
                        .add_enabled(x.error.is_none(), egui::Button::new(tr("Use")).small())
                        .on_hover_text(tr("Put this set into the combination"))
                        .clicked()
                    {
                        acts.push(Action::Insert(i));
                    }
                    let ls: Vec<String> = x
                        .lenses
                        .iter()
                        .map(|l| pair_text(&l.vendor, &l.part, l.reversed, l.second.as_ref()))
                        .collect();
                    ui.label(ls.join(" / "));
                    let fit = match (&x.error, &x.fit) {
                        (None, Some(f)) => f,
                        (e, _) => {
                            ui.label(
                                RichText::new(e.as_deref().unwrap_or(""))
                                    .small()
                                    .color(weak),
                            );
                            ui.end_row();
                            continue;
                        }
                    };
                    let nan = |v: Option<f64>| v.unwrap_or(f64::NAN);
                    let short = |v: Option<f64>| format!("{:.4}", nan(v));
                    ui.monospace(format!("{:.4e}", nan(fit.merit)));
                    if with_efl {
                        ui.monospace(format!("{:.4e}", nan(fit.image_merit)));
                    }
                    ui.monospace(short(fit.efl));
                    ui.monospace(short(fit.total_track));
                    for k in 0..nvars {
                        ui.monospace(short(fit.vars.get(k).and_then(|v| v.x)));
                    }
                    ui.end_row();
                }
            });
            lensbench_gui_kit::widgets::scroll_gap(ui);
        });
    if ui
        .add_enabled(p.undo.is_some(), egui::Button::new(tr("Undo use")))
        .clicked()
    {
        acts.push(Action::Undo);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 設定の欄に書く（GUI で打つのと同じ文字）
    fn put(p: &mut SwapPanel, kv: &[(&str, &str)]) {
        for (k, v) in kv {
            p.set.insert(k.to_string(), v.to_string());
        }
    }
    use crate::combo::Block;
    use lensbench_design::swap::SwapResult;
    use lensbench_docedit::elem::prelude::*;

    /// 差し替え探索の 1 組（足りない鍵は既定で埋める）
    fn swap_row(mut v: Value) -> SwapResult {
        for (k, d) in [
            ("i", json!(0)),
            ("stop", json!("")),
            ("iterations", json!(0)),
        ] {
            v[k] = d;
        }
        serde_json::from_value(v).unwrap()
    }

    fn cat(v: &str, q: &str) -> Block {
        Block::new_catalog(v, q)
    }

    #[test]
    fn spec_round_trip() {
        let mut p = SwapPanel::default();
        p.slots.push(SlotRow {
            block: "A".into(),
            vendor: "LB".into(),
            efl: ["50.5".into(), "".into()],
            dia: ["".into(), "25.4".into()],
            flip: true,
            parts: "LB:LA1131, LB : LA1433".into(),
            ..Default::default()
        });
        // 2 枚組の所（別の品も）
        p.slots.push(SlotRow {
            block: "B".into(),
            pair: true,
            mixed: true,
            gap: "2".into(),
            gap_range: ["0".into(), "8".into()],
            ..Default::default()
        });
        p.vars.push(VarRow {
            name: "d1.t".into(),
            lo: "0.5".into(),
            hi: "20".into(),
        });
        p.vars.push(VarRow {
            name: "G2.shift".into(),
            ..Default::default()
        });
        put(&mut p, &[("efl", "100")]);
        assert!(p.spec().unwrap().get("prescreen").is_none());
        put(&mut p, &[("prescreen", "true"), ("prescreen.keep", "500")]);
        let s = p.spec().unwrap();
        assert_eq!(s["prescreen"], json!({"keep": 500}));
        assert_eq!(s["vars"], json!(["d1.t=0.5:20", "G2.shift"]));
        assert_eq!(s["slots"][0]["filter"]["efl"], json!([50.5, null]));
        assert!(s["slots"][0].get("pair").is_none());
        assert_eq!(
            s["slots"][1]["pair"],
            json!({"same": false, "gap": 2.0, "gap_range": [0.0, 8.0]})
        );
        assert_eq!(s["efl"], json!(100.0));
        // 保存するファイル（先頭に $schema）を読み戻しても同じ。$schema は計算の設定に入れない
        let saved = lensbench_project::schema::pretty_with_schema(&s, "swap");
        let file: Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(
            file["$schema"],
            lensbench_project::schema::url("swap").as_str()
        );
        let mut q = SwapPanel::default();
        q.set_spec(&file).unwrap();
        assert_eq!(q.spec().unwrap(), s);
        assert_eq!(
            s["slots"][0]["parts"],
            json!([{"vendor": "LB", "part": "LA1131"}, {"vendor": "LB", "part": "LA1433"}])
        );
        let mut q = SwapPanel::default();
        q.set_spec(&s).unwrap();
        assert_eq!(q.slots[0].parts, "LB:LA1131, LB:LA1433");
        q.slots[0].parts = p.slots[0].parts.clone();
        assert_eq!(q.slots, p.slots);
        assert_eq!(q.vars, p.vars);
        assert_eq!(q.spec().unwrap(), p.spec().unwrap());
        assert!(q.set_spec(&json!({"bad": 1})).is_err());
        // 型番の欄の誤り
        let mut r = SwapPanel::default();
        r.slots.push(SlotRow {
            block: "A".into(),
            parts: "LA1131".into(),
            ..Default::default()
        });
        assert!(r.spec().is_err());
    }

    /// ビーム探索・近軸の前ふるいの設定も保存して読み戻せる（spec の beam・paraxial）
    #[test]
    fn spec_beam_and_paraxial() {
        let mut p = SwapPanel::default();
        let s = p.spec().unwrap();
        assert!(s.get("beam").is_none() && s.get("paraxial").is_none());
        put(
            &mut p,
            &[("beam", "true"), ("beam.width", "8"), ("paraxial", "true")],
        );
        let s = p.spec().unwrap();
        assert_eq!(s["beam"], json!({"width": 8}));
        assert_eq!(s["paraxial"], json!({}));
        put(&mut p, &[("paraxial.efl_tol", "0.5")]);
        let s = p.spec().unwrap();
        assert_eq!(s["paraxial"], json!({"efl_tol": 0.5}));
        // 設定の型（CLI の --spec と同じ）で読める
        let d = serde_json::from_value::<lensbench_design::swap::SwapSpec>(s.clone()).unwrap();
        assert_eq!(d.beam.map(|b| (b.width, b.passes)), Some((8, 2)));
        let mut q = SwapPanel::default();
        q.set_spec(&s).unwrap();
        assert_eq!(q.set, p.set);
        assert_eq!(q.spec().unwrap(), s);
    }

    /// Hammer の設定も保存して読み戻せる（spec の hammer）。粗いふるい・ビーム探索・Hammer は入れたらほかを切る
    #[test]
    fn spec_hammer() {
        let mut p = SwapPanel::default();
        assert!(p.spec().unwrap().get("hammer").is_none());
        put(
            &mut p,
            &[
                ("hammer", "true"),
                ("hammer.rounds", "0"),
                ("hammer.seconds", "60"),
                ("hammer.seed", "4"),
            ],
        );
        let s = p.spec().unwrap();
        assert_eq!(
            s["hammer"],
            json!({"rounds": 0, "seconds": 60.0, "seed": 4})
        );
        let d = serde_json::from_value::<lensbench_design::swap::SwapSpec>(s.clone()).unwrap();
        let h = d.hammer.unwrap();
        assert_eq!((h.rounds, h.seconds, h.batch, h.seed), (0, 60.0, 16, 4));
        let mut q = SwapPanel::default();
        q.set_spec(&s).unwrap();
        assert_eq!(q.spec().unwrap(), s);
        let before = p.set.clone();
        put(&mut p, &[("beam", "true")]);
        fields::DESC.exclusive(&before, &mut p.set, &fields::METHODS);
        assert!(fields::DESC.on(&p.set, "beam") && !fields::DESC.on(&p.set, "hammer"));
    }

    /// 欄の下限は設定の型のスキーマから（リング数・反復・組の上限・ビームの幅は 1 以上）。大きな乱数の種は丸めない
    #[test]
    fn bounds_and_big_seed() {
        for k in [
            "rings",
            "iters",
            "max_count",
            "prescreen.rings",
            "beam.width",
            "hammer.batch",
        ] {
            let s = fields::DESC.specs().iter().find(|s| s.name == k).unwrap();
            assert_eq!(s.min, Some(1.0), "{k}");
        }
        let mut p = SwapPanel::default();
        put(&mut p, &[("rings", "0")]);
        assert!(p.spec().is_err());
        let mut p = SwapPanel::default();
        put(
            &mut p,
            &[("hammer", "true"), ("hammer.seed", "9007199254740993")],
        );
        assert_eq!(
            p.spec().unwrap()["hammer"]["seed"],
            json!(9007199254740993u64)
        );
    }

    #[test]
    fn spec_terms_starts_states() {
        let v = json!({
            "slots": [], "vars": ["d1.t=0:"], "merit": "spot", "reference": "centroid",
            "rings": 3, "iters": 30, "max_count": 100000,
            "terms": [{"type": "paraxial", "q": "efl", "min": 351.0}],
            "starts": [{"d1.t": 10.0, "d2.t": 5.0}, {"d1.t": 20.0}],
            "states": ["wide", "tele"], "state_vars": ["G2.shift"],
            "clear_aperture": true, "jac": "auto",
        });
        let mut p = SwapPanel::default();
        p.set_spec(&v).unwrap();
        assert_eq!(p.starts.len(), 2);
        assert_eq!(p.starts[0]["d2.t"], 5.0);
        assert_eq!(p.state_vars[0].name, "G2.shift");
        // 既定と同じ値（merit・reference・rings・iters・max_count）は書かない
        let mut w = v.clone();
        for k in ["merit", "reference", "rings", "iters", "max_count"] {
            w.as_object_mut().unwrap().remove(k);
        }
        assert_eq!(p.spec().unwrap(), w);
        // 出発点の表の列: 変数、状態ごとの変数、どちらでもない名前（d2.t は変数でない）
        assert_eq!(
            starts::columns(&p),
            [
                ("d1.t".into(), true),
                ("G2.shift".into(), true),
                ("d2.t".into(), false)
            ]
        );
        // 状態を選ばなければ state_vars は送らず、表の列にも出さない
        p.states.clear();
        assert!(p.spec().unwrap().get("state_vars").is_none());
        assert!(!starts::columns(&p).iter().any(|c| c.0 == "G2.shift"));
        // 範囲つき・オブジェクトの形の状態ごとの変数も読む
        p.set_spec(&json!({"states": ["a"], "state_vars": [{"name": "G2.shift", "min": -1}]}))
            .unwrap();
        assert_eq!(
            (p.state_vars[0].lo.as_str(), p.state_vars[0].hi.as_str()),
            ("-1", "")
        );
        assert_eq!(p.spec().unwrap()["state_vars"], json!(["G2.shift=-1:"]));
        // 出発点の値が数でなければ読めない
        assert!(p.set_spec(&json!({"starts": [{"d1.t": "x"}]})).is_err());
    }

    /// 前の絞り（間隔 5）と要素 picks（id・後の空気 5）の文書
    fn elems_doc(picks: &[(&str, Block)]) -> lensbench_project::Project {
        let mut blocks = vec![
            json!({"type": "stop", "semi": 2.5}),
            json!({"type": "air", "t": 5.0}),
        ];
        for (id, p) in picks {
            blocks.push(p.block(id));
            blocks.push(json!({"type": "air", "t": 5.0}));
        }
        crate::combo::test_doc(json!({"type": "epd", "value": 5.0}), blocks)
    }

    /// 行 row を文書の操作で入れた文書
    fn put_row(
        t: &lensbench_project::Project,
        row: &SwapResult,
    ) -> Result<lensbench_project::Project, String> {
        insert_row_ops(t, row)
            .expect("the document has ids to point at")
            .and_then(|ops| lensbench_project::doc_ops::apply(t, &ops))
    }

    /// 文書の行 k の要素と後の空気
    fn elem_at(q: &lensbench_project::Project, k: usize) -> (Block, Option<f64>) {
        let rows = lensbench_docedit::doc_view::DocView::build(q, None, &Default::default());
        let id = &rows.ids()[k];
        (
            lensbench_docedit::doc_edit::pick_in(q, id).unwrap(),
            rows.air(k),
        )
    }

    #[test]
    fn combo_ids_and_insert() {
        let c = elems_doc(&[
            ("PCX-100", cat("LB", "PCX-100")),
            ("ACH-45", cat("LB", "ACH-45")),
        ]);
        let (p, cands) = doc_project(&c);
        let airs: Vec<&str> = p["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|b| b["type"] == "air")
            .map(|b| b["id"].as_str().unwrap())
            .collect();
        assert_eq!(airs, ["d0", "d1", "d2"]);
        assert_eq!(cands.blocks.len(), 2);
        assert_eq!(cands.gaps.last().unwrap().0, "d2");
        let row = swap_row(json!({
            "lenses": [{"block": "ACH-45", "vendor": "LB", "part": "BCX-50", "reversed": true}],
            "vars": [{"name": "d1.t", "param": "", "x": 7.5}, {"name": "d2.t", "param": "", "x": 40.0}],
        }));
        let d = put_row(&c, &row).unwrap();
        let (b, air) = elem_at(&d, 1);
        assert_eq!(b.part_no(), "BCX-50");
        assert!(b.reversed());
        assert_eq!(air, Some(40.0));
        assert_eq!(elem_at(&d, 0).1, Some(7.5));
        // 入れられない変数なら入れない
        let bad =
            swap_row(json!({"lenses": [], "vars": [{"name": "G2.shift", "param": "", "x": 1.0}]}));
        assert!(put_row(&c, &bad).is_err());
        // .zmx の玉・ユーザーカタログの項目からの差し替えは、前のファイルを持ち越さずカタログの玉のブロックに
        let mut z = Block::new_zmx_lens("a.zmx", 2);
        z.set_stop_front(true);
        z.set_decenter([0.5, 0.0]);
        z.set_tilt([1.0, 0.0, 0.0]);
        z.set_on(false);
        z.set_off_air(true);
        let mut c = elems_doc(&[("Z1", z), ("ACH-45", cat("LB", "ACH-45"))]);
        let mut v = serde_json::to_value(&c).unwrap();
        v["blocks"][3]["t"] = json!(3.0);
        c = serde_json::from_value(v).unwrap();
        let row = swap_row(json!({
            "lenses": [{"block": "Z1", "vendor": "LB", "part": "BCX-50", "reversed": false}],
            "vars": [],
        }));
        let d = put_row(&c, &row).unwrap();
        let (p, air) = elem_at(&d, 0);
        assert_eq!(
            (p.kind(), p.user_file(), air),
            (ElemKind::Catalog, "", Some(3.0))
        );
        assert!(p.stop_front());
        assert_eq!((p.decenter(), p.tilt()), ([0.5, 0.0], [1.0, 0.0, 0.0]));
        assert!(!p.on() && p.off_air());
        let b = p.block("x");
        assert_eq!(
            b["source"],
            json!({"catalog": {"vendor": "LB", "part": "BCX-50"}})
        );
    }

    #[test]
    fn combo_stop_element_counts() {
        // 要素の絞りがあっても d1 は 1 つ目の要素の後、d3 は像面の前
        let ids = ["PCX-100", "S1", "ACH-45"];
        let c = elems_doc(&[
            (ids[0], cat("LB", "PCX-100")),
            (ids[1], Block::new(ElemKind::Stop)),
            (ids[2], cat("LB", "ACH-45")),
        ]);
        let (p, cands) = doc_project(&c);
        let bs = p["blocks"].as_array().unwrap();
        for k in 1..=3 {
            assert_eq!(bs[2 + 2 * k - 1]["type"], "air");
            assert_eq!(bs[2 + 2 * k - 1]["id"], json!(format!("d{k}")));
            assert_eq!(bs[2 + 2 * k - 2]["id"], json!(ids[k - 1]));
        }
        let last = cands.gaps.last().unwrap();
        assert_eq!(last.0, "d3");
        assert!(last.1.contains(ids[2]), "{}", last.1);
        let row =
            swap_row(json!({"lenses": [], "vars": [{"name": "d2.t", "param": "", "x": 4.0}]}));
        let d = put_row(&c, &row).unwrap();
        assert_eq!(elem_at(&d, 1).1, Some(4.0));
    }

    #[test]
    fn insert_into_group() {
        // 群の中の玉の差し替えも入る（文書の操作でも入れ子の玉を探す）
        let c = elems_doc(&[
            ("PCX-100", cat("LB", "PCX-100")),
            ("ACH-45", cat("LB", "ACH-45")),
            ("PCX-50", cat("LB", "PCX-50")),
        ]);
        let mut v = serde_json::to_value(&c).unwrap();
        let bl = v["blocks"].as_array().unwrap().clone();
        v["blocks"] = json!([bl[0], bl[1], bl[2], bl[3],
            {"type": "group", "id": "G1", "blocks": [bl[4], bl[5], bl[6]]}, bl[7]]);
        let c: lensbench_project::Project = serde_json::from_value(v).unwrap();
        let row = swap_row(json!({
            "lenses": [{"block": "ACH-45", "vendor": "LB", "part": "BCX-50", "reversed": true}],
            "vars": [],
        }));
        let d = put_row(&c, &row).unwrap();
        assert_eq!(elem_at(&d, 1).0.part_no(), "BCX-50");
    }

    #[test]
    fn swap_var_sheet_round_trip() {
        let mut vars = vec![VarRow {
            name: "air1.t".into(),
            lo: "0".into(),
            hi: "12.5".into(),
        }];
        lensbench_gui_kit::widgets::sheet::round_trip_check(&VarSheet {
            vars: &mut vars,
            names: Vec::new(),
            lo0: "0",
        })
        .unwrap();
    }
}
