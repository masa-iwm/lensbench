//! `lensbench_docedit::port_edit` の試験: BS の分岐の欄の編集の操作の結果の文書が期待値（`tests/data/expect/`。組合せに
//! 当てた前の当て方と同じだったもの）と同じ（例題と BS の照合の系の全部）

use super::expect::{docs, outcome, Expect};
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::{Block, ElemKind};
use lensbench_docedit::port_edit::{lost_elems, port_ops, PortEdit};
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

/// 分岐していない BS だけの文書で分岐を作ったもの（口 B・C・D の先は空気だけ）。rest は BS の後のブロック
fn branched(rest: Vec<serde_json::Value>) -> Project {
    let mut blocks = vec![
        serde_json::json!({"type": "splitter", "id": "BS", "form": "cube", "size": 10, "glass": "N-BK7"}),
    ];
    blocks.extend(rest);
    let p = Project::from_json(
        &serde_json::json!({"wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
            "blocks": blocks})
        .to_string(),
    )
    .unwrap();
    edit(&p, &branch(true))
}

fn branch(on: bool) -> PortEdit {
    PortEdit::Branch {
        bs: "BS".into(),
        on,
    }
}

fn edit(p: &Project, e: &PortEdit) -> Project {
    apply(p, &port_ops(p, e).unwrap().unwrap()).unwrap()
}

/// 口の先の並びを、要素は id、空気は厚さで
fn arms(p: &Project) -> [Vec<String>; 3] {
    let Some(Block::Splitter { spec, .. }) = p.blocks.iter().find(|b| b.id() == "BS") else {
        panic!("BS");
    };
    [&spec.ports.b, &spec.ports.c, &spec.ports.d].map(|l| {
        l.iter()
            .map(|b| match b {
                Block::Air { t, .. } => t.to_string(),
                b => b.id().to_string(),
            })
            .collect()
    })
}

fn returning() -> Block {
    let mut m = Block::new(ElemKind::Mirror);
    m.set_mirror_tilt([0.0; 2]);
    let back = lensbench_docedit::elem::MirrorData {
        back: true,
        ..m.mirror()
    };
    m.set_mirror(back);
    m
}

fn add(port: usize, pick: Block) -> PortEdit {
    PortEdit::Add {
        bs: "BS".into(),
        port,
        pick: Box::new(pick),
        air: 5.0,
    }
}

/// 往路を戻る鏡は、口の先の頭の空気の後（並びの最後）に入り、後ろに空気を残さない。両方の腕に足せる。並びの最後の検出器は
/// 戻る光の出る口 D の先へ移り、分岐をやめると鏡の後へ戻る
#[test]
fn a_returning_mirror_ends_the_row() {
    let p = branched(vec![serde_json::json!({"type": "air", "t": 10})]);
    let q = edit(&edit(&p, &add(0, returning())), &add(1, returning()));
    let [b, c, d] = arms(&q);
    assert_eq!((b.len(), c.len(), d.len()), (2, 2, 1), "{b:?} {c:?} {d:?}");
    assert_eq!((b[0].as_str(), c[0].as_str()), ("10", "20"));
    assert!(b[1].starts_with('M') && c[1].starts_with('M') && b[1] != c[1]);
    // 先に別の要素があれば、その後の空気の後
    let lens = edit(&p, &add(0, Block::new(ElemKind::Lens)));
    let [b, ..] = arms(&edit(&lens, &add(0, returning())));
    assert_eq!((b.len(), b[2].as_str()), (4, "5"), "{b:?}");
    // 空気の無い口の先には、鏡の前に空気を置く
    let mut bare = p.clone();
    if let Some(Block::Splitter { spec, .. }) = bare.blocks.last_mut() {
        spec.ports.c.clear();
    }
    let [_, c, _] = arms(&edit(&bare, &add(1, returning())));
    assert_eq!((c.len(), c[0].as_str()), (2, "5"), "{c:?}");
    // 検出器で終わる並び
    let air = serde_json::json!({"type": "air", "t": 7});
    let cam = serde_json::json!({"type": "camera", "id": "cam",
        "sensor": {"pixel_um": 5, "pixels": [10, 10], "qe": 1}});
    let q = edit(&branched(vec![air, cam]), &add(0, returning()));
    let [b, _, d] = arms(&q);
    assert_eq!(
        (b.len(), d.as_slice()),
        (2, &["20".into(), "cam".into()][..])
    );
    assert!(lost_elems(&q, &branch(false)).is_empty());
    let off = edit(&q, &branch(false));
    let ids: Vec<&str> = off.blocks.iter().map(Block::id).collect();
    assert_eq!(ids, ["BS", "", b[1].as_str(), "", "cam"]);
}

