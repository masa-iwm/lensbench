//! パネルの操作: 解析の設定・系の設定・最適化・公差・ズーム

use super::*;

const P6: &str = "examples/projects/P6_states_focus_group.json";

/// 解析の設定: スポット図の「⚙ 設定」を開く → 輪の数を打つ → 新しい引数で計算し直す（設定は開いたまま）
#[test]
fn flow_analysis_settings() {
    let mut d = Drive::new("analysis settings", open(P6));
    let before = d.expect_result("spot");
    d.press("Spot");
    d.type_into("Rings", 0, "2");
    let after = d.expect_result("spot");
    assert_ne!(before, after, "[analysis settings] not recomputed");
    assert!(after.to_string().contains("\"rings\":2"), "{after}");
    d.expect("Rings", "the settings closed after a change");
}

/// 膜の特性: 足す → 計算される → 量を「Retardance」に切り替える → 設定で最大の入射角を変える → 計算し直す
#[test]
fn flow_coating_curve() {
    let mut d = Drive::new("coating curve", open(P6));
    d.add_analysis("Coating curves");
    let before = d.expect_result("coating-curve");
    d.figure_view("Coating curves", "Retardance");
    d.press("Coating curves");
    d.type_into("Max angle", 0, "60");
    let after = d.expect_result("coating-curve");
    assert_ne!(before, after, "[coating curve] not recomputed");
    assert!(after.to_string().contains("\"max_angle\":60"), "{after}");
    let x = d
        .result("coating-curve")
        .and_then(|r| r.1)
        .map(|v| v["x"].clone());
    let last = x.as_ref().and_then(|x| x.as_array()?.last()?.as_f64());
    assert_eq!(last, Some(60.0), "[coating curve] {x:?}");
    d.expect("Max angle", "the settings closed after a change");
}

/// 面の形: 面の図を足す → 計算される → 設定で量を曲率に変える → 計算し直す。Sag Table はタブで量を切り替える
#[test]
fn flow_surface_shape() {
    let mut d = Drive::new("surface shape", open(P6));
    d.add_analysis("Surface map");
    let before = d.expect_result("surface-map");
    d.press("Surface map");
    d.type_into("Sampling", 0, "33");
    let after = d.expect_result("surface-map");
    assert_ne!(before, after, "[surface shape] not recomputed");
    assert!(after.to_string().contains("\"sampling\":33"), "{after}");
    d.add_analysis("Sag table");
    d.expect_result("sag-table");
    d.figure_view("Sag table", "Slope deviation");
}

/// 偏光の解析: 透過率を足す → 計算される → 設定で格子を変える → 計算し直す。瞳の偏光の図も描ける
#[test]
fn flow_polarization() {
    let mut d = Drive::new("polarization", open(P6));
    d.add_analysis("Transmission");
    let before = d.expect_result("transmission");
    d.press("Transmission");
    d.type_into("Sampling", 0, "16");
    let after = d.expect_result("transmission");
    assert_ne!(before, after, "[polarization] not recomputed");
    assert!(after.to_string().contains("\"sampling\":16"), "{after}");
    d.add_analysis("Polarization pupil map");
    d.expect_result("pol-pupil-map");
    d.add_analysis("Polarization ray trace");
    d.expect_result("pol-ray-trace");
}

/// Zernike 係数と視野: 足す → 計算される → 設定で表示する項を変える → 計算し直す
#[test]
fn flow_zernike_field() {
    let mut d = Drive::new("zernike-field", open(P6));
    d.add_analysis("Zernike coefficients vs field");
    let before = d.expect_result("zernike-field");
    d.press("Zernike coefficients vs field");
    d.type_into("Terms shown", 0, "4, 9");
    let after = d.expect_result("zernike-field");
    assert_ne!(before, after, "[zernike-field] not recomputed");
    assert!(after.to_string().contains("\"coefs\":[4,9]"), "{after}");
    d.expect("Terms shown", "the settings closed after a change");
}

/// 基点: 足す → 計算される → 設定で最後の面を変える → 計算し直す
#[test]
fn flow_cardinal() {
    let mut d = Drive::new("cardinal", open(P6));
    d.add_analysis("Cardinal points");
    let before = d.expect_result("cardinal");
    d.press("Cardinal points");
    d.type_into("Last surface", 0, "2");
    let after = d.expect_result("cardinal");
    assert_ne!(before, after, "[cardinal] not recomputed");
    assert!(
        after.to_string().contains("\"last\":\"front:1\""),
        "{after}"
    );
    d.expect("Last surface", "the settings closed after a change");
}

/// 分散: 足す → 計算される → 設定で瞳の座標を変える → 計算し直す
#[test]
fn flow_dispersion() {
    let mut d = Drive::new("dispersion", open(P6));
    d.add_analysis("Dispersion (group delay, GDD, TOD)");
    let before = d.expect_result("dispersion");
    d.press("Dispersion (group delay, GDD, TOD)");
    d.type_into("Py", 0, "0.5");
    let after = d.expect_result("dispersion");
    assert_ne!(before, after, "[dispersion] not recomputed");
    assert!(after.to_string().contains("\"py\":0.5"), "{after}");
}

/// 見かけの曲率中心: 足す → 計算される
#[test]
fn flow_curvature_centers() {
    let mut d = Drive::new("curvature-centers", open(P6));
    d.add_analysis("Apparent centres of curvature");
    d.expect_result("curvature-centers");
}

/// 処方のまとめ: 足す → 計算される（設定は無い）
#[test]
fn flow_prescription() {
    let mut d = Drive::new("prescription", open(P6));
    d.add_analysis("Prescription data");
    d.expect_result("prescription");
}

/// 部品表: 機構部品のあるプロジェクトで足す → 置いた品が計算される
#[test]
fn flow_bom() {
    let mut d = Drive::new("bom", open("examples/projects/P19_tube_cage.json"));
    d.add_analysis("Parts list");
    d.expect_result("bom");
    let v = d
        .result("bom")
        .and_then(|r| r.1)
        .cloned()
        .unwrap_or_default();
    let t = v.to_string();
    assert!(t.contains("TUBE-25-30") && t.contains("CP-30"), "{t}");
    assert_eq!(v["total_count"], 3, "{t}");
}

