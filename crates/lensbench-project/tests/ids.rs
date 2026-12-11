//! ブロックの id の決まり: `/`・`:`・前後の空白を使えない、木の全体で重ならない（読込と展開で誤り、符号 `project.bad_id`）

use lensbench_project::value_at::ValueAt;
use lensbench_project::Project;

const HEAD: &str = r#""wavelengths": [{"um": 0.5875618}], "glass_catalogs": ["SCHOTT"],
  "aperture": {"type": "epd", "value": 4}, "object_distance": 100,"#;

fn read(blocks: &str) -> Result<Project, lensbench_core::Error> {
    Project::from_json(&format!(r#"{{ {HEAD} "blocks": {blocks} }}"#))
}

fn lens(id: &str) -> String {
    format!(
        r#"{{"type": "lens", "id": {}, "source": {{"surfaces": [
          {{"radius": 40, "t": 4, "medium": "N-BK7", "semi": 8}}, {{"radius": -60, "semi": 8}}]}}}}"#,
        serde_json::to_string(id).unwrap()
    )
}

#[test]
fn bad_ids_are_errors() {
    let stop = r#"{"type": "stop", "semi": 2}"#;
    for (blocks, want) in [
        (
            format!("[{stop}, {}]", lens("T/L2")),
            "can't contain / or :",
        ),
        (format!("[{stop}, {}]", lens("L:1")), "can't contain / or :"),
        (
            format!("[{stop}, {}]", lens(" L1")),
            "can't start or end with a space",
        ),
        (
            format!("[{stop}, {}]", lens("L1 ")),
            "can't start or end with a space",
        ),
        (
            format!("[{stop}, {}, {}]", lens("L1"), lens("L1")),
            "block id L1 is used twice or more",
        ),
        // 群の中・BS の口の先・取り込みの群の id とも重ならない
        (
            format!(
                r#"[{stop}, {}, {{"type": "group", "id": "G", "blocks": [{}]}}]"#,
                lens("L1"),
                lens("L1")
            ),
            "block id L1 is used twice or more",
        ),
        (
            format!(
                r#"[{stop}, {}, {{"type": "splitter", "id": "BS", "form": "ideal", "ports": {{"c": [{}]}}}}]"#,
                lens("L1"),
                lens("L1")
            ),
            "block id L1 is used twice or more",
        ),
        (
            format!(
                r#"[{stop}, {}, {{"type": "import", "id": "T", "source": {{"file": {{"path": "a.zmx"}}}},
                   "groups": [{{"id": "L1", "from": 1, "to": 2}}]}}]"#,
                lens("L1")
            ),
            "block id L1 is used twice or more",
        ),
    ] {
        let e = read(&blocks).map(|_| ()).unwrap_err();
        assert_eq!(e.code(), "project.bad_id", "{blocks}: {e}");
        assert!(e.to_string().contains(want), "{blocks}: {e}");
    }
    // 無名は何個でもよい・id の中の空白と . はよい
    read(&format!(
        r#"[{stop}, {}, {{"type": "air", "t": 1}}, {{"type": "air", "t": 1}}, {}]"#,
        lens("L 1"),
        lens("L.2")
    ))
    .unwrap();
}

/// 取り込みの中のブロックへの道 `T/L2` は、値の住所の今の読み方（最後の `.` と `:` で分ける）のまま block になる
#[test]
fn a_path_reads_as_the_block_of_a_value_address() {
    match "T/L2:1.zern/3".parse::<ValueAt>().unwrap() {
        ValueAt::Face(f) => {
            assert_eq!(
                (f.block.as_str(), f.surface, f.field.as_str(), f.index),
                ("T/L2", 1, "zern", Some(3))
            );
        }
        x => panic!("{x:?}"),
    }
}
