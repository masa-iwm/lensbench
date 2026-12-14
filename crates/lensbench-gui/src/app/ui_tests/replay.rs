//! 操作の記録と流し直し（文書の操作で残し、開き直した App で流し直すと同じ文書になる）

use super::*;
use crate::combo_doc::ComboDoc;
use lensbench_project::doc_ops::DocOp;

/// 経路の要素 k の後の空気（基本の値）を dt だけ変える操作（図の寸法と同じ）
fn air_ops(d: &ComboDoc, k: usize, dt: f64) -> Vec<DocOp> {
    use lensbench_combo::fig_edit::{fig_ops, FigEdit};
    let t = d.truth_ref().unwrap();
    let now = crate::doc_view::DocView::build(t, None, d.gui_view())
        .air(k)
        .unwrap();
    fig_ops(
        t,
        None,
        &FigEdit::Gap {
            k: Some(k),
            t: now + dt,
        },
    )
    .unwrap()
    .unwrap()
}

/// 経路の要素 k の偏心（基本の値）を d だけ動かす操作（要素の欄と同じ）
fn decenter_ops(d: &ComboDoc, k: usize, dd: [f64; 2]) -> Vec<DocOp> {
    use lensbench_combo::elem_doc::ElemDoc;
    let t = d.truth_ref().unwrap();
    let id = d.view().ids()[k].clone();
    let before = ElemDoc::read(t, None, &id).unwrap();
    let mut after = before.clone();
    let x = after.pick.decenter();
    after.pick.set_decenter([x[0] + dd[0], x[1] + dd[1]]);
    after.ops(&before, t, None).unwrap()
}

/// 操作の記録: 欄の書き換え・元に戻す・構成の切り替えを記録してファイルの形にし、開き直した App で流し直すと同じ
/// 組合せになる。流し直す前に今の組合せを記録を始めた時へ戻す
#[test]
fn recorded_operations_replay_to_the_same_combination() {
    let _g = serial();
    let r = root();
    let args = || Args {
        open: Some(r.join("examples/projects/P6_states_focus_group.json")),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    };
    let mut h = harness(args());
    let app = h.state_mut();
    let truth = |app: &mut App| serde_json::to_value(app.c.d.doc.truth().unwrap()).unwrap();
    let start = truth(app);
    assert!(app.update(Msg::Record).is_empty());
    assert!(app.c.rec.is_some());
    // 別の窓から送った書き換え（今の文書に操作 f を当てた写しとの差）
    let edit = |app: &mut App, f: &dyn Fn(&ComboDoc) -> Vec<DocOp>| {
        let mut b = app.c.d.doc.copy();
        let ops = f(&b);
        b.apply_ops(&ops, None).unwrap();
        let e = edit::Edit::between(&app.c.d.doc, &b).expect("changed");
        app.update(Msg::Edit(e));
    };
    edit(app, &|d| air_ops(d, 0, 1.5));
    edit(app, &|d| air_ops(d, 1, 0.25));
    app.update(Msg::Undo(true, 1));
    edit(app, &|d| decenter_ops(d, 0, [1.0, 0.0]));
    app.update(Msg::CycleConfig(false));
    // 返事を待って当たる変更（像面を焦点へ・差し替えの挿入など）は操作の外で文書を変える: 次の操作の前に
    // 変わった所として残り、その後の書き換えより先に当たる
    let ops = air_ops(&app.c.d.doc, 1, 3.0);
    app.c.d.doc.apply_ops(&ops, None).unwrap();
    edit(app, &|d| decenter_ops(d, 1, [0.0, 0.5]));
    // 文書を変えない操作は残らない
    app.update(Msg::Theme(Mode::Light));
    let ops = air_ops(&app.c.d.doc, 0, 0.125);
    app.c.d.doc.apply_ops(&ops, None).unwrap();
    let end = app.c.d.doc.mark_ref();
    let end_doc = truth(app);
    assert_ne!(end_doc, start);
    // やめるときに最後の変更も残る（保存の窓は出さずに中身を取る）
    let mut rec = app.c.rec.take().expect("recording");
    rec.note(&mut app.c.d.doc);
    let rec = rec.file;
    // 構成の切り替えは文書を変えない（見え方の今の状態）ので操作で残る
    let kinds: Vec<&str> = rec
        .ops
        .iter()
        .map(|r| match r {
            record::Rec::Edit { .. } => "edit",
            record::Rec::CycleConfig { .. } => "cycle",
            _ => "other",
        })
        .collect();
    assert_eq!(
        kinds,
        ["edit", "edit", "edit", "edit", "cycle", "edit", "edit", "edit"],
        "{:?}",
        rec.ops
    );
    let rec = record::Record::read(&rec.text()).expect("reads back");
    settle(&mut h);
    drop(h);

    // 開き直して先に別の書き換えをしておく（流し直すと記録を始めた時へ戻ってから当てる）
    let mut h = harness(args());
    let app = h.state_mut();
    edit(app, &|d| air_ops(d, 0, 7.0));
    app.c.replay(rec);
    let ctx = h.ctx.clone();
    h.state_mut().dispatch_queued(&ctx);
    // 流し直した文書は同じ
    assert_eq!(truth(h.state_mut()), end_doc);
    // 記録を始めた所より前へ戻す操作で止まり、残りは当てない
    let mut bad = record::Record::new(None);
    bad.ops = vec![
        record::Rec::Undo {
            back: true,
            steps: 50,
        },
        record::Rec::CycleConfig { back: false },
    ];
    let state = h.state().c.d.doc.gui_view().state.clone();
    h.state_mut().c.replay(bad);
    h.state_mut().dispatch_queued(&ctx);
    let app = h.state();
    assert!(app.c.d.status.error, "{}", app.c.d.status.text);
    assert!(app.c.d.status.text.contains('1'), "{}", app.c.d.status.text);
    assert_eq!(app.c.d.doc.gui_view().state, state);
    assert_eq!(truth(h.state_mut()), end_doc);
    // 何も変えない書き換え（当たっていない）でも止まる
    let mut moved = ComboDoc::of_mark(end.clone());
    let ops = air_ops(&moved, 0, 1.0);
    moved.apply_ops(&ops, None).unwrap();
    let moved_doc = serde_json::to_value(moved.truth().unwrap()).unwrap();
    let read = |v: &Value| serde_json::from_value::<lensbench_project::Project>(v.clone()).unwrap();
    let ops = lensbench_project::doc_ops::diff(&read(&end_doc), &read(&moved_doc)).unwrap();
    let mut noop = record::Record::new(Some(&read(&moved_doc)));
    noop.ops = vec![
        record::Rec::Edit { ops },
        record::Rec::CycleConfig { back: false },
    ];
    h.state_mut().c.replay(noop);
    h.state_mut().dispatch_queued(&ctx);
    let app = h.state_mut();
    assert!(app.c.d.status.error, "{}", app.c.d.status.text);
    assert_eq!(truth(app), moved_doc);
    let app = h.state();
    assert_eq!(app.c.d.doc.gui_view().state, state);
    settle(&mut h);
}
