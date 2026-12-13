//! `lensbench_combo::port_edit` の試験: BS の分岐の欄の編集の操作が、組合せに当てて書き出した文書と同じになる（前の
//! 当て方、例題の全部）

use lensbench_combo::combo::{Combo, ElemKind, Pick};
use lensbench_combo::port_edit::{port_on_combo, port_ops, PortEdit};
use lensbench_project::doc_ops::{apply, diff as diff_ops};

/// 例題と BS の照合の系の全部の BS で、分岐の入り切り・口の先の空気・足す・消すの操作が組合せに当てた文書と同じ
#[test]
fn port_ops_match_the_combination() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files: Vec<std::path::PathBuf> = ["examples/projects", "tests/splitter"]
        .iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).unwrap())
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    files.push(root.join("crates/lensbench-combo/tests/data/bs_in_group.json"));
    let (mut same, mut both_err) = (0, 0);
    for file in files {
        let f = file.file_stem().unwrap().to_string_lossy().into_owned();
        let Ok(v) =
            serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&file).unwrap())
        else {
            continue;
        };
        let Ok(mut c) = Combo::from_project(&v, file.parent().unwrap()) else {
            continue;
        };
        c.freeze_ids();
        let Ok(p) = c.to_project() else { continue };
        let mut edits = Vec::new();
        for (loc, id) in c.ids_all() {
            let Some(b) = c.get(&loc).filter(|b| b.kind() == ElemKind::Splitter) else {
                continue;
            };
            edits.push(PortEdit::Branch {
                bs: id.clone(),
                on: !b.is_branched(),
            });
            if !b.is_branched() {
                continue;
            }
            for port in 0..3 {
                edits.push(PortEdit::Air {
                    bs: id.clone(),
                    port,
                    t: 12.25,
                });
                let mut m = Pick::new(ElemKind::Mirror);
                m.set_mirror_tilt([0.0; 2]);
                let mut picks = vec![Pick::new(ElemKind::Lens), m];
                // 合流は並びが合流・分岐した BS で終わっていなければ（欄もそのときだけ出す）
                let l = b.ports()[port].elems();
                if !l.last().is_some_and(|p| p.is_join() || p.is_branched()) {
                    picks.push(Pick::join(&id, "d"));
                }
                for pick in picks {
                    edits.push(PortEdit::Add {
                        bs: id.clone(),
                        port,
                        pick: Box::new(pick),
                    });
                }
                for e in b.ports()[port].elems().iter() {
                    edits.push(PortEdit::Remove {
                        bs: id.clone(),
                        port,
                        id: e.id().to_string(),
                    });
                }
            }
        }
        for e in &edits {
            // どの形も文書の操作にできる（組合せの写しの道は無い）
            let ops = port_ops(&p, e).unwrap_or_else(|| panic!("{f} {e:?}"));
            let mut a = c.clone();
            port_on_combo(&mut a, e);
            // 分岐した BS の後に足した要素は口の先へ（組み直しと同じ。しないと書き出しで落ちる）
            a.normalize();
            // 組合せの書き出しは検査しない（往路を戻る鏡の後に足す・合流の入る BS を消すなど）ので、元の文書からの差を
            // 当てて検査を通るものだけ比べる
            let x = a
                .to_project()
                .and_then(|q| diff_ops(&p, &q).and_then(|o| apply(&p, &o)))
                .map(|q| serde_json::to_value(q).unwrap());
            let y = ops
                .and_then(|ops| apply(&p, &ops))
                .map(|q| serde_json::to_value(q).unwrap());
            match (x, y) {
                (Ok(x), Ok(y)) => {
                    assert!(x == y, "{f} {e:?}: {}", diff(&x, &y, String::new()));
                    same += 1;
                    // 分岐を入り切りした後に戻す（群の中の分岐していない BS の分岐を作る形も）
                    let again = Combo::from_project(&y, file.parent().unwrap());
                    if let (PortEdit::Branch { bs, on }, Ok(mut b)) = (e, again) {
                        let back = PortEdit::Branch {
                            bs: bs.clone(),
                            on: !on,
                        };
                        // 組合せは開き直す（前の組合せは文書に出ない値を覚えている。開けない文書は比べない）
                        let q: lensbench_project::Project =
                            serde_json::from_value(y.clone()).unwrap();
                        b.freeze_ids();
                        port_on_combo(&mut b, &back);
                        b.normalize();
                        let x = b
                            .to_project()
                            .and_then(|r| diff_ops(&q, &r).and_then(|o| apply(&q, &o)))
                            .map(|r| serde_json::to_value(r).unwrap());
                        let y = port_ops(&q, &back)
                            .unwrap_or_else(|| panic!("{f} {back:?}"))
                            .and_then(|ops| apply(&q, &ops))
                            .map(|r| serde_json::to_value(r).unwrap());
                        match (x, y) {
                            (Ok(x), Ok(y)) => {
                                assert!(
                                    x == y,
                                    "{f} {e:?} {back:?}: {}",
                                    diff(&x, &y, String::new())
                                );
                                same += 1;
                            }
                            (Err(_), Err(_)) => both_err += 1,
                            (x, y) => panic!("{f} {e:?} {back:?}: {:?} / {:?}", x.err(), y.err()),
                        }
                    }
                }
                (Err(_), Err(_)) => both_err += 1,
                (x, y) => panic!(
                    "{f} {e:?}: {:?} / {:?} {}",
                    x.as_ref().err(),
                    y.err(),
                    x.as_ref()
                        .map(|v| v["blocks"].to_string())
                        .unwrap_or_default()
                ),
            }
        }
    }
    eprintln!("same {same} both refused {both_err}");
    assert!(same > 50, "{same}");
}

