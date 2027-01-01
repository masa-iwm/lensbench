//! カタログのカメラ・光源を置く筋書き

use super::*;
use lensbench_docedit::selection::Pick;

/// カタログの一覧の行を押す（列が広く横にはみ出すので、行の左の端）
pub(super) fn pick_row(d: &mut Drive, name: &str) {
    let r = d.find(name, Some(egui::accesskit::Role::Row));
    // 上の 4 分の 1 を押す: 一覧の下の端で切れる行は、次の行が下半分に重なって並ぶ（品の数で行が下の端に来る）
    d.click_at(egui::pos2(r.left() + 30.0, r.top() + 0.25 * r.height()));
}

/// 系の最後のブロックと光源（文書の正）
fn last_and_sources(d: &mut Drive) -> (Value, Value) {
    let v = serde_json::to_value(d.h.state_mut().c.d.doc.truth()).unwrap_or_default();
    let last = v["blocks"]
        .as_array()
        .and_then(|b| b.last().cloned())
        .unwrap_or_default();
    (last, v["sources"].clone())
}

/// カタログのカメラと光源: 見本のカタログ（LBD）のカメラを選び「検出器のセンサにする」→ 最後に camera のブロックで、
/// センサはカタログの参照 → 系の設定でモードを選ぶ → 「値を写す」で品の値になり参照が外れる。光源の品を選び
/// 「光源に足す」→ プロジェクトの光源がカタログの参照で、パワーは品の最大と 1 mW の小さい方
#[test]
fn flow_catalog_camera_and_source() {
    let mut args = open("examples/projects/P6_states_focus_group.json");
    args.lens_dirs = vec![root().join("examples/lenses/LBD").display().to_string()];
    let mut d = Drive::new("catalog camera and source", args);
    d.settle();
    pick_row(&mut d, "LB CAM-5M-GE");
    d.press("📷 Use as the detector's sensor");
    let (b, _) = last_and_sources(&mut d);
    assert_eq!(b["type"], "camera", "[camera] {b}");
    assert_eq!(
        b["sensor"],
        json!({"catalog": {"vendor": "LB", "part": "CAM-5M-GE"}}),
        "[camera] {b}"
    );
    // 系の設定のパネルが前に来る。検出器の欄でモードを選ぶ
    d.press_where("Detector", |l| l.starts_with("Detector"));
    d.choose("Mode", 0, "8bit");
    let (b, _) = last_and_sources(&mut d);
    assert_eq!(b["sensor"]["mode"], "8bit", "[camera mode] {b}");
    d.press("Copy values");
    let (b, _) = last_and_sources(&mut d);
    assert!(b["sensor"].get("catalog").is_none(), "[copy values] {b}");
    assert_eq!(
        (&b["sensor"]["pixels"], &b["sensor"]["bits"]),
        (&json!([2448, 2048]), &json!(8)),
        "[copy values] {b}"
    );
    // 光源
    // 表は見える行だけを描くので、検索で絞る
    d.type_into("Part, vendor, glass", 0, "SLD");
    pick_row(&mut d, "LB SLD-840");
    d.press("💡 Add as a light source");
    let (_, s) = last_and_sources(&mut d);
    assert_eq!(
        s,
        json!([{"id": "S1", "catalog": {"vendor": "LB", "part": "SLD-840"}, "power_w": 0.001}]),
        "[source] {s}"
    );
}

