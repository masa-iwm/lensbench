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

/// カタログに無いガラスをモデルガラスで代用して開くと一覧に出て、押すと使っている要素を選ぶ。保存して開き直しても出て、別の
/// ファイルを開くと消える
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
    d.settle_rest();
    let said = |d: &mut Drive| {
        let row = |r: &String| r.starts_with("Notice: Glass: ") && r.contains("NOGLASS9, which");
        d.rows().iter().any(row)
    };
    assert!(said(&mut d), "{:?}", d.rows());
    d.press_notice("Notice: Glass: ");
    let doc = d.app().c.d.doc.truth_ref().clone();
    assert_eq!(doc.glass_stand_ins.len(), 1);
    assert_eq!(doc.glass_stand_ins[0].glass, "NOGLASS9");
    assert!(d.app().c.d.p.sel.elem().is_some());
    let saved = dir.join("odd.json");
    crate::files::answer_next(Some(saved.clone()));
    d.menu(&["File", "Save As… (Ctrl+Shift+S)"]);
    d.settle_rest();
    d.h.state_mut().c.open_doc_unlisted(&z);
    d.settle_rest();
    assert!(!said(&mut d), "{:?}", d.rows());
    d.open_file(&saved);
    d.settle_rest();
    d.press(MARK);
    assert!(said(&mut d), "after reopening: {:?}", d.rows());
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

