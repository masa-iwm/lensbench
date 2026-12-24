//! `lensbench_docedit::beam_doc` の試験: 光束・仕上げの一覧の読み口と操作の結果が期待値（`tests/data/expect/
//! beam_ops.txt`。組合せに書いて書き出した前の当て方と同じだったもの）と同じ（例題の全部）

use super::expect::{digest, docs, outcome, Expect};
use lensbench_docedit::beam_doc::{
    beam_ops, copy_light_ops, elem_ids, finish_ops, finishes, follow_name, lens_ids,
    move_light_ops, on_path, remove_beam_ops, remove_source_ops, rename_beam_ops,
};
use lensbench_docedit::selection::Pick;
use lensbench_docedit::tree::What;
use lensbench_project::doc_ops::apply;
use lensbench_project::edit_ops::BlockFace;
use lensbench_project::finish::FinishSpec;
use lensbench_project::{Beam, BeamRole};

fn face(block: &str, surface: usize) -> BlockFace {
    BlockFace {
        block: block.into(),
        surface,
        coordbrk: false,
        back: false,
        pass: 0,
    }
}

/// 例題と BS の照合の系で、要素・玉の id と仕上げの一覧、光束・仕上げを変える操作を当てた文書が期待値と同じ
#[test]
fn beam_and_finish_ops_give_the_expected_documents() {
    let mut ex = Expect::new("beam_ops");
    let mut systems = 0;
    for (f, p) in docs(
        &["examples/projects", "tests/splitter"],
        &["crates/lensbench-docedit/tests/data/bs_in_group.json"],
    ) {
        systems += 1;
        let ids = elem_ids(&p);
        let lenses = lens_ids(&p);
        let now = finishes(&p).unwrap();
        ex.line(format!("{f} elements"), ids.join(" "));
        ex.line(format!("{f} lenses"), lenses.join(" "));
        ex.line(format!("{f} finishes"), digest(&now));
        // 光束: 1 つ足す・先頭を消す・全部消す
        let mut more = p.beams.clone();
        more.push(Beam {
            name: "beam_t".into(),
            path: Some("TR".into()),
            state: p.states.first().map(|s| s.name.clone()),
            role: Some(BeamRole::Sample),
            source: None,
            turn: lenses
                .first()
                .map(|l| vec![lensbench_project::TurnFace::lens(l.as_str(), 1)])
                .unwrap_or_default(),
            analyze: false,
        });
        let fewer: Vec<Beam> = p.beams.iter().skip(1).cloned().collect();
        for (what, b) in [("more", more), ("fewer", fewer), ("none", Vec::new())] {
            let r = apply(&p, &beam_ops(&p, &b).unwrap());
            ex.line(format!("{f} beams {what}"), outcome(&r));
        }
        // 仕上げ: 玉の縁・最初の要素の面・機構部品に足す、全部消す
        let mut list = now.clone();
        if let Some(l) = lenses.first() {
            list.push(FinishSpec {
                edge: Some(face(l, 0)),
                reflect: Some(0.04),
                ..Default::default()
            });
        }
        if let Some(b) = ids.first() {
            list.push(FinishSpec {
                face: Some(face(b, 0)),
                reflect: Some(0.5),
                ..Default::default()
            });
        }
        if let Some(m) = p.mechanics.first() {
            list.push(FinishSpec {
                mech: Some(m.name.clone()),
                reflect: Some(0.1),
                ..Default::default()
            });
        }
        for (what, l) in [("add", list), ("clear", Vec::new())] {
            let (ops, back) = finish_ops(&p, &l).unwrap();
            ex.line(format!("{f} finishes {what} list"), digest(&back));
            ex.line(format!("{f} finishes {what}"), outcome(&apply(&p, &ops)));
        }
    }
    assert!(systems > 20, "{systems}");
    ex.check();
}

/// 選んだ光束・状態の経路で見た写し: 光束の経路が状態の経路より先、無ければ状態、どちらも無ければ文書のまま
#[test]
fn on_path_prefers_the_beam() {
    let p: lensbench_project::Project = serde_json::from_value(serde_json::json!({
        "name": "t", "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 1.0},
        "path": "TT", "blocks": [],
        "states": [{"name": "A", "system": {"path": "RT"}}, {"name": "B"}],
        "beams": [{"name": "x", "path": "RR", "state": "A"}, {"name": "y", "state": "A"},
                  {"name": "z", "path": "TT", "state": "A"}],
    }))
    .unwrap();
    let at = |st, b| {
        let q = on_path(&p, st, b);
        // どの経路でも、状態を当てた系と同じ経路
        let name = b.or(st);
        if let Some(n) = name {
            assert_eq!(q.path, p.with_state(n).unwrap().path, "{n}");
        }
        if let Some(n) = st {
            assert_eq!(q.with_state(n).unwrap().path, q.path, "{n}");
        }
        q.path.clone().unwrap_or_default()
    };
    assert_eq!(at(None, None), "TT");
    assert_eq!(at(Some("A"), None), "RT");
    assert_eq!(at(Some("B"), None), "TT");
    assert_eq!(at(Some("A"), Some("x")), "RR");
    assert_eq!(at(Some("A"), Some("y")), "RT");
    assert_eq!(at(Some("A"), Some("z")), "TT");
}