/// レンズ交換式カメラを選ぶ: 種類をカメラにすると「絞り込み」にマウントとセンサの対角の欄が出る → マウントを選ぶと一覧が
/// そのカメラだけになる → センサにする → 種類をレンズに替えるとマウントの条件も外れる
#[test]
fn flow_cameras_by_mount() {
    let mut args = open("examples/projects/P6_states_focus_group.json");
    args.lens_dirs = vec![root().join("examples/lenses/LBD").display().to_string()];
    let mut d = Drive::new("cameras by mount", args);
    d.settle();
    let shown = |d: &mut Drive| -> Vec<String> {
        let l = &mut d.h.state_mut().c.browser.list;
        (l.lens_idx().iter())
            .map(|&i| l.lenses[i].part.clone())
            .collect()
    };
    d.press("Filters");
    assert!(!d.labels().iter().any(|l| l == "All mounts"));
    d.press("Camera");
    d.press("Fujifilm X");
    assert_eq!(shown(&mut d), ["CAM-24X-ILC"], "[mount]");
    d.key(egui::Key::Escape);
    pick_row(&mut d, "LB CAM-24X-ILC");
    d.press("📷 Use as the detector's sensor");
    let (b, _) = last_and_sources(&mut d);
    assert_eq!(
        b["sensor"]["catalog"]["part"], "CAM-24X-ILC",
        "[camera] {b}"
    );
    // 幅が狭いと、種類は選んでいる物の札 1 つにたたむ
    if !d.shown("Light source") {
        d.press_where("the kind", |l| l.starts_with("Camera") && l != "Camera");
    }
    d.press("Light source");
    assert_eq!(shown(&mut d).len(), 4, "[kind]");
}

/// 光量の通し計算の光源の欄: 「カタログの光源を足す」で SLD-840 → 光源はカタログの参照でスペクトル・出方は無く、
/// パワーは品の最大と 1 mW の小さい方 → 「値を写す」で品のスペクトル（表）・出方（ファイバー）が入り参照が外れる
#[test]
fn flow_power_budget_catalog_source() {
    use lensbench_project::light::{Emission, Spectrum};
    let mut args = open("examples/projects/P6_states_focus_group.json");
    args.lens_dirs = vec![root().join("examples/lenses/LBD").display().to_string()];
    let mut d = Drive::new("power budget catalog source", args);
    d.add_analysis("Power budget");
    // 欄が頼んだカタログの一覧が届くまで
    d.settle();
    std::thread::sleep(crate::app::timing::SETTLE);
    d.settle();
    d.choose("Add a catalog light source", 0, "LB SLD-840");
    let src = d.h.state_mut().c.d.doc.truth().sources;
    assert_eq!(src.len(), 1, "{src:?}");
    let s = &src[0];
    assert_eq!(
        (
            s.catalog
                .as_ref()
                .map(|r| (r.vendor.as_str(), r.part.as_str())),
            s.power_w,
            s.spectrum.is_none() && s.emission.is_none()
        ),
        (Some(("LB", "SLD-840")), Some(0.001), true),
        "[add] {s:?}"
    );
    d.press("Copy values");
    let src = d.h.state_mut().c.d.doc.truth().sources;
    let s = &src[0];
    assert!(s.catalog.is_none(), "[copy values] {s:?}");
    assert!(
        matches!(&s.spectrum, Some(Spectrum::Table(t)) if t.len() == 7),
        "[copy values] {s:?}"
    );
    assert!(
        matches!(&s.emission, Some(Emission::Fiber(f)) if f.mfd_um == Some(5.0)),
        "[copy values] {s:?}"
    );
    assert_eq!(s.power_w, Some(0.001), "[copy values] {s:?}");
}

/// 一覧に無い光源を参照しているとき「下の欄の値」を選んでも、参照は残って理由が出る（スペクトルを黙って消さない）
#[test]
fn flow_an_unlisted_catalog_source_keeps_its_reference() {
    let mut args = open("examples/projects/P6_states_focus_group.json");
    args.lens_dirs = vec![root().join("examples/lenses/LBD").display().to_string()];
    let mut d = Drive::new("unlisted catalog source", args);
    d.add_analysis("Power budget");
    d.settle();
    std::thread::sleep(crate::app::timing::SETTLE);
    d.settle();
    d.choose("Add a catalog light source", 0, "LB SLD-840");
    let mut src = d.h.state_mut().c.d.doc.truth().sources;
    if let Some(r) = src[0].catalog.as_mut() {
        r.part = "GONE".into();
    }
    let fields = serde_json::json!({ "sources": src });
    let fields = fields.as_object().unwrap().clone();
    d.h.state_mut().c.msgs.push(Msg::DocOps(vec![
        lensbench_project::doc_ops::DocOp::SetProject { fields, rows: None },
    ]));
    d.settle();
    // 解析の自動のやり直し（待ってから始まる）を終わらせてから選ぶ。後から届くと、下で見る下の行の理由を上書きする
    std::thread::sleep(crate::app::timing::SETTLE);
    d.settle();
    d.choose("Catalog light source", 0, "Values below");
    let now = d.h.state_mut().c.d.doc.truth().sources;
    assert_eq!(now, src, "[values below]");
    let said = d.h.state().test_state()["status"].to_string();
    assert!(said.contains("LB GONE"), "[values below] {said}");
}

