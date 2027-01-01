//! `lensbench_docedit::sys_doc` の試験: 系の窓が描く文書の写し（`SysDoc`）の読む系の値と、書き換えた文書が期待値
//! （`tests/data/expect/sys_doc.txt`。組合せと同じだったもの）と同じ

use super::expect::{digest, docs, Expect};
use lensbench_docedit::sys_doc::SysDoc;
use lensbench_docedit::sys_parts::{SysHead, SysParts};
use lensbench_docedit::sysset::{FieldPt, StopAt, SysSnap};
use std::collections::BTreeSet;

/// 読む値の要約
fn reads(d: &SysDoc) -> String {
    let mut s = format!(
        "{:?} {:?} {:?} {} {}",
        d.snap(),
        d.settings_summary(),
        d.settings_problems(),
        SysParts::lead_semi(d),
        SysHead::lead_stop(d),
    );
    if SysHead::lead_stop(d) {
        s += &format!(" gap {}", SysHead::stop_gap(d));
    } else {
        s += &format!(" front {:?}", SysHead::front_air(d));
    }
    for n in d.state_list() {
        s += &format!(" {n}: {:?} {:?}", d.state_snap(&n), d.state_project(&n));
    }
    // 絞りの場所: 種類と、要素なら名前
    s += &match SysParts::stop_at(d) {
        StopAt::Pick(i) => format!(" stop {:?}", d.stop_label(i)),
        StopAt::Many(a) => format!(" stops {}", a.len()),
        a => format!(" stop {:?}", std::mem::discriminant(&a)),
    };
    s
}

fn bigger(s: &SysSnap) -> SysSnap {
    let mut s = s.clone();
    s.aperture.value *= 1.5;
    s.fields.push(FieldPt::y(0.25));
    s.waves.reverse();
    s.object_distance = s.object_distance.map(|d| d + 10.0);
    s
}

/// 例題全部とその各状態で、系の値の読みと、系の窓の書き換え（基本の値・状態だけの値の入/切と値・前の絞りの径と
/// 間隔・最初の空気・絞りを要素に・検出器を外す）を当てた文書が期待値と同じ
#[test]
fn sys_doc_gives_the_expected_documents() {
    let mut ex = Expect::new("sys_doc");
    let (mut files, mut states, mut leads, mut fronts) = (0, 0, 0, 0);
    for (f, p) in docs(&["examples/projects"], &[]) {
        files += 1;
        let names: Vec<Option<String>> = std::iter::once(None)
            .chain(p.state_names().into_iter().map(|n| Some(n.to_string())))
            .collect();
        for st in names {
            let d0 = SysDoc::new(&p, st.as_deref(), &BTreeSet::new());
            let at = format!("{f} {st:?}");
            ex.line(format!("{at} reads"), digest(&reads(&d0)));
            let mut edit = |what: &str, e: &dyn Fn(&mut SysDoc)| {
                let mut d = d0.clone();
                e(&mut d);
                ex.line(
                    format!("{at} {what}"),
                    format!("{} {:?}", digest(&d.doc()), d.sys_own()),
                );
            };
            edit("base", &|e| {
                let s = bigger(&e.snap());
                e.set_base_snap(&s);
            });
            if let Some(n) = &st {
                states += 1;
                edit("own on", &|e| {
                    e.set_state_has_sys(n, true);
                    let s = bigger(&e.state_snap(n).unwrap());
                    e.set_state_snap(n, &s);
                });
                edit("own off", &|e| e.set_state_has_sys(n, false));
            }
            if SysHead::lead_stop(&d0) {
                leads += 1;
                edit("lead", &|e| {
                    let (r, t) = (e.stop_semi(), e.stop_gap());
                    e.set_stop_semi(r + 1.0);
                    e.set_stop_gap(t + 2.0).unwrap();
                });
                edit("stop element", &|e| {
                    e.make_stop_element();
                });
            } else {
                fronts += 1;
                edit("front", &|e| e.set_front_air(Some(3.5)));
                edit("no front", &|e| e.set_front_air(None));
            }
            edit("detector", &|e| e.set_detector(None));
        }
    }
    assert!(
        files >= 20 && states >= 15 && leads >= 10 && fronts >= 20,
        "{files} {states} {leads} {fronts}"
    );
    ex.check();
}

#[test]
fn sys_doc_keeps_unknown_states_out() {
    let (_, p) = docs(&["examples/projects"], &[])
        .into_iter()
        .next()
        .unwrap();
    let own: BTreeSet<String> = ["nope".to_string()].into();
    let d = SysDoc::new(&p, Some("nope"), &own);
    assert!(d.active_state().is_none() && d.sys_own().is_empty());
}