/// 部品表の価格・メモ: 欄を開く → 特注の玉（置いた所で書く）とカタログの筒（型番で書く）に価格・通貨・メモを打つ →
/// プロジェクトの parts に入り、部品表の列と合計に出る → 価格を消すとほかの値は残る
#[test]
fn flow_bom_prices() {
    let mut d = Drive::new("bom prices", open("examples/projects/P19_tube_cage.json"));
    d.add_analysis("Parts list");
    d.expect_result("bom");
    d.press("Prices and notes");
    // 行は部品表の順: 特注の L1、カタログの TUBE-25-30、CP-30
    d.type_into("Price", 0, "12.5");
    d.type_into("Currency", 0, "USD");
    d.type_into("Note", 0, "spare");
    d.type_into("Price", 1, "40");
    d.type_into("Currency", 1, "USD");
    let parts = d.app().c.d.doc.truth_ref().parts.clone();
    assert_eq!(parts.len(), 2, "[bom prices] {parts:?}");
    let (l1, tube) = (&parts[0], &parts[1]);
    assert_eq!(
        (l1.at.as_str(), l1.price, l1.note.as_str()),
        ("L1", Some(12.5), "spare"),
        "{l1:?}"
    );
    assert_eq!(
        (tube.part.as_str(), tube.at.as_str(), tube.price),
        ("TUBE-25-30", "", Some(40.0))
    );
    // 保存するプロジェクトに入る
    let saved = d.h.state_mut().c.d.doc.project();
    assert_eq!(saved["parts"][0]["price"], 12.5, "{}", saved["parts"]);
    // 部品表の列と合計に出る。価格を打った後の回し直しを待つ
    d.settle_rest();
    d.expect_result("bom");
    let v = d
        .result("bom")
        .and_then(|r| r.1)
        .cloned()
        .unwrap_or_default();
    let row = |at: &str| {
        v["rows"]
            .as_array()
            .and_then(|r| r.iter().find(|r| r["at"] == at))
            .cloned()
            .unwrap_or_default()
    };
    assert_eq!(
        (&row("L1")["price"], &row("L1")["note"]),
        (&json!(12.5), &json!("spare")),
        "{v}"
    );
    assert_eq!(row("tube")["price"], json!(40.0), "{v}");
    let total = &v["total_price"][0];
    assert_eq!(
        (&total["currency"], &total["amount"]),
        (&json!("USD"), &json!(52.5)),
        "{v}"
    );
    // 価格を消すと、ほかの値は残る
    d.type_into("Price", 0, "");
    let parts = &d.app().c.d.doc.truth_ref().parts;
    assert_eq!((parts.len(), parts[0].price), (2, None), "{parts:?}");
}

/// 光量の通し計算の光源: 光源の無い系で足す → 光源を足す → 右の設定に光源の欄が出て計算される → パワーとスペクトル・出方を変える →
/// プロジェクトの sources に入り、計算し直す → 消すと光源が無くなる
#[test]
fn flow_power_budget_sources() {
    let mut d = Drive::new("power budget sources", open(P6));
    d.add_analysis("Power budget");
    d.press("Add source");
    d.expect("Source id", "the settings do not show the source");
    // 系を組み直した後、重い解析は止まってから回る
    let rest = |d: &mut Drive| {
        d.settle();
        std::thread::sleep(crate::app::timing::SETTLE);
        d.settle();
    };
    rest(&mut d);
    d.expect_result("power-budget");
    d.type_into("Power [W]", 0, "0.002");
    d.choose("Spectrum", 0, "Gaussian");
    d.type_into("Center [µm]", 0, "0.6");
    d.choose("Emission", 0, "Point source");
    rest(&mut d);
    let src = d.h.state_mut().c.d.doc.truth().sources;
    assert_eq!(src.len(), 1, "{src:?}");
    let s = &src[0];
    assert_eq!((s.id.as_str(), s.power_w), ("S1", Some(0.002)), "{s:?}");
    assert!(
        matches!(
            s.spectrum,
            Some(lensbench_project::light::Spectrum::Gaussian { center_um, .. }) if center_um == 0.6
        ),
        "{s:?}"
    );
    assert!(
        matches!(
            s.emission,
            Some(lensbench_project::light::Emission::Point(_))
        ),
        "{s:?}"
    );
    d.expect_result("power-budget");
    let v = d
        .result("power-budget")
        .and_then(|r| r.1)
        .cloned()
        .unwrap_or_default();
    assert_eq!(v["beams"][0]["source_power_w"], 0.002, "{v}");
    d.press("More for the selected item");
    d.press("Remove");
    let n = d.h.state_mut().c.d.doc.truth().sources.len();
    assert_eq!(n, 0);
}

/// 面のデータ: 足す → 計算される → 設定で面を変える → 計算し直す
#[test]
fn flow_surface_data() {
    let mut d = Drive::new("surface-data", open(P6));
    d.add_analysis("Surface data");
    let before = d.expect_result("surface-data");
    d.press("Surface data");
    d.type_into("Surface", 0, "3");
    let after = d.expect_result("surface-data");
    assert_ne!(before, after, "[surface-data] not recomputed");
    // 打った番号は、組んだ系の面の名前で持つ
    assert!(after.to_string().contains("\"surf\":\"L2:0\""), "{after}");
    d.expect("Surface", "the settings closed after a change");
}

/// 面のデータ: 面をブロックの面の名前で打つ（鏡で往復する P4 の戻りの玉 L の面 0）
#[test]
fn flow_surface_data_by_name() {
    let mut d = Drive::new(
        "surface-data",
        open("examples/projects/P4_double_pass.json"),
    );
    d.add_analysis("Surface data");
    d.expect_result("surface-data");
    d.press("Surface data");
    d.type_into("Surface", 0, "L:0:back");
    let after = d.expect_result("surface-data");
    assert!(
        after.to_string().contains("\"surf\":\"L:0:back\""),
        "{after}"
    );
    // 戻りの面は往きの面 L:0（物体面・絞り・空気の後の面 2）より後ろ
    let v = d.result("surface-data").and_then(|r| r.1).cloned();
    let j = v.as_ref().and_then(|v| v["surf"].as_u64()).unwrap_or(0);
    assert!(j > 2, "{v:?}");
}

/// 系の設定: パネルを開く → 波長を「F d C」に → 系の波長が 3 つになる → 入射瞳径を打つ → 系に入る
#[test]
fn flow_system_settings() {
    let mut d = Drive::new("system settings", open(P6));
    d.menu(&["System", "Aperture and stop"]);
    d.press("F d C");
    let w = &d.app().c.d.doc.truth_ref().wavelengths;
    assert_eq!(w.len(), 3, "[system settings] {w:?}");
    d.type_into("Entrance pupil diameter [mm]", 0, "4.5");
    let doc = &d.app().c.d.doc;
    let ap = &doc.truth_ref().aperture;
    assert!(
        ap.value == 4.5,
        "[system settings] {ap:?} {}",
        doc.lead_dia()
    );
    d.expect("F d C", "the panel closed");
}

