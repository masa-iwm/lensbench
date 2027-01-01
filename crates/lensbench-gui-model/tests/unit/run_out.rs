//! 実行の結果のカードの中身（表・図・字）の試験

use lensbench_design::tol_report::{CompStats, TiltStats};
use lensbench_design::tolerance::ToleranceReport;
use lensbench_design::views::{OptimizeView, TermValue, ZoomView};
use lensbench_docedit::runs::{Progress, RunKind, Runs, Summary};
use lensbench_gui_base::i18n::tr;
use lensbench_gui_model::run_out::opt::term_vals;
use lensbench_gui_model::run_out::tol::{histogram, term_unit, Comps, TolView};
use lensbench_gui_model::run_out::{
    mark_text, opt, progress_text, swap, tol, versus, zoom, Bars, Cell, Grid, Line, Look, Part,
    Plot,
};
use lensbench_gui_model::run_set::opt::{OptSet, TermRow};
use serde_json::{json, Value};

/// 並びの中の表 id
fn grid<'a>(parts: &'a [Part], id: &str) -> &'a Grid {
    (parts.iter())
        .find_map(|p| match p {
            Part::Grid(g) if g.id == id => Some(g),
            _ => None,
        })
        .unwrap()
}

/// 項の値の列はコメントの行を飛ばした順に当て、回した後に変えた行には出さない
#[test]
fn term_values_skip_comments() {
    let mut c = TermRow::new("comment");
    c.set("text", "image quality");
    let mut q = TermRow::new("paraxial");
    q.set("target", "50");
    let mut p = OptSet::new();
    p.terms = vec![c, q];
    let params = p.params().unwrap();
    let tv = |default: bool, value: f64| TermValue {
        default,
        value0: value,
        value,
        value_kind: "quantity".into(),
        contrib0: 100.0,
        contrib: 100.0,
        rays: None,
    };
    let r = OptimizeView {
        terms: vec![tv(true, 1.0), tv(false, 49.0)],
        ..Default::default()
    };
    assert_eq!(
        term_vals(&p, Some((&r, &params))),
        vec![None, Some((49.0, 100.0))]
    );
    // 回した後に変えた行には出さない
    p.terms[1].weight = "3".into();
    assert_eq!(term_vals(&p, Some((&r, &params))), vec![None, None]);
}

#[test]
fn term_units() {
    assert_eq!(term_unit("spot #1", "mm"), "mm");
    assert_eq!(term_unit("wavefront #2 (config 1)", "mm"), tr("waves"));
    assert_eq!(term_unit("mtf #3", "mm"), "");
    assert_eq!(term_unit("ray #4", "mm"), "");
    assert_eq!(term_unit("spot #1", "mrad"), "mrad");
    assert_eq!(term_unit("wavefront #2", "mrad"), tr("waves"));
}

#[test]
fn comp_dists_and_histogram() {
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
    let c = Comps::of(&r);
    let d = &c.dists;
    assert_eq!(d.len(), 2);
    assert_eq!(d[0].values, vec![0.1, -0.2]);
    assert_eq!(d[1].name, "M.tilt [′]");
    // 前の結果で選んだ番号が無ければ最後の物。累積分布は小さい順
    let v = TolView {
        sel: 5,
        cdf: true,
        ..Default::default()
    };
    assert_eq!(c.picked(&v), 1);
    let v = TolView {
        sel: 0,
        cdf: true,
        ..Default::default()
    };
    let Some(Part::Plot(p)) = c.plot(&v) else {
        panic!("no plot")
    };
    assert_eq!(p.lines[0].points, vec![[-0.2, 50.0], [0.1, 100.0]]);
    let v: Vec<f64> = (0..100).map(|i| i as f64).collect();
    let h = histogram(&v);
    assert_eq!(h.len(), 10);
    assert_eq!(h.iter().map(|x| x.2).sum::<f64>(), 100.0);
    assert_eq!(h[9].2, 10.0);
    // 値がすべて同じでも区間を作る
    let h = histogram(&[2.0; 4]);
    assert_eq!(h.iter().map(|x| x.2).sum::<f64>(), 4.0);
    assert!(histogram(&[]).is_empty());
    // 補償子が無ければ、表も図も無い
    let none = ToleranceReport::default();
    let c = Comps::of(&none);
    assert!(c.table().is_empty() && !c.has_plot() && c.plot(&TolView::default()).is_none());
    assert!(tol::tail(&none).is_empty());
}

