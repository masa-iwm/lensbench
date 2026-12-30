//! 1 つの文書の芯（[`DocCore`]）の試験: 画面も計算も無しで、文書を変え、系を組んだ返事を手で渡す

use std::path::{Path, PathBuf};

use lensbench_gui_model::combo_doc::{lens_doc, ComboDoc, Snap};
use lensbench_gui_model::doc_core::{norm, norm_serialized, DocCore, DocLoc};
use lensbench_gui_model::lens_data::{Act, Col, Row, Unit};
use lensbench_project::doc_ops::DocOp;
use serde_json::{json, Value};

const FILE: &str = "/work/combo.json";

/// 自作の玉 L1・L2 の文書を開いて組み、保存した所
fn core() -> DocCore {
    let mut c = DocCore::default();
    let p = lens_doc(2.5, 2.0, &[5.0, 5.0]);
    c.doc.put_doc(p, &Default::default()).unwrap();
    c.loc.saved_combo = Snap::of(&c.doc);
    ask(&mut c);
    loaded(&mut c);
    surfaces(&mut c);
    c
}

/// 今の文書を書いて、読み込みを頼む
fn ask(c: &mut DocCore) {
    let p = c.doc.project();
    let k = norm_serialized(&p);
    c.loc.built_combo = Snap::of(&c.doc);
    let seen = (c.doc.gui_view(), c.doc.trail());
    c.loc.remember_or(&p, Some(k), seen);
    c.loc.built = Some(p);
    c.loc.combo_path = Some(FILE.into());
    c.begin_load(Path::new(FILE));
}

/// 組んだ文書（頼んだときの物）の玉の id
fn built_ids(c: &DocCore) -> Vec<String> {
    let m = c.loc.built_combo.get().unwrap().clone();
    ComboDoc::of_mark(m).view().ids().to_vec()
}

/// 読み込みの返事: 玉は 2 面ずつ、物体・絞りの後に並ぶ
fn loaded(c: &mut DocCore) {
    let ids = built_ids(c);
    c.sync_names();
    c.end_load();
    c.loc.file = Some(FILE.into());
    let span = |(k, id): (usize, String)| (id, vec![[2 + 2 * k, 3 + 2 * k]]);
    c.sys.elem_blocks = ids.into_iter().enumerate().map(span).collect();
    let now = c.doc.trail().clone();
    c.sys.name_faces(&now);
}

/// 面の表の返事
fn surfaces(c: &mut DocCore) {
    let row = |t: f64| Row {
        t,
        ..Default::default()
    };
    let rows = vec![row(1.0); 3 + 2 * c.sys.elem_blocks.len()];
    c.sync_names();
    c.put_surfaces(rows, Vec::<Unit>::new());
}

fn ids(c: &DocCore) -> Vec<String> {
    c.doc.view().ids().to_vec()
}

fn radius(j: usize, r: f64) -> Act {
    Act::Edit {
        j,
        col: Col::R,
        value: json!(r),
    }
}

/// 玉 id の後の間隔でなく、玉の値を変える（面の表のほかの所での変更）
fn retouch(c: &mut DocCore, id: &str) {
    let op = DocOp::SetBlock {
        block: id.into(),
        fields: json!({ "decenter": [0.0, 0.1] })
            .as_object()
            .unwrap()
            .clone(),
    };
    c.doc.apply_ops(&[op], None).unwrap();
}

fn remove(c: &mut DocCore, id: &str) {
    let op = DocOp::RemoveBlock {
        block: id.into(),
        air: true,
    };
    c.doc.apply_ops(&[op], None).unwrap();
}

