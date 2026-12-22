//! 「実行」のパネルの上の段（回す・止める・保存）と設定の欄を egui_kittest で回し、AccessKit の木（ボタン・欄の
//! 文言）で探して押す。返る操作（[`RunAct`]）と、押した後の設定を確かめる（serve は呼ばない）

use std::rc::Rc;

use egui_kittest::kittest::{by, NodeT as _, Queryable};
use egui_kittest::Harness;
use serde_json::Value;

use crate::i18n;
use crate::optim_panel as op;
use crate::param_pick::Sys;
use crate::run_data::RunAct;
use crate::tol_panel as tp;
use lensbench_docedit::runs::RunKind;
use lensbench_gui_base::i18n::Lang;

/// 言語はプロセスで 1 つなので、App の画面の試験と重ねない
fn serial() -> std::sync::MutexGuard<'static, ()> {
    let g = crate::serve_lock();
    i18n::set(Lang::En);
    g
}

fn sys() -> Rc<Sys> {
    Rc::new(Sys {
        surfs: vec![
            ("STANDARD".into(), String::new(), false),
            ("STANDARD".into(), String::new(), false),
            ("STANDARD".into(), String::new(), false),
            ("STANDARD".into(), String::new(), false),
        ],
        units: vec!["L1".into()],
        waves: 1,
        ..Default::default()
    })
}

/// パネルと、これまでに返した操作
struct St<P> {
    p: P,
    acts: Vec<RunAct>,
    running: bool,
}

/// 種類 k の上の段。ready は回せる設定か
fn head(
    ui: &mut egui::Ui,
    st: &mut Vec<RunAct>,
    k: RunKind,
    ready: Result<Value, String>,
    on: bool,
) {
    let mut kind = k;
    let ready = ready.as_ref().map(|_| ()).map_err(String::as_str);
    st.extend(crate::app::run_head(ui, &mut kind, ready, on));
    assert_eq!(kind, k);
}

const RUN: &str = "▶ Run (F9)";

fn optim(p: op::OptPanel, running: bool) -> Harness<'static, St<op::OptPanel>> {
    let s = sys();
    let mut h = Harness::builder()
        // 試験の機械には日本語のフォント（▲ ↑ などを持つ）が無いことがある。egui 0.37 の kittest は既定で欠けた字に panic する
        .allow_missing_glyphs()
        .with_size(egui::vec2(900.0, 1400.0))
        .build_ui_state(
            move |ui, st: &mut St<op::OptPanel>| {
                let c = op::Cands {
                    units: vec!["L1".into()],
                    combo: false,
                    sys: s.clone(),
                    rows: &[],
                };
                let ready = if op::has_vars(&st.p) {
                    st.p.params()
                } else {
                    Err("no variables".into())
                };
                head(ui, &mut st.acts, RunKind::Optimize, ready, st.running);
                op::settings(ui, &mut st.p, &c, None);
            },
            St {
                p,
                acts: Vec::new(),
                running,
            },
        );
    // 走っている間は spinner が描き直しを頼み続けるので、決まった数だけ回す
    h.run_steps(4);
    h
}

fn tol(p: tp::TolPanel, running: bool) -> Harness<'static, St<tp::TolPanel>> {
    let s = sys();
    let mut h = Harness::builder()
        // 試験の機械には日本語のフォント（▲ ↑ などを持つ）が無いことがある。egui 0.37 の kittest は既定で欠けた字に panic する
        .allow_missing_glyphs()
        .with_size(egui::vec2(900.0, 2000.0))
        .build_ui_state(
            move |ui, st: &mut St<tp::TolPanel>| {
                let c = op::Cands {
                    units: vec!["L1".into()],
                    combo: false,
                    sys: s.clone(),
                    rows: &[],
                };
                let ready = st.p.spec();
                head(ui, &mut st.acts, RunKind::Tolerance, ready, st.running);
                tp::settings(ui, &mut st.p, &c);
            },
            St {
                p,
                acts: Vec::new(),
                running,
            },
        );
    // 走っている間は spinner が描き直しを頼み続けるので、決まった数だけ回す
    h.run_steps(4);
    h
}

