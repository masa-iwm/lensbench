//! [`crate::combo`] の試験

use super::*;
use crate::sysset::{Aiming, Wave};
use lensbench_combo::sys_parts::SysParts;
use serde_json::json;

/// ポータブル保存の相対パス: 機構部品のカタログのパスも写す
#[test]
fn map_paths_covers_mechanics() {
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.sys.mechanics = vec![lensbench_combo::combo::mech::new_mech(
            "M",
            "",
            "/a/items/tl.json",
            "TL",
        )];
        c0
    };
    c.map_paths(&|p: &str| p.replace("/a/", ""));
    assert_eq!(
        crate::combo::MechExt::catalog(&c.sys.mechanics[0]),
        "items/tl.json"
    );
}

#[test]
fn ids_and_blocks() {
    let mut c = Combo::default();
    let cat = Pick::new_catalog("LB", "PCX-100");
    c.set_elems(vec![
        cat.clone(),
        cat,
        Pick::new(ElemKind::Lens),
        Pick::new(ElemKind::Mirror),
        Pick::new(ElemKind::Lens),
        Pick::new(ElemKind::Splitter),
    ]);
    assert_eq!(
        c.ids(),
        vec!["PCX-100", "PCX-100#2", "L1", "M1", "L2", "BS1"]
    );
    let p = c.project();
    let b = p["blocks"].as_array().unwrap();
    // 前の絞り・空気 + 要素ごとにブロックと空気
    assert_eq!(b.len(), 2 + 2 * 6);
    assert_eq!(b[6]["source"]["surfaces"][0]["medium"], "N-BK7");
    assert_eq!(b[8]["type"], "mirror");
    assert_eq!(b[8]["fold"], json!([45.0, 0.0]));
    assert_eq!(b[12]["type"], "splitter");
    assert_eq!(b[12]["angle"], json!([45.0, 0.0]));
    c.elem_mut(5).edit_bs(|b| b.bs_flip = true);
    assert_eq!(c.project()["blocks"][12]["angle"], json!([-45.0, 0.0]));
    // 絞りの要素があれば前の絞りは置かない
    c.insert_elem(0, Pick::new(ElemKind::Stop));
    assert_eq!(c.project()["blocks"][0]["type"], "stop");
    assert_eq!(c.project()["blocks"][0]["id"], "STO1");
}

/// 間に差し込むと前の空気を半分ずつ分け、後ろに足すときは分けない
#[test]
fn insert_pick_splits_air() {
    let mut c = Combo::with_elems(vec![Pick::new(ElemKind::Lens), Pick::new(ElemKind::Lens)]);
    c.set_air_after(0, 10.0);
    let p = Pick::new(ElemKind::Plate);
    assert_eq!(c.insert_chain(1, p.clone(), 7.0), 1);
    assert_eq!((c.air_after(0), c.air_after(1)), (5.0, 5.0));
    assert_eq!(c.insert_chain(99, p, 7.0), 3);
    assert_eq!(c.air_after(3), 7.0);
}

/// 矢印キー: 光軸が斜め 45° でも ← → だけが光軸に沿い、↑ ↓ は偏心
#[test]
fn arrow_keys_follow_axis() {
    let s = std::f32::consts::FRAC_1_SQRT_2;
    let v = View {
        axes: vec![Vec2::new(s, -s), Vec2::new(0.0, -1.0)],
        ..Default::default()
    };
    assert_eq!(v.along_key(0, Vec2::X), (1.0, 0.0));
    assert_eq!(v.along_key(0, -Vec2::X), (-1.0, 0.0));
    assert_eq!(v.along_key(0, -Vec2::Y), (0.0, 1.0));
    // 上向きの光軸は ↑ で進む、← → は偏心
    assert_eq!(v.along_key(1, -Vec2::Y), (1.0, 0.0));
    assert_eq!(v.along_key(1, Vec2::X).0, 0.0);
}

#[test]
fn focus_distance() {
    // 鏡が奇数枚の後（像の空間の屈折率が負）は局所の z が逆向き
    let v = serde_json::json!({"bfl": -3.5, "index": {"object": 1.0, "image": -1.0}});
    assert_eq!(paraxial_focus(&v), Some(3.5));
    let v = serde_json::json!({"bfl": 12.0, "index": {"object": 1.0, "image": 1.0}});
    assert_eq!(paraxial_focus(&v), Some(12.0));
    // アフォーカル（無限は JSON で null）
    let v = serde_json::json!({"bfl": null, "index": {"object": 1.0, "image": 1.0}});
    assert_eq!(paraxial_focus(&v), None);
}

#[test]
fn shift_keeps_total() {
    let mut c = Combo::with_elems(vec![Pick::new(ElemKind::Lens), Pick::new(ElemKind::Lens)]);
    c.set_air_after(0, 10.0);
    c.set_air_after(1, 20.0);
    c.shift(1, 2.0);
    assert_eq!((c.air_after(0), c.air_after(1)), (12.0, 18.0));
    c.shift(0, 1.0);
    assert_eq!((c.stop_gap(), c.air_after(0)), (3.0, 11.0));
}

#[test]
fn point_in_polygon() {
    let sq = [
        Pos2::new(0.0, 0.0),
        Pos2::new(1.0, 0.0),
        Pos2::new(1.0, 1.0),
        Pos2::new(0.0, 1.0),
    ];
    assert!(inside(&sq, Pos2::new(0.5, 0.5)));
    assert!(!inside(&sq, Pos2::new(1.5, 0.5)));
}

