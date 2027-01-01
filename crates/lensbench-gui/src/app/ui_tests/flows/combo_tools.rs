//! 光束（構造の木の「＋」）・仕上げの窓（図の「…」）・状態・機構部品

use super::*;
use lensbench_docedit::sys_parts::SysParts;

/// 光束: 木の「＋」で足す → 右の設定にその光束の欄が出る → 役割を選ぶ → 札の「+」でもう 1 つ → 名前を変えても選んだまま
/// → 重なる名前は断る → 消すとシステムの設定に戻る
#[test]
fn flow_combo_beams() {
    use lensbench_docedit::selection::Pick;
    let mut d = Drive::new("beams", open("examples/projects/P5_triplet_blocks.json"));
    let beams = |d: &Drive| d.app().c.d.doc.truth_ref().beams.clone();
    let picked = |d: &Drive| d.app().c.d.p.sel.pick().clone();
    assert!(beams(&d).is_empty());
    d.add_thing("Beam");
    assert_eq!(beams(&d).len(), 1, "[beams] the beam was not added");
    assert_eq!(picked(&d), Pick::Beam("beam1".into()));
    d.expect("Beam name", "the settings do not show the beam");
    d.choose("Role", 0, "Reference beam");
    assert_eq!(
        beams(&d)[0].role,
        Some(lensbench_project::BeamRole::Reference),
        "[beams] the role was not set: {:?}",
        beams(&d)
    );
    d.add_thing("Beam");
    assert_eq!(beams(&d).len(), 2, "[beams] the second beam was not added");
    assert_eq!(picked(&d), Pick::Beam("beam2".into()));
    d.type_into("Beam name", 0, "test");
    assert_eq!(beams(&d)[1].name, "test");
    assert_eq!(picked(&d), Pick::Beam("test".into()));
    assert_eq!(d.app().test_state()["status_error"], false);
    // 木で 1 つ目に替え、重なる名前にはできない
    d.press_row("Beam beam1");
    assert_eq!(picked(&d), Pick::Beam("beam1".into()));
    d.type_into("Beam name", 0, "test");
    assert_eq!(beams(&d)[0].name, "beam1");
    assert_eq!(d.app().test_state()["status_error"], true);
    // 断った理由は欄の下にも出て、使える名前にすると消える。「ref」は参照光の名前なので使えない
    let why = |d: &Drive| d.app().c.d.p.beam_name_err.clone().map(|e| e.1);
    let said = why(&d).expect("no reason");
    assert!(
        d.texts().iter().filter(|t| t.contains(&said)).count() >= 2,
        "{:?}",
        d.texts()
    );
    d.type_into("Beam name", 0, "ref");
    assert_eq!(beams(&d)[0].name, "beam1");
    assert!(why(&d).is_some_and(|e| e != said));
    d.type_into("Beam name", 0, "main");
    assert_eq!((beams(&d)[0].name.as_str(), why(&d)), ("main", None));
    d.press("More for the selected item");
    d.press("Remove");
    assert_eq!(beams(&d).len(), 1);
    assert_eq!(picked(&d), Pick::None);
    d.expect("Go to Fields", "the system settings are not back");
}

/// 光束の BS の面の折り返し: 足した光束の折り返しに BS を選ぶと最初の面（a）、面の欄で b を選ぶ。組合せの光束に入る
#[test]
fn flow_combo_beam_bs_face() {
    let mut d = Drive::new("beam-bs", open("examples/projects/P16_twyman_green.json"));
    let beams = |d: &Drive| d.app().c.d.doc.truth_ref().beams.clone();
    assert!(beams(&d).is_empty());
    d.add_thing("Beam");
    assert_eq!(beams(&d).len(), 1, "[beam-bs] the beam was not added");
    d.choose("Turn back at", 0, "BS");
    let t = beams(&d)[0].turn.clone();
    assert_eq!(
        (t.len(), t[0].block.as_str(), t[0].face, t[0].surface),
        (1, "BS", Some(lensbench_project::BsFace::A), None),
        "[beam-bs] the BS was not chosen: {t:?}"
    );
    d.choose("BS face", 0, "b");
    let t = beams(&d)[0].turn.clone();
    assert_eq!(
        t[0].face,
        Some(lensbench_project::BsFace::B),
        "[beam-bs] the face was not chosen: {t:?}"
    );
    assert_eq!(d.app().test_state()["status_error"], false);
}

