//! 文書のタブ: 別々の計算の場で別々の系を開き、片方の系・結果・編集がもう片方に混ざらない。裏の文書も返事を受け取り、
//! 閉じると場が消え、作業の保存で開き直せる

use super::*;
use crate::app::doc::DocAct;
use lensbench_docedit::board::Compare;

/// 系の目印（load の概要の面の数・視野・ブロック）
fn sig(s: Option<&Value>) -> Value {
    let s = s.expect("summary");
    serde_json::json!([s["surfaces"], s["fields"], s["blocks"]])
}

fn sys(app: &App) -> Value {
    sig(app.c.d.sys.summary.as_ref())
}

/// 開いている解析の結果（パネルの番号と値）
fn results(d: &Doc) -> Vec<(u64, Value)> {
    let mut v: Vec<_> = (d.results.iter())
        .filter_map(|(id, r)| Some((*id, r.value.clone()?)))
        .collect();
    v.sort_by_key(|x| x.0);
    v
}

fn c0() -> PathBuf {
    root().join("tests/refs/C0/system.zmx")
}

/// タブの操作を頼んで、次のフレームで当てる
fn doc_act(h: &mut Harness<'static, App>, a: DocAct) {
    h.state_mut().c.msgs.push(Msg::Doc(a));
    settle(h);
}