/// 絞りを数えるときの型の下書き（`draft_block`）が、JSON を通す下書き（`block_of`）と同じ（例題・BS の照合の系の
/// 全部の状態の、経路の全部のブロック。面の上書きが開けない誤りも同じ）
#[test]
fn draft_block_matches_block_of() {
    use lensbench_docedit::doc_from::{block_of, draft_block};
    let mut n = 0;
    for (f, p) in docs(
        &["examples/projects", "tests/splitter"],
        &["crates/lensbench-docedit/tests/data/bs_in_group.json"],
    ) {
        let states: Vec<String> = p.state_names().into_iter().map(str::to_string).collect();
        let qs =
            std::iter::once(p.clone()).chain(states.iter().filter_map(|s| p.with_state(s).ok()));
        for q in qs {
            for r in lensbench_project::rows::rows(&q) {
                let want = block_of(&serde_json::to_value(&r.block).unwrap());
                assert_eq!(draft_block(r.block.clone()), want, "{f} {}", r.id);
                n += 1;
            }
        }
    }
    assert!(n > 100, "{n}");
}

/// 同じ視野の点を書き戻しても文書は変わらない（系の設定の欄は描くたびに欄の値を書き戻す。重みを 1 と書いた文書の
/// 重みを落とすと、欄を開いただけで変更になる）
#[test]
fn same_fields_keep_the_written_weights() {
    let (_, mut p) = docs(&["examples/projects"], &[])
        .into_iter()
        .next()
        .unwrap();
    p.fields.points = vec![[0.0, 0.0], [0.0, 1.0]];
    p.fields.weights = vec![1.0, 1.0];
    let mut d = SysDoc::new(&p, None, &BTreeSet::new());
    let before = d.clone();
    let pts = SysParts::fields(&d);
    SysParts::set_fields(&mut d, &pts);
    assert!(d == before, "{:?}", SysParts::sys(&d).fields);
    // 変えたときは今までどおり（重みが全部 1 なら書かない）
    SysParts::set_fields(&mut d, &[FieldPt::y(0.0), FieldPt::y(2.0)]);
    assert!(SysParts::sys(&d).fields.weights.is_empty());
}

/// 状態の系の値を同じ値で書き戻しても、「この状態だけの値を使う」の印は付かない（欄を開いただけで見え方が変わらない）
#[test]
fn same_state_values_leave_the_view_alone() {
    let mut n = 0;
    for (f, p) in docs(&["examples/projects"], &[]) {
        for st in p.states.iter().map(|s| s.name.clone()) {
            let mut d = SysDoc::new(&p, Some(&st), &BTreeSet::new());
            let Some(snap) = d.state_snap(&st) else {
                continue;
            };
            let before = d.clone();
            d.set_state_snap(&st, &snap);
            assert!(d == before, "{f} {st}");
            n += 1;
        }
    }
    assert!(n >= 2, "{n}");
}

/// 状態が持つアポダイゼーションは、その状態の値として欄に見えて直せる。基本の値は変わらず、基本と同じにすると状態の項目が消える
#[test]
fn a_state_has_its_own_apodization() {
    use lensbench_core::pupil::Apodization;
    use lensbench_docedit::doc::Doc;
    let mut p = sample("P6_states_focus_group.json");
    let n = p.states[0].name.clone();
    p.states[0]
        .system
        .insert("apodization".into(), serde_json::json!({"gaussian": 2.0}));
    let d = SysDoc::new(&p, Some(&n), &BTreeSet::new());
    assert_eq!(
        d.state_snap(&n).map(|s| s.apodization),
        Some(Apodization::Gaussian(2.0))
    );
    let v = serde_json::to_value(&p).unwrap();
    let gui = serde_json::json!({"view": {"state": n}});
    let d = Doc::open(&v, std::path::Path::new("."), Some(&gui)).unwrap();
    assert_eq!(d.sys_seen().sys().apodization, Apodization::Gaussian(2.0));
    let set = |a: Apodization| {
        let ops = d.sys_change(|s| s.sys_mut().apodization = a).unwrap();
        lensbench_project::doc_ops::apply(&d.project, &ops).unwrap()
    };
    let q = set(Apodization::CosineCubed);
    assert_eq!(q.states[0].system["apodization"], "cosine_cubed");
    assert_eq!(q.apodization, Apodization::Uniform);
    let q = set(Apodization::Uniform);
    assert!(!q.states[0].system.contains_key("apodization"));
}

