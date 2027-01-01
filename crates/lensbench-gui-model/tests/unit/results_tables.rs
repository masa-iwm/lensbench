//! 結果を表に分ける所

use lensbench_gui_model::results::tables::*;

use serde_json::json;

/// 点の並び（レイアウトの光線・断面の pts）は点ごとに 1 行の表 1 つ（点ごとに別の表にしない）
#[test]
fn point_lists_are_one_table() {
    let v = json!({"rays": [
        {"field": 1, "pts": [[0.0, 1.0], [10.0, 0.5], [20.0, 0.0]]},
        {"field": 2, "pts": [[0.0, -1.0], [10.0, -0.5]]}
    ]});
    let t = tables(&v);
    let names: Vec<&str> = t.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["rays", "rays[1].pts", "rays[2].pts"]);
    assert_eq!(t[1].cols, ["pts[1]", "pts[2]"]);
    assert_eq!(
        t[1].rows,
        [["0.0", "1.0"], ["10.0", "0.5"], ["20.0", "0.0"]]
    );
    assert_eq!(t[2].rows.len(), 2);
}

/// MTF: 周波数ごとの行に、視野と T・S が並ぶ
#[test]
fn mtf_rows_per_freq() {
    let v = json!({"unit": "cycles/mm", "mtf": [
        {"field": 1, "freqs": [0.0, 10.0, 20.0], "tangential": [1.0, 0.5, 0.2], "sagittal": [1.0, 0.6, 0.3]},
        {"field": 2, "freqs": [0.0, 10.0, 20.0], "tangential": [1.0, 0.4, 0.1], "sagittal": [1.0, 0.3, 0.1]}
    ]});
    let t = tables(&v);
    assert_eq!(t[0].cols, ["key", "value"]);
    assert_eq!(t[0].rows, [["unit", "cycles/mm"]]);
    assert_eq!(t[1].name, "mtf");
    assert_eq!(t[1].cols, ["field", "freqs", "tangential", "sagittal"]);
    assert_eq!(t[1].rows.len(), 6);
    assert_eq!(t[1].rows[4], ["2", "10.0", "0.4", "0.3"]);
    let csv = delimited(&t, ',');
    assert!(csv.contains("# mtf\nfield,freqs,tangential,sagittal\n1,0.0,1.0,1.0\n"));
    let tsv = delimited(&t[1..], '\t');
    assert!(tsv.starts_with("field\tfreqs\ttangential\tsagittal\n"));
}

/// 視野ごとのオブジェクト（スポット）は 1 行ずつ、中の並びは別の表
#[test]
fn spot_rows_and_nested() {
    let v = json!({"unit": "mm", "spot": [
        {"field": 1, "rms": 0.01, "centroid": [0.0, 0.1], "chief": [0.0, 0.0]},
        {"field": 2, "rms": 0.02, "centroid": [0.0, 0.2], "chief": [0.0, 0.0]}
    ]});
    let t = tables(&v);
    let s = t.iter().find(|x| x.name == "spot").unwrap();
    // centroid は長さ 2 の並び（座標）→ 列に広げる
    assert_eq!(
        s.cols,
        [
            "field",
            "rms",
            "centroid[1]",
            "centroid[2]",
            "chief[1]",
            "chief[2]"
        ]
    );
    assert_eq!(s.rows.len(), 2);
    assert_eq!(s.rows[1][..4], ["2", "0.02", "0.0", "0.2"]);
    // 文字の , は CSV で囲む
    let q = delimited(
        &[Table {
            name: String::new(),
            cols: vec!["a".into()],
            rows: vec![vec![Cell::Text("x,y".into())]],
            kind: Kind::Rows,
        }],
        ',',
    );
    assert_eq!(q, "a\n\"x,y\"\n");
}

/// 基点: 同じ鍵のオブジェクト（物体側・像側）が続く所は 1 つの表。並びの中では列に広げる
#[test]
fn small_objects_with_the_same_keys() {
    let one = json!({"unit": "mm", "efl": 50.0,
        "focal": {"object": -40.0, "image": 1.0},
        "nodal": {"object": 10.0, "image": -50.0}, "bfl": 1.0});
    let t = tables(&one);
    assert_eq!(t.len(), 2);
    assert_eq!(t[1].kind, Kind::Named);
    assert_eq!(t[1].cols, ["key", "object", "image"]);
    assert_eq!(
        t[1].rows,
        [["focal", "-40.0", "1.0"], ["nodal", "10.0", "-50.0"]]
    );
    let t = tables(&json!({"cardinal": [one, one]}));
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].rows.len(), 2);
    assert!(t[0].cols.contains(&"focal.image".to_string()));
}

