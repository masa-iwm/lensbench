//! 途中の面での評価: 条件の帯の「像面の位置」で面を選ぶと、従う解析の値とレイアウトの印が変わり、留めたカードは残る

use super::*;
use crate::layout::Conds;
use serde_json::json;

impl Drive {
    /// 条件の帯で、面の名前（`L1:1` など。文書で最後の空気の側の面なら `last`）を選ぶ
    fn pick_plane(&mut self, k: usize) -> String {
        let faces = self.app().c.image_faces();
        let (name, text) = faces[k].clone();
        self.press("Image plane");
        self.press(&text);
        name
    }

    fn shut_popup(&mut self) {
        self.h.key_press(egui::Key::Escape);
        self.settle_rest();
    }

    /// 図に描いた、途中の面での評価の像面の数
    fn planes(&self) -> usize {
        let fig = self.app().c.d.layout_data.as_ref().expect("the figure");
        fig.data
            .plates
            .iter()
            .filter(|p| p.0 == "evaluation")
            .count()
    }

    fn image_at_of(&self, cmd: &str) -> Value {
        // 閉じたカードの結果が残っていることがあるので、今のカードの番号で引く
        let r = &self.app().c.d.results[&self.card_id(cmd)];
        assert_eq!((r.cmd.as_str(), &r.error), (cmd, &None), "[{}]", self.flow);
        r.params["image_at"].clone()
    }

    fn pin_of(&self, cmd: &str) -> Option<Conds> {
        let c = &self.app().c;
        let mut tabs = c.d.lay.areas.tabs();
        tabs.find_map(|p| match &p.kind {
            Kind::Analysis(a) if a.cmd == cmd => Some(a.pin.clone()),
            _ => None,
        })?
    }
}

/// 面と距離を選ぶ → スポットはその面での値になり、図に位置が出て、システム全体の解析には印が付く → スポットを留める →
/// 帯を像面に戻しても、留めたスポットは途中の面のまま。文書は変わらず、帯の選びは作業の保存に入らない
#[test]
fn flow_image_plane() {
    let mut d = Drive::quiet("image plane", open("tests/refs/A0/system.zmx"));
    d.add_analysis("Spot");
    d.add_analysis("Cardinal points");
    d.settle_rest();
    let doc = d.h.state_mut().c.d.doc.project_file();
    assert_eq!((d.image_at_of("spot"), d.planes()), (Value::Null, 0));
    assert!(!d.says("Whole system"));
    let k = d.app().c.image_faces().len() - 1;
    let name = d.pick_plane(k);
    d.settle_rest();
    assert_eq!(d.image_at_of("spot")["surface"], json!(name));
    // 続けて同じ欄で距離を書く
    d.type_into("Distance to the image plane", 0, "2.5");
    d.shut_popup();
    assert_eq!(
        d.image_at_of("spot"),
        json!({"surface": name, "offset": 2.5})
    );
    assert_eq!(d.image_at_of("cardinal"), Value::Null);
    assert_eq!(d.planes(), 1);
    assert!(d.says("Whole system"), "the cardinal points don't follow");
    // 留めて、帯を像面に戻す
    d.press_near("More actions", "Spot");
    d.press_role(
        "Pin the field, wavelength and image plane",
        egui::accesskit::Role::CheckBox,
    );
    d.settle_rest();
    let pin = d.pin_of("spot").expect("[image plane] not pinned");
    assert_eq!(pin.image, d.app().c.d.ses.conds.image);
    assert!(pin.image.is_some());
    let ses = d.app().c.doc_session();
    assert_eq!(ses.conds.image, None);
    d.press("Image plane");
    d.press("Image surface");
    d.shut_popup();
    assert_eq!(d.app().c.d.ses.conds.image, None);
    assert_eq!(
        d.image_at_of("spot"),
        json!({"surface": name, "offset": 2.5})
    );
    assert_eq!(d.planes(), 0);
    assert!(!d.says("Whole system"));
    assert_eq!(d.h.state_mut().c.d.doc.project_file(), doc);
}

/// 帯で途中の面を選んだまま、同じタブに別のファイルを開くと、像面に戻る（同じ名前の別の面で計算しない）
#[test]
fn flow_another_file_starts_at_its_image() {
    let mut d = Drive::quiet("image plane, next file", open("tests/refs/A0/system.zmx"));
    d.pick_plane(1);
    d.shut_popup();
    assert_eq!(d.planes(), 1);
    let p5 = root().join("examples/projects/P5_triplet_blocks.json");
    crate::files::answer_next(Some(p5));
    d.menu(&["File", "Open in this tab…"]);
    d.settle_rest();
    assert_eq!(d.app().c.d.ses.conds.image, None);
    assert_eq!(d.planes(), 0);
}

/// 平行光の所に像面を置く → 結果の注意から「アフォーカルで評価」を押す → 帯の設定がアフォーカルになり、注意が消える
#[test]
fn flow_afocal_from_the_notice() {
    let mut d = Drive::quiet(
        "afocal notice",
        open("examples/projects/P20_mach_zehnder.json"),
    );
    d.add_analysis("Spot");
    d.settle_rest();
    d.pick_plane(0);
    d.shut_popup();
    assert_eq!(d.image_at_of("spot").get("afocal"), None);
    d.press_where("the notices", |l| l.starts_with("Notices of the result"));
    d.press("Evaluate as afocal");
    d.settle_rest();
    let at = d.app().c.d.ses.conds.image.clone().unwrap();
    assert_eq!(at.afocal, Some(true));
    assert_eq!(d.image_at_of("spot")["afocal"], json!(true));
    let v = &d.app().c.d.results[&d.card_id("spot")].value;
    let v = v.as_ref().unwrap().to_string();
    assert!(
        !v.contains(lensbench_core::system::NEARLY_COLLIMATED),
        "{v}"
    );
}