/// 系の設定の検出器: カメラを選ぶ → センサ（画素・数・量子効率）と露光の目標を打つ → 文書の最後に camera のブロック →
/// 露光時間も打つと誤り（どちらか一方）
#[test]
fn flow_system_settings_camera() {
    let mut d = Drive::new("system settings camera", open(P6));
    d.menu(&["System", "Aperture and stop"]);
    d.press("Detector");
    d.press("Camera");
    d.press("Sensor");
    // 仮の値で始まる
    d.type_into("Pixel size", 0, "5");
    d.type_into("Pixel count", 0, "100, 80");
    d.type_into("Quantum efficiency", 0, "0.5");
    d.press("Exposure");
    d.type_into("Exposure target", 0, "8000");
    let last = |d: &mut Drive| {
        serde_json::to_value(d.h.state_mut().c.d.doc.truth())
            .ok()
            .and_then(|v| v["blocks"].as_array().and_then(|b| b.last().cloned()))
            .unwrap_or_default()
    };
    let b = last(&mut d);
    assert_eq!(b["type"], "camera", "[camera] {b}");
    assert_eq!(
        (
            &b["sensor"]["pixel_um"],
            &b["sensor"]["pixels"],
            &b["sensor"]["qe"]
        ),
        (&json!([5, 5]), &json!([100, 80]), &json!(0.5)),
        "[camera] {b}"
    );
    assert_eq!(b["exposure_target_e"], 8000.0, "[camera] {b}");
    // 露光時間と目標は一緒に書けない
    d.type_into("Exposure time", 0, "0.01");
    let b = last(&mut d);
    assert!(b.get("exposure_s").is_none(), "[camera] {b}");
}

/// 最適化: パネルを開く → 既定の評価関数を「RMS wavefront」に（設定の欄の選択）→ 評価する → 評価関数に項を足す
#[test]
fn flow_optimize() {
    let mut d = Drive::new("optimize", open(P6));
    d.menu(&["Run", "Optimize"]);
    d.choose("Default", 0, "RMS wavefront");
    assert_eq!(
        d.app().c.d.p.opt.merit(),
        "wavefront",
        "[optimize] the merit was not set"
    );
    d.press("Table: Merit function");
    d.press("Evaluate");
    let run = d.app().c.d.p.runs.shown(RunKind::Optimize);
    assert!(
        run.is_some_and(|r| r.check && r.result.result.is_some()),
        "[optimize] no evaluation: {:?}",
        run.and_then(|r| r.error())
    );
    let n = d.app().c.d.p.opt.terms.len();
    d.press("Add term");
    assert_eq!(
        d.app().c.d.p.opt.terms.len(),
        n + 1,
        "[optimize] the term was not added"
    );
    d.expect("Evaluate", "the panel closed");
}

/// 最適化の変数（組合せ）: 面の番号で足した名前はブロックの住所の名前に直り（空気は id を固める）、住所の名前の面の値・
/// 偏心の値は組合せの要素に当たり、偏心は元に戻すで戻る
#[test]
fn flow_optimize_block_vars() {
    let mut d = Drive::new("optimize vars", open(P6));
    d.menu(&["Run", "Optimize"]);
    let sys = d.app().c.param_sys();
    let j = sys.faces.iter().position(Option::is_some).expect("a face");
    let (id, i) = sys.faces[j].clone().unwrap();
    let ja = sys.airs.iter().position(Option::is_some).expect("an air");
    let air = sys.airs[ja].clone().unwrap();
    {
        let p = &mut d.h.state_mut().c.d.p.opt;
        for n in [format!("{j}.r"), format!("{ja}.t")] {
            p.vars.push(lensbench_gui_model::run_set::opt::VarRow {
                name: n,
                ..Default::default()
            });
        }
    }
    d.settle();
    // 名前は変数の表が直す
    d.go_to(crate::layout::Area::Table);
    let names: Vec<String> = d
        .app()
        .c
        .d
        .p
        .opt
        .vars
        .iter()
        .map(|v| v.name.clone())
        .collect();
    assert_eq!(
        names,
        [format!("{id}:{i}.r"), format!("{air}.t")],
        "[optimize vars]"
    );
    let blocks = serde_json::to_string(&d.app().c.d.doc.truth_ref().blocks).unwrap();
    assert!(
        blocks.contains(&format!("{{\"type\":\"air\",\"id\":{}", json!(air))),
        "[optimize vars] the air id was not fixed"
    );
    // 住所の名前の値を当てる: 面の半径・空気の厚さ・要素の偏心
    // 状態で移動が変わる群（P6 の front）の移動も、状態ごとの変数になるので候補に出る
    assert!(
        sys.moves.iter().any(|(m, _, shift)| m == "front" && *shift),
        "[optimize vars] {:?}",
        sys.moves
    );
    let (mv, _, _) = sys
        .moves
        .iter()
        .find(|(m, place, _)| {
            *place && {
                let t = d.app().c.d.doc.truth_ref();
                lensbench_docedit::doc_edit::pick_in(t, m)
                    .is_some_and(|p| p.base_place().tilt == [0.0; 3])
            }
        })
        .cloned()
        .expect("a movable element");
    let place = |d: &Drive| {
        let t = d.app().c.d.doc.truth_ref();
        lensbench_docedit::doc_edit::pick_in(t, &mv)
            .unwrap()
            .base_place()
    };
    let before = place(&d);
    let t0 = d.h.state_mut().c.d.doc.mark();
    let put = d.h.state_mut().c.apply_values(&[
        (format!("{mv}.decenter/1"), 0.25),
        (format!("{mv}.tilt/0"), 1.5),
    ]);
    assert!(
        matches!(put, crate::app::run_ops::Put::Done),
        "[optimize vars] {}",
        d.app().c.d.status.text
    );
    d.settle();
    let after = place(&d);
    assert!(
        (after.decenter[1] - before.decenter[1] - 0.25).abs() < 1e-12,
        "{after:?}"
    );
    assert!((after.tilt[0] - 1.5).abs() < 1e-12, "{after:?}");
    d.h.state_mut().c.back_to_doc(t0).unwrap();
    assert_eq!(place(&d), before);
    d.expect("L1:0.r, L1_air.t, …", "the table closed");
}