/// 面ごとの大域の頂点・傾き・回転は面ごとに 1 行（x・y・z ごとの 3 行にしない）
#[test]
fn vectors_and_rotations_are_columns() {
    // 解析の結果の回転は、行ごとに並べた長さ 9 の並び
    let m = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let row = |i| {
        json!({"surf": i, "vertex": [0.0, 0.0, i], "tilt": [0.0, 0.0, 0.0],
        "center": [0.0, 0.0, 9.0], "rotation": m})
    };
    let t = tables(&json!({"global": [row(1), row(2)]}));
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].rows.len(), 2);
    assert_eq!(t[0].cols.len(), 1 + 9 + 9);
    assert!(t[0].cols.contains(&"rotation[3][3]".to_string()));
}

/// 要素が 1 つの数の並び（波長 1 つの系の屈折率）と文字の並び（要素のガラス）も列に出る
#[test]
fn short_and_text_lists_are_kept() {
    let v = json!({"wavelengths": [0.55], "states": ["base", "far"], "elements": [
        {"index": [1.5], "materials": ["N-BK7", "F2"]},
        {"index": [1.6], "materials": ["N-SK16"]}
    ]});
    let t = tables(&v);
    assert_eq!(t[0].rows[0], ["wavelengths[1]", "0.55"]);
    assert_eq!(t[0].rows[1], ["states", "base, far"]);
    assert_eq!(t[1].cols, ["index[1]", "materials"]);
    assert_eq!(t[1].rows, [["1.5", "N-BK7, F2"], ["1.6", "N-SK16"]]);
}

/// 注意の文は、番号ごとの行に繰り返さずに 1 文 1 行の表に
#[test]
fn notes_are_not_repeated_in_the_rows() {
    let notes = json!(["first, with a comma", "second"]);
    let v = json!({"field": 1, "warnings": notes, "z": [0, 1, 2, 3, 4], "t": [5, 6, 7, 8, 9]});
    let t = tables(&v);
    assert_eq!(t.len(), 2);
    assert_eq!(t[0].cols, ["field", "z", "t"]);
    assert_eq!((t[1].name.as_str(), t[1].rows.len()), ("warnings", 2));
    assert_eq!(t[1].rows[0], ["first, with a comma"]);
    let t = tables(&json!({"efl": 100.0, "notes": notes}));
    assert_eq!(t[0].rows, [["efl", "100.0"]]);
    assert_eq!((t[1].name.as_str(), t[1].rows.len()), ("notes", 2));
}

/// 数の格子は行ごとの表に分けない
#[test]
fn a_grid_is_one_table() {
    let t = tables(&json!({"map": [[0, 1, 2, 3, 4], [5, 6, 7, 8, null]]}));
    assert_eq!(t.len(), 1);
    assert_eq!((t[0].kind, t[0].rows.len()), (Kind::Grid, 2));
    assert_eq!(t[0].rows[1], ["5", "6", "7", "8", ""]);
}

/// 鍵や長さのそろわない結果でも、どの行も列と同じ長さ（画面の表は列の番号で行を読む）
#[test]
fn every_row_has_all_columns() {
    let v = json!({
        "a": [{ "x": 1.0, "p": { "q": 1 } }, { "y": [1, 2, 3, 4, 5] }, {}],
        "b": [[1, 2], [3], []],
        "c": { "s": [1, 2, 3], "t": [1, null, 3], "u": [4, 5, 6], "v": [1, 2] },
        "d": { "k": 1, "z": null }, "e": { "k": 2, "z": "w" },
        "f": [[1, 2, 3], [4, 5, 6]],
    });
    let all = tables(&v);
    assert!(all.len() >= 5, "{all:?}");
    for t in &all {
        assert!(t.rows.iter().all(|r| r.len() == t.cols.len()), "{t:?}");
    }
}

/// 番号ごとの行に繰り返す値（MTF のカットオフ）は、行ごとに違う値の後ろの列
#[test]
fn repeated_values_go_after_the_ones_that_differ() {
    let v = json!({"mtf": [
        {"field": 1, "cutoff": {"t": 300.0, "s": 310.0}, "freqs": [0.0, 10.0, 20.0], "tangential": [1.0, 0.5, 0.2], "sagittal": [1.0, 0.6, 0.3]}
    ]});
    let t = tables(&v);
    assert_eq!(
        t[0].cols,
        [
            "field",
            "freqs",
            "tangential",
            "sagittal",
            "cutoff.t",
            "cutoff.s"
        ]
    );
    assert_eq!(t[0].rows[1], ["1", "10.0", "0.5", "0.6", "300.0", "310.0"]);
}