#[test]
fn surface_edits_follow_the_element() {
    let mut c = Combo::default();
    let mut a = Pick::new(ElemKind::Lens);
    a.set_edit(1, "r", json!(-40.0));
    a.set_edit(1, "r", json!(-30.0));
    a.set_edit(0, "semi", json!(8.0));
    c.set_elems(vec![Pick::new(ElemKind::Lens), a]);
    // 要素のブロックの surface_edits に
    let edits_of = |v: &Value, id: &str| {
        v["blocks"]
            .as_array()
            .and_then(|a| a.iter().find(|b| b["id"] == id))
            .map(|b| b["surface_edits"].clone())
            .unwrap_or_default()
    };
    let v = c.project();
    assert_eq!(
        edits_of(&v, "L2"),
        json!([
            {"surface": 1, "set": {"radius": -30.0}},
            {"surface": 0, "set": {"semi": 8.0}},
        ])
    );
    assert_eq!(edits_of(&v, "L1"), Value::Null);
    // 前に要素を足して id が変わっても、上書きは同じ要素に付いて行く
    c.insert_elem(0, Pick::new(ElemKind::Lens));
    assert_eq!(edits_of(&c.project(), "L3")[0]["surface"], 1);
    // 上書きが無ければ書かない
    c.elem_mut(2).set_edits(&[]);
    assert_eq!(edits_of(&c.project(), "L3"), Value::Null);
}
/// 面の数・順・元が変わったら、面番号の上書き（edits・ops）を外す。値だけの変更では残す
#[test]
fn stale_surface_edits_are_dropped() {
    let mut c = Combo::default();
    let mut a = Pick::new(ElemKind::Surfaces);
    a.set_surf_rows(&[SurfRow::default(), SurfRow::default(), SurfRow::default()]);
    a.set_edit(1, "r", json!(-40.0));
    a.set_stop(Some(2));
    c.set_elems(vec![a]);
    // 印の無い上書き（前の保存）は今の並びのものとみなす
    assert_eq!(c.drop_stale_edits(), 0);
    assert!(!c.elems()[0].edits_for().is_empty());
    // 値だけ変える（面の数・種類は同じ）: 残す
    let mut rows = c.elems()[0].surf_rows();
    rows[0].radius = 12.0;
    c.elem_mut(0).set_surf_rows(&rows);
    assert_eq!(c.drop_stale_edits(), 0);
    assert_eq!(c.elems()[0].edits().len(), 1);
    // 面を足す: 番号がずれるので外す
    rows.insert(1, SurfRow::default());
    c.elem_mut(0).set_surf_rows(&rows);
    assert_eq!(c.drop_stale_edits(), 2);
    assert!(c.elems()[0].edits().is_empty() && c.elems()[0].stop().is_none());
    assert!(c.elems()[0].edits_for().is_empty());
    // 反転も番号の向きが変わるので外す
    let mut b = Pick::new(ElemKind::Lens);
    b.set_edit(0, "semi", json!(8.0));
    c.push_elem(b);
    assert_eq!(c.drop_stale_edits(), 0);
    c.elem_mut(1).set_reversed(true);
    assert_eq!(c.drop_stale_edits(), 1);
    // 消す操作の後の数
    assert_eq!(c.census(), [2, 0, 0]);
}

