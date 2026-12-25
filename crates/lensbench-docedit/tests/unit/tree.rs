//! 構造の木（`tree`）の試験: 行の並び・選択との対応・経路の外の要素・開閉とキーの動き

use std::rc::Rc;

use super::expect::docs;
use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::selection::{Pick, Place, Selection};
use lensbench_docedit::tree::{is_end_detector, reach, Act, Section, Tree, TreeView, What};
use lensbench_project::Project;

/// 見本を画面で開いたときの文書（無い id を付けた形）
fn open(name: &str) -> Project {
    let mut all = docs(&[], &[&format!("examples/projects/{name}.json")]);
    all.pop().expect(name).1
}

fn tree(p: &Project, v: &GuiView) -> Tree {
    Tree::build(p, v, &DocView::build(p, v.shown(), v))
}

/// 木を字にする: 段の字下げ・名前・印（- は経路の外）
fn text(t: &Tree) -> Vec<String> {
    (t.nodes.iter())
        .map(|n| {
            let off = if n.on_path { "" } else { " -" };
            format!("{}{}{off}", "  ".repeat(n.depth), n.name)
        })
        .collect()
}

fn at(t: &Tree, name: &str) -> usize {
    (t.nodes.iter().position(|n| n.name == name)).unwrap_or_else(|| panic!("{name}: {:?}", text(t)))
}

/// BS の口の先は口の行の下に並び、状態を替えると経路の外の印が入れ替わる。経路の外の要素は押せず、reach が通る状態を選ぶ
#[test]
fn ports_and_states() {
    let p = open("P16_twyman_green");
    let mut v = GuiView::default();
    v.set_state(Some("test arm".into()));
    let t = tree(&p, &v);
    let want = [
        "System",
        "Elements",
        "  Aperture stop",
        "  BS",
        "    BS:B",
        "      TEST",
        "      M_TEST",
        "    BS:C",
        "      M_REF -",
        "States",
        "  Base",
        "  test arm",
        "  reference arm",
    ];
    assert_eq!(text(&t), want);
    let test = &t.nodes[at(&t, "TEST")];
    assert_eq!(test.act(), Some(Act::Pick(Pick::Element("TEST".into()))));
    let m = &t.nodes[at(&t, "M_REF")];
    assert_eq!(m.act(), None);
    assert!(t.nodes[at(&t, "test arm")].current(&v));
    assert!(!t.nodes[at(&t, "Base")].current(&v));
    let r = reach(&p, &v, "M_REF").expect("the reference arm passes M_REF");
    assert_eq!(r.state.as_deref(), Some("reference arm"));
    let t = tree(&p, &r);
    assert!(t.nodes[at(&t, "M_REF")].on_path);
    assert!(!t.nodes[at(&t, "TEST")].on_path);
    // 無い要素を通る見え方は無い
    assert_eq!(reach(&p, &v, "nowhere"), None);
}

/// カタログの品を落とす所: 群はその最後の要素の後ろ、経路の外の要素と、経路の上に要素の無い群には落とせない
#[test]
fn drop_places() {
    let mut j = serde_json::to_value(open("P16_twyman_green")).unwrap();
    fn wrap(j: &mut serde_json::Value) {
        match j {
            serde_json::Value::Array(a) => {
                for b in a {
                    if b["id"] == "M_REF" {
                        *b = serde_json::json!({"type": "group", "id": "GR", "blocks": [b.take()]});
                    } else {
                        wrap(b);
                    }
                }
            }
            serde_json::Value::Object(o) => o.values_mut().for_each(wrap),
            _ => {}
        }
    }
    wrap(&mut j["blocks"]);
    let p: Project = serde_json::from_value(j).unwrap();
    let place = |state: &str, name: &str| {
        let mut v = GuiView::default();
        v.set_state(Some(state.into()));
        let t = tree(&p, &v);
        let dv = DocView::build(&p, v.shown(), &v);
        let id = |k: usize| dv.ids()[k].clone();
        match t.nodes[at(&t, name)].drop_place(&dv, &p) {
            Some(Place::After(k)) => format!("after {}", id(k)),
            o => format!("{o:?}"),
        }
    };
    assert_eq!(place("test arm", "TEST"), "after TEST");
    assert_eq!(place("test arm", "M_REF"), "None");
    assert_eq!(place("test arm", "GR"), "None");
    assert_eq!(place("reference arm", "GR"), "after M_REF");
    assert_eq!(place("test arm", "System"), "Some(End)");
    assert_eq!(place("test arm", "Elements"), "Some(Front)");
}

