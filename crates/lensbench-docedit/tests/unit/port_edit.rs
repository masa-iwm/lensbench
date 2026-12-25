//! `lensbench_docedit::port_edit` の試験: BS の分岐の欄の編集の操作の結果の文書が期待値（`tests/data/expect/`。組合せに
//! 当てた前の当て方と同じだったもの）と同じ（例題と BS の照合の系の全部）

use super::expect::{docs, outcome, Expect};
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::{Block, ElemKind};
use lensbench_docedit::port_edit::{port_ops, PortEdit};
use lensbench_project::doc_ops::apply;
use lensbench_project::Project;

/// 文書の BS（群の中・口の先も）
fn splitters(bs: &[Block], out: &mut Vec<Block>) {
    for b in bs {
        match b {
            Block::Group { blocks, .. } => splitters(blocks, out),
            Block::Splitter { spec, .. } => {
                out.push(b.clone());
                for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    splitters(l, out);
                }
            }
            _ => {}
        }
    }
}

/// 例題と BS の照合の系の全部の BS で、分岐の入り切り（と戻す）・口の先の空気・足す・消すの操作の結果が期待値と同じ
#[test]
fn port_ops_give_the_expected_documents() {
    let mut ex = Expect::new("port_ops");
    for (f, p) in docs(
        &["examples/projects", "tests/splitter"],
        &["crates/lensbench-docedit/tests/data/bs_in_group.json"],
    ) {
        let mut found = Vec::new();
        splitters(&p.blocks, &mut found);
        let mut edits = Vec::new();
        for b in &found {
            let Block::Splitter { id, spec, .. } = b else {
                continue;
            };
            let branched = !spec.ports.is_empty();
            edits.push(PortEdit::Branch {
                bs: id.clone(),
                on: !branched,
            });
            if !branched {
                continue;
            }
            for (port, l) in [&spec.ports.b, &spec.ports.c, &spec.ports.d]
                .into_iter()
                .enumerate()
            {
                edits.push(PortEdit::Air {
                    bs: id.clone(),
                    port,
                    t: 12.25,
                });
                let mut m = Block::new(ElemKind::Mirror);
                m.set_mirror_tilt([0.0; 2]);
                let mut picks = vec![Block::new(ElemKind::Lens), m];
                // 合流は並びが合流・分岐した BS で終わっていなければ（欄もそのときだけ出す）
                let elems: Vec<&Block> = l
                    .iter()
                    .filter(|b| !matches!(b, Block::Air { .. }))
                    .collect();
                let ends = elems.last().is_some_and(|b| match b {
                    Block::Join { .. } => true,
                    Block::Splitter { spec, .. } => !spec.ports.is_empty(),
                    _ => false,
                });
                if !ends {
                    picks.push(Block::join(id, "d"));
                }
                for pick in picks {
                    edits.push(PortEdit::Add {
                        bs: id.clone(),
                        port,
                        air: pick.kind().new_air(),
                        pick: Box::new(pick),
                    });
                }
                for e in elems {
                    edits.push(PortEdit::Remove {
                        bs: id.clone(),
                        port,
                        id: e.id().to_string(),
                    });
                }
            }
        }
        for (i, e) in edits.iter().enumerate() {
            // どの形も文書の操作にできる
            let ops = port_ops(&p, e).unwrap_or_else(|| panic!("{f} {e:?}"));
            let r = ops.and_then(|ops| apply(&p, &ops));
            ex.line(format!("{f} {i}"), outcome(&r));
            // 分岐を入り切りした後に戻す（群の中の分岐していない BS の分岐を作る形も）
            if let (PortEdit::Branch { bs, on }, Ok(q)) = (e, &r) {
                let back = PortEdit::Branch {
                    bs: bs.clone(),
                    on: !on,
                };
                let r = port_ops(q, &back)
                    .unwrap_or_else(|| panic!("{f} {back:?}"))
                    .and_then(|ops| apply(q, &ops));
                ex.line(format!("{f} {i} back"), outcome(&r));
            }
        }
    }
    assert!(ex.len() > 50, "{}", ex.len());
    ex.check();
}