/// 口の先に置いた鏡を、欄で「往路を戻る」に替えられる: 後ろの空気は外れる（最上位の並びの鏡の後の空気は残る）
#[test]
fn a_mirror_beyond_a_port_can_be_made_to_return() {
    use lensbench_docedit::elem_doc::ElemDoc;
    let make = |p: &Project, id: &str| {
        let e = ElemDoc::read(p, None, id).unwrap();
        let mut f = e.clone();
        f.pick.set_mirror(lensbench_docedit::elem::MirrorData {
            back: true,
            ..f.pick.mirror()
        });
        apply(p, &f.ops(&e, p, None).unwrap()).unwrap()
    };
    let mut flat = Block::new(ElemKind::Mirror);
    flat.set_mirror_tilt([0.0; 2]);
    let p = edit(&branched(vec![]), &add(1, flat));
    let [_, c, _] = arms(&p);
    assert_eq!(c.len(), 3, "{c:?}");
    let [_, c2, _] = arms(&make(&p, &c[1]));
    assert_eq!(c2, c[..2]);
    let top = Project::from_json(
        r#"{"wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4}, "blocks": [
            {"type": "air", "t": 5}, {"type": "mirror", "id": "M", "surface": {"semi": 5}}, {"type": "air", "t": 9}]}"#,
    )
    .unwrap();
    assert_eq!(make(&top, "M").blocks.len(), 3);
}

/// 分岐をやめると消える要素（既定でない口の先。入れ子の BS の口の先も）を数え、当てた文書に持たせる
#[test]
fn removing_the_branch_tells_what_goes() {
    let p = edit(&branched(vec![]), &add(0, returning()));
    let p = edit(&p, &add(1, Block::new(ElemKind::Lens)));
    let p = edit(&p, &add(1, returning()));
    let [b, c, _] = arms(&p);
    let gone = [c[1].clone(), c[3].clone()];
    assert_eq!(lost_elems(&p, &branch(false)), gone);
    assert!(lost_elems(&p, &add(0, Block::new(ElemKind::Lens))).is_empty());
    let d = lensbench_docedit::doc::Doc::new(p, &Default::default()).unwrap();
    let q = d.port_edit(&branch(false)).unwrap();
    assert_eq!(q.lost, gone);
    let left: Vec<&str> = q.project.blocks.iter().map(Block::id).collect();
    assert!(left.contains(&b[1].as_str()) && !left.contains(&gone[0].as_str()));
    // 出る口が反射なら、消えるのは口 B の先
    let mut r = p_with_arm_r(&d.project);
    assert_eq!(lost_elems(&r, &branch(false)), [b[1].clone()]);
    r = edit(&r, &branch(false));
    assert!(r.blocks.iter().any(|x| x.id() == gone[1]));
}

/// 今の経路が反射の側の文書
fn p_with_arm_r(p: &Project) -> Project {
    let mut q = p.clone();
    if let Some(Block::Splitter { spec, .. }) = q.blocks.iter_mut().find(|b| b.id() == "BS") {
        spec.arm = lensbench_project::splitter::Arm::R;
    }
    q
}
