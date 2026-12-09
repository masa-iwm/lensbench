//! `lensbench_combo::combo::states` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_combo::combo::*;

/// 状態を写して足すと状態ごとの値も写り、名前を変える・消すと値も付いていく
#[test]
fn add_copy_rename_remove_state() {
    let mut c = Combo::default();
    c.push_elem(Pick::new(ElemKind::Plate));
    c.set_state_names(&["A"]);
    c.state_air_at_mut(&[0]).unwrap().insert("A".into(), 7.0);
    c.elem_mut(0)
        .set_state_edit("A", 0, "r", serde_json::json!(40.0));
    assert!(c.add_state("B", Some("A")));
    assert_eq!(c.state_list(), ["A", "B"]);
    assert_eq!(c.state.as_deref(), Some("B"));
    assert_eq!(c.air_at(&[0], Some("B")), 7.0);
    assert_eq!(
        c.elems()[0].state_edit("B", 0, "r"),
        Some(&serde_json::json!(40.0))
    );
    assert!(!c.add_state("B", None));
    c.rename_state("B", "C").unwrap();
    assert!(c.rename_state("C", "A").is_err());
    assert_eq!(c.air_at(&[0], Some("C")), 7.0);
    assert!(!(*c.state_air_at(&[0]).unwrap()).contains_key("B"));
    c.remove_state("C");
    assert_eq!(c.state_list(), ["A"]);
    assert_eq!(c.state, None);
    assert!(!c.elems()[0].state_edits().contains_key("C"));
}

/// 状態を選んで BS の口の最初の空気（id なし）を変えると基本の値が変わり、保存して開き直しても残る
/// （id の無い空気は状態の値を書き出せない）
#[test]
fn port_air_without_id_changes_the_base_value_in_a_state() {
    let mut c = Combo::twyman_green();
    c.set_state_names(&["S"]);
    c.state = Some("S".into());
    let g = lensbench_combo::combo_tree::Gap::Lead(vec![1], 2);
    *c.gap(&g).unwrap() = 33.0;
    let back = Combo::from_project(&c.project(), std::path::Path::new(".")).unwrap();
    assert_eq!(back.lead_air(&[1], 2), Some(33.0));
}

/// 群の状態ごとの ON/OFF・偏心・傾きも群の欄で持ち、保存すると状態の set に戻る
#[test]
fn group_on_and_place_in_states_round_trip() {
    let lens = serde_json::json!({ "type": "lens", "id": "A", "source": { "surfaces": [
        { "radius": 20, "t": 3, "medium": "N-BK7", "semi": 5 }, { "radius": -20, "semi": 5 }] } });
    let v = serde_json::json!({
        "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
        "aperture": {"type": "epd", "value": 4},
        "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 10 },
            { "type": "group", "id": "G", "tilt": [1, 0, 0], "blocks": [lens] }, { "type": "air", "t": 10 }],
        "states": [{ "name": "S", "set": { "G": { "on": false, "decenter": [0.5, 0], "tilt": [2, 0, 0] } } }]
    });
    let c = Combo::from_project(&v, std::path::Path::new(".")).unwrap();
    assert_ne!(c.elems()[0].kind(), ElemKind::Raw);
    let out = c.project();
    assert_eq!(out["blocks"][2]["tilt"], serde_json::json!([1.0, 0.0, 0.0]));
    let g = &out["states"][0]["set"]["G"];
    assert_eq!(g["on"], false);
    assert_eq!(g["decenter"], serde_json::json!([0.5, 0.0]));
    assert_eq!(g["tilt"], serde_json::json!([2.0, 0.0, 0.0]));
}

/// 状態の系の値はプロジェクトの形（`system`）で、基本と違う項目だけを持つ。基本を変えると、状態の値のうち前の基本と
/// 同じ点は付いていき、視野を足しても状態で変えた点は同じ点に付いていく
#[test]
fn state_system_values_are_held_in_project_form() {
    use lensbench_combo::sysset::{FieldPt, Wave};
    let mut c = Combo::default();
    c.set_state_names(&["A"]);
    let mut s = c.snap();
    s.waves[0] = Wave::um(0.45);
    s.fields[2] = FieldPt::y(5.0);
    c.set_state_snap("A", &s);
    let keys: Vec<&String> = c.state_system("A").unwrap().keys().collect();
    assert_eq!(keys, ["wavelengths", "fields"]);
    // 基本の波長 2 を変え、視野を先頭に足す
    let before = c.snap();
    c.waves[1] = Wave::um(0.6);
    c.fields.insert(0, FieldPt::y(-1.0));
    c.base_sys_changed(&before);
    let s = c.state_snap("A").unwrap();
    assert_eq!(
        s.waves.iter().map(|w| w.um).collect::<Vec<_>>(),
        [0.45, 0.6, c.waves[2].um]
    );
    assert_eq!(
        s.fields.iter().map(|f| f.y).collect::<Vec<_>>(),
        [-1.0, 0.0, 1.0, 5.0]
    );
    // 状態の値を基本に戻すと項目も消える
    let base = c.snap();
    c.set_state_snap("A", &base);
    assert!(c.state_system("A").unwrap().is_empty());
    assert!(c.state_has_sys("A"));
    c.set_state_has_sys("A", false);
    assert!(c.state_snap("A").is_none());
    // 物体が無限遠でもテレセントリックは状態に持つが、ファイルには書かない
    let mut s = c.snap();
    s.telecentric = true;
    c.set_state_snap("A", &s);
    assert!(c.state_snap("A").unwrap().telecentric);
    assert!(c.project()["states"][0].get("system").is_none());
}