/// 合格の線を引くと合格率が出る。追跡できなかった試行は不合格。図のポインタの所の割合も同じ数え方
#[test]
fn tolerance_pass_rate_counts_failed_trials() {
    let r = ToleranceReport {
        trials: 5,
        failed: 1,
        cdf: vec![0.1, 0.2, 0.3, 0.4],
        ..Default::default()
    };
    assert_eq!(tol::pass_rate(&r, 0.3), (60.0, 3));
    assert_eq!(tol::pass_rate(&r, 0.05), (0.0, 0));
    assert_eq!(tol::first_pass(&r), Some(0.4));
    let plain = tol::merit(&r, &TolView::default());
    let [Part::Plot(p)] = &plain[..] else {
        panic!("{plain:?}")
    };
    assert!(p.at.is_empty());
    let said = |x: f64| p.read(x).unwrap();
    assert!(said(0.25).contains("40.0 %"), "{}", said(0.25));
    assert!(said(0.05).contains(" 0.0 %"), "{}", said(0.05));
    assert!(said(9.0).contains("80.0 %"), "{}", said(9.0));
    let v = TolView {
        pass: Some(0.3),
        ..Default::default()
    };
    let with = tol::merit(&r, &v);
    let [Part::Line { text, .. }, Part::Plot(p)] = &with[..] else {
        panic!("{with:?}")
    };
    assert!(text.contains("60.0 %"), "{text}");
    assert_eq!(p.at.len(), 1);
    assert_eq!(p.at[0].1, 0.3);
    let none = ToleranceReport::default();
    assert!(tol::merit(&none, &v).is_empty() && tol::first_pass(&none).is_none());
}

/// 公差の結果に、ソルブなどの注意と、代理モデルの差が最大の項の名前が出る
#[test]
fn tolerance_head_shows_notes_and_the_worst_term() {
    use lensbench_design::tol_report::{SurrogateInfo, TermStats};
    let term = |label: &str| TermStats {
        label: label.into(),
        ..Default::default()
    };
    let mut r = ToleranceReport {
        terms: vec![term("wavefront #1"), term("mtf #2")],
        notes: Some(vec!["a note".into()]),
        surrogate: Some(SurrogateInfo {
            worst_term: Some(1),
            ..Default::default()
        }),
        ..Default::default()
    };
    let has = |r: &ToleranceReport, t: &str| {
        let all = tol::head(r);
        all.iter()
            .any(|p| matches!(p, Part::Line { text, .. } if text.contains(t)))
    };
    assert!(has(&r, "a note") && has(&r, "mtf #2"));
    r.surrogate = Some(SurrogateInfo::default());
    assert!(!has(&r, "mtf #2"));
}

/// 状態ごとの統計は表だけ、動きに沿った結果は位置を横軸にした図も（無限遠の点は図に出さない）
#[test]
fn tolerance_configs_have_a_table_and_a_plot_along_a_motion() {
    use lensbench_design::tol_report::{AlongInfo, ConfigStats, StatsInfo};
    let st = |x: f64| StatsInfo {
        mean: Some(x),
        max: Some(2.0 * x),
        percentiles: vec![(50.0, Some(x)), (90.0, Some(1.5 * x))],
        ..Default::default()
    };
    let one = |label: &str, x: f64, worst| ConfigStats {
        label: label.into(),
        nominal: Some(0.5 * x),
        stats: st(x),
        worst,
    };
    let mut r = ToleranceReport::default();
    let count = |r: &ToleranceReport| {
        let all = tol::head(r);
        let grid = all
            .iter()
            .filter(|p| matches!(p, Part::Grid(g) if g.id == "tol_configs"));
        let plot = all
            .iter()
            .filter(|p| matches!(p, Part::Plot(p) if p.id == "tol_along"));
        (grid.count(), plot.count())
    };
    assert_eq!(count(&r), (0, 0));
    r.configs = vec![one("a", 1.0, 1), one("b", 3.0, 4), one("c", 2.0, 0)];
    r.worst_config = Some(st(3.0));
    assert_eq!(count(&r), (1, 0));
    let all = tol::head(&r);
    let g = grid(&all, "tol_configs");
    assert_eq!(g.rows.len(), 4);
    assert!(g.rows.iter().all(|x| x.len() == g.head.len()));
    // 最後の行は全部の状態の最悪（公称も）
    assert_eq!(g.rows[3][1], Cell::Text("1.5".into()));
    r.along = Some(AlongInfo {
        motion: "focus".into(),
        axis: "object_distance".into(),
        at: vec![None, Some(3000.0), Some(1000.0)],
        focus: "once".into(),
    });
    assert_eq!(count(&r), (1, 1));
    let all = tol::head(&r);
    let p = (all.iter())
        .find_map(|p| match p {
            Part::Plot(p) if p.id == "tol_along" => Some(p),
            _ => None,
        })
        .unwrap();
    let last: Vec<_> = p.lines.iter().map(|l| l.points.clone()).collect();
    assert_eq!(last.len(), 4);
    assert_eq!(last[0], [[3000.0, 1.5], [1000.0, 1.0]]);
    assert_eq!(last[2], [[3000.0, 4.5], [1000.0, 3.0]]);
}