/// 公差: パネルを開く → 試行の数を打つ → 公差を 1 行足す
#[test]
fn flow_tolerance() {
    let mut d = Drive::new("tolerance", open(P6));
    d.menu(&["Run", "Tolerance"]);
    let spec = |d: &Drive| d.app().c.d.p.tol.spec().expect("tolerance spec");
    let n = d.app().c.d.p.tol.tols.len();
    d.type_into("Trials", 0, "7");
    assert!(
        spec(&d).to_string().contains("\"trials\":7"),
        "[tolerance] {}",
        spec(&d)
    );
    d.press("Add a tolerance");
    assert_eq!(
        d.app().c.d.p.tol.tols.len(),
        n + 1,
        "[tolerance] the row was not added"
    );
    d.expect("▶ Tolerance (F9)", "the panel closed");
}

/// 公差をまとめて決める: 組を全体に → 1 つの項目を全部のレンズに → 範囲を選んで Ctrl+Enter → 面ごとの公差を種類で全部の面に
#[test]
fn flow_tolerance_in_bulk() {
    let mut d = Drive::new("tolerance in bulk", open(P6));
    d.menu(&["Run", "Tolerance"]);
    let spec = |d: &Drive| d.app().c.d.p.tol.spec().expect("tolerance spec");
    // 足さなくてもシステムのレンズが全部並び、見るだけでは設定に何も書かない
    let units = &d.app().c.d.sys.ld_units;
    let lenses: Vec<String> = (units.iter())
        .filter(|u| u.lens.is_some())
        .map(|u| u.name.clone())
        .collect();
    assert!(lenses.len() >= 2, "{lenses:?}");
    d.expect(
        &format!("Row {} Lens", lenses.len() + 1),
        "a lens is missing",
    );
    assert!(spec(&d).get("lenses").is_none(), "{}", spec(&d));
    // 全部のレンズの行
    d.press("Row 1 Decenter [mm]");
    d.type_cell("0.03");
    assert_eq!(spec(&d)["lenses"], json!({"*": {"decenter": 0.03}}));
    // 中心厚の列を、レンズの行の範囲で選んで同じ値に
    let a = d.find("Row 2 Center thickness [mm]", None).center();
    let last = format!("Row {} Center thickness [mm]", lenses.len() + 1);
    let b = d.find(&last, None).center();
    d.drag(a, b);
    d.h.event(egui::Event::Text("0.02".into()));
    d.h.run_steps(2);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    d.settle();
    for n in &lenses {
        assert_eq!(spec(&d)["lenses"][n], json!({"thickness": 0.02}), "{n}");
    }
    // 面ごとの公差: 曲率半径を全部の面に足し、± をまとめて替える
    d.press("Add for all surfaces");
    d.press_where("the radius item", |l| {
        l.starts_with("Radius (fraction of the radius) (")
    });
    let n = d.app().c.d.p.tol.tols.len();
    assert!(n >= 4, "{n}");
    d.h.event(egui::Event::Text("0.004".into()));
    d.h.run_steps(2);
    d.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    d.settle();
    let t = spec(&d)["tols"].clone();
    for x in t.as_array().unwrap() {
        assert_eq!(
            (&x["pm"], &x["relative"]),
            (&json!(0.004), &json!(true)),
            "{x}"
        );
    }
    // この設定で公差が回る
    d.press("▶ Tolerance (F9)");
    d.settle_rest();
    let runs = &d.app().c.d.p.runs;
    let run = runs.shown(crate::app::RunKind::Tolerance).expect("no run");
    assert!(
        run.secs.is_some() && run.result.result.is_some(),
        "the run failed"
    );
}

/// ズーム: パネルを開く → 目標を「倍率」に → 間の点の数を打つ
#[test]
fn flow_zoom() {
    let mut d = Drive::new("zoom", open(P6));
    d.menu(&["Run", "Zoom curves"]);
    d.press("Paraxial magnification");
    assert!(
        d.app().c.d.p.zoom.pmag,
        "[zoom] the target kind was not set"
    );
    d.type_into("Points between states", 0, "3");
    assert_eq!(
        d.app().c.d.p.zoom.steps,
        3,
        "[zoom] the points were not set"
    );
    d.type_into("Smallest gap [mm]", 0, "0.5");
    assert_eq!(
        d.app().c.d.p.zoom.min_gap,
        0.5,
        "[zoom] the gap was not set"
    );
    d.expect("▶ Zoom curves (F9)", "the panel closed");
}

/// スルーフォーカス MTF の求め方: 足す → 計算される → 設定で求め方を geometric に → 幾何 MTF で計算し直す
#[test]
fn flow_mtf_focus_geometric() {
    let mut d = Drive::new("mtf-focus geometric", open(P6));
    d.add_analysis("Through-focus MTF");
    let before = d.expect_result("mtf-focus");
    d.press("Through-focus MTF");
    d.choose("Method", 0, "geometric");
    let after = d.expect_result("mtf-focus");
    assert_ne!(before, after, "[mtf-focus geometric] not recomputed");
    assert!(
        after.to_string().contains("\"method\":\"geometric\""),
        "{after}"
    );
    d.expect("Method", "the settings closed after a change");
}

/// 包囲エネルギー: 足す → 計算される → 設定で大きさの点数を変える → 計算し直す
#[test]
fn flow_encircled() {
    let mut d = Drive::new("encircled", open(P6));
    d.add_analysis("Encircled energy");
    let before = d.expect_result("encircled");
    d.press("Encircled energy");
    d.type_into("Sizes", 0, "7");
    let after = d.expect_result("encircled");
    assert_ne!(before, after, "[encircled] not recomputed");
    assert!(after.to_string().contains("\"points\":7"), "{after}");
    d.expect("Sizes", "the settings closed after a change");
}

/// 線像・縁像: 足す → 計算される → 設定で位置の点数を変える → 計算し直す
#[test]
fn flow_line_spread() {
    let mut d = Drive::new("line-spread", open(P6));
    d.add_analysis("Line / edge spread");
    let before = d.expect_result("line-spread");
    d.press("Line / edge spread");
    d.type_into("Positions", 0, "9");
    let after = d.expect_result("line-spread");
    assert_ne!(before, after, "[line-spread] not recomputed");
    assert!(after.to_string().contains("\"points\":9"), "{after}");
    d.expect("Positions", "the settings closed after a change");
}

