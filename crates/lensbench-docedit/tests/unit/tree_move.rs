//! 木の行を引いて動かす操作（`tree_move`）の試験: 並び・群・BS の口の先への出し入れ、前後の入れ替えと同じ結果になること、
//! 参照が付いて行くこと、断る所

use std::rc::Rc;

use super::expect::docs;
use super::gap_keep::{total, walk_ids};
use lensbench_docedit::doc_edit::swap_ops;
use lensbench_docedit::doc_open;
use lensbench_docedit::doc_view::DocView;
use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::selection::Selection;
use lensbench_docedit::tree::{Tree, TreeView};
use lensbench_docedit::tree_move::{
    group_marked_ops, merge_marked_ops, move_ops, remove_marked_ops, Lift, Mark, Spot,
};
use lensbench_project::doc_ops::apply;
use lensbench_project::{Block, Project};
use serde_json::{json, Value};

fn open(name: &str) -> Project {
    let mut all = docs(&[], &[&format!("examples/projects/{name}.json")]);
    all.pop().expect(name).1
}

fn lens(id: &str) -> Value {
    json!({"type": "lens", "id": id, "source": {"surfaces": [
        {"radius": 50, "t": 3, "medium": "N-BK7", "semi": 5}, {"radius": -50, "semi": 5}]}})
}

fn air(t: f64) -> Value {
    json!({"type": "air", "t": t})
}

fn doc(blocks: Value, more: Value) -> Project {
    let mut v = json!({
        "wavelengths": [{"um": 0.5876}], "glass_catalogs": ["SCHOTT"],
        "aperture": {"type": "epd", "value": 6}, "fields": {"points": [[0, 0]]},
        "blocks": blocks
    });
    for (k, x) in more.as_object().unwrap() {
        v[k] = x.clone();
    }
    doc_open::open(&v, "/".as_ref()).unwrap()
}

/// L1 5 G[L2 6 L3] 7 L4 8
fn grouped(more: Value) -> Project {
    let g = json!({"type": "group", "id": "G", "blocks": [lens("L2"), air(6.0), lens("L3")]});
    let b = json!([lens("L1"), air(5.0), g, air(7.0), lens("L4"), air(8.0)]);
    doc(b, more)
}

/// 並びを字に（空気は厚さ、群は [ ]、口の先は { }）
fn text(bs: &[Block]) -> String {
    let one = |b: &Block| match b {
        Block::Air { t, .. } => format!("{t}"),
        Block::Group { id, blocks, .. } => format!("{id}[{}]", text(blocks)),
        Block::Splitter { id, spec, .. } if !spec.ports.is_empty() => {
            let p = &spec.ports;
            format!("{id}{{{} | {} | {}}}", text(&p.b), text(&p.c), text(&p.d))
        }
        b => b.id().to_string(),
    };
    let t = bs.iter().map(one).collect::<Vec<_>>().join(" ");
    // 開くときに置く前の絞りと 0 の空気は書かない
    t.strip_prefix(" 0 ").map(str::to_string).unwrap_or(t)
}

fn moved(p: &Project, ids: &[&str], to: Spot) -> Result<Project, String> {
    let ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
    move_ops(p, &GuiView::default(), &ids, &to).and_then(|ops| apply(p, &ops))
}

fn after(x: &str) -> Spot {
    Spot::After(x.into())
}

fn before(x: &str) -> Spot {
    Spot::Before(x.into())
}

