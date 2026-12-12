//! `lensbench_combo::combo::states` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_combo::combo::*;
use lensbench_combo::sys_parts::SysParts;

/// 状態を写して足すと状態ごとの値も写り、名前を変える・消すと値も付いていく
#[test]
fn add_copy_rename_remove_state() {
    let mut c = Combo::default();
    c.push_elem(Pick::new(ElemKind::Plate));
    c.set_state_names(&["A"]);
    c.set_state_air(&[0], "A", Some(7.0));
    c.set_state_edit(&[0], "A", 0, "r", serde_json::json!(40.0));
    assert!(c.add_state("B", Some("A")));
    assert_eq!(c.state_list(), ["A", "B"]);
    assert_eq!(c.state.as_deref(), Some("B"));
    assert_eq!(c.air_at(&[0], Some("B")), 7.0);
    assert_eq!(
        c.state_edit(&[0], "B", 0, "r"),
        Some(serde_json::json!(40.0))
    );
    assert!(!c.add_state("B", None));
    c.rename_state("B", "C").unwrap();
    assert!(c.rename_state("C", "A").is_err());
    assert_eq!(c.air_at(&[0], Some("C")), 7.0);
    assert_eq!(c.state_air(&[0], "B"), None);
    c.remove_state("C");
    assert_eq!(c.state_list(), ["A"]);
    assert_eq!(c.state, None);
    assert!(!c.state_edits(&[0]).contains_key("C"));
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

/// 組合せに欄の無い状態の値（玉の反転・空気の媒質）も開け、保存すると書いたまま戻る（値を足すたびに
/// 組合せの読み書きを足さなくてよい）
#[test]
fn block_state_values_without_fields_round_trip() {
    let lens = serde_json::json!({ "type": "lens", "id": "L1", "source": { "surfaces": [
        { "radius": 20, "t": 3, "medium": "N-BK7", "semi": 5 }, { "radius": -20, "semi": 5 }] } });
    let set = serde_json::json!({
        "L1": { "reversed": true },
        "A1": { "t": 6.0, "medium": "N-SF11" },
        "G": { "on": false }
    });
    let v = serde_json::json!({
        "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
        "aperture": {"type": "epd", "value": 4},
        "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 10 }, lens,
            { "type": "air", "id": "A1", "t": 5 },
            { "type": "group", "id": "G", "blocks": [{ "type": "lens", "id": "L2", "source": { "surfaces": [
                { "radius": 20, "t": 3, "medium": "N-BK7", "semi": 5 }, { "radius": -20, "semi": 5 }] } }] },
            { "type": "air", "t": 10 }],
        "states": [{ "name": "s", "set": set.clone() }]
    });
    let c = Combo::from_project(&v, std::path::Path::new(".")).unwrap();
    assert!(c.elems().iter().all(|p| p.kind() != ElemKind::Raw));
    assert_eq!(c.project()["states"][0]["set"], set);
}

/// 状態の値を書いたまま持つ要素の種類が替わったら、今のブロックが受けない値は書かない（玉を面の並びにすると
/// 反転は書かず、書いたファイルを開き直せる。レビュー指摘）
#[test]
fn state_values_the_new_block_does_not_take_are_not_written() {
    let v = serde_json::json!({
        "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
        "aperture": {"type": "epd", "value": 4},
        "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 10 },
            { "type": "lens", "id": "L1", "source": { "surfaces": [
                { "radius": 20, "t": 3, "medium": "N-BK7", "semi": 5 },
                { "radius": -20, "semi": 5 }] } },
            { "type": "air", "t": 10 }],
        "states": [{ "name": "s", "set": { "L1": { "reversed": true } } }]
    });
    let mut c = Combo::from_project(&v, std::path::Path::new(".")).unwrap();
    c.glass_out_of_lens(0, 0).unwrap();
    assert_eq!(c.elems()[0].kind(), ElemKind::Surfaces);
    let p = c.to_project().unwrap();
    let out = serde_json::to_value(&p).unwrap();
    assert!(
        out["states"][0]["set"]["L1"].get("reversed").is_none(),
        "{out}"
    );
    lensbench_project::Project::from_json(&out.to_string()).unwrap();
}