/// 行を使えるのは、読み込みと面の表の両方の返事が、今の文書の物として届いてから
#[test]
fn rows_are_current_only_for_the_document_they_were_built_from() {
    let mut c = core();
    assert!(c.is_built() && c.rows_current() && c.rows_at_doc() && c.serve_doc());
    retouch(&mut c, "L1");
    assert!(!c.is_built() && !c.rows_current());
    ask(&mut c);
    assert!(c.is_built() && !c.rows_current());
    loaded(&mut c);
    // 面の範囲は新しいが、行はまだ前の文書の物
    assert!(!c.rows_current());
    surfaces(&mut c);
    assert!(c.rows_current());
    // 読み込みの間に文書が変わったら、届いた行は古い
    retouch(&mut c, "L2");
    ask(&mut c);
    remove(&mut c, "L1");
    loaded(&mut c);
    surfaces(&mut c);
    assert!(!c.rows_current() && !c.rows_at_doc());
}

/// 面の表からの変更だけで進んだ文書なら、組み直す前の行を続けて使える
#[test]
fn rows_stay_usable_through_edits_made_in_the_table() {
    let mut c = core();
    for _ in 0..2 {
        let from = c.doc.rev;
        let r = 60.0 + from as f64;
        c.doc.edit_truth(|p| p.aperture.value = r);
        let rev = c.doc.rev;
        c.sys.row_step(from, rev);
        assert!(c.rows_current() && !c.rows_at_doc());
    }
    retouch(&mut c, "L1");
    assert!(!c.rows_current());
}

/// 待たせた値は、組み直して番号がずれた同じ面に当てる
#[test]
fn a_held_value_follows_its_surface() {
    let mut c = core();
    // L2 の前の面（行 4）
    assert!(c.hold_rows(&radius(4, 70.0)));
    remove(&mut c, "L1");
    ask(&mut c);
    loaded(&mut c);
    surfaces(&mut c);
    assert_eq!(ids(&c), ["L2"]);
    assert_eq!(c.take_held(), Some(Ok(radius(2, 70.0))));
    assert_eq!(c.take_held(), None);
}

/// 引いている間の値は最後の 1 つだけ待たせ、面が無くなった・状態を替えたら断る。面の値でない操作は預からない
#[test]
fn held_values_are_merged_or_refused() {
    let mut c = core();
    assert!(!c.hold_rows(&Act::Remove("L1".into())));
    // 面の番号の外
    assert!(!c.hold_rows(&radius(99, 1.0)));
    let act = |r: f64| Act::Fields {
        j: 2,
        fields: json!({ "r": r }).as_object().unwrap().clone(),
    };
    assert!(c.hold_rows(&act(70.0)) && c.hold_rows(&act(71.0)));
    let kept = c.sys.held_rows.len();
    assert_eq!(
        kept,
        if act(70.0).replaced_by(&act(71.0)) {
            1
        } else {
            2
        }
    );
    c.sys.held_rows.clear();
    assert!(c.hold_rows(&radius(2, 70.0)));
    remove(&mut c, "L1");
    ask(&mut c);
    loaded(&mut c);
    surfaces(&mut c);
    assert!(c.take_held().unwrap().is_err());
    // 状態を替えた: 同じ面でも書く先が違う
    assert!(c.hold_rows(&radius(2, 70.0)));
    let add = DocOp::AddState {
        state: "S".into(),
        from: None,
        after: None,
    };
    c.doc.apply_ops(&[add], None).unwrap();
    c.doc.edit_view(|v| v.state = Some("S".into()));
    assert!(c.take_held().unwrap().is_err());
}

/// 組めなかった面の表の変更は、続けて変えた分も含めて最後に組めた文書へ戻す
#[test]
fn edits_that_cannot_be_built_are_taken_back_to_the_last_built_document() {
    let mut c = core();
    let was = c.doc.mark();
    for id in ["L1", "L2"] {
        let e = c.row_edit_start();
        remove(&mut c, id);
        c.row_edit_done(e);
        if id == "L1" {
            ask(&mut c);
        }
    }
    assert!(c.fail_load());
    // 続きの変更をまだ組んでいない: その返事で決める
    assert!(c.rows_failed("why", true).is_none());
    assert!(c.rows_failed("why", false).is_none());
    assert!(c.behind() && c.rows_refusal(false).contains("why"));
    assert!(!c.rows_refusal(true).contains("why"));
    ask(&mut c);
    assert!(c.fail_load());
    let b = c.rows_failed("why", false).expect("both edits");
    assert!(b.text.contains("why") && b.before == was);
    // ほかの所での変更が続いていれば残す
    c.doc.put_mark(was).unwrap();
    let e = c.row_edit_start();
    remove(&mut c, "L1");
    c.row_edit_done(e);
    retouch(&mut c, "L2");
    ask(&mut c);
    assert!(c.fail_load() && c.rows_failed("why", false).is_none());
}

