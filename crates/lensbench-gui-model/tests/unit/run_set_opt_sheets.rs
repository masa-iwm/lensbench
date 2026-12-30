//! 最適化の表（変数・評価関数の項）と変数の今の値

use lensbench_gui_base::sheet::Sheet;
use lensbench_gui_model::run_set::names::Sys;
use lensbench_gui_model::run_set::opt::sheets::{
    par_cols, summary, var_value, StateList, TermSheet, VarSheet,
};
use lensbench_gui_model::run_set::opt::{term_json, term_rows, OptSet, TermRow, VarRow};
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

/// 今の値が範囲の外なら、回す前にその欄に印。要素の間隔は、ミラーの後ろでも範囲と同じ正の値で比べる
#[test]
fn the_current_value_outside_its_range_is_marked() {
    use lensbench_gui_base::sheet::Sheet;
    let row = |t: f64| lensbench_gui_model::lens_data::Row {
        t,
        ..Default::default()
    };
    let rows = vec![row(0.0), row(-28.898)];
    let sys = Sys {
        surfs: vec![
            (String::new(), String::new(), false),
            (String::new(), String::new(), true),
        ],
        airs: vec![None, Some("d1".into())],
        ..Default::default()
    };
    let var = |name: &str, lo: &str, hi: &str| VarRow {
        name: name.into(),
        lo: lo.into(),
        hi: hi.into(),
        ..Default::default()
    };
    let mut vars = vec![
        var("d1.t", "", "15"),
        var("d1.t", "0", "30"),
        var("d1.t", "", ""),
        var("1.t", "-30", "-20"),
        var("1.t", "0", ""),
    ];
    let sh = VarSheet {
        vars: &mut vars,
        rows: &rows,
        sys: &sys,
        names: Vec::new(),
        states: StateList::Names(&mut Vec::new()),
    };
    let marked: Vec<bool> = (0..5).map(|i| sh.cell(i, 1).warn).collect();
    assert_eq!(marked, [true, false, false, false, true]);
    assert!(sh.cell(0, 1).text.starts_with("28.898"));
    assert!(sh.cell(3, 1).text.starts_with("-28.898"));
    // 空欄なら 0 で止まる側の薄い字（面の番号の名前は、ミラーの後ろの値が負なので上限）
    let hints = |i: usize| [2, 3].map(|c| sh.cell(i, c).hint.to_string());
    assert_eq!(hints(2), ["0", "∞"]);
    assert_eq!(hints(3), ["−∞", "0"]);
}

/// 群の移動と合わさった間隔は、面の厚さから移動の分を引いた、その間隔だけの値で範囲と比べる（計算の側の範囲と同じ）
#[test]
fn a_gap_shared_with_a_group_shift_shows_its_own_value() {
    use lensbench_docedit::{doc_view::DocView, gui_view::GuiView};
    use lensbench_gui_base::sheet::Sheet;
    let p = lensbench_project::Project::from_json(
        &json!({
            "format": "lensbench-project", "format_version": 2,
            "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4.0},
            "blocks": [
                {"type": "surfaces", "id": "A", "surfaces": [{"radius": 50.0}]},
                {"type": "air", "id": "d1", "t": 40.0},
                {"type": "group", "id": "G2", "shift": 5.0, "blocks": [
                    {"type": "surfaces", "id": "B", "surfaces": [{"radius": -50.0}]}]},
                {"type": "air", "id": "d2", "t": 20.0},
            ]
        })
        .to_string(),
    )
    .unwrap();
    let view = DocView::build(&p, None, &GuiView::default());
    let r = &view.rows[0];
    assert_eq!((r.air.as_ref().unwrap().t, r.after), (40.0, 45.0));
    // 面: 物体・A・B・像
    let rows: Vec<_> = [0.0, 45.0, 15.0, 0.0]
        .map(|t| lensbench_gui_model::lens_data::Row {
            t,
            ..Default::default()
        })
        .into();
    let spans = vec![("A".into(), vec![[1, 1]]), ("B".into(), vec![[2, 2]])];
    let none = Vec::new();
    let built = lensbench_gui_model::lens_data::Built {
        fwd: &spans,
        back: &none,
        turned: &none,
    };
    let sys = lensbench_gui_model::run_set::doc_vars::doc_sys(&p, &view, &rows, built, &[], 1);
    let var = |name: &str, lo: &str, hi: &str| VarRow {
        name: name.into(),
        lo: lo.into(),
        hi: hi.into(),
        ..Default::default()
    };
    let mut vars = vec![
        var("d1.t", "30", "42"),
        var("d1.t", "42", "50"),
        var("d2.t", "18", ""),
    ];
    let sh = VarSheet {
        vars: &mut vars,
        rows: &rows,
        sys: &sys,
        names: Vec::new(),
        states: StateList::Names(&mut Vec::new()),
    };
    let now = |i: usize| {
        (
            sh.cell(i, 1).text.parse::<f64>().unwrap(),
            sh.cell(i, 1).warn,
        )
    };
    assert_eq!(
        [0, 1, 2].map(now),
        [(40.0, false), (40.0, true), (20.0, false)]
    );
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
            states: StateList::Names(&mut two()),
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
        states: StateList::Names(&mut two()),
    })
    .unwrap();
    let mut q = TermRow::new("paraxial");
    q.set("target", "50.25");
    let mut terms = vec![q, TermRow::new("ray")];
    for fold in [false, true] {
        lensbench_gui_base::sheet::round_trip_check(&TermSheet {
            terms: &mut terms,
            sys: &Default::default(),
            states: StateList::Names(&mut two()),
            new_ty: "",
            npar: par_cols(),
            vals: None,
            fold,
        })
        .unwrap();
    }
}