/// 状態の値を変えても、基本の値は書き方（全部 1 の視野の重み）まで変わらない。同じ値を書き戻すだけなら何も変えない
#[test]
fn a_state_edit_leaves_the_base_as_written() {
    use lensbench_docedit::doc::Doc;
    let mut p = sample("P6_states_focus_group.json");
    let n = p.states[0].name.clone();
    p.fields.weights = vec![1.0; p.fields.points.len()];
    // 状態は自分の視野の点を持つ
    let points: Vec<[f64; 2]> = p
        .fields
        .points
        .iter()
        .map(|[x, y]| [x / 2.0, y / 2.0])
        .collect();
    let own = serde_json::json!({ "points": points });
    p.states[0].system.insert("fields".into(), own.clone());
    let v = serde_json::to_value(&p).unwrap();
    let gui = serde_json::json!({"view": {"state": n}});
    let d = Doc::open(&v, std::path::Path::new("."), Some(&gui)).unwrap();
    assert!(d.sys_change(|_| {}).unwrap().is_empty());
    let ops = d.sys_change(|s| s.sys_mut().object_distance = Some(700.0));
    let q = lensbench_project::doc_ops::apply(&d.project, &ops.unwrap()).unwrap();
    assert_eq!(q.states[0].system["object_distance"], 700.0);
    assert_eq!(q.states[0].system["fields"]["points"], own["points"]);
    assert_eq!(q.fields.weights, p.fields.weights);
}

/// 例題 name を開く
fn sample(name: &str) -> lensbench_project::Project {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/projects/");
    let t = std::fs::read_to_string(format!("{root}{name}")).unwrap();
    lensbench_project::Project::from_json(&t).unwrap()
}

/// 名前の無いカメラ
fn camera() -> lensbench_docedit::elem::DetectorBlock {
    lensbench_docedit::elem::new_detector("camera")
}

/// 分岐のある BS で終わる文書: 検出器は今の経路の光が終わる口の先に付く。往復の 2 つの腕はどちらも口 D で終わり、同じ
/// 検出器を見る。外すと元の文書に戻る
#[test]
fn a_detector_goes_to_the_port_the_light_ends_in() {
    let p = sample("P16_twyman_green.json");
    let none = BTreeSet::new();
    let mut d = SysDoc::new(&p, Some("test arm"), &none);
    assert_eq!(d.detector_blocked(), None);
    assert!(d.detector().is_none());
    d.set_detector(Some(camera()));
    let q = d.doc();
    let v = serde_json::to_value(&q).unwrap();
    assert_eq!(v["blocks"].as_array().unwrap().len(), 3, "{}", v["blocks"]);
    let port = &v["blocks"][2]["ports"]["d"];
    assert_eq!(port[1]["type"], "camera", "{port}");
    assert_eq!(port[1]["id"], "cam1", "{port}");
    let other = SysDoc::new(&q, Some("reference arm"), &none);
    assert_eq!(other.detector().map(|x| x.id.as_str()), Some("cam1"));
    d.set_detector(None);
    assert!(d.detector().is_none());
    assert_eq!(d.doc().blocks, p.blocks);
    // 往路の途中で口 A へ戻る経路には、置く並びが無い
    let mut a = p.clone();
    a.path = Some("TT".into());
    let mut d = SysDoc::new(&a, None, &none);
    assert!(d.detector_blocked().is_some());
    d.set_detector(Some(camera()));
    assert_eq!(d.doc().blocks, a.blocks);
}

/// 光束を替えると、その光束の光が終わる口の検出器になる（合流する 2 つの腕は合流した BS の口の先。検出器は光束ごと）
#[test]
fn each_beam_has_the_detector_of_its_port() {
    let mut p = sample("P20_mach_zehnder.json");
    for (name, path) in [("dark T", "TR"), ("dark R", "RT")] {
        let b = serde_json::json!({"name": name, "path": path});
        p.beams.push(serde_json::from_value(b).unwrap());
    }
    let none = BTreeSet::new();
    let at = |p: &lensbench_project::Project, b: &str| SysDoc::new(p, None, &none).on_beam(Some(b));
    let mut d = at(&p, "arm T");
    d.set_detector(Some(camera()));
    let id = |p: &lensbench_project::Project, b: &str| at(p, b).detector().map(|x| x.id.clone());
    let q = d.doc();
    let both = |q: &lensbench_project::Project| {
        ["arm T", "arm R", "dark T", "dark R"].map(|b| id(q, b).unwrap_or_default())
    };
    assert_eq!(both(&q), ["cam1", "cam1", "", ""]);
    let mut d = at(&q, "dark R");
    d.set_detector(Some(camera()));
    assert_eq!(both(&d.doc()), ["cam1", "cam1", "cam2", "cam2"]);
}