/// 光束の名前を変えると、つないだ光源と合わせた印の光束も付いていく
#[test]
fn renaming_a_beam_follows_its_references() {
    let p: lensbench_project::Project = serde_json::from_value(serde_json::json!({
        "name": "t", "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 1.0}, "blocks": [],
        "beams": [{"name": "x"}, {"name": "y"}],
        "sources": [{"id": "S1", "power_w": 1.0}, {"id": "S2", "from_beam": {"beam": "x"}}],
        "fitted": [{"fit": "aperture", "beam": "x", "scale": 1.0}],
    }))
    .unwrap();
    let q = apply(&p, &rename_beam_ops(&p, 0, "z").unwrap()).unwrap();
    assert_eq!(q.beams[0].name, "z");
    assert_eq!(q.sources[1].from_beam.as_ref().unwrap().beam, "z");
    assert_eq!(q.fitted[0].beam(), Some("z"));
    let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let f = |a: &[&str], b: &[&str], x| follow_name(&n(a), &n(b), x);
    assert_eq!(f(&["x", "y"], &["z", "y"], "x").as_deref(), Some("z"));
    assert_eq!(f(&["x", "y"], &["y"], "x"), None);
    assert_eq!(f(&["x", "y"], &["y", "x"], "x").as_deref(), Some("x"));
    // 消して別のを足した（同じ場所が前からある名前）は追わない
    assert_eq!(f(&["x", "y"], &["y", "w"], "x"), None);
}

/// 仕上げを 1 つずつ足す・替える・消す: 空いた所を選び、使っている所・要素に無い面は断る
#[test]
fn put_finish_changes_one_finish() {
    use lensbench_docedit::beam_doc::{finish_note, free_finish, put_finish};
    use lensbench_docedit::selection::{FinishAt, Names, Pick, Selection};
    let mut p: lensbench_project::Project = serde_json::from_value(serde_json::json!({
        "name": "t", "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 1.0},
        "blocks": [
            {"type": "lens", "id": "L1", "source": {"surfaces": [
                {"radius": 50.0, "semi": 5.0, "t": 2.0, "medium": "N-BK7"},
                {"radius": -50.0, "semi": 5.0}]}},
            {"type": "air", "t": 5.0},
            {"type": "mirror", "id": "M1"}],
    }))
    .unwrap();
    let of = |at: &FinishAt| {
        let mut f = FinishSpec {
            scatter: Some(lensbench_core::scatter::Scatter::lambert(0.01)),
            ..Default::default()
        };
        at.put(&mut f);
        f
    };
    let (face, edge) = (FinishAt::Face("L1".into(), 0), FinishAt::Edge("L1".into()));
    assert_eq!(free_finish(&p, None), Some(face.clone()));
    p = apply(&p, &put_finish(&p, None, Some(of(&face))).unwrap()).unwrap();
    assert_eq!(finish_note(&finishes(&p).unwrap()[0]), "Lambertian");
    // 使っている所は選ばない・断る。同じ玉なら縁に
    assert_eq!(free_finish(&p, Some(face.clone())), Some(edge.clone()));
    assert!(put_finish(&p, None, Some(of(&face))).is_err());
    let far = FinishAt::Face("L1".into(), 5);
    assert!(put_finish(&p, Some(&face), Some(of(&far))).is_err());
    // 対象を替えると、選びも付いていく
    let mut s = Selection::default();
    s.choose(Pick::Finish(face.clone()));
    let old = Names::of(&p);
    let q = apply(&p, &put_finish(&p, Some(&face), Some(of(&edge))).unwrap()).unwrap();
    s.follow(&old, &Names::of(&q));
    assert_eq!(s.pick(), &Pick::Finish(edge.clone()));
    let gone = apply(&q, &put_finish(&q, Some(&edge), None).unwrap()).unwrap();
    assert!(finishes(&gone).unwrap().is_empty());
    assert!(s.resolve(&[], &Names::of(&gone)));
    assert_eq!(s.pick(), &Pick::None);
    // 仕上げを書けない BS を望んだら、次に空いた所に
    p.blocks.insert(
        0,
        serde_json::from_value(serde_json::json!({"type": "splitter", "id": "BS1"})).unwrap(),
    );
    let bs = FinishAt::Face("BS1".into(), 0);
    assert!(put_finish(&p, None, Some(of(&bs))).is_err());
    let m1 = FinishAt::Face("M1".into(), 0);
    assert_eq!(free_finish(&p, Some(bs)), Some(m1));
}