/// 足した Zernike の項には種類が書いてある（standard とは同じ番号でも値が違う）
#[test]
fn zernike_term_shows_its_kind() {
    let t = TermRow::new("zernike");
    assert_eq!(t.get("kind"), "fringe");
    assert!(summary(&t).contains("fringe"), "{}", summary(&t));
}

/// 名前が違っても同じ値を動かす 2 つの変数は、回す前に両方の行に注意が出る。別の状態だけに効く変数・別の値には出ない
#[test]
fn two_names_of_one_value_are_marked() {
    let row = |name: &str, configs: &str| VarRow {
        name: name.into(),
        configs: configs.into(),
        ..Default::default()
    };
    let sys = Sys {
        faces: vec![
            None,
            None,
            Some(("L1".into(), 0)),
            Some(("L1".into(), 1)),
            None,
        ],
        ..Default::default()
    };
    let marked = |vars: Vec<VarRow>| -> Vec<bool> {
        let mut vars = vars;
        let sh = VarSheet {
            vars: &mut vars,
            rows: &[],
            sys: &sys,
            names: Vec::new(),
            states: StateList::Names(&mut two()),
        };
        (0..sh.rows()).map(|k| sh.cell(k, 0).warn).collect()
    };
    let two = vec![row("2.r", ""), row("L1:1.r", ""), row("L1:0.radius", "")];
    assert_eq!(marked(two), [true, false, true]);
    assert_eq!(
        marked(vec![row("2.c", "1"), row("2.r", "1, 2")]),
        [true, true]
    );
    assert_eq!(
        marked(vec![row("2.r", "1"), row("2.r", "2")]),
        [false, false]
    );
    assert_eq!(marked(vec![row("", ""), row("", "")]), [false, false]);
}

fn two() -> Vec<String> {
    ["wide", "tele"].map(String::from).into()
}

/// 変数と項の「状態」は名前で見せ、名前でも並べた中の番号でも打てる。設定には番号で入る
#[test]
fn states_are_shown_and_typed_by_name() {
    let sys = Sys::default();
    let mut vars = vec![VarRow {
        name: "3.t".into(),
        configs: "2, 5".into(),
        ..Default::default()
    }];
    let mut sh = VarSheet {
        vars: &mut vars,
        rows: &[],
        sys: &sys,
        names: Vec::new(),
        states: StateList::Names(&mut two()),
    };
    assert_eq!(sh.cell(0, 4).text, "tele, 5");
    sh.set(0, 4, "tele, 1").unwrap();
    assert_eq!(sh.cell(0, 4).text, "tele, wide");
    assert!(sh.set(0, 4, "mid").is_err());
    assert_eq!(vars[0].configs, "2, 1");

    let mut terms = vec![TermRow::new("paraxial")];
    let mut sh = TermSheet {
        terms: &mut terms,
        sys: &sys,
        states: StateList::Names(&mut two()),
        new_ty: "",
        npar: par_cols(),
        vals: None,
        fold: true,
    };
    // 種類・要約・目標・ウェイト・状態
    sh.set(0, 4, "tele").unwrap();
    assert_eq!(sh.cell(0, 4).text, "tele");
    assert!(sh.set(0, 4, "wide, tele").is_err());
    assert_eq!(terms[0].config, "2");
}

