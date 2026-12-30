//! 文書 1 つ（[`Doc`]）と、保存する JSON（[`doc_save`]）

use lensbench_docedit::board::{Board, Keep};
use lensbench_docedit::doc::Doc;
use lensbench_docedit::doc_save;
use lensbench_project::doc_ops::DocOp;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn example(name: &str) -> (Value, PathBuf) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let t = std::fs::read_to_string(dir.join(name)).unwrap();
    (serde_json::from_str(&t).unwrap(), dir)
}

/// 開いた文書を保存の形で書いて読み直すと、正も見え方も同じ（作業の保存の serde も）
#[test]
fn the_saved_form_reads_back() {
    for f in [
        "P3_fold.json",
        "P8_catalog_two.json",
        "P17_zoom_three_groups.json",
    ] {
        let (v, dir) = example(f);
        let d = Doc::open(&v, &dir, None).unwrap();
        let id = d.base_rows().ids()[0].clone();
        let d = d.viewed(|v| v.set_lock(&id, true, false));
        assert!(Doc::of_file(&d.file()).unwrap() == d, "{f}");
        let kept: Doc = serde_json::from_value(serde_json::to_value(&d).unwrap()).unwrap();
        assert!(kept == d, "{f}");
        assert!(!d.is_empty(), "{f}");
    }
}

/// 要素を 2 つ足す: 操作は順に当てられ、最初に足した id と、ロックする id を返す
#[test]
fn placing_returns_the_ids() {
    use lensbench_docedit::elem::prelude::*;
    use lensbench_docedit::elem::ElemKind;
    use lensbench_docedit::fig_edit::FigEdit;
    let (v, dir) = example("P8_catalog_two.json");
    let d = Doc::open(&v, &dir, None).unwrap();
    let add = |lock| {
        let k = ElemKind::Plate;
        let place = lensbench_docedit::selection::Place::End;
        lensbench_docedit::fig_edit::add_edits(
            &d.base_rows(),
            place,
            lensbench_project::Block::new(k),
            k.new_air(),
            lock,
        )
        .0
    };
    let edits: Vec<FigEdit> = [add(false), add(true)].concat();
    let p = d.place(&edits).unwrap();
    let old = d.base_rows().ids();
    let e = d.apply(&p.ops).unwrap();
    let new: Vec<String> = e
        .base_rows()
        .ids()
        .into_iter()
        .filter(|i| !old.contains(i))
        .collect();
    assert_eq!(new.len(), 2);
    assert!(new.contains(p.added.as_ref().unwrap()));
    assert_eq!(p.locks.len(), 1);
    assert!(new.contains(&p.locks[0]) && p.added.as_ref() != p.locks.first());
}

/// 壊れた作業の保存は空の文書
#[test]
fn broken_work_is_an_empty_document() {
    assert!(Doc::of_stored(&json!({"blocks": 3})) == Doc::default());
    assert!(Doc::default().is_empty());
}

/// 操作は、見え方を渡さなければ今の見え方を合わせる（消した要素のロックは外れる）、渡せばそれを使う
#[test]
fn operations_carry_the_view() {
    let (v, dir) = example("P8_catalog_two.json");
    let d = Doc::open(&v, &dir, None).unwrap();
    let ids = d.base_rows().ids();
    let d = d.viewed(|v| {
        v.set_lock(&ids[0], true, false);
        v.set_lock(&ids[1], true, false);
    });
    let gone = [DocOp::RemoveBlock {
        block: ids[0].clone(),
        air: false,
    }];
    let e = d.apply(&gone).unwrap();
    assert_eq!(e.view.locked, [ids[1].clone()]);
    let e = d.apply_with(&gone, Some(&Default::default())).unwrap();
    assert!(e.view.locked.is_empty());
    assert!(d.apply(&[]).unwrap() == d);
}

/// 保存先のフォルダの中のファイルは相対パスで（控えの文書も）。パネルの設定は項目ごとに足し、ボードは `gui.board`
#[test]
fn the_file_has_relative_paths_settings_and_the_board() {
    // Windows ではドライブの無いパスは絶対パスでないので、OS で絶対になる根を使う
    let root = if cfg!(windows) { "C:" } else { "" };
    let (w, inside, outside) = (
        format!("{root}/w"),
        format!("{root}/w/a/c.csv"),
        format!("{root}/x/c.csv"),
    );
    let doc = json!({
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 2},
        "coating_tables": [inside, outside],
        "blocks": [{"type": "stop", "id": "S", "semi": 2}, {"type": "air", "t": 5}],
    });
    let d = Doc::of_file(&doc).unwrap();
    let mut board = Board::default();
    board.keeps.push(Keep {
        name: "A".into(),
        project: d.file(),
    });
    let design = json!({"optimize": {"n": 3}});
    let at = |dir| doc_save::content(&d, &design, board.clone(), dir);
    let v = at(Some(Path::new(&w)));
    assert_eq!(v["coating_tables"], json!(["a/c.csv", outside]));
    let kept = v.pointer("/gui/board/keeps/0/project/coating_tables");
    assert_eq!(kept, Some(&json!(["a/c.csv", outside])), "{v}");
    assert_eq!(v["design"], design);
    assert_eq!(at(None)["coating_tables"], json!([inside, outside]));
    let plain = doc_save::content(&d, &Value::Null, Board::default(), None);
    assert!(plain.get("design").is_none() && plain.get("gui").is_none());
}