/// 単位の無い評価関数には理由の説明が付き、開いている系に効かない変数はその行に書く
#[test]
fn optimize_parts_say_what_does_not_apply() {
    let r = OptimizeView {
        names: vec!["3.t".into(), "5.t".into()],
        x0: vec![1.0, 2.0],
        x: vec![1.5, 2.5],
        applicable: vec![true, false],
        ..Default::default()
    };
    let p = opt::parts(&r, &Value::Null, (1.0, ""));
    assert!(matches!(&p[0], Part::Line { tip: Some(_), .. }));
    let g = grid(&p, "opt_res_vars");
    assert_eq!(g.rows[0].len(), 3);
    assert!(matches!(&g.rows[1][3], Cell::Look(_, Look::Note)));
    let p = opt::parts(&r, &Value::Null, (1e3, "µm"));
    assert!(matches!(&p[0], Part::Line { tip: None, .. }));
}

/// 「評価」は値だけで、反復・変数の無いことを書かない。要素の変数は光の進む向きの値、面の番号の変数は面の表の値を出し、
/// 計算の側の注意は値のすぐ下に注意の色で出す
#[test]
fn optimize_parts_of_an_evaluation_and_of_gaps_after_a_mirror() {
    let r = OptimizeView {
        merit: 2.0,
        merit0: 2.0,
        history: vec![2.0],
        stop: "no_vars".into(),
        ..Default::default()
    };
    let p = opt::parts(&r, &Value::Null, (1.0, "mm"));
    assert_eq!(p.len(), 1);
    assert!(matches!(&p[0], Part::Line { text, .. } if !text.contains('→')));
    let r = OptimizeView {
        names: vec!["bfl.t".into(), "7.t".into()],
        x0: vec![-60.0, -5.0],
        x: vec![-45.0, -4.0],
        own0: vec![60.0, 5.0],
        own: vec![45.0, 4.0],
        applicable: vec![true, true],
        notes: vec!["n".into()],
        ..Default::default()
    };
    let p = opt::parts(&r, &Value::Null, (1.0, "mm"));
    assert!(matches!(
        &p[1],
        Part::Line {
            look: Look::SmallWarn,
            ..
        }
    ));
    let num = |c: &Cell| match c {
        Cell::Num(t) => t.parse::<f64>().unwrap(),
        _ => panic!("{c:?}"),
    };
    let g = grid(&p, "opt_res_vars");
    let got: Vec<f64> = (g.rows.iter())
        .flat_map(|r| [num(&r[1]), num(&r[2])])
        .collect();
    assert_eq!(got, [60.0, 45.0, -5.0, -4.0]);
}