/// 要素・群を前後・群の中と外へ。間隔の合計は変わらず、空になった群は無くなる
#[test]
fn elements_move_and_the_gaps_keep_their_total() {
    let p = grouped(json!({}));
    let t = |ids: &[&str], to: Spot| text(&moved(&p, ids, to).unwrap().blocks);
    assert_eq!(text(&p.blocks), "L1 5 G[L2 6 L3] 7 L4 8");
    assert_eq!(t(&["L4"], before("L1")), "L4 7 L1 5 G[L2 6 L3] 8");
    assert_eq!(t(&["L4"], Spot::Front), "L4 7 L1 5 G[L2 6 L3] 8");
    assert_eq!(t(&["L1"], Spot::End), "G[L2 6 L3] 7 L4 5 L1 8");
    // 群の中へ・外へ
    assert_eq!(t(&["L4"], after("L2")), "L1 5 G[L2 2.8 L4 3.2 L3] 15");
    assert_eq!(t(&["L4"], Spot::Into("G".into())), "L1 5 G[L2 6 L3 7 L4] 8");
    assert_eq!(t(&["L1"], Spot::Head("G".into())), "G[L1 5 L2 6 L3] 7 L4 8");
    assert_eq!(t(&["L2"], before("G")), "L1 5 L2 6 G[L3] 7 L4 8");
    assert_eq!(t(&["L3"], after("G")), "L1 5 G[L2] 6 L3 7 L4 8");
    // 群ごと、まとめて（選んだ順でなく文書の順に並ぶ）
    let want = "L1 12 L4 3.333333333333 G[L2 6 L3] 4.666666666667";
    assert_eq!(t(&["G"], after("L4")), want);
    assert_eq!(t(&["L4", "L2"], before("L1")), "L2 5 L4 7 L1 6 G[L3] 8");
    assert_eq!(t(&["G", "L2"], before("L1")), "G[L2 6 L3] 5 L1 7 L4 8");
    let want = "L1 12 L4 3.333333333333 L2 6 L3 4.666666666667";
    assert_eq!(t(&["L3", "L2"], Spot::End), want);
    // 離れた物は、落とした所に集まる
    let want = "G[L2 6 L3] 6.666666666667 L1 6.666666666667 L4 6.666666666667";
    assert_eq!(t(&["L1", "L4"], after("L4")), want);
    // 同じ所なら何もしない
    for (id, to) in [
        ("L1", after("L1")),
        ("L1", before("L1")),
        ("L1", before("G")),
        ("L4", after("G")),
        ("L4", Spot::End),
        ("G", after("L1")),
        ("L3", Spot::Into("G".into())),
    ] {
        let ops = move_ops(&p, &GuiView::default(), &[id.into()], &to).unwrap();
        assert!(ops.is_empty(), "{id} {to:?}: {ops:?}");
    }
    let e = moved(&p, &["G"], after("L2")).unwrap_err();
    assert_eq!(e, "G can't be moved into itself");
}

/// 見本の全部の要素の組で: 隣への移しは前後の入れ替えと同じ文書になり、どこへ動かしても要素は増えも減りもせず、
/// 同じ並びの中なら間隔の合計も変わらない
#[test]
fn moves_match_the_swap_and_lose_nothing() {
    fn parts(bs: &[Block], out: &mut Vec<String>) {
        for b in bs {
            match b {
                Block::Group { blocks, .. } => parts(blocks, out),
                Block::Splitter { id, spec, .. } => {
                    out.push(id.clone());
                    for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        parts(l, out);
                    }
                }
                // 間隔は合計を見る（下の total）
                Block::Air { .. } => {}
                b => out.push(serde_json::to_string(b).unwrap()),
            }
        }
    }
    let sorted = |p: &Project| {
        let mut v = Vec::new();
        parts(&p.blocks, &mut v);
        v.sort();
        v
    };
    let v = GuiView::default();
    let (mut swaps, mut moves) = (0, 0);
    for (f, p) in docs(&["examples/projects"], &[]) {
        let rows = DocView::build(&p, None, &v);
        let ids: Vec<String> = rows.ids().into_iter().filter(|x| !x.is_empty()).collect();
        let was = sorted(&p);
        let mut lines = Vec::new();
        walk_ids(&p.blocks, String::new(), &mut lines);
        for (k, id) in ids.iter().enumerate() {
            let me = [id.clone()];
            if let (Some(ops), Some(next)) = (swap_ops(&p, id, 1), ids.get(k + 1)) {
                let plain = rows.group_path(rows.rows.iter().position(|r| r.id == *id).unwrap());
                let there = rows.rows.iter().position(|r| r.id == *next).unwrap();
                if plain == rows.group_path(there) {
                    // 光を戻すミラーを腕の途中へ入れ替えた文書は読めない
                    let a = ops.and_then(|ops| apply(&p, &ops));
                    let b = move_ops(&p, &v, &me, &after(next));
                    assert!(a.is_ok() || b.is_err(), "{f}: {id} after {next}");
                    if let (Ok(a), Ok(b)) = (a, b) {
                        assert_eq!(a, apply(&p, &b).unwrap(), "{f}: {id} after {next}");
                        swaps += 1;
                    }
                }
            }
            for to in ids.iter().filter(|x| *x != id).take(12) {
                for spot in [before(to), after(to)] {
                    if let Ok(ops) = move_ops(&p, &v, &me, &spot) {
                        let q =
                            apply(&p, &ops).unwrap_or_else(|e| panic!("{f}: {id} {spot:?}: {e}"));
                        assert_eq!(sorted(&q), was, "{f}: {id} {spot:?}");
                        let line = |x: &str| lines.iter().find(|y| y.1 == x).map(|y| &y.0);
                        if line(id) == line(to) {
                            let (a, b) = (total(&p, None), total(&q, None));
                            assert!((a - b).abs() < 1e-6, "{f}: {id} {spot:?}: {a} -> {b}");
                        }
                        moves += 1;
                    }
                }
            }
        }
    }
    assert!(swaps > 20 && moves > 200, "{swaps} {moves}");
}