/// 絞り・ソルブ・ピックアップ: 要素の面はその要素の id に、絞りを面に置けば前の絞りは無くなる
#[test]
fn surface_ops_follow_the_element() {
    let mut c = Combo::with_elems(vec![Pick::new(ElemKind::Lens), Pick::new(ElemKind::Lens)]);
    assert!(c.lead_stop());
    c.elem_mut(1).ops_mut().unwrap().push(
        serde_json::from_value(json!({
            "op": "add_pickup", "dst": 1, "src": {"block": "L1", "surface": 0}, "what": "c", "scale": -1
        }))
        .unwrap(),
    );
    c.set_stop_face(Some((vec![0], 1)));
    assert!(!c.lead_stop());
    assert_eq!(c.stop_face(), Some((vec![0], 1)));
    let v = c.project();
    assert_eq!(v["blocks"][0]["type"], "lens");
    // 当てる面はブロックの面の番号、ほかの要素の面は id で
    assert_eq!(v["blocks"][0]["stop"], json!(1));
    assert_eq!(
        v["blocks"][2]["surface_ops"],
        json!([
            {"op": "add_pickup", "dst": 1, "src": {"block": "L1", "surface": 0}, "what": "c", "scale": -1.0},
        ])
    );
    c.set_stop_face(None);
    assert!(c.lead_stop());
    let v = c.project();
    assert!(v["blocks"][2].get("surface_ops").is_none());
    assert_eq!(
        v["blocks"][4]["surface_ops"].as_array().map(Vec::len),
        Some(1)
    );
}
/// ON/OFF・往路を戻る・状態
#[test]
fn on_off_back_and_states() {
    let mut c = Combo::with_elems(vec![
        Pick::new(ElemKind::Lens),
        Pick::new(ElemKind::Plate),
        Pick::new(ElemKind::Mirror),
    ]);
    c.elem_mut(1).set_on(false);
    c.elem_mut(1).set_off_air(true);
    c.elem_mut(2).set_mirror(MirrorData {
        back: true,
        ..Default::default()
    });
    let v = c.project();
    let b = &v["blocks"];
    assert_eq!((&b[4]["on"], &b[4]["off"]), (&json!(false), &json!("air")));
    assert_eq!(b[6]["back"], true);
    assert!(v.get("states").is_none());
    assert_eq!(c.span_ids(), vec!["L1", "", "M1"]);
    // 状態: P1 を入れ、L1 の後の空気を変える
    c.push_state("測定");
    c.state = Some("測定".into());
    c.set_state_on(&[1], "測定", Some(true));
    *c.air_at_mut(&[0], Some("測定")).unwrap() = 12.0;
    assert_eq!(c.air_after(0), 5.0);
    let v = c.project();
    assert_eq!(v["blocks"][3]["id"], "L1_air");
    assert_eq!(
        v["states"],
        json!([{ "name": "測定", "set": { "P1": { "on": true }, "L1_air": { "t": 12.0 } } }])
    );
    assert_eq!(c.span_ids(), vec!["L1", "P1", "M1"]);
    // 図の間隔を動かすと、状態の値が変わる
    c.shift(1, 1.0);
    assert_eq!(c.air_at(&[0], Some("測定")), 13.0);
    assert_eq!(c.air_after(0), 5.0);
    // 展開できる（基本は平板が空気、状態では平板が入る。鏡で往路を戻る）
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let pr = lensbench_project::Project::from_json(&c.project().to_string()).unwrap();
    let env = lensbench_project::Env {
        step_files: None,
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    };
    let n = |st: Option<&str>| {
        lensbench_project::expand(
            &pr,
            &env,
            &lensbench_project::ExpandOpts {
                state: st,
                ..Default::default()
            },
        )
        .map(|x| x.system)
        .unwrap()
        .surfaces
        .len()
    };
    let (a, m) = (n(None), n(Some("測定")));
    assert_eq!(m, a + 2 * 2, "往復で平板の 2 面が 2 回");
}
/// 状態ごとの偏心・傾き（玉と鏡）・系の値・BS の経路がプロジェクトの状態になり、展開で当たる
#[test]
fn state_place_settings_and_path() {
    let mut c = {
        let mut c0 =
            Combo::with_elems(vec![Pick::new(ElemKind::Lens), Pick::new(ElemKind::Mirror)]);
        c0.set_state_names(&["S"]);
        c0
    };
    let st = Some("S");
    // 見るだけでは状態の値を作らない
    assert_eq!(c.place_in(&[0], st).decenter, [0.0; 2]);
    assert!(!c.has_state_values(&[0], "S"));
    let mut pl = c.place_in(&[0], st);
    pl.decenter[1] = 0.3;
    pl.tilt[0] = 1.5;
    c.set_place(&[0], st, pl);
    let mut pl = c.place_in(&[1], st);
    pl.tilt[1] = 2.0;
    c.set_place(&[1], st, pl);
    assert_eq!(c.elems()[0].decenter(), [0.0; 2]);
    let mut s = c.snap();
    s.object_distance = Some(200.0);
    s.waves = vec![Wave::um(0.55)];
    s.primary = 1;
    c.set_state_snap("S", &s);
    c.set_state_path("S", Some("tr".into()));
    let v = c.project();
    let ids = c.ids();
    let set = &v["states"][0]["set"];
    assert_eq!(set[&ids[0]]["decenter"], json!([0.0, 0.3]));
    assert_eq!(set[&ids[0]]["tilt"], json!([1.5, 0.0, 0.0]));
    assert_eq!(set[&ids[1]]["fold"], json!([45.0, 2.0]));
    let pr = &v["states"][0]["system"];
    assert_eq!(pr["object_distance"], 200.0);
    assert_eq!(pr["wavelengths"], json!([{ "um": 0.55 }]));
    assert_eq!(pr["primary"], 1);
    assert_eq!(pr["path"], "TR");
    assert!(pr.get("aperture").is_none(), "変えていない項目は書かない");
    // プロジェクトとして読め、状態で値が変わる
    let p = lensbench_project::Project::from_json(&v.to_string()).unwrap();
    let q = p.with_state("S").unwrap();
    assert_eq!(q.object_distance, Some(200.0));
    assert_eq!(q.path.as_deref(), Some("TR"));
    // 状態の値をやめる
    c.clear_state(&[0], "S");
    assert!(!c.has_state_values(&[0], "S"));
    // 基本の値が無限遠で、状態で無限遠に戻すなど、書かない項目は既定の値で書く
    let mut c2 = c.clone();
    c2.sys.object_distance = Some(50.0);
    c2.sys.telecentric = true;
    c2.sys.aiming = Aiming::Real;
    let mut s2 = c2.snap();
    s2.object_distance = None;
    s2.telecentric = false;
    s2.aiming = Aiming::Off;
    c2.set_state_snap("S", &s2);
    let pr = c2.state_project("S");
    assert_eq!(pr["object_distance"], Value::Null);
    assert_eq!(pr["telecentric"], json!(false));
    assert_eq!(pr["aiming"], json!("off"));
    let v2 = c2.project();
    let p2 = lensbench_project::Project::from_json(&v2.to_string()).unwrap();
    assert_eq!(p2.with_state("S").unwrap().object_distance, None);
}

