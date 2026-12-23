//! 注意の一覧（表のエリアのタブ「注意」と、下の行の印）

use super::*;
use lensbench_docedit::selection::Pick;

/// 下の行の印
const MARK: &str = "Show the notices";

impl Drive {
    /// 一覧の行の名前（「Error: 種類: 文」「Notice: 種類: 文」）
    fn rows(&mut self) -> Vec<String> {
        self.go_to(crate::layout::Area::Table);
        let row = |l: &str| l.starts_with("Error: ") || l.starts_with("Notice: ");
        let q = by().predicate(move |n| n.label().is_some_and(|l| row(&l)));
        let all = self.h.query_all(q);
        all.filter_map(|n| n.accesskit_node().label()).collect()
    }

    /// 頭が head の行を押す
    fn press_notice(&mut self, head: &'static str) {
        self.press_where(head, move |l| l.starts_with(head));
    }
}

/// 公称の波長だけの光源・QE の無いカメラのプロジェクト（ファイルに書いて開く）
fn devices(dir: &std::path::Path) -> Args {
    let v = json!({
        "wavelengths": [{"um": 0.6328}],
        "aperture": {"type": "na", "value": 0.05},
        "fields": {"type": "object_height", "points": [[0, 0]]},
        "object_distance": 50,
        "glass_catalogs": ["SCHOTT"],
        "sources": [{"id": "src", "power_w": 0.001, "catalog": {"vendor": "LB", "part": "LD-785-NOM"}}],
        "blocks": [
            {"type": "stop", "semi": 10},
            {"type": "air", "t": 5},
            {"type": "surfaces", "id": "L", "surfaces": [{"action": {"paraxial": {"f": 25}}}]},
            {"type": "air", "t": 50},
            {"type": "camera", "id": "cam",
             "sensor": {"catalog": {"vendor": "LB", "part": "CAM-2C-NOQE"}}}
        ]
    });
    std::fs::create_dir_all(dir).unwrap();
    let f = dir.join("devices.json");
    std::fs::write(&f, v.to_string()).unwrap();
    let r = root();
    Args {
        open: Some(f),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        lens_dirs: vec![r.join("examples/lenses/LBD").display().to_string()],
        ..Args::default()
    }
}

/// 光源とカメラの注意が下の行の印に出る → 印を押すと一覧が開く → 行を押すと光源・検出器の設定が右に出る →
/// 計算できないカードは誤りの行で先頭に出て、押すとそのカードを選ぶ → 光源を値で書き直すと行が消え、元に戻すと戻る
#[test]
fn flow_notices_list() {
    let dir = std::env::temp_dir().join(format!("lb_notices_{}", std::process::id()));
    let mut d = Drive::new("notices", devices(&dir));
    d.press(MARK);
    let rows = d.rows();
    let src = "Notice: Light source: source src";
    let cam = "Notice: Detector: detector cam";
    assert!(rows.iter().any(|r| r.starts_with(src)), "{rows:?}");
    assert!(rows.iter().any(|r| r.starts_with(cam)), "{rows:?}");
    d.press_notice(src);
    assert_eq!(*d.app().c.d.p.sel.pick(), Pick::Source("src".into()));
    d.press_notice(cam);
    assert!(d.app().c.d.p.sel.is_empty(), "the system detector");
    // 部品の無い系の機構のケラレは計算できない
    let card = Kind::Analysis(AnaCfg::new("mech-check"));
    d.h.state_mut().c.msgs.push(Msg::Add(card));
    d.settle_rest();
    d.press_role("Notices", egui::accesskit::Role::Tab);
    let rows = d.rows();
    assert!(rows[0].starts_with("Error: Analysis: "), "{rows:?}");
    d.press_notice("Error: Analysis: ");
    let id = d.card_id("mech-check");
    assert_eq!(d.app().c.d.p.sel.card(), Some(id));
    // ほかの場へ移ると、しまったカードの誤りは一覧にも最後の操作にも残らない。戻るとまた出る
    d.space_key(egui::Key::Num2);
    d.settle_rest();
    let rows = d.rows();
    assert!(!rows.iter().any(|r| r.starts_with("Error: ")), "{rows:?}");
    d.space_key(egui::Key::Num1);
    d.settle_rest();
    assert!(d.rows()[0].starts_with("Error: Analysis: "));
    // 光源を値に
    let t0 = d.app().c.d.doc.truth_ref().clone();
    let mut t1 = serde_json::to_value(&t0).unwrap();
    t1["sources"] = json!([{"id": "src", "power_w": 0.001,
        "spectrum": {"gaussian": {"center_um": 0.84, "fwhm_um": 0.03}}}]);
    let t1: lensbench_project::Project = serde_json::from_value(t1).unwrap();
    let ops = lensbench_project::doc_ops::diff(&t0, &t1).unwrap();
    d.h.state_mut().c.apply_doc_ops(&ops).unwrap();
    d.settle_rest();
    let rows = d.rows();
    assert!(!rows.iter().any(|r| r.starts_with(src)), "{rows:?}");
    assert!(rows.iter().any(|r| r.starts_with(cam)), "{rows:?}");
    d.h.state_mut().c.msgs.push(Msg::Undo(true, 1));
    d.settle_rest();
    let rows = d.rows();
    assert!(rows.iter().any(|r| r.starts_with(src)), "{rows:?}");
    std::fs::remove_dir_all(&dir).ok();
}