/// 群から始まって、分岐した BS で終わる系: 口の先と最上位の間の移動で何も減らない。最後の BS の後ろにはどこからも置けない
#[test]
fn a_group_first_and_a_branched_splitter_last() {
    let g = json!({"type": "group", "id": "G", "blocks": [lens("L0"), air(1.0), lens("L9")]});
    let bs = json!({"type": "splitter", "id": "BS", "form": "cube", "size": 20, "glass": "N-BK7", "ratio": 0.5,
        "ports": {"b": [air(11.0), lens("L2"), air(12.0)], "c": [air(13.0), lens("L3"), air(14.0)], "d": []}});
    let stop = json!({"type": "stop", "id": "S", "semi": 4});
    let p = doc(json!([g, air(7.0), stop, air(5.0), bs]), json!({}));
    let port = |k| Spot::Port("BS".into(), k);
    let t = |id: &str, to: Spot| text(&moved(&p, &[id], to).unwrap().blocks);
    let was = "G[L0 1 L9] 7 S 5 BS{11 L2 12 | 13 L3 14 | }";
    assert_eq!(text(&p.blocks), was);
    let want = "G[L9] 7 S 5 BS{11 L2 12 | 13 L3 14 | L0 1}";
    assert_eq!(t("L0", port(2)), want);
    let want = "S 5 BS{11 L2 12 | 13 L3 14 | G[L0 1 L9] 7}";
    assert_eq!(t("G", port(2)), want);
    let want = "L2 12 G[L0 1 L9] 7 S 5 BS{11 | 13 L3 14 | }";
    assert_eq!(t("L2", Spot::Front), want);
    for (id, to) in [("L2", Spot::End), ("L0", Spot::End), ("L0", after("BS"))] {
        let e = moved(&p, &[id], to).unwrap_err();
        assert!(e.contains("leaves BS through its ports"), "{e}");
    }
    let p = open("P16_twyman_green");
    let e = moved(&p, &["TEST"], Spot::End).unwrap_err();
    assert!(e.contains("leaves BS through its ports"), "{e}");
}