/// 注意の出る解析（標本の上限を小さくした回折 MTF）のカードには、題の行に件数の印だけが出る → 印を押すと全文が画面の中に
/// 出て写せる → 注意の一覧にもカードの名前と並び、押すとそのカードを選ぶ。下の行の印の数には入らない
#[test]
fn flow_card_notices() {
    const CARD_MARK: &str = "Notices of the result (1)";
    let mut d = Drive::quiet("card notices", open("tests/refs/A0/system.zmx"));
    let bottom = d.labels().iter().filter(|l| *l == MARK).count();
    let mut cfg = AnaCfg::new("mtf");
    cfg.args.insert("n_max".into(), "16".into());
    d.h.state_mut().c.msgs.push(Msg::Add(Kind::Analysis(cfg)));
    d.settle_rest();
    d.go_to(crate::layout::Area::Results);
    d.expect(CARD_MARK, "no mark on the card");
    let whole =
        |t: &String| t.contains("half the pupil sampling") && t.ends_with("sample it fully");
    let shown = |d: &Drive| d.texts().into_iter().chain(d.labels()).any(|t| whole(&t));
    assert!(!shown(&d), "[card notices] the text takes room in the card");
    d.press(CARD_MARK);
    assert!(shown(&d), "[card notices] {:?}", d.texts());
    let q = by().predicate(|n| {
        let t = n.value();
        t.is_some_and(|t| t.contains("half the pupil sampling"))
    });
    let r = d.h.query_all(q).filter_map(|n| rect_of(&n)).next().unwrap();
    let win = d.h.ctx.content_rect();
    assert!(win.contains_rect(r) && r.height() > 30.0, "{r:?} {win:?}");
    let copy = d.find("Copy the notices", None);
    d.h.hover_at(copy.center());
    d.h.run_steps(1);
    let mut copied = None;
    for pressed in [true, false] {
        d.h.event(egui::Event::PointerButton {
            pos: copy.center(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        d.h.step();
        for c in &d.h.output().platform_output.commands {
            if let egui::OutputCommand::CopyText(t) = c {
                copied = Some(t.clone());
            }
        }
    }
    assert!(copied.as_ref().is_some_and(whole), "{copied:?}");
    d.key(Key::Escape);
    assert!(!shown(&d), "[card notices] still open");
    // 図だけで渡る画像には、下に注意が付く。印刷にも全文
    let id = d.card_id("mtf");
    let ctx = d.h.ctx.clone();
    let notes = d.app().c.figure_notes(&ctx, id);
    assert!(notes.len() == 1 && whole(&notes[0]), "{notes:?}");
    let fig = d.app().c.fig_rects[&id];
    let screen = || {
        let size = win.size() * ctx.pixels_per_point();
        let size = [size.x.round() as usize, size.y.round() as usize];
        std::sync::Arc::new(egui::ColorImage::filled(size, Color32::RED))
    };
    let take = |d: &mut Drive| {
        for _ in 0..4 {
            image_util::put_screenshot(&ctx, screen());
            d.h.step();
            for c in &d.h.output().platform_output.commands {
                if let egui::OutputCommand::CopyImage(i) = c {
                    return i.clone();
                }
            }
        }
        panic!("[card notices] no image");
    };
    let tall = (fig.height() * ctx.pixels_per_point()) as usize + 20;
    // カードの「コピー」の画像は図を描き直した物なので、注意の分だけ低いカードの図より縦に長い
    d.h.state_mut().c.ask_card_shot(&ctx, id, true, "mtf");
    let whole = take(&mut d);
    let [w, h] = whole.resolution();
    assert!(
        w >= 1600 && h * fig.width() as usize > w * fig.height() as usize,
        "{w} × {h}"
    );
    d.h.state_mut().c.shot = Some((id, true, "mtf".into()));
    let got = take(&mut d);
    // 写しは赤一色なので、下の端が赤くなければ文が付いている
    let noted = |i: &egui::ColorImage| i.pixels().last() != Some(&Color32::RED);
    assert!(got.resolution()[1] > tall && noted(&got), "{fig:?}");
    // 図の右クリックの「画像をコピー」も同じ
    d.h.hover_at(fig.center());
    d.h.step();
    for pressed in [true, false] {
        d.h.event(egui::Event::PointerButton {
            pos: fig.center(),
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        d.h.step();
    }
    d.settle();
    d.press("Copy image");
    let of_menu = take(&mut d);
    assert!(noted(&of_menu), "[card notices] no notice on the image");
    let now = d.labels().iter().filter(|l| *l == MARK).count();
    assert_eq!(now, bottom, "the mark of the document changed");
    d.h.state_mut().c.msgs.push(Msg::FocusKind(Kind::Notices));
    d.settle();
    let row = "Notice: Analysis: Diffraction MTF: ";
    assert_eq!(d.rows().iter().filter(|r| r.starts_with(row)).count(), 1);
    d.press_notice(row);
    assert_eq!(d.app().c.d.p.sel.card(), Some(d.card_id("mtf")));
}

/// ZPL マクロのソルブが途中で止まると、打ち換えたときも、保存して開き直したときも、状態の行と注意の一覧に、どのソルブが
/// なぜ止まったかが出る（直す前は値が 0 になるだけだった）。直せば消える
#[test]
fn flow_a_macro_solve_that_stops_is_told() {
    let dir = std::env::temp_dir().join(format!("lb_notices_macro_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let macros = |source: &str| json!([{"name": "BAD", "source": source}]);
    let v = json!({
        "wavelengths": [{"um": 0.6328}], "glass_catalogs": ["SCHOTT"],
        "aperture": {"type": "epd", "value": 5},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "macros": macros("SOLVERETURN 0.001\n"),
        "blocks": [
            {"type": "lens", "id": "L1", "stop": 0, "source": {"surfaces": [
                {"radius": 50, "t": 3, "medium": "N-BK7", "semi": 5}, {"radius": -40, "semi": 5}]},
             "surface_ops": [{"op": "add_solve", "surface": 1, "kind": "macro_curv", "param": 0}]},
            {"type": "air", "t": 40}]
    });
    let f = dir.join("macro.json");
    std::fs::write(&f, v.to_string()).unwrap();
    let mut d = Drive::new("macro stops", open(&f.display().to_string()));
    let row = "Error: ZPL macros: ";
    let told = |d: &mut Drive| {
        let one = |t: &str| t.contains("BAD of surface") && t.contains("stopped with an error");
        let rows: Vec<_> = (d.rows().into_iter())
            .filter(|r| r.starts_with(row))
            .collect();
        let st = &d.app().c.d.status;
        assert_eq!(rows.len(), usize::from(st.error), "{rows:?} {}", st.text);
        rows.len() == 1 && one(&rows[0]) && one(&st.text)
    };
    let set = |d: &mut Drive, source: &str| {
        let t0 = d.app().c.d.doc.truth_ref().clone();
        let mut t1 = t0.clone();
        t1.macros = serde_json::from_value(macros(source)).unwrap();
        let ops = lensbench_project::doc_ops::diff(&t0, &t1).unwrap();
        d.h.state_mut().c.apply_doc_ops(&ops).unwrap();
        d.settle_rest();
    };
    d.settle_rest();
    assert!(!told(&mut d));
    set(&mut d, "x = nosuchvar\nSOLVERETURN 1\n");
    d.press(MARK);
    d.settle_rest();
    assert!(told(&mut d), "typed: {:?}", d.rows());
    // 状態の行に出した分は、最後の操作の誤りとしては並ばない
    let errors = d.rows().iter().filter(|r| r.starts_with("Error: ")).count();
    assert_eq!(errors, 1, "{:?}", d.rows());
    d.press_notice(row);
    assert!(d.app().c.d.p.sel.elem().is_some());
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    d.settle_rest();
    set(&mut d, "SOLVERETURN 0.001\n");
    assert!(!d.rows().iter().any(|r| r.starts_with(row)));
    drop(d);
    let mut d = Drive::new("macro stops, reopened", open(&f.display().to_string()));
    d.settle_rest();
    d.press(MARK);
    assert!(told(&mut d), "opened: {:?}", d.rows());
    drop(d);
    std::fs::remove_dir_all(&dir).ok();
}

/// ブラウザに残せていないファイルの誤りは、下の行がほかの知らせに替わっても一覧と印に残り、残せたら消える
#[test]
fn flow_files_not_kept_stay_in_the_notices() {
    let mut d = Drive::new("files not kept", open("tests/refs/A0/system.zmx"));
    d.settle_rest();
    let text = "Could not keep 1 file(s)";
    let c = &mut d.h.state_mut().c;
    c.kept_troubles = vec![text.into()];
    c.fail(text);
    d.settle_rest();
    d.press(MARK);
    // 指す物の無い行は、押せない字
    let rows = |d: &Drive| {
        let mut all = d.texts();
        all.retain(|t| t.contains("Files in the browser") || t.contains("Last operation"));
        all.len()
    };
    assert_eq!(rows(&d), 1, "listed once: {:?}", d.texts());
    d.h.state_mut().c.info("done");
    d.settle_rest();
    assert_eq!(rows(&d), 1, "{:?}", d.texts());
    d.h.state_mut().c.kept_troubles.clear();
    d.settle_rest();
    assert_eq!(rows(&d), 0, "{:?}", d.texts());
}

/// .zmx に書けなかった物は、下の行が次の知らせに変わっても「注意」に残り、文書を変えると消える
#[test]
fn flow_what_the_zmx_left_out_stays_in_the_notices() {
    let mut d = Drive::new(
        "zmx notes",
        open("examples/projects/P17_zoom_three_groups.json"),
    );
    let c = &mut d.h.state_mut().c;
    c.d.p.tol.set.insert("trials".into(), "3".into());
    let file = std::env::temp_dir().join(format!("lb-zmx-notes-{}.zmx", std::process::id()));
    c.call(
        Tag::Write,
        Call::Write {
            path: file.clone(),
            thermal: None,
            current_state: false,
        },
    );
    d.settle_rest();
    std::fs::remove_file(&file).unwrap();
    let notes = |d: &Drive| d.app().c.d.written.clone().unwrap().1;
    let wrote = notes(&d);
    assert!(!wrote.is_empty());
    d.h.state_mut().c.d.status = Default::default();
    d.h.state_mut().c.msgs.push(Msg::FocusKind(Kind::Notices));
    d.settle();
    let listed = |d: &Drive| d.texts().iter().any(|t| t.contains(&wrote[0]));
    assert!(listed(&d), "{:?}", d.texts());
    d.h.state_mut().c.set_param("d1.t".into(), 40.5);
    d.settle_rest();
    assert!(!listed(&d), "{:?}", d.texts());
}