/// 系の設定の「光源から」: カタログのカメラを検出器のセンサに、SLD-840 を光源にして、系の設定の波長の欄で数を 3 に
/// して押す → 文書の波長が 3 つ（光源の 790–890 nm の中）で、主波長は重みの最も大きい真ん中
#[test]
fn flow_waves_from_the_light_source() {
    let mut args = open("examples/projects/P6_states_focus_group.json");
    args.lens_dirs = vec![root().join("examples/lenses/LBD").display().to_string()];
    let mut d = Drive::new("waves from the light source", args);
    d.settle();
    pick_row(&mut d, "LB CAM-5M-GE");
    d.press("📷 Use as the detector's sensor");
    d.type_into("Part, vendor, glass", 0, "SLD");
    pick_row(&mut d, "LB SLD-840");
    d.press("💡 Add as a light source");
    // 足した光源を選んで右の設定に出すので、システムの設定に戻る
    d.expect("Source id", "the settings do not show the added source");
    d.press("Back to the system properties");
    d.type_into("Count", 0, "3");
    d.press("From the light source");
    // 返事が届いて欄に入り、文書に当たるまで
    for _ in 0..3 {
        d.settle();
        std::thread::sleep(crate::app::timing::SETTLE);
    }
    d.settle();
    let p = d.h.state_mut().c.d.doc.truth();
    let um: Vec<f64> = p.wavelengths.iter().map(|w| w.um).collect();
    assert_eq!(um.len(), 3, "[waves] {:?}", p.wavelengths);
    assert!(
        um.iter().all(|l| (0.79..0.89).contains(l)),
        "[waves] {um:?}"
    );
    assert_eq!(p.primary, 2, "[waves] {:?}", p.wavelengths);
}

/// 系の設定の「開口を光源から」: 見本 P27（物点のファイバー NA 0.1、開口 NA 0.05）で押す → 開口が NA 0.1、
/// アポダイゼーションが縁で 1/e² のガウス（G 1）。その種類と係数を欄で直せる
#[test]
fn flow_aperture_from_the_light_source() {
    let mut d = Drive::new(
        "aperture from the light source",
        open("examples/projects/P27_power_budget.json"),
    );
    d.menu(&["System", "Aperture and stop"]);
    d.press("Aperture from the light source");
    for _ in 0..3 {
        d.settle();
        std::thread::sleep(crate::app::timing::SETTLE);
    }
    d.settle();
    let p = serde_json::to_value(d.h.state_mut().c.d.doc.truth()).unwrap_or_default();
    assert_eq!(
        (&p["aperture"], &p["apodization"]),
        (
            &json!({"type": "na", "value": 0.1}),
            &json!({"gaussian": 1.0})
        ),
        "[aperture] {}",
        p["aperture"]
    );
    // 入った設定は欄に見えて、直せる。係数の欄はガウスのときだけ
    let apod = |d: &mut Drive| {
        serde_json::to_value(d.h.state_mut().c.d.doc.truth()).unwrap_or_default()["apodization"]
            .clone()
    };
    d.type_into("Apodization factor", 0, "2.5");
    assert_eq!(apod(&mut d), json!({"gaussian": 2.5}), "[factor]");
    d.choose("Apodization type", 0, "Cosine cubed");
    assert_eq!(apod(&mut d), "cosine_cubed", "[type]");
    assert!(!d.shown("Apodization factor"), "[factor is hidden]");
    // 倍率は合わせた印から戻る（保存して開き直しても、1 に戻らない）
    let op =
        json!({"op": "set_project", "fields": {"fitted": [{"fit": "aperture", "scale": 1.6}]}});
    d.h.state_mut()
        .c
        .apply_doc_ops(&[serde_json::from_value(op).unwrap()])
        .unwrap();
    d.settle();
    d.press("Aperture from the light source");
    d.settle_rest();
    let a = d.app().c.d.doc.truth_ref().aperture.value;
    assert!((a - 0.16).abs() < 1e-12, "[the factor of the mark] {a}");
}