/// 中の 1 つだけの要素を外へ引いて群が無くなっても、群の面を指していた所は要素の同じ面を指す。決められなければ動かさない
#[test]
fn faces_of_an_emptied_group_go_to_the_element() {
    let g = json!({"type": "group", "id": "G", "blocks": [lens("L2")]});
    let blocks = json!([lens("L1"), air(5.0), g, air(7.0), lens("L4"), air(8.0)]);
    let face = |k: usize| json!({"block": "G", "surface": k});
    let pick = json!({"to": {"block": "G", "surface": 1, "field": "c"}});
    let more = json!({
        "beams": [{"name": "b", "turn": [face(0), face(1)]}],
        "states": [{"name": "s", "set": {"G": {"shift": 1.0}}, "picks": [pick]}],
        "glrs": face(1)
    });
    let mut p = doc(blocks.clone(), more);
    p.design.optimize = Some(json!({"vars": ["G:1.c", "L1:0.c"]}));
    p.design.analyses = serde_json::from_value(json!({"spot": {"surface": "G:1"}})).unwrap();
    let ungroup = lensbench_docedit::doc_edit::ungroup_ops(&p, "G").unwrap();
    for q in [
        moved(&p, &["L2"], Spot::End).unwrap(),
        moved(&p, &["L2"], before("L1")).unwrap(),
        moved(&p, &["L2"], before("G")).unwrap(),
        moved(&p, &["L2"], after("G")).unwrap(),
        apply(&p, &ungroup).unwrap(),
    ] {
        let v = serde_json::to_value(&q).unwrap();
        assert!(!text(&q.blocks).contains('['), "{v}");
        assert_eq!(v["design"]["optimize"]["vars"], json!(["L2:1.c", "L1:0.c"]));
        assert_eq!(v["design"]["analyses"]["spot"]["surface"], "L2:1", "{v}");
        let on = |x: &Value, k: u64| {
            assert_eq!(x["block"], "L2", "{v}");
            assert_eq!(x["surface"].as_u64().unwrap_or(0), k, "{v}");
        };
        on(&v["glrs"], 1);
        on(&v["beams"][0]["turn"][0], 0);
        on(&v["beams"][0]["turn"][1], 1);
        on(&v["states"][0]["picks"][0]["to"], 1);
        assert!(v["states"][0]["set"]["G"].is_null(), "{v}");
    }
    let edits = json!([{"surface": 1, "set": {"semi": 4.0}}]);
    let more = json!({"states": [{"name": "s", "set": {"G": {"surface_edits": edits}}}]});
    let e = moved(&doc(blocks, more), &["L2"], Spot::End).unwrap_err();
    assert!(e.contains("Surfaces of group G"), "{e}");
}

/// BS の口の先の並びへ・並びから。口の先を持つ BS・合流・位置のロックは動かず、戻るミラー・合流の後ろには置けない
#[test]
fn beyond_the_ports_of_a_beam_splitter() {
    let p = open("P26_arm_stops");
    let now = text(&p.blocks);
    let q = moved(&p, &["TEST"], Spot::Port("BS".into(), 1)).unwrap();
    let (b, c) = now.split_once(" | ").unwrap();
    assert!(b.contains("TEST ") && !c.contains(" TEST "), "{now}");
    let after_move = text(&q.blocks);
    let (b, c) = after_move.split_once(" | ").unwrap();
    assert!(
        !b.contains(" TEST ") && c.contains(" TEST "),
        "{after_move}"
    );
    // 口の先から BS の前へ
    let q = moved(&p, &["TEST"], before("BS")).unwrap();
    assert!(text(&q.blocks).find("TEST").unwrap() < text(&q.blocks).find("BS").unwrap());
    let no = |p: &Project, id: &str, to: Spot| moved(p, &[id], to).unwrap_err();
    let e = no(&p, "TEST", after("BS"));
    assert!(e.contains("leaves BS through its ports"), "{e}");
    let e = no(&p, "BS", Spot::End);
    assert!(e.contains("beyond its ports"), "{e}");
    let e = no(&p, "TEST", after("M_REF"));
    assert!(e.contains("sends the light back"), "{e}");
    let mach = open("P20_mach_zehnder");
    let e = no(&mach, "B1", before("M2"));
    assert!(e.contains("joins another arm"), "{e}");
    let e = no(&mach, "M2", after("B1"));
    assert!(e.contains("Nothing can follow B1"), "{e}");
    // もう 1 度通るプリズムの前へは動かせない
    let delay = open("P25_delay_line");
    let e = no(&delay, "V1", Spot::End);
    assert!(e.contains("again"), "{e}");
    // 位置のロック（中身だけのロックは動かせる）
    let mut v = GuiView::default();
    let g = grouped(json!({}));
    v.set_lock("L2", true, false);
    assert!(move_ops(&g, &v, &["L2".into()], &Spot::End).is_ok());
    v.set_lock("L2", true, true);
    for id in ["L2", "G"] {
        let e = move_ops(&g, &v, &[id.into()], &Spot::End).unwrap_err();
        assert_eq!(e, "The position of L2 is locked");
    }
}

