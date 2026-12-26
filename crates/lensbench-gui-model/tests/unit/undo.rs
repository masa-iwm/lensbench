//! 元に戻すの段（組合せの段・serve の段の一覧）の試験

use lensbench_docedit::steps::Step;
use lensbench_gui_model::undo::{ComboHist, ServeHist};

/// 組合せの段: 入力・ドラッグの途中は積まず、落ち着いたら 1 段。戻す・やり直す、戻した後に変えるとやり直す段は消える
#[test]
fn combo_history_steps() {
    use lensbench_gui_model::combo_doc::ComboDoc;
    let mut h = ComboHist::default();
    // 版は文書が画面ごとに進める（ここでは変えるたびに sync）
    let mut d = ComboDoc::default();
    let set = |d: &mut ComboDoc, name: &str| {
        d.edit_truth(|p| p.name = name.into());
    };
    let step = |h: &mut ComboHist, d: &mut ComboDoc, back: bool, n: usize| h.step(d, back, n).0 > 0;
    d.sync();
    let name0 = d.name().to_string();
    h.track(&mut d, (false, false, None));
    assert!(!h.can(&d, true));
    set(&mut d, "a");
    h.track(&mut d, (true, false, None));
    set(&mut d, "ab");
    h.track(&mut d, (true, false, None));
    assert!(h.local_len(true) == 0 && h.can(&d, true));
    h.track(&mut d, (false, false, None));
    assert_eq!(h.local_len(true), 1);
    // 同じ版のままなら比べ直さず、元に戻す段も増えない
    h.track(&mut d, (false, false, None));
    assert_eq!(h.local_len(true), 1);
    // 段は文書の操作で持つ
    assert!(h.top_is_ops());
    set(&mut d, "x");
    h.track(&mut d, (false, false, None));
    assert_eq!(h.list(true).len(), 2);
    assert!(
        h.list(true)[0].title.contains("name"),
        "{:?}",
        h.list(true)[0]
    );
    assert!(step(&mut h, &mut d, true, 1));
    assert_eq!(d.name(), "ab");
    assert!(step(&mut h, &mut d, true, 1));
    assert_eq!(d.name(), name0);
    assert!(!step(&mut h, &mut d, true, 1));
    assert!(step(&mut h, &mut d, false, 1));
    assert_eq!(d.name(), "ab");
    h.track(&mut d, (false, false, None));
    assert!(h.can(&d, true));
    set(&mut d, "y");
    h.track(&mut d, (false, false, None));
    assert!(!h.can(&d, false));
    assert!(step(&mut h, &mut d, true, 1));
    assert_eq!(d.name(), "ab");
    // まとめて 2 段戻す
    assert!(step(&mut h, &mut d, true, 2));
    assert_eq!(d.name(), name0);
    assert!(step(&mut h, &mut d, false, 2));
    assert_eq!(d.name(), "y");
}

/// 段は時間では区切らない: 欄に入力している間は 1 段のまま、別の欄へ移るか欄を離れたら区切る。
/// 操作の前後の commit も区切り（変わっていなければ段を足さない）
#[test]
fn steps_split_by_focus_not_time() {
    use lensbench_gui_model::combo_doc::ComboDoc;
    let mut h = ComboHist::default();
    let mut d = ComboDoc::default();
    let set = |d: &mut ComboDoc, name: &str| {
        d.edit_truth(|p| p.name = name.into());
    };
    let (fa, fb) = (Some(1), Some(2));
    d.sync();
    h.track(&mut d, (false, false, None));
    // 欄に入った（まだ変えていない）
    h.track(&mut d, (true, false, fa));
    set(&mut d, "a");
    h.track(&mut d, (true, false, fa));
    std::thread::sleep(std::time::Duration::from_millis(900));
    set(&mut d, "ab");
    h.track(&mut d, (true, false, fa));
    assert!(h.local_len(true) == 0);
    // 別の欄へ移った: 前の欄の入力が 1 段
    set(&mut d, "abc");
    h.track(&mut d, (true, false, fb));
    assert_eq!(h.local_len(true), 1);
    h.track(&mut d, (false, false, None));
    assert_eq!(h.local_len(true), 1);
    h.commit(&mut d);
    assert_eq!(h.local_len(true), 1);
    d.edit_truth(|p| p.name = "x".into());
    h.commit(&mut d);
    assert_eq!(h.local_len(true), 2);
}

/// 段は文書の正と見え方で比べる: 見え方（ロック）だけ変えても 1 段、戻すと見え方も戻る
#[test]
fn view_only_change_is_a_step() {
    use lensbench_gui_model::combo_doc::ComboDoc;
    let mut d = ComboDoc::default();
    d.put_doc(
        lensbench_gui_model::combo_doc::lens_doc(2.5, 2.0, &[5.0]),
        &Default::default(),
    )
    .unwrap();
    let mut h = ComboHist::default();
    h.track(&mut d, (false, false, None));
    let id = d.view().ids()[0].clone();
    let mut v = d.gui_view().clone();
    v.set_lock(&id, true, false);
    d.apply_ops(&[], Some(&v)).unwrap();
    assert!(d.gui_view().is_locked(&id));
    h.track(&mut d, (false, false, None));
    assert_eq!(h.local_len(true), 1);
    assert!(h.step(&mut d, true, 1).0 > 0);
    assert!(!d.gui_view().is_locked(&id));
    assert!(h.step(&mut d, false, 1).0 > 0);
    assert!(d.gui_view().is_locked(&id));
}