/// 「光源から」「開口を光源から」の答えを待つ間に系を変えると、答えを入れずに知らせる（後の編集を消さない）。もう一度
/// 押すと、設定の窓を閉じていても、波長と合わせた印が一度に入る（1 回の「元に戻す」で両方戻る）
#[test]
fn flow_late_fit_is_refused_when_the_system_changed() {
    let mut d = Drive::quiet("late fit", open("examples/projects/P27_power_budget.json"));
    let truth = |d: &Drive| d.app().c.d.doc.truth_ref().clone();
    // 見本の光源はスペクトルを持たない
    let mut p = serde_json::to_value(truth(&d)).unwrap();
    p["sources"][0]["spectrum"] = json!({"gaussian": {"center_um": 0.84, "fwhm_um": 0.05}});
    let op = json!({"op": "set_project", "fields": {"sources": p["sources"]}});
    let c = &mut d.h.state_mut().c;
    c.apply_doc_ops(&[serde_json::from_value(op).unwrap()])
        .unwrap();
    d.settle();
    let _r = super::opening::Release;
    for button in ["From the light source", "Aperture from the light source"] {
        d.menu(&["System", "Aperture and stop"]);
        d.settle();
        // 答えが届く前に開口を変える
        let was = truth(&d);
        press_and_hold(&mut d, button);
        d.h.state_mut()
            .c
            .d
            .doc
            .edit_truth(|p| p.aperture.value *= 0.9);
        let edited = truth(&d);
        assert!(edited != was);
        super::opening::hold(crate::worker::Hold::Nothing);
        d.settle();
        assert!(truth(&d) == edited, "[{button}] the late answer went in");
        d.menu(&["System", "Aperture and stop"]);
        let said = |d: &Drive| {
            let told = by().predicate(|n| {
                n.value()
                    .is_some_and(|v| v == "⚠ The document has changed; try again")
            });
            d.h.query_all(told).next().is_some()
        };
        d.look_for(said);
        assert!(said(&d), "[{button}] {:?}", d.app().c.d.p.sys_tables.waves);
    }
    // 待つ間に設定の窓を閉じる
    let was = truth(&d);
    press_and_hold(&mut d, "From the light source");
    d.h.state_mut()
        .c
        .msgs
        .push(Msg::Pick(Pick::Source("fiber".into())));
    d.h.run_steps(2);
    assert!(!d.shown("From the light source"));
    super::opening::hold(crate::worker::Hold::Nothing);
    d.settle();
    let now = truth(&d);
    assert!(now.wavelengths != was.wavelengths && now.fitted.len() == 1);
    d.h.state_mut().c.msgs.push(Msg::Undo(true, 1));
    d.settle();
    assert!(truth(&d) == was);
}

/// ボタン name を押して頼み、答えを止めておく
fn press_and_hold(d: &mut Drive, name: &str) {
    let at = d.find(name, None).center();
    super::opening::hold(crate::worker::Hold::All);
    for pressed in [true, false] {
        d.h.event(egui::Event::PointerMoved(at));
        d.h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        d.h.run_steps(1);
    }
    d.h.run_steps(2);
    let w = &d.app().c.d.p.sys_tables.waves;
    assert!(w.waves.busy || w.ap.busy, "[{name}] not asked");
}

