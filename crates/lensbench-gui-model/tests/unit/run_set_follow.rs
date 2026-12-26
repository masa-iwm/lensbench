//! 実行の設定の中の、面・要素・空気を指す所の試験: 番号を名前に直す所の全部と、文書の変更に付いて行くこと

use std::sync::Arc;

use lensbench_docedit::runs::RunKind;
use lensbench_gui_model::run_set::follow::{known, NameTrack};
use lensbench_gui_model::run_set::names::{AutoLens, Sys};
use lensbench_gui_model::run_set::refs::Refs;
use lensbench_gui_model::run_set::sets::Sets;
use lensbench_project::doc_ops::{apply, DocOp};
use lensbench_project::Project;
use serde_json::{json, Value};

fn lens(id: &str, n: usize) -> Value {
    let face = |i: usize| match i + 1 < n {
        true => json!({"radius": 50.0 + i as f64, "t": 3.0, "medium": "N-BK7"}),
        false => json!({"radius": -50.0}),
    };
    json!({"type": "lens", "id": id, "source": {"surfaces": (0..n).map(face).collect::<Vec<_>>()}})
}

/// 玉の並び ids（面の数つき）の文書。空気には id が無い
fn doc(ids: &[(&str, usize)]) -> Arc<Project> {
    let air = || json!({"type": "air", "t": 5.0});
    let blocks: Vec<Value> = ids
        .iter()
        .flat_map(|(id, n)| [lens(id, *n), air()])
        .collect();
    let p = json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]}, "blocks": blocks,
    });
    Arc::new(Project::from_json(&p.to_string()).unwrap())
}

/// A（面 1・2）・B（3・4、復路は 5・6）と像面 7 の系
fn sys() -> Sys {
    let face = |id: &str, i| Some((id.to_string(), i));
    let names = ["A:0", "A:1", "B:0", "B:1", "B:1:back", "B:0:back"];
    let mut points = vec![None];
    points.extend(names.map(|n| Some(n.to_string())));
    points.push(None);
    let mut airs = vec![None; 8];
    airs[2] = Some("A_air".to_string());
    Sys {
        surfs: vec![("STANDARD".into(), String::new(), false); 8],
        faces: vec![
            None,
            face("A", 0),
            face("A", 1),
            face("B", 0),
            face("B", 1),
            None,
            None,
            None,
        ],
        airs,
        points,
        known: known(&doc(&[("A", 2), ("B", 2)])),
        autos: vec![
            AutoLens {
                auto: "lens1".into(),
                block: "A".into(),
                once: true,
            },
            AutoLens {
                auto: "lens2".into(),
                block: "B".into(),
                once: false,
            },
        ],
        gaps: vec![("d1".into(), "A_air".into())],
        ..Sys::default()
    }
}

fn names(s: &mut Sets, k: RunKind) -> Vec<String> {
    let mut out = Vec::new();
    s.muts().refs(k, &mut |_, n| {
        out.push(n.to_string());
        None
    });
    out
}