/// 当てられなかった理由は、組み終わってから 1 度だけ出し直す。間に文書が変わっていれば出さない
#[test]
fn a_refusal_is_shown_again_once_the_system_is_built() {
    let mut c = core();
    retouch(&mut c, "L1");
    c.keep_refusal("why".into());
    assert_eq!(c.take_refusal(false), None);
    ask(&mut c);
    assert_eq!(c.take_refusal(true), None);
    assert_eq!(c.take_refusal(false).as_deref(), Some("why"));
    assert_eq!(c.take_refusal(false), None);
    c.keep_refusal("why".into());
    retouch(&mut c, "L2");
    assert_eq!(c.take_refusal(false), None);
    assert!(c.sys.paste_refused.is_none());
}

/// serve の場の文書: 最後に組んだ文書なら追わず、前に組んだ文書なら組んだときの見え方で戻す
#[test]
fn a_document_from_the_session_gets_the_view_it_was_built_with() {
    let work = PathBuf::from("/work");
    let mut c = core();
    let first = c.doc.project();
    assert!(c.mark_of(&first, &work, true).is_none());
    assert!(c.mark_of(&Value::Null, &work, false).is_none());
    c.doc.edit_view(|v| v.set_lock("L1", true, false));
    remove(&mut c, "L2");
    ask(&mut c);
    let m = c.mark_of(&first, &work, true).expect("another document");
    assert!(!m.view.is_locked("L1"));
    // 見え方は今のまま、要素は場の文書に
    c.adopt(m).unwrap();
    assert_eq!(ids(&c), ["L1", "L2"]);
    assert!(c.doc.gui_view().is_locked("L1"));
    assert_eq!(norm(&c.doc.project()), norm(&first));
}

/// 保存していない変更の印は、保存した中身と比べる。新しい文書のままなら無い
#[test]
fn unsaved_changes_are_told_from_the_saved_document() {
    let new = DocCore::default();
    assert!(new.untouched() && !new.dirty(false) && new.dirty(true));
    let mut c = core();
    assert!(!c.untouched() && !c.dirty(false) && c.dirty(true));
    let was = c.doc.mark();
    retouch(&mut c, "L1");
    assert!(c.dirty(false));
    c.doc.put_mark(was).unwrap();
    assert!(!c.dirty(false));
    assert!(!c.lost_all());
    remove(&mut c, "L1");
    remove(&mut c, "L2");
    assert!(c.doc.view().is_empty());
}

/// 文書を替えて戻すと所在も戻る。読み込んだ系のファイルは呼ぶ側が決め、組んだ文書の見え方の覚えは替えた後も残る
#[test]
fn the_places_of_a_document_come_back_with_it() {
    let mut c = core();
    let first = c.doc.project();
    c.loc.doc_path = Some("/d/a.json".into());
    let was = c.loc.leave();
    assert!(c.loc.doc_path.is_none() && c.loc.file.is_none() && c.loc.built.is_none());
    c.doc.edit_view(|v| v.set_lock("L1", true, false));
    let m = c.mark_of(&first, Path::new("/work"), true).expect("made");
    assert!(!m.view.is_locked("L1"));
    c.loc.file = Some("/d/b.zmx".into());
    assert_eq!(c.loc.rejoin(was), Some(PathBuf::from(FILE)));
    assert_eq!(c.loc.file, Some(PathBuf::from("/d/b.zmx")));
    assert_eq!(c.loc.doc_path, Some(PathBuf::from("/d/a.json")));
    assert!(c.mark_of(&first, Path::new("/work"), true).is_none());
}