/// 追跡できなかった組は使えず、理由を書く。入れた行には印
#[test]
fn swap_rows_that_failed_cannot_be_used() {
    let part = json!({"block": "L1", "vendor": "A", "part": "L1", "reversed": true, "efl": 100.0, "diameter": 25.0});
    let r = json!({"count": 2, "done": 2, "failed": 1, "seconds": 1.23, "slots": [], "results": [
        {"i": 0, "lenses": [part], "merit0": 1.0, "merit": 0.5, "image_merit": 0.5, "start": null,
            "stop": "converged", "iterations": 3, "efl": 100.0, "total_track": 120.0,
            "vars": [{"name": "3.t", "param": "3.t", "x0": 3.0, "x": 4.0}]},
        {"i": 1, "lenses": [part], "error": "no ray"},
    ]});
    let r = serde_json::from_value(r).unwrap();
    let p = swap::parts(&r, &Value::Null, Some(0), false);
    let g = grid(&p, "swap_res");
    assert_eq!(g.head.len(), g.rows[0].len());
    assert_eq!(
        g.rows[0][..3],
        [
            Cell::Text("1 ✔".into()),
            Cell::Use(true),
            Cell::Text("A L1 ↺".into()),
        ]
    );
    assert_eq!(g.rows[1][1], Cell::Use(false));
    assert_eq!(g.rows[1][3], Cell::Look("no ray".into(), Look::Note));
    // 始めてから系が変わった: 理由の行が付き、どの組も使えない
    let p = swap::parts(&r, &Value::Null, None, true);
    assert!(matches!(
        &p[1],
        Part::Line {
            look: Look::SmallWarn,
            ..
        }
    ));
    let g = grid(&p, "swap_res");
    assert!(g.rows.iter().all(|r| r[1] == Cell::Use(false)));
}

/// 差し替えの表の値の単位: µm か波。波面の項に焦点距離の目標（mm）を足した評価関数だけは単位なし（像の列はいつも付く）
#[test]
fn swap_values_carry_their_units() {
    let part = json!({"block": "L1", "vendor": "A", "part": "L1", "reversed": false, "efl": 100.0, "diameter": 25.0});
    let r = |merit: f64, unit: &str| {
        let r = json!({"count": 1, "done": 1, "failed": 0, "seconds": 1.0, "slots": [],
            "spot_unit": unit, "results": [
            {"i": 0, "lenses": [part], "merit0": 1.0, "merit": merit, "image_merit": 0.0125,
                "start": null, "stop": "converged", "iterations": 3, "efl": 100.0,
                "total_track": 120.0, "vars": []}]});
        serde_json::from_value(r).unwrap()
    };
    let show_in = |unit: &str, merit: f64, params: Value| {
        let p = swap::parts(&r(merit, unit), &params, None, false);
        let g = grid(&p, "swap_res");
        (g.head[3..].to_vec(), g.rows[0][3..].to_vec())
    };
    let show = |merit: f64, params: Value| show_in("mm", merit, params);
    let (merit, image) = (tr("Merit function"), tr("Image merit"));
    let track = format!("{} [mm]", tr("Total track"));
    let (h, x) = show(0.0125, json!({}));
    // 像の項だけの値は、目標を足していなくても出す
    let images = format!("{image} [µm]");
    let want = [format!("{merit} [µm]"), images, "EFL [mm]".into(), track];
    assert_eq!(h, want);
    assert_eq!(x[..2], [Cell::Num("12.5".into()), Cell::Num("12.5".into())]);
    let (h, _) = show(0.0125, json!({"merit": "wavefront"}));
    assert_eq!(h[0], format!("{merit} [{}]", tr("waves")));
    // 焦点距離の目標との差は mm なので、スポットの項とは同じ単位
    let (h, x) = show(0.5, json!({"efl": {"target": 90.0}}));
    assert_eq!(h[..2], [format!("{merit} [µm]"), format!("{image} [µm]")]);
    assert_eq!(x[..2], [Cell::Num("500".into()), Cell::Num("12.5".into())]);
    let (h, x) = show(0.5, json!({"merit": "wavefront", "efl": {"target": 90.0}}));
    let waves = format!("{image} [{}]", tr("waves"));
    assert_eq!(h[..2], [merit.to_string(), waves]);
    assert_eq!(x[0], Cell::Num("5.0000e-1".into()));
    // 有効径の条件は、満たした組では 0
    let (h, _) = show(0.0125, json!({"clear_aperture": true}));
    assert_eq!(h[0], format!("{merit} [µm]"));
    // アフォーカルのスポットは角度なので倍率を掛けず、焦点距離の目標（mm）を足すと単位なし
    let (h, x) = show_in("arcmin", 0.0125, json!({}));
    assert_eq!(
        h[..2],
        [format!("{merit} [arcmin]"), format!("{image} [arcmin]")]
    );
    assert_eq!(x[..2], ["0.0125", "0.0125"].map(|t| Cell::Num(t.into())));
    let (h, _) = show_in("arcmin", 0.5, json!({"efl": {"target": 90.0}}));
    assert_eq!(h[..2], [merit.to_string(), format!("{image} [arcmin]")]);
}