/// 自動で組み直さない設定で、足したばかりの光源から開口を合わせる: 先に組んでから答える（光源が無いと断らない）
#[test]
fn flow_aperture_from_a_source_not_built_yet() {
    let mut d = Drive::new(
        "aperture from a source not built yet",
        open("examples/projects/P27_power_budget.json"),
    );
    d.menu(&["System", "Aperture and stop"]);
    let was = d.app().c.d.doc.truth_ref().sources.clone();
    let set = |d: &mut Drive, s: &Value| {
        let op = json!({"op": "set_project", "fields": {"sources": s}});
        let c = &mut d.h.state_mut().c;
        c.apply_doc_ops(&[serde_json::from_value(op).unwrap()])
            .unwrap();
    };
    set(&mut d, &json!([]));
    d.settle();
    d.settle_rest();
    d.h.state_mut().c.d.hold_build = true;
    set(&mut d, &json!(was));
    d.settle();
    d.press("Aperture from the light source");
    d.settle_rest();
    let a = &d.app().c.d.doc.truth_ref().aperture;
    assert_eq!(a.value, 0.1, "[aperture] {a:?}");
}

/// 光束を見ているときの倍率は、先に書いた基本の印でなく、その光束の印から始まる
#[test]
fn flow_aperture_factor_of_the_shown_beam() {
    let mut d = Drive::new(
        "aperture factor of the shown beam",
        open("examples/projects/P27_power_budget.json"),
    );
    let op = json!({"op": "set_project", "fields": {
        "beams": [{"name": "b"}],
        "fitted": [
            {"fit": "aperture", "scale": 1.2},
            {"fit": "aperture", "beam": "b", "scale": 1.6}
        ]
    }});
    let c = &mut d.h.state_mut().c;
    c.apply_doc_ops(&[serde_json::from_value(op).unwrap()])
        .unwrap();
    let mut g = c.d.doc.gui_view().clone();
    g.set_beam(&c.d.doc.truth(), "b");
    c.apply_doc_view(&[], g).unwrap();
    d.settle();
    d.menu(&["System", "Aperture and stop"]);
    d.press("Aperture from the light source");
    d.settle_rest();
    let p = serde_json::to_value(d.app().c.d.doc.truth_ref()).unwrap();
    let marks = p["fitted"].as_array().unwrap();
    let b = marks.iter().find(|m| m["beam"] == "b").unwrap();
    assert_eq!(b["scale"], 1.6, "{marks:?}");
    assert!(!d.app().c.d.status.error, "{}", d.app().c.d.status.text);
}

/// 空の文書にカメラを先に置き、その後でレンズを足す: レンズはカメラの前に入る
#[test]
fn flow_a_lens_after_a_camera() {
    use lensbench_docedit::fig_edit::FigEdit;
    use lensbench_project::Block;
    let mut d = Drive::quiet(
        "a lens after a camera",
        Args {
            lens_dirs: vec![root().join("examples/lenses/LBD").display().to_string()],
            ..Args::default()
        },
    );
    d.settle();
    pick_row(&mut d, "LB CAM-5M-GE");
    d.press("📷 Use as the detector's sensor");
    let lens = FigEdit::Insert {
        at: 0,
        pick: Box::new(Block::new(lensbench_docedit::elem::ElemKind::Lens)),
        air: 5.0,
        split: false,
        lock: false,
    };
    let p = d.app().c.d.doc.truth_ref().clone();
    let ops = lensbench_docedit::fig_edit::fig_ops(&p, None, &lens);
    d.h.state_mut()
        .c
        .apply_doc_ops(&ops.expect("can insert").unwrap())
        .unwrap();
    d.settle();
    let b = &d.app().c.d.doc.truth_ref().blocks;
    assert!(
        b.iter().any(|b| matches!(b, Block::Lens { .. }))
            && matches!(b.last(), Some(Block::Detector(_))),
        "{b:?}"
    );
}