/// 裏の文書が系を読み終わるまで回す
fn settle_doc(h: &mut Harness<'static, App>, id: u64) {
    let t0 = Instant::now();
    loop {
        settle(h);
        let d = h.state().c.doc_by_id(id).expect("doc");
        if d.sys.summary.is_some() && !d.lanes.main.busy() && !results(d).is_empty() {
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(30),
            "doc {id} not loaded: cur {} summary {} busy {} results {} status {:?} {}",
            h.state().c.d.id,
            d.sys.summary.is_some(),
            d.lanes.main.busy(),
            results(d).len(),
            d.status.text,
            h.state().test_state()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn two_tabs_keep_their_own_system_results_and_edits() {
    let _g = serial();
    let mut h = harness(a0());
    let first = h.state().c.d.id;
    let (sys_a, res_a, combo_a) = {
        let app = h.state();
        (sys(app), results(&app.c.d), app.c.d.doc.mark_ref())
    };
    assert!(!res_a.is_empty(), "{}", h.state().test_state());

    // 空でない文書の「開く」は新しいタブ（別の場）
    h.state_mut().c.msgs.push(Msg::OpenFile(c0()));
    settle(&mut h);
    let second = h.state().c.d.id;
    assert_ne!(first, second);
    assert_eq!(h.state().c.doc_count(), 2);
    assert_eq!(h.state().c.order, vec![first, second]);
    settle_doc(&mut h, second);
    let sys_b = sys(h.state());
    assert_ne!(sys_a, sys_b);
    assert_ne!(results(&h.state().c.d), res_a);
    {
        let c = &h.state().c;
        let a = c.doc_by_id(first).unwrap().lanes.main.engine();
        assert!(!std::sync::Arc::ptr_eq(a, c.d.lanes.main.engine()));
        assert_ne!(c.d.work, c.doc_by_id(first).unwrap().work);
        // パネルの id も文書ごとに別（別の窓・図の矩形は id で引く）
        let ids_a = c.doc_by_id(first).unwrap().lay.ids();
        assert!(c.d.lay.ids().iter().all(|i| !ids_a.contains(i)));
    }

    // 2 つ目の文書を編集しても、1 つ目の文書の組合せ・結果は変わらない
    let app = h.state_mut();
    let mut want = app.c.d.doc.copy();
    want.set_lead_dia(want.lead_dia() + 1.0);
    if let Some(e) = edit::Edit::between(&app.c.d.doc, &want) {
        app.c.msgs.push(Msg::Edit(e));
    }
    settle(&mut h);
    let a = h.state().c.doc_by_id(first).unwrap();
    assert_eq!(results(a), res_a);
    assert!(a.doc.is_at(&combo_a));

    // 切り替えると 1 つ目の文書の系・結果のまま
    doc_act(&mut h, DocAct::Switch(first));
    assert_eq!(h.state().c.d.id, first);
    assert_eq!(sys(h.state()), sys_a);
    assert_eq!(results(&h.state().c.d), res_a);
    assert_eq!(
        sig(h.state().c.doc_by_id(second).unwrap().sys.summary.as_ref()),
        sys_b
    );
}

/// 開いてすぐ別のタブに切り替えても、裏の文書は返事を受け取って系を読み、解析を回す
#[test]
fn background_tab_receives_its_replies() {
    let _g = serial();
    let mut h = harness(a0());
    let first = h.state().c.d.id;
    h.state_mut().c.msgs.push(Msg::OpenFile(c0()));
    h.run_steps(1);
    let second = h.state().c.d.id;
    assert_ne!(first, second);
    doc_act(&mut h, DocAct::Switch(first));
    settle_doc(&mut h, second);
    // 裏で読んだ C0 の組合せの系（1 つ目の A0 と別）
    let b = h.state().c.doc_by_id(second).unwrap();
    assert_ne!(sig(b.sys.summary.as_ref()), sys(h.state()));
    assert!(b.sys.summary.as_ref().unwrap()["file"]
        .as_str()
        .is_some_and(|f| f.contains("doc")));
    // 今の文書は 1 つ目のまま
    assert_eq!(h.state().c.d.id, first);
}

/// 品の一覧はアプリに 1 つ: 続けて別の並びで頼むと、最後に頼んだ一覧だけを使い、それが届くまで読み込み中のまま。頼んだ
/// 文書を閉じても一覧は届く（直す前は「読み込み中…」のまま終わらなかった）
#[test]
fn the_lens_list_outlives_the_tab_that_asked() {
    let _g = serial();
    let mut h = harness(a0());
    let first = h.state().c.d.id;
    h.state_mut().c.msgs.push(Msg::OpenFile(c0()));
    settle(&mut h);
    let second = h.state().c.d.id;
    settle_doc(&mut h, second);
    let ctx = h.ctx.clone();
    let lb = root().join("examples/lenses/LB").display().to_string();
    let app = h.state_mut();
    for (id, dirs) in [(first, vec![]), (second, vec![lb])] {
        app.c.switch_doc(id);
        app.c.s.lens_dirs = dirs;
        app.c.refresh_catalog();
        app.flush_fx(&ctx);
    }
    assert!(app.c.browser.lenses_pending && app.c.browser.glasses_pending);
    app.c.close_doc_now(second);
    assert_eq!(app.c.d.id, first);
    let t0 = Instant::now();
    let loading = |h: &Harness<'static, App>| {
        let b = &h.state().c.browser;
        b.lenses_pending || b.glasses_pending
    };
    while loading(&h) {
        assert!(t0.elapsed() < Duration::from_secs(30), "still loading");
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    let b = &h.state().c.browser;
    assert!(!b.list.lenses.is_empty() && b.lenses_error.is_none());
}

/// タブを閉じると場が消え、隣のタブに切り替わる。最後のタブを閉じると空の文書が 1 つ残る
#[test]
fn closing_a_tab_drops_its_session() {
    let _g = serial();
    let mut h = harness(a0());
    let first = h.state().c.d.id;
    h.state_mut().c.msgs.push(Msg::OpenFile(c0()));
    settle(&mut h);
    let second = h.state().c.d.id;
    settle_doc(&mut h, second);
    let weak = std::sync::Arc::downgrade(h.state().c.d.lanes.main.engine());
    doc_act(&mut h, DocAct::Close(second));
    assert_eq!(h.state().c.doc_count(), 1);
    assert_eq!(h.state().c.d.id, first);
    assert_eq!(h.state().c.order, vec![first]);
    // 計算のスレッドが終わると場も消える
    let t0 = Instant::now();
    while weak.upgrade().is_some() {
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "session still alive"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    // 最後のタブ: 閉じると空の文書
    doc_act(&mut h, DocAct::Close(first));
    let c = &h.state().c;
    assert_eq!(c.doc_count(), 1);
    assert_ne!(c.d.id, first);
    assert!(c.d.doc.view().is_empty());
}

/// 作業の保存にほかのタブの文書が入り、前の版の書式（ほかのタブが無い）も読める。開き直すと同じ並び
#[test]
fn tabs_are_kept_in_the_session() {
    let _g = serial();
    let mut h = harness(a0());
    h.state_mut().c.msgs.push(Msg::OpenFile(c0()));
    settle(&mut h);
    let second = h.state().c.d.id;
    settle_doc(&mut h, second);
    // 同じファイル名（A0・C0 の system.zmx）は親のフォルダで見分ける
    assert_eq!(
        h.state().c.doc_label(0).map(|l| l.0).as_deref(),
        Some("A0/system.zmx")
    );
    assert_eq!(
        h.state().c.doc_label(second).map(|l| l.0).as_deref(),
        Some("C0/system.zmx")
    );
    assert!(!h.state().c.doc_label(0).unwrap().1);
    // 窓の題もタブと同じ名前
    let title = h
        .ctx
        .data(|d| d.get_temp::<String>(egui::Id::unique("lensbench-title")));
    assert_eq!(title.as_deref(), Some("lensbench — C0/system.zmx"));
    let ses = h.state_mut().c.all_sessions();
    assert_eq!(ses.others.len(), 1);
    assert_eq!(ses.at, 1);
    let text = ron::to_string(&ses).unwrap();
    let back: Session = ron::from_str(&text).unwrap();
    assert_eq!(back.others.len(), 1);
    // 作業の状態はプロジェクトと gui.view の形で書く（同じ文書に戻る）
    assert_eq!(
        back.others[0].combo.file(),
        h.state().c.doc_by_id(0).unwrap().doc.mark_ref().file()
    );
    // タブが 1 つなら書式は前の版と同じ（others・at を書かない）
    let one = ron::to_string(&Session::default()).unwrap();
    assert!(!one.contains("others") && !one.contains("at:"), "{one}");

    // 開き直す: 保存の並びで、今のタブは 2 つ目
    let mut h2 = harness(Args::default());
    let at = back.at;
    h2.state_mut().c.restore_docs(back.others, at);
    settle(&mut h2);
    let c = &h2.state().c;
    assert_eq!(c.doc_count(), 2);
    assert_eq!(c.order.iter().position(|&i| i == c.d.id), Some(1));
    let other = c.order[0];
    settle_doc(&mut h2, other);
    assert!(h2.state().c.doc_by_id(other).unwrap().sys.summary.is_some());
    // 戻したタブは元のファイルの名前で、変えていなければ変更の印なし
    assert_eq!(
        h2.state().c.doc_label(other),
        Some(("system.zmx".to_string(), false))
    );
}

/// serve --gui: serve の doc_open にタブが追ってそのシステムを開き、gui_open の doc でそのタブにし、doc_close でタブを閉じる
#[test]
fn serve_documents_follow_as_tabs() {
    let _g = serial();
    let t = lensbench_engine::serve::docs::install(lensbench_engine::global().clone());
    let mut h = harness(Args {
        serve: true,
        ..Args::default()
    });
    settle(&mut h);
    let call = |m: &str, p: Value| t.handle(m, &p, Vec::new(), Some(1));
    let d1 = call("doc_open", json!({ "file": c0().display().to_string() }))
        .unwrap()
        .0["doc"]
        .as_str()
        .unwrap()
        .to_string();
    settle(&mut h);
    let app = h.state();
    assert_eq!(app.c.doc_count(), 2, "{}", app.test_state());
    assert_eq!(app.c.d.serve_id.as_deref(), Some(d1.as_str()));
    let id1 = app.c.d.id;
    settle_doc(&mut h, id1);
    let app = h.state();
    assert_eq!(
        app.c.doc_label(id1).map(|l| l.0).as_deref(),
        Some("system.zmx")
    );
    // gui_open の doc でタブを選ぶ（既定の文書・開いた文書）。無い文書は誤り
    call("gui_open", json!({ "doc": "default" })).unwrap();
    settle(&mut h);
    assert_eq!(h.state().c.d.serve_id.as_deref(), Some("default"));
    call("gui_open", json!({ "doc": d1, "panel": "Glasses" })).unwrap();
    settle(&mut h);
    assert_eq!(h.state().c.d.id, id1);
    let e = call("gui_open", json!({ "doc": "d999" })).unwrap_err();
    assert_eq!(e.code, -32602, "{}", e.message);
    // 利用者が閉じたタブは表が変わっても出し直さず、gui_open の doc で出し直す
    h.state_mut().c.close_doc_now(id1);
    let d2 = call("doc_open", json!({})).unwrap().0["doc"]
        .as_str()
        .unwrap()
        .to_string();
    settle(&mut h);
    let ids = |h: &Harness<'static, App>| -> Vec<Option<String>> {
        let c = &h.state().c;
        std::iter::once(&c.d)
            .chain(&c.others)
            .map(|d| d.serve_id.clone())
            .collect()
    };
    assert!(!ids(&h).contains(&Some(d1.clone())), "{:?}", ids(&h));
    assert!(ids(&h).contains(&Some(d2.clone())), "{:?}", ids(&h));
    call("gui_open", json!({ "doc": d1 })).unwrap();
    settle(&mut h);
    assert_eq!(h.state().c.d.serve_id.as_deref(), Some(d1.as_str()));
    // serve で閉じた文書のタブは閉じる
    call("doc_close", json!({ "doc": d1 })).unwrap();
    call("doc_close", json!({ "doc": d2 })).unwrap();
    settle(&mut h);
    assert_eq!(ids(&h), vec![Some("default".to_string())]);
    lensbench_engine::session::global().set_gui(None);
}

/// 保存先の無い（無題の）タブでも、組合せを作ってから閉じるときは確かめる（タブは閉じると戻せない）
#[test]
fn closing_an_untitled_tab_with_a_combination_asks() {
    let _g = serial();
    let mut h = harness(Args::default());
    doc_act(&mut h, DocAct::New);
    let id = h.state().c.d.id;
    click(&mut h, "+ Add a surface");
    settle(&mut h);
    let app = h.state();
    assert!(app.c.d.loc.saved_combo.is_none());
    assert!(app.c.doc_label(id).is_some_and(|l| l.1));
    doc_act(&mut h, DocAct::Close(id));
    let app = h.state();
    assert_eq!(app.c.closing_doc, Some(id), "{}", app.test_state());
    assert!(app.c.doc_by_id(id).is_some());
}

/// 比べる相手（ボード全体で 1 つ）: A0 の 1 面の厚さを変えた文書を選ぶと、その文書でも同じ引数で計算して図に重ねる
/// （相手の曲線は Layer::Other）。相手が変われば計算し直し、相手を閉じると無しに戻る
#[test]
fn compare_overlays_the_other_document() {
    use lensbench_analysis::figure::{Layer, Overlay, Text};
    let _g = serial();
    let mut h = harness(a0());
    let (_, second) = two_docs(&mut h, "mtf");
    let mtf = h
        .state()
        .pane_of(|k| matches!(k, Kind::Analysis(a) if a.cmd == "mtf"))
        .expect("mtf card");
    h.state_mut()
        .c
        .msgs
        .push(Msg::SetCompare(Compare::Doc(second)));
    let theirs = wait_compare(&mut h, mtf);
    let r = &h.state().c.d.results[&mtf];
    let mine = r.value.clone().unwrap();
    assert!(mine != theirs, "the other document's MTF is the same");
    // 図に重ねると相手の曲線が足される（合う曲線だけ。同じ視野・波長なので全部）
    let def = lensbench_engine::analyses().get("mtf").cloned().unwrap();
    let fx = Default::default();
    let fig = |v: &Value| {
        def.figure(&lensbench_analysis::Typed::json("mtf", v.clone()), &fx)
            .unwrap()
    };
    let (a, b) = (fig(&mine), fig(&theirs));
    let o = a.overlay(&b, &Overlay::Other(Text::raw("B")));
    let n = |f: &lensbench_analysis::figure::Figure, l: Layer| {
        f.views[0].panels[0]
            .series
            .iter()
            .filter(|s| s.layer == l)
            .count()
    };
    assert!(n(&o, Layer::Other) > 0);
    assert_eq!(n(&o, Layer::Other), n(&a, Layer::Now));
    assert!(o.notes.is_empty(), "{:?}", o.notes);
    // 相手を閉じると無しに戻る
    h.state_mut().c.close_doc_now(second);
    settle(&mut h);
    assert_eq!(h.state().c.d.p.board.compare, Compare::Before);
}

/// A0 と、A0 の 1 面の厚さを変えた系（2 つ目の文書）を開いて 1 つ目に戻る（番号は 1 つ目、2 つ目）
fn two_docs(h: &mut Harness<'static, App>, tag: &str) -> (u64, u64) {
    two_docs_with(h, tag, ("DISZ 5.7999999999999998", "DISZ 4.5"))
}

/// [`two_docs`] の 2 つ目の系を、A0 の .zmx の文字 from を to に替えて作る
fn two_docs_with(h: &mut Harness<'static, App>, tag: &str, (from, to): (&str, &str)) -> (u64, u64) {
    let first = h.state().c.d.id;
    let b = std::fs::read(root().join("tests/refs/A0/system.zmx")).unwrap();
    let u: Vec<u16> = b[2..]
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let text = String::from_utf16_lossy(&u).replace(from, to);
    let dir = std::env::temp_dir().join(format!("lensbench-cmp-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let other = dir.join("system.zmx");
    std::fs::write(&other, text).unwrap();
    h.state_mut().c.msgs.push(Msg::OpenFile(other));
    settle(h);
    let second = h.state().c.d.id;
    settle_doc(h, second);
    doc_act(h, DocAct::Switch(first));
    settle_doc(h, first);
    (first, second)
}

/// パネル id の比べる相手の結果が届くまで回す
fn wait_compare(h: &mut Harness<'static, App>, id: u64) -> Value {
    let t0 = Instant::now();
    loop {
        let got = h.state().c.d.results.get(&id).and_then(|r| {
            r.value.as_ref()?;
            r.cmp.as_ref().and_then(|c| c.value.clone())
        });
        if let Some(v) = got {
            return v;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(60),
            "{}",
            h.state().test_state()
        );
        settle(h);
    }
}

/// 比べる相手を選んで解析のカードを足す
fn add_compared(h: &mut Harness<'static, App>, cmd: &str, other: u64) -> u64 {
    // 足したパネルは id がいちばん大きい（同じ解析のパネルが前からあっても）
    h.state_mut()
        .c
        .msgs
        .push(Msg::SetCompare(Compare::Doc(other)));
    let k = Kind::Analysis(AnaCfg::new(cmd));
    h.state_mut().c.msgs.push(Msg::Add(k));
    settle(h);
    h.state()
        .analyses()
        .into_iter()
        .filter(|x| x.1.cmd == cmd)
        .map(|x| x.0)
        .max()
        .expect("panel")
}

#[test]
fn compare_gives_difference_maps_and_table_columns() {
    use lensbench_analysis::figure::{Image, Overlay, Text};
    let _g = serial();
    let mut h = harness(a0());
    let (_, second) = two_docs(&mut h, "map");
    // 波面図: 相手と差の見方。差は 2 つの結果の地図から直に引いた値と同じ
    let wf = add_compared(&mut h, "wavefront", second);
    let theirs = wait_compare(&mut h, wf);
    let mine = h.state().c.d.results[&wf].value.clone().unwrap();
    assert!(mine != theirs);
    let def = lensbench_engine::analyses()
        .get("wavefront")
        .cloned()
        .unwrap();
    let fx = Default::default();
    let fig = |v: &Value| {
        def.figure(
            &lensbench_analysis::Typed::json("wavefront", v.clone()),
            &fx,
        )
        .unwrap()
    };
    let (a, b) = (fig(&mine), fig(&theirs));
    let o = a.overlay(&b, &Overlay::Other(Text::raw("B")));
    assert_eq!(o.views.len(), 3 * a.views.len());
    let got = o.views[2].panels[0].image.clone().expect("difference map");
    let rows = |v: &Value| -> Vec<Vec<f64>> {
        v["wavefront"][0]["map"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                r.as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x.as_f64().unwrap_or(f64::NAN))
                    .collect()
            })
            .collect()
    };
    let (ra, rb) = (rows(&mine), rows(&theirs));
    let direct: Vec<Vec<f64>> = ra
        .iter()
        .zip(&rb)
        .map(|(p, q)| p.iter().zip(q).map(|(x, y)| x - y).collect())
        .collect();
    let p: Vec<f64> = mine["wavefront"][0]["p"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    let want = Image::from_rows(&p, &p, &direct).unwrap();
    assert_eq!(got.values.len(), want.values.len());
    let mut n = 0;
    for (x, y) in got.values.iter().zip(&want.values) {
        if y.is_finite() {
            assert!((x - y).abs() < 1e-12, "{x} {y}");
            n += 1;
        } else {
            assert!(!x.is_finite());
        }
    }
    assert!(n > 0);
    assert!(want.values.iter().any(|x| x.abs() > 1e-6), "no difference");
    // Zernike の表: 相手の係数と差の列
    let zk = add_compared(&mut h, "zernike", second);
    let theirs = wait_compare(&mut h, zk);
    let mine = h.state().c.d.results[&zk].value.clone().unwrap();
    let m = lensbench_analysis::compare::merge(&mine, &theirs, "B", &[]);
    let row = &m["zernike"][0];
    let (ca, cb, cd) = (
        row["coef"].as_array().unwrap(),
        row["coef_other"].as_array().unwrap(),
        row["coef_diff"].as_array().unwrap(),
    );
    assert_eq!(ca.len(), cd.len());
    for k in 0..ca.len() {
        let (x, y) = (ca[k].as_f64().unwrap(), cb[k].as_f64().unwrap());
        assert!((cd[k].as_f64().unwrap() - (x - y)).abs() < 1e-12);
    }
    assert!(row.get("rms_fit_diff").is_some());
    // スポット図: 相手があれば点も頼み、図の記述で相手の点（白抜き）を重ねる
    let sp = add_compared(&mut h, "spot", second);
    let theirs = wait_compare(&mut h, sp);
    let mine = h.state().c.d.results[&sp].value.clone().unwrap();
    assert!(mine["spot"][0]["points"]
        .as_array()
        .is_some_and(|a| !a.is_empty()));
    let def = lensbench_engine::analyses().get("spot").cloned().unwrap();
    let fig = |v: &Value| {
        def.figure(&lensbench_analysis::Typed::json("spot", v.clone()), &fx)
            .unwrap()
    };
    let o = fig(&mine).overlay(&fig(&theirs), &Overlay::Other(Text::raw("B")));
    let s = &o.views[0].panels[0].series;
    assert!(s
        .iter()
        .any(|x| x.layer == lensbench_analysis::figure::Layer::Other && x.dots));
}

/// 横軸が違う相手（焦点距離の違う系の MTF、周波数は自動）は、今の周波数を足して頼み直し、差は同じ周波数どうし
#[test]
fn compare_asks_the_other_on_this_axis() {
    let _g = serial();
    let mut h = harness(a0());
    let (_, second) = two_docs_with(
        &mut h,
        "axis",
        (
            "CURV 4.237288135593220151E-02",
            "CURV 4.449152542372881E-02",
        ),
    );
    let mtf = add_compared(&mut h, "mtf", second);
    let t0 = Instant::now();
    let theirs = loop {
        let got = h.state().c.d.results.get(&mtf).and_then(|r| {
            let c = r.cmp.as_ref()?;
            (c.extra.is_some() && !c.inflight).then(|| c.value.clone())?
        });
        if let Some(v) = got {
            break v;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(60),
            "{}",
            h.state().test_state()
        );
        settle(&mut h);
    };
    let mine = h.state().c.d.results[&mtf].value.clone().unwrap();
    // 今の周波数のそれぞれに、相手の周波数の近い点（丸めの差だけ違う点は 1 つにまとめるので、横軸の幅の NEAR 以内）がある
    let f = |v: &Value, k: usize| -> Vec<f64> {
        v["mtf"][k]["freqs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect()
    };
    let (a, b) = (f(&mine, 1), f(&theirs, 1));
    let span = a.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
    let near = lensbench_analysis::compare::NEAR * span;
    assert!(
        a.iter().all(|x| b.iter().any(|y| (x - y).abs() <= near)),
        "{a:?} {b:?}"
    );
    let axes = lensbench_engine::analyses().get("mtf").unwrap().axes();
    let m = lensbench_analysis::compare::merge(&mine, &theirs, "B", axes);
    let d = m["mtf"][1]["tangential_diff"].as_array().unwrap();
    assert_eq!(d.len(), a.len());
    assert!(d.iter().all(Value::is_number));
}

/// 解析がエラーになった後の前の結果は、古いと分かる見せ方（知らせの行と薄い表示）
#[test]
fn a_failed_run_marks_the_previous_result() {
    let _g = serial();
    let mut h = harness(a0());
    let id = results(&h.state().c.d)
        .first()
        .map(|r| r.0)
        .expect("a result");
    assert!(h
        .query_by_label("Previous result (this run failed)")
        .is_none());
    h.state_mut().c.d.results.get_mut(&id).unwrap().error = Some("boom".into());
    h.run_steps(2);
    assert!(h
        .query_by_label("Previous result (this run failed)")
        .is_some());
}

/// カードの誤りを伝えた下の行の知らせは、注意の一覧に「最後の操作」として重ねない（前置きの付く誤りでも）
#[test]
fn the_error_of_a_card_is_not_listed_twice() {
    let _g = serial();
    let mut h = harness(a0());
    let c = &mut h.state_mut().c;
    let id = results(&c.d).first().map(|r| r.0).expect("a result");
    c.d.results.get_mut(&id).unwrap().error = Some("invalid: no light".into());
    c.fail("Spot Diagram: no light");
    assert_eq!(c.last_error(), None);
    c.fail("no such file");
    assert_eq!(c.last_error(), Some("no such file"));
}

/// 「像面を近軸の焦点へ」は厚さのソルブ（周辺光線の高さ 0）と同じ近軸の焦点へ動かす。C0 は偏心・傾きのあるレンズと
/// 傾いた鏡の後に厚み 0 の面がある系（近軸の焦点は面 9 から 3.621 mm）、A0 は普通の系
#[test]
fn focus_moves_the_image_to_the_paraxial_focus() {
    let _g = serial();
    let r = root();
    let glass = vec![r.join("tests/glass").to_string_lossy().into_owned()];
    let focus = |file: PathBuf| -> f64 {
        let mut h = harness(Args {
            open: Some(file),
            glass_dirs: glass.clone(),
            ..Args::default()
        });
        settle(&mut h);
        h.state_mut().c.msgs.push(Msg::FocusImage(Refocus::Asked));
        settle(&mut h);
        // 最後の要素の後（像面まで）の空気
        let v = h.state().c.d.doc.view();
        v.air(v.len() - 1).unwrap()
    };
    let t = focus(c0());
    assert!((t - 3.6210503856779552).abs() < 1e-6, "{t}");
    // A0 は面 9 から 0（像面は近軸の焦点にある）
    let t = focus(r.join("tests/refs/A0/system.zmx"));
    assert!(t.abs() < 1e-6, "{t}");
}

/// 並びの最後の要素か群が OFF の状態でも、像面は近軸の焦点へ動く。外した物の後の空気を状態の値で変え、ほかの状態と
/// 外した物の置き場所は変わらない（詰めても空気で残しても、群の中の空気ごと詰めて外しても）
#[test]
fn focus_moves_the_image_when_the_last_element_is_off() {
    let _g = serial();
    let thin = |id: &str, t: f64| json!({"type": "surfaces", "id": id, "surfaces": [{"action": {"paraxial": {"f": 50.0}}, "t": t}]});
    let air = |t: f64| json!({"type": "air", "t": t});
    let group =
        |off: &str, v: Vec<Value>| json!({"type": "group", "id": "G", "off": off, "blocks": v});
    let elem = |off: &str| {
        let mut e = thin("L2", 3.0);
        e["off"] = off.into();
        e
    };
    let tails = [
        ("L2", vec![elem("collapse"), air(30.0)]),
        ("L2", vec![elem("air"), air(30.0)]),
        (
            "G",
            vec![group("collapse", vec![thin("L2", 3.0)]), air(30.0)],
        ),
        ("G", vec![group("air", vec![thin("L2", 3.0)]), air(30.0)]),
        (
            "G",
            vec![group("collapse", vec![thin("L2", 3.0), air(30.0)])],
        ),
        // 光が戻るミラーを外すと、光はまっすぐ像面へ抜ける（ミラーの後には空気を置けない）
        (
            "M",
            vec![json!({"type": "mirror", "id": "M", "back": true})],
        ),
    ];
    for (k, (off, tail)) in tails.into_iter().enumerate() {
        let mut blocks = vec![
            json!({"type": "stop", "semi": 5.0}),
            thin("L1", 0.0),
            air(5.0),
        ];
        blocks.extend(tail);
        let p = json!({
            "format": "lensbench-project", "format_version": 2,
            "wavelengths": [{"um": 0.5876}], "primary": 1,
            "aperture": {"type": "epd", "value": 4.0},
            "fields": {"type": "angle", "points": [[0.0, 0.0]]},
            "blocks": blocks,
            "states": [{"name": "in"}, {"name": "out", "set": {off: {"on": false}}}]
        });
        let f = std::env::temp_dir().join(format!("lb_off_focus_{}_{k}.json", std::process::id()));
        std::fs::write(&f, p.to_string()).unwrap();
        let mut h = harness(Args {
            open: Some(f),
            ..Args::default()
        });
        settle(&mut h);
        let c = &mut h.state_mut().c;
        c.s.auto_update = false;
        c.apply_fig(crate::combo::FigAct::State(Some("out".into())));
        settle(&mut h);
        let before = h.state().c.d.doc.truth_ref().with_state("in").unwrap();
        // 面の表の、L1 から像面まで
        let gap = |h: &Harness<App>| -> f64 {
            let rows = &h.state().c.d.sys.ld_rows;
            rows[2..rows.len() - 1].iter().map(|r| r.t).sum()
        };
        let was = gap(&h);
        h.state_mut().c.msgs.push(Msg::FocusImage(Refocus::Asked));
        settle(&mut h);
        let c = &h.state().c;
        assert!(!c.d.status.error, "{k}: {}", c.d.status.text);
        // 知らせの 2 つの値は、動かす前と後の面の表の間隔
        let note = format!("(last air 50 mm, was {was} mm)");
        assert!(
            c.d.status.text.ends_with(&note),
            "{k}: {} {note}",
            c.d.status.text
        );
        let t = gap(&h);
        assert!((t - 50.0).abs() < 1e-9, "{k}: {t}");
        let after = c.d.doc.truth_ref().with_state("in").unwrap();
        let gaps = |p: &lensbench_project::Project| -> Vec<f64> {
            lensbench_project::rows::rows(p)
                .iter()
                .map(|r| r.after)
                .collect()
        };
        assert_eq!(gaps(&after), gaps(&before), "{k}");
    }
}

/// 有限の物体では、像面は無限遠の焦点でなく物点の像へ動く。1:1 の物体距離（2f）なら像も 2f の近くで、軸上の細い光束の
/// スポットがほぼ 0 になる
#[test]
fn focus_uses_the_object_distance() {
    let _g = serial();
    let f = std::env::temp_dir().join(format!("lb_finite_focus_{}.json", std::process::id()));
    let p = json!({
        "format": "lensbench-project", "format_version": 2, "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.5876}], "primary": 1,
        "aperture": {"type": "na", "value": 0.001},
        "fields": {"type": "object_height", "points": [[0.0, 0.0]]},
        "object_distance": 100.0,
        "blocks": [
            {"type": "stop", "semi": 5.0},
            {"type": "surfaces", "id": "F", "surfaces": [{"action": {"paraxial": {"f": 50.0}}, "t": 0.0}]},
            {"type": "air", "t": 80.0}
        ]
    });
    std::fs::write(&f, p.to_string()).unwrap();
    let mut h = harness(Args {
        open: Some(f),
        ..Args::default()
    });
    settle(&mut h);
    h.state_mut().c.msgs.push(Msg::FocusImage(Refocus::Asked));
    settle(&mut h);
    let v = h.state().c.d.doc.view();
    let t = v.air(v.len() - 1).unwrap();
    assert!((t - 100.0).abs() < 1e-9, "{t}");
    // 物体が前側焦点にあれば光は平行に出る: 要素を足した続きなら動かさずに知らせ、メニューなら誤り
    // 解析は回さない: 前回が遅かった（遅い PC の）MTF は止まってから回り、アフォーカルの誤りが知らせの後に出る
    h.state_mut().c.s.auto_update = false;
    let c = &mut h.state_mut().c;
    let ops = vec![lensbench_project::doc_ops::DocOp::SetProject {
        fields: Map::from_iter([("object_distance".to_string(), json!(50.0))]),
        rows: None,
    }];
    c.apply_doc_ops(&ops).unwrap();
    for (how, error) in [(Refocus::Added, false), (Refocus::Asked, true)] {
        h.state_mut().c.d.doc.refocus = Some(how);
        settle(&mut h);
        let c = &h.state().c;
        let v = c.d.doc.view();
        assert_eq!(v.air(v.len() - 1), Some(t), "{how:?}");
        assert_eq!(c.d.status.error, error, "{how:?}: {}", c.d.status.text);
    }
}

/// 組合せを動かしている間は、前回の計算が軽い解析だけを系の世代ごとに 1 回回し、重い解析は止まってから回す
/// （止まったときに軽い解析をもう一度回さない）
#[test]
fn light_analyses_run_while_moving() {
    let _g = serial();
    let mut h = harness(a0());
    settle(&mut h);
    let app = h.state_mut();
    let ids: Vec<u64> = app.analyses().into_iter().map(|x| x.0).collect();
    assert!(ids.len() >= 2, "{ids:?}");
    // 1 つ目は軽い（1 ms）、ほかは重い（500 ms）ことにする
    for (k, id) in ids.iter().enumerate() {
        app.c.d.results.get_mut(id).unwrap().ms = if k == 0 { 1.0 } else { 500.0 };
    }
    let sent = |fx: &[msg::Effect]| -> Vec<u64> {
        fx.iter()
            .filter_map(|e| match e {
                msg::Effect::Ask(msg::Ask::Calc {
                    tag: Tag::Analyze(x),
                    ..
                }) => Some(*x),
                _ => None,
            })
            .collect()
    };
    // 重い FFT 系の解析は粗い格子で回る（下の試験）。A0 の MTF は自動の点数が 64 以下なので下書きにしない
    let fft: Vec<u64> = (app.analyses().into_iter())
        .filter(|(id, c)| *id != ids[0] && app.c.heavy_fft(*id, c))
        .map(|x| x.0)
        .collect();
    assert!(fft.len() < ids.len() - 1, "{ids:?} {fft:?}");
    let mtf = app.analyses().into_iter().find(|(_, c)| c.cmd == "mtf");
    assert!(mtf.is_some_and(|(id, c)| id == ids[0] || !app.c.heavy_fft(id, &c)));
    app.c.d.sys_gen += 1;
    app.run_light(Rerun::All);
    let mut want = vec![ids[0]];
    want.extend(&fft);
    let mut got = sent(&app.c.fx.take());
    got.sort();
    want.sort();
    assert_eq!(got, want);
    // 同じ系では 2 度回さない
    for id in &want {
        app.c.d.results.get_mut(id).unwrap().inflight = 0;
    }
    app.run_light(Rerun::All);
    assert!(sent(&app.c.fx.take()).is_empty());
    // 止まったら残り（重いもの）だけ
    app.run_rest(Rerun::All);
    let rest = sent(&app.c.fx.take());
    assert!(
        !rest.contains(&ids[0]) && rest.contains(&ids[1]),
        "{rest:?}"
    );
    for id in &ids {
        app.c.d.results.get_mut(id).unwrap().inflight = 0;
    }
}

/// 値を変えた後、止まってから回る解析（`timing::SETTLE` の後の、本来の格子の結果）まで待つ。[`settle`] は計算中が無くなると
/// 返るので、解析が `timing::LIGHT_MS` を超える遅い機械では、操作中の粗い格子の下書きが出た所で返り、後からアプリが
/// 本来の格子で回し直す。結果の中身や計測を見る試験はこちらで待つ
fn settle_rest(h: &mut Harness<'static, App>) {
    let t0 = Instant::now();
    loop {
        settle(h);
        if !h.state().c.d.rerun_waits() {
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(30),
            "the analyses after the edit never ran: {}",
            h.state().test_state()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// まだ送っていない要求のうち、パネル id の解析の点数 `n`（要求は残す）
fn asked_points(app: &mut App, id: u64) -> Option<serde_json::Value> {
    let fx = app.c.fx.take();
    let n = fx.iter().find_map(|e| match e {
        msg::Effect::Ask(msg::Ask::Calc {
            tag: Tag::Analyze(x),
            calls: msg::Calls::One(Call::Analyze(r)),
            ..
        }) if *x == id => r.args.get("n").cloned(),
        _ => None,
    });
    for e in fx {
        app.c.fx.push(e);
    }
    n
}

/// 操作中の重い FFT 系の解析は粗い格子の下書きを先に出し、止まってから本来の格子の結果に置き換える。下書きの間も
/// 前の結果（変更前の本来の結果）を残す
#[test]
fn heavy_fft_analyses_show_a_coarse_grid_first() {
    let _g = serial();
    let mut h = harness(a0());
    // A0 の MTF の自動の点数（32〜49）は下書きの格子より粗いので、点数を細かく指定する
    for p in h.state_mut().c.d.lay.areas.tabs_mut() {
        if let Kind::Analysis(a) = &mut p.kind {
            if a.cmd == "mtf" {
                a.args.insert("n".into(), "128".into());
            }
        }
    }
    h.state_mut().update(Msg::SetParam("1.t".into(), 2.5));
    // 本来の格子の結果まで待つ（遅い機械では MTF が重い側に入り、settle だけだと下書きを本来の結果として覚えてしまう）
    settle_rest(&mut h);
    let app = h.state_mut();
    let (mtf, _) = (app.analyses().into_iter())
        .find(|(_, c)| c.cmd == "mtf")
        .expect("mtf panel");
    // ほかは軽い、MTF は重い（500 ms）ことにする
    for (id, r) in app.c.d.results.iter_mut() {
        r.ms = if *id == mtf { 500.0 } else { 1.0 };
    }
    let full = app.c.d.results[&mtf].value.clone().unwrap();
    let full_params = app.c.d.results[&mtf].params.clone();
    // 組合せを動かしている間（系の世代が進んだ）
    app.c.d.sys_gen += 1;
    app.run_light(Rerun::All);
    assert_eq!(asked_points(app, mtf), Some(serde_json::json!(64)));
    settle(&mut h);
    let r = &h.state().c.d.results[&mtf];
    assert!(r.coarse.shown.is_some(), "{}", h.state().test_state());
    assert_eq!(r.ms, 500.0, "the coarse time is not the panel's time");
    assert_ne!(r.value.as_ref(), Some(&full), "the coarse result is shown");
    assert_eq!(
        r.prev.as_ref(),
        Some(&full),
        "the full result stays as the previous one"
    );
    assert_eq!(r.params, full_params);
    assert!(r.took().contains("Coarse"));
    // 止まったら本来の格子で回し直し、下書きの印は消える
    let app = h.state_mut();
    app.run_rest(Rerun::All);
    assert_eq!(asked_points(app, mtf), Some(serde_json::json!(128)));
    settle(&mut h);
    let r = &h.state().c.d.results[&mtf];
    assert!(r.coarse.shown.is_none());
    assert_eq!(r.value.as_ref(), Some(&full));
    assert_eq!(r.prev.as_ref(), Some(&full));
    // かかった時間は計算機しだいなので、長さは見ない
    assert_ne!(r.ms, 500.0, "the full time replaces the one set above");
}

/// 計測の表示: 系を変えてから届いた結果は、変更から結果までの時間を持つ
#[test]
fn results_keep_the_time_after_a_change() {
    let _g = serial();
    let mut h = harness(a0());
    settle(&mut h);
    h.state_mut().c.s.show_timing = true;
    h.state_mut().update(Msg::SetParam("1.t".into(), 2.5));
    // 止まってからの解析まで待つ（遅い機械では、下書きの出た解析の行が「Coarse grid」になる）
    settle_rest(&mut h);
    let app = h.state();
    let r = app
        .c
        .d
        .results
        .values()
        .find(|r| r.value.is_some())
        .unwrap();
    let l = r.latency.expect("latency after the change");
    assert!(l >= r.ms * 0.5 && l < 30_000.0, "{l} {}", r.ms);
    assert!(r.took().contains("after the change"));
    assert!(super::super::timing::frame_ms(&h.ctx).is_some());
}

/// PC の Python を探し終えるまで待つ（無ければ false。試験は飛ばす）
fn has_python(h: &mut Harness<'static, App>) -> bool {
    let ctx = h.ctx.clone();
    loop {
        if let Some(f) = h
            .state_mut()
            .c
            .p
            .scripts
            .python("", &crate::scripts::wake(&ctx))
        {
            if f.is_err() {
                eprintln!("no Python; skipped");
            }
            return f.is_ok();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// フォルダ dir のスクリプト name を引数 args で、画面と同じ操作で始める
fn start_script(h: &mut Harness<'static, App>, dir: &std::path::Path, name: &str, args: &str) {
    let app = h.state_mut();
    app.c.s.scripts = lensbench_gui_model::script_set::ScriptSet {
        folder: dir.display().to_string(),
        script: name.into(),
        args: args.into(),
        ..Default::default()
    };
    app.c.msgs.push(Msg::Run(RunAct::Start(RunKind::Script)));
    h.run_steps(2);
}

/// 流しているスクリプトが終わるまで待つ
fn script_ends(h: &mut Harness<'static, App>) {
    let t0 = Instant::now();
    while h.state().c.p.scripts.running() {
        settle(h);
        assert!(
            t0.elapsed() < Duration::from_secs(60),
            "the script did not finish"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    settle(h);
}

/// 文書 doc のスクリプトの実行（番号・終わり方・中身。新しい順）
fn script_runs(
    h: &Harness<'static, App>,
    doc: u64,
) -> Vec<(
    u64,
    lensbench_docedit::runs::RunState,
    lensbench_gui_model::script::Run,
)> {
    let c = &h.state().c;
    let d = (std::iter::once(&c.d).chain(&c.others)).find(|d| d.id == doc);
    (d.unwrap().p.runs.list().iter().rev())
        .filter_map(|r| match &r.result.result {
            Some(crate::run_data::RunResult::Script(x)) => Some((
                r.id,
                r.state.clone(),
                lensbench_gui_model::script::lock(x).clone(),
            )),
            _ => None,
        })
        .collect()
}

fn log_of(r: &lensbench_gui_model::script::Run) -> Vec<String> {
    r.log.iter().map(|l| l.text.clone()).collect()
}

/// serve の文書（スクリプトの show のタブ）を閉じる
fn close_served(h: &mut Harness<'static, App>) {
    let t = lensbench_engine::serve::docs::table().expect("docs");
    for (d, _) in t.list() {
        t.handle("doc_close", &json!({ "doc": d }), Vec::new(), Some(1))
            .unwrap();
    }
    settle(h);
}

/// スクリプトの実行: ふつうに起こした窓から流したスクリプトの show がタブに出て（同じ名前は置き換え）、進み具合は
/// ログに出ない。終わりは始めた文書の履歴に入り、下の行の進みを押すと始めた文書のタブに戻る。PC に Python が無ければ飛ばす
#[test]
fn script_show_opens_a_tab_in_a_plain_window() {
    use lensbench_docedit::runs::RunState;
    let _g = serial();
    let mut h = harness(Args::default());
    if !has_python(&mut h) {
        return;
    }
    let dir = std::env::temp_dir().join(format!("lb-show-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let go = dir.join("go");
    std::fs::write(
        dir.join("show.py"),
        "import os, sys, time, lensbench_client as lc\nlc.progress(0.3, 'loading')\n\
         lc.show(sys.argv[1], 'c0')\nlc.show(sys.argv[1], 'c0')\nprint('shown')\n\
         while not os.path.exists(sys.argv[2]): time.sleep(0.02)\nprint('done')\n",
    )
    .unwrap();
    let args = format!("\"{}\" \"{}\"", c0().display(), go.display());
    let first = h.state().c.d.id;
    start_script(&mut h, &dir, "show.py", &args);
    let served = |h: &Harness<'static, App>| -> Vec<String> {
        let c = &h.state().c;
        std::iter::once(&c.d)
            .chain(&c.others)
            .filter_map(|d| d.serve_id.clone())
            .collect()
    };
    let t0 = Instant::now();
    loop {
        settle(&mut h);
        let log = log_of(&script_runs(&h, first)[0].2);
        if log.iter().any(|l| l == "shown") && served(&h).len() == 2 {
            break;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(60),
            "served {:?} log {log:?}",
            served(&h),
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    // 窓の 1 つ目の文書が既定の文書、show の文書は 1 つ（2 度目は置き換え）で、そのタブが今のタブ
    let ids = served(&h);
    assert!(ids.contains(&"default".to_string()), "{ids:?}");
    let id = h.state().c.d.id;
    assert_ne!(id, first);
    settle_doc(&mut h, id);
    assert_eq!(
        h.state().c.doc_label(id).map(|l| l.0).as_deref(),
        Some("system.zmx")
    );
    // 別のタブでも進みが下の行に出て、もう 1 本は始まらず、押すと始めた文書のカードに戻る
    assert_eq!(h.state().c.script_run(), Some((first, 1)));
    let start = Msg::Run(RunAct::Start(RunKind::Script));
    h.state_mut().c.msgs.push(start);
    h.run_steps(2);
    assert!(script_runs(&h, id).is_empty());
    h.state_mut().c.msgs.push(Msg::Run(RunAct::ShowScript));
    h.run_steps(2);
    assert_eq!(h.state().c.d.id, first);
    // 裏のタブで終わっても、始めた文書の履歴に入る
    h.state_mut().c.switch_doc(id);
    std::fs::write(&go, "").unwrap();
    script_ends(&mut h);
    let _ = std::fs::remove_dir_all(&dir);
    let runs = script_runs(&h, first);
    assert_eq!((runs.len(), &runs[0].1), (1, &RunState::Done));
    let log = log_of(&runs[0].2).join("\n");
    assert!(log.contains("done") && !log.contains("loading"), "{log}");
    assert!(script_runs(&h, id).is_empty());
    close_served(&mut h);
    lensbench_engine::session::global().set_gui(None);
}

/// スクリプトの実行: 表・図・系・ログは実行ごとに履歴に残り、カードは見ている実行の分を描く。束に書いて開き直せる。
/// 失敗（終了コード）は誤りとして残り、出した物も見られる。PC に Python が無ければ飛ばす
#[test]
fn script_results_are_kept_across_runs() {
    use lensbench_docedit::runs::RunState;
    let _g = serial();
    let mut h = harness(Args::default());
    if !has_python(&mut h) {
        return;
    }
    let dir = std::env::temp_dir().join(format!("lb-results-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("res.py"),
        "import sys, lensbench_client as lc\nlc.record(sys.argv[2])\nlc.table([{'a': 1, 'b': 2.5}], 'tab')\n\
         lc.show(sys.argv[1], 'sys', panel='spot', params={'rings': 3})\n\
         lc.figure({'title': 'F', 'views': [{'label': l, 'panels': [{'series': [{'name': 's', 'points': [[0, 0], [1, 1]]}]}]} for l in ('VA', 'VB')]}, 'fig')\n",
    )
    .unwrap();
    let bundle = dir.join("bundle");
    let args = format!("\"{}\" \"{}\"", c0().display(), bundle.display());
    let first = h.state().c.d.id;
    for _ in 0..2 {
        // show が系のタブを前に出すので、始めた文書に戻す
        h.state_mut().c.switch_doc(first);
        start_script(&mut h, &dir, "res.py", &args);
        script_ends(&mut h);
    }
    let runs = script_runs(&h, first);
    assert_eq!(runs.len(), 2);
    for (_, state, r) in &runs {
        assert_eq!(*state, RunState::Done, "{:?}", r.log);
        assert_eq!((r.results.len(), r.systems.len()), (2, 1), "{:?}", r.log);
        assert_eq!(r.systems[0].panel.as_deref(), Some("spot"));
    }
    // 同じ名前の show でも、前の実行の系は実行ごとの写しを指す（次の実行に上書きされない）
    let (now, before) = (&runs[0].2.systems[0].path, &runs[1].2.systems[0].path);
    assert_ne!(before, now);
    assert!(before.is_file() && now.is_file());
    // show の panel・params は窓の解析のパネルに出る
    let spot = h
        .state()
        .c
        .d
        .lay
        .areas
        .tabs()
        .find_map(|p| match &p.kind {
            Kind::Analysis(a) if a.cmd == "spot" => Some(a.clone()),
            _ => None,
        })
        .expect("spot panel");
    assert_eq!(spot.args.get("rings").map(String::as_str), Some("3"));
    // スクリプトが record で書いた束を開くと、終わった実行として履歴に足される
    h.state_mut().c.switch_doc(first);
    let open = Msg::Run(RunAct::OpenBundle(bundle.clone()));
    h.state_mut().c.msgs.push(open);
    settle(&mut h);
    let runs = script_runs(&h, first);
    assert_eq!((runs.len(), &runs[0].1), (3, &RunState::Done));
    assert_eq!(runs[0].2.results.len(), 2);
    assert!(runs[0].2.systems[0].path.is_file());
    let shown = |h: &Harness<'static, App>| {
        let r = h.state().c.d.p.runs.shown(RunKind::Script);
        r.map(|r| (r.id, r.title())).unwrap()
    };
    assert_eq!(shown(&h), (runs[0].0, format!("#{} bundle", runs[0].0)));
    // カードから束に保存して開き直せる
    let again = dir.join("again");
    let c = &mut h.state_mut().c;
    c.save_script_run(&runs[1].2, runs[1].0, &again);
    let saved = again.join(format!("res-{}", runs[1].0));
    assert!(saved.join("systems/sys.json").is_file() && saved.join("log.txt").is_file());
    // 失敗したスクリプト: 誤りになり、それまでに出した表は残る
    std::fs::write(
        dir.join("bad.py"),
        "import sys, lensbench_client as lc\nlc.table([{'c': 1}], 'part')\nsys.exit(3)\n",
    )
    .unwrap();
    start_script(&mut h, &dir, "bad.py", "");
    script_ends(&mut h);
    let bad = &script_runs(&h, first)[0];
    assert!(matches!(&bad.1, RunState::Failed(e) if e.contains('3')));
    assert_eq!(bad.2.results.len(), 1);
    h.get_by_label("c");
    let _ = std::fs::remove_dir_all(&dir);
    // 前の実行の図と、表を描く（描けて矩形が残る）
    let show = |h: &mut Harness<'static, App>, id: u64, name: &str| {
        let app = h.state_mut();
        app.c.p.script_view.fig_rect = None;
        app.c.p.script_view.pick = name.into();
        app.c.msgs.push(Msg::Run(RunAct::Show(id)));
        settle(h);
    };
    show(&mut h, runs[2].0, "fig");
    assert!(h.state().c.p.script_view.fig_rect.is_some());
    // 2 つ目の見方を選べる（カードの図の見方の選びと並ぶので、2 つ目）
    // 低いエリアでは送った先にあるので、窓を高くしてから押す
    h.set_size(egui::vec2(2200.0, 2400.0));
    settle(&mut h);
    let views = h.query_all_by_label("Figure view");
    views.last().expect("the choice of the views").click();
    settle(&mut h);
    h.get_by_label("VB").click();
    settle(&mut h);
    assert_eq!(h.state().c.p.script_view.figs["fig"].view, 1);
    show(&mut h, runs[1].0, "tab");
    h.get_by_label("b");
    close_served(&mut h);
    lensbench_engine::session::global().set_gui(None);
}

/// スクリプトの実行: lensbench_client.jobs の子はジョブの表に出て（進み具合・終わり・失敗）、子の結果・系は
/// 「ジョブ/名前」で並び、ジョブを選ぶと結果がそのジョブだけになる。停止は孫（ジョブ）も止める。Python が無ければ飛ばす
#[test]
fn script_jobs_show_in_the_table_and_stop_with_the_script() {
    use lensbench_gui_model::script::JobState;
    let _g = serial();
    let mut h = harness(Args::default());
    if !has_python(&mut h) {
        return;
    }
    let dir = std::env::temp_dir().join(format!("lb-jobs-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("one.py"),
        "import sys, os, time, lensbench_client as lc\nn = int(sys.argv[1])\n\
         lc.progress(0.5, 'half')\nprint('hello', n)\nlc.table([{'n': n}], 'res')\n\
         if n == 2: lc.show(sys.argv[2], 'sys')\n\
         if n == 9:\n    open(sys.argv[2], 'w').write(str(os.getpid()))\n    time.sleep(60)\n\
         sys.exit(3 if n == 3 else 0)\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("mc.py"),
        "import sys, lensbench_client as lc\n\
         lc.jobs([[sys.executable, 'one.py', str(i), sys.argv[1]] for i in (1, 2, 3)], names=['s1', 's2', 's3'], parallel=2)\n\
         print('all done')\n",
    )
    .unwrap();
    let args = format!("\"{}\"", c0().display());
    let first = h.state().c.d.id;
    start_script(&mut h, &dir, "mc.py", &args);
    script_ends(&mut h);
    let r = &script_runs(&h, first)[0].2;
    let log = log_of(r);
    let jobs = &r.jobs;
    let st: Vec<_> = jobs.iter().map(|j| (j.name.as_str(), j.state)).collect();
    assert_eq!(
        st,
        vec![
            ("s1", JobState::Done),
            ("s2", JobState::Done),
            ("s3", JobState::Failed(Some(3)))
        ],
        "{log:?}"
    );
    assert_eq!(jobs[0].text, "half");
    // 子のログは「[名前] 」付き、子の進み具合の行はログに出ない
    assert!(log.iter().any(|l| l == "[s2] hello 2"), "{log:?}");
    assert!(log.iter().any(|l| l == "all done"), "{log:?}");
    assert!(!log.iter().any(|l| l.contains("half")), "{log:?}");
    let mut names: Vec<_> = r
        .results
        .iter()
        .map(|x| (x.name.clone(), x.job.clone()))
        .collect();
    names.sort();
    assert_eq!(names[0], ("s1/res".to_string(), Some("s1".to_string())));
    assert_eq!(names.len(), 3);
    let sys = &r.systems;
    assert_eq!(
        (sys.len(), sys[0].name.as_str(), sys[0].job.as_deref()),
        (1, "s2/sys", Some("s2"))
    );
    // ジョブを選ぶと、結果はそのジョブだけ（描いて、そのジョブの表の列が出る）
    h.state_mut().c.switch_doc(first);
    h.state_mut().c.p.script_view.job_pick = Some("s3".into());
    settle(&mut h);
    assert_eq!(h.state().c.p.script_view.pick, "s3/res");
    h.state_mut().c.p.script_view.job_pick = None;
    close_served(&mut h);

    // 停止はジョブの子も止める（Unix はプロセスグループごと）
    #[cfg(unix)]
    {
        let pid_file = dir.join("pid");
        std::fs::write(
            dir.join("long.py"),
            "import sys, lensbench_client as lc\nlc.jobs([[sys.executable, 'one.py', '9', sys.argv[1]]])\n",
        )
        .unwrap();
        let args = format!("\"{}\"", pid_file.display());
        h.state_mut().c.switch_doc(first);
        start_script(&mut h, &dir, "long.py", &args);
        let t0 = Instant::now();
        let pid = loop {
            if let Some(p) = std::fs::read_to_string(&pid_file)
                .ok()
                .and_then(|s| s.trim().parse::<u32>().ok())
            {
                break p;
            }
            assert!(
                t0.elapsed() < Duration::from_secs(30),
                "the job did not start"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        h.state_mut().c.on_run(RunAct::Stop(RunKind::Script));
        script_ends(&mut h);
        let last = &script_runs(&h, first)[0];
        assert_eq!(last.1, lensbench_docedit::runs::RunState::Stopped);
        // 止めた子は無くなるか、親の無いゾンビ（Z）になる
        let gone = |pid: u32| {
            std::fs::read_to_string(format!("/proc/{pid}/stat")).map_or(true, |s| {
                s.rsplit(')')
                    .next()
                    .is_some_and(|r| r.trim_start().starts_with('Z'))
            })
        };
        let t0 = Instant::now();
        while !gone(pid) {
            assert!(
                t0.elapsed() < Duration::from_secs(10),
                "the job {pid} still runs"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    lensbench_engine::session::global().set_gui(None);
}

/// 下書きの Worker が返した開く文書が読めなければ開かない: 今の文書・保存先はそのままで、理由を出す（空の文書にすると
/// 保存先がそのファイルになり、保存で利用者のファイルを空のプロジェクトで上書きする）
#[test]
fn unreadable_opened_doc_is_refused() {
    let _g = serial();
    let mut h = harness(a0());
    let before = (
        h.state().c.d.doc.truth_ref().clone(),
        h.state().c.d.loc.doc_path.clone(),
    );
    let f = root().join("examples/projects/P8_catalog_two.json");
    let v = json!({ "doc": { "blocks": "not a list" } });
    h.state_mut().c.open_doc_peeked(&f, Some(&v));
    let app = h.state();
    assert!(app.c.d.doc.truth_ref() == &before.0, "the document changed");
    assert_eq!(app.c.d.loc.doc_path, before.1);
    assert_eq!(
        app.test_state()["status_error"],
        true,
        "{}",
        app.test_state()
    );
}
