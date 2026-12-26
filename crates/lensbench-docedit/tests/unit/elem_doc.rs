//! `lensbench_docedit::elem_doc` の試験: 要素の設定の窓の下書きの読む値と、変えた所の操作の結果の文書が期待値
//! （`tests/data/expect/elem_doc.txt`。組合せの値・組合せに当てた前の当て方と同じだったもの）と同じ（例題の全部）

use super::expect::{digest, docs, group_names, outcome, Expect};
use lensbench_docedit::elem::join::{at_values, clear_at, set_at};
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::{Block, ElemKind};
use lensbench_docedit::elem_doc::ElemDoc;
use lensbench_project::doc_ops::apply;
use lensbench_project::Project;
use serde_json::json;

/// 下書きの 1 つの変更
type Edit = (&'static str, fn(&mut ElemDoc, &Project));

fn edits() -> Vec<Edit> {
    vec![
        ("on", |d, _| d.es.on = !d.es.on),
        ("place", |d, _| {
            d.es.place.decenter[1] += 0.3;
            d.es.place.tilt[0] += 1.0;
        }),
        ("config", |d, _| d.es.config += 1),
        ("clear", |d, _| d.es.clear = true),
        ("air", |d, _| d.air += 1.25),
        ("medium", |d, _| {
            d.medium = if d.medium.is_empty() {
                "1.5".into()
            } else {
                String::new()
            }
        }),
        ("ungroup or group", |d, p| {
            d.group = if d.group.is_empty() {
                group_names(p)
                    .first()
                    .cloned()
                    .map_or(vec!["GX".into()], |g| vec![g])
            } else {
                Vec::new()
            }
        }),
        ("new inner group", |d, _| d.group.push("GY".into())),
        ("reverse", |d, _| {
            let r = d.pick.reversed();
            d.pick.set_reversed(!r)
        }),
        // BS とつなぎの欄（図の下の欄の BS の中身・大域の置き方・合流の先）
        ("bs fields", |d, _| bs_edit(&mut d.pick)),
        ("bs at", |d, _| at_edit(&mut d.pick)),
        ("bs detach", |d, _| detach(&mut d.pick)),
        ("join", |d, p| join_edit(&mut d.pick, p)),
    ]
}

/// BS の欄の値を変える（分ける面の傾き・くさび・裏で分ける・ほかの面と面ごとの膜・反射の向き・分岐比）
fn bs_edit(p: &mut Block) {
    if p.kind() != ElemKind::Splitter {
        return;
    }
    let mut b = p.bs();
    b.bs_angle[0] += 1.0;
    b.bs_angle[1] -= 0.5;
    b.wedge[0] += 0.25;
    b.split_back = !b.split_back;
    b.ar = if b.ar.is_empty() {
        "AR1".into()
    } else {
        String::new()
    };
    b.faces.insert("a".into(), "AR2".into());
    b.bs_flip = !b.bs_flip;
    b.ratio = 0.3;
    p.set_bs(&b);
}

/// BS を大域の座標に置く・置いたのを外す
fn at_edit(p: &mut Block) {
    if p.kind() != ElemKind::Splitter {
        return;
    }
    match at_values(p) {
        Some(_) => clear_at(p),
        None => set_at(p, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
    }
}

/// カタログの BS をカタログから外す（読めなければ変えない）
fn detach(p: &mut Block) {
    let _ = p.detach_splitter();
}

/// 合流の先を最初の BS の口 B にする
fn join_edit(p: &mut Block, doc: &Project) {
    if !p.is_join() {
        return;
    }
    if let Some(bs) = splitter_ids(doc).first() {
        p.set_join(bs, "b");
    }
}

/// 文書の BS の id（群の中・口の先も、並びの順）
fn splitter_ids(p: &Project) -> Vec<String> {
    fn walk(bs: &[Block], out: &mut Vec<String>) {
        for b in bs {
            match b {
                Block::Group { blocks, .. } => walk(blocks, out),
                Block::Splitter { id, spec, .. } => {
                    out.push(id.clone());
                    for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(l, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&p.blocks, &mut out);
    out
}

/// 文書のブロックの id（群の中・口の先も、並びの順）
fn block_ids(p: &Project) -> Vec<String> {
    fn walk(bs: &[Block], out: &mut Vec<String>) {
        for b in bs {
            // 検出器は要素の欄に出さない
            if !b.id().is_empty() && !matches!(b, Block::Detector(_)) {
                out.push(b.id().to_string());
            }
            match b {
                Block::Group { blocks, .. } => walk(blocks, out),
                Block::Splitter { spec, .. } => {
                    for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(l, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&p.blocks, &mut out);
    out
}

/// 要素の欄の下書きの読む値と変更の操作の結果が期待値と同じ（例題と BS の照合の系の、全部の id のある要素・全部の
/// 状態。分岐した BS を群に入れた系も）
#[test]
fn elem_doc_gives_the_expected_documents() {
    let mut ex = Expect::new("elem_doc");
    let mut moved = 0;
    for (f, p) in docs(
        &["examples/projects", "tests/splitter"],
        &["crates/lensbench-docedit/tests/data/bs_in_group.json"],
    ) {
        let states: Vec<Option<String>> = std::iter::once(None)
            .chain(p.state_names().into_iter().map(|n| Some(n.to_string())))
            .collect();
        for id in block_ids(&p) {
            for st in &states {
                let st = st.as_deref();
                let Some(d0) = ElemDoc::read(&p, st, &id) else {
                    continue;
                };
                let at = format!("{f} {id} {st:?}");
                // 読む値
                let read = format!("{:?} {} {:?} {:?}", d0.es, d0.air, d0.medium, d0.group);
                ex.line(format!("{at} read"), digest(&read));
                let pk = &d0.pick;
                for (what, de) in edits() {
                    if (what == "config" && pk.kind() != ElemKind::ZmxRange)
                        || (what == "clear" && !d0.es.own)
                        || ((what == "air" || what == "medium") && !d0.air_gap)
                        || (what == "reverse" && !pk.can_reverse())
                        || (what == "on" && !pk.kind().has_on())
                    {
                        continue;
                    }
                    let mut d = d0.clone();
                    de(&mut d, &p);
                    let r = d.ops(&d0, &p, st).and_then(|ops| apply(&p, &ops));
                    moved += usize::from(r.as_ref().is_ok_and(|q| q != &p));
                    ex.line(format!("{at} {what}"), outcome(&r));
                }
            }
        }
    }
    assert!(ex.len() > 500 && moved > 500, "{} {moved}", ex.len());
    ex.check();
}

/// 面の並びの行の種類を変える・足す・消すと、ほかの所から座標ブレークを指す参照（ほかの要素のピックアップ・`glrs`・
/// 状態の座標ブレークの上書き）も付け替える（結果は期待値と同じ）
#[test]
fn coordinate_break_references_follow_row_changes() {
    use lensbench_docedit::elem::SurfKind;
    let cb = json!({"coordinate_break": {"decenter": [0.5, 0], "tilt": [0, 0, 0]}, "t": 1});
    let v = json!({
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            {"type": "stop", "semi": 2},
            {"type": "air", "t": 2},
            {"type": "surfaces", "id": "S", "surfaces": [{"t": 1}, cb, {"t": 1}, cb]},
            {"type": "air", "t": 2},
            {"type": "surfaces", "id": "T", "surfaces": [cb, {"t": 1}],
             "surface_ops": [{"op": "add_pickup",
                 "dst": {"block": "T", "surface": 0, "coordbrk": true},
                 "src": {"block": "S", "surface": 1, "coordbrk": true}, "what": "p1"}]},
            {"type": "air", "t": 2}
        ],
        "glrs": {"block": "S", "surface": 1, "coordbrk": true},
        "states": [{"name": "A", "set": {"S": {"surface_edits": [
            {"coordinate_break": 1, "set": {"t": 0.2}},
            {"surface": 1, "set": {"t": 0.3}}
        ]}}}]
    });
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let p = lensbench_docedit::doc_open::open(&v, dir).unwrap();
    // (名前, 行の種類を変える, 足す行, 消す行)
    type Change = (
        &'static str,
        Option<(usize, SurfKind)>,
        Option<usize>,
        Option<usize>,
    );
    let changes: [Change; 4] = [
        ("face to cb", Some((0, SurfKind::Coordbrk)), None, None),
        ("cb to face", Some((1, SurfKind::Standard)), None, None),
        ("remove cb 0", None, None, Some(1)),
        ("add before row 0", None, Some(0), None),
    ];
    let mut ex = Expect::new("elem_doc_cb_refs");
    for (what, kind, add, del) in changes {
        let d0 = ElemDoc::read(&p, None, "S").unwrap();
        let mut d = d0.clone();
        let pk: &mut Block = &mut d.pick;
        let before: Vec<bool> = pk
            .surf_rows()
            .iter()
            .map(|r| r.kind == SurfKind::Coordbrk)
            .collect();
        let mut rows = pk.surf_rows();
        if let Some((i, k)) = kind {
            rows[i].kind = k;
        }
        if let Some(i) = add {
            rows.insert(i, rows[i].clone());
            rows[i].kind = SurfKind::Standard;
        }
        if let Some(i) = del {
            rows.remove(i);
        }
        pk.set_surf_rows(&rows);
        d.remap = Some(pk.rows_changed(&before, add, del).expect(what));
        let y = d
            .ops(&d0, &p, None)
            .and_then(|ops| apply(&p, &ops))
            .unwrap_or_else(|e| panic!("{what}: {e}"));
        assert_ne!(y, p, "{what}");
        ex.line(what, digest(&y));
    }
    ex.check();
}

/// 要素の設定の窓で取り込みの前の群を消すと（欄の ✖）、後ろの群を番号で指すピックアップとマルチコンフィグの表の行も
/// 1 つ前へ付け替わる（群の id で指す状態の値はそのまま）
#[test]
fn removing_an_import_group_renumbers_its_references() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let z = root.join("tests/refs/A0/system.zmx").display().to_string();
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
        "blocks": [{ "type": "import", "id": "Z", "source": { "file": { "path": z } }, "stop": 4,
            "groups": [{ "id": "G1", "from": 1, "to": 2 }, { "id": "G2", "from": 3, "to": 4, "shift": 0.5 }] }],
        "states": [{ "name": "s", "set": { "G2": { "shift": 1.0 } },
            "picks": [{ "to": { "block": "Z", "item": "groups/1/shift" } }] }] });
    let mut p = lensbench_docedit::doc_open::open(&v, &root).unwrap();
    // 見え方は GUI が当てるときに文書へ入れる（`GuiView::apply_with`）
    p.gui = Some(json!({ "view": { "mc_order": [["Z", "zshift:1"]] } }));
    let d0 = ElemDoc::read(&p, None, "Z").unwrap();
    let mut d = d0.clone();
    d.pick.with_zgroups(|gs| gs.remove(0));
    let y = apply(&p, &d.ops(&d0, &p, None).unwrap()).unwrap();
    let y = serde_json::to_value(&y).unwrap();
    assert_eq!(y["blocks"][0]["groups"][0]["id"], "G2");
    assert_eq!(
        y["states"][0]["picks"],
        json!([{ "to": { "block": "Z", "item": "groups/0/shift" } }])
    );
    assert_eq!(y["states"][0]["set"], json!({ "G2": { "shift": 1.0 } }));
    assert_eq!(y["gui"]["view"]["mc_order"], json!([["Z", "zshift:0"]]));
}

/// 名前を変えると、状態・ピックアップ・設計の変数・機構部品・ロックなど名前で指す所の全部が付いて行き、使えない名前は断る
#[test]
fn a_rename_takes_every_reference_along() {
    use lensbench_docedit::elem_doc::rename_ops;
    let lens = |id: &str| json!({"type": "lens", "id": id, "source": {"surfaces": [{"radius": 50.0, "t": 3.0, "medium": 1.5}, {}]}});
    let v = json!({
        "aperture": {"type": "epd", "value": 4.0},
        "wavelengths": [{"um": 0.5876}],
        "blocks": [
            lens("L1"), {"type": "air", "t": 5.0},
            {"type": "group", "id": "G", "blocks": [lens("L2"), {"type": "air", "t": 2.0}, lens("L3")]},
            {"type": "air", "t": 9.0},
        ],
        "states": [{"name": "s", "set": {"L1": {"decenter": [0.1, 0.0]}, "G": {"shift": 1.0}}}],
        "mechanics": [
            {"name": "tube", "source": {"user": {"path": "parts.json", "item": "T"}},
             "on": {"block": "L1"}, "holds": ["L1", "L2"]},
            {"name": "cap", "source": {"user": {"path": "parts.json", "item": "C"}}, "after": "tube"},
        ],
    });
    let mut p = lensbench_docedit::doc_open::open(&v, "/".as_ref()).unwrap();
    // 設計の設定は、開くとパネルへ移るので後で入れる
    p.design.optimize = Some(json!({"vars": ["L1.c", "G.shift", "L1_air.t"]}));
    let old = serde_json::to_string(&p).unwrap();
    assert!(old.contains("L1_air.t"), "{old}");
    let go = |p: &Project, id: &str, to: &str| {
        lensbench_project::doc_ops::apply(p, &rename_ops(p, id, to)?)
    };
    let q = go(&go(&p, "L1", " front ").unwrap(), "G", "zoom").unwrap();
    let new = serde_json::to_string(&q).unwrap();
    // 前の名前はどこにも残らず、ほかは同じ
    let want = old
        .replace("\"L1", "\"front")
        .replace("\"G\"", "\"zoom\"")
        .replace("\"G.", "\"zoom.");
    let read = |t: &str| serde_json::from_str::<serde_json::Value>(t).unwrap();
    assert_eq!(read(&new), read(&want));
    // 戻すと元の文書
    let back = go(&go(&q, "front", "L1").unwrap(), "zoom", "G").unwrap();
    assert_eq!(read(&serde_json::to_string(&back).unwrap()), read(&old));
    assert!(rename_ops(&p, "L1", "L1").unwrap().is_empty());
    for bad in ["", "  ", "a/b", "a:b", "a.b", "12", "L2", "G", "L2_air"] {
        assert!(rename_ops(&p, "L1", bad).is_err(), "{bad:?}");
    }
    assert!(rename_ops(&p, "none", "x").is_err());
}