fn is_disabled<S>(h: &Harness<'_, S>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// 変数が無い間は回せず、理由が出る
#[test]
fn optim_needs_a_variable() {
    let _g = serial();
    let h = optim(op::OptPanel::new(), false);
    assert!(is_disabled(&h, RUN));
    h.get_by_label("⚠ no variables");
}

/// 名前の欄に打って「Add」で変数が増え、回すと Start が返る（設定にその変数が入る）
#[test]
fn optim_add_variable_and_run() {
    let _g = serial();
    let mut h = optim(op::OptPanel::new(), false);
    let edit = h.get(
        by().role(egui::accesskit::Role::TextInput)
            .label("7.t, lens2.tx, …"),
    );
    edit.focus();
    edit.type_text("3.t");
    h.run_steps(4);
    h.get_by_label("Add").click_accesskit();
    h.run_steps(4);
    assert_eq!(h.state().p.vars.len(), 1);
    assert_eq!(h.state().p.vars[0].name, "3.t");
    assert!(!is_disabled(&h, RUN));
    h.get_by_label(RUN).click_accesskit();
    h.run_steps(4);
    assert_eq!(h.state().acts, [RunAct::Start(RunKind::Optimize)]);
    assert_eq!(h.state().p.params().unwrap()["vars"][0]["name"], "3.t");
}

/// 走っている間は「Stop」だけが出て、押すと Stop が返る
#[test]
fn optim_stop_while_running() {
    let _g = serial();
    let mut h = optim(op::OptPanel::new(), true);
    assert!(h.query_by_label(RUN).is_none());
    h.get_by_label("■ Stop (F9)").click_accesskit();
    h.run_steps(4);
    assert_eq!(h.state().acts, [RunAct::Stop(RunKind::Optimize)]);
}

/// 既定の公差は欄の誤りが無く、そのまま回せる
#[test]
fn tol_run_returns_spec() {
    let _g = serial();
    let mut h = tol(tp::TolPanel::default(), false);
    assert!(!is_disabled(&h, RUN));
    h.get_by_label(RUN).click_accesskit();
    h.run_steps(4);
    assert_eq!(h.state().acts, [RunAct::Start(RunKind::Tolerance)]);
    assert_eq!(h.state().p.spec().unwrap()["merit"], "wavefront");
}

/// 欄に誤りがあると回せず、理由が出る
#[test]
fn tol_invalid_field_disables_run() {
    let _g = serial();
    let p = tp::TolPanel {
        set: [("percentiles".to_string(), "abc".to_string())].into(),
        ..Default::default()
    };
    let err = p.spec().expect_err("百分位の誤り");
    let h = tol(p, false);
    assert!(is_disabled(&h, RUN));
    h.get_by_label(&format!("⚠ {err}"));
}

/// 「Save settings…」は保存を頼み、走っている間は押せない
#[test]
fn tol_save_and_running() {
    let _g = serial();
    let mut h = tol(tp::TolPanel::default(), false);
    h.get_by_label("Save settings…").click_accesskit();
    h.run_steps(4);
    assert_eq!(h.state().acts, [RunAct::Save(RunKind::Tolerance)]);
    let mut h = tol(tp::TolPanel::default(), true);
    assert!(is_disabled(&h, "Save settings…"));
    h.get_by_label("■ Stop (F9)").click_accesskit();
    h.run_steps(4);
    assert_eq!(h.state().acts, [RunAct::Stop(RunKind::Tolerance)]);
}

// ---------------------------------------------------------------- 差し替え

use crate::swap_panel as sp;

fn swap(p: sp::SwapPanel, blocks: &[&str]) -> Harness<'static, St<sp::SwapPanel>> {
    swap_in(p, blocks, Vec::new(), Vec::new(), Vec::new())
}

/// 間隔 (id, 説明)・状態・変数のプロジェクトの値のある系の差し替え探索のパネル
fn swap_in(
    p: sp::SwapPanel,
    blocks: &[&str],
    gaps: Vec<(String, String)>,
    states: Vec<String>,
    base: Vec<(String, f64)>,
) -> Harness<'static, St<sp::SwapPanel>> {
    let s = sys();
    let running = false;
    let blocks: Vec<(String, String)> = blocks
        .iter()
        .map(|b| (b.to_string(), format!("{b} lens")))
        .collect();
    let mut h = Harness::builder()
        // 試験の機械には日本語のフォント（▲ ↑ などを持つ）が無いことがある。egui 0.37 の kittest は既定で欠けた字に panic する
        .allow_missing_glyphs()
        .with_size(egui::vec2(900.0, 2000.0))
        .build_ui_state(
            move |ui, st: &mut St<sp::SwapPanel>| {
                let c = sp::Cands {
                    blocks: blocks.clone(),
                    gaps: gaps.clone(),
                    states: states.clone(),
                    sys: s.clone(),
                    base: base.clone(),
                };
                let ready = if sp::has_slots(&st.p) {
                    st.p.spec()
                } else {
                    Err("no lens".into())
                };
                head(ui, &mut st.acts, RunKind::Swap, ready, st.running);
                sp::settings(ui, &mut st.p, &c);
            },
            St {
                p,
                acts: Vec::new(),
                running,
            },
        );
    h.run_steps(4);
    h
}

