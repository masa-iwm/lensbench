use lensbench_project::var_refs::*;
use serde_json::json;

#[test]
fn names_follow_a_renamed_block() {
    let mut x = json!({
        "optimize": {"vars": [{"name": "L1:0.c"}, {"name": " L1.decenter/0 "}, {"name": "L10:0.c"},
            {"name": "A1.t"}, {"name": "7.t"}], "merit": "spot"},
        "swap": {"slots": [{"block": "L1"}], "vars": ["L1:1.t=1:20", "L1x.t"], "reference": "L1",
            "starts": [{"L1:1.t": 3.0}]},
        "tolerance": {"lenses": {"L1": "precision"}, "tols": [{"param": "L1:0.c,3.t"}],
            "compensators": ["L1:1.t", {"param": "L1:0.c"}]},
        "t2": {"compensators": "L1.shift=-1:1"},
    });
    rename_vars(&mut x, "L1", "M");
    assert_eq!(
        x,
        json!({
            "optimize": {"vars": [{"name": "M:0.c"}, {"name": " M.decenter/0 "}, {"name": "L10:0.c"},
                {"name": "A1.t"}, {"name": "7.t"}], "merit": "spot"},
            "swap": {"slots": [{"block": "M"}], "vars": ["M:1.t=1:20", "L1x.t"], "reference": "L1",
                "starts": [{"M:1.t": 3.0}]},
            "tolerance": {"lenses": {"M": "precision"}, "tols": [{"param": "M:0.c,3.t"}],
                "compensators": ["M:1.t", {"param": "M:0.c"}]},
            "t2": {"compensators": "M.shift=-1:1"},
        })
    );
    // 名前でない欄（評価関数の種類・範囲など）は id と同じ文字でも変えない
    // 数字だけの id の `7.t` は面の番号の名前なので変えない
    let mut y = json!({"optimize": {"merit": "7", "vars": [{"name": "7.t", "lo": "7.5"}, {"name": "7:0.c"}]},
        "swap": {"slots": [{"block": "7"}]}});
    rename_vars(&mut y, "7", "M");
    assert_eq!(
        y,
        json!({"optimize": {"merit": "7", "vars": [{"name": "7.t", "lo": "7.5"}, {"name": "M:0.c"}]},
        "swap": {"slots": [{"block": "M"}]}})
    );
    // パネルの玉の表（行の並び）
    let mut z = json!({"lenses": [{"name": "L1", "preset": "L1"}]});
    rename_vars(&mut z, "L1", "M");
    assert_eq!(z, json!({"lenses": [{"name": "M", "preset": "L1"}]}));
    assert!(names_block(&json!({"swap": {"vars": ["A.t=1:3"]}}), "A"));
    assert!(!names_block(&json!({"swap": {"vars": ["AB.t"]}}), "A"));
}

#[test]
fn face_numbers_follow_and_removed_faces_drop() {
    let mut x = json!({
        "optimize": {"vars": [{"name": "L1:0.c"}, {"name": "L1:1.c", "lo": 0}, {"name": "L1:2.k"},
            {"name": "L2:1.c"}, {"name": "L1.tilt/0"}]},
        "swap": {"vars": ["L1:1.t=1:2", "L1:2.t"]},
        "tolerance": {"compensators": ["L1:2.t", {"param": "L1:1.c"}]},
        "t2": {"compensators": "L1:1.t"},
        "t3": {"compensators": "L1:2.t=-1:1"},
    });
    // 面 1 を消す
    let map = |i: usize| match i {
        0 => Some(0),
        1 => None,
        i => Some(i - 1),
    };
    let gone = renumber_vars(&mut x, "L1", &map);
    assert_eq!(gone, ["L1:1.c", "L1:1.t=1:2", "L1:1.c", "L1:1.t"]);
    assert_eq!(
        x,
        json!({
            "optimize": {"vars": [{"name": "L1:0.c"}, {"name": "L1:1.k"}, {"name": "L2:1.c"},
                {"name": "L1.tilt/0"}]},
            "swap": {"vars": ["L1:1.t"]},
            "tolerance": {"compensators": ["L1:1.t"]},
            "t2": {},
            "t3": {"compensators": "L1:1.t=-1:1"},
        })
    );
}