/// .zmx から作った組合せは、保存するまで元のファイルの名前を出す
#[test]
fn shown_falls_back_to_the_source() {
    let mut l = DocLoc::default();
    l.file = Some("/tmp/w/combo.json".into());
    l.doc_from = Some("/d/a.zmx".into());
    assert_eq!(l.shown(), Some(&PathBuf::from("/d/a.zmx")));
    l.doc_path = Some("/d/a.json".into());
    assert_eq!(l.shown(), Some(&PathBuf::from("/d/a.json")));
}

/// 比べの鍵は自由な表（状態の系の値）の鍵の順によらず、値が違えば違う（木どうしの比べと同じ）
#[test]
fn doc_key_ignores_key_order() {
    let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/projects/P17_zoom_three_groups.json");
    let p: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
    let with = |sys: Value| {
        let mut q = p.clone();
        q["states"][0]["system"] = sys;
        norm(&q).unwrap()
    };
    let ab = with(json!({ "object_distance": 100.0, "wavelengths": [{ "um": 0.55 }] }));
    let ba = with(json!({ "wavelengths": [{ "um": 0.55 }], "object_distance": 100.0 }));
    let other = with(json!({ "wavelengths": [{ "um": 0.55 }], "object_distance": 100.5 }));
    assert_eq!(ab, ba);
    assert_ne!(ab, other);
    assert_eq!(norm(&p), norm(&p.clone()));
}

#[test]
fn norm_serialized_matches_norm() {
    let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/projects/P17_zoom_three_groups.json");
    let p = lensbench_project::Project::from_json(&std::fs::read_to_string(f).unwrap()).unwrap();
    let v = serde_json::to_value(&p).unwrap();
    assert_eq!(Some(norm_serialized(&v)), norm(&v));
}

/// 群・BS・検出器・surface_edits を含む構成でも、norm_serialized(&doc.project()) と norm が一致する
#[test]
fn norm_serialized_matches_norm_with_complex_blocks() {
    let raw = json!({
        "wavelengths": [{ "um": 0.5875618 }],
        "aperture": { "type": "epd", "value": 4.0 },
        "blocks": [
            { "type": "stop", "semi": 2.0 },
            { "type": "air", "t": 5.0 },
            {
                "type": "group",
                "id": "G1",
                "blocks": [
                    {
                        "type": "lens",
                        "id": "L1",
                        "source": {
                            "surfaces": [
                                { "radius": 40.0, "t": 4.0, "medium": "N-BK7", "semi": 8.0 },
                                { "radius": -60.0, "semi": 8.0 }
                            ]
                        },
                        "surface_edits": [
                            { "surface": 0, "set": { "radius": 42.0 } }
                        ]
                    },
                    { "type": "air", "id": "A1", "t": 3.0 }
                ]
            },
            {
                "type": "splitter",
                "id": "BS1",
                "form": "cube",
                "size": 20.0,
                "glass": "N-BK7",
                "angle": [45.0, 0.0],
                "arm": "r",
                "ports": {
                    "b": [
                        { "type": "air", "t": 15.0 },
                        {
                            "type": "camera",
                            "id": "DET_B",
                            "sensor": { "pixel_um": 5.0, "pixels": [16, 16], "qe": 0.6 }
                        }
                    ],
                    "c": [
                        { "type": "air", "t": 25.0 },
                        {
                            "type": "camera",
                            "id": "DET_MAIN",
                            "sensor": { "pixel_um": 5.0, "pixels": [32, 32], "qe": 0.6 }
                        }
                    ]
                }
            }
        ]
    });
    let mut doc = ComboDoc::of_json(&raw, std::path::Path::new("."));
    let proj_val = doc.project();
    assert_eq!(Some(norm_serialized(&proj_val)), norm(&proj_val));
    let mut with_extra = proj_val.clone();
    with_extra["blocks"][2]["blocks"][0]["unknown_extra"] = json!(123);
    assert_eq!(norm(&proj_val), norm(&with_extra));
}