/// 玉が無い間は回す・数えるを押せず、「Add lens」で玉が入ると押せる
#[test]
fn swap_add_lens_then_run_and_count() {
    let _g = serial();
    let mut h = swap(sp::SwapPanel::default(), &["L1", "L2"]);
    assert!(is_disabled(&h, RUN));
    assert!(is_disabled(&h, "Count sets"));
    h.get_by_label("Add lens").click_accesskit();
    h.run_steps(4);
    assert_eq!(h.state().p.slots.len(), 1);
    assert_eq!(h.state().p.slots[0].block, "L1");
    assert!(!is_disabled(&h, RUN));
    h.get_by_label("Count sets").click_accesskit();
    h.run_steps(4);
    h.get_by_label(RUN).click_accesskit();
    h.run_steps(4);
    assert_eq!(
        h.state().acts,
        [RunAct::Count, RunAct::Start(RunKind::Swap)]
    );
    assert_eq!(h.state().p.spec().unwrap()["slots"][0]["block"], "L1");
}

/// 玉を全部入れたら「Add lens」は押せない（同じ玉を 2 度入れない）
#[test]
fn swap_add_lens_until_full() {
    let _g = serial();
    let mut h = swap(sp::SwapPanel::default(), &["L1", "L2"]);
    for _ in 0..2 {
        h.get_by_label("Add lens").click_accesskit();
        h.run_steps(4);
    }
    let names: Vec<&str> = h.state().p.slots.iter().map(|s| s.block.as_str()).collect();
    assert_eq!(names, ["L1", "L2"]);
    assert!(is_disabled(&h, "Add lens"));
}

/// 出発点の表: 「Add project values」で変数のプロジェクトの値の行を足す。状態ごとの変数は補完の欄から足し、
/// 表の列に加わる。変数でない名前の列は表の下に出し、ボタンで消せる
#[test]
fn swap_starts_table_and_state_vars() {
    let _g = serial();
    let mut p = sp::SwapPanel::default();
    p.vars.push(sp::VarRow {
        name: "d1.t".into(),
        lo: "0".into(),
        hi: String::new(),
    });
    p.states = vec!["wide".into()];
    p.new_state_var = "L1.shift".into();
    p.starts
        .push([("zz.t".to_string(), 1.0)].into_iter().collect());
    let mut h = swap_in(
        p,
        &["L1"],
        vec![("d1".into(), "after L1".into())],
        vec!["wide".into(), "tele".into()],
        vec![("d1.t".into(), 5.0)],
    );
    let warn = "Starting points have values for names that are not variables: zz.t";
    assert!(h.query_by_label_contains(warn).is_some());
    h.get_by_label("Clear the columns that are not variables")
        .click_accesskit();
    h.run_steps(4);
    assert!(h.query_by_label_contains(warn).is_none());
    assert!(h.state().p.starts[0].is_empty());
    h.get_by_label("Add project values").click_accesskit();
    h.run_steps(4);
    assert_eq!(h.state().p.starts[1].get("d1.t"), Some(&5.0));
    h.get_by_label("Add per-state variable").click_accesskit();
    h.run_steps(4);
    assert_eq!(h.state().p.state_vars[0].name, "L1.shift");
    assert!(h.state().p.new_state_var.is_empty());
    // 下限は付けない（群の移動は負にもなる）
    assert_eq!(h.state().p.state_vars[0].lo, "");
    let s = h.state().p.spec().unwrap();
    assert_eq!(s["state_vars"], serde_json::json!(["L1.shift"]));
    assert_eq!(s["starts"], serde_json::json!([{}, {"d1.t": 5.0}]));
}