/// 番号で書いた設定の、面を指す所が全部名前になる（公差の対象・補償子・玉、差し替えの変数・出発点、項とその中の項、
/// ガラスの置き換え・非球面の探索の面）。物体面・和の 0 と、数の意味が分からないプラグインの引数はそのまま
#[test]
fn every_surface_number_becomes_a_name() {
    let terms = json!([
        {"type": "thickness", "surf": 1, "to": 3, "target": 3.0},
        {"type": "param", "name": "2.t", "target": 1.0},
        {"type": "ray", "field": 1, "surf": 7, "q": "y", "target": 0.0},
        {"type": "seidel", "q": "spha", "surf": 0, "target": 0.0},
        {"type": "spread", "term": {"type": "thickness", "surf": 3}, "max": 0.0},
        {"type": "calc", "op": "sum", "args": [{"type": "surface", "surf": 4, "q": "curv", "target": 0.0}, 2], "target": 0.0},
        {"type": "plugin", "name": "x", "args": {"surf": 3}, "target": 0.0},
    ]);
    let mut s = Sets::of_design(&json!({
        "optimize": {"vars": ["1.c", "5.r"], "terms": terms, "glass": {"surfaces": [1, 3]}, "best_asphere": {"surfaces": [2, 4]}},
        "tolerance": {
            "tols": [{"param": "3.r", "pm": 0.01}, {"params": ["1.tx", "4.tx"], "pm": 0.1}, {"param": "lens1.tx", "pm": 0.1}, {"param": "lens2.tx", "pm": 0.1}],
            "compensators": ["2.t"], "lenses": {"lens2": "none"}, "terms": [{"type": "surface", "surf": 3, "q": "curv", "target": 0.0}],
        },
        "swap": {"vars": ["2.t=0:10"], "slots": [{"block": "B"}], "starts": [{"d1.t": 4.0}], "terms": [{"type": "bfs", "surf": 3, "q": "curv", "target": 0.0}]},
        "zoom": {"vars": [{"name": "3.c"}]},
    }));
    assert!(s.muts().to_blocks(&sys()));
    let want_terms = [
        "A:0", "B:0", "A_air.t", "image", "0", "B:0", "B:1", // plugin は見ない
    ];
    let mut want = vec!["A:0.c", "B:1:back.r"];
    want.extend(want_terms);
    want.extend(["A:0", "B:0", "A:1", "B:1"]);
    assert_eq!(names(&mut s, RunKind::Optimize), want);
    assert_eq!(
        names(&mut s, RunKind::Tolerance),
        ["B:0.r", "A:0.tx", "B:1.tx", "A.tx", "lens2.tx", "B", "A_air.t", "B:0"]
    );
    assert_eq!(
        names(&mut s, RunKind::Swap),
        ["B", "A_air.t", "A_air.t", "B:0"]
    );
    assert_eq!(names(&mut s, RunKind::Zoom), ["B:0.c"]);
    // 残るのは直せない lens2.tx だけで、もう一度当てても変わらない
    assert_eq!(s.muts().numbered(), ["lens2.tx"]);
    assert!(!s.muts().to_blocks(&sys()));
    // 計算に渡す形
    let p = s.view().params(RunKind::Optimize, &[]).unwrap();
    assert_eq!(p["glass"]["surfaces"], json!(["A:0", "B:0"]));
    assert_eq!(p["terms"][0]["surf"], "A:0");
    assert_eq!(p["terms"][3]["surf"], 0);
    assert_eq!(p["terms"][4]["term"]["surf"], "B:0");
    assert_eq!(p["terms"][6]["args"]["surf"], 3);
    assert!(s.muts().lost(RunKind::Optimize, &sys()).is_empty());
}

/// 1 つの面を指す設定と、文書を変えていく道具
struct Walk {
    track: NameTrack,
    sets: Sets,
    now: Arc<Project>,
}

impl Walk {
    fn new(p: Arc<Project>, vars: &[&str]) -> Walk {
        let mut w = Walk {
            track: NameTrack::default(),
            sets: Sets::of_design(&json!({"optimize": {"vars": vars}})),
            now: p.clone(),
        };
        w.to(&[], false, p);
        w
    }

    /// 文書を p にする。新しく無くなった名前
    fn to(&mut self, ops: &[DocOp], undone: bool, p: Arc<Project>) -> Vec<String> {
        self.now = p.clone();
        (self.track)
            .follow(ops, undone, &p, &mut self.sets.muts())
            .lost
    }

    fn op(&mut self, op: DocOp) -> Vec<String> {
        let p = apply(&self.now, std::slice::from_ref(&op)).unwrap();
        self.to(&[op], false, Arc::new(p))
    }

    fn names(&mut self) -> Vec<String> {
        names(&mut self.sets, RunKind::Optimize)
    }
}