/// 像高で視野を決めたシステムでは、途中の面を選ぶと、書いてある視野の単位の大きさが使えないことを設定の欄の上に出す。
/// 角度で決めたシステムでは使えるので、出さない
#[test]
fn flow_field_sizes_at_an_intermediate_surface() {
    for (file, by_image) in [("A0", false), ("A4", true)] {
        let mut d = Drive::quiet(
            "field sizes",
            open(&format!("tests/refs/{file}/system.zmx")),
        );
        let at = json!({"surface": d.app().c.image_faces()[0].0, "offset": 1.0});
        let mut cfg = AnaCfg::new("rms-map");
        cfg.args.insert("width_x".into(), "2".into());
        cfg.args_open = true;
        cfg.pin = Some(Conds {
            image: Some(serde_json::from_value(at).unwrap()),
            ..Conds::default()
        });
        let msg = crate::app::Msg::Add(Kind::Analysis(cfg));
        d.h.state_mut().c.msgs.push(msg);
        d.settle_rest();
        d.press(&crate::layout::analysis_label("rms-map"));
        d.go_to(crate::layout::Area::Settings);
        let said = "can't be used at an intermediate surface";
        let said = d.h.query_all_by_label_contains(said).count() > 0;
        assert_eq!(said, by_image, "{file}");
        // 欄の知らせと、計算の側の断りが合っている
        let r = &d.app().c.d.results[&d.card_id("rms-map")];
        let refused = (r.error.as_ref()).is_some_and(|e| e.contains("field units"));
        assert_eq!(refused, by_image, "{file}: {:?}", r.error);
    }
}

/// 視野の種類を状態が自分で持つときは、選んでいる状態の種類で、使えない大きさを知らせる
#[test]
fn flow_field_sizes_follow_the_field_kind_of_the_state() {
    let text =
        std::fs::read_to_string(root().join("examples/projects/P5_triplet_blocks.json")).unwrap();
    // 部品のファイルは元のプロジェクトのフォルダから
    let refs = root()
        .join("tests/refs")
        .to_string_lossy()
        .replace('\\', "/");
    let text = text.replace("../../tests/refs", &refs);
    let mut p: Value = serde_json::from_str(&text).unwrap();
    p["fields"] = json!({"type": "angle", "points": [[0, 0], [0, 10]]});
    p["states"] = json!([{
        "name": "by image",
        "system": {"fields": {"type": "paraxial_image_height", "points": [[0, 0], [0, 10]]}},
    }]);
    let file = std::env::temp_dir().join(format!("lb_image_sizes_{}.json", std::process::id()));
    std::fs::write(&file, p.to_string()).unwrap();
    let mut d = Drive::quiet("field sizes by state", open(file.to_str().unwrap()));
    std::fs::remove_file(&file).unwrap();
    let mut cfg = AnaCfg::new("rms-map");
    cfg.args.insert("width_x".into(), "2".into());
    cfg.args_open = true;
    d.h.state_mut()
        .c
        .msgs
        .push(crate::app::Msg::Add(Kind::Analysis(cfg)));
    d.settle_rest();
    d.pick_plane(1);
    d.shut_popup();
    d.press(&crate::layout::analysis_label("rms-map"));
    d.go_to(crate::layout::Area::Settings);
    for (state, by_image) in [("Base", false), ("by image", true), ("Base", false)] {
        if d.app().c.d.sys.info.as_ref().unwrap()["state"] != json!(state) {
            d.choose("State", 0, state);
        }
        d.settle_rest();
        let said = "can't be used at an intermediate surface";
        let said = d.h.query_all_by_label_contains(said).count() > 0;
        assert_eq!(said, by_image, "{state}");
        let r = &d.app().c.d.results[&d.card_id("rms-map")];
        let refused = (r.error.as_ref()).is_some_and(|e| e.contains("field units"));
        assert_eq!(refused, by_image, "{state}: {:?}", r.error);
    }
}

/// 前の計算を待つ間に帯を何度変えても、計算は溜まらず、最後の値で終わる（距離のドラッグ）
#[test]
fn flow_dragging_the_distance_does_not_pile_up() {
    let mut d = Drive::quiet("image plane drag", open("tests/refs/A0/system.zmx"));
    d.add_analysis("Spot");
    d.pick_plane(1);
    d.shut_popup();
    let id = d.card_id("spot");
    for k in 1..=20 {
        let mut c = d.app().c.d.ses.conds.clone();
        c.image.as_mut().unwrap().offset =
            lensbench_core::system::ImageOffset::Mm(f64::from(k) / 10.0);
        d.h.state_mut().set_conds(c);
        assert!(d.app().c.d.results[&id].inflight <= 1, "{k}");
    }
    d.settle_rest();
    assert_eq!(d.image_at_of("spot")["offset"], json!(2.0));
}