/// MTF マップ: 足す → 計算される → 設定で x の視野の点数を変える → 計算し直す
#[test]
fn flow_mtf_map() {
    let mut d = Drive::new("mtf-map", open(P6));
    d.add_analysis("MTF map");
    let before = d.expect_result("mtf-map");
    d.press("MTF map");
    d.type_into("Field points x", 0, "3");
    let after = d.expect_result("mtf-map");
    assert_ne!(before, after, "[mtf-map] not recomputed");
    assert!(after.to_string().contains("\"nx\":3"), "{after}");
    d.expect("Field points x", "the settings closed after a change");
}

/// RMS フィールドマップ: 足す → 計算される → 設定で y の視野の点数を変える → 計算し直す
#[test]
fn flow_rms_map() {
    let mut d = Drive::new("rms-map", open(P6));
    d.add_analysis("RMS field map");
    let before = d.expect_result("rms-map");
    d.press("RMS field map");
    d.type_into("Field points y", 0, "5");
    let after = d.expect_result("rms-map");
    assert_ne!(before, after, "[rms-map] not recomputed");
    assert!(after.to_string().contains("\"ny\":5"), "{after}");
    d.expect("Field points y", "the settings closed after a change");
}

/// 絞りごとの性能: 足す → 計算される → 設定で F 値の並びと像面の位置を変える → 計算し直す
#[test]
fn flow_iris_table() {
    let mut d = Drive::new("iris-table", open(P6));
    d.add_analysis("Performance for each F-number");
    let before = d.expect_result("iris-table");
    d.press("Performance for each F-number");
    d.type_into("F-numbers", 0, "8, 16");
    d.expect_result("iris-table");
    d.choose("Image position", 0, "Best for each F-number");
    let after = d.expect_result("iris-table");
    assert_ne!(before, after, "[iris-table] not recomputed");
    assert!(after.to_string().contains("\"focus\":\"each\""), "{after}");
    d.expect("Image position", "the settings closed after a change");
    // 周波数を書いたまま量を変えても断られず、使わない欄は隠れる
    d.type_into("Frequency", 0, "20");
    d.expect_result("iris-table");
    d.choose("Quantity", 0, "RMS spot radius");
    let spot = d.expect_result("iris-table");
    assert!(spot.to_string().contains("\"quantity\":\"spot\""), "{spot}");
    assert!(!d.shown("Frequency"), "a field that is not used stays");
}

/// Surface MTF: 足す → 計算される → 設定で値を位相にする → 計算し直す
#[test]
fn flow_surface_mtf() {
    let mut d = Drive::new("surface-mtf", open(P6));
    d.add_analysis("Surface MTF");
    let before = d.expect_result("surface-mtf");
    d.press("Surface MTF");
    d.choose("OTF value", 0, "phase");
    let after = d.expect_result("surface-mtf");
    assert_ne!(before, after, "[surface-mtf] not recomputed");
    assert!(after.to_string().contains("\"part\":\"phase\""), "{after}");
    d.expect("OTF value", "the settings closed after a change");
}

/// Universal Plot: 足す → 既定（像面の手前の厚さに対する RMS スポット）で計算される → 量を演算子の行 EFFL に、横軸を
/// 面 1 の曲率に変える → 縦軸を足すと 2-D になる
#[test]
fn flow_universal_plot() {
    let mut d = Drive::new("universal plot", open(P6));
    d.add_analysis("Universal plot");
    d.expect_result("universal-plot");
    d.press("Universal plot");
    d.type_into("Quantity (term or operand)", 0, "EFFL");
    d.type_into("X variable", 0, "1.c");
    let p = d.expect_result("universal-plot");
    assert!(p.to_string().contains("\"term\":\"EFFL\""), "{p}");
    assert!(p.to_string().contains("\"x\":\"L1:0.c\""), "{p}");
    d.type_into("Y variable (2-D)", 0, "2.c");
    d.expect_result("universal-plot");
    let v = d.result("universal-plot").and_then(|r| r.1).cloned();
    let v = v.unwrap_or_default();
    assert_eq!(v["y"], "L1:1.c", "{v}");
    assert_eq!(v["values"].as_array().map(Vec::len), Some(11), "{v}");
    d.expect("X variable", "the settings closed after a change");
}

/// System Summary Graphic: 足す → 要点の表と断面が計算される
#[test]
fn flow_system_summary() {
    let mut d = Drive::new("system summary", open(P6));
    d.add_analysis("System summary");
    d.expect_result("system-summary");
    let v = d.result("system-summary").and_then(|r| r.1).cloned();
    let v = v.unwrap_or_default();
    assert!(v["rows"].as_array().is_some_and(|r| !r.is_empty()), "{v}");
    assert!(
        v["outlines"].as_array().is_some_and(|r| !r.is_empty()),
        "{v}"
    );
}

/// 状態の比較: 足す → 全部の状態の列と、焦点距離の行が出る
#[test]
fn flow_state_compare() {
    let mut d = Drive::new("state compare", open(P6));
    d.add_analysis("State comparison");
    d.expect_result("state-compare");
    let v = d.result("state-compare").and_then(|r| r.1).cloned();
    let v = v.unwrap_or_default();
    let names: Vec<_> = (v["states"].as_array().into_iter().flatten())
        .map(|s| s["name"].clone())
        .collect();
    assert!(names.len() > 1, "{v}");
    // 表は図として描くので、描いた字を見る
    let texts: Vec<_> = (d.h.output().shapes.iter())
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect();
    let heads = names.iter().map(|n| n.as_str().unwrap());
    for t in heads.chain(["Effective focal length [mm]"]) {
        assert!(texts.iter().any(|x| x == t), "{t}: {texts:?}");
    }
}

/// カードのメニュー（☰）: カードを複製すると同じ設定のカードが増える
#[test]
fn flow_window_menu() {
    let mut d = Drive::new("window menu", open(P6));
    d.expect_result("spot");
    d.press_near("More actions", "Spot");
    d.press("Duplicate card");
    d.settle();
    let spots = d
        .app()
        .c
        .d
        .results
        .values()
        .filter(|r| r.cmd == "spot" && r.value.is_some())
        .count();
    assert_eq!(
        spots,
        2,
        "[window menu] not cloned: {}",
        d.app().test_state()
    );
}