/// 動かした後も、状態の値・ピックアップ・機構部品・設計の変数は同じ物を指す。群の面を番号で指す所は、同じ面を持つ
/// 要素を指すように変わり、決められなければ動かさない
#[test]
fn references_stay_on_the_same_things() {
    let more = json!({
        "states": [{"name": "s", "set": {"L3": {"decenter": [0.1, 0.0]}, "G": {"shift": 1.0}}}],
        "mechanics": [
            {"name": "tube", "source": {"user": {"path": "parts.json", "item": "T"}}, "on": {"block": "G", "surface": 2}},
            {"name": "ring", "source": {"user": {"path": "parts.json", "item": "T"}}, "on": {"block": "L4", "surface": 1}}
        ]
    });
    let mut p = grouped(more);
    // 開くときに画面の設定へ移るので、開いた後に入れる
    p.design.optimize = Some(json!({"vars": ["G:3.r", "L2:0.r", "G.shift"]}));
    let q = moved(&p, &["L2"], Spot::End).unwrap();
    assert_eq!(
        text(&q.blocks),
        "L1 11 G[L3] 7 L4 3.636363636364 L2 4.363636363636"
    );
    let v = serde_json::to_value(&q).unwrap();
    // 群の 3 枚目・4 枚目の面は、L3 の 1 枚目・2 枚目
    assert_eq!(v["mechanics"][0]["on"]["block"], "L3", "{v}");
    assert_eq!(v["mechanics"][0]["on"]["surface"].as_u64().unwrap_or(0), 0);
    assert_eq!(
        v["mechanics"][1]["on"],
        json!({"block": "L4", "surface": 1})
    );
    let vars = &v["design"]["optimize"]["vars"];
    assert_eq!(*vars, json!(["L3:1.r", "L2:0.r", "G.shift"]), "{v}");
    assert_eq!(v["states"][0]["set"]["L3"]["decenter"], json!([0.1, 0.0]));
    assert_eq!(v["states"][0]["set"]["G"]["shift"], 1.0);
    // 前後の入れ替えも同じ
    let s = apply(&p, &swap_ops(&p, "L2", 1).unwrap().unwrap()).unwrap();
    let on = serde_json::to_value(&s).unwrap()["mechanics"][0]["on"].clone();
    assert_eq!(on["block"], "L3", "{on}");
    // 群ごと動かすなら、群の面の番号はそのまま
    let q = moved(&p, &["G"], Spot::End).unwrap();
    let v = serde_json::to_value(&q).unwrap();
    assert_eq!(v["mechanics"][0]["on"], json!({"block": "G", "surface": 2}));
    // 最後の 1 枚まで出すと群は無くなり、群の状態の値も消える。群に置いた部品は中の要素へ
    let q = moved(&p, &["L2", "L3"], Spot::End).unwrap();
    let v = serde_json::to_value(&q).unwrap();
    assert_eq!(
        text(&q.blocks),
        "L1 12 L4 3.333333333333 L2 6 L3 4.666666666667"
    );
    assert!(v["states"][0]["set"]["G"].is_null(), "{v}");
    assert_eq!(v["mechanics"][0]["on"]["block"], "L3", "{v}");
    // 群そのものの面の上書きは、番号を付け替えられないので断る
    let edits = json!([{"surface": 1, "set": {"semi": 4.0}}]);
    let p = grouped(json!({"states": [{"name": "s", "set": {"G": {"surface_edits": edits}}}]}));
    let e = moved(&p, &["L2"], Spot::End).unwrap_err();
    assert!(e.contains("Surfaces of group G"), "{e}");
    assert!(moved(&p, &["L1"], Spot::End).is_ok());
}

fn view(p: &Project, v: &GuiView) -> TreeView {
    let mut t = TreeView::default();
    let tree = Rc::new(Tree::build(p, v, &DocView::build(p, v.shown(), v)));
    t.sync(&tree, &Selection::default());
    t
}