/// 写しが今の組合せと同じかは、版が同じ間は比べ直さず、組合せが変わって版が進めば比べ直す
#[test]
fn gpn13_snap_follows_rev() {
    use lensbench_gui_model::combo_doc::{ComboDoc, Snap};
    let mut d = ComboDoc::default();
    d.sync();
    let s = Snap::of(&d);
    assert!(s.same(&d));
    let name0 = d.name().to_string();
    d.edit_truth(|p| p.name = "changed".into());
    assert!(!s.same(&d));
    d.edit_truth(|p| p.name = name0);
    assert!(s.same(&d));
    assert!(!Snap::default().same(&d));
}

/// serve の段の写し: 同じ名前の段が並んでも、それぞれが積んだ時刻を持ち、戻す・やり直すの間も変わらない
#[test]
fn serve_steps_keep_their_times() {
    let sent: Vec<Step> = (0..4).map(|_| Step::new("A", Vec::new())).collect();
    let at = |k: usize| sent[k].at;
    let mut h = ServeHist::default();
    let mut reply = |undo: usize, redo: usize, sent: &[Step], moved: bool| {
        let v = |n: usize| vec![serde_json::json!({ "gui": "A" }); n];
        let r = serde_json::json!({ "undo_list": v(undo), "redo_list": v(redo) });
        h.absorb(&r, sent, moved);
        let ats = |back: bool| h.list(back).iter().map(|s| s.at).collect::<Vec<_>>();
        (ats(true), ats(false))
    };
    assert_eq!(reply(1, 0, &sent[..1], false), (vec![at(0)], vec![]));
    let three = (vec![at(2), at(1), at(0)], vec![]);
    assert_eq!(reply(3, 0, &sent[..3], false), three);
    let back = (vec![at(0)], vec![at(1), at(2)]);
    assert_eq!(reply(1, 2, &sent[..3], true), back);
    assert_eq!(reply(3, 0, &sent[..3], true), three);
    assert_eq!(reply(1, 2, &sent[..3], true), back);
    // 戻してから変えた: 新しい段は、捨てた段の時刻を引き継がない
    let new = (vec![at(3), at(0)], vec![]);
    assert_eq!(reply(2, 0, &sent, false), new);
    // 段の数の上限で一番古い段が落ちても、残りの時刻はずれない
    let named: Vec<Step> = ["B", "C", "D"].map(|t| Step::new(t, Vec::new())).into();
    let list = |t: &[&str]| {
        t.iter()
            .map(|t| serde_json::json!({ "gui": t }))
            .collect::<Vec<_>>()
    };
    let mut h = ServeHist::default();
    for (undo, n) in [(["C", "B"], 2), (["D", "C"], 3)] {
        let r = serde_json::json!({ "undo_list": list(&undo), "redo_list": [] });
        h.absorb(&r, &named[..n], false);
    }
    let ats: Vec<_> = h.list(true).iter().map(|s| s.at).collect();
    assert_eq!(ats, [named[2].at, named[1].at]);
}

/// 状態を選んで見て回っても段にならず、やり直す段も残る。元に戻すと、その変更をした所の状態に戻る
#[test]
fn looking_at_the_states_adds_no_step() {
    use lensbench_gui_model::combo_doc::ComboDoc;
    let mut d = ComboDoc::default();
    let mut p = lensbench_gui_model::combo_doc::lens_doc(2.5, 2.0, &[5.0]);
    p.states =
        serde_json::from_value(serde_json::json!([{"name": "wide"}, {"name": "tele"}])).unwrap();
    d.put_doc(p, &Default::default()).unwrap();
    let idle = (false, false, None);
    let look = |h: &mut ComboHist, d: &mut ComboDoc, st: Option<&str>| {
        let mut v = d.gui_view().clone();
        v.set_state(st.map(str::to_owned));
        d.apply_ops(&[], Some(&v)).unwrap();
        h.track(d, idle);
    };
    let mut h = ComboHist::default();
    h.track(&mut d, idle);
    for st in [Some("wide"), Some("tele"), None, Some("wide")] {
        look(&mut h, &mut d, st);
    }
    assert!(h.list(true).is_empty() && !h.can(&d, true));
    assert_eq!(h.serve_step, None);

    d.edit_truth(|p| p.name = "a".into());
    h.track(&mut d, idle);
    look(&mut h, &mut d, Some("tele"));
    assert_eq!(h.local_len(true), 1);
    let title = h.list(true)[0].title.clone();
    assert_eq!(h.serve_step, Some(title));
    // 戻すと、変えたときに見ていた状態へ
    assert!(h.step(&mut d, true, 1).0 > 0);
    assert_eq!(d.gui_view().state.as_deref(), Some("wide"));
    assert_ne!(d.name(), "a");
    // 戻した後に見て回っても、やり直せる
    look(&mut h, &mut d, None);
    assert!(h.can(&d, false));
    assert!(h.step(&mut d, false, 1).0 > 0);
    assert_eq!(d.name(), "a");
}