/// 分岐のある BS で終わる見本（往復の干渉計）でカタログのカメラを「検出器のセンサにする」→ 2 つの腕の光が終わる口 D の先に
/// カメラが付き、系の設定の検出器の欄がそのカメラを変える
#[test]
fn flow_camera_behind_a_branched_splitter() {
    let mut args = open("examples/projects/P16_twyman_green.json");
    args.lens_dirs = vec![root().join("examples/lenses/LBD").display().to_string()];
    let mut d = Drive::new("camera behind a branched splitter", args);
    let ports = |d: &mut Drive| {
        let (b, _) = last_and_sources(d);
        b["ports"].clone()
    };
    d.settle();
    let was = ports(&mut d);
    pick_row(&mut d, "LB CAM-5M-GE");
    d.press("📷 Use as the detector's sensor");
    let p = ports(&mut d);
    assert_eq!(
        p["d"][1]["sensor"],
        json!({"catalog": {"vendor": "LB", "part": "CAM-5M-GE"}}),
        "[camera] {p}"
    );
    assert_eq!((&p["b"], &p["c"]), (&was["b"], &was["c"]), "[arms]");
    d.press_where("Detector", |l| l.starts_with("Detector"));
    d.choose("Mode", 0, "8bit");
    let p = ports(&mut d);
    assert_eq!(p["d"][1]["sensor"]["mode"], "8bit", "[mode] {p}");
}

/// 系の設定の「カメラに合わせる」: カタログのカメラ LB CAM-5M-GE（カバーガラス N-BK7 0.5 mm、フランジバック 17.526 mm）を
/// 検出器のセンサにし（id の無いカメラ）、マウントの面に L3 を選んで押す → カメラの前にカバーガラスの玉、L3 の後ろの空気が
/// 空気換算で 17.526 − 0.5 / n mm（n は N-BK7 の主波長の屈折率）
#[test]
fn flow_fit_to_the_camera() {
    let mut args = open("examples/projects/P6_states_focus_group.json");
    args.lens_dirs = vec![root().join("examples/lenses/LBD").display().to_string()];
    let mut d = Drive::new("fit to the camera", args);
    d.settle();
    pick_row(&mut d, "LB CAM-5M-GE");
    d.press("📷 Use as the detector's sensor");
    d.press_where("Detector", |l| l.starts_with("Detector"));
    d.choose("Mount face after", 0, "L3");
    d.press("Fit to the camera");
    for _ in 0..3 {
        d.settle();
        std::thread::sleep(crate::app::timing::SETTLE);
    }
    d.settle();
    let v = serde_json::to_value(d.h.state_mut().c.d.doc.truth()).unwrap_or_default();
    let b = v["blocks"].as_array().cloned().unwrap_or_default();
    let n = b.len();
    let notes = format!("{:?}", d.h.state_mut().c.d.p.sys_tables.waves.cam.notes);
    assert!(n >= 3, "[fit] {b:?}");
    assert_eq!(b[n - 1]["type"], "camera", "[fit] {}", b[n - 1]);
    assert_eq!(
        b[n - 2]["source"]["surfaces"][0],
        json!({"t": 0.5, "medium": "N-BK7", "coating": "I.s=1,p=1"}),
        "[fit] {} {notes}",
        b[n - 2]
    );
    // N-BK7 の主波長の屈折率は、合わせた文書を serve で開き直して足した板の面から読む
    let sv = lensbench_engine::Session::new();
    let lbd = root().join("examples/lenses/LBD").display().to_string();
    sv.call(
        "doc_set",
        &json!({"project": v, "lens_catalogs": [lbd]}),
        None,
    )
    .unwrap_or_else(|e| panic!("[fit] {}", e.message));
    let s = sv
        .call("surface", &json!({}), None)
        .unwrap_or_else(|e| panic!("[fit] {}", e.message));
    let w = v["primary"].as_u64().unwrap_or(1) as usize - 1;
    let nb = s["surfaces"]
        .as_array()
        .and_then(|f| f.iter().find(|x| x["material"] == "N-BK7"))
        .and_then(|x| x["n"][w].as_f64())
        .unwrap_or_else(|| panic!("[fit] {s}"));
    let air = b[n - 3]["t"].as_f64().unwrap_or_default();
    assert!(
        (air - (17.526 - 0.5 / nb)).abs() < 1e-9,
        "[fit] {} n {nb}",
        b[n - 3]
    );
    // 板のチェックを外して合わせ直すと、足した板が外れる（マウントの面を選んでいなくても）
    d.press("Sensor window plates");
    d.choose("Mount face after", 0, "(flange back not set)");
    d.press("Fit to the camera");
    for _ in 0..3 {
        d.settle();
        std::thread::sleep(crate::app::timing::SETTLE);
    }
    d.settle();
    let v = serde_json::to_value(d.h.state_mut().c.d.doc.truth()).unwrap_or_default();
    let ids = |v: &serde_json::Value| -> Vec<String> {
        let b = v["blocks"].as_array().cloned().unwrap_or_default();
        b.iter()
            .filter_map(|b| b["id"].as_str().map(str::to_owned))
            .collect()
    };
    assert!(!ids(&v).contains(&"camera_cover".to_owned()), "{v}");
}