/// 前の絞りの後の間隔は、名前つきの空気でもその空気に書く（短くできず、伸ばすと空気がもう 1 つ入っていた）。読むのも
/// 今の状態の値で、状態が自分の値を持てば、その状態の値を変える。系の窓とレンズデータの表で同じ
#[test]
fn the_gap_after_the_stop_writes_a_named_air() {
    use lensbench_docedit::face_edit::FaceWrite;
    let v = serde_json::json!({
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 4.0},
        "fields": {"type": "angle", "points": [[0.0, 0.0]]},
        "blocks": [{"type": "stop", "semi": 2.0}, {"type": "air", "id": "A1", "t": 50.0},
            {"type": "surfaces", "id": "S", "surfaces": [{}]}, {"type": "air", "t": 9.0}],
        "states": [{"name": "home"}, {"name": "far", "set": {"A1": {"t": 55.0}}}],
    });
    // 名前のある空気が頭の絞りの後にある文書（開くと絞りは要素になるが、開いた後に空気へ名前が付くとこの形になる）
    let p = lensbench_project::Project::from_json(&v.to_string()).unwrap();
    let gaps = |q: &lensbench_project::Project| {
        assert_eq!(q.blocks.len(), p.blocks.len());
        [None, Some("home"), Some("far")]
            .map(|st| SysDoc::new(q, st, &Default::default()).stop_gap())
    };
    assert_eq!(gaps(&p), [50.0, 50.0, 55.0]);
    for (st, t, want) in [
        (None, 45.0, [45.0, 45.0, 55.0]),
        (None, 52.0, [52.0, 52.0, 55.0]),
        (Some("home"), 45.0, [45.0, 45.0, 55.0]),
        (Some("far"), 58.0, [50.0, 50.0, 58.0]),
    ] {
        let mut d = SysDoc::new(&p, st, &Default::default());
        d.set_stop_gap(t).unwrap();
        assert_eq!(gaps(&d.doc()), want, "{st:?} {t}");
        let w = [FaceWrite::StopGap(t)];
        let ops = lensbench_docedit::doc_edit::face_ops(&p, &[], &[], st, &w);
        let q = lensbench_project::doc_ops::apply(&p, &ops.unwrap().unwrap()).unwrap();
        assert_eq!(gaps(&q), want, "table {st:?} {t}");
    }
}

/// 前の絞りの後の間隔は、群の移動も入れた面の間の長さ。変えても移動は残り、負にもできる（絞りがレンズの中）
#[test]
fn the_gap_after_the_stop_keeps_the_group_shift() {
    let v = serde_json::json!({
        "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 4.0},
        "fields": {"type": "angle", "points": [[0.0, 0.0]]},
        "blocks": [{"type": "stop", "semi": 2.0}, {"type": "group", "id": "G", "shift": 2.0, "blocks": [
            {"type": "surfaces", "id": "S", "surfaces": [{}]}]}, {"type": "air", "t": 9.0}],
    });
    let p = lensbench_docedit::doc_open::open(&v, "/".as_ref()).unwrap();
    let mut d = SysDoc::new(&p, None, &Default::default());
    assert_eq!(d.stop_gap(), 2.0);
    d.set_stop_gap(5.0).unwrap();
    assert_eq!(d.stop_gap(), 5.0);
    for t in [1.0, -3.0, 5.0] {
        d.set_stop_gap(t).unwrap();
        assert_eq!(d.stop_gap(), t);
    }
    // 最初のインポートの中にある前の長さも同じ
    d.front_inside = 4.0;
    assert_eq!(d.stop_gap(), 9.0);
    d.set_stop_gap(10.0).unwrap();
    assert_eq!(d.stop_gap(), 10.0);
}

/// 状態が持つ温度・気圧は、その状態の値として欄に見えて直せる。基本の気圧を変えると、状態で変えていない気圧だけが付いていく
#[test]
fn a_state_has_its_own_environment() {
    use lensbench_docedit::doc::Doc;
    let mut p = sample("P6_states_focus_group.json");
    let n = p.states[0].name.clone();
    let hot = serde_json::json!({"temperature_c": 60.0});
    p.states[0].system.insert("environment".into(), hot);
    let v = serde_json::to_value(&p).unwrap();
    let gui = serde_json::json!({"view": {"state": n}});
    let d = Doc::open(&v, std::path::Path::new("."), Some(&gui)).unwrap();
    assert_eq!(d.sys_seen().sys().environment.temperature_c, 60.0);

    let mut d = SysDoc::new(&p, Some(&n), &BTreeSet::new());
    assert!(!d.has_state_more(&n));
    let was = d.state_snap(&n).unwrap();
    d.edit_state(&n, &was, |t| {
        assert_eq!(t.sys().environment.temperature_c, 60.0);
        t.sys_mut().environment.temperature_c = 45.0;
    });
    assert_eq!(d.sys().environment.temperature_c, 20.0);
    let (before, projection) = (d.snap(), d.sys().projection.clone());
    d.sys_mut().environment.pressure_atm = 0.5;
    d.base_sys_changed(&before, &projection);
    let e = d.state_snap(&n).unwrap().environment;
    assert_eq!((e.temperature_c, e.pressure_atm), (45.0, 0.5));
    // 基本の値に戻すと、状態の項目が消える
    let base = d.snap();
    d.set_state_snap(&n, &base);
    assert!(!d.state_project(&n).contains_key("environment"));
}
