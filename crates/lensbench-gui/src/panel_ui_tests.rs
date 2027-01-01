//! 実行の設定の欄と表（変数・差し替えの玉と出発点）を egui_kittest で回し、AccessKit の木（ボタン・欄の文言）で探して
//! 押す。押した後の設定を確かめる（serve は呼ばない。回す・止めるは `app/ui_tests/flows/runs.rs`）

use std::rc::Rc;

use egui_kittest::kittest::{by, NodeT as _, Queryable};
use egui_kittest::Harness;

use crate::i18n;
use crate::optim_panel as op;
use lensbench_gui_base::i18n::Lang;
use lensbench_gui_model::run_set::names::Sys;
use lensbench_gui_model::run_set::{
    opt::OptSet,
    swap::{SwapSet, VarRow},
};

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
        units: vec!["L1".into(), "L2, R".into()],
        waves: 1,
        ..Default::default()
    })
}

/// 最適化の設定と変数の表
fn optim(p: OptSet) -> Harness<'static, OptSet> {
    let s = sys();
    let mut sheet = Default::default();
    let mut h = Harness::builder()
        // 試験の機械には日本語のフォント（▲ ↑ などを持つ）が無いことがある。egui 0.37 の kittest は既定で欠けた字に panic する
        .allow_missing_glyphs()
        .with_size(egui::vec2(900.0, 1400.0))
        .build_ui_state(
            move |ui, p: &mut OptSet| {
                let c = lensbench_gui_model::run_set::opt::sheets::Cands {
                    combo: false,
                    sys: s.clone(),
                    rows: &[],
                    ld_units: &[],
                };
                op::settings(ui, p);
                op::vars_ui(ui, p, &mut sheet, &c, None, |_| {});
            },
            p,
        );
    h.run_steps(4);
    h
}

fn is_disabled<S>(h: &Harness<'_, S>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// 名前の欄に打って「Add」で変数が増え、回す設定にその変数が入る
#[test]
fn optim_add_variable() {
    let _g = serial();
    let mut h = optim(OptSet::new());
    let edit = h.get(
        by().role(egui::accesskit::Role::TextInput)
            .label("7.t, lens2.tx, …"),
    );
    edit.focus();
    edit.type_text("3.t");
    h.run_steps(4);
    h.get_by_label("Add").click_accesskit();
    h.run_steps(4);
    assert_eq!(h.state().vars.len(), 1);
    assert_eq!(h.state().vars[0].name, "3.t");
    assert_eq!(h.state().params().unwrap()["vars"][0]["name"], "3.t");
    // 例のとおりコンマで並べると、1 つずつの行に（もうある物は足さない）
    let edit = h.get(
        by().role(egui::accesskit::Role::TextInput)
            .label("7.t, lens2.tx, …"),
    );
    edit.focus();
    edit.type_text("3.t, 4.t, 5.t");
    h.run_steps(4);
    h.get_by_label("Add").click_accesskit();
    h.run_steps(4);
    let names: Vec<_> = h.state().vars.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["3.t", "4.t", "5.t"]);
    // コンマの入った玉の名前は、1 つの行のまま
    let edit = h.get(
        by().role(egui::accesskit::Role::TextInput)
            .label("7.t, lens2.tx, …"),
    );
    edit.focus();
    edit.type_text("L2, R.tx, 2.t");
    h.run_steps(4);
    h.get_by_label("Add").click_accesskit();
    h.run_steps(4);
    let names: Vec<_> = h.state().vars.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names[3..], ["L2, R.tx", "2.t"]);
}

// ---------------------------------------------------------------- 差し替え

use crate::swap_panel as sp;

fn swap(p: SwapSet, blocks: &[&str]) -> Harness<'static, SwapSet> {
    swap_in(p, blocks, Vec::new(), Vec::new(), Vec::new())
}

/// 間隔 (id, 説明)・状態・変数のプロジェクトの値のある系の差し替え探索のパネル
fn swap_in(
    p: SwapSet,
    blocks: &[&str],
    gaps: Vec<(String, String)>,
    states: Vec<String>,
    base: Vec<(String, f64)>,
) -> Harness<'static, SwapSet> {
    let s = sys();
    let mut sheets = sp::SwapSheets::default();
    let blocks: Vec<(String, String)> = blocks
        .iter()
        .map(|b| (b.to_string(), format!("{b} lens")))
        .collect();
    let mut h = Harness::builder()
        // 試験の機械には日本語のフォント（▲ ↑ などを持つ）が無いことがある。egui 0.37 の kittest は既定で欠けた字に panic する
        .allow_missing_glyphs()
        .with_size(egui::vec2(900.0, 2000.0))
        .build_ui_state(
            move |ui, p: &mut SwapSet| {
                let c = lensbench_gui_model::run_set::swap::doc::Cands {
                    blocks: blocks.clone(),
                    gaps: gaps.clone(),
                    states: states.clone(),
                    sys: s.clone(),
                    base: base.clone(),
                };
                sp::settings(ui, p);
                sp::tables(ui, p, &mut sheets, &c);
            },
            p,
        );
    h.run_steps(4);
    h
}

/// 「Add lens」で玉が入り、回す設定になる
#[test]
fn swap_add_lens() {
    let _g = serial();
    let mut h = swap(SwapSet::default(), &["L1", "L2"]);
    assert!(!h.state().has_slots());
    h.get_by_label("Add lens").click_accesskit();
    h.run_steps(4);
    assert!(h.state().has_slots());
    assert_eq!(h.state().spec().unwrap()["slots"][0]["block"], "L1");
}

/// 玉を全部入れたら「Add lens」は押せない（同じ玉を 2 度入れない）
#[test]
fn swap_add_lens_until_full() {
    let _g = serial();
    let mut h = swap(SwapSet::default(), &["L1", "L2"]);
    for _ in 0..2 {
        h.get_by_label("Add lens").click_accesskit();
        h.run_steps(4);
    }
    let names: Vec<&str> = h.state().slots.iter().map(|s| s.block.as_str()).collect();
    assert_eq!(names, ["L1", "L2"]);
    assert!(is_disabled(&h, "Add lens"));
}

/// 出発点の表: 「Add project values」で変数のプロジェクトの値の行を足す。状態ごとの変数は補完の欄から足し、
/// 表の列に加わる。変数でない名前の列は表の下に出し、ボタンで消せる
#[test]
fn swap_starts_table_and_state_vars() {
    let _g = serial();
    let mut p = SwapSet::default();
    p.vars.push(VarRow {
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
    assert!(h.state().starts[0].is_empty());
    h.get_by_label("Add project values").click_accesskit();
    h.run_steps(4);
    assert_eq!(h.state().starts[1].get("d1.t"), Some(&5.0));
    h.get_by_label("Add per-state variable").click_accesskit();
    h.run_steps(4);
    assert_eq!(h.state().state_vars[0].name, "L1.shift");
    assert!(h.state().new_state_var.is_empty());
    // 下限は付けない（群の移動は負にもなる）
    assert_eq!(h.state().state_vars[0].lo, "");
    let s = h.state().spec().unwrap();
    assert_eq!(s["state_vars"], serde_json::json!(["L1.shift"]));
    assert_eq!(s["starts"], serde_json::json!([{}, {"d1.t": 5.0}]));
}
