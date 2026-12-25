//! 最適化の表（変数・評価関数の項）と変数の今の値

use lensbench_gui_model::run_set::names::Sys;
use lensbench_gui_model::run_set::opt::sheets::{
    par_cols, summary, var_value, TermSheet, VarSheet,
};
use lensbench_gui_model::run_set::opt::{term_json, term_rows, TermRow, VarRow};
use serde_json::json;

/// 変数の行に面の値（t・r・c・k）の今の値を出す
#[test]
fn gux21_var_value_reads_surface_rows() {
    let row = |r: f64, t: f64| lensbench_gui_model::lens_data::Row {
        r,
        t,
        k: -1.0,
        ..Default::default()
    };
    let rows = vec![row(f64::INFINITY, 0.0), row(50.0, 4.0)];
    assert_eq!(var_value(&rows, "1.t"), Some(4.0));
    assert_eq!(var_value(&rows, " 1.r"), Some(50.0));
    assert_eq!(var_value(&rows, "1.c"), Some(0.02));
    assert_eq!(var_value(&rows, "1.k"), Some(-1.0));
    assert_eq!(var_value(&rows, "0.r"), Some(f64::INFINITY));
    assert_eq!(var_value(&rows, "0.c"), Some(0.0));
    assert_eq!(var_value(&rows, "5.t"), None);
    assert_eq!(var_value(&rows, "G1.shift"), None);
}

/// コメントの行: JSON は type と text だけ、要約は文
#[test]
fn comment_rows() {
    let mut c = TermRow::new("comment");
    c.set("text", "image quality");
    assert_eq!(
        term_json(&c).unwrap(),
        json!({"type": "comment", "text": "image quality"})
    );
    assert_eq!(summary(&c), "image quality");
    let back = term_rows(&json!([{"type": "comment", "text": "x"}])).unwrap();
    assert_eq!(back[0].get("text"), "x");
    let mut q = TermRow::new("paraxial");
    q.set("target", "50");
    // target は要約に入れず、畳んでも列で出す
    assert_eq!(summary(&q), "q efl");
    {
        use lensbench_gui_base::sheet::Sheet;
        let mut terms = vec![q.clone()];
        let mut sh = TermSheet {
            terms: &mut terms,
            sys: &Default::default(),
            new_ty: "",
            npar: par_cols(),
            vals: None,
            fold: true,
        };
        assert_eq!(sh.cols(), 5);
        assert_eq!(sh.header(2, None), "target");
        assert_eq!(sh.cell(0, 2).text, "50");
        sh.set(0, 2, "60").unwrap();
        assert!(sh.set(0, 2, "x").is_err());
        assert_eq!(sh.terms[0].get("target"), "60");
        // 最後の空の行にタイプを書くとその項を足す
        sh.add_row("ray").unwrap();
        assert!(sh.add_row("nope").is_err());
        assert_eq!(sh.terms.len(), 2);
        assert_eq!(sh.terms[1].ty, "ray");
    }
}

#[test]
fn var_and_term_sheets_round_trip() {
    let mut vars = vec![
        VarRow {
            name: "3.t".into(),
            lo: "0.5".into(),
            ..Default::default()
        },
        VarRow {
            name: "5.r".into(),
            hi: "1e3".into(),
            configs: "1, 2".into(),
            ..Default::default()
        },
    ];
    let sys = Sys::default();
    lensbench_gui_base::sheet::round_trip_check(&VarSheet {
        vars: &mut vars,
        rows: &[],
        sys: &sys,
        names: Vec::new(),
        multi: true,
    })
    .unwrap();
    let mut q = TermRow::new("paraxial");
    q.set("target", "50.25");
    let mut terms = vec![q, TermRow::new("ray")];
    for fold in [false, true] {
        lensbench_gui_base::sheet::round_trip_check(&TermSheet {
            terms: &mut terms,
            sys: &Default::default(),
            new_ty: "",
            npar: par_cols(),
            vals: None,
            fold,
        })
        .unwrap();
    }
}

/// 足した Zernike の項には種類が書いてある（係数のカードは standard で始まり、同じ番号でも値が違う）
#[test]
fn zernike_term_shows_its_kind() {
    let t = TermRow::new("zernike");
    assert_eq!(t.get("kind"), "fringe");
    assert!(summary(&t).contains("fringe"), "{}", summary(&t));
}