/// 表面の仕上げ: ツリーで要素を選んで「＋」から足す → プロパティで縁に替え、反射率を付ける → 選びは付いていく →
/// もう 1 つ足す → 「…」から消す → 元に戻すと戻る
#[test]
fn flow_combo_finishes() {
    use lensbench_docedit::selection::{FinishAt, Pick};
    let mut d = Drive::new("finishes", open("examples/projects/P5_triplet_blocks.json"));
    let fin = |d: &Drive| {
        lensbench_docedit::beam_doc::finishes(d.app().c.d.doc.truth_ref()).expect("finishes")
    };
    let id = d.app().c.d.doc.view().ids()[1].clone();
    assert!(fin(&d).is_empty());
    d.h.state_mut()
        .c
        .msgs
        .push(Msg::Pick(Pick::Element(id.clone())));
    d.settle();
    d.add_thing("Surface finish");
    let at = |d: &Drive| d.app().c.d.p.sel.pick().clone();
    assert_eq!(at(&d), Pick::Finish(FinishAt::Face(id.clone(), 0)));
    assert!(
        !d.shown("Set the reflectance"),
        "[finishes] optical surface"
    );
    d.choose("Applies to", 0, "Lens edge");
    assert_eq!(at(&d), Pick::Finish(FinishAt::Edge(id.clone())));
    d.press("Set the reflectance");
    let f = fin(&d);
    assert_eq!((f.len(), f[0].reflect), (1, Some(0.04)), "[finishes] {f:?}");
    d.add_thing("Surface finish");
    assert_eq!(fin(&d).len(), 2, "[finishes] the second was not added");
    d.press("More for the selected item");
    d.press("Remove");
    let f = fin(&d);
    assert_eq!((f.len(), f[0].reflect), (1, Some(0.04)), "[finishes] {f:?}");
    assert_eq!(at(&d), Pick::None, "[finishes] still selected");
    d.h.state_mut().c.msgs.push(Msg::Undo(true, 1));
    d.settle();
    assert_eq!(fin(&d).len(), 2, "[finishes] undo");
}

/// インポートの 6 枚目の面を選んで足すと、その面に付く（要素の最初の面でなく）
#[test]
fn flow_finish_on_picked_face() {
    use lensbench_docedit::selection::{Face, FinishAt, Pick};
    let mut d = Drive::new("finish face", open("examples/projects/P7_zmx_groups.json"));
    let face = Face {
        elem: Some("A0".into()),
        k: 5,
    };
    d.h.state_mut().c.d.p.sel.set_face(Some(face));
    d.settle();
    d.add_thing("Surface finish");
    let at = d.app().c.d.p.sel.pick().clone();
    assert_eq!(at, Pick::Finish(FinishAt::Face("A0".into(), 5)));
}

impl Drive {
    /// 「状態」の表を開いて状態を足す
    pub(super) fn add_state(&mut self) {
        self.press_role("States", egui::accesskit::Role::Tab);
        self.press("+ State");
    }
}

/// 状態: 「状態」の表で足す → 条件の帯で選ぶ → 「Base」に戻す
#[test]
fn flow_combo_states() {
    let mut d = Drive::new("states", open("examples/projects/P5_triplet_blocks.json"));
    d.add_state();
    let name = (d.app().c.d.doc.truth_ref().states.last())
        .map(|s| s.name.clone())
        .expect("[states] not added");
    d.choose("State", 0, &name);
    let doc = &d.app().c.d.doc;
    assert_eq!(
        doc.gui_view().state.as_deref(),
        Some(name.as_str()),
        "[states] not selected"
    );
    d.choose("State", 0, "Base");
    assert_eq!(
        d.app().c.d.doc.gui_view().state,
        None,
        "[states] Base was not chosen"
    );
}