/// 群: 続く同じ群の要素を群のブロックに、状態で群を動かす
#[test]
fn groups_wrap_runs_and_move_by_state() {
    let mut c = Combo::with_elems(vec![
        Pick::new(ElemKind::Lens),
        Pick::new(ElemKind::Lens),
        Pick::new(ElemKind::Lens),
    ]);
    c.set_air_after(0, 10.0);
    c.set_group_path(&[1], vec!["G1".into()]);
    c.set_group_path(&[2], vec!["G1".into()]);
    c.set_air_after(1, 3.0);
    c.set_air_after(2, 30.0);
    c.push_state("tele");
    c.group_mut("G1").expect("G1").role = "zoom".into();
    c.set_state_item("tele", "G1", "shift", Some(json!(2.0)));
    let v = c.project();
    let b = &v["blocks"];
    // 絞り・空気、L1・空気、G1（L2・空気・L3）、空気
    assert_eq!(b[4]["type"], "group");
    assert_eq!(b[4]["role"], "zoom");
    assert_eq!(b[4]["blocks"].as_array().unwrap().len(), 3);
    assert_eq!(b[5]["t"], 30.0);
    assert_eq!(v["states"][0]["set"]["G1"]["shift"], 2.0);
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let pr = lensbench_project::Project::from_json(&v.to_string()).unwrap();
    let env = lensbench_project::Env {
        step_files: None,
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    };
    let a = lensbench_project::expand(
        &pr,
        &env,
        &lensbench_project::ExpandOpts {
            state: None,
            ..Default::default()
        },
    )
    .map(|x| x.system)
    .unwrap();
    let t = lensbench_project::expand(
        &pr,
        &env,
        &lensbench_project::ExpandOpts {
            state: Some("tele"),
            ..Default::default()
        },
    )
    .map(|x| x.system)
    .unwrap();
    // L1 の後の空気が 2 増え、群の後の空気が 2 減る
    assert!((t.surfaces[3].t - a.surfaces[3].t - 2.0).abs() < 1e-12);
    let n = a.surfaces.len();
    assert!((t.surfaces[n - 2].t - a.surfaces[n - 2].t + 2.0).abs() < 1e-12);
}
/// 群: 離れた同じ名前は最初の続きだけ群に、要素の名前と同じ名前は群にしない
#[test]
fn groups_split_runs_and_element_names() {
    let mut c = Combo::with_elems((0..4).map(|_| Pick::new(ElemKind::Lens)).collect());
    c.set_group_path(&[0], vec!["G".into()]);
    c.set_group_path(&[2], vec!["G".into()]);
    let v = c.project();
    let types: Vec<&str> = v["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["type"].as_str().unwrap())
        .collect();
    assert_eq!(types.iter().filter(|t| **t == "group").count(), 1);
    let id = c.ids()[1].clone();
    c.set_group_path(&[2], Vec::new());
    c.set_group_path(&[0], Vec::new());
    c.set_group_path(&[0], vec![id]);
    let v = c.project();
    assert!(!v["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["type"] == "group"));
}
/// 群: 要素から外した群・要素の名前と同じ群の状態の移動は書かない（状態で系が組める）
#[test]
fn stale_group_shift_is_not_written() {
    let mut c = Combo::with_elems((0..2).map(|_| Pick::new(ElemKind::Lens)).collect());
    c.push_state("tele");
    c.set_state_item("tele", "G1", "shift", Some(json!(2.0)));
    let id = c.ids()[0].clone();
    c.set_state_item("tele", &id, "shift", Some(json!(1.0)));
    c.set_group_path(&[0], vec![id]);
    let v = c.project();
    assert!(v["states"][0].get("set").is_none(), "{v}");
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let pr = lensbench_project::Project::from_json(&v.to_string()).unwrap();
    let env = lensbench_project::Env {
        step_files: None,
        base: root.clone(),
        glass_dirs: vec![root.join("tests/glass")],
        catalog: None,
    };
    lensbench_project::expand(
        &pr,
        &env,
        &lensbench_project::ExpandOpts {
            state: Some("tele"),
            ..Default::default()
        },
    )
    .map(|x| x.system)
    .unwrap();
}
/// BS: キューブの半分の三角形から正方形と分ける面
#[test]
fn cube_from_half_prism() {
    let [sq, diag] = cube_of_prism(&[[16.0, -6.35], [28.7, 6.35], [16.0, 6.35]]).unwrap();
    assert_eq!(diag, vec![[16.0, -6.35], [28.7, 6.35]]);
    let has = |q: [f64; 2]| {
        sq.iter()
            .any(|p| (p[0] - q[0]).abs() < 1e-9 && (p[1] - q[1]).abs() < 1e-9)
    };
    assert!(has([28.7, -6.35]) && has([16.0, 6.35]) && sq.len() == 4);
    assert!(cube_of_prism(&[[0.0, 0.0], [2.0, 0.0], [1.0, 1.5]]).is_none());
    assert!(cube_of_prism(&[[0.0, 0.0], [1.0, 0.0]]).is_none());
}
/// 構成を重ねた layout では光線の色は構成ごと、1 つなら視野ごと
#[test]
fn ray_color_by_config() {
    let ray = |f: u64, c: u64| json!({ "field": f, "cfg": c, "pts": [[0.0, 0.0], [1.0, 0.0]] });
    let one = LayoutData::parse(&json!({ "rays": [ray(2, 0)], "configs": [] }));
    assert_eq!(one.rays[0].0, 2);
    let two = LayoutData::parse(&json!({
        "rays": [ray(2, 0), ray(2, 1)], "configs": ["TT", "RR"]
    }));
    assert_eq!(two.rays.iter().map(|r| r.0).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(two.configs, ["TT", "RR"]);
}
/// 積んだ図の編集を組合せの写しに当てる（前の当て方。文書の操作と同じになることは fig_edit の試験が見る）
fn take_edits(v: &mut View, c: &mut Combo) {
    for a in std::mem::take(&mut v.edits) {
        if let FigAct::Edit(e) = a {
            lensbench_combo::fig_edit::fig_on_combo(c, &e);
        }
    }
}

/// 寸法 g を図・欄・キーで変えられるか（[`View::gap_to`] が編集を積むか）
fn can_gap(c: &Combo, solved: &[SolvedGap], g: usize) -> bool {
    let mut v = View {
        solved: solved.to_vec(),
        ..Default::default()
    };
    let w = TestWin::of(c);
    v.gap_to(w.win(), g, gap_get(c, g).unwrap_or(0.0) + 1.0);
    !v.edits.is_empty()
}

/// xz 面の図: plane で縦が x と分かり、矢印・ドラッグの偏心・傾きは x の向き
#[test]
fn xz_plane_moves_x() {
    let d = LayoutData::parse(&json!({ "plane": "xz" }));
    assert!(d.xz && !LayoutData::parse(&json!({})).xz);
    let mut c = Combo::with_elems(vec![Pick::new(ElemKind::Lens)]);
    let mut v = View {
        xz: true,
        ..Default::default()
    };
    v.nudge_key(0, 0.5, 2.0);
    take_edits(&mut v, &mut c);
    let p = &c.elems()[0];
    assert_eq!((p.decenter(), p.tilt()), ([0.5, 0.0], [0.0, -2.0, 0.0]));
    let mut v = View::default();
    v.nudge_key(0, 0.5, 2.0);
    take_edits(&mut v, &mut c);
    let p = &c.elems()[0];
    assert_eq!((p.decenter(), p.tilt()), ([0.5, 0.5], [2.0, -2.0, 0.0]));
}
/// 要素の面の範囲はブロックの id で引く（名前の無い BS が続いても、群の中でも）。OFF の要素（空の id）は None、
/// 往路で 2 度通るブロックは前の要素より後の通り
#[test]
fn spans_for_uses_block_ids() {
    let d = LayoutData {
        blocks: vec![
            ("L1".into(), vec![[2, 3]]),
            ("BS1".into(), vec![[4, 8]]),
            ("BS2".into(), vec![[10, 14]]),
            ("M1".into(), vec![[15, 15], [1, 1]]),
        ],
        ..Default::default()
    };
    let ids: Vec<String> = ["L1", "", "BS1", "BS2", "M1"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(
        d.spans_for(&ids, false),
        vec![
            Some([2, 3]),
            None,
            Some([4, 8]),
            Some([10, 14]),
            Some([15, 15])
        ]
    );
}

#[test]
fn cube_from_prism_with_repeated_corner() {
    let p = [
        [16.0, -39.05],
        [28.7, -26.35],
        [16.0, -26.35],
        [16.0, -26.35 + 1e-12],
    ];
    assert!(cube_of_prism(&p).is_some());
}
/// 開口・遮蔽: 空気中の面の開口になり、serve で系にできて図の要素に当たる
#[test]
fn aperture_block_builds() {
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_lead_dia(4.0);
        *c0.stop_gap_mut() = 2.0;
        c0
    };
    let l = Pick::new(ElemKind::Lens);
    c.push_elem_air(l, 10.0);
    for (shape, dy) in [
        (ApShape::Obscuration, 0.0),
        (ApShape::Rect, 0.5),
        (ApShape::Circle, 0.0),
        (ApShape::Spider, 0.0),
    ] {
        let mut a = Pick::new(ElemKind::Aperture);
        let ap = ApData {
            shape,
            half: [3.0, 1.5],
            ..ApData::DEFAULT
        };
        a.set_ap(ap, 1.0, [0.0, dy]);
        c.push_elem_air(a, 5.0);
    }
    let mut proj = c.project();
    let b = proj["blocks"].as_array().unwrap();
    let ap: Vec<&Value> = b.iter().filter(|x| x["type"] == "surfaces").collect();
    assert_eq!(ap.len(), 4);
    assert_eq!(ap[0]["surfaces"][0]["aperture"]["type"], "obscuration");
    let sp = &ap[3]["surfaces"][0]["aperture"];
    assert_eq!(sp["type"], "spider");
    assert_eq!(
        (sp["width"].as_f64(), sp["arms"].as_u64()),
        (Some(1.0), Some(4))
    );
    assert_eq!(ap[1]["surfaces"][0]["aperture"]["dy"], 0.5);
    assert_eq!(ap[1]["surfaces"][0]["aperture"]["hx"], 3.0);
    proj["glass_catalogs"] = json!(["SCHOTT"]);
    let f = std::env::temp_dir().join(format!("lensbench-ap-{}.json", std::process::id()));
    lensbench_core::vfs::write(&f, proj.to_string()).unwrap();
    let gd = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/glass");
    let v = lensbench_engine::Session::new()
        .preview_layout(
            &json!({ "file": f.display().to_string(), "glass_dirs": [gd.display().to_string()] }),
            &json!({}),
        )
        .unwrap();
    lensbench_core::vfs::remove_file(&f).ok();
    let d = LayoutData::parse(&v);
    let spans = d.spans_for(&c.ids(), c.lead_stop());
    assert!(spans.iter().all(Option::is_some), "{spans:?}");
}

/// 組合せの要素で作れなかったブロック: 3 面の自作の玉（貼り合わせ）、面の並び（Jones 面・座標ブレーク）、
/// .zmx の面の範囲の取り込み。どれも系になり、要素ごとに図の面の範囲が当たる
#[test]
fn multi_surface_blocks_build() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut c = {
        let mut c0 = Combo::with_elems(Vec::new());
        c0.set_lead_dia(4.0);
        c0
    };
    let mut l = Pick::new(ElemKind::Lens);
    l.set_custom(&CustomLens {
        r1: 40.0,
        r2: -30.0,
        t: 5.0,
        ..l.custom()
    });
    let mut rows = l.lens_rows();
    rows[1].t = 2.0;
    rows[1].glass = "F2".into();
    rows.push(SurfRow {
        radius: -100.0,
        semi: 12.7,
        glass: "ignored".into(),
        t: 9.0,
        ..Default::default()
    });
    l.set_lens_rows(&rows);
    let mut sf = Pick::new(ElemKind::Surfaces);
    sf.set_surf_rows(&[
        SurfRow {
            kind: SurfKind::Jones,
            jones: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            t: 1.0,
            ..Default::default()
        },
        SurfRow {
            kind: SurfKind::Coordbrk,
            cb: [0.0, 0.0, 1.0, 0.0, 0.0],
            order: 1,
            ..Default::default()
        },
    ]);
    let z = Pick::new_zmx_range(&root.join("tests/refs/A0/system.zmx").display().to_string());
    c.set_elems_air(vec![(l, 10.0), (sf, 10.0), (z, 30.0)]);
    let mut proj = c.project();
    let b = proj["blocks"].as_array().unwrap();
    // .zmx の絞りを使うので、前に自動の絞りは無い
    assert!(!c.lead_stop());
    let lens = &b[0]["source"]["surfaces"];
    assert_eq!(lens.as_array().unwrap().len(), 3);
    assert_eq!(lens[1]["medium"], "F2");
    // 最後の面の後は空気（ガラス・厚さは書かない）
    assert!(lens[2]["medium"].is_null() && lens[2]["t"].is_null());
    assert_eq!(b[2]["surfaces"][0]["action"]["jones"]["matrix"][0], 1.0);
    assert_eq!(b[2]["surfaces"][1]["coordinate_break"]["tilt"][0], 1.0);
    // 偏光子・波長板の行は project の書き方で読める
    let pol = SurfRow {
        kind: SurfKind::Polarizer,
        axis_deg: 30.0,
        extinction_ratio: 1000.0,
        ..Default::default()
    };
    let wp = SurfRow {
        kind: SurfKind::Waveplate,
        ..Default::default()
    };
    let none = SurfRow {
        kind: SurfKind::Polarizer,
        ..Default::default()
    };
    // 複屈折材の波長板（1 材・2 材の組）
    let mut quartz = SurfRow {
        kind: SurfKind::Waveplate,
        wp_material: "QUARTZ".into(),
        ..Default::default()
    };
    let wp_of = |r: &SurfRow| {
        let q: lensbench_project::SurfSpec = serde_json::from_value(r.json()).unwrap();
        match q.action {
            Some(lensbench_project::SurfAction::Waveplate(w)) => w,
            a => panic!("{a:?}"),
        }
    };
    let w = wp_of(&quartz);
    assert_eq!(
        (w.material.as_deref(), w.thickness_mm),
        (Some("QUARTZ"), None)
    );
    quartz.wp_thickness = 0.4;
    quartz.wp_material2 = "MGF2".into();
    quartz.wp_thickness2 = 0.3;
    let w = wp_of(&quartz);
    assert!(w.material.is_none());
    assert_eq!(w.plates.len(), 2);
    assert_eq!(
        (w.plates[1].material.as_str(), w.plates[1].axis_deg),
        ("MGF2", 90.0)
    );
    assert_eq!(
        pol.json()["action"]["polarizer"]["extinction_ratio"],
        1000.0
    );
    assert!(none.json()["action"]["polarizer"]
        .get("extinction_ratio")
        .is_none());
    for r in [&pol, &wp, &none] {
        let q: lensbench_project::SurfSpec = serde_json::from_value(r.json()).unwrap();
        assert!(
            matches!(
                q.action,
                Some(
                    lensbench_project::SurfAction::Polarizer(_)
                        | lensbench_project::SurfAction::Waveplate(_)
                )
            ),
            "{:?}",
            r.json()
        );
    }
    assert_eq!(b[2]["surfaces"][1]["coordinate_break"]["order"], 1);
    assert_eq!(b[4]["type"], "import");
    let f = &b[4]["source"]["file"];
    assert!(f["from"].is_null() && f["config"].is_null());
    assert_eq!(b[4]["stop"], 4);
    // 範囲に .zmx の絞り（A0 は面 5）が無ければ、.zmx の絞りは使わず前に自動の絞りを置く（レビュー指摘）
    assert_eq!(
        zmx_stop_info(c.elems()[2].source_file()).map(|x| x.0),
        Some(5)
    );
    let mut short = c.clone();
    short.elem_mut(2).set_range([1, 3]);
    assert!(!short.elems()[2].range_has_stop() && short.lead_stop());
    let sp = short.project();
    assert_eq!(sp["blocks"][0]["type"], "stop");
    assert!(sp["blocks"][6]["stop"].is_null());
    proj["glass_catalogs"] = json!(["SCHOTT"]);
    let f = std::env::temp_dir().join(format!("lensbench-multi-{}.json", std::process::id()));
    lensbench_core::vfs::write(&f, proj.to_string()).unwrap();
    let gd = root.join("tests/glass");
    let v = lensbench_engine::Session::new()
        .preview_layout(
            &json!({ "file": f.display().to_string(), "glass_dirs": [gd.display().to_string()] }),
            &json!({}),
        )
        .unwrap();
    lensbench_core::vfs::remove_file(&f).ok();
    let d = LayoutData::parse(&v);
    let spans = d.spans_for(&c.ids(), c.lead_stop());
    assert!(
        spans.iter().all(Option::is_some),
        "{spans:?} {:?}",
        d.blocks
    );
    let mut sp = short.project();
    sp["glass_catalogs"] = json!(["SCHOTT"]);
    lensbench_core::vfs::write(&f, sp.to_string()).unwrap();
    let v2 = lensbench_engine::Session::new().preview_layout(
        &json!({ "file": f.display().to_string(), "glass_dirs": [gd.display().to_string()] }),
        &json!({}),
    );
    lensbench_core::vfs::remove_file(&f).ok();
    assert!(v2.is_ok(), "{v2:?}");
    // 貼り合わせの玉は 3 面
    let s0 = spans[0].unwrap();
    assert_eq!(s0[1] - s0[0], 2, "{spans:?}");
}

mod lock_tests {
    use super::*;

    /// ロックは中身だけ、「位置も」を付けると後の間隔も変えられない
    #[test]
    fn lock_place_blocks_gap() {
        let mut c = Combo::default();
        c.push_elem(Pick::new(ElemKind::Lens));
        c.push_elem(Pick::new(ElemKind::Lens));
        c.elem_mut(0).set_locked(true);
        assert!(can_gap(&c, &[], 0));
        c.elem_mut(0).set_lock_place(true);
        assert!(c.elems()[0].fixed());
        assert!(!can_gap(&c, &[], 0));
        assert!(can_gap(&c, &[], 1));
    }
}

mod nav_tests {
    use super::*;

    /// カーソルの下の点は拡大縮小しても動かない
    #[test]
    fn zoom_keeps_point_under_cursor() {
        let mut v = View::default();
        let fc = Pos2::new(100.0, 50.0);
        let c = Pos2::new(160.0, 20.0);
        // 図の点 w（全体表示の中心からの図の上の差 × s）が画面の c に来ている
        let world = |v: &View, q: Pos2| (q - (fc + v.pan)) / v.zoom_log.exp();
        let w0 = world(&v, c);
        v.zoom_about(fc, c, 2.0);
        assert!((world(&v, c) - w0).length() < 1e-4);
        assert!((v.zoom_log - 2f32.ln()).abs() < 1e-6);
        v.zoom_about(fc, Pos2::new(10.0, 90.0), 0.5);
        assert!((v.zoom_log).abs() < 1e-6);
    }
}

/// 像空間が硝材の .zmx（液浸など）は要素に分かれ、最後の間隔を像空間の媒質で満たす（空気の間隔の medium）。像空間の硝材は
/// 展開した系に残り、後ろに要素を足すと「その媒質の中」の注意が出る。まるごとの .zmx の取り込みは反転できない（反転の欄を
/// 出さず、R キーでも反転の印を立てない）
#[test]
fn image_space_glass_zmx_fills_the_last_gap() {
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let b = std::fs::read(root.join("tests/refs/A0/system.zmx")).unwrap();
    let u: Vec<u16> = b[2..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let t = String::from_utf16(&u).unwrap();
    let at = t.find("SURF 8\r\n").unwrap();
    let k = at + t[at..].find("  DISZ 0\r\n").unwrap() + "  DISZ 0\r\n".len();
    let t = format!(
        "{}  GLAS N-SK16 0 0 1.5 40 0 0 0 0 0 0 \r\n{}",
        &t[..k],
        &t[k..]
    );
    let dir = std::env::temp_dir().join(format!("lb-gui-ima-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.zmx");
    let mut out = vec![0xff, 0xfe];
    out.extend(t.encode_utf16().flat_map(u16::to_le_bytes));
    std::fs::write(&f, out).unwrap();
    let gd = vec![root.join("tests/glass")];
    let c = Combo::from_zmx(&f, &gd, &[]).unwrap();
    assert!(c.elems().len() > 1);
    assert!(!c.elems().iter().any(|p| p.kind() == ElemKind::ZmxRange));
    assert_eq!(c.air_medium_at(&[c.elems().len() - 1]), "N-SK16");
    assert_eq!(
        c.project()["blocks"].as_array().unwrap().last().unwrap()["medium"],
        "N-SK16"
    );
    let pr = lensbench_project::Project::from_json(&c.project().to_string()).unwrap();
    let env = lensbench_project::Env::in_dir(&dir, &gd, None);
    let e = lensbench_project::expand(&pr, &env, &Default::default()).unwrap();
    let in_medium = |e: &lensbench_project::Expansion| {
        e.notes
            .iter()
            .any(|n| n.text.contains("sits in that medium"))
    };
    assert!(!in_medium(&e), "{:?}", e.notes);
    let s = e.system;
    // 後ろに玉を足すと、玉は硝材の中にある（空気を入れない）ので注意
    let mut d = c.clone();
    d.push_elem(Pick::new(ElemKind::Lens));
    let pd = lensbench_project::Project::from_json(&d.project().to_string()).unwrap();
    let ed = lensbench_project::expand(&pd, &env, &Default::default()).unwrap();
    assert!(in_medium(&ed), "{:?}", ed.notes);
    assert!(s.surfaces[s.image() - 1].mat.is_medium() && !s.surfaces[s.image() - 1].mat.is_air());
    // まるごとの取り込み（分けられない .zmx に使う）は反転できない
    let s0 = lensbench_formats::zmx::load_with(
        &f,
        &lensbench_formats::zmx::LoadOptions {
            cfg: 1,
            catalog_dirs: gd.clone(),
            ..Default::default()
        },
    )
    .unwrap();
    let p0 = lensbench_project::zmx_project(std::slice::from_ref(&s0), "a.zmx").unwrap();
    let c = Combo::from_project(&p0, &dir).unwrap();
    assert_eq!(c.elems()[0].kind(), ElemKind::ZmxRange);
    assert!(!c.elems()[0].can_reverse());
    // R キー: 反転できない要素は印を立てない
    let mut view = View::default();
    view.select(0);
    let ctx = egui::Context::default();
    let mut input = egui::RawInput::default();
    input.events.push(egui::Event::Key {
        key: egui::Key::R,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    let _ = ctx.run_ui(input, |root| {
        let w = TestWin::of(&c);
        egui::CentralPanel::default().show(root, |ui| keys(ui, w.win(), &mut view));
    });
    assert!(!c.elems()[0].reversed());
}

/// ソルブ・ピックアップで決まる寸法は変えない（欄・キー・ドラッグとも View::gap_to を通る）。前の間隔が決まる要素は
/// 光軸に沿って動かさない
#[test]
fn solved_gaps_are_not_edited() {
    let c = Combo::with_elems(vec![Pick::new(ElemKind::Lens), Pick::new(ElemKind::Lens)]);
    let solved = vec![SolvedGap {
        gap: 0,
        value: 45.6,
        mark: 'S',
        what: "Solve: marginal_height 0".into(),
    }];
    assert!(!can_gap(&c, &solved, 0));
    assert!(can_gap(&c, &solved, 1));
    assert!(can_gap(&c, &[], 0));
    let mut v = View {
        solved,
        ..Default::default()
    };
    assert!(v.before_solved(1) && !v.before_solved(0));
    // 数字のクリックでも書き換えの欄を出さない（選ぶだけ）
    let w = TestWin::of(&c);
    v.start_edit(w.win(), 0);
    assert_eq!((v.dim, v.edit.is_none()), (Some(0), true));
    v.start_edit(w.win(), 1);
    assert!(v.edit.is_some());
    assert!(SolvedGap::find(&v.solved, 0)
        .unwrap()
        .reason()
        .contains("Solve: marginal_height 0"));
}

/// 自作の玉・平板の半径は 0（径を書かない）まで下げられる（Alt+↓ で下限に止まる）。絞りなどは今のまま 0.001 が下限
#[test]
fn custom_semi_diameter_can_go_back_to_zero() {
    use egui_kittest::kittest::{by, Queryable};
    let _g = crate::serve_lock();
    crate::i18n::set(crate::i18n::Lang::En);
    let mut h = egui_kittest::Harness::builder()
        // 試験の機械には日本語のフォント（▲ ↑ などを持つ）が無いことがある。egui 0.37 の kittest は既定で欠けた字に panic する
        .allow_missing_glyphs()
        .with_size(egui::vec2(400.0, 120.0))
        .build_ui_state(
            |ui, st: &mut (f64, bool)| {
                let (semi, auto) = st;
                semi_edit(ui, semi, auto);
            },
            (0.05, false),
        );
    h.run_steps(1);
    h.get(by().role(egui::accesskit::Role::SpinButton)).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(h.state().0, 0.0);
}

/// 座標ブレークの状態の値は、状態の表の行に座標ブレークの番号で出る（無視と、0 でない偏心の並びだけ）
#[test]
fn state_coordbrk_rows() {
    let v = json!({ "wavelengths": [{ "um": 0.5876 }], "aperture": { "type": "epd", "value": 6 },
        "blocks": [{ "type": "stop", "semi": 3 }, { "type": "air", "t": 5 },
          { "type": "surfaces", "id": "S", "surfaces": [{ "coordinate_break": { "decenter": [0, 0], "tilt": [0, 0, 0] } }] },
          { "type": "air", "t": 30 }],
        "states": [
          { "name": "A", "set": { "S": { "surface_edits": [
              { "coordinate_break": 0, "set": { "ignore": true } },
              { "coordinate_break": 0, "set": { "coordinate_break": {"decenter": [0.5, 0], "tilt": [0, 0, 0]} } }] } } },
          { "name": "B" }] });
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let c = Combo::from_project(&v, &root).unwrap();
    // 表の行: 座標ブレークの無視と、偏心 dx（0 でない並びの番号だけ）
    let rows: Vec<String> = crate::state_table::face_rows(&c);
    assert!(
        rows.iter().any(|r| r.contains("coordinate break 1 ignore")),
        "{rows:?}"
    );
    assert!(
        rows.iter().any(|r| r.contains("coordinate break 1 dx")),
        "{rows:?}"
    );
    assert!(
        !rows.iter().any(|r| r.contains("coordinate break 1 dy")),
        "{rows:?}"
    );
}

/// 同じフレームで動かす・寸法のキーが続いても、寸法は前に積んだ編集の後の値から足す
#[test]
fn gap_keys_see_edits_of_the_same_frame() {
    let mut c = Combo::with_elems(vec![Pick::new(ElemKind::Lens), Pick::new(ElemKind::Lens)]);
    let g0 = gap_get(&c, 0).unwrap();
    let mut v = View::default();
    v.push(FigEdit::Shift { k: 0, d: 1.0 });
    v.gap_by(TestWin::of(&c).win(), 0, 0.5);
    take_edits(&mut v, &mut c);
    assert!((gap_get(&c, 0).unwrap() - (g0 - 0.5)).abs() < 1e-12);
}