/// 要素を消すと名前に印が付き、同じ id の別の玉を足しても、それを指さない。元に戻すと使える名前に戻る
#[test]
fn a_new_lens_does_not_take_over_a_removed_name() {
    let (all, one) = (doc(&[("A", 2), ("B", 2)]), doc(&[("A", 2)]));
    let mut w = Walk::new(all.clone(), &["A:0.c", "B:0.c", "B_air.t", "B.dx"]);
    let gone = ["B?:0.c", "B_air?.t", "B?.dx"];
    assert_eq!(w.to(&[], false, one.clone()), gone);
    assert_eq!(w.names()[1..], gone);
    // 同じ id の、面の数の違う玉と、同じ玉
    let other = doc(&[("A", 2), ("B", 3)]);
    assert!(w.to(&[], false, other.clone()).is_empty());
    assert_eq!(w.names()[1..], ["B??:0.c", "B_air??.t", "B??.dx"]);
    w.sets
        .opt
        .vars
        .push(lensbench_gui_model::run_set::opt::VarRow {
            name: "B:1.c".into(),
            ..Default::default()
        });
    // 足した玉も消すと、その玉を指す名前だけ印が 1 つで、前の印とは分かれる
    w.to(&[], false, one.clone());
    assert_eq!(
        w.names()[1..],
        ["B???:0.c", "B_air???.t", "B???.dx", "B?:1.c"]
    );
    // 2 段まとめて戻す
    w.to(&[], true, all);
    assert_eq!(w.names()[..4], ["A:0.c", "B:0.c", "B_air.t", "B.dx"]);
    w.to(&[], true, one);
    assert_eq!(w.names()[1..4], ["B???:0.c", "B_air???.t", "B???.dx"]);
}

/// 面を足す・消すと番号が付いて行き、消した面の名前には印が付く。何段も戻して、見ていない途中の文書に着いても合う
#[test]
fn faces_shift_and_come_back() {
    let start = doc(&[("A", 3), ("B", 2)]);
    let mut w = Walk::new(
        start.clone(),
        &["A:0.c", "A:1.c", "A:2.c", "A:2:back.c", "B:1.c"],
    );
    let shift = |remove| DocOp::RenumberSurfaces {
        block: "A".into(),
        at: 1,
        remove,
        coordbrk: false,
    };
    let two = doc(&[("A", 2), ("B", 2)]);
    assert_eq!(w.to(&[shift(true)], false, two.clone()), ["A:1?.c"]);
    let after = ["A:0.c", "A:1?.c", "A:1.c", "A:1:back.c", "B:1.c"];
    assert_eq!(w.names(), after);
    // もう 1 面消すと、前に消した面とは別の印
    w.to(&[shift(true)], false, doc(&[("A", 1), ("B", 2)]));
    assert_eq!(
        w.names(),
        ["A:0.c", "A:1??.c", "A:1?.c", "A:1?:back.c", "B:1.c"]
    );
    // 名前に関わらない変更を戻した後の、見ていない文書（面の数は同じ）
    let mut v = serde_json::to_value(&*two).unwrap();
    v["blocks"][1]["t"] = json!(7.5);
    let near = Arc::new(Project::from_json(&v.to_string()).unwrap());
    w.to(&[], true, near);
    assert_eq!(w.names(), after);
    w.to(&[], true, start);
    assert_eq!(
        w.names(),
        ["A:0.c", "A:1.c", "A:2.c", "A:2:back.c", "B:1.c"]
    );
    // 足すと後ろへずれる
    w.to(&[shift(false)], false, doc(&[("A", 4), ("B", 2)]));
    assert_eq!(
        w.names(),
        ["A:0.c", "A:2.c", "A:3.c", "A:3:back.c", "B:1.c"]
    );
}

/// id を変えると、id の無い空気の名前も付いて行く
#[test]
fn renamed_blocks_take_their_unnamed_air() {
    let mut w = Walk::new(
        doc(&[("A", 2), ("B", 2)]),
        &["A:0.c", "A_air.t", "A.dx", "B_air.t"],
    );
    let lost = w.op(DocOp::RenameBlock {
        block: "A".into(),
        to: "M".into(),
    });
    assert!(lost.is_empty(), "{lost:?}");
    assert_eq!(w.names(), ["M:0.c", "M_air.t", "M.dx", "B_air.t"]);
    w.to(&[], true, doc(&[("A", 2), ("B", 2)]));
    assert_eq!(w.names(), ["A:0.c", "A_air.t", "A.dx", "B_air.t"]);
}