/// BS の腕ごとに絞りがある系（P26）: 状態を選び直すたびに経路が変わり、系を組み直す（絞りは経路ごとに 1 つ）
#[test]
fn flow_arm_stops_rebuild() {
    let mut d = Drive::new("arm stops", open("examples/projects/P26_arm_stops.json"));
    let probs = |d: &Drive| d.app().c.d.doc.mc_doc().sys().settings_problems();
    let probs0 = probs(&d);
    assert!(probs0.is_empty(), "[arm stops] {probs0:?}");
    for st in ["reference arm", "test arm"] {
        let gen = d.app().c.d.sys_gen;
        d.choose("State", 0, st);
        assert_eq!(
            d.app().c.d.doc.gui_view().state.as_deref(),
            Some(st),
            "[arm stops] not selected"
        );
        assert!(probs(&d).is_empty(), "[arm stops] {st}: {:?}", probs(&d));
        assert!(
            d.app().c.d.sys_gen > gen,
            "[arm stops] {st}: the system was not rebuilt"
        );
    }
    // 参照の腕の絞りを消した写し: 参照の腕の状態は組めず、組み直さない訳を下の行に出す
    let p26 = root().join("examples/projects/P26_arm_stops.json");
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&p26).unwrap()).unwrap();
    v["blocks"][1]["ports"]["c"]
        .as_array_mut()
        .unwrap()
        .retain(|b| b["type"] != "stop");
    let dir = std::env::temp_dir().join(format!("lensbench-armstops-{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    let f = dir.join("p26.json");
    lensbench_core::vfs::write(&f, v.to_string()).unwrap();
    drop(d);
    let mut a = open("examples/projects/P26_arm_stops.json");
    a.open = Some(f);
    let mut d = Drive::new("arm stops (one removed)", a);
    // 被検の腕の状態で組んでから、参照の腕へ
    d.choose("State", 0, "test arm");
    let gen = d.app().c.d.sys_gen;
    d.choose("State", 0, "reference arm");
    assert_eq!(
        d.app().c.d.sys_gen,
        gen,
        "[arm stops] rebuilt without a stop"
    );
    let s = d.app().test_state();
    assert!(
        s["status_error"] == true
            && s["status"]
                .as_str()
                .is_some_and(|t| t.contains("not rebuilt")),
        "[arm stops] {s}"
    );
    // 組んだ被検の腕の状態へ戻す（組み直さない）と、止める文は消える
    d.choose("State", 0, "test arm");
    let s = d.app().test_state();
    assert!(
        !s["status"]
            .as_str()
            .unwrap_or_default()
            .contains("not rebuilt"),
        "[arm stops] {s}"
    );
}

/// 機構部品: 構造の木で選ぶ → 右の設定で軸の位置を打つ → 部品が動き、系を組み直す
#[test]
fn flow_mech_parts() {
    let mut d = Drive::new(
        "mechanical parts",
        open("examples/projects/P19_tube_cage.json"),
    );
    let name = d.app().c.d.doc.truth_ref().mechanics[0].name.clone();
    d.press_row(&name);
    assert_eq!(
        crate::combo::mech::selected(&d.h.ctx).as_deref(),
        Some(name.as_str()),
        "[mechanical parts] the part was not selected"
    );
    let gen = d.app().c.d.sys_gen;
    d.type_into("z", 0, "1.5");
    let m = &d.app().c.d.doc.truth_ref().mechanics[0];
    assert_eq!(m.offset[2], 1.5, "[mechanical parts] {:?}", m.offset);
    assert!(
        d.app().c.d.sys_gen > gen,
        "[mechanical parts] the system was not rebuilt"
    );
}

/// 「品を変える…」: 同じ種類の品を語で絞り込んで選ぶ。合う品が無ければそう出て、開き直すと語は残らない。
/// 視野ごとの割合は右の設定に出る（図の札には出さない）
#[test]
fn flow_mech_change_filters() {
    // 部品のカタログを置いたフォルダの名前（ここでは絞り込みの語と同じ「55 mm」を含む）には当たらない
    let dir =
        std::env::temp_dir().join(format!("lb-flow-mech-change 55 mm {}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let read = |p: &str| -> Value {
        serde_json::from_str(&std::fs::read_to_string(root.join(p)).unwrap()).unwrap()
    };
    let mut parts = read("lenses/LBP/parts.json");
    let tube = parts["items"]["TUBE-25-30"].clone();
    for (name, len) in [("TUBE-25-40", 40.0), ("TUBE-25-55", 55.0)] {
        let mut t = tube.clone();
        t["mech"]["length"] = json!(len);
        t["mech"]["bores"][0]["z1"] = json!(len);
        parts["items"][name] = t;
    }
    let lib = dir.join("parts.json");
    std::fs::write(&lib, parts.to_string()).unwrap();
    let mut v = read("projects/P19_tube_cage.json");
    v["mechanics"][0]["source"]["user"]["path"] = json!(lib.display().to_string());
    v["mechanics"].as_array_mut().unwrap().truncate(1);
    let file = dir.join("change.json");
    std::fs::write(&file, v.to_string()).unwrap();
    let mut d = Drive::new("change item", open(&file.display().to_string()));
    d.pick_first_part();
    d.expect(
        "Mechanical vignetting",
        "the settings list the share of each field",
    );
    let type_in = |d: &mut Drive, t: &str| {
        d.h.event(egui::Event::Text(t.into()));
        d.settle();
    };
    let has = |d: &Drive, part: &str| d.labels().iter().any(|l| l.starts_with(part));
    d.press("Change item…");
    assert!(has(&d, "TUBE-25-40  ") && has(&d, "TUBE-25-55  "));
    type_in(&mut d, "55 mm");
    assert!(!has(&d, "TUBE-25-40  ") && has(&d, "TUBE-25-55  "));
    type_in(&mut d, " zz");
    let none = by().label("No matching part");
    assert!(d.h.query_all(none).next().is_some());
    d.h.key_press(egui::Key::Escape);
    d.settle();
    d.press("Change item…");
    assert!(has(&d, "TUBE-25-40  "), "[change item] {:?}", d.labels());
    type_in(&mut d, "40");
    d.press_where("the tube of 40 mm", |l| l.starts_with("TUBE-25-40  "));
    let m = d.app().c.d.doc.truth_ref().mechanics[0].clone();
    assert_eq!(crate::combo::MechExt::item(&m), "TUBE-25-40");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 機構部品の寸法（右の設定）: 寸法を開く → カタログから外す → 穴の z1 を変える → 部品の寸法が変わり、
/// 系を誤りなく組み直す。部品の長さより短くすると残りは閉じた壁になり、光が通らない理由が欄に出る。Ctrl+Z で品に戻る
#[test]
fn flow_mech_dims() {
    let mut d = Drive::new(
        "mechanical dimensions",
        open("examples/projects/P19_tube_cage.json"),
    );
    d.pick_first_part();
    let m0 = |d: &Drive| d.app().c.d.doc.truth_ref().mechanics[0].clone();
    assert!(m0(&d).source.is_some());
    let r = d.nth_rect("Dimensions", 0);
    d.click_at(r.center());
    d.press("Detach from catalog");
    let m = m0(&d);
    assert!(
        m.source.is_none() && m.mech.is_some(),
        "[mechanical dimensions] not detached: {m:?}"
    );
    let gen = d.app().c.d.sys_gen;
    d.type_into("z1", 0, "31");
    let m = m0(&d);
    assert_eq!(
        m.mech.as_ref().map(|x| x.bores[0].z1),
        Some(31.0),
        "[mechanical dimensions] {m:?}"
    );
    assert!(
        d.app().c.d.sys_gen > gen,
        "[mechanical dimensions] the system was not rebuilt"
    );
    assert_eq!(
        d.app().test_state()["status_error"],
        false,
        "{}",
        d.app().test_state()
    );
    let wall = "⚠ No bore from z 12 to 30 mm: a closed wall that blocks the light";
    let says = |d: &Drive| d.h.query_all(by().label(wall)).next().is_some();
    assert!(!says(&d));
    d.type_into("z1", 0, "12");
    assert!(says(&d), "[mechanical dimensions] {:?}", d.labels());
    for _ in 0..3 {
        d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        d.settle();
    }
    assert!(
        m0(&d).source.is_some(),
        "[mechanical dimensions] undo did not bring the catalog item back: {:?}",
        m0(&d)
    );
}

/// 座は後ろの面（止め輪で奥の縁に押し当てる部品）: 寸法を開く → カタログから外す → 保持を入れる → 「座は後ろの面」を
/// 入れると部品の寸法の `holds.seat_back` が立ち、系を誤りなく組み直す
#[test]
fn flow_mech_seat_back() {
    let mut d = Drive::new(
        "mechanical seat back",
        open("examples/projects/P19_tube_cage.json"),
    );
    d.pick_first_part();
    let r = d.nth_rect("Dimensions", 0);
    d.click_at(r.center());
    d.press("Detach from catalog");
    let hold = |d: &Drive| {
        d.app().c.d.doc.truth_ref().mechanics[0]
            .mech
            .as_ref()
            .and_then(|m| m.holds)
    };
    if hold(&d).is_none() {
        d.press("Holds an element");
    }
    assert!(
        hold(&d).is_some_and(|h| !h.seat_back),
        "[mechanical seat back] {:?}",
        hold(&d)
    );
    let gen = d.app().c.d.sys_gen;
    d.press("Seat takes the back");
    assert!(
        hold(&d).is_some_and(|h| h.seat_back),
        "[mechanical seat back] not set: {:?}",
        hold(&d)
    );
    assert!(
        d.app().c.d.sys_gen > gen,
        "[mechanical seat back] the system was not rebuilt"
    );
    assert_eq!(
        d.app().test_state()["status_error"],
        false,
        "{}",
        d.app().test_state()
    );
}

/// 座が未確認の部品: 寸法で座を自分で決めると `holds.seat_kind` が消える
#[test]
fn flow_mech_seat_kind() {
    let dir = std::env::temp_dir().join(format!("lb-flow-mech-seat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let text = std::fs::read_to_string(root.join("projects/P19_tube_cage.json")).unwrap();
    let mut v: Value = serde_json::from_str(&text).unwrap();
    v["mechanics"] = json!([{"name": "tube", "holds": ["L1"], "seat": true, "mech": {
        "bores": [{"z0": 0, "z1": 20, "diameter": 25.6}, {"z0": 20, "z1": 30, "diameter": 23}],
        "length": 30, "outer_diameter": 30,
        "holds": {"diameter": 25.4, "seat_z": 20, "seat_kind": "unverified"}}}]);
    let file = dir.join("seat.json");
    std::fs::write(&file, v.to_string()).unwrap();
    let mut d = Drive::new("unverified seat", open(&file.display().to_string()));
    d.pick_first_part();
    let r = d.nth_rect("Dimensions", 0);
    d.click_at(r.center());
    let hold = |d: &Drive| {
        d.app().c.d.doc.truth_ref().mechanics[0]
            .mech
            .as_ref()
            .and_then(|m| m.holds)
            .expect("a holder")
    };
    assert!(!hold(&d).seat_kind.is_fixed() && !hold(&d).seat_back);
    d.press("Seat takes the back");
    assert!(
        hold(&d).seat_back && hold(&d).seat_kind.is_fixed(),
        "[unverified seat] {:?}",
        hold(&d)
    );
}

/// 保持する要素は並びで持つ: 2 つ保持する部品の欄に両方と、無くなった要素（⚠）が出て、1 つを足す・外すとほかは残る
#[test]
fn flow_mech_holds_several() {
    let dir = std::env::temp_dir().join(format!("lb-flow-mech-holds-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let text = std::fs::read_to_string(root.join("projects/P19_tube_cage.json")).unwrap();
    let mut v: Value = serde_json::from_str(&text).unwrap();
    for m in v["mechanics"].as_array_mut().unwrap() {
        m["source"]["user"]["path"] = json!(root.join("lenses/LBP/parts.json"));
    }
    v["mechanics"][0]["holds"] = json!(["L1", "gone"]);
    let file = dir.join("holds.json");
    std::fs::write(&file, v.to_string()).unwrap();
    let mut d = Drive::new("held elements", open(&file.display().to_string()));
    d.pick_first_part();
    d.go_to(crate::layout::Area::Settings);
    let holds = |d: &Drive| d.app().c.d.doc.truth_ref().mechanics[0].holds.clone();
    let shown = |d: &Drive| {
        let n = d.h.get_by_label("Holds");
        n.accesskit_node().value().unwrap_or_default()
    };
    assert_eq!(shown(&d), "L1, ⚠ gone");
    let r = d.nth_rect("Holds", 0);
    d.click_at(r.center());
    // 開いたまま続けて選ぶ
    d.press_role("stop", egui::accesskit::Role::CheckBox);
    assert_eq!(holds(&d), ["L1", "gone", "stop"], "[held elements] add");
    d.press_role("⚠ gone", egui::accesskit::Role::CheckBox);
    assert_eq!(holds(&d), ["L1", "stop"], "[held elements] remove");
    assert_eq!(shown(&d), "L1, stop");
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    d.settle();
    assert_eq!(holds(&d), ["L1", "gone", "stop"], "[held elements] undo");
    let _ = std::fs::remove_dir_all(dir);
}

/// 機構部品を品として保存: 寸法を開く → 「製品として保存…」→ 窓は機構部品の形（種類は品の種類）→ カタログの
/// ファイルを打って保存 → ファイルに品の寸法と種類が入る
#[test]
fn flow_mech_save_as_item() {
    let mut d = Drive::new(
        "mechanical part item",
        open("examples/projects/P19_tube_cage.json"),
    );
    d.pick_first_part();
    let r = d.nth_rect("Dimensions", 0);
    d.click_at(r.center());
    d.press("Save as a catalog item…");
    d.expect("Save to a user catalog", "the save window did not open");
    let name = d.app().c.d.doc.truth_ref().mechanics[0].name.clone();
    assert_eq!(
        d.app().c.p.cat_save.draft.mech.as_deref(),
        Some(name.as_str()),
        "[mechanical part item] the window is not for the part"
    );
    let dir = std::env::temp_dir().join(format!("lb-flow-mech-item-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cat = dir.join("mine.json");
    d.type_into("Catalog", 0, &cat.display().to_string());
    d.press("💾 Save");
    d.settle();
    let m = d.app().c.d.doc.truth_ref().mechanics[0].clone();
    let want = crate::combo::MechExt::lookup(&m).unwrap();
    let back = lensbench_project::UserCatalog::load(&cat).unwrap_or_else(|e| {
        panic!(
            "[mechanical part item] not saved: {e}; {}",
            d.app().test_state()
        )
    });
    let it = &back.items[&m.name];
    assert_eq!(it.mech(), want.mech(), "[mechanical part item]");
    assert_eq!(it.kind, want.kind, "[mechanical part item]");
    std::fs::remove_dir_all(&dir).ok();
}
