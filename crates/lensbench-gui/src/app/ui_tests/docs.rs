//! 文書を 2 つ持つ: 別々の計算の場で別々の系を読み、片方の系・結果がもう片方に混ざらない（画面にはまだ出さない）

use super::*;

/// 系の目印（load の概要の面の数・視野・ブロック）
fn sig(s: Option<&Value>) -> Value {
    let s = s.expect("summary");
    serde_json::json!([s["surfaces"], s["fields"], s["blocks"]])
}

fn sys(app: &App) -> Value {
    sig(app.c.d.sys.summary.as_ref())
}

/// 開いている解析の結果（パネルの番号と値）
fn results(app: &App) -> Vec<(u64, Value)> {
    let mut v: Vec<_> = (app.c.d.results.iter())
        .filter_map(|(id, r)| Some((*id, r.value.clone()?)))
        .collect();
    v.sort_by_key(|x| x.0);
    v
}

#[test]
fn two_docs_keep_their_own_system_and_results() {
    let _g = serial();
    let r = root();
    let glass = r.join("tests/glass").to_string_lossy().into_owned();
    let mut h = harness(Args {
        open: Some(r.join("tests/refs/A0/system.zmx")),
        glass_dirs: vec![glass],
        ..Args::default()
    });
    let (sys_a, res_a, path_a) = {
        let app = h.state();
        let path = app.c.d.loc.doc_from.clone().or(app.c.d.loc.file.clone());
        (sys(app), results(app), path)
    };
    assert!(!res_a.is_empty(), "{}", h.state().test_state());

    // 2 つ目の文書は別の場。切り替えて別の系を開く
    let engine: Engine = std::sync::Arc::new(lensbench_engine::Session::new());
    let ctx = h.ctx.clone();
    let i = h.state_mut().c.add_doc(&engine, &ctx);
    h.state_mut().c.swap_doc(i);
    assert!(h.state().c.d.sys.summary.is_none());
    h.state_mut()
        .c
        .open_doc(&r.join("tests/refs/C0/system.zmx"));
    settle(&mut h);
    let (sys_b, res_b) = (sys(h.state()), results(h.state()));
    assert_ne!(sys_a, sys_b);
    assert!(!res_b.is_empty(), "{}", h.state().test_state());
    assert_ne!(res_a, res_b);
    // 場も別: 1 つ目の場の系はそのまま
    let a_engine = h.state().c.others[i].worker.engine().clone();
    assert!(!std::sync::Arc::ptr_eq(&a_engine, &engine));

    // 戻すと 1 つ目の文書の系・結果・所在は前のまま（2 つ目の結果は入らない）
    h.state_mut().c.swap_doc(i);
    settle(&mut h);
    let app = h.state();
    assert_eq!(sys(app), sys_a);
    assert_eq!(results(app), res_a);
    assert_eq!(
        app.c.d.loc.doc_from.clone().or(app.c.d.loc.file.clone()),
        path_a
    );
    // 2 つ目の文書は 2 つ目の系のまま
    assert_eq!(sig(app.c.others[i].sys.summary.as_ref()), sys_b);
    // 作業フォルダは文書ごと
    assert_ne!(app.c.d.work, app.c.others[i].work);
}