/// 1 回の変更で id を入れ替えても、id の無い空気の名前は同じ空気に付いて行く。文書に書いた空気の id は動かない
#[test]
fn swapped_ids_keep_their_airs() {
    let swap = [("A", "tmp"), ("B", "A"), ("tmp", "B")].map(|(from, to)| DocOp::RenameBlock {
        block: from.into(),
        to: to.into(),
    });
    let p = doc(&[("A", 2), ("B", 2)]);
    let mut w = Walk::new(p.clone(), &["A:0.c", "A_air.t", "B_air.t"]);
    let new = Arc::new(apply(&p, &swap).unwrap());
    assert!(w.to(&swap, false, new).is_empty());
    assert_eq!(w.names(), ["B:0.c", "B_air.t", "A_air.t"]);
    w.to(&[], true, p.clone());
    assert_eq!(w.names(), ["A:0.c", "A_air.t", "B_air.t"]);

    let mut v = serde_json::to_value(&*p).unwrap();
    v["blocks"][1]["id"] = json!("A_air");
    let p = Arc::new(Project::from_json(&v.to_string()).unwrap());
    let mut w = Walk::new(p.clone(), &["A:0.c", "A_air.t"]);
    let new = Arc::new(apply(&p, &swap[..1]).unwrap());
    assert!(w.to(&swap[..1], false, new).is_empty());
    assert_eq!(w.names(), ["tmp:0.c", "A_air.t"]);
}

/// 群を反転すると、中の面の番号が逆になり、間隔・面の厚さ・空気の名前は同じ所を指す。元に戻すと戻る
#[test]
fn faces_of_a_reversed_group_are_followed() {
    let p = doc(&[("A", 3), ("B", 2)]);
    let group = |first: &str, last: &str| DocOp::Group {
        first: first.into(),
        last: last.into(),
        group: "G".into(),
    };
    let p = Arc::new(apply(&p, &[group("A", "B")]).unwrap());
    let names = ["A:0.c", "A:0.t", "A:1.t", "B:1.c", "A_air.t"];
    let mut w = Walk::new(p.clone(), &names);
    let size = |faces| lensbench_project::BlockSize { faces, length: 1.0 };
    let turn = DocOp::ReverseGroup {
        group: "G".into(),
        sizes: [("A".to_string(), size(3)), ("B".to_string(), size(2))].into(),
    };
    let new = Arc::new(apply(&p, std::slice::from_ref(&turn)).unwrap());
    assert!(w.to(&[turn], false, new).is_empty());
    assert_eq!(w.names(), ["A:2.c", "A:1.t", "A:0.t", "B:0.c", "A_air.t"]);
    w.to(&[], true, p);
    assert_eq!(w.names(), names);
}