fn diff(a: &serde_json::Value, b: &serde_json::Value, at: String) -> String {
    use serde_json::Value as V;
    match (a, b) {
        (V::Object(x), V::Object(y)) => {
            for k in x.keys().chain(y.keys()) {
                match (x.get(k), y.get(k)) {
                    (Some(p), Some(q)) if p == q => {}
                    (Some(p), Some(q)) => return diff(p, q, format!("{at}.{k}")),
                    (p, q) => return format!("{at}.{k}: {p:?} / {q:?}"),
                }
            }
            String::new()
        }
        (V::Array(x), V::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                if p != q {
                    return diff(p, q, format!("{at}[{i}]"));
                }
            }
            String::new()
        }
        _ => format!("{at}: {a} / {b}"),
    }
}

/// 群の中の分岐していない BS の分岐を作る形（群の頭・途中・最後・空気で始まる群・入れ子の群）と、入れ子の群の中の
/// 分岐した BS の分岐をやめる形が、組合せに当てた文書と同じ（BS は群の外へ出る）
#[test]
fn branching_a_splitter_in_a_group_matches_the_combination() {
    use serde_json::json;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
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
    for blocks in cases {
        let mut v = base.clone();
        let mut all = vec![json!({"type": "stop", "semi": 3}), air(10.0)];
        all.extend(blocks);
        v["blocks"] = json!(all);
        let mut c = Combo::from_project(&v, &dir).unwrap();
        c.freeze_ids();
        let p = c.to_project().unwrap();
        let e = PortEdit::Branch {
            bs: "BS".into(),
            on: true,
        };
        let mut a = c.clone();
        port_on_combo(&mut a, &e);
        a.normalize();
        let x = serde_json::to_value(a.to_project().unwrap()).unwrap();
        let ops = port_ops(&p, &e).unwrap().unwrap();
        let y = serde_json::to_value(apply(&p, &ops).unwrap()).unwrap();
        assert!(x == y, "{}", diff(&x, &y, String::new()));
        // BS は群の外（最上位の並び）
        assert!(
            y["blocks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b["id"] == "BS"),
            "{y}"
        );
    }
    // 空気で始まる群の BS（組合せは分岐を作らない）: 群の前の空気は並びに残る
    {
        let mut v = base.clone();
        v["blocks"] = json!([
            json!({"type": "stop", "semi": 3}),
            air(10.0),
            json!({"type": "group", "id": "G", "blocks": [air(3.0), bs.clone(), air(5.0)]}),
            lens("L3"),
            air(7.0)
        ]);
        let p: lensbench_project::Project = serde_json::from_value(v).unwrap();
        let ops = port_ops(
            &p,
            &PortEdit::Branch {
                bs: "BS".into(),
                on: true,
            },
        )
        .unwrap()
        .unwrap();
        let y = serde_json::to_value(apply(&p, &ops).unwrap()).unwrap();
        let ts: Vec<f64> = y["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|b| b["t"].as_f64())
            .collect();
        assert!(ts.contains(&3.0) && y["blocks"][3]["id"] == "BS", "{y}");
    }
    // 中身が BS だけの群を状態が指す: 群を解いて（状態の群の値は落ちる）分岐を作る（組合せと同じ）
    {
        let mut v = base.clone();
        v["blocks"] = json!([
            json!({"type": "stop", "semi": 3}),
            air(10.0),
            json!({"type": "group", "id": "G", "blocks": [bs.clone(), air(5.0)]}),
            lens("L3"),
            air(7.0)
        ]);
        v["states"] = json!([{"name": "s", "set": {"G": {"shift": 0.5}}}]);
        let mut c = Combo::from_project(&v, &dir).unwrap();
        c.freeze_ids();
        let p = c.to_project().unwrap();
        let e = PortEdit::Branch {
            bs: "BS".into(),
            on: true,
        };
        let mut a = c.clone();
        port_on_combo(&mut a, &e);
        a.normalize();
        let x = serde_json::to_value(a.to_project().unwrap()).unwrap();
        let ops = port_ops(&p, &e).unwrap().unwrap();
        let y = serde_json::to_value(apply(&p, &ops).unwrap()).unwrap();
        assert!(x == y, "{}", diff(&x, &y, String::new()));
    }
    // 入れ子の群の中の分岐した BS の分岐をやめる（開いたままの組合せと同じ）
    let mut branched = bs.clone();
    branched["ports"] = json!({"b": [air(30.0), lens("L2"), air(8.0)]});
    for blocks in [
        vec![json!({"type": "group", "id": "G", "blocks": [
            {"type": "group", "id": "H", "blocks": [lens("L1"), air(4.0), branched.clone()]}]})],
        vec![json!({"type": "group", "id": "G", "blocks": [
            lens("L0"), air(2.0), {"type": "group", "id": "H", "blocks": [lens("L1"), air(4.0), branched.clone()]}]})],
    ] {
        let mut v = base.clone();
        let mut all = vec![json!({"type": "stop", "semi": 3}), air(10.0)];
        all.extend(blocks);
        v["blocks"] = json!(all);
        let mut c = Combo::from_project(&v, &dir).unwrap();
        c.freeze_ids();
        let p = c.to_project().unwrap();
        let e = PortEdit::Branch {
            bs: "BS".into(),
            on: false,
        };
        let mut a = c.clone();
        port_on_combo(&mut a, &e);
        a.normalize();
        let x = serde_json::to_value(a.to_project().unwrap()).unwrap();
        let ops = port_ops(&p, &e).unwrap().unwrap();
        let y = serde_json::to_value(apply(&p, &ops).unwrap()).unwrap();
        assert!(x == y, "{}", diff(&x, &y, String::new()));
    }
}