/// 機構部品の当たりは誤りの行で、押すとその部品の設定が出る
#[test]
fn flow_notices_of_mechanics() {
    let mut d = Drive::quiet("notices mech", open("examples/projects/P19_tube_cage.json"));
    let t0 = d.app().c.d.doc.truth_ref().clone();
    // 筒より太い玉は筒の壁に当たる
    let mut t1 = serde_json::to_value(&t0).unwrap();
    for s in t1["blocks"][2]["source"]["surfaces"]
        .as_array_mut()
        .unwrap()
    {
        s["semi"] = json!(20.0);
    }
    let t1: lensbench_project::Project = serde_json::from_value(t1).unwrap();
    let ops = lensbench_project::doc_ops::diff(&t0, &t1).unwrap();
    d.h.state_mut().c.apply_doc_ops(&ops).unwrap();
    d.settle_rest();
    d.press(MARK);
    let rows = d.rows();
    // 誤りが先
    assert!(rows[0].starts_with("Error: Mechanics: "), "{rows:?}");
    d.press_notice("Error: Mechanics: ");
    assert_eq!(d.app().c.d.p.sel.shown_mech(), Some("tube"));
}

/// カタログに無いガラスをモデルガラスで代用して開くと一覧に出て、別のファイルを開くと消える
#[test]
fn flow_notices_of_model_glass() {
    let dir = std::env::temp_dir().join(format!("lb_notices_glass_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let r = root();
    let z = r.join("examples/lenses/LB/PCX-100.zmx");
    let t = lensbench_core::glass::decode_text(&std::fs::read(&z).unwrap());
    let f = dir.join("odd.zmx");
    std::fs::write(&f, t.replace("GLAS N-BK7", "GLAS NOGLASS9")).unwrap();
    let mut a = open("examples/lenses/LB/PCX-100.zmx");
    a.open = Some(f);
    let mut d = Drive::new("notices glass", a);
    d.press("Open with model glasses (nd, νd)");
    d.press(MARK);
    let said = |d: &Drive| {
        d.texts()
            .iter()
            .any(|t| t.contains("NOGLASS9, which is not"))
    };
    assert!(said(&d), "{:?}", d.texts());
    d.h.state_mut().c.open_doc_unlisted(&z);
    d.settle();
    assert!(!said(&d), "{:?}", d.texts());
    std::fs::remove_dir_all(&dir).ok();
}

/// 「新規」で前の文書の注意が消え、元に戻すと集め直す
#[test]
fn flow_notices_go_with_the_document() {
    let dir = std::env::temp_dir().join(format!("lb_notices_new_{}", std::process::id()));
    let mut d = Drive::new("notices new", devices(&dir));
    d.press(MARK);
    let before = d.rows();
    assert_eq!(before.len(), 2, "{before:?}");
    d.h.state_mut().c.new_system();
    d.settle_rest();
    assert!(d.rows().is_empty(), "{:?}", d.rows());
    let marks =
        d.h.query_all(by().predicate(|n| n.label().as_deref() == Some(MARK)));
    assert_eq!(marks.count(), 0);
    d.h.state_mut().c.msgs.push(Msg::Undo(true, 1));
    d.settle_rest();
    assert_eq!(d.rows(), before);
    std::fs::remove_dir_all(&dir).ok();
}

/// 同梱のカタログのガラスの行も「新規」で消え、元に戻すと戻る
#[test]
fn flow_notices_of_builtin_glass() {
    let mut a = open("examples/projects/P5_triplet_blocks.json");
    a.glass_dirs.clear();
    let mut d = Drive::quiet("notices builtin", a);
    d.settle_rest();
    d.press_role("Notices", egui::accesskit::Role::Tab);
    let said = |d: &Drive| {
        // 一覧の行（頭が印。下の行の知らせと分ける）
        let row = |t: &String| t.starts_with('●') && t.contains("came from the built-in catalog");
        d.texts().iter().any(row)
    };
    assert!(said(&d), "{:?}", d.texts());
    d.h.state_mut().c.new_system();
    d.settle_rest();
    assert!(!said(&d), "{:?}", d.texts());
    d.h.state_mut().c.msgs.push(Msg::Undo(true, 1));
    d.settle_rest();
    assert!(said(&d), "{:?}", d.texts());
}

/// 光軸を折る部品の出る側（展開した部品で、文書には無い）の当たりとケラレの行は、文書の部品を選ぶ
#[test]
fn flow_notices_of_a_folding_part() {
    let dir = std::env::temp_dir().join(format!("lb_notices_fold_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("fold.json");
    // 出る側の穴（直径 6）は、光束（直径 10）より細く、玉 L の縁に当たる
    let v = json!({
        "wavelengths": [{"um": 0.5876}],
        "aperture": {"type": "epd", "value": 10},
        "fields": {"points": [[0, 0]]},
        "blocks": [
            {"type": "stop", "id": "stop"},
            {"type": "air", "t": 20},
            {"type": "mirror", "id": "M1", "fold": [45, 0], "surface": {"semi": 12.7}},
            {"type": "air", "t": 9},
            {"type": "lens", "id": "L", "source": {"surfaces": [
                {"radius": 50, "t": 2, "medium": "N-BK7", "semi": 9}, {"radius": -50, "semi": 9}]}},
            {"type": "air", "t": 30}
        ],
        "mechanics": [{"name": "H", "holds": ["M1"], "seat": true, "mech": {
            "bores": [{"z0": 0, "z1": 3, "diameter": 12}], "length": 15, "outer_diameter": 30,
            "outline": "square", "holds": {"diameter": 25.4},
            "fold": {"z": 10, "angle": 90, "exit": {"bores": [{"z0": 7, "z1": 12, "diameter": 6}]}}}}]
    });
    std::fs::write(&f, v.to_string()).unwrap();
    let mut a = open("examples/projects/P5_triplet_blocks.json");
    a.open = Some(f);
    let mut d = Drive::quiet("notices fold", a);
    let card = Kind::Analysis(AnaCfg::new("mech-check"));
    d.h.state_mut().c.msgs.push(Msg::Add(card));
    d.settle_rest();
    d.press_role("Notices", egui::accesskit::Role::Tab);
    for head in ["Error: Mechanics: ", "Notice: Vignetting: "] {
        d.h.state_mut().c.msgs.push(Msg::Pick(Pick::None));
        d.settle();
        let rows = d.rows();
        let exit = move |l: &str| l.starts_with(head) && l.contains("H exit");
        assert!(rows.iter().any(|r| exit(r)), "{rows:?}");
        d.press_where(head, exit);
        assert_eq!(d.app().c.d.p.sel.shown_mech(), Some("H"), "{head}");
    }
    std::fs::remove_dir_all(&dir).ok();
}