/// 「カメラに合わせる」の後でセンサの品を替える（LB CAM-5M-GE → 板の無い LB CAM-2M-SPEC）と、系の設定に「合っていない」が
/// 出て、もう一度合わせると消える（serve の fit_check）
#[test]
fn flow_camera_mismatch_after_changing_the_item() {
    let mut args = open("examples/projects/P6_states_focus_group.json");
    args.lens_dirs = vec![root().join("examples/lenses/LBD").display().to_string()];
    let mut d = Drive::new("camera mismatch", args);
    let wait = |d: &mut Drive| {
        for _ in 0..4 {
            d.settle();
            std::thread::sleep(crate::app::timing::SETTLE);
        }
        d.settle();
    };
    let off = |d: &Drive| {
        // 文の行（ラベル）は accesskit の value に入る
        d.h.query_all(by().predicate(|n| {
            n.value()
                .is_some_and(|v| v.starts_with("⚠") && v.contains("no longer matches the camera"))
        }))
        .next()
        .is_some()
    };
    d.settle();
    pick_row(&mut d, "LB CAM-5M-GE");
    d.press("📷 Use as the detector's sensor");
    d.press_where("Detector", |l| l.starts_with("Detector"));
    d.choose("Mount face after", 0, "L3");
    d.press("Fit to the camera");
    wait(&mut d);
    assert!(!off(&d), "[fitted] {:?}", d.labels());
    let v = serde_json::to_value(d.h.state_mut().c.d.doc.truth()).unwrap_or_default();
    assert_eq!(v["fitted"][0]["fit"], "camera", "[mark] {}", v["fitted"]);
    // 品を替える
    d.settle();
    pick_row(&mut d, "LB CAM-2M-SPEC");
    d.press("📷 Use as the detector's sensor");
    wait(&mut d);
    // ボタンの行（注意はその横）を見える所へ
    d.find("Fit to the camera", None);
    d.settle();
    assert!(
        off(&d),
        "[changed] {:?}",
        d.app().c.d.p.sys_tables.waves.check
    );
    // 合わせ直すと板が外れて消える
    d.press("Fit to the camera");
    wait(&mut d);
    assert!(!off(&d), "[again] {:?}", d.labels());
    let v = serde_json::to_value(d.h.state_mut().c.d.doc.truth()).unwrap_or_default();
    let b = v["blocks"].as_array().cloned().unwrap_or_default();
    assert!(
        !b.iter()
            .any(|x| x["id"].as_str().is_some_and(|i| i.ends_with("_cover"))),
        "[again] {b:?}"
    );
}