/// 群を反転すると、実行の表の範囲・目標・公差も符号と間隔が合う。直せない行は印が付いて回せない。元に戻すと書いたとおりに戻る
#[test]
fn run_settings_follow_a_reversed_group() {
    let p = doc(&[("A", 3), ("B", 2)]);
    let group = DocOp::Group {
        first: "A".into(),
        last: "B".into(),
        group: "G".into(),
    };
    let p = Arc::new(apply(&p, &[group]).unwrap());
    let mut sets = Sets::of_design(&json!({
        "optimize": {"vars": [{"name": "A:0.c", "lo": -0.01, "hi": 0.05}],
            "terms": [
                {"type": "thickness", "surf": "A:0", "min": 2},
                {"type": "param", "name": "A:0.c", "target": 0.02},
                {"type": "surface", "surf": "A:0", "q": "curv", "max": 0.03},
                {"type": "tsag", "surf": "A:0", "target": 1}],
            "glass": {"surfaces": ["A:0"]}},
        "tolerance": {"tols": [{"param": "A:0.nd", "pm": 0.001}, {"param": "A:0.c", "lo": -1, "hi": 3}],
            "lenses": {"B": {"space": 0.1}}},
        "swap": {"vars": ["A:0.c=-1:2"], "starts": [{"A:0.c": 0.5}]},
    }));
    let old = sets.clone();
    let mut track = NameTrack::default();
    track.follow(&[], false, &p, &mut sets.muts());
    let size = |faces| lensbench_project::BlockSize { faces, length: 1.0 };
    let turn = DocOp::ReverseGroup {
        group: "G".into(),
        sizes: [("A".to_string(), size(3)), ("B".to_string(), size(2))].into(),
    };
    let new = Arc::new(apply(&p, std::slice::from_ref(&turn)).unwrap());
    let lost = track.follow(&[turn], false, &new, &mut sets.muts()).lost;
    assert_eq!(lost, ["A:0?", "B?"]);
    let v = &sets.opt.vars[0];
    assert_eq!((&*v.name, &*v.lo, &*v.hi), ("A:2.c", "-0.05", "0.01"));
    let t = &sets.opt.terms;
    assert_eq!((t[0].get("surf"), t[0].get("min")), ("A:1", "2"));
    assert_eq!((t[1].get("name"), t[1].get("target")), ("A:2.c", "-0.02"));
    let curv = (t[2].get("surf"), t[2].get("min"), t[2].get("max"));
    assert_eq!(curv, ("A:2", "-0.03", ""));
    assert_eq!((t[3].get("surf"), t[3].get("target")), ("A:0?", "1"));
    assert_eq!(sets.opt.set["glass.surfaces"], "A:1");
    let t = &sets.tol.tols;
    assert_eq!((&*t[0].param, &*t[0].pm), ("A:1.nd", "0.001"));
    assert_eq!((&*t[1].param, &*t[1].lo, &*t[1].hi), ("A:2.c", "-3", "1"));
    assert_eq!(sets.swap.vars[0].name, "A:2.c");
    assert_eq!(sets.swap.starts[0]["A:2.c"], -0.5);
    track.follow(&[], true, &p, &mut sets.muts());
    assert_eq!(names(&mut sets, RunKind::Optimize), {
        let mut old = old.clone();
        names(&mut old, RunKind::Optimize)
    });
    let (v, w) = (&sets.opt.vars[0], &old.opt.vars[0]);
    assert_eq!((&v.lo, &v.hi), (&w.lo, &w.hi));
    assert_eq!(sets.opt.terms[1], old.opt.terms[1]);
    assert_eq!(sets.opt.terms[2].get("max"), "0.03");
    assert_eq!(
        (&sets.tol.tols, &sets.tol.lenses),
        (&old.tol.tols, &old.tol.lenses)
    );
    assert_eq!(sets.swap.starts, old.swap.starts);
}

/// 無い物を指す名前は回せない理由になる。文書にある物（ほかの状態だけにある要素も）は、今の系に無くても言わない
#[test]
fn names_of_missing_elements_refuse_the_run() {
    let mut s = Sets::of_design(&json!({"optimize": {"vars": ["A:0.c"], "terms": [
        {"type": "thickness", "surf": "C:0", "target": 3.0}]}}));
    let why = s.view().lacks(RunKind::Optimize, &sys()).unwrap();
    assert!(why.contains("C:0"), "{why}");
    s.opt.terms.clear();
    assert_eq!(s.view().lacks(RunKind::Optimize, &sys()), None);
    s.opt.vars[0].name = "B:1.c".into();
    let mut small = sys();
    small.points.truncate(3);
    small.faces.truncate(3);
    assert_eq!(s.view().lacks(RunKind::Optimize, &small), None);
    s.opt.vars[0].name = "B?:1.c".into();
    assert!(s.view().lacks(RunKind::Optimize, &sys()).is_some());
}