/// 光束のある系では、経路の外の要素は通る光束を選ぶ（状態が無い系でも届く）
#[test]
fn reach_picks_a_beam() {
    let p = open("P20_mach_zehnder");
    let mut v = GuiView::default();
    v.set_beam(&p, "arm T");
    let t = tree(&p, &v);
    assert!(t.nodes[at(&t, "M1")].on_path);
    assert!(!t.nodes[at(&t, "M2")].on_path);
    assert!(t.nodes[at(&t, "arm T")].current(&v));
    assert_eq!(
        t.nodes[at(&t, "arm T")].act(),
        Some(Act::Pick(Pick::Beam("arm T".into())))
    );
    let r = reach(&p, &v, "M2").expect("arm R passes M2");
    assert_eq!(r.beam.as_deref(), Some("arm R"));
}

/// 群の行の下に群の要素。群・機構部品の行と選択の対応
#[test]
fn groups_and_mechanics() {
    let p = open("P17_zoom_three_groups");
    let t = tree(&p, &GuiView::default());
    let g = at(&t, "G2");
    assert_eq!(t.nodes[g].what, What::Group("G2".into()));
    assert_eq!(t.nodes[g].act(), Some(Act::Pick(Pick::Group("G2".into()))));
    assert_eq!(t.nodes[g + 1].parent, Some(g));
    let mut s = Selection::default();
    assert_eq!(t.picked(&s), Some(0));
    s.choose(Pick::Group("G2".into()));
    assert_eq!(t.picked(&s), Some(g));

    let p = open("P19_tube_cage");
    let t = tree(&p, &GuiView::default());
    let m = at(&t, "tube");
    assert_eq!(t.nodes[m].act(), Some(Act::Mech("tube".into())));
    let h = t.nodes[m].parent.unwrap();
    assert_eq!(t.nodes[h].what, What::Section(Section::Mechanics));
    let mut s = Selection::default();
    s.set_mech(Some("tube"));
    assert!(t.nodes[m].selected(&s) && !t.nodes[0].selected(&s));
}

/// 全部の見本で、行の鍵が重ならず（開閉・今の行が別の行と混ざらない）、経路の上の要素がどれも木にある
#[test]
fn every_example_has_unique_keys_and_all_elements() {
    let all = docs(
        &["examples/projects"],
        &["crates/lensbench-docedit/tests/data/bs_in_group.json"],
    );
    assert!(all.len() > 20, "{}", all.len());
    for (f, p) in all {
        let v = GuiView::default();
        let t = tree(&p, &v);
        let mut keys: Vec<_> = t.nodes.iter().map(|n| n.key()).collect();
        keys.sort();
        let all = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), all, "{f}: {:?}", text(&t));
        for id in DocView::build(&p, None, &v).ids() {
            let k = at(&t, &id);
            assert!(t.nodes[k].on_path, "{f}: {id}");
        }
    }
}