/// 光束を消すと合わせた印も外れる。光源がつなぐ元の光束は消せず、光源の名前を挙げる。光源を消すと、選んでいた光束は
/// 選ばない形に戻る
#[test]
fn removing_a_beam_or_a_source_leaves_nothing_pointing_at_it() {
    let (_, p) = docs(&["examples/projects"], &[])
        .into_iter()
        .find(|(f, _)| f.contains("P6_"))
        .unwrap();
    let mut v = serde_json::to_value(&p).unwrap();
    let fiber = serde_json::json!({"fiber": {"na": 0.1}});
    v["sources"] = serde_json::json!([
        {"id": "a", "power_w": 0.01, "emission": fiber},
        {"id": "b", "from_beam": {"beam": "s"}, "emission": fiber},
    ]);
    v["beams"] = serde_json::json!([{"name": "s", "source": "a"}, {"name": "r", "source": "b"}]);
    v["fitted"] = serde_json::json!([
        {"fit": "waves", "beam": "r", "count": 3, "qe": false},
        {"fit": "waves", "beam": "s", "count": 3, "qe": false},
    ]);
    let p: lensbench_project::Project = serde_json::from_value(v).unwrap();
    p.check_sources().unwrap();

    let e = remove_beam_ops(&p, "s").unwrap_err();
    assert!(e.contains("light source b"), "{e}");
    let q = apply(&p, &remove_beam_ops(&p, "r").unwrap()).unwrap();
    assert_eq!(q.beams.len(), 1);
    let marks: Vec<_> = q.fitted.iter().map(|m| m.beam()).collect();
    assert_eq!(marks, [Some("s")]);

    // つなぐ元の光束の光源は、つなぎが切れるので消せない
    assert!(remove_source_ops(&p, "a").is_err());
    let q = apply(&p, &remove_source_ops(&p, "b").unwrap()).unwrap();
    assert_eq!(q.sources.len(), 1);
    assert!(q.beams[1].source.is_none());
}

/// 光束・光源の写しは後ろに空いた名前で入り、合わせた印は写さない。1 つだけの光源を写すと、光源を書いていない光束に
/// 元の光源を書く（どの光束の光源も前と同じ）。入れ替えは端で止まる
#[test]
fn copying_and_moving_beams_and_sources() {
    let (_, p) = docs(&["examples/projects"], &[])
        .into_iter()
        .find(|(f, _)| f.contains("P6_"))
        .unwrap();
    let mut v = serde_json::to_value(&p).unwrap();
    v["sources"] = serde_json::json!([{"id": "led", "power_w": 0.01}]);
    v["beams"] =
        serde_json::json!([{"name": "b1", "role": "sample"}, {"name": "b2", "source": "led"}]);
    v["states"] = serde_json::json!([{"name": "b3"}]);
    v["fitted"] = serde_json::json!([{"fit": "waves", "beam": "b1", "count": 3, "qe": false}]);
    let p: lensbench_project::Project = serde_json::from_value(v).unwrap();
    let names = |p: &lensbench_project::Project| -> Vec<String> {
        p.beams.iter().map(|b| b.name.clone()).collect()
    };
    let (beam, source) = (What::Beam("b1".into()), What::Source("led".into()));

    // b2 は光束、b3 は状態が使っている
    let (ops, pick) = copy_light_ops(&p, &beam).unwrap().unwrap();
    let q = apply(&p, &ops).unwrap();
    assert_eq!(pick, Pick::Beam("b4".into()));
    assert_eq!(names(&q), ["b1", "b4", "b2"]);
    assert_eq!(q.beams[1].role, p.beams[0].role);
    assert_eq!(q.fitted.len(), 1);

    let (ops, pick) = copy_light_ops(&p, &source).unwrap().unwrap();
    let q = apply(&p, &ops).unwrap();
    assert_eq!(pick, Pick::Source("led2".into()));
    assert_eq!(q.sources[1].power_w, p.sources[0].power_w);
    for b in ["b1", "b2"] {
        assert_eq!(q.beam_source(Some(b)).unwrap().id, "led");
    }

    // 参照光の写しは役割の無い光束（参照光は 1 つのまま）
    let mut r = p.clone();
    r.beams[0].role = Some(BeamRole::Reference);
    let (ops, _) = copy_light_ops(&r, &beam).unwrap().unwrap();
    let roles: Vec<_> = apply(&r, &ops)
        .unwrap()
        .beams
        .iter()
        .map(|b| b.role)
        .collect();
    assert_eq!(roles, [Some(BeamRole::Reference), None, None]);

    assert!(move_light_ops(&p, &beam, -1).is_none());
    assert!(move_light_ops(&p, &source, 1).is_none());
    let q = apply(&p, &move_light_ops(&p, &beam, 1).unwrap().unwrap()).unwrap();
    assert_eq!(names(&q), ["b2", "b1"]);
    assert!(move_light_ops(&q, &beam, 1).is_none());
}
