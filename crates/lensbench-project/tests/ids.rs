//! ブロックの id の決まり: `/`・`:`・前後の空白を使えない、木の全体で重ならない（読込と展開で誤り、符号 `project.bad_id`）

use lensbench_project::value_at::ValueAt;
use lensbench_project::{expand, Env, Project};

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

/// id の無い群に振る id: `G1`・`G2` … の、文書のほかの id（入れ子の群・BS の口の先も）と重ならない最初の名前を並びの順に
#[test]
fn unnamed_groups_get_ids() {
    let air = r#"{"type": "air", "t": 2}"#;
    let g = |inner: &str| format!(r#"{{"type": "group", "blocks": [{inner}]}}"#);
    let named = format!(
        r#"{{"type": "group", "id": "G1", "blocks": [{}]}}"#,
        lens("A")
    );
    let blocks = format!(
        "[{}, {air}, {}, {air}, {}, {air}, {}]",
        lens("G2"),
        g(&g(&lens("B"))),
        named,
        g(&lens("C"))
    );
    let mut p = read(&blocks).unwrap();
    assert_eq!(lensbench_project::name_groups(&mut p.blocks), 3);
    let ids: Vec<&str> = [2, 6]
        .iter()
        .map(|&k| p.blocks[k].id())
        .chain(match &p.blocks[2] {
            lensbench_project::Block::Group { blocks, .. } => Some(blocks[0].id()),
            _ => None,
        })
        .collect();
    assert_eq!(ids, ["G3", "G5", "G4"]);
    // 振った後はもう振らない（開き直しても id は変わらない）
    assert_eq!(lensbench_project::name_groups(&mut p.blocks), 0);
}

/// 文書に id の無い空気も、前の要素の id に `_air` を付けた名前で引ける。名前は面に付いて行く。群の終わりの空気・同じ名前の
/// 要素があるとき（`#2`）も同じ。画面に出すパラメータの名前は番号のまま、付けた名前は書き出しと展開の一覧に出ない
#[test]
fn unnamed_airs_answer_to_their_owner() {
    let air = |t: f64| format!(r#"{{"type": "air", "t": {t}}}"#);
    let group = format!(
        r#"{{"type": "group", "id": "G", "blocks": [{}, {}]}}"#,
        lens("B"),
        air(3.0)
    );
    let stop = r#"{"type": "stop", "semi": 2}"#;
    let named = r#"{"type": "air", "id": "C_air", "t": 5}"#;
    let (a, c) = (format!("{}, {}", lens("A"), air(2.0)), lens("C"));
    let end = format!("{}, {named}", lens("D"));
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let env = Env {
        step_files: None,
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    };
    for blocks in [
        format!("[{stop}, {a}, {group}, {c}, {}, {end}]", air(4.0)),
        format!("[{stop}, {group}, {c}, {}, {a}, {end}]", air(4.0)),
    ] {
        let e = expand(&read(&blocks).unwrap(), &env, &Default::default()).unwrap();
        for (name, t) in [
            ("A_air.t", 2.0),
            ("B_air.t", 3.0),
            ("C_air#2.t", 4.0),
            ("C_air.t", 5.0),
        ] {
            let p = e.system.param(name).unwrap();
            assert_eq!(e.system.get_param(p).unwrap(), t, "{name}: {blocks}");
            let shown = e.system.param_name(p);
            assert_eq!(shown == name, name == "C_air.t", "{name} {shown}");
        }
        assert!(e.system.param("G_air.t").is_err());
        let gaps: Vec<&str> = e.gaps.iter().map(|g| g.0.as_str()).collect();
        assert_eq!(gaps, ["C_air"]);
    }
}