/// 状態ごとのカメラの型番（マルチコンフィグの表）: 見本 P6 にカタログのカメラ（LB CAM-5M-GE）と光源（LB SLD-840）を置いた
/// プロジェクトで、系の設定の「光源から」で波長を作る → 表の「+ 行」でカメラの行を足し、状態 near の升に
/// LB CAM-2M-SPEC を打つ → 状態 near のときだけ系の設定に「合っていない」が出る → 保存して開き直すと同じ型番
#[test]
fn flow_camera_part_by_state() {
    let r = root();
    let text = std::fs::read_to_string(r.join("examples/projects/P6_states_focus_group.json"))
        .unwrap()
        // JSON の文字列に埋めるので / 区切りに（Windows の \ は JSON の誤ったエスケープになる）
        .replace(
            "../../tests/",
            &format!("{}/", r.join("tests").display()).replace('\\', "/"),
        );
    let mut v: Value = serde_json::from_str(&text).unwrap();
    v["sources"] =
        json!([{"id": "sld", "power_w": 0.001, "catalog": {"vendor": "LB", "part": "SLD-840"}}]);
    v["blocks"].as_array_mut().unwrap().push(json!(
        {"type": "camera", "id": "cam", "sensor": {"catalog": {"vendor": "LB", "part": "CAM-5M-GE"}}}
    ));
    let dir = std::env::temp_dir().join(format!("lb_state_parts_{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&dir).unwrap();
    let f = dir.join("p6_parts.json");
    std::fs::write(&f, v.to_string()).unwrap();
    let args = || Args {
        open: Some(f.clone()),
        glass_dirs: vec![r.join("tests/glass").to_string_lossy().into_owned()],
        lens_dirs: vec![r.join("examples/lenses/LBD").display().to_string()],
        ..Args::default()
    };
    let wait = |d: &mut Drive| {
        for _ in 0..4 {
            d.settle();
            std::thread::sleep(crate::app::timing::SETTLE);
        }
        d.settle();
    };
    let off = |d: &Drive| {
        d.h.query_all(by().predicate(|n| {
            n.value().is_some_and(|v| {
                v.starts_with("⚠") && v.contains("wavelengths and weights no longer match")
            })
        }))
        .next()
        .is_some()
    };
    let mut d = Drive::new("camera part by state", args());
    d.menu(&["System", "Aperture and stop"]);
    d.type_into("Count", 0, "3");
    d.press("From the light source");
    wait(&mut d);
    assert!(
        !off(&d),
        "[fitted] {:?}",
        d.app().c.d.p.sys_tables.waves.check
    );
    // マルチコンフィグの表にカメラの行を足し、状態 near の升に型番を打つ
    d.press_role("States", egui::accesskit::Role::Tab);
    d.settle();
    d.press("+ Row");
    d.press("cam Camera");
    // P6 の 3 行（物体距離・群の移動・L3 の ON）の後
    d.press_where("camera row of near", |l| l == "Row 4 near");
    d.type_cell("LB CAM-2M-SPEC");
    let t = d.app().c.d.doc.truth_ref();
    let near = t.states.iter().find(|s| s.name == "near").expect("near");
    assert_eq!(
        near.set["cam"]["sensor"],
        json!({"catalog": {"vendor": "LB", "part": "CAM-2M-SPEC"}}),
        "[near] {:?}",
        near.set
    );
    // 基本では合っている。状態 near（Ctrl+A で次の構成へ）では QE の形が違うので波長が合っていない
    d.menu(&["System", "Aperture and stop"]);
    wait(&mut d);
    d.find("From the light source", None);
    d.settle();
    assert!(
        !off(&d),
        "[base] {:?}",
        d.app().c.d.p.sys_tables.waves.check
    );
    d.h.state_mut().c.msgs.push(Msg::CycleConfig(false));
    wait(&mut d);
    assert_eq!(d.app().c.d.doc.gui_view().state.as_deref(), Some("near"));
    d.find("From the light source", None);
    d.settle();
    assert!(off(&d), "[near] {:?}", d.app().c.d.p.sys_tables.waves.check);
    // 保存して開き直すと同じ
    let p = d.h.state_mut().c.d.doc.project();
    lensbench_core::vfs::write(&f, p.to_string()).unwrap();
    drop(d);
    let d = Drive::idle("camera part by state (reopened)", args());
    let t = d.app().c.d.doc.truth_ref();
    let near = t.states.iter().find(|s| s.name == "near").expect("near");
    assert_eq!(
        near.set["cam"]["sensor"]["catalog"]["part"], "CAM-2M-SPEC",
        "[reopened] {:?}",
        near.set
    );
    assert!(t
        .states
        .iter()
        .all(|s| s.name == "near" || !s.set.contains_key("cam")));
    let _ = std::fs::remove_dir_all(&dir);
}