/// プロジェクトの膜の実測表（`coating_tables`、相対パス）: GUI は作業フォルダで展開するので、開くときにプロジェクトの
/// フォルダからの絶対パスにする → 偏光の光線追跡が表の位相を使って通る
#[test]
fn flow_project_coating_tables() {
    let dir = std::env::temp_dir().join(format!("lb_gui_coat_tables_{}", std::process::id()));
    std::fs::create_dir_all(dir.join("coat")).unwrap();
    let mut t = "LBCT 1\nKEY MEAS|AIR|N-BK7\nWAVE 0.55\n".to_string();
    for a in 0..=80 {
        t += &format!("{a}.0 0.9 0.3 0.8 -0.4\n");
    }
    std::fs::write(dir.join("coat/meas.lbct"), t).unwrap();
    let p = json!({
        "format": "lensbench-project", "format_version": 2, "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]}, "coating_tables": ["coat/meas.lbct"],
        "blocks": [
            {"type": "stop", "semi": 2}, {"type": "air", "t": 5},
            {"type": "lens", "id": "L", "source": {"surfaces": [
                {"radius": 50.0, "semi": 5.0, "t": 4.0, "medium": "N-BK7", "coating": "MEAS"},
                {"radius": -50.0, "semi": 5.0}]}},
            {"type": "air", "t": 40}
        ]
    });
    std::fs::write(dir.join("p.json"), p.to_string()).unwrap();
    let args = Args {
        open: Some(dir.join("p.json")),
        glass_dirs: vec![root().join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    };
    let mut d = Drive::new("coating tables", args);
    d.add_analysis("Polarization ray trace");
    d.settle();
    let (_, v, e) = d
        .result("pol-ray-trace")
        .expect("[coating tables] no result");
    assert!(e.is_none(), "[coating tables] {e:?}");
    let v = v.expect("[coating tables] no value").clone();
    let ray_t = v["surfaces"][1]["ray_t"].to_string();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(ray_t, "[[0.9,0.3],[0.8,-0.4]]", "[coating tables] {v}");
}

/// 系の設定の膜の実測表: ファイルを足す → 文書の `coating_tables` に入り、偏光の追跡が表の値になる → 外す → 文書から消える
#[test]
fn flow_sysset_coating_tables() {
    let dir = std::env::temp_dir().join(format!("lb_gui_sysset_tables_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut t = "LBCT 1\nKEY MEAS2|AIR|N-BK7\nWAVE 0.55\n".to_string();
    for a in 0..=80 {
        t += &format!("{a}.0 0.7 0.2 0.6 -0.1\n");
    }
    let table = dir.join("meas2.lbct");
    std::fs::write(&table, t).unwrap();
    let p = json!({
        "format": "lensbench-project", "format_version": 2, "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0]]},
        "blocks": [
            {"type": "stop", "semi": 2}, {"type": "air", "t": 5},
            {"type": "lens", "id": "L", "source": {"surfaces": [
                {"radius": 50.0, "semi": 5.0, "t": 4.0, "medium": "N-BK7", "coating": "MEAS2"},
                {"radius": -50.0, "semi": 5.0}]}},
            {"type": "air", "t": 40}
        ]
    });
    std::fs::write(dir.join("p.json"), p.to_string()).unwrap();
    let args = Args {
        open: Some(dir.join("p.json")),
        glass_dirs: vec![root().join("tests/glass").to_string_lossy().into_owned()],
        ..Args::default()
    };
    let mut d = Drive::new("sysset coating tables", args);
    d.menu(&["System", "Aperture and stop"]);
    d.press("Open the definitions");
    d.press("Measured coating tables");
    crate::files::answer_next(Some(table.clone()));
    d.press("+ Add a file…");
    d.settle();
    let doc = d.h.state_mut().c.d.doc.project();
    assert_eq!(
        doc["coating_tables"],
        json!([table.display().to_string()]),
        "[sysset coating tables] {doc}"
    );
    d.add_analysis("Polarization ray trace");
    d.settle();
    let (_, v, e) = d
        .result("pol-ray-trace")
        .expect("[sysset coating tables] no result");
    assert!(e.is_none(), "[sysset coating tables] {e:?}");
    let ray_t = v.expect("[sysset coating tables] no value")["surfaces"][1]["ray_t"].to_string();
    assert_eq!(ray_t, "[[0.7,0.2],[0.6,-0.1]]", "[sysset coating tables]");
    d.press("Remove the file");
    d.settle();
    let doc = d.h.state_mut().c.d.doc.project();
    std::fs::remove_dir_all(&dir).ok();
    assert!(
        doc.get("coating_tables").is_none(),
        "[sysset coating tables] {doc}"
    );
}

/// 系の設定の窓は文書の写しに描く: 打ちかけ（読めない）の視野の条件の面は写しの下書きにだけあり、文書を変えず、
/// 文書の版が進んで写しを作り直しても残る。窓の書き換えは組合せを通らずに正に当たる
#[test]
fn flow_system_settings_draws_on_the_document() {
    let mut d = Drive::new("system settings doc", open(P6));
    d.menu(&["System", "Aperture and stop"]);
    let truth = |d: &mut Drive| serde_json::to_value(d.h.state_mut().c.d.doc.truth()).unwrap();
    let t0 = truth(&mut d);
    let (rev, mut sd) = d
        .app()
        .c
        .d
        .p
        .sys_doc
        .clone()
        .expect("the window keeps a copy");
    sd.field_solve.s1 = "nowhere:".into();
    // 前の版の写し（作り直すときに下書きを持ち越す）
    d.h.state_mut().c.d.p.sys_doc = Some((rev.wrapping_sub(1), sd));
    d.settle();
    assert_eq!(truth(&mut d), t0);
    let (_, sd) = d.app().c.d.p.sys_doc.clone().unwrap();
    assert_eq!(sd.field_solve.s1, "nowhere:");
    // 窓で波長を変えると正に当たる（組合せの書き換えの知らせを通らない）
    d.press("He-Ne");
    let t1 = truth(&mut d);
    assert_ne!(t1, t0);
    assert_eq!(t1["wavelengths"].as_array().map(Vec::len), Some(1), "{t1}");
    let (_, sd) = d.app().c.d.p.sys_doc.clone().unwrap();
    assert_eq!(sd.field_solve.s1, "nowhere:");
}

/// 画素の MTF: カメラのあるプロジェクトで、既定の MTF のパネルの「⚙ 設定」→「画素の MTF をかける」に印 → 計算し直して、
/// 結果に画素の大きさ（MTF のパネルは既定の 1 つだけにする: 2 つあると、押した設定と見る結果のパネルが食い違う）
#[test]
fn flow_pixel_mtf() {
    let mut d = Drive::new("pixel mtf", open("examples/projects/P27_power_budget.json"));
    let mtfs = |d: &Drive| {
        d.app()
            .c
            .d
            .results
            .values()
            .filter(|r| r.cmd == "mtf")
            .count()
    };
    if mtfs(&d) == 0 {
        d.add_analysis("Diffraction MTF");
    }
    assert_eq!(mtfs(&d), 1, "[pixel mtf] one MTF panel");
    d.expect_result("mtf");
    d.press("Diffraction MTF");
    d.press("Pixel MTF");
    d.settle_rest();
    let after = d.expect_result("mtf");
    assert_eq!(after["pixel_mtf"], true, "[pixel mtf] {after}");
    let v = d
        .result("mtf")
        .and_then(|r| r.1.cloned())
        .unwrap_or_default();
    assert!(v.get("pixel_mtf_um").is_some(), "[pixel mtf] {v}");
}

/// 周波数を頼んでいないスルーフォーカス MTF は、開き直した直後も F 値から決まる周波数で計算する（直す前は、F 値の
/// 返事より先に回って 10・20・40 になり、F5 で値が変わった）
#[test]
fn flow_mtf_focus_default_frequencies() {
    let mut d = Drive::new("mtf-focus frequencies", open(P6));
    d.add_analysis("Through-focus MTF");
    d.settle_rest();
    let freqs = |d: &Drive| d.result("mtf-focus").expect("no result").0["freqs"].clone();
    let want = freqs(&d);
    assert_ne!(want, json!([10.0, 20.0, 40.0]));
    let c = &mut d.h.state_mut().c;
    let v = doc_save::content(&c.d.doc.mark(), &c.panels_value(), c.board_file().0, None);
    let dir = std::env::temp_dir().join(format!("lb-flow-freqs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("freqs.json");
    std::fs::write(&file, v.to_string()).unwrap();
    d.h.state_mut().c.msgs.push(Msg::New);
    d.settle();
    d.h.state_mut().c.msgs.push(Msg::OpenFile(file));
    d.open_as_is();
    d.settle_rest();
    assert_eq!(freqs(&d), want);
    // 値を変えた後も、変えた系の F 値から
    d.press("Surface 1 Thickness");
    d.h.event(egui::Event::Text("9".into()));
    d.h.run_steps(3);
    d.key(egui::Key::Enter);
    d.settle_rest();
    let now = freqs(&d);
    d.key(egui::Key::F5);
    d.settle_rest();
    assert_eq!(freqs(&d), now);
    std::fs::remove_dir_all(&dir).ok();
}

/// 画素の MTF を掃引の MTF にも: カメラのあるプロジェクトでスルーフォーカス MTF のパネルを足し、「⚙ 設定」→
/// 「画素の MTF をかける」に印 → 計算し直して、結果に画素の大きさ
#[test]
fn flow_pixel_mtf_through_focus() {
    let mut d = Drive::new(
        "pixel mtf focus",
        open("examples/projects/P27_power_budget.json"),
    );
    d.add_analysis("Through-focus MTF");
    d.expect_result("mtf-focus");
    d.press("Through-focus MTF");
    d.press("Pixel MTF");
    d.settle_rest();
    let after = d.expect_result("mtf-focus");
    assert_eq!(after["pixel_mtf"], true, "[pixel mtf focus] {after}");
    let v = d
        .result("mtf-focus")
        .and_then(|r| r.1.cloned())
        .unwrap_or_default();
    assert!(v.get("pixel_mtf_um").is_some(), "[pixel mtf focus] {v}");
}

/// 照度分布: 足す → 光源のパワーでカメラの照度が出る → 画素の電子数に切り替える → 範囲を光に合わせ、升の数を変えて計算し直す
#[test]
fn flow_irradiance_distribution() {
    let mut d = Drive::new(
        "irradiance",
        open("examples/projects/P27_power_budget.json"),
    );
    d.add_analysis("Irradiance distribution");
    let value = |d: &Drive| {
        d.result("irradiance")
            .and_then(|r| r.1.cloned())
            .unwrap_or_default()
    };
    d.expect_result("irradiance");
    let v = value(&d);
    assert_eq!(
        v["source"]["from"], "sources",
        "[irradiance] {}",
        v["source"]
    );
    assert_eq!(v["size_mm"], v["detector"]["sensor_mm"]);
    d.figure_view("Irradiance distribution", "Electrons per pixel");
    d.press("Irradiance distribution");
    d.choose("Map area", 0, "light");
    d.type_into("Map cells", 0, "40");
    let p = d.expect_result("irradiance");
    assert_eq!(
        (&p["area"], &p["cells"]),
        (&"light".into(), &40.into()),
        "{p}"
    );
    let w = value(&d);
    assert_ne!(v["size_mm"], w["size_mm"], "[irradiance] not recomputed");
    assert!(
        w["cells"][0].as_u64().is_some_and(|n| n <= 40),
        "{}",
        w["cells"]
    );
}

/// 照度分布の方法を回折に替える → 同じパワーで計算し直し、図に「回折を入れて計算」の注が出る
#[test]
fn flow_irradiance_with_diffraction() {
    let mut d = Drive::new(
        "diffraction",
        open("examples/projects/P16_twyman_green.json"),
    );
    d.add_analysis("Irradiance distribution");
    d.expect_result("irradiance");
    let value = |d: &Drive| {
        d.result("irradiance")
            .and_then(|r| r.1.cloned())
            .unwrap_or_default()
    };
    let v = value(&d);
    d.press("Irradiance distribution");
    d.choose("Method", 0, "diffraction");
    let p = d.expect_result("irradiance");
    assert_eq!(p["method"], "diffraction", "{p}");
    let w = value(&d);
    assert_eq!(w["method"], "diffraction");
    let (a, b) = (v["arrived_w"].as_f64(), w["arrived_w"].as_f64());
    assert!(
        a.zip(b).is_some_and(|(a, b)| (a - b).abs() < 1e-9 * a),
        "{a:?} {b:?}"
    );
    assert_ne!(v["peak_w_mm2"], w["peak_w_mm2"]);
}

/// 系をまたぐ POP: 足す → 計算される → 位相・Zernike の札に切り替える → 設定で Zernike の円を打つ → その円で計算し直す
#[test]
fn flow_pop_beam_zernike() {
    let mut d = Drive::new("pop-beam zernike", open(P6));
    d.add_analysis("POP through the system");
    let before = d.expect_result("pop-beam");
    let v = d.result("pop-beam").and_then(|r| r.1).unwrap_or_default();
    assert!(
        v["grid_phase"].is_array() && v["zernike"]["coef"].as_array().map(Vec::len) == Some(37),
        "[pop-beam zernike] no phase grid or Zernike in the figure's result"
    );
    d.figure_view("POP through the system", "Phase");
    d.figure_view("POP through the system", "Zernike");
    d.press("POP through the system");
    d.type_into("Zernike circle", 0, "0, 0, 0.5");
    let after = d.expect_result("pop-beam");
    assert_ne!(before, after, "[pop-beam zernike] not recomputed");
    let r = d
        .result("pop-beam")
        .and_then(|r| r.1)
        .map(|v| v["zernike"]["radius"].clone());
    assert_eq!(
        r.as_ref().and_then(serde_json::Value::as_f64),
        Some(0.5),
        "[pop-beam zernike] {r:?}"
    );
}

/// 面ごとの公差を 4 種類とも全部の面に足して回す。往復する系の戻りの面（ピックアップで決まる）と、置き方の座標ブレークの
/// 継ぎ目の厚み 0 には足さない
#[test]
fn flow_tolerance_for_all_surfaces() {
    for (file, gaps, count) in [
        ("P4_double_pass", None, 3),
        ("P5_triplet_blocks", Some(["2.t", "6.t"]), 6),
    ] {
        let mut d = Drive::quiet(file, open(&format!("examples/projects/{file}.json")));
        d.menu(&["Run", "Tolerance"]);
        for k in [
            "Radius (",
            "Thickness and",
            "Surface decenter",
            "Surface tilt",
            "Surface irregularity",
        ] {
            d.press("Add for all surfaces");
            d.press_where(k, move |l| l.starts_with(k) && l.ends_with("tolerances)"));
        }
        let app = d.app();
        let rows = &app.c.d.sys.ld_rows;
        // 表の名前（`Z1:1.r`・`Z1_air.t`）を、今の系の面の番号で比べる
        let sys = app.c.param_sys();
        let number = |n: &str| lensbench_gui_model::run_set::var_names::to_system(&sys, n);
        let names: Vec<String> = (app.c.d.p.tol.tols.iter())
            .map(|t| number(&t.param).unwrap_or_else(|| t.param.clone()))
            .collect();
        for (j, r) in rows.iter().enumerate() {
            let joint = r.t == 0.0 && (r.is_cb() || rows.get(j + 1).is_some_and(|n| n.is_cb()));
            let has = names.contains(&format!("{j}.t"));
            assert!(!(joint && has), "{file}: {j}.t is a joint: {names:?}");
        }
        // 不規則性は、光を曲げる面の行きの面だけ（戻りの面には行きの面の形がそのまま入る）
        let irr = |j: usize| names.contains(&format!("{j}.irr"));
        for (j, r) in rows.iter().enumerate() {
            let back = r.name.as_deref().is_some_and(|n| n.ends_with(":back"));
            assert!(
                !irr(j) || !(back || r.is_cb()),
                "{file}: {j}.irr: {names:?}"
            );
        }
        let faces = (0..rows.len()).filter(|&j| irr(j)).count();
        assert_eq!(faces, count, "{file}: {names:?}");
        for g in gaps.iter().flatten() {
            assert!(names.iter().any(|n| n == g), "{file}: no {g} in {names:?}");
        }
        d.press("▶ Tolerance (F9)");
        d.settle_rest();
        let runs = &d.app().c.d.p.runs;
        let run = runs.shown(crate::app::RunKind::Tolerance).expect("no run");
        assert!(
            run.result.result.is_some(),
            "{file}: {:?} {:?}",
            run.state,
            run.note
        );
    }
}

/// 傾けた玉の厚みと後ろの空気に結果の値を当てた文書は、系の値を変えた系と同じ（後ろの面の行の厚さには、元の光軸へ戻る分も
/// 入っている。変数の値は後ろの間隔）
#[test]
fn values_on_a_tilted_lens_apply_as_the_system_changed_them() {
    use lensbench_project::{expand, Env, ExpandOpts};
    let mut d = Drive::new(
        "values on a tilted lens",
        open("examples/projects/P1_tilted.json"),
    );
    let read = |d: &Drive| {
        let env = Env::in_dir(&root(), &[root().join("tests/glass")], None);
        let p = d.app().c.d.doc.truth_ref().clone();
        expand(&p, &env, &ExpandOpts::default()).unwrap().system
    };
    let s = read(&d);
    let l = s.param("L:0.t").unwrap().surface().unwrap();
    let vals = [(format!("{l}.t"), 6.0), (format!("{}.t", l + 2), 33.0)];
    let rows = &d.app().c.d.sys.ld_rows;
    for (n, _) in &vals {
        let now = lensbench_gui_model::run_set::opt::sheets::var_value(rows, n).unwrap();
        let q = s.get_param(s.param(n).unwrap()).unwrap();
        assert!((now - q).abs() < 1e-12, "{n}: {now} {q}");
    }
    assert!(rows[l + 2].t_return != 0.0, "{:?}", rows[l + 2]);
    let to: Vec<_> = (vals.iter())
        .map(|(n, x)| (s.param(n).unwrap(), *x))
        .collect();
    let want = s.with_params(&to).unwrap();
    let put = d.h.state_mut().c.apply_values(&vals);
    assert!(matches!(put, crate::app::run_ops::Put::Done));
    d.settle();
    let got = read(&d);
    for (j, (a, b)) in got.surfaces.iter().zip(&want.surfaces).enumerate() {
        assert!(
            a.t == b.t || (a.t - b.t).abs() < 1e-9,
            "{j}: {} {}",
            a.t,
            b.t
        );
    }
}

/// システムの入射偏光: 「入射光は偏光なし」を外して Jx・Jy を打つと、カードで偏光を決めていない偏光の解析はその光で計算する
#[test]
fn flow_system_input_polarization() {
    let mut d = Drive::new("input polarization", open(P6));
    d.add_analysis("Transmission");
    d.settle();
    let input = |d: &Drive| d.result("transmission").unwrap().1.unwrap()["input"].clone();
    let was = input(&d);
    assert!(
        was["unpolarized"] == true && was["from"] == "system",
        "{was}"
    );
    d.menu(&["System", "Aperture and stop"]);
    d.press("Unpolarized input light");
    d.type_into("Jx", 0, "1");
    d.type_into("Jy", 0, "0");
    let p = d.app().c.d.doc.truth_ref().input_pol;
    assert!(!p.unpolarized && p.jx == 1.0 && p.jy == 0.0, "{p:?}");
    // 編集の後に待ってから始まる計算し直しまで
    d.settle_rest();
    let now = input(&d);
    assert!(
        now["unpolarized"] == false && now["jx"] == 1.0 && now["jy"] == 0.0,
        "{now}"
    );
}
