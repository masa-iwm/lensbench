//! `lensbench_gui_model::overlay` の試験

use lensbench_gui_model::overlay::{Kind, Overlay};
use lensbench_gui_model::plane::ViewPlane;
use serde_json::json;

/// configs の答えから一覧を作り、選んだものだけを渡す。読み直しても同じ名前の選びは残る
#[test]
fn picks_survive_a_reload() {
    let mut o = Overlay::default();
    assert!(!o.update(&json!({ "cfgs": 1, "states": ["A"], "paths": ["TT", "RR"] })));
    assert_eq!(o.items.len(), 2, "one state is the system itself");
    assert!(!o.any());
    o.offset = [30.0, 0.0];
    assert!(o.shift(ViewPlane::Yz).is_empty(), "nothing is overlaid");
    o.set(Kind::Path, "RR", true);
    assert_eq!(o.pick(Kind::Path).as_deref(), Some("RR"));
    assert_eq!(o.shift(ViewPlane::Yz), [0.0, 0.0, 30.0]);
    assert!(!o.update(&json!({ "cfgs": 1, "paths": ["RR", "TT", "TR"] })));
    assert_eq!(o.pick(Kind::Path).as_deref(), Some("RR"));
    // 選んでいた物が無くなれば頼み直す。光束は 1 本でも選べる
    assert!(o.update(&json!({ "cfgs": 1, "beams": ["ref"] })));
    o.set(Kind::Beam, "ref", true);
    assert_eq!(o.pick(Kind::Beam).as_deref(), Some("ref"));
    o.update(&json!({ "cfgs": 3 }));
    o.set(Kind::Cfg, "1", true);
    o.set(Kind::Cfg, "3", true);
    assert_eq!(o.pick(Kind::Cfg).as_deref(), Some("1,3"));
    // serve の params（xz 面ではずらす量の縦が x）
    o.offset = [10.0, 5.0];
    let p = serde_json::Value::Object(o.params(ViewPlane::Xz));
    // 1 つずつ選べば今の系も一緒に描く（選んだ物だけにすると、今見ている系が図から消える）
    let all =
        json!({ "cfgs": "1,3", "with_current": "Current system", "offset": [5.0, 0.0, 10.0] });
    assert_eq!(p, all);
}

/// ファイルに書いて開き直しても、重ねる選びとずらす量が残る。無くなった状態は一覧が届くと外れる
#[test]
fn the_overlay_goes_through_the_file() {
    use lensbench_docedit::board::Board;
    let mut o = Overlay::default();
    assert!(o.filed().is_empty());
    let now = json!({ "states": ["A", "B", "C"], "paths": ["TT", "RR"] });
    o.update(&now);
    o.set(Kind::State, "B", true);
    o.set(Kind::State, "C", true);
    o.set_all(Kind::Path, true);
    o.offset = [0.0, 40.0];
    let b = Board {
        overlay: o.filed(),
        ..Board::default()
    };
    let v = b.to_value();
    assert_eq!(
        v,
        json!({ "overlay": { "states": ["B", "C"], "beam_paths": "all", "offset": [0.0, 40.0] } })
    );
    let mut p = Overlay::of_file(&Board::from_value(&v).unwrap().overlay);
    p.update(&now);
    assert_eq!(p, o);
    assert!(p.update(&json!({ "states": ["A", "B"], "paths": ["TT", "RR"] })));
    assert_eq!(p.pick(Kind::State).as_deref(), Some("B"));
    assert!(Board::from_value(&json!({ "overlay": { "state": ["B"] } })).is_err());
}

/// 「すべて」は印で持ち、後から足した状態も重ねる。1 つ外すと残りの選びになる
#[test]
fn all_follows_the_list() {
    let mut o = Overlay::default();
    let states =
        |n: usize| json!({ "states": (0..n).map(|i| format!("s{i}")).collect::<Vec<_>>() });
    o.update(&states(2));
    o.set(Kind::State, "s1", true);
    o.set_all(Kind::State, true);
    assert_eq!(o.pick(Kind::State).as_deref(), Some("all"));
    assert_eq!(o.with_current(), None);
    // 頼む字は同じ（serve の all が今の全部）なので頼み直さない。足した物にも印が付く
    assert!(!o.update(&states(3)));
    assert!(o.of(Kind::State).all(|x| o.is_on(x)));
    // 重ねられない数になると外れ、戻ると付く
    assert!(o.update(&states(1)));
    assert!(!o.any() && o.wanted() && o.pick(Kind::State).is_none());
    assert!(o.update(&states(3)));
    assert_eq!(o.pick(Kind::State).as_deref(), Some("all"));
    o.set(Kind::State, "s0", false);
    assert!(!o.is_all(Kind::State));
    assert_eq!(o.pick(Kind::State).as_deref(), Some("s1,s2"));
    o.set_all(Kind::State, true);
    o.set_all(Kind::State, false);
    assert_eq!(o.pick(Kind::State).as_deref(), Some("s1,s2"));
}

/// 光束の「すべて」は名前で渡す（serve の all は解析から外した光束を除く）。足せば頼み直す
#[test]
fn all_beams_are_named() {
    let mut o = Overlay::default();
    o.update(&json!({ "beams": ["a", "b"] }));
    o.set_all(Kind::Beam, true);
    assert_eq!(o.pick(Kind::Beam).as_deref(), Some("a,b"));
    assert!(o.update(&json!({ "beams": ["a", "b", "c"] })));
    assert_eq!(o.pick(Kind::Beam).as_deref(), Some("a,b,c"));
}