/// 状態に傾きだけ・偏心だけを書いた玉・群も開け、保存すると書いた項目だけに戻る
#[test]
fn state_place_with_one_item_opens() {
    let lens = |id: &str| {
        serde_json::json!({ "type": "lens", "id": id, "source": { "surfaces": [
        { "radius": 20, "t": 3, "medium": "N-BK7", "semi": 5 }, { "radius": -20, "semi": 5 }] } })
    };
    for set in [
        serde_json::json!({ "L1": { "tilt": [1, 0, 0] }, "G": { "decenter": [0.5, 0] } }),
        serde_json::json!({ "L1": { "decenter": [0.2, 0] }, "G": { "tilt": [0, 2, 0] } }),
    ] {
        let v = serde_json::json!({
            "glass_catalogs": ["SCHOTT"], "wavelengths": [{"um": 0.5875618}],
            "aperture": {"type": "epd", "value": 4},
            "blocks": [{ "type": "stop", "semi": 2 }, { "type": "air", "t": 10 }, lens("L1"), { "type": "air", "t": 5 },
                { "type": "group", "id": "G", "blocks": [lens("L2")] }, { "type": "air", "t": 10 }],
            "states": [{ "name": "s", "set": set.clone() }]
        });
        let c = Combo::from_project(&v, std::path::Path::new(".")).unwrap();
        let out = c.project();
        for id in ["L1", "G"] {
            let got: Vec<&String> = out["states"][0]["set"][id]
                .as_object()
                .unwrap()
                .keys()
                .collect();
            let want: Vec<&String> = set[id].as_object().unwrap().keys().collect();
            assert_eq!(got, want, "{id}");
        }
    }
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
    c.sys.wavelengths[1] = Wave::um(0.6);
    let mut f = c.fields();
    f.insert(0, FieldPt::y(-1.0));
    c.set_fields(&f);
    c.base_sys_changed(&before);
    let s = c.state_snap("A").unwrap();
    assert_eq!(
        s.waves.iter().map(|w| w.um).collect::<Vec<_>>(),
        [0.45, 0.6, c.sys.wavelengths[2].um]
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

/// 要素・空気の状態の値は固めた id で持つ: 前に要素を足して自動の id がずれても値は同じ要素に付き、
/// 消した要素の値は後から足した同じ種類の要素に付かず、写した要素には新しい id で値が写る
#[test]
fn element_state_values_follow_frozen_ids() {
    let mut c = Combo::with_elems(vec![Pick::new(ElemKind::Plate), Pick::new(ElemKind::Plate)]);
    c.set_state_names(&["A"]);
    c.set_state_on(&[1], "A", Some(false));
    c.set_state_air(&[1], "A", Some(9.0));
    let pl = StatePlace {
        decenter: [0.0, 0.2],
        tilt: [1.0, 0.0, 0.0],
    };
    c.set_state_place(&[1], "A", Some(pl));
    let id = c.elem_key(&[1]).unwrap().to_string();
    assert_eq!(c.air_key(&[1], 0), Some(format!("{id}_air").as_str()));
    // 前に足す: 自動の id は動くが、固めた id と値は同じ要素に付いたまま
    c.insert_elem(0, Pick::new(ElemKind::Plate));
    assert_eq!(c.elem_key(&[2]), Some(id.as_str()));
    assert_eq!(c.state_on(&[2], "A"), Some(false));
    assert_eq!(c.state_air(&[2], "A"), Some(9.0));
    assert_eq!(c.state_place(&[2], "A"), Some(pl));
    let out = c.project();
    assert_eq!(out["states"][0]["set"][&id]["on"], false, "{out}");
    assert_eq!(
        out["states"][0]["set"][format!("{id}_air")]["t"],
        9.0,
        "{out}"
    );
    // 消して同じ種類を足しても、前の値は付かない
    c.remove_elem(2);
    assert!(c.drop_stale_state_ids() > 0);
    c.push_elem(Pick::new(ElemKind::Plate));
    let l = [c.elems().len() - 1];
    assert_eq!(c.state_on(&l, "A"), None);
    let out = c.project();
    assert!(out["states"][0].get("set").is_none(), "{out}");
    // 写して前の id が 2 つになったら、後の要素（と後の空気）に新しい id を固め、状態の値も写す
    c.set_state_on(&[0], "A", Some(false));
    c.set_state_air(&[0], "A", Some(4.0));
    let p = c.elems()[0].clone();
    c.push_elem(p);
    c.drop_stale_state_ids();
    let l = [c.elems().len() - 1];
    let (a, b) = (c.elem_key(&[0]).unwrap(), c.elem_key(&l).unwrap());
    assert_ne!(a, b);
    assert_ne!(c.air_key(&[0], 0), c.air_key(&l, 0));
    assert_eq!(c.state_on(&l, "A"), Some(false));
    assert_eq!(c.state_air(&l, "A"), Some(4.0));
    assert_eq!(c.state_on(&[0], "A"), Some(false));
}

/// 状態の面の上書き・絞りは状態の set に丸ごとの並びで持ち、基本の上書きを変えると受け継いだ項目が付いていく
#[test]
fn state_face_edits_live_in_states_and_follow_base() {
    use serde_json::json;
    let mut c = Combo::default();
    c.push_elem(Pick::new(ElemKind::Plate));
    c.set_state_names(&["A", "B"]);
    c.elem_mut(0).set_edit(0, "k", json!(-0.5));
    c.freeze_ids();
    let id = c.elems()[0].id().to_string();
    // A は半径を変えて円錐係数を受け継ぐ、B は円錐係数を変える
    c.set_state_edit(&[0], "A", 0, "r", json!(40.0));
    c.set_state_edit(&[0], "B", 0, "k", json!(-2.0));
    assert_eq!(c.edits_in(&[0], "A").map(|v| v.len()), Some(2));
    let old = lensbench_project::Project::from_json(&c.project().to_string()).unwrap();
    c.elem_mut(0).set_edit(0, "k", json!(-1.0));
    c.follow_base_edits(&old);
    let k_in = |c: &Combo, n: &str| {
        c.edits_in(&[0], n)
            .unwrap()
            .into_iter()
            .find(|e| e.field == "k")
            .map(|e| e.value)
    };
    assert_eq!(k_in(&c, "A"), Some(json!(-1.0)));
    assert_eq!(c.state_edit(&[0], "A", 0, "r"), Some(json!(40.0)));
    assert_eq!(c.state_edit(&[0], "A", 0, "k"), None);
    assert_eq!(c.state_edit(&[0], "B", 0, "k"), Some(json!(-2.0)));
    // 基本に戻すと状態の並びは消える
    c.clear_state_edit(&[0], "A", 0, "r");
    assert_eq!(c.edits_in(&[0], "A"), None);
    // 状態の絞りは状態の set の stop
    c.set_state_stop("A", Some((vec![0], 1)));
    assert_eq!(c.stop_in(Some("A")), Some((vec![0], 1)));
    assert_eq!(c.state_stops(&[0]).get("A"), Some(&1));
    assert_eq!(c.project()["states"][0]["set"][&id]["stop"], json!(1));
    c.set_state_stop("A", None);
    assert!(!c.has_state_stop());
}

/// 状態で変えた面を消すと、状態の並びは基本と同じになって消え、保存したプロジェクトを開き直せる
#[test]
fn removing_an_edited_face_drops_the_state_list() {
    use serde_json::json;
    for base_k in [false, true] {
        let mut c = Combo::default();
        c.push_elem(Pick::new(ElemKind::Plate));
        c.set_state_names(&["A"]);
        c.freeze_ids();
        let id = c.elems()[0].id().to_string();
        if base_k {
            c.elem_mut(0).set_edit(0, "k", json!(-0.5));
        }
        c.set_state_edit(&[0], "A", 1, "r", json!(40.0));
        // 面 1 を消す（要素の上書きを先に、次にほかからの参照と状態）
        let map = |x: usize| (x != 1).then_some(x);
        c.elem_mut(0).shift_faces(&map);
        c.shift_block_refs(&id, &map);
        assert_eq!(c.edits_in(&[0], "A"), None, "base k {base_k}");
        assert!(!c.has_state_faces(&[0]));
        Combo::from_project(&c.project(), std::path::Path::new("."))
            .unwrap_or_else(|e| panic!("base k {base_k}: {e}"));
    }
}

/// .zmx の取り込みの群は取り込みのブロックの groups にある。作りかけの群（面の範囲なし）は書き出さず、
/// id の無い群は名前を id に書く。群を並べ替えても基本の移動は同じ id の群に残る
#[test]
fn import_groups_live_in_the_block() {
    use serde_json::json;
    let mut p = Pick::new(ElemKind::ZmxRange);
    let g = |from: usize, to: usize, name: &str| ZGroup {
        from,
        to,
        name: name.into(),
        ..Default::default()
    };
    p.set_zgroups(&[g(2, 3, "G1"), g(0, 0, "")]);
    assert_eq!(p.zgroups().len(), 2);
    let b = p.block("Z");
    assert_eq!(
        b["groups"],
        json!([{"id": "G1", "name": "G1", "from": 2, "to": 3}])
    );
    // 基本の移動はブロックの群の値（開いたプロジェクトの値）
    let mut p = Pick::held(
        ElemKind::ZmxRange,
        &json!({"type": "import", "source": {"file": {"path": ""}},
            "groups": [{"id": "G1", "from": 2, "to": 3, "shift": 1.5}]}),
    )
    .unwrap();
    p.with_zgroups(|gs| {
        gs.insert(
            0,
            ZGroup {
                from: 5,
                to: 6,
                name: "G0".into(),
                ..Default::default()
            },
        )
    });
    assert_eq!(p.zgroup_shift(1), Some(1.5));
    assert_eq!(p.zgroup_shift(0), Some(0.0));
}

/// 取り込みの中の群の面の上書き（群の最初の面から数える）は、範囲を後ろへ広げても残り、最初の面を動かす・範囲を
/// 狭めると外れる（前は残って指す面がずれた）
#[test]
fn import_group_faces_follow_the_range() {
    use serde_json::json;
    let edits = |p: &Pick| p.block("Z")["groups"][0]["surface_edits"].clone();
    let fresh = || {
        Pick::held(
            ElemKind::ZmxRange,
            &json!({"type": "import", "source": {"file": {"path": ""}},
                "groups": [{"id": "G1", "from": 2, "to": 4,
                    "surface_edits": [{"surface": 1, "set": {"radius": 50.0}}]}]}),
        )
        .unwrap()
    };
    let mut p = fresh();
    assert!(edits(&p).is_array());
    p.with_zgroups(|gs| gs[0].to = 6);
    assert!(edits(&p).is_array(), "grown at the back");
    for (from, to) in [(3, 6), (2, 3)] {
        let mut p = fresh();
        p.with_zgroups(|gs| (gs[0].from, gs[0].to) = (from, to));
        assert!(edits(&p).is_null(), "{from}..{to}");
    }
}

/// 要素のブロックを作り直しても（BS の欄・ブロックの差し替え）要素の id は変わらない
#[test]
fn replacing_a_block_keeps_the_element_id() {
    let mut c = Combo::with_elems(vec![
        Pick::new(ElemKind::Plate),
        Pick::new(ElemKind::Splitter),
    ]);
    c.freeze_ids();
    let ids: Vec<String> = c.elems().iter().map(|p| p.id().to_string()).collect();
    assert!(ids.iter().all(|x| !x.is_empty()), "{ids:?}");
    c.elem_mut(1).edit_bs(|b| b.glass = "N-SF6".into());
    assert_eq!(c.elems()[1].id(), ids[1]);
    let mut p = Pick::raw(&serde_json::json!({ "type": "stop", "id": "S9", "semi": 2 })).unwrap();
    *p.id_mut() = "S9".into();
    p.set_block(raw::read_block(&serde_json::json!({ "type": "stop", "semi": 3 })).unwrap());
    assert_eq!((p.id(), p.semi()), ("S9", 3.0));
}