/// 解けなかった値は表で「—」、図では飛ばす
#[test]
fn zoom_values_that_are_missing_are_dashes() {
    let pt = |pos: f64, x: Value| {
        json!({"pos": pos, "state": null, "target": 50.0, "merit": null, "stop": "failed", "error": null,
            "iterations": 0, "own": [x], "efl": 50.0, "G2.shift": x})
    };
    let r: ZoomView = serde_json::from_value(json!({"quantity": "efl", "merit_kind": "spot",
        "vars": ["G2.shift"], "path": [pt(0.0, json!(1.0)), pt(1.0, Value::Null)], "warnings": []}))
    .unwrap();
    let p = zoom::parts(&r);
    let g = grid(&p, "zoom_path");
    assert_eq!(g.rows[1][4], Cell::Text("—".into()));
    assert_eq!(g.rows[0][5], Cell::Text("—".into()));
    let Part::Plot(f) = &p[1] else {
        panic!("no plot")
    };
    assert_eq!(f.lines[0].points, vec![[0.0, 1.0]]);
}

/// ズームカーブの表と図は、名前の変数を範囲と同じ要素の値で、面の番号の変数を面の表の値で出す
#[test]
fn zoom_values_are_in_the_terms_of_their_ranges() {
    let pt = json!({"pos": 0.0, "state": "a", "target": null, "merit": 0.0, "stop": "converged", "error": null,
        "iterations": 1, "own": [70.5, 3.0], "efl": 50.0, "bfl.t": -70.5, "7.t": -3.0});
    let r = json!({"quantity": "efl", "merit_kind": "spot", "vars": ["bfl.t", "7.t"], "path": [pt], "warnings": []});
    let s = lensbench_docedit::runs::Summary::of(RunKind::Zoom, &r, (1.0, ""));
    let got: Vec<_> = s.values.iter().map(|v| v.1.as_f64().unwrap()).collect();
    assert_eq!(got, [70.5, -3.0]);
    let p = zoom::parts(&serde_json::from_value(r).unwrap());
    let g = grid(&p, "zoom_path");
    assert_eq!(
        g.rows[0][4..6],
        ["70.5", "-3"].map(|t| Cell::Text(t.into()))
    );
    let Part::Plot(f) = &p[1] else {
        panic!("no plot")
    };
    let y: Vec<f64> = f.lines.iter().map(|l| l.points[0][1]).collect();
    assert_eq!(y, [70.5, -3.0]);
}