/// 行の上・真ん中・下で落とす所が変わり、落とせない所は理由つきの印になる
#[test]
fn the_place_under_the_pointer() {
    let (p, v) = (grouped(json!({})), GuiView::default());
    let mut t = view(&p, &v);
    let row = |t: &TreeView, id: &str| t.tree().row_of(id).unwrap();
    let mut l = Lift::start(&t, row(&t, "L4")).unwrap();
    let mut at = |t: &TreeView, id: &str, frac: f32| {
        l.over((&p, &v), t, Some((row(t, id), frac)));
        let s = l.shown();
        let q = apply(&p, &l.clone().drop(&p, &v).unwrap_or_default()).unwrap();
        (s.map(|s| (s.mark, s.no)), text(&q.blocks))
    };
    let ok = |m| Some((m, None));
    let want = "L4 7 L1 5 G[L2 6 L3] 8";
    assert_eq!(at(&t, "L1", 0.2), (ok(Mark::Above), want.into()));
    let want = "L1 2.333333333333 L4 2.666666666667 G[L2 6 L3] 15";
    assert_eq!(at(&t, "L1", 0.8), (ok(Mark::Below), want.into()));
    assert_eq!(at(&t, "G", 0.1), (ok(Mark::Above), want.into()));
    let want = "L1 5 G[L2 6 L3 7 L4] 8";
    assert_eq!(at(&t, "G", 0.5), (ok(Mark::Frame), want.into()));
    let want = "L1 2.333333333333 G[L4 2.666666666667 L2 6 L3] 15";
    assert_eq!(at(&t, "G", 0.9), (ok(Mark::Below), want.into()));
    // 閉じた群の下は、群の後ろ（今の所なので印は無い）
    let g = row(&t, "G");
    t.set_open(g, false);
    assert_eq!(at(&t, "G", 0.9), (None, text(&p.blocks)));
    assert_eq!(at(&t, "L4", 0.9), (None, text(&p.blocks)));
    // 群を自分の中へは、理由つき
    t.set_open(g, true);
    let mut l = Lift::start(&t, g).unwrap();
    assert!(l.over((&p, &v), &t, Some((row(&t, "L3"), 0.9))));
    assert!(!l.over((&p, &v), &t, Some((row(&t, "L3"), 0.8))));
    assert!(l.shown().unwrap().no.is_some());
    assert!(l.clone().drop(&p, &v).is_err());
    l.leave();
    assert_eq!((l.shown(), l.drop(&p, &v)), (None, Ok(vec![])));
    // 並びに入らない行は引けない
    assert!(Lift::start(&t, 0).is_none());
}

/// 行を集める: Ctrl+クリックで出し入れ、Shift+クリックで範囲、別の物を選ぶと 1 つに戻る。集めた物をまとめて動かす・群にする・外す
#[test]
fn marked_rows_act_together() {
    let (p, v) = (grouped(json!({})), GuiView::default());
    let mut t = view(&p, &v);
    let row = |t: &TreeView, id: &str| t.tree().row_of(id).unwrap();
    let r = ["L1", "G", "L2", "L3", "L4"].map(|id| row(&t, id));
    t.set_cursor(r[0]);
    assert_eq!(t.mark(r[4]), Some(r[4]));
    assert_eq!(t.marked(), ["L1", "L4"]);
    assert_eq!(Lift::start(&t, r[0]).unwrap().ids, ["L1", "L4"]);
    // 集めていない行を引くと、その行だけ
    assert_eq!(Lift::start(&t, r[2]).unwrap().ids, ["L2"]);
    assert_eq!(t.mark(r[4]), Some(r[0]));
    assert!(t.marked().is_empty());
    t.unmark();
    t.set_cursor(r[2]);
    assert_eq!(t.mark_to(r[4]), Some(r[4]));
    assert_eq!(t.marked(), ["L2", "L3", "L4"]);
    // 集めの外を選ぶとやめる
    let mut s = Selection::default();
    s.set_pick(lensbench_docedit::selection::Pick::Element("L1".into()));
    let tree = t.tree().clone();
    t.sync(&tree, &s);
    assert!(t.marked().is_empty() && !t.is_marked(r[2]));

    let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let made = |x: &[&str]| {
        let (ops, name) = group_marked_ops(&p, &ids(x))?;
        apply(&p, &ops).map(|q| (text(&q.blocks), name))
    };
    let (q, name) = made(&["G", "L1"]).unwrap();
    assert_eq!(
        (q.as_str(), name.as_str()),
        ("G1[L1 5 G[L2 6 L3]] 7 L4 8", "G1")
    );
    assert_eq!(made(&["L2"]).unwrap().0, "L1 5 G[G1[L2] 6 L3] 7 L4 8");
    assert!(made(&["L1", "L4"]).is_err());
    assert!(made(&["L1", "L2"]).is_err());
    let gone = |x: &[&str]| {
        let ops = remove_marked_ops(&p, &v, &ids(x)).unwrap();
        let q = apply(&p, &ops).unwrap();
        text(&q.blocks)
    };
    assert_eq!(gone(&["L1", "L3"]), " 5 G[L2] 13 L4 8");
    assert_eq!(gone(&["G", "L2"]), "L1 18 L4 8");
}