/// 変更の印と、終える前に聞くか
#[test]
fn what_counts_as_unsaved() {
    use doc_save::{dirty, quit_loses};
    // 保存先の無い文書は要素があれば、ある文書は変えていれば
    assert!(dirty(false, None, || false) && !dirty(false, None, || true));
    assert!(dirty(false, Some(false), || true) && !dirty(false, Some(true), || false));
    // 控えを変えていれば、いつも
    assert!(dirty(true, Some(true), || true));
    assert!(quit_loses(true, true) && !quit_loses(true, false) && !quit_loses(false, true));
}

/// 別の状態に切り替えて見ただけの文書は、保存する中身が同じ。値かロックを変えれば違う
#[test]
fn looking_at_another_state_is_not_an_unsaved_change() {
    let (v, dir) = example("P17_zoom_three_groups.json");
    let d = Doc::open(&v, &dir, None).unwrap();
    let other = d.viewed(|v| v.set_state(Some("tele".into())));
    assert!(other != d && other.same_content(&d));
    let id = d.base_rows().ids()[0].clone();
    assert!(!d.viewed(|v| v.set_lock(&id, true, false)).same_content(&d));
    let mut p = (*d.project).clone();
    p.name.push('x');
    let named = Doc {
        project: p.into(),
        ..d.clone()
    };
    assert!(!named.same_content(&d));
}

/// 新しい文書のまま: 要素が無くても、瞳径・波長・視野・名前を変えたら違う。元の値に戻せばまた新しい文書のまま。見ている状態と、
/// 付けたときの言語の名前は数えない
#[test]
fn a_document_with_changed_settings_is_not_new() {
    let new = Doc::default();
    assert!(new.is_new() && new.is_empty());
    assert!(Doc::of_file(&new.file()).unwrap().is_new());
    let set = |d: &Doc, v: Value| {
        let fields = v.as_object().unwrap().clone();
        d.apply(&[DocOp::SetProject { fields, rows: None }])
            .unwrap()
    };
    for (k, v) in [
        ("aperture", json!({"type": "epd", "value": 8.0})),
        (
            "wavelengths",
            json!([{"um": 0.45}, {"um": 0.55}, {"um": 0.65}]),
        ),
        ("fields", json!({"type": "angle", "points": [[0, 5]]})),
        ("object_distance", json!(100.0)),
        ("name", json!("mine")),
    ] {
        let d = set(&new, json!({ k: v }));
        assert!(d.is_empty() && !d.is_new(), "{k}");
        assert!(!Doc::of_file(&d.file()).unwrap().is_new(), "{k}");
        let was = serde_json::to_value(&*new.project).unwrap()[k].clone();
        assert!(set(&d, json!({ k: was })).is_new(), "{k}");
    }
    let is = |saved, d: &Doc| doc_save::dirty(false, saved, || d.is_new());
    assert!(!is(None, &new) && is(None, &set(&new, json!({"name": "mine"}))));
}

/// 要素のロックは中身だけを止める。偏心・チルト・群の移動だけの操作は、「位置も」ロックしたときだけ断る
#[test]
fn a_lock_on_the_contents_leaves_the_place_free() {
    let (v, dir) = example("P17_zoom_three_groups.json");
    let d = Doc::open(&v, &dir, None).unwrap();
    let ops = |v: Value| {
        let fields = v.as_object().unwrap().clone();
        let block = "G3".to_string();
        [
            DocOp::SetBlock {
                block: block.clone(),
                fields: fields.clone(),
            },
            DocOp::SetState {
                state: "mid".into(),
                block: Some(block),
                fields,
                rows: None,
            },
        ]
    };
    let place = ops(json!({"shift": 1.0, "decenter": [0.1, 0.0]}));
    let both = ops(json!({"shift": 1.0, "surface_edits": {}}));
    let lock = |place| d.viewed(|v| v.set_lock("G3", true, place));
    for (doc, op, free) in [
        (&d, &both, true),
        (&lock(false), &place, true),
        (&lock(false), &both, false),
        (&lock(true), &place, false),
    ] {
        for o in op {
            let one = std::slice::from_ref(o);
            assert_eq!(doc.free(one).is_ok(), free, "{o:?}");
        }
    }
}