/// 数えただけの差し替えの組の数は、履歴の行でも比べる表でも丸めない（結果のカードの数と同じ）
#[test]
fn counts_are_not_rounded_in_the_history() {
    let mut runs = Runs::<()>::default();
    let mut add = |n: usize| {
        let id = runs.begin(RunKind::Swap, json!({}), true, None);
        let s = Summary::of(RunKind::Swap, &json!({ "count": n }), (1.0, ""));
        runs.get_mut(id).unwrap().summary = s;
        id
    };
    let (a, b) = (add(17359), add(1720415));
    let (a, b) = (runs.get(a).unwrap(), runs.get(b).unwrap());
    assert_eq!(mark_text(a), "Sets 17359");
    let all = versus(a, b);
    let texts: Vec<&str> = (all.iter())
        .filter_map(|p| match p {
            Part::Grid(g) => Some(g.rows.iter().flatten()),
            _ => None,
        })
        .flatten()
        .filter_map(|c| match c {
            Cell::Num(t) => Some(t.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, ["17359", "1720415", "1703056"]);
}

/// 残りの見込みは、2 秒を過ぎて 2 % を超えてから出す
#[test]
fn the_time_left_waits_for_a_steady_guess() {
    let p = Progress {
        done: 25,
        total: Some(100),
        ..Default::default()
    };
    let t = |secs| progress_text(RunKind::Tolerance, &p, &Value::Null, secs);
    assert!(t(10.0).contains("30"), "{}", t(10.0));
    assert!(t(10.0).len() > t(1.0).len());
}

/// 2 つの実行の違う設定は、JSON の鍵でなく画面の名前と値で並べる
#[test]
fn settings_that_differ_carry_their_names() {
    let mut r = lensbench_docedit::runs::Runs::<Option<u32>>::default();
    let mut run = |p: Value| {
        let id = r.begin(RunKind::Swap, p, false, None);
        r.finish(RunKind::Swap, 1.0, Ok((None, Default::default(), false)));
        id
    };
    let a = run(json!({"vars": [{"name": "a.t", "hi": 5.0}]}));
    let b = run(json!({"vars": [{"name": "a.t", "hi": 9.0}], "hammer": {}}));
    let parts = versus(r.get(a).unwrap(), r.get(b).unwrap());
    let cell = |c: &Cell| match c {
        Cell::Text(t) | Cell::Num(t) | Cell::Look(t, _) => t.clone(),
        c => panic!("{c:?}"),
    };
    let rows: Vec<Vec<String>> = (grid(&parts, "run_versus").rows.iter())
        .map(|r| r.iter().map(cell).collect())
        .collect();
    let row = |t: &str| rows.iter().find(|r| r[0] == t).map(|r| r[1..3].to_vec());
    assert_eq!(
        row("Hammer"),
        Some(vec!["—".into(), "On".into()]),
        "{rows:?}"
    );
    assert_eq!(
        row("Variables 1 · Max"),
        Some(vec!["5".into(), "9".into()]),
        "{rows:?}"
    );
}

/// 解析と同じ欄の実行は、解析の欄の名前で並べる
#[test]
fn trace_settings_that_differ_carry_their_names() {
    let mut r = lensbench_docedit::runs::Runs::<Option<u32>>::default();
    let mut run = |p: Value| {
        let id = r.begin(RunKind::Nsc, p, false, None);
        r.finish(RunKind::Nsc, 1.0, Ok((None, Default::default(), false)));
        id
    };
    let (a, b) = (run(json!({"grid": 5})), run(json!({"grid": 9})));
    let parts = versus(r.get(a).unwrap(), r.get(b).unwrap());
    let rows = &grid(&parts, "run_versus").rows;
    let named = |c: &Cell| matches!(c, Cell::Text(t) if t == "Pupil ray grid");
    assert!(rows.iter().any(|r| named(&r[0])));
}

/// 図は、解析と同じ図の記述に直せる（線と点・縦の線の凡例・棒の真ん中）
#[test]
fn plots_become_figures() {
    let f = Plot {
        lines: vec![Line {
            name: "a".into(),
            points: vec![[0.0, 1.0], [1.0, 2.0]],
            dots: true,
            ..Line::default()
        }],
        at: vec![("Nominal".into(), 5.0), ("Pass limit".into(), 7.0)],
        ..Plot::default()
    }
    .figure();
    let p = &f.views[0].panels[0];
    assert_eq!((p.series.len(), p.rules[0].at), (2, 5.0));
    assert_eq!(p.x.include, [5.0, 7.0]);
    assert_eq!(
        p.rules[1].stroke,
        lensbench_analysis::figure::Stroke::Dotted
    );
    assert_eq!(f.views[0].key[0].label.english(), "Nominal");
    let f = Plot {
        bars: Some(Bars {
            name: "h".into(),
            bars: vec![(1.0, 0.5, 3.0), (1.5, 0.5, 4.0)],
        }),
        ..Plot::default()
    }
    .figure();
    let b = &f.views[0].panels[0].bars[0];
    assert_eq!(
        (b.bars.clone(), b.width),
        (vec![[1.25, 3.0], [1.75, 4.0]], 0.5)
    );
}

/// 途中で止めた公差は「完了」と言わない
#[test]
fn a_stopped_run_is_not_called_done() {
    use lensbench_gui_model::run_result::{done_text, RunResult};
    for (cancelled, want) in [
        (
            true,
            "Tolerance: stopped partway. The result so far is kept (2796.3 ms)",
        ),
        (false, "Tolerance done (2796.3 ms)"),
    ] {
        let r = RunResult::Tolerance(std::sync::Arc::new(ToleranceReport {
            cancelled,
            ..Default::default()
        }));
        assert_eq!(done_text(RunKind::Tolerance, 2796.3, Some(&r)), want);
    }
}

/// 履歴の図は元の値の目盛りで、単位を本文と合わせる
#[test]
fn the_merit_history_is_in_the_unit_of_the_text() {
    let Part::Plot(p) = opt::history(&[0.1, 0.01], (1000.0, "µm")) else {
        panic!()
    };
    assert_eq!(p.title.as_deref(), Some("Merit [µm] (log scale)"));
    assert!(p.figure().views[0].panels[0].y.log);
    assert!((p.lines[0].points[1][1] - 1.0).abs() < 1e-12);
}