/// 開閉とキー: 閉じると下の行が隠れて今の行は閉じた行へ移り、外で選ぶと親が開いてその行に来る
#[test]
fn folding_and_moving() {
    let p = open("P16_twyman_green");
    let t = Rc::new(tree(&p, &GuiView::default()));
    let (bs, test) = (at(&t, "BS"), at(&t, "TEST"));
    let mut v = TreeView::default();
    let mut s = Selection::default();
    v.sync(&t, &s);
    assert_eq!(v.rows().len(), t.nodes.len());
    assert_eq!(v.step(1), Some(0));
    s.choose(Pick::Element("TEST".into()));
    assert!(v.sync(&t, &s));
    assert_eq!(v.cursor(), Some(test));
    // 同じ選択では送り直さない
    assert!(!v.sync(&t, &s));
    v.set_open(bs, false);
    assert_eq!(v.cursor(), Some(bs));
    assert!(!v.rows().contains(&test));
    // 外で選び直すと開く
    s.choose(Pick::Element("BS".into()));
    v.sync(&t, &s);
    s.choose(Pick::Element("TEST".into()));
    assert!(v.sync(&t, &s));
    assert!(v.is_open(bs));
    assert_eq!(v.cursor(), Some(test));
    // 選択を外しても今の行はそのまま
    s.clear();
    assert!(!v.sync(&t, &s));
    assert_eq!(v.cursor(), Some(test));
    // ← で親へ、もう一度で閉じる、→ で開く、→ で最初の子
    assert_eq!(v.left(), Some(at(&t, "BS:B")));
    assert_eq!(v.left(), None);
    assert!(!v.is_open(at(&t, "BS:B")));
    assert_eq!(v.right(), None);
    assert_eq!(v.right(), Some(test));
    // 端で止まる
    assert_eq!(v.step(isize::MAX), v.rows().last().copied());
    assert_eq!(v.step(1), v.rows().last().copied());
    assert_eq!(v.step(isize::MIN), Some(0));
}

/// 今の行の要素を消すと近くの行へ移り、次の ↓ が頭の行へ飛ばない（次の要素、最後の要素なら前の行）
#[test]
fn removing_the_current_row_stays_near() {
    let mut p = open("P5_triplet_blocks");
    let ids = DocView::build(&p, None, &GuiView::default()).ids();
    let t = Rc::new(tree(&p, &GuiView::default()));
    let mut v = TreeView::default();
    let s = Selection::default();
    v.sync(&t, &s);
    v.set_cursor(at(&t, &ids[1]));
    p.blocks.retain(|b| b.id() != ids[1]);
    let t = Rc::new(tree(&p, &GuiView::default()));
    v.sync(&t, &s);
    assert_eq!(v.cursor(), Some(at(&t, &ids[2])));
    // 最後の要素
    let last = ids.last().unwrap();
    v.set_cursor(at(&t, last));
    p.blocks.retain(|b| b.id() != last.as_str());
    let t = Rc::new(tree(&p, &GuiView::default()));
    v.sync(&t, &s);
    assert_eq!(v.cursor(), Some(at(&t, &ids[ids.len() - 2])));
}

/// 口の先の検出器: 今の経路が終わる口の物だけがシステムの検出器（押すとシステムの設定）。ほかの口の物は経路の外で、
/// その口で終わる光束に替えて見る
#[test]
fn port_detectors_follow_the_path() {
    let mut v = serde_json::to_value(open("P20_mach_zehnder")).unwrap();
    let cam = |id: &str| {
        serde_json::json!({"type": "camera", "id": id,
            "sensor": {"pixel_um": 5, "pixels": [10, 10], "qe": 1}})
    };
    let bs1 = v["blocks"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|b| b["type"] == "splitter")
        .unwrap();
    let last = bs1["ports"]["b"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap();
    for (port, id) in [("b", "bright"), ("c", "dark")] {
        last["ports"][port].as_array_mut().unwrap().push(cam(id));
    }
    v["beams"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"name": "out", "path": "TR"}));
    let p = Project::from_json(&v.to_string()).unwrap();
    let mut view = GuiView::default();
    view.set_beam(&p, "arm T");
    let acts = |view: &GuiView| {
        let t = tree(&p, view);
        ["bright", "dark"].map(|id| {
            let n = t.nodes.iter().find(|n| n.name == id).unwrap();
            (n.on_path, n.act() == Some(Act::System))
        })
    };
    let first = acts(&view);
    assert_eq!(first.iter().filter(|x| **x == (true, true)).count(), 1);
    assert_eq!(first.iter().filter(|x| **x == (false, false)).count(), 1);
    let off = if first[0].0 { "dark" } else { "bright" };
    let to = reach(&p, &view, off).unwrap();
    assert_eq!(to.beam.as_deref(), Some("out"));
    assert!(is_end_detector(&p, &to, off) && !is_end_detector(&p, &view, off));
    assert_eq!(acts(&to), [first[1], first[0]]);
}