/// 群の中の分岐していない BS の分岐を作る形（群の頭・途中・最後・入れ子の群、中身が BS だけの群を状態が指す形）と、
/// 入れ子の群の中の分岐した BS の分岐をやめる形の結果が期待値と同じ。分岐を作った BS は群の外（最上位の並び）へ出る
#[test]
fn branching_a_splitter_in_a_group_gives_the_expected_documents() {
    use serde_json::json;
    let dir = super::expect::root().join("crates/lensbench-docedit/tests/data");
    let base: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("bs_in_group.json")).unwrap())
            .unwrap();
    let lens = |id: &str| {
        json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": 40.0, "semi": 8.0, "t": 4.0, "medium": "N-BK7"}, {"radius": -60.0, "semi": 8.0}]}})
    };
    let bs = json!({"type": "splitter", "id": "BS", "form": "cube", "size": 12, "glass": "N-BK7",
        "coat": "BS3", "ar": "AR2"});
    let air = |t: f64| json!({"type": "air", "t": t});
    let open = |blocks: Vec<serde_json::Value>, states: Option<serde_json::Value>| -> Project {
        let mut v = base.clone();
        let mut all = vec![json!({"type": "stop", "semi": 3}), air(10.0)];
        all.extend(blocks);
        v["blocks"] = json!(all);
        if let Some(s) = states {
            v["states"] = s;
        }
        lensbench_docedit::doc_open::open(&v, &dir).unwrap()
    };
    let mut ex = Expect::new("port_ops_in_group");
    let on = PortEdit::Branch {
        bs: "BS".into(),
        on: true,
    };
    let cases = [
        vec![
            json!({"type": "group", "id": "G", "blocks": [bs, air(5.0), lens("L1"), air(6.0)]}),
            lens("L2"),
            air(7.0),
        ],
        vec![
            json!({"type": "group", "id": "G", "blocks": [lens("L1"), air(4.0), bs, air(5.0), lens("L2"), air(6.0)]}),
            lens("L3"),
            air(7.0),
        ],
        vec![
            json!({"type": "group", "id": "G", "blocks": [lens("L1"), air(4.0), bs, air(5.0)]}),
            lens("L3"),
            air(7.0),
        ],
        vec![
            json!({"type": "group", "id": "G", "blocks": [
            {"type": "group", "id": "H", "blocks": [lens("L1"), air(4.0), bs, air(5.0), lens("L2"), air(6.0)]},
            lens("L3"), air(2.0)]}),
            lens("L4"),
            air(7.0),
        ],
    ];
    for (i, blocks) in cases.into_iter().enumerate() {
        let p = open(blocks, None);
        let q = apply(&p, &port_ops(&p, &on).unwrap().unwrap()).unwrap();
        // BS は群の外（最上位の並び）
        assert!(q.blocks.iter().any(|b| b.id() == "BS"), "{i}");
        ex.line(format!("in group {i}"), super::expect::digest(&q));
    }
    // 中身が BS だけの群を状態が指す: 群を解いて（状態の群の値は落ちる）分岐を作る
    let p = open(
        vec![
            json!({"type": "group", "id": "G", "blocks": [bs.clone(), air(5.0)]}),
            lens("L3"),
            air(7.0),
        ],
        Some(json!([{"name": "s", "set": {"G": {"shift": 0.5}}}])),
    );
    let q = apply(&p, &port_ops(&p, &on).unwrap().unwrap()).unwrap();
    ex.line("group of the splitter only", super::expect::digest(&q));
    // 入れ子の群の中の分岐した BS の分岐をやめる
    let mut branched = bs.clone();
    branched["ports"] = json!({"b": [air(30.0), lens("L2"), air(8.0)]});
    let off = PortEdit::Branch {
        bs: "BS".into(),
        on: false,
    };
    for (i, blocks) in [
        vec![json!({"type": "group", "id": "G", "blocks": [
            {"type": "group", "id": "H", "blocks": [lens("L1"), air(4.0), branched.clone()]}]})],
        vec![json!({"type": "group", "id": "G", "blocks": [
            lens("L0"), air(2.0), {"type": "group", "id": "H", "blocks": [lens("L1"), air(4.0), branched.clone()]}]})],
    ]
    .into_iter()
    .enumerate()
    {
        let p = open(blocks, None);
        let q = apply(&p, &port_ops(&p, &off).unwrap().unwrap()).unwrap();
        ex.line(format!("unbranch {i}"), super::expect::digest(&q));
    }
    ex.check();
    // 空気で始まる群の BS: 群の前の空気は並びに残る
    let mut v = base.clone();
    v["blocks"] = json!([
        json!({"type": "stop", "semi": 3}),
        air(10.0),
        json!({"type": "group", "id": "G", "blocks": [air(3.0), bs.clone(), air(5.0)]}),
        lens("L3"),
        air(7.0)
    ]);
    let p: Project = serde_json::from_value(v).unwrap();
    let y = serde_json::to_value(apply(&p, &port_ops(&p, &on).unwrap().unwrap()).unwrap()).unwrap();
    let ts: Vec<f64> = y["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["t"].as_f64())
        .collect();
    assert!(ts.contains(&3.0) && y["blocks"][3]["id"] == "BS", "{y}");
}

