//! Web 版の別の窓: 右の設定のガラスの欄と、ガラスの一覧の受け渡し

use super::*;

/// Web 版で右の設定とガラスの一覧を別の窓に出しても、「カタログで探す…」と「使う」がつながる: 行き先の欄は見え方の写しで
/// 一覧の窓へ、名前は元のタブを通って設定を描く窓だけへ届き、文書の操作になって元のタブに 1 回だけ入る
#[test]
fn glass_field_and_list_work_across_windows() {
    use super::super::copy_panel::{Fwd, GlassAsk, ViewCopy};
    fn wire<T: serde::Serialize + serde::de::DeserializeOwned>(x: &T) -> T {
        serde_json::from_value(serde_json::to_value(x).unwrap()).unwrap()
    }
    let _g = serial();
    let r = root();
    let start = || {
        let mut h = harness_quiet(Args {
            open: Some(r.join("examples/projects/P19_tube_cage.json")),
            glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
            ..Args::default()
        });
        settle(&mut h);
        h
    };
    let (mut main, mut set, mut list) = (start(), start(), start());
    for w in [&mut set, &mut list] {
        w.state_mut().c.d.popup_doc.copies.follower = true;
        w.state_mut().c.msgs.clear();
    }
    let draw = |h: &mut Harness<'static, App>| {
        let c = &mut h.state_mut().c;
        let _ = egui::Context::default().run_ui(Default::default(), |ui| {
            c.sel_in(ui.ctx());
            c.settings_ui(ui);
        });
    };
    let glass = |h: &mut Harness<'static, App>| {
        let v = serde_json::to_value(h.state_mut().c.d.doc.truth()).unwrap();
        let b = v["blocks"].as_array().unwrap().clone();
        let b = b.into_iter().find(|b| b["id"] == "L1").unwrap();
        b["source"]["surfaces"][0]["medium"].clone()
    };
    // 元のタブで L1 を選ぶ。設定は別の窓だけが描く
    let ids = main.state().c.d.doc.view().ids();
    let k = ids.iter().position(|x| x == "L1").unwrap();
    main.state_mut().c.select_elem(k);
    draw(&mut main);
    main.state_mut().c.d.p.glass_to = None;
    let view = ViewCopy::of(&main.state().c);
    wire(&view).apply(&mut set.state_mut().c);
    // 系の写しが選択より後に着いても、選択は残る
    let c = &mut set.state_mut().c;
    let mut loaded = c.d.sys.summary.clone().unwrap();
    loaded["file"] = json!("copy.json");
    c.d.sys.loaded = lensbench_gui_model::doc_core::Loading::Other;
    c.on_loaded(loaded);
    draw(&mut set);
    let view = ViewCopy::of(&set.state().c);
    let to = view.glass_to.clone().expect("the glass field of L1");
    assert_eq!(to.text, "N-BK7");
    // 設定の窓の見え方が元のタブを通って一覧の窓へ: 行き先が分かる
    let f = wire(&Fwd::View { view });
    main.state_mut().c.take_fwd(1, f);
    let view = ViewCopy::of(&main.state().c);
    wire(&view).apply(&mut list.state_mut().c);
    assert_eq!(list.state().c.d.p.glass_to.as_ref(), Some(&to));
    let forward = |main: &mut Harness<'static, App>, m: Msg| {
        let f = wire(&Fwd::from_msg(&m).expect("sent to the main tab"));
        main.state_mut().update(f.into_msg().unwrap());
    };
    // 「カタログで探す…」: 今のガラスを見せる頼みは一覧の窓へ 1 回だけ
    forward(&mut main, Msg::ShowGlass(to.text.clone()));
    let c = &mut main.state_mut().c;
    assert_eq!(c.glass_for(&Kind::Settings), None);
    let ask = c.glass_for(&Kind::Glasses).expect("to the glass window");
    assert_eq!(ask, GlassAsk::Show("N-BK7".into()));
    assert_eq!(c.glass_for(&Kind::Glasses), None);
    // 「使う」: 名前は設定の窓へ 1 回だけ。設定の窓が欄に入れ、文書の操作が元のタブへ戻る
    forward(&mut main, Msg::UseGlass(Box::new(to), "N-LAK9".into()));
    let c = &mut main.state_mut().c;
    let ask = c
        .glass_for(&Kind::Settings)
        .expect("to the settings window");
    assert_eq!(c.glass_for(&Kind::Settings), None);
    assert_eq!(glass(&mut main), "N-BK7");
    set.state_mut().c.take_glass(wire(&ask));
    set.state_mut().c.msgs.clear();
    draw(&mut set);
    let fwd: Vec<Fwd> = (set.state().c.msgs.iter())
        .filter_map(Fwd::from_msg)
        .collect();
    assert_eq!(fwd.len(), 1, "{fwd:?}");
    assert_eq!(glass(&mut set), "N-BK7");
    main.state_mut().c.take_fwd(1, wire(&fwd[0]));
    settle(&mut main);
    assert_eq!(glass(&mut main), "N-LAK9");
}
