//! 文書のタブ: 別々の計算の場で別々の系を開き、片方の系・結果・編集がもう片方に混ざらない。裏の文書も返事を受け取り、
//! 閉じると場が消え、作業の保存で開き直せる

use super::*;
use crate::app::doc::DocAct;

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
        if d.sys.summary.is_some() && !d.worker.busy() && !results(d).is_empty() {
            return;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(30),
            "doc {id} not loaded: cur {} summary {} busy {} results {} status {:?} {}",
            h.state().c.d.id,
            d.sys.summary.is_some(),
            d.worker.busy(),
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
        (sys(app), results(&app.c.d), app.c.d.doc.combo.clone())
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
        let a = c.doc_by_id(first).unwrap().worker.engine();
        assert!(!std::sync::Arc::ptr_eq(a, c.d.worker.engine()));
        assert_ne!(c.d.work, c.doc_by_id(first).unwrap().work);
        // パネルの id も文書ごとに別（別の窓・図の矩形は id で引く）
        let ids_a = c.doc_by_id(first).unwrap().lay.ids();
        assert!(c.d.lay.ids().iter().all(|i| !ids_a.contains(i)));
    }

    // 2 つ目の文書を編集しても、1 つ目の文書の組合せ・結果は変わらない
    let app = h.state_mut();
    let mut want = app.c.d.doc.combo.clone();
    want.epd += 1.0;
    if let Some(e) = edit::Edit::between(&app.c.d.doc.combo, &want) {
        app.c.msgs.push(Msg::Edit(e));
    }
    settle(&mut h);
    let a = h.state().c.doc_by_id(first).unwrap();
    assert_eq!(results(a), res_a);
    assert_eq!(a.doc.combo, combo_a);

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
    let weak = std::sync::Arc::downgrade(h.state().c.d.worker.engine());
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
    assert!(c.d.doc.combo.picks.is_empty());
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
    let ses = h.state_mut().c.all_sessions();
    assert_eq!(ses.others.len(), 1);
    assert_eq!(ses.at, 1);
    let text = ron::to_string(&ses).unwrap();
    let back: Session = ron::from_str(&text).unwrap();
    assert_eq!(back.others.len(), 1);
    assert_eq!(
        back.others[0].combo,
        h.state().c.doc_by_id(0).unwrap().doc.combo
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
    call("gui_open", json!({ "doc": d1, "panel": "History" })).unwrap();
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

/// 比べる相手: A0 の MTF のパネルで、A0 の入射瞳を変えた文書を選ぶと、その文書でも同じ引数で計算して図に重ねる
/// （相手の曲線は Layer::Other）。相手が変われば計算し直し、相手を閉じると無しに戻る
#[test]
fn compare_overlays_the_other_document() {
    use lensbench_analysis::figure::{Layer, Overlay, Text};
    let _g = serial();
    let mut h = harness(a0());
    let first = h.state().c.d.id;
    // A0 の 1 面の厚さを変えた系（2 つ目の文書）
    let b = std::fs::read(root().join("tests/refs/A0/system.zmx")).unwrap();
    let u: Vec<u16> = b[2..]
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let text = String::from_utf16_lossy(&u).replace("DISZ 5.7999999999999998", "DISZ 4.5");
    let dir = std::env::temp_dir().join(format!("lensbench-cmp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let other = dir.join("system.zmx");
    std::fs::write(&other, text).unwrap();
    h.state_mut().c.msgs.push(Msg::OpenFile(other));
    settle(&mut h);
    let second = h.state().c.d.id;
    settle_doc(&mut h, second);
    doc_act(&mut h, DocAct::Switch(first));
    settle_doc(&mut h, first);
    // MTF のパネルで相手を選ぶ
    let mtf = {
        let c = &mut h.state_mut().c;
        let (_, p) =
            c.d.lay
                .dock
                .iter_all_tabs_mut()
                .find(|(_, p)| matches!(&p.kind, Kind::Analysis(a) if a.cmd == "mtf"))
                .expect("mtf panel");
        let Kind::Analysis(a) = &mut p.kind else {
            unreachable!()
        };
        a.compare = Some(second);
        p.id
    };
    let cmp = |h: &Harness<'static, App>| {
        let r = &h.state().c.d.results[&mtf];
        r.cmp.as_ref().and_then(|c| c.value.clone())
    };
    let t0 = Instant::now();
    while cmp(&h).is_none() {
        assert!(
            t0.elapsed() < Duration::from_secs(30),
            "{}",
            h.state().test_state()
        );
        settle(&mut h);
    }
    let r = &h.state().c.d.results[&mtf];
    let mine = r.value.clone().unwrap();
    let theirs = cmp(&h).unwrap();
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
    // 相手を閉じると無しに戻る（選びの欄を描いたときに）
    h.state_mut().c.close_doc_now(second);
    settle(&mut h);
    let compare = h
        .state()
        .c
        .d
        .lay
        .dock
        .iter_all_tabs()
        .find_map(|(_, p)| match &p.kind {
            Kind::Analysis(a) if p.id == mtf => Some(a.compare),
            _ => None,
        });
    assert_eq!(compare, Some(None));
}