/// 群の最後の中身を外へ引く・消す・群を解くと、群が持っていた置き方と状態の値も消える。何が消えたかを文書が持ち、画面が
/// 知らせる。群に何も無いとき・群が残るときは何も言わない
#[test]
fn settings_of_an_emptied_group_are_reported() {
    use lensbench_docedit::doc::Doc;
    use lensbench_docedit::doc_edit::remove_elem_ops;
    use lensbench_project::doc_ops::DocOp;
    let g = |id: &str, x: Vec<Value>| json!({"type": "group", "id": id, "blocks": x});
    let blocks = json!([
        lens("L1"),
        air(5.0),
        g("G", vec![lens("L2")]),
        air(7.0),
        g("H", vec![lens("L3")]),
        air(8.0)
    ]);
    let st = json!({"states": [
        {"name": "a", "set": {"G": {"shift": 1.0}}}, {"name": "b", "set": {"G": {"shift": 2.0}}}
    ]});
    let p = doc(blocks, st);
    let d = Doc::new(p.clone(), &GuiView::default()).unwrap();
    let mv = |ids: &[&str], to: Spot| {
        let ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
        move_ops(&p, &GuiView::default(), &ids, &to).unwrap()
    };
    let want = [("G".to_string(), "shift in 2 states".to_string())];
    let lost = |ops: &[DocOp]| d.apply(ops).unwrap().lost_groups;
    assert_eq!(lost(&mv(&["L2"], after("L1"))), want);
    assert_eq!(lost(&remove_elem_ops(&p, "L2").unwrap().unwrap()), want);
    assert_eq!(lost(&[DocOp::Ungroup { group: "G".into() }]), want);
    // 何も持たない群
    assert!(lost(&mv(&["L3"], after("L1"))).is_empty());
    // 群ごと動かす・名前を変えるのでは消えない
    assert!(lost(&mv(&["G"], Spot::End)).is_empty());
    let to = "K".to_string();
    assert!(lost(&[DocOp::RenameBlock {
        block: "G".into(),
        to
    }])
    .is_empty());
    // 続けて当てても残る（画面が読むまで）
    let two = d.apply(&mv(&["L2"], after("L1"))).unwrap();
    assert_eq!(two.apply(&[]).unwrap().lost_groups, want);
}

/// 選び集めた要素を 1 つの面の並びにまとめる。同じ並びで続く 2 つ以上だけで、離れた物・群・ロックした物は理由を出して断る
#[test]
fn marked_elements_are_merged() {
    let p = grouped(json!({}));
    let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let mut v = GuiView::default();
    let (ops, id) = merge_marked_ops(&p, &v, &ids(&["L3", "L2"])).unwrap();
    let q = apply(&p, &ops).unwrap();
    assert_eq!(
        (text(&q.blocks).as_str(), id.as_str()),
        ("L1 5 G[L2] 7 L4 8", "L2")
    );
    let Some(Block::Surfaces { surfaces, .. }) =
        lensbench_docedit::doc_edit::find_block(&q.blocks, "L2")
    else {
        panic!("not a surface list");
    };
    let t: Vec<f64> = surfaces.iter().map(|s| s.t).collect();
    assert_eq!(t, [3.0, 6.0, 3.0, 0.0]);
    let no = |v: &GuiView, x: &[&str]| merge_marked_ops(&p, v, &ids(x)).unwrap_err();
    for x in [&["L1"][..], &["L1", "L4"], &["L1", "L2"]] {
        assert!(no(&v, x).contains("next to each other"), "{x:?}");
    }
    assert!(no(&v, &["L1", "G"]).contains("group"));
    v.locked.push("L3".into());
    assert!(no(&v, &["L2", "L3"]).contains("L3 is locked"));
}