/// 設定が `all` なら、文書の状態を並びの順に並べる
#[test]
fn all_lists_the_states_of_the_document() {
    let sys = Sys {
        states: two(),
        ..Default::default()
    };
    assert_eq!(sys.listed("all"), two());
    assert_eq!(sys.listed("tele"), ["tele"]);
    assert!(sys.listed("").is_empty());
}

/// 「状態」の候補は、並べていない状態も含む文書の全部。選ぶと実行の設定の「状態」に足す。1 つも並べていなければ、見ている
/// 状態を先に足す（状態を書いていない項は 1 番目で評価するので、今までと同じ状態のまま）
#[test]
fn choosing_a_state_adds_it_to_the_run() {
    let sys = Sys {
        states: ["wide", "mid", "a,b", "tele"].map(String::from).into(),
        shown: Some("mid".into()),
        ..Default::default()
    };
    let mut o = OptSet::new();
    o.terms = vec![TermRow::new("paraxial"), TermRow::new("paraxial")];
    o.vars = vec![VarRow::default()];
    // 種類・要約・目標・ウェイト・状態
    fn terms<'a>(o: &'a mut OptSet, sys: &'a Sys) -> TermSheet<'a> {
        TermSheet {
            terms: &mut o.terms,
            sys,
            states: StateList::Field(&mut o.set),
            new_ty: "",
            npar: par_cols(),
            vals: None,
            fold: true,
        }
    }
    let choices = |c: &lensbench_gui_base::sheet::Cell| match &c.kind {
        lensbench_gui_base::sheet::Kind::List { items, .. } => {
            items.iter().map(|x| x.0.clone()).collect::<Vec<_>>()
        }
        k => panic!("{k:?}"),
    };
    let c = terms(&mut o, &sys).cell(0, 4);
    assert_eq!(choices(&c), ["wide", "mid", "tele"]);
    assert_eq!((c.text.as_str(), c.hint.as_str()), ("", "—"));
    // 知らない名前は断って、並びを変えない
    assert!(terms(&mut o, &sys).set(1, 4, "far").is_err());
    assert_eq!(o.states(), "");
    terms(&mut o, &sys).set(1, 4, "tele").unwrap();
    assert_eq!(o.states(), "mid, tele");
    assert_eq!(
        (o.terms[0].config.as_str(), o.terms[1].config.as_str()),
        ("", "2")
    );
    let c = terms(&mut o, &sys).cell(0, 4);
    assert_eq!(c.hint, "mid", "an empty cell means the first state");
    assert_eq!(terms(&mut o, &sys).cell(1, 4).text, "tele");
    // 変数の「効く状態」も同じ
    fn vars<'a>(o: &'a mut OptSet, sys: &'a Sys) -> VarSheet<'a> {
        VarSheet {
            vars: &mut o.vars,
            rows: &[],
            sys,
            names: Vec::new(),
            states: StateList::Field(&mut o.set),
        }
    }
    assert_eq!(vars(&mut o, &sys).cols(), 5);
    assert_eq!(
        choices(&vars(&mut o, &sys).cell(0, 4)),
        ["mid", "tele", "wide"]
    );
    assert!(vars(&mut o, &sys).set(0, 4, "wide, far").is_err());
    assert_eq!(o.states(), "mid, tele");
    vars(&mut o, &sys).set(0, 4, "wide, tele").unwrap();
    assert_eq!(
        (o.states(), o.vars[0].configs.as_str()),
        ("mid, tele, wide", "3, 2")
    );
    // 全部を並べてあれば、そのまま
    o.set.insert("configs".into(), "all".into());
    terms(&mut o, &sys).set(0, 4, "tele").unwrap();
    assert_eq!((o.states(), o.terms[0].config.as_str()), ("all", "4"));
    // 番号で並べた状態も、名前で出し、同じ状態を 2 度足さない
    o.set.insert("configs".into(), "4, 1".into());
    terms(&mut o, &sys).set(0, 4, "wide").unwrap();
    assert_eq!((o.states(), o.terms[0].config.as_str()), ("4, 1", "2"));
}