/// 検出器は並びの最後に残る: 口の先に足す要素は検出器の前に入り、分岐を作る・やめると検出器は光の終わる並びへ移る
#[test]
fn the_detector_stays_last() {
    let lens = |id: &str| {
        serde_json::json!({"type": "lens", "id": id, "source": {"surfaces": [
            {"radius": 50, "t": 2, "medium": "N-BK7", "semi": 5}, {"semi": 5}]}})
    };
    let air = serde_json::json!({"type": "air", "t": 20});
    let cam = serde_json::json!({"type": "camera", "id": "cam",
        "sensor": {"pixel_um": 5, "pixels": [10, 10], "qe": 1}});
    let p = Project::from_json(
        &serde_json::json!({
            "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
            "blocks": [{"type": "splitter", "id": "BS", "form": "cube", "size": 10, "glass": "N-BK7"},
                air, lens("L1"), air, cam]
        })
        .to_string(),
    )
    .unwrap();
    let ids = |l: &[Block]| -> Vec<String> {
        let l = l.iter().filter(|b| !matches!(b, Block::Air { .. }));
        l.map(|b| b.id().to_string()).collect()
    };
    let port = |p: &Project, bs: usize| match &p.blocks[bs] {
        Block::Splitter { spec, .. } => spec.ports.b.clone(),
        b => panic!("{b:?}"),
    };
    let edit = |p: &Project, e: PortEdit| apply(p, &port_ops(p, &e).unwrap().unwrap()).unwrap();
    let branch = |on| PortEdit::Branch {
        bs: "BS".into(),
        on,
    };
    let q = edit(&p, branch(true));
    assert_eq!(ids(&q.blocks), ["BS"]);
    assert_eq!(ids(&port(&q, 0)), ["L1", "cam"]);
    let add = |join: bool| PortEdit::Add {
        bs: "BS".into(),
        port: 0,
        pick: Box::new(if join {
            let j = serde_json::json!({"type": "join", "splitter": "BS", "port": "d"});
            serde_json::from_value(j).unwrap()
        } else {
            Block::new(ElemKind::Mirror)
        }),
        air: 5.0,
    };
    let r = edit(&q, add(false));
    let l = port(&r, 0);
    assert_eq!(ids(&l).last().map(String::as_str), Some("cam"));
    assert_eq!(ids(&l).len(), 3);
    assert!(matches!(l[l.len() - 2], Block::Air { t: 5.0, .. }));
    assert!(port_ops(&q, &add(true)).unwrap().is_err());
    let back = edit(&q, branch(false));
    assert_eq!(ids(&back.blocks), ["BS", "L1", "cam"]);
}
