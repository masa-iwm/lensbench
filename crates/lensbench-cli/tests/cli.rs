use std::process::Command;

fn run(args: &[&str]) -> (bool, String, String) {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(root)
        .args(args)
        .env_remove("LENSBENCH_GLASSCAT")
        .output()
        .unwrap();
    (
        o.status.success(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

const ZMX: &str = "tests/refs/A0/system.zmx";

#[test]
fn version_shows_the_build_identity() {
    // 版と、組んだ作業フォルダの git のコミット（試験はリポジトリの中で組むので分かる）・プロファイル・対象
    let (ok, out, _) = run(&["version", "--json"]);
    assert!(ok);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["version"], lensbench_core::VERSION);
    let commit = v["commit"].as_str().unwrap_or_default();
    assert!(
        commit.len() >= 40 && commit.chars().all(|c| c.is_ascii_hexdigit()),
        "{v}"
    );
    assert!(v["dirty"].is_boolean(), "{v}");
    assert!(
        v["profile"].is_string() && v["target"].is_string() && v["rustc"].is_string(),
        "{v}"
    );
    assert_eq!(v["extended"], false);
}

#[test]
fn info_json() {
    let (ok, out, _) = run(&["info", ZMX, "--glass-dir", "tests/glass", "--json"]);
    assert!(ok);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let effl = v["effl"].as_f64().unwrap();
    // OpticStudio の EFFL（基準の ops.json）と一致する
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let ops: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{root}/tests/refs/A0/ops.json")).unwrap(),
    )
    .unwrap();
    let os = ops["ops"]["EFFL"].as_f64().unwrap();
    assert!((effl - os).abs() < 1e-9, "{effl} {os}");
}

#[test]
fn spot_and_zernike() {
    let (ok, out, _) = run(&[
        "spot",
        ZMX,
        "--glass-dir",
        "tests/glass",
        "--field",
        "2",
        "--json",
    ]);
    assert!(ok);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["spot"].as_array().unwrap().len(), 1);
    let (ok, out, _) = run(&[
        "zernike",
        ZMX,
        "--glass-dir",
        "tests/glass",
        "--terms",
        "16",
        "--json",
    ]);
    assert!(ok);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["zernike"].as_array().unwrap().len(), 4);
    assert_eq!(v["zernike"][0]["coef"].as_array().unwrap().len(), 16);
}

#[test]
fn minus_axis_with_a_space_and_fewer_zernike_terms() {
    // `--axis -y` は空白で区切っても値として読み、軸上の視野の値は -0.0 にならない
    for form in [&["--axis", "-y"][..], &["--axis=-y"][..]] {
        let mut a = vec![
            "mtf-field",
            ZMX,
            "--glass-dir",
            "tests/glass",
            "--freqs",
            "20",
            "--points",
            "3",
            "--json",
        ];
        a.extend_from_slice(form);
        let (ok, out, err) = run(&a);
        assert!(ok, "{err}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["field_mtf"][0]["field_value"].to_string(), "0.0");
        assert!(v["field_mtf"][2]["field_value"].as_f64().unwrap() < 0.0);
    }
    // 選択肢でない値は今までどおり誤り
    let (ok, _, _) = run(&["mtf-field", ZMX, "--freqs", "20", "--axis", "-z"]);
    assert!(!ok);
    // 既定の項（1〜11）のままで --terms を減らすと、合わせた項までを出す
    let (ok, out, err) = run(&[
        "zernike-field",
        ZMX,
        "--glass-dir",
        "tests/glass",
        "--terms",
        "9",
        "--points",
        "2",
        "--json",
    ]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["terms"].as_array().unwrap().len(), 9);
    // 自分で指定した項が合わせた項を越えるのは誤り
    let (ok, _, err) = run(&[
        "zernike-field",
        ZMX,
        "--glass-dir",
        "tests/glass",
        "--terms",
        "9",
        "--coefs",
        "4,10",
    ]);
    assert!(!ok);
    assert!(err.contains("term 10"), "{err}");
}

#[test]
fn errors() {
    // ガラスのフォルダが無くても同梱の SCHOTT で開き、同梱から取ったガラスを知らせる
    let (ok, _, err) = run(&["spot", ZMX]);
    assert!(
        ok && err.contains("N-SK16") && err.contains("built-in catalog"),
        "{err}"
    );
    let (ok, _, err) = run(&["spot", ZMX, "--glass-dir", "tests/glass", "--field", "9"]);
    assert!(!ok && err.contains("field 9"), "{err}");
}

#[test]
fn cfg_out_of_range() {
    let (ok, _, err) = run(&["info", ZMX, "--glass-dir", "tests/glass", "--cfg", "2"]);
    assert!(!ok && err.contains("configuration 2"), "{err}");
}

#[test]
fn small_grid_is_an_error() {
    for cmd in ["zernike", "wavefront"] {
        let (ok, _, err) = run(&[cmd, ZMX, "--glass-dir", "tests/glass", "--n", "3"]);
        assert!(!ok && err.contains("even number 4 or more"), "{cmd}: {err}");
    }
}

/// 非対称系（座標ブレーク・傾き）の視野にケラレ係数があっても、射出瞳の算出で落ちない
#[test]
fn vignetting_factors_in_a_tilted_system() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let raw = std::fs::read(format!("{root}/tests/refs/C0/system.zmx")).unwrap();
    let u16s: Vec<u16> = raw[2..]
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let txt = String::from_utf16(&u16s).unwrap();
    assert!(txt.contains("VDYN 0 0 0 0"));
    let txt = txt.replacen("VDYN 0 0 0 0", "VDYN 0 0.1 0 0", 1);
    let dir = std::env::temp_dir().join(format!("lensbench-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("c0_vig.zmx");
    std::fs::write(&p, txt).unwrap();
    let glass = format!("{root}/tests/glass");
    let (ok, out, err) = run(&[
        "wavefront",
        p.to_str().unwrap(),
        "--glass-dir",
        &glass,
        "--json",
    ]);
    std::fs::remove_dir_all(&dir).ok();
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["wavefront"][0]["rms"].as_f64().unwrap().is_finite());
}

/// 無限遠物体で面 1 が無視でも追跡できる（光路長の基準は次の有効な面）。
/// 無視の書き方は OpticStudio と同じ HIDE の 6 番目の値（OpticStudio 2026 R1 で確認）
#[test]
fn first_surface_ignored() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let raw = std::fs::read(format!("{root}/tests/refs/A0/system.zmx")).unwrap();
    let u16s: Vec<u16> = raw[2..]
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let txt = String::from_utf16(&u16s).unwrap();
    assert!(txt.contains("SURF 1\r\n"));
    let txt = txt.replacen(
        "SURF 1\r\n",
        "SURF 1\r\n  HIDE 0 0 0 0 0 1 0 0 0 0 0 0 0\r\n",
        1,
    );
    let dir = std::env::temp_dir().join(format!("lensbench-cli-ignr-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("a0_ignr1.zmx");
    std::fs::write(&p, txt).unwrap();
    let glass = format!("{root}/tests/glass");
    let (ok, out, err) = run(&["spot", p.to_str().unwrap(), "--glass-dir", &glass, "--json"]);
    let (ok2, _, err2) = run(&["wavefront", p.to_str().unwrap(), "--glass-dir", &glass]);
    std::fs::remove_dir_all(&dir).ok();
    assert!(ok, "{err}");
    assert!(ok2, "{err2}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["spot"][0]["rms_centroid"].as_f64().unwrap().is_finite());
}

/// 面の無視は OpticStudio と同じく HIDE の 6 番目の値で読み書きする（OpticStudio は "IGNR" の面の行を読まない）
#[test]
fn ignored_surface_is_written_as_hide() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let raw = std::fs::read(format!("{root}/tests/refs/A0/system.zmx")).unwrap();
    let u16s: Vec<u16> = raw[2..]
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let txt = String::from_utf16(&u16s).unwrap();
    // OpticStudio 2026 R1 が面 1 を無視にして保存したときの HIDE（ほかは同じ）
    let i = txt.find("SURF 1\r\n").unwrap();
    let h = i + txt[i..].find("  HIDE ").unwrap();
    let e = h + txt[h..].find("\r\n").unwrap();
    let txt = format!("{}  HIDE 0 0 0 0 0 1 0 0 0 0 0 0 0{}", &txt[..h], &txt[e..]);
    let dir = std::env::temp_dir().join(format!("lensbench-cli-hide-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (p, q) = (dir.join("a0_hide.zmx"), dir.join("out.zmx"));
    std::fs::write(&p, txt).unwrap();
    let glass = format!("{root}/tests/glass");
    let info = |f: &std::path::Path| {
        let (ok, out, err) = run(&["info", f.to_str().unwrap(), "--glass-dir", &glass, "--json"]);
        assert!(ok, "{err}");
        serde_json::from_str::<serde_json::Value>(&out).unwrap()
    };
    let (a0, ign) = (
        info(std::path::Path::new(&format!("{root}/{ZMX}"))),
        info(&p),
    );
    // 面 1 を無視すると焦点距離が変わる
    assert_ne!(a0["effl"], ign["effl"]);
    let (ok, _, err) = run(&[
        "elements",
        p.to_str().unwrap(),
        "--glass-dir",
        &glass,
        "--out",
        q.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    let b = std::fs::read(&q).unwrap();
    let w: Vec<u16> = b[2..]
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let out = String::from_utf16(&w).unwrap();
    let again = info(&q);
    std::fs::remove_dir_all(&dir).ok();
    assert!(out.contains("HIDE 0 0 0 0 0 1 "), "{out}");
    assert!(!out.contains("IGNR"));
    assert_eq!(again["effl"], ign["effl"]);
}

#[test]
fn coatings_lists_interfaces_and_missing_tables() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let glass = format!("{root}/tests/glass");
    let (ok, out, err) = run(&["coatings", ZMX, "--glass-dir", &glass, "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let ifs = v["configurations"][0]["interfaces"].as_array().unwrap();
    assert!(ifs.len() >= 4);
    assert!(ifs.iter().all(|x| x["kind"] == "bare"));
    assert_eq!(v["needs_table"].as_array().unwrap().len(), 0);

    // 面 1 に膜ファイルにない膜を付けると、実測表が要る
    let raw = std::fs::read(format!("{root}/{ZMX}")).unwrap();
    let u16s: Vec<u16> = raw[2..]
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let txt = String::from_utf16(&u16s).unwrap();
    let txt = txt.replacen("SURF 1\r\n", "SURF 1\r\n  COAT ZEC_X\r\n", 1);
    let dir = std::env::temp_dir().join(format!("lensbench-cli-coat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("a0_coat.zmx");
    std::fs::write(&p, txt).unwrap();
    let (ok, out, err) = run(&[
        "coatings",
        p.to_str().unwrap(),
        "--glass-dir",
        &glass,
        "--json",
    ]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let need = v["needs_table"].as_array().unwrap();
    assert_eq!(need.len(), 1);
    let key = need[0]["key"].as_str().unwrap().to_string();
    assert!(key.starts_with("ZEC_X|AIR|"), "{key}");
    assert_eq!(need[0]["wavelengths_um"].as_array().unwrap().len(), 3);

    // 実測表を渡すと measured になる
    let wls: Vec<f64> = need[0]["wavelengths_um"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    let mut t = format!("LBCT 1\nKEY {key}\n");
    for w in &wls {
        t += &format!("WAVE {w:?}\n");
        for a in 0..=60 {
            t += &format!("{a}.0 0.98 0 0.98 0\n");
        }
    }
    let tp = dir.join("t.ctab");
    std::fs::write(&tp, t).unwrap();
    let (ok, out, err) = run(&[
        "coatings",
        p.to_str().unwrap(),
        "--glass-dir",
        &glass,
        "--coatings",
        tp.to_str().unwrap(),
        "--json",
    ]);
    std::fs::remove_dir_all(&dir).ok();
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["needs_table"].as_array().unwrap().len(), 0);
    assert_eq!(v["configurations"][0]["interfaces"][0]["kind"], "measured");
}

/// プロジェクトの .json は状態ごとに膜の一覧を出す（前は .zmx として読み、分かりにくい誤りになった）
#[test]
fn coatings_reads_project_states() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let glass = format!("{root}/tests/glass");
    let p = format!("{root}/examples/projects/P6_states_focus_group.json");
    let (ok, out, err) = run(&["coatings", &p, "--glass-dir", &glass, "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let cfgs = v["configurations"].as_array().unwrap();
    assert!(cfgs.len() >= 2, "{v}");
    assert_eq!(cfgs[0]["state"], "far");
    assert_eq!(cfgs[0]["cfg"], 1);
    for c in cfgs {
        assert!(c["interfaces"].as_array().unwrap().len() >= 4);
        assert_eq!(c["wavelengths_um"].as_array().unwrap().len(), 3);
    }
}

#[test]
fn layout_writes_every_format() {
    let dir = std::env::temp_dir().join(format!("lensbench-layout-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exts = ["svg", "png", "dxf", "gltf", "glb", "obj", "stl", "step"];
    let mut args = vec![
        "layout".to_string(),
        ZMX.into(),
        "--glass-dir".into(),
        "tests/glass".into(),
        "--json".into(),
    ];
    for e in exts {
        args.push("--out".into());
        args.push(dir.join(format!("a.{e}")).display().to_string());
    }
    let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let (ok, out, err) = run(&a);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["written"].as_array().unwrap().len(), exts.len());
    assert_eq!(v["solids"].as_array().unwrap().len(), 3);
    // 既定の光線: 2D は y 扇 7 本、3D は主光線と円周 12 本（4 視野）
    assert_eq!(v["rays_2d"], 4 * 7);
    assert_eq!(v["rays_3d"], 4 * 13);
    for e in exts {
        assert!(
            std::fs::metadata(dir.join(format!("a.{e}"))).unwrap().len() > 0,
            "{e}"
        );
    }
    // 知らない拡張子
    let bad = dir.join("a.xyz").display().to_string();
    let (ok, _, err) = run(&["layout", ZMX, "--glass-dir", "tests/glass", "--out", &bad]);
    assert!(!ok && err.contains("extension"));
    std::fs::remove_dir_all(&dir).ok();
}

/// --plot: 図の記述を作る解析は図を SVG に書く（見方が複数ならどれも）。図の無い解析には旗が無い、.svg 以外は誤り
#[test]
fn plot_writes_the_figure() {
    let dir = std::env::temp_dir().join(format!("lensbench-plot-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("fan.svg").display().to_string();
    let (ok, _, err) = run(&["ray-fan", ZMX, "--glass-dir", "tests/glass", "--plot", &f]);
    assert!(ok, "{err}");
    let svg = std::fs::read_to_string(&f).unwrap();
    assert!(svg.starts_with("<svg") && svg.contains("Ray fan") && svg.contains("Py (tangential)"));
    // 視野 4 つ × 子午・球欠（縦軸の名前はグラフごと、横軸の名前は下のグラフにだけ）
    assert_eq!(svg.matches(">Ray error [").count(), 8);
    assert_eq!(svg.matches(">Py (tangential)<").count(), 1);
    let f = dir.join("rms.svg").display().to_string();
    let (ok, _, err) = run(&["rms", ZMX, "--glass-dir", "tests/glass", "--plot", &f]);
    assert!(ok, "{err}");
    let svg = std::fs::read_to_string(&f).unwrap();
    assert!(svg.contains("RMS wavefront [waves]") && svg.contains("Strehl"));
    let (ok, _, err) = run(&["rms", ZMX, "--glass-dir", "tests/glass", "--plot", "x.png"]);
    assert!(!ok && err.contains(".svg"), "{err}");
    let (ok, _, err) = run(&["info", ZMX, "--glass-dir", "tests/glass", "--plot", "x.svg"]);
    assert!(!ok && err.contains("--plot"), "{err}");
    // スポットダイアグラム（視野 4 つ）
    let f = dir.join("spot.svg").display().to_string();
    let (ok, _, err) = run(&["spot", ZMX, "--glass-dir", "tests/glass", "--plot", &f]);
    assert!(ok, "{err}");
    let svg = std::fs::read_to_string(&f).unwrap();
    assert!(svg.contains("Spot diagram") && svg.contains("x [µm]"));
    assert_eq!(svg.matches(">y [µm]<").count(), 4);
    let _ = std::fs::remove_dir_all(&dir);
}

/// report: カタログ品のプロジェクトのレポート（表紙・カタログ品の表・解析の図）
#[test]
fn report_writes_one_html() {
    let dir = std::env::temp_dir().join(format!("lensbench-report-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("r.html").display().to_string();
    let (ok, out, err) = run(&[
        "report",
        "examples/projects/P10_catalog_four.json",
        "--glass-dir",
        "tests/glass",
        "--lens-catalog",
        "examples/lenses",
        "-o",
        &f,
        "--date",
        "2026-12-01",
        "--json",
    ]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["parts"], 4);
    let h = std::fs::read_to_string(&f).unwrap();
    assert!(h.contains("File: P10_catalog_four.json · Date: 2026-12-01"));
    assert_eq!(h.matches("<svg").count(), 4);
    // 注記つきのレイアウト図を足す
    let (ok, _, err) = run(&[
        "report",
        "examples/projects/P10_catalog_four.json",
        "--glass-dir",
        "tests/glass",
        "--lens-catalog",
        "examples/lenses",
        "-o",
        &f,
        "--layout-notes",
        "all",
        "--no-analyses",
    ]);
    assert!(ok, "{err}");
    let h = std::fs::read_to_string(&f).unwrap();
    assert!(
        h.contains("class=\"layout\"") && h.contains(">LB ACH-45</text>"),
        "{h}"
    );
    let (ok, _, _) = run(&[
        "report",
        ZMX,
        "--glass-dir",
        "tests/glass",
        "-o",
        &f,
        "--no-analyses",
    ]);
    assert!(ok);
    let h = std::fs::read_to_string(&f).unwrap();
    assert_eq!(h.matches("<svg").count(), 1);
    assert!(h.contains("<td>custom</td>"));
    assert!(!h.contains("id=\"states\""));
    // 状態が 2 つ以上なら、Excel と同じ状態の節
    let (ok, _, err) = run(&[
        "report",
        "examples/projects/P17_zoom_three_groups.json",
        "--glass-dir",
        "tests/glass",
        "--state",
        "mid",
        "-o",
        &f,
        "--no-analyses",
    ]);
    assert!(ok, "{err}");
    let h = std::fs::read_to_string(&f).unwrap();
    assert!(h.contains("State: mid") && h.contains("<h2 id=\"states\">States</h2>"));
    assert!(h.contains("<th>Item</th><th>wide</th><th>mid</th><th>tele</th>"));
    let row = "<td>Surface 3 Thickness [mm]</td>";
    let i = h.find(row).unwrap() + row.len();
    assert!(!h[i..].starts_with("<td></td>"), "{}", &h[i..i + 80]);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 省いた日付は端末の時間帯。時差が 26 時間ある 2 つの時間帯では、いつ試しても日付が違う（UTC で書くと同じになる）。
/// Windows の時間帯は環境変数では替わらない
#[cfg(unix)]
#[test]
fn report_date_is_of_the_local_time_zone() {
    let dir = std::env::temp_dir().join(format!("lensbench-report-date-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("d.html");
    let date = |tz: &str| {
        let done = Command::new(env!("CARGO_BIN_EXE_lensbench"))
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .args(["report", ZMX, "--glass-dir", "tests/glass"])
            .args(["--no-analyses", "-o"])
            .arg(&f)
            .env("TZ", tz)
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
        let h = std::fs::read_to_string(&f).unwrap();
        let at = h.find("Date: ").unwrap() + "Date: ".len();
        h[at..at + 10].to_owned()
    };
    // POSIX の書き方は符号が逆（UTC+14 と UTC-12）
    let (east, west) = (date("<+14>-14"), date("<-12>12"));
    assert!(east > west, "{east} {west}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// report の .xlsx: 系のまとめのブック。状態のある系は状態ごとの値と状態で変わる面の厚みのシート、値は全桁、
/// 概要にレイアウトの図
#[test]
fn report_writes_xlsx_with_states() {
    use std::io::Read as _;
    let dir = std::env::temp_dir().join(format!("lensbench-report-xlsx-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("s.xlsx").display().to_string();
    let (ok, out, err) = run(&[
        "report",
        "examples/projects/P17_zoom_three_groups.json",
        "--glass-dir",
        "tests/glass",
        "-o",
        &f,
        "--date",
        "2026-12-01",
        "--json",
    ]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["parts"], 3);
    let mut z = zip::ZipArchive::new(std::fs::File::open(&f).unwrap()).unwrap();
    let mut read = |n: &str| {
        let mut s = String::new();
        z.by_name(n).unwrap().read_to_string(&mut s).unwrap();
        s
    };
    let wb = read("xl/workbook.xml");
    for n in [
        "System summary",
        "States",
        "Surfaces",
        "Lenses",
        "Parts list",
        "Cardinal points",
        "Spot diagram",
    ] {
        assert!(wb.contains(&format!("name=\"{n}\"")), "{n}: {wb}");
    }
    // 解析は 1 枚ずつ: 図は Excel のグラフで、下の値の表のセルを参照する（スポットは視野ごとの点の図）
    for n in ["MTF", "Field curvature and distortion"] {
        assert!(wb.contains(&format!("name=\"{n}\"")), "{n}: {wb}");
    }
    let charts: Vec<String> = (1..)
        .map_while(|k| {
            let mut s = String::new();
            z.by_name(&format!("xl/charts/chart{k}.xml"))
                .ok()?
                .read_to_string(&mut s)
                .ok()?;
            Some(s)
        })
        .collect();
    for n in [
        "'MTF'!$",
        "'Field curvature and distortion'!$",
        "'Spot diagram'!$",
    ] {
        assert!(charts.iter().any(|c| c.contains(n)), "{n}");
    }
    let mut read = |n: &str| {
        let mut s = String::new();
        z.by_name(n).unwrap().read_to_string(&mut s).unwrap();
        s
    };
    let sum = read("xl/worksheets/sheet1.xml");
    assert!(sum.contains(">2026-12-01<") && sum.contains("<drawing r:id=\"rId1\"/>"));
    // 有効焦点距離は全桁の値（HTML は 97.31868）
    assert!(sum.contains("<v>97.318679983780"), "{sum}");
    let st = read("xl/worksheets/sheet2.xml");
    for t in [">wide<", ">mid<", ">tele<", ">Surface 3 Thickness [mm]<"] {
        assert!(st.contains(t), "{t}: {st}");
    }
    assert!(st.contains("<v>40</v>") && st.contains("<v>42</v>") && st.contains("<v>45</v>"));
    assert!(z.by_name("xl/media/image1.png").is_ok());
    // 要約に、ほかのシートがどの状態の系か（状態を選ばなければ「none」）
    assert!(sum.contains(">State<") && sum.contains(">none<"), "{sum}");
    // 面の数が状態で違う（P6 の no L3）: 物体距離と、面の数がそろう状態どうしの面の行は残し、そろわない状態は 1 行で知らせる
    let (ok, _, err) = run(&[
        "report",
        "examples/projects/P6_states_focus_group.json",
        "--glass-dir",
        "tests/glass",
        "--state",
        "near",
        "-o",
        &f,
        "--no-analyses",
    ]);
    assert!(ok, "{err}");
    let mut z = zip::ZipArchive::new(std::fs::File::open(&f).unwrap()).unwrap();
    let mut read = |n: &str| {
        let mut s = String::new();
        z.by_name(n).unwrap().read_to_string(&mut s).unwrap();
        s
    };
    let sum = read("xl/worksheets/sheet1.xml");
    assert!(sum.contains(">State<") && sum.contains(">near<"), "{sum}");
    let st = read("xl/worksheets/sheet2.xml");
    for t in [
        ">Thickness of surface 0 [mm]<",
        "<v>100000.3</v>",
        "<v>499.6</v>",
        ">Surface 4 Thickness [mm]<",
        ">The surfaces of no L3 are not compared: their number of surfaces differs from far<",
    ] {
        assert!(st.contains(t), "{t}: {st}");
    }
    // 並びのファイル（--layout）: 書いた順のシート、レイアウトの図のシート。--analyses とは一緒に使えない
    let lay = dir.join("layout.json");
    std::fs::write(
        &lay,
        r#"{"items": [{"kind": "analysis", "name": "mtf", "title": "MTF 1"}, {"kind": "layout", "labels": true}, {"kind": "summary"}]}"#,
    )
    .unwrap();
    let lay = lay.display().to_string();
    let (ok, _, err) = run(&[
        "report",
        "examples/projects/P17_zoom_three_groups.json",
        "--glass-dir",
        "tests/glass",
        "-o",
        &f,
        "--layout",
        &lay,
    ]);
    assert!(ok, "{err}");
    let mut z = zip::ZipArchive::new(std::fs::File::open(&f).unwrap()).unwrap();
    let mut wb = String::new();
    z.by_name("xl/workbook.xml")
        .unwrap()
        .read_to_string(&mut wb)
        .unwrap();
    let at = |n: &str| wb.find(&format!("name=\"{n}\"")).unwrap_or(usize::MAX);
    assert!(
        at("MTF 1") < at("Layout")
            && at("Layout") < at("System summary")
            && at("System summary") < usize::MAX,
        "{wb}"
    );
    assert!(!wb.contains("name=\"Surfaces\""), "{wb}");
    let (ok, _, err) = run(&[
        "report",
        "examples/projects/P17_zoom_three_groups.json",
        "-o",
        &f,
        "--layout",
        &lay,
        "--analyses",
        "mtf",
    ]);
    assert!(!ok && err.contains("--analyses"), "{err}");
    // 状態の無い .zmx（構成 1 つ）は状態のシートを作らない
    let (ok, _, err) = run(&[
        "report",
        ZMX,
        "--glass-dir",
        "tests/glass",
        "-o",
        &f,
        "--no-analyses",
    ]);
    assert!(ok, "{err}");
    let mut z = zip::ZipArchive::new(std::fs::File::open(&f).unwrap()).unwrap();
    let mut wb = String::new();
    z.by_name("xl/workbook.xml")
        .unwrap()
        .read_to_string(&mut wb)
        .unwrap();
    assert!(
        !wb.contains("name=\"States\"") && wb.contains("name=\"Surfaces\""),
        "{wb}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// drawing: 特注の要素の図面。カタログ品だけのプロジェクトは --catalog が無ければ描くものが無い
#[test]
fn drawing_skips_catalog_parts() {
    let dir = std::env::temp_dir().join(format!("lensbench-drawing-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("d.html").display().to_string();
    let p10 = [
        "drawing",
        "examples/projects/P10_catalog_four.json",
        "--glass-dir",
        "tests/glass",
        "--lens-catalog",
        "examples/lenses",
        "-o",
        &f,
    ];
    let (ok, _, err) = run(&p10);
    assert!(!ok && err.contains("--catalog"), "{err}");
    let mut a = p10.to_vec();
    a.extend(["--catalog", "--json"]);
    let (ok, out, err) = run(&a);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    // 単玉 2 つと貼り合わせ 2 つ（ガラスごとに a・b）
    assert_eq!(v["elements"].as_array().unwrap().len(), 6, "{v}");
    assert_eq!(v["elements"][0]["part"], "LB PCX-100");
    let h = std::fs::read_to_string(&f).unwrap();
    assert_eq!(h.matches("<section").count(), 6);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn rays_and_analysis_are_saved() {
    let dir = std::env::temp_dir().join(format!("lensbench-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("r.csv").display().to_string();
    let (ok, _, err) = run(&[
        "rays",
        ZMX,
        "--glass-dir",
        "tests/glass",
        "--fields",
        "2",
        "--pupil",
        "0,0,0,1",
        "--surface",
        "9",
        "--save",
        &csv,
    ]);
    assert!(ok, "{err}");
    let t = std::fs::read_to_string(&csv).unwrap();
    let lines: Vec<&str> = t.lines().collect();
    assert!(lines[0].starts_with("field,wave,ray,px,py,surface,x,y,z"));
    assert_eq!(lines.len(), 3);
    // 解析の結果: csv は表、json はそのまま
    let zc = dir.join("z.csv").display().to_string();
    let (ok, _, _) = run(&[
        "zernike",
        ZMX,
        "--glass-dir",
        "tests/glass",
        "--terms",
        "4",
        "--save",
        &zc,
    ]);
    assert!(ok);
    let t = std::fs::read_to_string(&zc).unwrap();
    assert!(t.starts_with("field,coef_1,coef_2,coef_3,coef_4,"));
    assert_eq!(t.lines().count(), 5);
    let zj = dir.join("s.json").display().to_string();
    let (ok, _, _) = run(&["spot", ZMX, "--glass-dir", "tests/glass", "--save", &zj]);
    assert!(ok);
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&zj).unwrap()).unwrap();
    assert_eq!(v["spot"].as_array().unwrap().len(), 4);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn project_with_catalog_lenses() {
    // カタログレンズのブロックは --lens-catalog（.zmx のフォルダ）から引く。無ければエラー
    let p = "examples/projects/P8_catalog_two.json";
    let (ok, out, err) = run(&[
        "info",
        p,
        "--glass-dir",
        "tests/glass",
        "--lens-catalog",
        "examples/lenses/LB",
        "--json",
    ]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["effl"].as_f64().unwrap().is_finite());
    let (ok, _, err) = run(&["info", p, "--glass-dir", "tests/glass"]);
    assert!(!ok);
    assert!(err.contains("PCX-100"), "{err}");
}

#[test]
fn project_states() {
    let p = "examples/projects/P6_states_focus_group.json";
    let info = |st: Option<&str>| {
        let mut a = vec!["info", p, "--glass-dir", "tests/glass", "--json"];
        if let Some(s) = st {
            a.extend(["--state", s]);
        }
        let (ok, out, err) = run(&a);
        assert!(ok, "{err}");
        serde_json::from_str::<serde_json::Value>(&out).unwrap()
    };
    let v0 = info(None);
    assert_eq!(v0["states"], serde_json::json!(["far", "near", "no L3"]));
    // near: 前の群を物体側へ 0.4 → 面 1 から像面までが 0.4 延びる
    let v1 = info(Some("near"));
    assert_eq!(v1["state"], "near");
    let d = v1["total_track"].as_f64().unwrap() - v0["total_track"].as_f64().unwrap();
    assert!((d - 0.4).abs() < 1e-12, "{d}");
    assert_ne!(v1["effl"], v0["effl"]);
    // 状態がない・.zmx に --state・.json に --cfg はエラー
    let (ok, _, err) = run(&["info", p, "--glass-dir", "tests/glass", "--state", "x"]);
    assert!(!ok && err.contains("no state x"), "{err}");
    let (ok, _, err) = run(&["info", ZMX, "--glass-dir", "tests/glass", "--state", "near"]);
    assert!(!ok && err.contains("--state"), "{err}");
    let (ok, _, err) = run(&["info", p, "--glass-dir", "tests/glass", "--cfg", "2"]);
    assert!(!ok && err.contains("--state"), "{err}");
}

/// 公差で試行ごとに解き直すソルブの注意は、日本語でも出る
#[test]
fn tolerance_solve_notes_have_japanese() {
    lensbench_lang::register();
    let ja = lensbench_core::i18n::translate(
        "the thickness solve marginal_height of surface 7 is solved again in every trial, so it acts as a compensator (to hold the nominal value or to put a tolerance on it, remove the solve; a tolerance on a solved value makes the trials fail)",
    );
    assert!(
        ja.starts_with("面 7 の厚みのソルブ marginal_height は試行ごとに解き直す"),
        "{ja}"
    );
    let ja = lensbench_core::i18n::translate(
        "the macro solve of surface 3 (conic) is solved again in every trial, so it acts as a compensator (to hold the nominal value or to put a tolerance on it, remove the solve; a tolerance on a solved value makes the trials fail)",
    );
    assert!(ja.starts_with("面 3 のマクロのソルブ（"), "{ja}");
}

/// 光束の組: info が光束の一覧を出し、光束の名前を --state で選べる（経路を直に選んだのと同じ）
#[test]
fn project_beams() {
    let src = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/projects/P16_twyman_green.json"
    ))
    .unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&src).unwrap();
    v["beams"] = serde_json::json!([
        {"name": "test", "path": "TR", "role": "sample"},
        {"name": "refb", "path": "RT", "role": "reference"},
        {"name": "g0", "path": "TR", "turn": {"block": "TEST", "surface": 0}, "role": "stray", "analyze": false}
    ]);
    let dir = std::env::temp_dir().join(format!("lensbench-beams-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("tg.json");
    std::fs::write(&f, v.to_string()).unwrap();
    let p = f.to_str().unwrap();
    let info = |extra: &[&str]| {
        let mut a = vec!["info", p, "--glass-dir", "tests/glass", "--json"];
        a.extend(extra);
        let (ok, out, err) = run(&a);
        assert!(ok, "{err}");
        serde_json::from_str::<serde_json::Value>(&out).unwrap()
    };
    let v0 = info(&[]);
    assert_eq!(v0["beams"], serde_json::json!(["test", "refb", "g0"]));
    let r = info(&["--state", "refb"]);
    let rp = info(&["--beam-path", "RT"]);
    assert_eq!(r["system_hash"], rp["system_hash"]);
    assert_ne!(r["system_hash"], v0["system_hash"]);
    let (ok, _, err) = run(&[
        "info",
        p,
        "--glass-dir",
        "tests/glass",
        "--state",
        "refb",
        "--beam-path",
        "TR",
    ]);
    assert!(!ok && err.contains("beam refb has its own path"), "{err}");
    // 経路を選んで読んでも、干渉の光束は光束の経路で読む（読み込んだ系の経路を残さない）
    let fringes = |extra: &[&str]| {
        let mut a = vec![
            "interference",
            p,
            "--glass-dir",
            "tests/glass",
            "--n",
            "8",
            "--beam1",
            "test",
            "--beam2",
            "refb",
            "--json",
        ];
        a.extend(extra);
        let (ok, out, err) = run(&a);
        assert!(ok, "{err}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        v["rms_waves"].as_f64().unwrap()
    };
    assert_eq!(fringes(&["--beam-path", "RT"]), fringes(&[]));
    // 光束の表: 参照（RT）との光路長の差。分岐比 0.5 の往復で透過率 0.25、被検の腕は膜なしの玉を往復する
    // 4 面のフレネルの分だけ小さい（N-BK7 で 1 面約 4 %）
    let (ok, out, err) = run(&["beams", p, "--glass-dir", "tests/glass", "--json"]);
    assert!(ok, "{err}");
    let t: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(t["reference"], "refb");
    let rows = t["beams"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1]["opl_difference_mm"].as_f64(), Some(0.0));
    for r in rows {
        assert_eq!(r["vignetted"].as_f64(), Some(0.0), "{r}");
    }
    let tr = |i: usize| rows[i]["transmission"].as_f64().unwrap();
    assert!((tr(1) - 0.25).abs() < 1e-9, "{}", tr(1));
    assert!((tr(0) / 0.25 - 0.96f64.powi(4)).abs() < 0.01, "{}", tr(0));
    let d = rows[0]["opl_difference_mm"].as_f64().unwrap();
    let want =
        rows[0]["chief_opl_mm"].as_f64().unwrap() - rows[1]["chief_opl_mm"].as_f64().unwrap();
    assert!(d != 0.0 && (d - want).abs() < 1e-12, "{d} {want}");
    // 光束を検出面で重ねる（--beams）: 2 本なら beam1・beam2 の検出面の縞と同じ
    let det = |extra: &[&str]| {
        let mut a = vec![
            "interference",
            p,
            "--glass-dir",
            "tests/glass",
            "--mode",
            "detector",
            "--npx",
            "16",
            "--pupil",
            "17",
            "--grid",
            "--json",
        ];
        a.extend(extra);
        let (ok, out, err) = run(&a);
        assert!(ok, "{err}");
        serde_json::from_str::<serde_json::Value>(&out).unwrap()
    };
    // 偏光の追跡なら強さは電場に入るので、2 本の検出面の縞と画素ごとに同じ（偏光なしは光束ごとの透過率をかけるので違う）
    let two = det(&["--beam1", "test", "--beam2", "refb", "--polarized"]);
    let all = det(&["--beams", "all", "--polarized"]);
    assert_eq!(all["beams"], serde_json::json!(["test", "refb"]));
    assert_eq!(all["overlap_pixels"], two["overlap_pixels"]);
    let (g2, ga) = (
        two["grid"].as_array().unwrap(),
        all["grid"].as_array().unwrap(),
    );
    assert_eq!(g2.len(), ga.len());
    for (a, b) in g2.iter().zip(ga) {
        let (a, b) = (a.as_f64().unwrap_or(0.0), b.as_f64().unwrap_or(0.0));
        assert!((a - b).abs() <= 1e-9 * a.abs().max(1.0), "{a} {b}");
    }
    // 光束をまたぐ最適化: 被検の玉の面を両方の光束（往復の 2 面）に当てる。評価は光束ごとの既定の項と、光路長の差の項
    let (ok, out, err) = run(&[
        "optimize",
        p,
        "--glass-dir",
        "tests/glass",
        "--beams",
        "all",
        "--var",
        "TEST:0.r=40:80",
        "--iters",
        "3",
        "--json",
        "--term",
        r#"{"type": "diff", "a": 1, "b": 2, "term": {"type": "ray", "q": "opth", "field": 1, "px": 0, "py": 0}, "weight": 0}"#,
    ]);
    assert!(ok, "{err}");
    let o: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(o["vars"].as_array().unwrap().len(), 1, "{o}");
    assert_eq!(o["vars"][0]["name"], "TEST:0.r", "{o}");
    assert!(
        o["merit_final"].as_f64().unwrap() <= o["merit0"].as_f64().unwrap(),
        "{o}"
    );
    let (ok, _, err) = run(&[
        "interference",
        p,
        "--glass-dir",
        "tests/glass",
        "--beams",
        "test",
    ]);
    assert!(!ok && err.contains("beams needs mode detector"), "{err}");
    // 偏光なしでも光束ごとの透過率（膜・フレネル・分岐比）を強さにかける: 被検の玉の面 0 で戻るゴーストは
    // 参照の光束の約 R 倍（N-BK7 で R ≈ 0.042）。偏光の追跡でも同じ比
    for extra in [&[][..], &["--polarized"][..]] {
        let mut a = vec!["--beams", "test,refb,g0"];
        a.extend(extra);
        let v = det(&a);
        let pw: Vec<f64> = v["beam_power"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect();
        let ratio = pw[2] / pw[1];
        assert!((0.035..0.05).contains(&ratio), "{extra:?} {pw:?}");
    }
    // 光束を重ねて描く（光束の名前が構成の名前）。--states とは一緒に使えない
    let svg = dir.join("b.svg");
    let svg_s = svg.to_str().unwrap();
    let (ok, _, err) = run(&[
        "layout",
        p,
        "--glass-dir",
        "tests/glass",
        "--beams",
        "all",
        "--out",
        svg_s,
    ]);
    assert!(ok, "{err}");
    let body = std::fs::read_to_string(&svg).unwrap();
    assert!(body.contains("test") && body.contains("refb"), "{body}");
    let (ok, _, err) = run(&[
        "layout",
        p,
        "--glass-dir",
        "tests/glass",
        "--beams",
        "all",
        "--states",
        "x",
        "--out",
        svg_s,
    ]);
    assert!(!ok && err.contains("--beams can't be combined"), "{err}");
    let (ok, _, err) = run(&[
        "layout",
        p,
        "--glass-dir",
        "tests/glass",
        "--beams",
        "nope",
        "--out",
        svg_s,
    ]);
    assert!(
        !ok && err.contains("no beam nope (test, refb, g0)"),
        "{err}"
    );
    // 光束ごとに 1 構成の .zmx
    let z = dir.join("b.zmx");
    let (ok, _, err) = run(&[
        "zmx",
        p,
        "--glass-dir",
        "tests/glass",
        "--beams",
        "all",
        "--out",
        z.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    let raw = std::fs::read(&z).unwrap();
    let u16s: Vec<u16> = raw[2..]
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let body = String::from_utf16(&u16s).unwrap();
    assert!(
        body.lines().any(|l| l.trim().starts_with("MNUM 2")),
        "{body}"
    );
    // 1 つの系でも複数の構成でも、書けなかったものの注意を convert と同じように出す
    let q = dir.join("mech.json");
    std::fs::write(
        &q,
        r#"{"wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 10},
        "fields": {"points": [[0, 0]]},
        "blocks": [{"type": "stop", "id": "stop", "semi": 6}, {"type": "air", "t": 50}],
        "states": [{"name": "s1"}, {"name": "s2"}],
        "mechanics": [{"name": "A", "mech": {"bores": [{"z0": 0, "z1": 2, "diameter": 8}], "length": 2, "outer_diameter": 30},
          "on": {"block": "stop"}, "offset": [0, 0, 5], "tilt": [3, 0, 0]}]}"#,
    )
    .unwrap();
    let q = q.to_str().unwrap();
    let to = dir.join("mech.zmx");
    let to = to.to_str().unwrap();
    let (ok, _, want) = run(&["convert", q, "--out", to]);
    assert!(ok && want.contains("was not written"), "{want}");
    for a in [vec![], vec!["--states", "s1,s2"]] {
        let (ok, _, err) = run(&[&["zmx", q, "--out", to], &a[..]].concat());
        assert!(ok, "{err}");
        assert_eq!(err, want, "{a:?}");
    }
    // 構成の番号の付いた注意も、中身まで日本語になる
    lensbench_lang::register();
    let ja = lensbench_core::i18n::translate(
        "warning: configuration 2: the bore end 0 of mechanical part A was not written (no surface gap along the part axis holds it)",
    );
    assert!(ja.starts_with("注意: コンフィグ 2: 穴の端 0"), "{ja}");
    // 経路を選んで読んでも、重ねる光束は光束の経路で展開する
    let one = |extra: &[&str]| {
        let mut a = vec![
            "zmx",
            p,
            "--glass-dir",
            "tests/glass",
            "--out",
            z.to_str().unwrap(),
        ];
        a.extend(extra);
        let (ok, _, err) = run(&a);
        assert!(ok, "{err}");
        std::fs::read(&z).unwrap()
    };
    let test = one(&["--beams", "test"]);
    assert_eq!(one(&["--beams", "test", "--beam-path", "RT"]), test);
    assert_eq!(one(&["--states", "test", "--beam-path", "RT"]), test);
    assert_ne!(one(&["--beams", "refb"]), test);
    let (ok, _, err) = run(&[
        "layout",
        p,
        "--glass-dir",
        "tests/glass",
        "--states",
        "test",
        "--beam-paths",
        "RT",
        "--out",
        svg_s,
    ]);
    assert!(!ok && err.contains("beam test has its own path"), "{err}");
    // 経路ごとのマルチコンフィグの .zmx を、BS と往路を戻るミラーのプロジェクトに読み戻す（光束 C1・C2 が経路 TR・RT）
    let bz = dir.join("bp.zmx");
    let back = dir.join("back.json");
    let (ok, _, err) = run(&[
        "zmx",
        p,
        "--glass-dir",
        "tests/glass",
        "--beam-paths",
        "TR,RT",
        "--out",
        bz.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    let (ok, out, err) = run(&[
        "zmx-beams",
        bz.to_str().unwrap(),
        "--glass-dir",
        "tests/glass",
        "--out",
        back.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "{err}");
    let o: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        o["beams"],
        serde_json::json!([{"name": "C1", "path": "TR"}, {"name": "C2", "path": "RT"}])
    );
    let spot = |file: &str, extra: &[&str]| {
        let mut a = vec!["spot", file, "--glass-dir", "tests/glass", "--json"];
        a.extend(extra);
        let (ok, out, err) = run(&a);
        assert!(ok, "{err}");
        serde_json::from_str::<serde_json::Value>(&out).unwrap()
    };
    for (beam, path) in [("C1", "TR"), ("C2", "RT")] {
        let (a, b) = (
            spot(p, &["--beam-path", path]),
            spot(back.to_str().unwrap(), &["--state", beam]),
        );
        assert_eq!(a, b, "{beam}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn files_of_positions_merge_into_states() {
    // 間隔だけ違う .zmx 2 つを 1 つのプロジェクトの状態にまとめると、状態ごとの結果は元のファイルと同じ
    let dir = std::env::temp_dir().join(format!("lensbench-merge-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let zmx = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/refs/A0/system.zmx"
    ))
    .unwrap();
    let words: Vec<u16> = zmx
        .chunks(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    let zmx = String::from_utf16(&words).unwrap().replace('\u{feff}', "");
    let file = |name: &str| dir.join(name).to_str().unwrap().to_string();
    let (near, far, out) = (file("A0 near.zmx"), file("A0 far.zmx"), file("both.json"));
    let moved = zmx.replace("DISZ 1.2\r\n", "DISZ 1.5\r\n");
    assert_ne!(zmx, moved);
    std::fs::write(&near, &zmx).unwrap();
    std::fs::write(&far, moved).unwrap();
    let glass = ["--glass-dir", "tests/glass", "--json"];
    let merge = |files: &[&str]| {
        let mut a = vec!["merge-states"];
        a.extend(files);
        a.extend(["--out", &out]);
        a.extend(glass);
        run(&a)
    };
    let (ok, o, err) = merge(&[&near, &far]);
    assert!(ok, "{err}");
    let o: serde_json::Value = serde_json::from_str(&o).unwrap();
    assert_eq!(o["states"], serde_json::json!(["near", "far"]));
    let spot = |file: &str, extra: &[&str]| {
        let mut a = vec!["spot", file];
        a.extend(glass);
        a.extend(extra);
        let (ok, out, err) = run(&a);
        assert!(ok, "{err}");
        out
    };
    let (a, b) = (spot(&near, &[]), spot(&far, &[]));
    assert_ne!(a, b);
    assert_eq!(spot(&out, &["--state", "near"]), a);
    assert_eq!(spot(&out, &["--state", "far"]), b);
    // 要素の数が違うファイルは、理由を出して断る（出力は書かない）
    std::fs::remove_file(&out).unwrap();
    let (ok, _, err) = merge(&[&near, "tests/refs/C0/system.zmx"]);
    assert!(
        !ok && err.contains("can't be a state of A0 near.zmx"),
        "{err}"
    );
    assert!(!std::path::Path::new(&out).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// マニュアルの「特許の処方から始める」の例の表が、そのまま読める。書いてある値と合い、読まなかった行は警告になる
#[test]
fn a_lens_table_becomes_a_project() {
    let dir = std::env::temp_dir().join(format!("lensbench-table-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Windows では改行を CRLF にして取り出していることがある
    let page = include_str!("../../../docs/lens-table.md").replace("\r\n", "\n");
    let table = page.split("```text\n").nth(1).unwrap();
    let table = table.split("```").next().unwrap();
    let file = |name: &str| dir.join(name).to_str().unwrap().to_string();
    let (text, out) = (file("made up.txt"), file("lens.json"));
    std::fs::write(
        &text,
        table.replace("[各種データ]", "[各種データ]\n単位 1 mm"),
    )
    .unwrap();
    let (ok, o, err) = run(&["from-table", &text, "--out", &out, "--json"]);
    assert!(ok, "{err}");
    assert!(err.contains("was not read: 単位 1 mm"), "{err}");
    let o: serde_json::Value = serde_json::from_str(&o).unwrap();
    assert_eq!(o["states"], serde_json::json!(["無限遠", "近距離"]));
    for c in o["checks"].as_array().unwrap() {
        for x in c["items"].as_array().unwrap() {
            assert_eq!(x["differs"], false, "{x}");
        }
        assert!(
            c["paraxial_image_shift"].as_f64().unwrap().abs() < 0.02,
            "{c}"
        );
    }
    for state in ["無限遠", "近距離"] {
        let (ok, _, err) = run(&["spot", &out, "--state", state]);
        assert!(ok, "{err}");
    }
    // 絞りの印が無ければ、理由を出して断る
    std::fs::write(&text, table.replace("(絞り)", "")).unwrap();
    let (ok, _, err) = run(&["from-table", &text, "--out", &out]);
    assert!(!ok && err.contains("no aperture stop found"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn layout_and_rays_follow_the_state() {
    // 状態で群を動かすと、レイアウトの大きさと光線の交点が変わる
    let p = "examples/projects/P6_states_focus_group.json";
    let dir = std::env::temp_dir().join(format!("lensbench-state-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let layout = |st: Option<&str>| {
        let out = dir.join("a.svg").display().to_string();
        let mut a = vec![
            "layout",
            p,
            "--glass-dir",
            "tests/glass",
            "--out",
            &out,
            "--json",
        ];
        if let Some(s) = st {
            a.extend(["--state", s]);
        }
        let (ok, o, err) = run(&a);
        assert!(ok, "{err}");
        serde_json::from_str::<serde_json::Value>(&o).unwrap()
    };
    let b0 = layout(None)["bounds_mm"].clone();
    let b1 = layout(Some("near"))["bounds_mm"].clone();
    assert_ne!(b0, b1);
    let rays = |st: &str| {
        let (ok, o, err) = run(&[
            "rays",
            p,
            "--glass-dir",
            "tests/glass",
            "--pupil",
            "0,1",
            "--fields",
            "1",
            "--state",
            st,
        ]);
        assert!(ok, "{err}");
        o
    };
    assert_ne!(rays("far"), rays("near"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn layout_uses_catalog_lenses() {
    // カタログレンズの玉も --lens-catalog から引いて立体になる（P8: 単レンズと貼り合わせで 3 つ）
    let dir = std::env::temp_dir().join(format!("lensbench-cat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("a.step").display().to_string();
    let (ok, o, err) = run(&[
        "layout",
        "examples/projects/P8_catalog_two.json",
        "--glass-dir",
        "tests/glass",
        "--lens-catalog",
        "examples/lenses/LB",
        "--out",
        &out,
        "--json",
    ]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&o).unwrap();
    assert_eq!(v["solids"].as_array().unwrap().len(), 3, "{v}");
    let (ok, _, err) = run(&[
        "rays",
        "examples/projects/P8_catalog_two.json",
        "--glass-dir",
        "tests/glass",
        "--lens-catalog",
        "examples/lenses/LB",
        "--pupil",
        "0,1",
    ]);
    assert!(ok, "{err}");
    std::fs::remove_dir_all(&dir).ok();
}

/// SVG の注記の文字（中身と枠 [x0, y0, x1, y1]、SVG の座標で y は下向き）
fn note_texts(svg: &str) -> Vec<(String, [f64; 4])> {
    let g = svg.split("<g id=\"notes-text\"").nth(1).unwrap_or("");
    let g = g.split("</g>").next().unwrap_or("");
    let attr = |t: &str, k: &str| -> f64 {
        let i = t.find(&format!(" {k}=\"")).unwrap() + k.len() + 3;
        t[i..].split('"').next().unwrap().parse().unwrap()
    };
    g.split("<text")
        .skip(1)
        .map(|t| {
            let text = t
                .split('>')
                .nth(1)
                .unwrap()
                .split('<')
                .next()
                .unwrap()
                .to_string();
            let (x, y) = (attr(t, "x"), attr(t, "y"));
            let (h, w) = (attr(t, "font-size"), attr(t, "textLength"));
            (text, [x, y - h, x + w, y])
        })
        .collect()
}

/// 日本語の寸法の「全長」は、PNG でも □ にならない: 日本語のフォントがあればその字、無ければ英語の図と同じ字で書く
#[test]
fn layout_png_never_draws_missing_glyphs() {
    let dir = std::env::temp_dir().join(format!("lensbench-png-ja-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let draw = |lang: &str| {
        let out = dir.join(format!("{lang}.png"));
        let o = std::process::Command::new(env!("CARGO_BIN_EXE_lensbench"))
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .env("LENSBENCH_LANG", lang)
            .args(["layout", "examples/projects/P10_catalog_four.json"])
            .args(["--glass-dir", "tests/glass"])
            .args(["--lens-catalog", "examples/lenses"])
            .args(["--notes", "dims", "--out"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        std::fs::read(&out).unwrap()
    };
    let same = draw("ja") == draw("en");
    assert_eq!(same, lensbench_core::fonts::japanese().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn layout_notes_label_every_part_without_overlap() {
    // 部品の名前・型番と主な間隔の注記（折り返し・機構部品・カタログ品の例）。文字が重ならず、DXF は NOTES の層
    let dir = std::env::temp_dir().join(format!("lensbench-notes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cases: [(&str, &[&str]); 3] = [
        (
            "P10_catalog_four",
            &[
                "LB PCX-100",
                "LB ACH-45",
                "LB BCX-50",
                "Total track 130.00",
                // 絞りの前と後
                "40.00",
                "25.00",
            ],
        ),
        (
            "P19_tube_cage",
            &["L1", "tube: LB TUBE-25-30", "cage: LB CP-30", "50.00"],
        ),
        (
            "P20_mach_zehnder",
            &["BS1", "M1", "BS2", "Total track 170.00"],
        ),
    ];
    for (name, want) in cases {
        let svg = dir.join(format!("{name}.svg")).display().to_string();
        let (ok, _, err) = run(&[
            "layout",
            &format!("examples/projects/{name}.json"),
            "--glass-dir",
            "tests/glass",
            "--lens-catalog",
            "examples/lenses",
            "--notes",
            "all",
            "--out",
            &svg,
        ]);
        assert!(ok, "{name}: {err}");
        let texts = note_texts(&std::fs::read_to_string(&svg).unwrap());
        for w in want {
            assert!(
                texts.iter().any(|(t, _)| t == w),
                "{name}: {w} not in {texts:?}"
            );
        }
        for (i, (a, p)) in texts.iter().enumerate() {
            for (b, q) in &texts[i + 1..] {
                let apart = p[2] <= q[0] || q[2] <= p[0] || p[3] <= q[1] || q[3] <= p[1];
                assert!(apart, "{name}: {a} {p:?} overlaps {b} {q:?}");
            }
        }
    }
    // P10 のカタログ品は 4 つとも（ACH-45 は 2 つ。id が型番と違う 2 つ目は「id: 品」）注記される
    let svg = std::fs::read_to_string(dir.join("P10_catalog_four.svg")).unwrap();
    let n = note_texts(&svg)
        .iter()
        .filter(|(t, _)| t.starts_with("LB ") || t.contains(": LB "))
        .count();
    assert_eq!(n, 4);
    // 小数の桁と DXF・PNG
    let dxf = dir.join("a.dxf").display().to_string();
    let png = dir.join("a.png").display().to_string();
    let svg = dir.join("a.svg").display().to_string();
    for out in [&dxf, &png, &svg] {
        let (ok, _, err) = run(&[
            "layout",
            "examples/projects/P10_catalog_four.json",
            "--glass-dir",
            "tests/glass",
            "--lens-catalog",
            "examples/lenses",
            "--notes",
            "dims",
            "--note-digits",
            "1",
            "--note-size",
            "20",
            "--out",
            out,
        ]);
        assert!(ok, "{err}");
    }
    let d = std::fs::read_to_string(&dxf).unwrap();
    assert!(
        d.contains("NOTES") && d.contains("\nTEXT\n") && d.contains("25.0"),
        "DXF"
    );
    let texts = note_texts(&std::fs::read_to_string(&svg).unwrap());
    assert!(texts.iter().any(|(t, _)| t == "25.0"), "{texts:?}");
    assert!(
        !texts.iter().any(|(t, _)| t.starts_with("LB ")),
        "dims only: {texts:?}"
    );
    assert!(std::fs::metadata(&png).unwrap().len() > 1000);
    let (ok, _, err) = run(&[
        "layout",
        "examples/projects/P10_catalog_four.json",
        "--notes",
        "all",
        "--note-digits",
        "9",
        "--out",
        &svg,
    ]);
    assert!(!ok && err.contains("note_digits"), "{err}");
    let (ok, _, err) = run(&[
        "layout",
        "examples/projects/P10_catalog_four.json",
        "--notes",
        "bogus",
        "--out",
        &svg,
    ]);
    assert!(!ok, "{err}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn user_catalog_add_list_and_use() {
    let dir = std::env::temp_dir().join(format!("lb-cli-cat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cat = dir.join("my.json");
    let c = cat.to_str().unwrap();
    let add = |extra: &[&str]| {
        let mut a = vec!["catalog-add", c, "--glass-dir", "tests/glass", "--json"];
        a.extend(extra);
        run(&a)
    };
    let (ok, _, err) = add(&["--name", "L2", "--from", ZMX, "--lens", "2"]);
    assert!(ok, "{err}");
    let p6 = "examples/projects/P6_states_focus_group.json";
    let (ok, _, err) = add(&["--name", "front", "--from", p6, "--block", "front"]);
    assert!(ok, "{err}");
    // 同じ名前は --replace なしではエラー、--lens と --block は 1 つだけ
    let (ok, _, err) = add(&["--name", "L2", "--from", ZMX, "--lens", "1"]);
    assert!(!ok && err.contains("--replace"), "{err}");
    let (ok, _, _) = add(&["--name", "x", "--from", ZMX]);
    assert!(!ok);
    let (ok, out, err) = run(&["catalog-list", c, "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let names: Vec<&str> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["L2", "front"]);
    // 保存した玉を別のプロジェクトで使う
    let proj = dir.join("p.json");
    std::fs::write(
        &proj,
        r#"{"glass_catalogs": [], "wavelengths": [{"um": 0.5875618}], "aperture": {"type": "epd", "value": 4},
            "blocks": [{"type": "stop"}, {"type": "air", "t": 2}, {"type": "import", "source": {"user": {"path": "my.json", "item": "L2"}}}, {"type": "air", "t": 30}]}"#,
    )
    .unwrap();
    let (ok, out, err) = run(&[
        "info",
        proj.to_str().unwrap(),
        "--glass-dir",
        "tests/glass",
        "--json",
    ]);
    std::fs::remove_dir_all(&dir).ok();
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["effl"].as_f64().unwrap().is_finite());
}

#[test]
fn thread_count_does_not_change_the_results() {
    let out = |th: &str| {
        let (ok, out, err) = run(&[
            "wavefront",
            ZMX,
            "--glass-dir",
            "tests/glass",
            "--json",
            "--threads",
            th,
        ]);
        assert!(ok, "{err}");
        out
    };
    let one = out("1");
    assert_eq!(one, out("4"));
    assert_eq!(one, out("0"));
}

/// 系ファイル: convert で書き出し、読み直した系の解析が同じ、--save の JSON に版と系の hash
#[test]
fn convert_to_system_file() {
    let dir = std::env::temp_dir().join(format!("lb_cli_sysfile_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a0.json");
    let fs = f.to_str().unwrap();
    let (ok, out, err) = run(&[
        "convert",
        ZMX,
        "--glass-dir",
        "tests/glass",
        "-o",
        fs,
        "--json",
    ]);
    assert!(ok, "{err}");
    let c: serde_json::Value = serde_json::from_str(&out).unwrap();
    let h = c["system_hash"].as_str().unwrap().to_string();
    assert!(h.starts_with("sha256:"));
    let spot = |file: &str, extra: &[&str]| {
        let mut a = vec!["spot", file, "--glass-dir", "tests/glass", "--json"];
        a.extend_from_slice(extra);
        let (ok, out, err) = run(&a);
        assert!(ok, "{err}");
        serde_json::from_str::<serde_json::Value>(&out).unwrap()
    };
    assert_eq!(spot(ZMX, &[])["spot"], spot(fs, &[])["spot"]);
    // 系ファイルはガラスを名前と hash で持つ。フォルダに無ければ同梱のカタログで開き、注意（渡し方の案内・hash の違い）を出す
    let (ok, _, err) = run(&["info", fs, "--json"]);
    assert!(
        ok && err.contains("built-in catalog")
            && err.contains("--glass-dir")
            && err.contains("differs from when the file was saved"),
        "{err}"
    );
    let (ok, out, err) = run(&["info", fs, "--glass-dir", "tests/glass", "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["system_hash"].as_str().unwrap(), h);
    let saved = dir.join("spot.json");
    spot(fs, &["--save", saved.to_str().unwrap()]);
    let s: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&saved).unwrap()).unwrap();
    assert_eq!(s["provenance"]["system_hash"].as_str().unwrap(), h);
    // --state は系ファイルでは使えない
    let (ok, _, _) = run(&["info", fs, "--glass-dir", "tests/glass", "--state", "x"]);
    assert!(!ok);
    // フォルダの無いファイル名（`info a0.json`）でも、同じフォルダのカタログを見つける
    for c in v_catalogs(fs) {
        std::fs::copy(
            format!(
                "{root}/tests/glass/{c}.AGF",
                root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..")
            ),
            dir.join(format!("{c}.AGF")),
        )
        .unwrap();
    }
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(&dir)
        .args(["info", "a0.json", "--json"])
        .env_remove("LENSBENCH_GLASSCAT")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["system_hash"].as_str().unwrap(), h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 系ファイルの `glass_catalogs` のカタログの名前
fn v_catalogs(file: &str) -> Vec<String> {
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    v["system"]["glass_catalogs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn tolerance_monte_carlo() {
    // モンテカルロ公差: 種が同じなら同じ結果、最も悪い試行の系を書き出せる
    const C0: &str = "tests/refs/C0/system.zmx";
    let dir = std::env::temp_dir().join(format!("lb-tol-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let worst = dir.join("worst.json");
    let csv = dir.join("comp.csv");
    let args = |seed: &str| -> Vec<String> {
        [
            "tolerance",
            C0,
            "--glass-dir",
            "tests/glass",
            "--json",
            "--trials",
            "5",
            "--seed",
            seed,
            "--set",
            r#"{"preset":"precision","compensators":["6.t"],"method":"full"}"#,
            "--out",
            worst.to_str().unwrap(),
            "--comp-csv",
            csv.to_str().unwrap(),
        ]
        .iter()
        .map(|x| x.to_string())
        .collect()
    };
    let go = |seed: &str| -> serde_json::Value {
        let a = args(seed);
        let a: Vec<&str> = a.iter().map(|x| x.as_str()).collect();
        let (ok, out, err) = run(&a);
        assert!(ok, "{err}");
        serde_json::from_str(&out).unwrap()
    };
    let a = go("9");
    let b = go("9");
    assert_eq!(a["cdf"], b["cdf"]);
    assert_eq!(a["trials"], 5);
    assert!(a["sensitivity"].as_array().unwrap().len() > 10);
    assert_eq!(a["compensators"][0]["name"], "6.t");
    assert!(worst.exists());
    // 試行ごとの補償子の CSV（見出し＋試行の数の行、値は結果の values と同じ）
    let t = std::fs::read_to_string(&csv).unwrap();
    let lines: Vec<&str> = t.lines().collect();
    assert_eq!(lines[0], "trial,merit,6.t");
    assert_eq!(lines.len(), 6);
    let x: f64 = lines[1].split(',').nth(2).unwrap().parse().unwrap();
    assert_eq!(Some(x), a["compensators"][0]["values"][0].as_f64());
    // 書き出した系を読み直して評価できる
    let (ok, _, err) = run(&[
        "info",
        worst.to_str().unwrap(),
        "--glass-dir",
        "tests/glass",
    ]);
    assert!(ok, "{err}");
    // --results: 評価を JSONL に書き、もう一度回すとファイルから読んで同じ結果（試行を足しても続きから）
    let res = dir.join("r.jsonl");
    let with_results = |trials: &str| -> serde_json::Value {
        let mut a = args("9");
        a[6] = trials.to_string();
        a.extend(["--results".to_string(), res.to_str().unwrap().to_string()]);
        let a: Vec<&str> = a.iter().map(|x| x.as_str()).collect();
        let (ok, out, err) = run(&a);
        assert!(ok, "{err}");
        serde_json::from_str(&out).unwrap()
    };
    assert_eq!(with_results("5")["cdf"], a["cdf"]);
    let n5 = std::fs::read_to_string(&res).unwrap().lines().count();
    assert_eq!(with_results("5")["cdf"], a["cdf"]);
    assert_eq!(std::fs::read_to_string(&res).unwrap().lines().count(), n5);
    assert_eq!(with_results("7")["trials"], 7);
    assert_eq!(
        std::fs::read_to_string(&res).unwrap().lines().count(),
        n5 + 2
    );
    // 設定の誤り
    let (ok, _, err) = run(&[
        "tolerance",
        C0,
        "--glass-dir",
        "tests/glass",
        "--set",
        r#"{"preset":"x"}"#,
    ]);
    assert!(!ok && err.contains("tolerance set"), "{err}");
}

/// --save の中身は --json の有無によらず同じ全体（画面用の間引きは表示だけ）
#[test]
fn tolerance_save_is_full_without_json() {
    const C0: &str = "tests/refs/C0/system.zmx";
    let dir = std::env::temp_dir().join(format!("lb-tol-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.json"), dir.join("b.json"));
    for (p, json) in [(&a, false), (&b, true)] {
        let mut args = vec![
            "tolerance",
            C0,
            "--glass-dir",
            "tests/glass",
            "--trials",
            "4",
            "--seed",
            "3",
            "--save",
            p.to_str().unwrap(),
        ];
        if json {
            args.push("--json");
        }
        let (ok, _, err) = run(&args);
        assert!(ok, "{err}");
    }
    let rd = |p: &std::path::Path| -> serde_json::Value {
        let mut v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        v.as_object_mut().unwrap().remove("provenance");
        v
    };
    let (va, vb) = (rd(&a), rd(&b));
    assert!(va.get("cdf").is_some() && va.get("merit_values").is_some());
    assert!(va["sensitivity"].as_array().unwrap().len() > 10);
    assert_eq!(va, vb);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// アフォーカル像空間の系では mtf-focus・mtf-field・rms の単位の表示も角度の単位
#[test]
fn afocal_units() {
    let dir = std::env::temp_dir().join(format!("lb-afocal-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("tel.zmx");
    std::fs::write(
        &f,
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 2 1 0 0 1\n\
XFLN 0 0\nYFLN 0 0.5\nFWGN 1 1\nWAVM 1 0.55 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE PARAXIAL\n  PARM 1 50\n  DISZ 75\nSURF 2\n  TYPE PARAXIAL\n  PARM 1 25\n  DISZ 20\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
    )
    .unwrap();
    let f = f.to_str().unwrap();
    let unit = |args: &[&str]| -> String {
        let mut a = args.to_vec();
        a.insert(1, f);
        a.push("--json");
        let (ok, out, err) = run(&a);
        assert!(ok, "{args:?}: {err}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        v["unit"].as_str().unwrap().to_string()
    };
    let mtf = unit(&["mtf", "--freqs", "1"]);
    assert_ne!(mtf, "cycles/mm");
    assert_eq!(unit(&["mtf-focus", "--freqs", "1"]), mtf);
    assert_eq!(unit(&["mtf-field", "--freqs", "1"]), mtf);
    assert_ne!(unit(&["rms"]), "lens");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 負の数を値として受ける（--dist -5、--center -1,2）
#[test]
fn negative_numbers_are_values() {
    let (ok, _, err) = run(&[
        "pop",
        ZMX,
        "--glass-dir",
        "tests/glass",
        "--dist",
        "-5",
        "--center",
        "-0.1,0",
        "--json",
    ]);
    assert!(ok, "{err}");
}

#[test]
fn coat_design_fits_a_reflectance_curve_and_writes_a_stack() {
    // 1/4 波長の MgF2 1 層（n 1.38、基板 1.52）の垂直入射の反射率を、材料 L から当てはめる
    let dir = std::env::temp_dir().join(format!("lensbench-coat-design-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("m.dat"), "MATE L\n0.3 1.38 0\n2.0 1.38 0\n").unwrap();
    let (n0, n1, ns, d) = (1.0f64, 1.38f64, 1.52f64, 0.55 / (4.0 * 1.38));
    let mut csv = String::from("wl_nm,value_pct\n");
    for i in 0..=40 {
        let wl = 0.45 + 0.2 * i as f64 / 40.0;
        let ph = 2.0 * std::f64::consts::PI * n1 * d / wl;
        let (r1, r2) = ((n0 - n1) / (n0 + n1), (n1 - ns) / (n1 + ns));
        let num = r1 * r1 + r2 * r2 + 2.0 * r1 * r2 * (2.0 * ph).cos();
        let den = 1.0 + r1 * r1 * r2 * r2 + 2.0 * r1 * r2 * (2.0 * ph).cos();
        csv += &format!("{},{}\n", wl * 1e3, 100.0 * num / den);
    }
    std::fs::write(dir.join("c.csv"), csv).unwrap();
    let out = dir.join("X.lbcs");
    let (ok, o, err) = run(&[
        "coat-design",
        dir.join("c.csv").to_str().unwrap(),
        "--name",
        "X",
        "--materials",
        "L",
        "--substrate",
        "1.52",
        "--coating-file",
        dir.join("m.dat").to_str().unwrap(),
        "--layers",
        "1..2",
        "--starts",
        "4",
        "--out",
        out.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&o).unwrap();
    assert!(v["max_err"].as_f64().unwrap() < 1e-7, "{v}");
    assert_eq!(v["layers"].as_array().unwrap().len(), 1, "{v}");
    assert!(
        (v["layers"][0]["d_um"].as_f64().unwrap() - d).abs() < 1e-5,
        "{v}"
    );
    let txt = std::fs::read_to_string(&out).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert!(txt.contains("COAT X\nL "), "{txt}");
}

/// 周波数を省いたときの上限と分割数（--max-freq・--freq-steps）。--freqs とは一緒に使えない
#[test]
fn mtf_max_freq_steps() {
    let g = ["--glass-dir", "tests/glass", "--field", "1", "--json"];
    for cmd in ["mtf", "geo-mtf"] {
        let mut a = vec![cmd, ZMX, "--max-freq", "40", "--freq-steps", "4"];
        a.extend(g);
        let (ok, out, err) = run(&a);
        assert!(ok, "{cmd}: {err}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        let key = if cmd == "mtf" { "mtf" } else { "geometric_mtf" };
        assert_eq!(
            v[key][0]["freqs"],
            serde_json::json!([0.0, 10.0, 20.0, 30.0, 40.0]),
            "{cmd}"
        );
    }
    let mut a = vec!["mtf", ZMX, "--freqs", "10", "--max-freq", "40"];
    a.extend(g);
    assert!(!run(&a).0);
}

/// 終了コードは誤りの種類で分かれ、案内が付く
#[test]
fn exit_codes_by_kind() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let code_in = |lang: &str, args: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
            .current_dir(root)
            .args(args)
            .env_remove("LENSBENCH_GLASSCAT")
            .env("LENSBENCH_LANG", lang)
            .output()
            .unwrap();
        (
            o.status.code(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        )
    };
    let code = |args: &[&str]| code_in("en", args);
    // 引数の誤り（clap・値の検査）は 2。clap の誤りは英語、日本語の表示では訳す
    let (c, err) = code(&["spot", ZMX, "--bogus"]);
    assert_eq!(c, Some(2), "{err}");
    assert!(err.contains("unexpected argument '--bogus'"), "{err}");
    let (c, err) = code_in("ja", &["spot", ZMX, "--bogus"]);
    assert_eq!(c, Some(2), "{err}");
    assert!(
        err.contains("知らない引数 --bogus") && err.contains("案内:"),
        "{err}"
    );
    let (c, err) = code(&[
        "optimize",
        ZMX,
        "--glass-dir",
        "tests/glass",
        "--var",
        "8.t",
        "--merit",
        "x",
    ]);
    // 選べる値は clap が確かめる（設定の型の綴り）
    assert_eq!(c, Some(2), "{err}");
    assert!(
        err.contains("spot, wavefront, none") && err.contains("--help"),
        "{err}"
    );
    // zoom の --method・DLS の --gtol の誤りも使い方の誤り（選択肢は clap が出す）
    let zoom = |extra: &[&str]| {
        let mut a = vec![
            "zoom",
            "examples/projects/P17_zoom_three_groups.json",
            "--glass-dir",
            "tests/glass",
            "--var",
            "G2.shift",
        ];
        a.extend_from_slice(extra);
        a.iter().map(|s| s.to_string()).collect::<Vec<_>>()
    };
    let z = zoom(&["--method", "foo"]);
    let (c, err) = code(&z.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(c, Some(2), "{err}");
    assert!(err.contains("penalty") && err.contains("lagrange"), "{err}");
    let z = zoom(&["--gtol=-1"]);
    let (c, err) = code(&z.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(c, Some(2), "{err}");
    assert!(err.contains("must be 0 or more"), "{err}");
    let (c, err) = code_in("ja", &z.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(c, Some(2), "{err}");
    assert!(err.contains("0 以上に"), "{err}");
    let (c, err) = code(&[
        "optimize",
        ZMX,
        "--glass-dir",
        "tests/glass",
        "--var",
        "8.t",
        "--gtol",
        "x",
    ]);
    assert_eq!(c, Some(2), "{err}");
    // ファイルが無いのは 3
    let (c, err) = code(&["info", "no/such.zmx"]);
    assert_eq!(c, Some(3), "{err}");
    assert!(err.contains("hint:"), "{err}");
    // 未対応は 4
    let dir = std::env::temp_dir().join(format!("lb-exit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ni = dir.join("unit.zmx");
    std::fs::write(
        &ni,
        "VERS 190513 80 123457\nMODE SEQ\nUNIT FURLONG X W X CM MR CPMM\nSURF 0\n  DISZ INFINITY\nSURF 1\n  STOP\n  DISZ 10\nSURF 2\n",
    )
    .unwrap();
    let (c, err) = code(&["info", ni.to_str().unwrap()]);
    assert_eq!(c, Some(4), "{err}");
    std::fs::remove_dir_all(&dir).ok();
    // 系の不正は 1（ガラスが無いときは渡し方の案内が文に入る。同梱にも無いカタログ）
    let dir = std::env::temp_dir().join(format!("lb-exit-glass-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let ng = dir.join("glass.zmx");
    std::fs::write(
        &ng,
        "VERS 190513 80 123457\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nWAVM 1 0.5876 1\nGCAT NOSUCHCAT\nSURF 0\n  DISZ INFINITY\nSURF 1\n  STOP\n  DISZ 5\n  GLAS N-BK7 0 0 1.5 40 0 0 0 0 0 0\nSURF 2\n  DISZ 10\nSURF 3\n",
    )
    .unwrap();
    let (c, err) = code(&["spot", ng.to_str().unwrap()]);
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(c, Some(1), "{err}");
    assert!(err.contains("--glass-dir"), "{err}");
}

/// `help --json` は clap の定義（登録簿の解析も）と終了コードの表を出す（マニュアルの CLI のページの元）
#[test]
fn help_json_lists_commands() {
    let (ok, out, err) = run(&["help", "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let subs = v["subcommands"].as_array().unwrap();
    assert!(subs.iter().any(|s| s["name"] == "mtf-focus"));
    assert!(v["exit_codes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["code"] == 4));
    // ふつうの help はそのまま
    let (ok, out, _) = run(&["help", "spot"]);
    // exe の名前は OS で違う（Windows は lensbench.exe）
    assert!(
        ok && out.contains("Usage: lensbench") && out.contains(" spot [OPTIONS]"),
        "{out}"
    );
    // help --json の使い方の行は exe の名前によらず lensbench（マニュアルに lensbench.exe を出さない）
    let spot = subs.iter().find(|s| s["name"] == "spot").unwrap();
    assert!(
        spot["usage"]
            .as_str()
            .unwrap()
            .starts_with("lensbench spot "),
        "{}",
        spot["usage"]
    );
}

/// 解析の設定を JSON のファイルで渡せる。コマンド行で明示した旗がファイルより優先し、旗の既定値は
/// ファイルを上書きしない
#[test]
fn params_file_and_flags() {
    let dir = std::env::temp_dir().join(format!("lb-params-file-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("zernike.json");
    std::fs::write(&f, r#"{"terms": 16, "field": 2}"#).unwrap();
    let f = f.to_str().unwrap();
    let base = ["zernike", ZMX, "--glass-dir", "tests/glass", "--json"];
    let terms = |args: &[&str]| -> serde_json::Value {
        let (ok, out, err) = run(args);
        assert!(ok, "{err}");
        serde_json::from_str(&out).unwrap()
    };
    let by_flags = terms(&[&base[..], &["--terms", "16", "--field", "2"]].concat());
    let by_file = terms(&[&base[..], &["--params-file", f]].concat());
    assert_eq!(by_flags, by_file);
    let over = terms(
        &[
            &base[..],
            &["--params-file", f, "--terms", "9", "--field", "2"],
        ]
        .concat(),
    );
    let nine = terms(&[&base[..], &["--terms", "9", "--field", "2"]].concat());
    assert_eq!(over, nine);
    assert_ne!(over, by_file);
    // 知らない鍵・オブジェクトでない JSON は誤り
    std::fs::write(dir.join("bad.json"), r#"{"no_such_key": 1}"#).unwrap();
    let (ok, _, _) = run(&[
        &base[..],
        &["--params-file", dir.join("bad.json").to_str().unwrap()],
    ]
    .concat());
    assert!(!ok);
    std::fs::write(dir.join("list.json"), "[1]").unwrap();
    let (ok, _, err) = run(&[
        &base[..],
        &["--params-file", dir.join("list.json").to_str().unwrap()],
    ]
    .concat());
    assert!(!ok && err.contains("JSON object"), "{err}");
    std::fs::remove_dir_all(&dir).ok();
}

/// 既定が真の旗は `=false` で切れ、設定のファイルの false と同じになる（値を取らない旗では既定の真を切れなかった）
#[test]
fn flags_on_by_default_turn_off_with_false() {
    let dir = std::env::temp_dir().join(format!("lb-flag-false-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("keep.json");
    std::fs::write(&f, r#"{"remove_vignetting_factors": false, "points": 5}"#).unwrap();
    let base = [
        "relative-illumination",
        "tests/refs/A6/system.zmx",
        "--glass-dir",
        "tests/glass",
        "--json",
    ];
    let ri = |args: &[&str]| -> serde_json::Value {
        let (ok, out, err) = run(&[&base[..], args].concat());
        assert!(ok, "{err}");
        serde_json::from_str(&out).unwrap()
    };
    let replaced = ri(&["--points", "5"]);
    assert_eq!(
        ri(&["--points", "5", "--remove-vignetting-factors"]),
        replaced
    );
    assert_eq!(
        ri(&["--points", "5", "--remove-vignetting-factors=true"]),
        replaced
    );
    let kept = ri(&["--points", "5", "--remove-vignetting-factors=false"]);
    assert_ne!(kept, replaced);
    assert_eq!(ri(&["--params-file", f.to_str().unwrap()]), kept);
    // 値は = で付ける（後ろの位置引数を値と取り違えない）
    let (ok, _, _) = run(&[&base[..], &["--remove-vignetting-factors", "false"]].concat());
    assert!(!ok);
    std::fs::remove_dir_all(&dir).ok();
}

/// 既定が真の旗の --help: 使い方は `[=<true|false>]` で示し、説明は日本語の表示でも訳す（英語の説明に文を足さない）
#[test]
fn flags_on_by_default_help_is_translated() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    for name in ["relative-illumination", "vignetting"] {
        let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
            .current_dir(root)
            .args([name, "--help"])
            .env("LENSBENCH_LANG", "ja")
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&o.stdout);
        let line = out
            .lines()
            .skip_while(|l| !l.contains("--remove-vignetting-factors"))
            .take(2)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(line.contains("[=<true|false>]"), "{name}: {line}");
        assert!(line.contains("ケラレ係数"), "{name}: {line}");
        assert!(!line.contains("Replace the vignetting"), "{name}: {line}");
    }
}

/// exe の隣に catalogs/glass がある配置なら、--glass-dir なしでもそこのカタログを使う（同梱の屈折率だけのカタログの注意が出ない）
#[test]
fn glass_catalogs_next_to_the_exe_are_used() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let exe = std::path::Path::new(env!("CARGO_BIN_EXE_lensbench"));
    // 写さずにハードリンクにする（同じファイルシステムの target の中に置く）。写すと、書き込みの間に並行の試験が起こした
    // 子プロセスに書き込み用の口が残り、その間の起動が「Text file busy」で断られることがある
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("lb_exe_glass_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let copy = dir.join(exe.file_name().unwrap());
    std::fs::hard_link(exe, &copy).unwrap();
    let info = || {
        let o = Command::new(&copy)
            .current_dir(root)
            .args(["info", ZMX])
            .env_remove("LENSBENCH_GLASSCAT")
            .output()
            .unwrap();
        assert!(o.status.success());
        String::from_utf8_lossy(&o.stderr).into_owned()
    };
    // catalogs/glass が無ければ同梱のカタログを使ったと知らせる
    let err = info();
    assert!(err.contains("built-in catalog"), "{err}");
    let g = dir.join("catalogs").join("glass");
    std::fs::create_dir_all(&g).unwrap();
    for f in ["SCHOTT.AGF", "OHARA.AGF"] {
        std::fs::copy(format!("{root}/tests/glass/{f}"), g.join(f)).unwrap();
    }
    let err = info();
    std::fs::remove_dir_all(&dir).ok();
    assert!(!err.contains("built-in catalog"), "{err}");
}

#[test]
fn coat_from_layers_writes_lbcm4() {
    let dir = std::env::temp_dir().join(format!("lensbench-cli-cfl-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("BS3.lbcb");
    let o = out.to_str().unwrap();
    let (ok, js, err) = run(&[
        "coat-from-layers",
        "tests/splitter/LBBS.DAT",
        "--coat",
        "BS3",
        "-o",
        o,
        "--mirror-ref",
        "1.0",
        "--json",
    ]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&js).unwrap();
    let m = &v["models"][0];
    assert_eq!(m["coat"], "BS3");
    for k in ["err_wave", "err_beta", "mirror_err_wave", "mirror_err_beta"] {
        assert!(m[k].as_f64().unwrap() <= 1e-5, "{k} {m}");
    }
    assert!(m["mirror_wavelengths"].as_u64().unwrap() > 0);
    let b = std::fs::read(&out).unwrap();
    assert!(b.starts_with(b"LBCM 4\n"));
    // 書いたモデルは coat-compact でそのまま読める
    let (ok, _, err) = run(&[
        "coat-compact",
        o,
        "-o",
        dir.join("c.lbcb").to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    assert_eq!(m["converged"], true);
    // 細かくし直す回数の上限で届かなければ警告し、JSON にも出す
    let (ok, js, err) = run(&[
        "coat-from-layers",
        "tests/splitter/LBBS.DAT",
        "--coat",
        "BS3",
        "-o",
        o,
        "--tol",
        "1e-14",
        "--max-refine",
        "0",
        "--json",
    ]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&js).unwrap();
    assert_eq!(v["models"][0]["converged"], false);
    assert!(err.contains("--max-refine"), "{err}");
    // 無いコーティングは誤り
    let (ok, _, err) = run(&[
        "coat-from-layers",
        "tests/splitter/LBBS.DAT",
        "--coat",
        "NONE",
        "-o",
        o,
    ]);
    assert!(!ok && err.contains("NONE"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// --zmx-tol・--zmx-merit: .zmx の公差の行と評価関数（RSCE 3 行）をそのまま使う。公称（補償子 8.t を合わせた後）は
/// OpticStudio 2026 R1.01 の Sensitivity・Optimize All (DLS) の 0.0163612（tests/tolerance_os/A0/os.json の R1）
#[test]
fn tolerance_zmx_rows() {
    let (ok, out, err) = run(&[
        "tolerance",
        "tests/tolerance_os/A0/system.zmx",
        "--glass-dir",
        "tests/glass",
        "--zmx-tol",
        "--zmx-merit",
        "--trials",
        "0",
        "--set",
        r#"{"method":"full"}"#,
        "--json",
    ]);
    assert!(ok, "{err}");
    // 注意は、この系のソルブを試行ごとに解き直すことの 1 つだけ（読めない行の注意は無い）
    let warned: Vec<&str> = err.lines().filter(|l| l.contains("warning")).collect();
    assert_eq!(warned.len(), 1, "{err}");
    assert!(
        warned[0].contains("thickness solve marginal_height")
            && warned[0].contains("solved again in every trial"),
        "{err}"
    );
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let n = v["nominal"]["merit"].as_f64().unwrap();
    assert!((n - 0.0163612).abs() < 1e-7, "{n}");
    let sens = v["sensitivity"].as_array().unwrap();
    assert_eq!(sens.len(), 36);
    // TRAD 1 0 の −側は OpticStudio で 0.01645965
    let t = sens.iter().find(|x| x["label"] == "TRAD 1 0").unwrap();
    assert!(
        (t["merit_lo"].as_f64().unwrap() - 0.01645965).abs() < 1e-7,
        "{t}"
    );
    // .zmx でないファイル
    let (ok, _, err) = run(&[
        "tolerance",
        "examples/projects/P8_catalog_two.json",
        "--glass-dir",
        "tests/glass",
        "--lens-catalog",
        "examples/lenses/LB",
        "--zmx-tol",
    ]);
    assert!(!ok && err.contains("--zmx-tol needs a .zmx file"), "{err}");
}

/// --compare: 相手の系でも同じ設定で計算し、結果の JSON に相手の値（_other）と差（_diff = 今 − 相手）を並べる。--plot は
/// 相手を重ね、色の図は相手と差の見方を足す
#[test]
fn compare_puts_the_other_and_the_difference() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let dir = std::env::temp_dir().join(format!("lensbench-compare-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // A0 の 1 面の厚さを変えた系（.zmx は UTF-16LE）
    let b = std::fs::read(format!("{root}/{ZMX}")).unwrap();
    let u: Vec<u16> = b[2..]
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let text = String::from_utf16_lossy(&u).replace("DISZ 5.7999999999999998", "DISZ 4.5");
    let other = dir.join("b.zmx");
    std::fs::write(&other, text).unwrap();
    let other = other.display().to_string();
    let g = ["--glass-dir", "tests/glass"];
    let (ok, out, err) = run(&[&["zernike", ZMX, "--json", "--compare", &other], &g[..]].concat());
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["compare"]["with"], "b.zmx");
    let r = &v["zernike"][0];
    let (a, o, d) = (&r["coef"], &r["coef_other"], &r["coef_diff"]);
    let n = a.as_array().unwrap().len();
    assert!(n > 0);
    for k in 0..n {
        let want = a[k].as_f64().unwrap() - o[k].as_f64().unwrap();
        assert!((d[k].as_f64().unwrap() - want).abs() < 1e-12);
    }
    assert!(r["rms_fit_diff"].as_f64().unwrap().abs() > 0.0);
    // 相手が無ければ今まで通り
    let (ok, plain, _) = run(&[&["zernike", ZMX, "--json"], &g[..]].concat());
    assert!(ok);
    let p: serde_json::Value = serde_json::from_str(&plain).unwrap();
    assert!(p.get("compare").is_none() && p["zernike"][0].get("coef_diff").is_none());
    // 図: 波面は視野ごとに今・相手・差
    let f = dir.join("wf.svg").display().to_string();
    let (ok, _, err) = run(&[
        &["wavefront", ZMX, "--compare", &other, "--plot", &f],
        &g[..],
    ]
    .concat());
    assert!(ok, "{err}");
    let svg = std::fs::read_to_string(&f).unwrap();
    assert!(
        svg.contains("difference from b.zmx") && svg.contains("Δ Wavefront"),
        "{svg}"
    );
    // 読めない相手は誤り
    let (ok, _, err) = run(&[&["zernike", ZMX, "--compare", "nope.zmx"], &g[..]].concat());
    assert!(!ok && err.contains("nope.zmx"), "{err}");
    std::fs::remove_dir_all(&dir).ok();
}

/// --compare の横軸: 焦点距離の違う系どうしの mtf（周波数は遮断周波数から自動）は、相手を今の周波数で計算し直して引く。
/// 両方を今の周波数で回して引いた値と合う（番号どうしの差にしない）
#[test]
fn compare_interpolates_a_different_axis() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let dir = std::env::temp_dir().join(format!("lensbench-compare-axis-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let b = std::fs::read(format!("{root}/{ZMX}")).unwrap();
    let u: Vec<u16> = b[2..]
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    // 1 面の曲率を 5% 強く（焦点距離・F 値が変わる）
    let text = String::from_utf16_lossy(&u).replace(
        "CURV 4.237288135593220151E-02",
        "CURV 4.449152542372881E-02",
    );
    let other = dir.join("b.zmx");
    std::fs::write(&other, text).unwrap();
    let other = other.display().to_string();
    let g = ["--glass-dir", "tests/glass", "--json"];
    let get = |args: &[&str]| -> serde_json::Value {
        let (ok, out, err) = run(&[args, &g[..]].concat());
        assert!(ok, "{err}");
        serde_json::from_str(&out).unwrap()
    };
    let m = get(&["mtf", ZMX, "--compare", &other]);
    // 視野ごとに周波数が違う（2 つ目の視野で見る）。周波数そのものの差は出さない
    let r = &m["mtf"][1];
    assert!(r.get("freqs_diff").is_none());
    let freqs: Vec<String> = r["freqs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap().to_string())
        .collect();
    let fl = freqs.join(",");
    let a = get(&["mtf", ZMX, "--freqs", &fl]);
    let o = get(&["mtf", &other, "--freqs", &fl]);
    let (d, ta, tb) = (
        r["tangential_diff"].as_array().unwrap(),
        a["mtf"][1]["tangential"].as_array().unwrap(),
        o["mtf"][1]["tangential"].as_array().unwrap(),
    );
    let mut n = 0;
    for k in 0..d.len() {
        let Some(dk) = d[k].as_f64() else { continue };
        let want = ta[k].as_f64().unwrap() - tb[k].as_f64().unwrap();
        // 視野ごとの横軸で丸めだけ違う点（横軸の幅の compare::NEAR 以内）は 1 つにまとめて相手を計算するので、
        // その点の相手の値は補間になる（ずれ × MTF の傾きの分だけ違う。数 1e-8）
        assert!((dk - want).abs() < 1e-6, "{k}: {dk} {want}");
        n += 1;
    }
    assert_eq!(n, d.len());
    std::fs::remove_dir_all(&dir).ok();
}

/// --compare: 同じファイル名の相手は親のフォルダで見分け（compare.with）、横軸そのものは同じでも差を出さない
#[test]
fn compare_names_and_axis_without_difference() {
    let g = ["--glass-dir", "tests/glass", "--json"];
    let get = |args: &[&str]| -> serde_json::Value {
        let (ok, out, err) = run(&[args, &g[..]].concat());
        assert!(ok, "{err}");
        serde_json::from_str(&out).unwrap()
    };
    let v = get(&[
        "zernike",
        ZMX,
        "--field",
        "1",
        "--compare",
        "tests/refs/C0/system.zmx",
    ]);
    assert_eq!(v["compare"]["with"], "C0/system.zmx");
    let v = get(&["mtf", ZMX, "--field", "1", "--compare", ZMX]);
    assert_eq!(v["compare"]["with"], "system.zmx");
    let r = &v["mtf"][0];
    assert!(r.get("freqs_diff").is_none(), "{r}");
    assert!(r.get("tangential_diff").is_some(), "{r}");
}

/// optimize の --term の目標は、結果の JSON にも --out の .zmx の評価関数の行にも残る
#[test]
fn optimize_keeps_term_targets_in_the_output() {
    let dir = std::env::temp_dir().join(format!("lensbench-opt-target-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("x.zmx");
    let (ok, o, err) = run(&[
        "optimize",
        ZMX,
        "--glass-dir",
        "tests/glass",
        "--var",
        "1.c",
        "--var",
        "2.c",
        "--term",
        r#"{"type":"paraxial","q":"efl","target":50,"weight":10}"#,
        "--iters",
        "3",
        "--json",
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    let o: serde_json::Value = serde_json::from_str(&o).unwrap();
    assert_eq!(o["terms"][0]["term"]["target"], 50.0, "{o}");
    // 書いた .zmx は UTF-16（OpticStudio と同じ）
    let b = std::fs::read(&out).unwrap();
    let u: Vec<u16> = b
        .strip_prefix(&[0xff, 0xfe])
        .unwrap_or(&b)
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let zmx = String::from_utf16_lossy(&u);
    let effl: Vec<&str> = zmx
        .lines()
        .find(|l| l.trim_start().starts_with("EFFL "))
        .unwrap_or_else(|| panic!("{zmx}"))
        .split_whitespace()
        .collect();
    // EFFL の行: 目標と重み
    assert_eq!(
        (
            effl[7].parse::<f64>().unwrap(),
            effl[8].parse::<f64>().unwrap()
        ),
        (50.0, 10.0),
        "{effl:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// tolerance・swap は --spec が無ければプロジェクトの design の設定を使う（--set・--trials が上書き）
#[test]
fn tolerance_and_swap_read_the_project_design() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let dir = std::env::temp_dir().join(format!("lensbench-design-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{root}/examples/projects/P8_catalog_two.json")).unwrap(),
    )
    .unwrap();
    v["design"] = serde_json::json!({ "tolerance": { "trials": 3, "seed": 7 } });
    let f = dir.join("p.json");
    std::fs::write(&f, v.to_string()).unwrap();
    let f = f.to_str().unwrap();
    let tol = |extra: &[&str]| {
        let mut a = vec![
            "tolerance",
            f,
            "--glass-dir",
            "tests/glass",
            "--lens-catalog",
            "examples/lenses/LB",
            "--json",
        ];
        a.extend_from_slice(extra);
        let (ok, out, err) = run(&a);
        assert!(ok, "{err}");
        serde_json::from_str::<serde_json::Value>(&out).unwrap()
    };
    let r = tol(&[]);
    assert_eq!(
        (r["trials"].as_u64(), r["seed"].as_u64()),
        (Some(3), Some(7))
    );
    assert_eq!(tol(&["--trials", "2"])["trials"].as_u64(), Some(2));
    // swap の設定が無ければ誤り
    let (ok, _, err) = run(&[
        "swap",
        f,
        "--glass-dir",
        "tests/glass",
        "--lens-catalog",
        "examples/lenses/LB",
    ]);
    assert!(!ok && err.contains("design.swap"), "{err}");
    // GUI の差し替えパネルが保存する間隔の変数 dK.t（空気に id は無い）も、CLI が同じ名前を付けて回せる
    v["design"]["swap"] = serde_json::json!({
        "slots": [{"block": "ACH-45", "parts": [{"vendor": "LB", "part": "ACH-45"}]}],
        "vars": ["d1.t=1:10", "d2.t=1:200"], "iters": 5
    });
    std::fs::write(f, v.to_string()).unwrap();
    let (ok, out, err) = run(&[
        "swap",
        f,
        "--glass-dir",
        "tests/glass",
        "--lens-catalog",
        "examples/lenses/LB",
        "--json",
    ]);
    assert!(ok, "{err}");
    let r: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(r["failed"], 0, "{r}");
    let names: Vec<_> = r["results"][0]["vars"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["name"].clone())
        .collect();
    assert_eq!(names, ["d1.t", "d2.t"], "{r}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// optimize は --spec（無ければプロジェクトの design.optimize）を土台にし、明示した引数が上書きする
#[test]
fn optimize_reads_the_project_design() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let dir = std::env::temp_dir().join(format!("lensbench-opt-design-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(format!(
            "{root}/examples/projects/P17_zoom_three_groups.json"
        ))
        .unwrap(),
    )
    .unwrap();
    // GUI の最適化のパネルが保存する形
    v["design"] = serde_json::json!({ "optimize": {
        "vars": [{ "name": "G2.shift", "lo": -5.0, "hi": 20.0 }],
        "merit": "spot", "rings": 3, "reference": "centroid",
        "terms": [{ "type": "paraxial", "q": "efl", "target": 100.0, "weight": 1.0 }],
        "iters": 4, "jac": "auto", "configs": ["wide"]
    }});
    let f = dir.join("p.json");
    std::fs::write(&f, v.to_string()).unwrap();
    let f = f.to_str().unwrap();
    let opt = |extra: &[&str]| {
        let mut a = vec!["optimize", f, "--glass-dir", "tests/glass", "--json"];
        a.extend_from_slice(extra);
        let (ok, out, err) = run(&a);
        (
            ok,
            serde_json::from_str::<serde_json::Value>(&out).unwrap_or_default(),
            err,
        )
    };
    let names = |o: &serde_json::Value| -> Vec<serde_json::Value> {
        o["vars"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["name"].clone())
            .collect()
    };
    let (ok, o, err) = opt(&[]);
    assert!(ok, "{err}");
    assert_eq!(names(&o), ["G2.shift"], "{o}");
    assert_eq!(o["merit"], "spot", "{o}");
    assert!(o["iterations"].as_u64().unwrap() <= 4, "{o}");
    assert_eq!(o["terms"].as_array().unwrap().len(), 1, "{o}");
    assert_eq!(o["terms"][0]["term"]["q"], "efl", "{o}");
    // --var は変数を置き換え、--term は足し、--merit は上書きする
    let (ok, o, err) = opt(&[
        "--var",
        "G3.shift",
        "--term",
        r#"{"type":"paraxial","q":"totr","target":300,"weight":0}"#,
        "--merit",
        "none",
    ]);
    assert!(ok, "{err}");
    assert_eq!(names(&o), ["G3.shift"], "{o}");
    assert_eq!(o["terms"].as_array().unwrap().len(), 2, "{o}");
    assert_eq!(o["merit"], "none", "{o}");
    // 設定の configs は --states を与えなければ使う
    v["design"]["optimize"]["configs"] = serde_json::json!(["nosuch"]);
    std::fs::write(f, v.to_string()).unwrap();
    let (ok, _, err) = opt(&[]);
    assert!(!ok && err.contains("nosuch"), "{err}");
    let (ok, _, err) = opt(&["--states", "tele"]);
    assert!(ok, "{err}");
    // --spec は design.optimize より先
    let spec = dir.join("spec.json");
    std::fs::write(
        &spec,
        r#"{"vars": ["G3.shift"], "merit": "wavefront", "iters": 2}"#,
    )
    .unwrap();
    let (ok, o, err) = opt(&["--spec", spec.to_str().unwrap()]);
    assert!(ok, "{err}");
    assert_eq!(
        (names(&o), o["merit"].clone()),
        (
            vec![serde_json::json!("G3.shift")],
            serde_json::json!("wavefront")
        ),
        "{o}"
    );
    // 変数がどこにも無ければ誤り
    v.as_object_mut().unwrap().remove("design");
    std::fs::write(f, v.to_string()).unwrap();
    let (ok, _, err) = opt(&[]);
    assert!(!ok && err.contains("--var"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 見本 P21: 一方の腕のレンズの GDD・TOD を、他方の腕の補償板 2 枚（N-BK7・F2）の厚みを解いて打ち消す（評価関数の項
/// dispersion と diff）。解いた後の dispersion の差も 0
#[test]
fn dispersion_terms_balance_two_arms() {
    let p = "examples/projects/P21_dispersion_balance.json";
    let diff = |q: &str| {
        format!(
            r#"{{"type":"diff","a":1,"b":2,"term":{{"type":"dispersion","q":"{q}","field":1}}}}"#
        )
    };
    let (gdd, tod) = (diff("gdd"), diff("tod"));
    let (ok, out, err) = run(&[
        "optimize",
        p,
        "--glass-dir",
        "tests/glass",
        "--beams",
        "all",
        "--var",
        "P1:0.t",
        "--var",
        "P2:0.t",
        "--merit",
        "none",
        "--term",
        &gdd,
        "--term",
        &tod,
        "--json",
    ]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["terms"][0]["value0"].as_f64().unwrap() > 100.0, "{v}");
    for t in v["terms"].as_array().unwrap() {
        assert!(t["value"].as_f64().unwrap().abs() < 1e-6, "{t}");
    }
    // 板は 2 枚とも厚くなる（光の進む向きが −z の腕なので値は負）
    let x: Vec<f64> = v["vars"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["x"].as_f64().unwrap())
        .collect();
    assert!(x[0] < -3.2 && x[1] < -1.5, "{x:?}");
}

/// 部品表（bom）の行を (種類, 出所, 型番, 個数, 置いた所) で
fn bom_rows(v: &serde_json::Value) -> Vec<(String, String, String, u64, String)> {
    v["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["kind"].as_str().unwrap().to_string(),
                r["origin"].as_str().unwrap().to_string(),
                r["part"].as_str().unwrap().to_string(),
                r["count"].as_u64().unwrap(),
                r["at"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn row(k: &str, o: &str, p: &str, n: u64, at: &str) -> (String, String, String, u64, String) {
    (k.into(), o.into(), p.into(), n, at.into())
}

/// 部品表: 例題の品を手で数えた個数と合う（機構部品・カタログの玉・BS・鏡・プリズム）
#[test]
fn bom_counts_the_example_parts() {
    let (ok, out, err) = run(&["bom", "examples/projects/P19_tube_cage.json", "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        bom_rows(&v),
        vec![
            row("lens", "custom", "", 1, "L1"),
            row("tube", "catalog", "TUBE-25-30", 1, "tube"),
            row("cage_plate", "catalog", "CP-30", 1, "cage"),
        ]
    );
    assert_eq!(v["rows"][1]["vendor"], "LB");
    assert_eq!(v["total_count"], 3);

    // 同じ型番の玉 2 つは 1 行に個数 2。玉の質量はガラスの体積と密度から
    let (ok, out, err) = run(&[
        "bom",
        "examples/projects/P10_catalog_four.json",
        "--glass-dir",
        "tests/glass",
        "--lens-catalog",
        "examples/lenses",
        "--json",
    ]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let rows = bom_rows(&v);
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[1],
        row("lens", "catalog", "ACH-45", 2, "ACH-45, ACH-45-2")
    );
    assert!(v["rows"][1]["mass_g"].as_f64().unwrap() > 0.0, "{v}");
    assert_eq!(v["total_count"], 4);

    // BS の口の先の鏡・BS も数える
    let (ok, out, err) = run(&["bom", "examples/projects/P20_mach_zehnder.json", "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let kinds: Vec<String> = bom_rows(&v).into_iter().map(|r| r.0).collect();
    assert_eq!(kinds, ["splitter", "mirror", "splitter", "mirror"]);

    // プリズムも数える（もう 1 度通る pass は数えない）。カタログのプリズムは型番で
    let (ok, out, err) = run(&["bom", "examples/projects/P25_delay_line.json", "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        bom_rows(&v),
        vec![
            row("prism", "custom", "", 1, "V1"),
            row("prism", "custom", "", 1, "R1"),
        ]
    );
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let dir = std::env::temp_dir().join(format!("lensbench-cli-bomp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("p.json");
    let cat = format!("{root}/examples/lenses/LBP/parts.json");
    std::fs::write(
        &f,
        serde_json::json!({
            "wavelengths": [{"um": 0.6328}], "aperture": {"type": "epd", "value": 2},
            "blocks": [{"type": "stop", "semi": 1}, {"type": "air", "t": 20},
                {"type": "prism", "id": "C", "source": {"user": {"path": cat, "item": "HRR-254"}}},
                {"type": "air", "t": 20}]
        })
        .to_string(),
    )
    .unwrap();
    let (ok, out, err) = run(&["bom", f.to_str().unwrap(), "--json"]);
    std::fs::remove_dir_all(&dir).ok();
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        bom_rows(&v),
        vec![row("prism", "catalog", "HRR-254", 1, "C")]
    );

    // .zmx には部品表が無い
    let (ok, _, err) = run(&["bom", ZMX, "--glass-dir", "tests/glass"]);
    assert!(!ok && err.contains("only for project files"), "{err}");
}

/// 部品表の質量: 同梱のカタログは密度を持つ（N-BK7 2.51 g/cm³）。密度の無いガラス（試験のカタログの N-BK7）の品があれば、
/// 質量の和はそれを入れず、注意に数と置いた所を出す
#[test]
fn bom_mass_and_unknown_density() {
    let f = "examples/projects/P19_tube_cage.json";
    let (ok, out, err) = run(&["bom", f, "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let m = v["rows"][0]["mass_g"].as_f64().unwrap();
    assert!(m > 1.0 && m < 10.0, "{v}");
    assert_eq!(v["total_mass_g"].as_f64().unwrap(), m);
    let notes = v["notes"].to_string();
    assert!(!notes.contains("no density"), "{notes}");

    let (ok, out, err) = run(&["bom", f, "--glass-dir", "tests/glass", "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["rows"][0]["mass_g"].is_null(), "{v}");
    assert_eq!(v["total_mass_g"], 0.0);
    let notes: Vec<&str> = v["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap())
        .collect();
    assert!(
        notes
            .iter()
            .any(|n| n.contains("leaves out 1 part(s)") && n.contains("(L1)")),
        "{notes:?}"
    );
}

/// 部品表: id の無いブロック（折り返しの鏡）の置いた品ごとの行にも、木の中の位置・系の面・大域の頂点と向きが出る
#[test]
fn bom_places_blocks_without_id() {
    let rows = |f: &str| -> Vec<serde_json::Value> {
        let (ok, out, err) = run(&["bom", f, "--by", "placement", "--json"]);
        assert!(ok, "{err}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        v["rows"].as_array().unwrap().clone()
    };
    // P3: 3 番目のブロックの 45° の鏡（座標ブレーク 2 つと鏡の面）の頂点は絞りから 10 mm、面の向きは 45° 傾く
    let r = rows("examples/projects/P3_fold.json");
    let m = r.iter().find(|r| r["kind"] == "mirror").unwrap();
    assert_eq!(m["at"], "#3");
    assert_eq!(m["surfaces"], "2–4");
    let z = m["vertex"][2].as_f64().unwrap();
    assert!((z - 10.0).abs() < 1e-9, "{m}");
    let a: Vec<f64> = m["axis"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    let h = std::f64::consts::FRAC_1_SQRT_2;
    assert!(
        (a[1] + h).abs() < 1e-12 && (a[2] - h).abs() < 1e-12,
        "{a:?}"
    );
    // P4: 往復する系の最後の鏡（往路の 1 面だけ）
    let r = rows("examples/projects/P4_double_pass.json");
    let m = r.iter().find(|r| r["kind"] == "mirror").unwrap();
    assert_eq!(m["at"], "#5");
    assert_eq!(m["surfaces"], "6");
    assert!(m["vertex"].is_array(), "{m}");
}

/// 部品表の利用者の欄: プロジェクトの `parts` の価格・通貨・納期・メモが、型番で書いた品は同じ品の全部の行に、置いた所で
/// 書いた品はその行に出る。金額は価格 × 個数、合計は通貨ごと、価格の無い品があれば注意
#[test]
fn bom_user_columns_from_parts() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut p: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("examples/projects/P10_catalog_four.json")).unwrap(),
    )
    .unwrap();
    p["parts"] = serde_json::json!([
        {"vendor": "lb", "part": "ach-45", "price": 120, "currency": "USD", "lead_time": "2 weeks"},
        {"at": "BCX-50", "price": 5000, "currency": "JPY", "note": "spare"}
    ]);
    let dir = std::env::temp_dir().join(format!("lensbench-bom-user-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("p.json");
    std::fs::write(&f, p.to_string()).unwrap();
    let lenses = root.join("examples/lenses");
    let args = |extra: &[&str]| -> serde_json::Value {
        let mut a = vec![
            "bom",
            f.to_str().unwrap(),
            "--lens-catalog",
            lenses.to_str().unwrap(),
            "--json",
        ];
        a.extend_from_slice(extra);
        let (ok, out, err) = run(&a);
        assert!(ok, "{err}");
        serde_json::from_str(&out).unwrap()
    };
    let v = args(&[]);
    let rows = v["rows"].as_array().unwrap();
    let by = |part: &str| rows.iter().find(|r| r["part"] == part).unwrap();
    let ach = by("ACH-45");
    assert_eq!(ach["count"], 2);
    assert_eq!(ach["price"], 120.0);
    assert_eq!(ach["amount"], 240.0);
    assert_eq!(ach["currency"], "USD");
    assert_eq!(ach["lead_time"], "2 weeks");
    let bcx = by("BCX-50");
    assert_eq!(
        (bcx["price"].clone(), bcx["note"].clone()),
        (5000.0.into(), "spare".into())
    );
    assert!(by("PCX-100")["price"].is_null());
    assert_eq!(
        v["total_price"],
        serde_json::json!([{"currency": "USD", "amount": 240.0}, {"currency": "JPY", "amount": 5000.0}])
    );
    assert!(
        v["notes"]
            .to_string()
            .contains("leaves out 1 part(s) without a price"),
        "{}",
        v["notes"]
    );
    // 置いた品ごとの行: 2 つの ACH-45 のどちらにも出る
    let v = args(&["--by", "placement"]);
    let n = v["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["part"] == "ACH-45" && r["price"] == 120.0 && r["amount"] == 120.0)
        .count();
    assert_eq!(n, 2, "{v}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 部品表の型番は注文の型番: 名前の `_` を `/` と読むカタログ（`slash`）の品は `T1_M` でなく `T1/M`。`parts` もその型番で当たり、
/// 部品の名前は品の名前のまま。`slash` の無いカタログの品は名前のまま。個数の列は型番の隣
#[test]
fn bom_part_numbers_are_the_order_numbers() {
    let dir = std::env::temp_dir().join(format!("lensbench-bom-slash-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let tube = serde_json::json!({"T1_M": {"kind": "tube", "mech": {
        "bores": [{"diameter": 20, "z0": 0, "z1": 5}], "length": 5, "outer_diameter": 30}}});
    let write = |f: &str, v: serde_json::Value| std::fs::write(dir.join(f), v.to_string()).unwrap();
    write(
        "a.json",
        serde_json::json!({"vendor": "A", "slash": "_", "items": tube, "url_template": "https://example.com/{part}"}),
    );
    write("b.json", serde_json::json!({"vendor": "B", "items": tube}));
    write(
        "p.json",
        serde_json::json!({
            "format": "lensbench-project", "format_version": 2,
            "wavelengths": [{"um": 0.633}], "aperture": {"type": "epd", "value": 4},
            "blocks": [{"type": "stop", "id": "stop"}, {"type": "air", "t": 50}],
            "mechanics": [
                {"source": {"user": {"path": "a.json", "item": "T1_M"}}, "on": {"block": "stop"}},
                {"name": "x", "source": {"user": {"path": "b.json", "item": "T1_M"}}, "on": {"block": "stop"}}],
            "parts": [{"vendor": "A", "part": "T1/M", "price": 7.0, "currency": "USD"}]
        }),
    );
    let p = dir.join("p.json");
    let (ok, out, err) = run(&[
        "bom",
        p.to_str().unwrap(),
        "--lens-catalog",
        dir.to_str().unwrap(),
        "--json",
    ]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        bom_rows(&v),
        vec![
            row("tube", "catalog", "T1/M", 1, "T1_M"),
            row("tube", "catalog", "T1_M", 1, "x"),
        ]
    );
    let r = v["rows"][0].as_object().unwrap();
    assert_eq!(r["price"], 7.0);
    // 製品ページの {part} は品の名前（カタログの一覧と同じ）
    assert_eq!(r["url"], "https://example.com/T1_M");
    let at = |k: &str| r.keys().position(|x| x == k).unwrap();
    assert_eq!(at("count"), at("part") + 1, "{:?}", r.keys());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 部品表: ユーザーカタログの波長板・偏光子、状態で入れ替わる玉（状態ごとと和集合）、置いた品ごとの座標
#[test]
fn bom_follows_states_and_catalog_items() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let parts = root.join("examples/lenses/LBP/parts.json");
    let parts = parts.to_str().unwrap();
    let dir = std::env::temp_dir().join(format!("lensbench-bom-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let lens = |id: &str, on: bool| {
        serde_json::json!({"type": "lens", "id": id, "on": on, "source": {"surfaces": [
            {"radius": 50, "semi": 10, "t": 4, "medium": "N-BK7"}, {"radius": -50, "semi": 10}]}})
    };
    let p = serde_json::json!({
        "format": "lensbench-project", "format_version": 2,
        "wavelengths": [{"um": 0.633}], "aperture": {"type": "epd", "value": 4},
        "blocks": [
            {"type": "stop", "id": "stop", "semi": 2},
            {"type": "air", "t": 10},
            {"type": "import", "id": "QWP", "source": {"user": {"path": parts, "item": "QWP-254-633"}}},
            {"type": "air", "t": 5},
            {"type": "import", "id": "POL", "source": {"user": {"path": parts, "item": "POL-254"}}},
            {"type": "air", "t": 5},
            {"type": "surfaces", "id": "dummy", "surfaces": [{"comment": "dummy"}]},
            {"type": "air", "t": 5},
            lens("A", true),
            lens("B", false),
            {"type": "air", "t": 50}
        ],
        "states": [
            {"name": "a"},
            {"name": "b", "set": {"A": {"on": false}, "B": {"on": true}}}
        ],
        "mechanics": [
            {"name": "t1", "source": {"user": {"path": parts, "item": "TUBE-25-30"}}, "on": {"block": "stop"}},
            {"name": "t2", "source": {"user": {"path": parts, "item": "TUBE-25-30"}}, "after": "t1"},
            {"name": "ring", "mech": {"bores": [{"diameter": 20, "z1": 2}], "outer_diameter": 30}, "on": {"block": "stop"}}
        ]
    });
    let f = dir.join("p.json");
    std::fs::write(&f, p.to_string()).unwrap();
    let f = f.to_str().unwrap();
    let (ok, out, err) = run(&["bom", f, "--state", "a", "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        bom_rows(&v),
        vec![
            row("waveplate", "catalog", "QWP-254-633", 1, "QWP"),
            row("polarizer", "catalog", "POL-254", 1, "POL"),
            row("lens", "custom", "", 1, "A"),
            row("tube", "catalog", "TUBE-25-30", 2, "t1, t2"),
            row("mount", "custom", "", 1, "ring"),
        ],
        "the dummy surfaces and the lens B that is off are not parts"
    );
    assert_eq!(v["rows"][0]["state"], "a");

    let (ok, out, err) = run(&["bom", f, "--all-states", "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["states"], serde_json::json!(["a", "b", "*"]));
    let lenses = |st: &str| -> Vec<String> {
        v["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["state"] == st && r["kind"] == "lens")
            .map(|r| r["at"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(lenses("a"), ["A"]);
    assert_eq!(lenses("b"), ["B"]);
    assert_eq!(lenses("*"), ["A", "B"]);
    assert_eq!(v["total_count"], 7, "the union: 2 + A + B + 2 tubes + ring");

    // 置いた品ごと: 系の面と大域の頂点・向き（玉 A は絞りから 10 + 5 + 5 + 5 mm の所）
    let csv = dir.join("bom.csv");
    let (ok, _, err) = run(&[
        "bom",
        f,
        "--state",
        "a",
        "--by",
        "placement",
        "--save",
        csv.to_str().unwrap(),
    ]);
    assert!(ok, "{err}");
    let t = std::fs::read_to_string(&csv).unwrap();
    let head: Vec<&str> = t.lines().next().unwrap().split(',').collect();
    for c in ["state", "kind", "part", "count", "at", "vertex_3", "axis_3"] {
        assert!(head.contains(&c), "{c} in {head:?}");
    }
    let (ok, out, err) = run(&["bom", f, "--state", "a", "--by", "placement", "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let a = v["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["at"] == "A")
        .unwrap();
    let z = a["vertex"][2].as_f64().unwrap();
    assert!((z - 25.0).abs() < 1e-9, "{a}");
    assert_eq!(a["axis"], serde_json::json!([0.0, 0.0, 1.0]));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 動かす量の範囲の確かめ（例題 P23）: 状態 3 つのうち far だけが範囲の外（A2.t = 70 > 60）、pushed だけが
/// 機構部品に当たる（L1 を 0.5 mm 偏心するとチューブの壁に当たる）
#[test]
fn range_check_finds_the_state_out_of_range_and_the_collision() {
    let p = "examples/projects/P23_stage_ranges.json";
    let (ok, out, err) = run(&["range-check", p, "--glass-dir", "tests/glass", "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["ok"], false);
    let rows = v["states"].as_array().unwrap();
    let names: Vec<&str> = rows.iter().map(|r| r["state"].as_str().unwrap()).collect();
    assert_eq!(names, ["home", "far", "pushed"]);
    let out_of_range: Vec<u64> = rows
        .iter()
        .map(|r| r["out_of_range"].as_u64().unwrap())
        .collect();
    assert_eq!(out_of_range, [0, 1, 0]);
    assert_eq!(rows[1]["values"][0]["v"].as_f64(), Some(70.0));
    assert_eq!(rows[1]["values"][0]["ok"], false);
    assert_eq!(rows[2]["values"][1]["v"].as_f64(), Some(0.5));
    let collisions = |r: &serde_json::Value| {
        r["fit"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == "collision")
            .count()
    };
    assert_eq!(collisions(&rows[0]), 0);
    assert_eq!(collisions(&rows[1]), 0);
    assert!(collisions(&rows[2]) > 0, "{}", rows[2]);
    assert_eq!(
        rows.iter()
            .map(|r| r["ok"].as_bool().unwrap())
            .collect::<Vec<_>>(),
        [true, false, false]
    );
}

/// 範囲をカタログのステージの品から引く（例題 P23 の範囲を見本のステージに替えたもの）: A2.t は LS-25（ストローク 25 mm、
/// 真ん中は設計の値 50）で [37.5, 62.5] になり、far の 70 だけが外。L1.decenter/1 は LS-1（1 mm）を真ん中 0.2 に置き、
/// 書いた min −1 が勝つので [−1, 0.7]（pushed の 0.5 は中）。部品表にステージの行。カタログを渡さなければ誤り
#[test]
fn range_check_takes_ranges_from_stage_items() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let parts = root.join("examples/lenses/LBP/parts.json");
    let mut v: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("examples/projects/P23_stage_ranges.json")).unwrap(),
    )
    .unwrap();
    v["ranges"] = serde_json::json!([
        {"value": "A2.t", "stage": {"vendor": "LB", "part": "LS-25"}},
        {"value": "L1.decenter/1", "stage": {"vendor": "LB", "part": "LS-1"}, "center": 0.2, "min": -1},
    ]);
    let text = v.to_string().replace(
        "../lenses/LBP/parts.json",
        &parts.display().to_string().replace('\\', "/"),
    );
    let dir = std::env::temp_dir().join(format!("lensbench-stage-range-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("p.json");
    std::fs::write(&f, text).unwrap();
    let f = f.to_str().unwrap();
    let cat = [
        "--glass-dir",
        "tests/glass",
        "--lens-catalog",
        "examples/lenses/LBS",
        "--json",
    ];
    let mut a = vec!["range-check", f];
    a.extend(cat);
    let (ok, out, err) = run(&a);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let r = &v["ranges"];
    assert_eq!(r[0]["stage"], "LB:LS-25");
    assert_eq!(
        (r[0]["min"].as_f64(), r[0]["max"].as_f64()),
        (Some(37.5), Some(62.5))
    );
    assert_eq!(r[1]["stage"], "LB:LS-1");
    assert_eq!(
        (r[1]["min"].as_f64(), r[1]["max"].as_f64()),
        (Some(-1.0), Some(0.7))
    );
    let out_of_range: Vec<u64> = v["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["out_of_range"].as_u64().unwrap())
        .collect();
    assert_eq!(out_of_range, [0, 1, 0]);
    let mut a = vec!["bom", f];
    a.extend(cat);
    let (ok, out, err) = run(&a);
    assert!(ok, "{err}");
    let b: serde_json::Value = serde_json::from_str(&out).unwrap();
    let stages: Vec<(&str, &str)> = b["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["kind"] == "stage")
        .map(|r| (r["at"].as_str().unwrap(), r["part"].as_str().unwrap()))
        .collect();
    assert_eq!(stages, [("A2.t", "LS-25"), ("L1.decenter/1", "LS-1")]);
    let (ok, _, err) = run(&["range-check", f, "--glass-dir", "tests/glass", "--json"]);
    assert!(!ok);
    assert!(err.contains("LB:LS-25"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 偏心の変数の既定の範囲は、最適化する状態を当てた今の値からの動き（状態 pushed が偏心を 0.5 にしていれば、範囲
/// [−0.2, 1] は動き [−0.7, 0.5]。像の spot が最小になる偏心 0 は動き −0.5）。状態ごとに値が違えば範囲を入れず注意
#[test]
fn optimize_ranges_start_from_the_state() {
    let dir = std::env::temp_dir().join(format!("lensbench-opt-range-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("p.json");
    std::fs::write(
        &f,
        r#"{"wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
 "blocks": [{"type": "stop", "semi": 2}, {"type": "air", "id": "A1", "t": 20},
  {"type": "lens", "id": "L1", "source": {"surfaces": [{"radius": 50, "t": 4, "medium": "N-BK7", "semi": 6}, {"semi": 6}]}},
  {"type": "air", "id": "A2", "t": 95}],
 "states": [{"name": "home", "set": {}}, {"name": "pushed", "set": {"L1": {"decenter": [0, 0.5]}}}],
 "ranges": [{"value": "L1.decenter/1", "min": -0.2, "max": 1}]}"#,
    )
    .unwrap();
    let f = f.to_str().unwrap();
    let opt = |extra: &[&str]| {
        let mut a = vec![
            "optimize",
            f,
            "--glass-dir",
            "tests/glass",
            "--var",
            "L1.dy",
            "--json",
        ];
        a.extend_from_slice(extra);
        let (ok, o, err) = run(&a);
        assert!(ok, "{err}");
        let o: serde_json::Value = serde_json::from_str(&o).unwrap();
        (o["vars"][0]["x"].as_f64().unwrap(), err)
    };
    let (x, _) = opt(&["--state", "pushed"]);
    assert!((x + 0.5).abs() < 1e-3, "{x}");
    // 状態を当てなければ今の偏心は 0 で、範囲の下限 −0.2 まで
    let (x, _) = opt(&[]);
    assert!(x.abs() < 1e-3, "{x}");
    let (x, err) = opt(&["--states", "home,pushed"]);
    assert!(x.is_finite());
    assert!(err.contains("states move it to different values"), "{err}");
    // 範囲をステージ LS-1（1 mm）の真ん中 0.8 から引くと [0.3, 1.3] で、spot が最小の偏心 0 は範囲の外なので下限 0.3
    let text = std::fs::read_to_string(f).unwrap().replace(
        r#"{"value": "L1.decenter/1", "min": -0.2, "max": 1}"#,
        r#"{"value": "L1.decenter/1", "stage": {"vendor": "LB", "part": "LS-1"}, "center": 0.8}"#,
    );
    std::fs::write(f, text).unwrap();
    let (x, _) = opt(&["--lens-catalog", "examples/lenses/LBS"]);
    assert!((x - 0.3).abs() < 1e-3, "{x}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// プリズムの質量は形（描く凸多面体）の体積 × 密度: 直角プリズム（脚 6・長さ 6 の三角柱）と、中実のコーナーキューブ
/// （入口の径の円柱と 3 面の角の重なり、体積は数値積分）。中空のプリズム（鏡の板）は質量なし
#[test]
fn bom_prism_mass_from_its_shape() {
    // 組み込みの SCHOTT の N-BK7 の密度
    let rho = 2.51;
    let (ok, out, err) = run(&["bom", "examples/projects/P25_delay_line.json", "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let mass = |at: &str| {
        v["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["at"] == at)
            .map(|r| r["mass_g"].clone())
            .unwrap()
    };
    let want = 6.0 * 6.0 / 2.0 * 6.0 / 1000.0 * rho;
    let got = mass("R1").as_f64().unwrap();
    assert!((got - want).abs() < 1e-9 * want, "R1 {got} {want}");
    assert!(mass("V1").is_null(), "{v}");
    // コーナーキューブ: 径 a・深さ h。頂点の下の点の高さは h + √2 (x cos t + y sin t) の 3 方向の最小
    let (a, h) = (25.4, 19.1);
    let dir = std::env::temp_dir().join(format!("lensbench-bom-cc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("cc.json");
    let p = serde_json::json!({
        "format": "lensbench-project", "format_version": 2, "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 4},
        "blocks": [
            {"type": "stop", "semi": 2}, {"type": "air", "t": 10},
            {"type": "prism", "id": "CC", "kind": "corner_cube", "size": a, "depth": h, "glass": "N-BK7"},
            {"type": "air", "t": 10}
        ]
    });
    std::fs::write(&f, p.to_string()).unwrap();
    let (ok, out, err) = run(&["bom", f.to_str().unwrap(), "--json"]);
    assert!(ok, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let got = v["rows"][0]["mass_g"].as_f64().unwrap();
    let (nr, nt) = (600, 720);
    let r0 = a / 2.0;
    let mut vol = 0.0;
    for i in 0..nr {
        let r = (i as f64 + 0.5) / nr as f64 * r0;
        for j in 0..nt {
            let th = (j as f64 + 0.5) / nt as f64 * std::f64::consts::TAU;
            let (x, y) = (r * th.cos(), r * th.sin());
            let z = (0..3)
                .map(|k| {
                    let t = (90.0 + 120.0 * k as f64).to_radians();
                    h + 2f64.sqrt() * (x * t.cos() + y * t.sin())
                })
                .fold(f64::INFINITY, f64::min);
            vol += z.max(0.0) * r * (r0 / nr as f64) * (std::f64::consts::TAU / nt as f64);
        }
    }
    let want = vol / 1000.0 * rho;
    // 描く形は円を多角形で近づける
    assert!((got - want).abs() < 3e-3 * want, "CC {got} {want}");
    std::fs::remove_dir_all(&dir).ok();
}

/// 状態のあるプロジェクトの `zmx` と `convert` は、選ばなければ全部の状態を構成として書く。`--state` ならその状態だけ
#[test]
fn zmx_and_convert_write_every_state() {
    let dir = std::env::temp_dir().join(format!("lb_zmx_states_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.join("a.zmx");
    let out = to.to_str().unwrap();
    let p = "examples/projects/P6_states_focus_group.json";
    let glass = ["--glass-dir", "tests/glass", "--out", out];
    for cmd in ["zmx", "convert"] {
        let (ok, _, err) = run(&[&[cmd, p], &glass[..]].concat());
        assert!(ok, "{cmd}: {err}");
        let txt = lensbench_core::glass::read_text(&to).unwrap();
        assert!(txt.contains("MNUM 3 1"), "{cmd}");
        let titles = txt.lines().filter(|l| l.starts_with("LTTL ")).count();
        assert_eq!(titles, 3, "{cmd}");
    }
    let doc: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{}/../../{p}", env!("CARGO_MANIFEST_DIR"))).unwrap(),
    )
    .unwrap();
    let one = doc["states"][1]["name"].as_str().unwrap();
    let (ok, _, err) = run(&[&["zmx", p, "--state", one], &glass[..]].concat());
    assert!(ok, "{err}");
    assert!(!lensbench_core::glass::read_text(&to)
        .unwrap()
        .contains("MNUM"));
    std::fs::remove_dir_all(&dir).ok();
}

/// OPD の基準が扱えない .zmx（ROPD 0）では、OPD の要る行（OPD・Zernike・ストレール比・回折の MTF と包囲エネルギー）だけを
/// 飛ばし、幾何の MTF・包囲エネルギーを含む残りの行で最適化が通る
#[test]
fn zmx_merit_skips_the_rows_that_need_an_opd_reference() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let a0 = std::path::PathBuf::from(format!("{root}/tests/refs/A0/system.zmx"));
    let text = lensbench_core::glass::read_text(&a0).unwrap();
    let skipped = [
        "OPDC 0 2 0 0 0 1 0 1 0 0",
        "ZERN 4 2 1 1 0 0 0 1 0 0",
        "STRH 1 2 1 0 0 0 1 1 0 0",
        "MTFA 1 0 1 20 0 0 1 1 0 0",
        "MSWA 1 0 1 20 0 0 1 1 0 0",
        "MTHA 1 0 1 20 0 0 1 1 0 0",
        "DENC 1 0 1 0.8 1 0 0 1 0 0",
        "DENF 1 0 1 10 1 0 1 1 0 0",
    ];
    let used = [
        "EFFL 0 2 0 0 0 0 50 1 0 0",
        "GMTA 1 0 1 20 0 0 1 1 0 0",
        "GENC 1 0 1 0.8 1 0 0 1 0 0",
    ];
    let rows = [&used[..], &skipped[..]].concat().join("\n");
    let mut out = String::new();
    for l in text.lines() {
        out += match l {
            l if l.starts_with("ROPD") => "ROPD 0",
            l if l.starts_with("BLNK") => &rows,
            l => l,
        };
        out += "\n";
    }
    let dir = std::env::temp_dir().join(format!("lensbench-ropd-merit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.zmx");
    std::fs::write(&f, out).unwrap();
    let (ok, out, err) = run(&[
        "optimize",
        f.to_str().unwrap(),
        "--zmx-merit",
        "--var",
        "1.c",
        "--iters",
        "1",
        "--glass-dir",
        "tests/glass",
        "--json",
    ]);
    assert!(ok, "{err}");
    for r in skipped {
        let op = &r[..4];
        let told = |l: &str| l.contains(&format!("({op})")) && l.contains("OPD reference 0");
        assert!(err.lines().any(told), "{op}: {err}");
    }
    assert_eq!(err.matches("; skipped").count(), skipped.len(), "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["terms"].as_array().unwrap().len(), used.len(), "{v}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 視野が角度でない .zmx のメリットファンクションに f-θ 歪曲の行があっても、その行だけを行の番号つきの警告で飛ばし、最適化と公差は
/// 残りの行で通る（前は全部止まった）。自分で足した項は、何番目の項かを書いた誤り
#[test]
fn zmx_merit_skips_the_rows_the_field_type_can_not_compute() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let b = std::fs::read(format!("{root}/tests/refs/A5/system.zmx")).unwrap();
    let u: Vec<u16> = b[2..]
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let mut text = String::new();
    for l in String::from_utf16_lossy(&u).lines() {
        if l.starts_with("BLNK") {
            text +=
                "EFFL 0 2 0 0 0 0 50 1 0 0\nDISC 0 2 0 0 0 0 0 1 0 0\nRSCE 3 2 0 0 0 0 0 1 0 0\nPARY 3 2 0 1 0 0 0 1 0 0\n";
        } else {
            text += l;
            text += "\n";
        }
    }
    let dir = std::env::temp_dir().join(format!("lensbench-realh-merit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.zmx");
    std::fs::write(&f, text).unwrap();
    let f = f.display().to_string();
    let g = ["--glass-dir", "tests/glass", "--json"];
    for args in [
        &[
            "optimize",
            &f,
            "--zmx-merit",
            "--var",
            "1.c",
            "--iters",
            "2",
        ][..],
        &["tolerance", &f, "--zmx-merit", "--trials", "2"][..],
    ] {
        let (ok, out, err) = run(&[args, &g[..]].concat());
        assert!(ok, "{args:?}: {err}");
        assert!(
            err.contains("row 2 (DISC") && err.contains("needs angle fields"),
            "{err}"
        );
        // 近軸光線の行も、この種類の視野では計算できない
        assert!(err.contains("row 4 (PARY"), "{err}");
        assert_eq!(err.matches("; skipped").count(), 2, "{err}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        let terms = v["terms"].as_array().or(v["nominal"]["terms"].as_array());
        assert_eq!(terms.unwrap().len(), 2, "{v}");
    }
    let term = r#"{"type":"distortion","calibrated_ftheta":true,"target":0}"#;
    let args = [
        "optimize",
        &f,
        "--zmx-merit",
        "--var",
        "1.c",
        "--term",
        term,
    ];
    let (ok, _, err) = run(&[&args[..], &g[..]].concat());
    assert!(
        !ok && err.contains("term 3: the f-theta distortion"),
        "{err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 複数構成の .zmx の行は、その行の構成（CONF）の系で計算できるかを見る: 像面の前の傾きが 2 つの構成で 5°・0° のとき、0° の構成の
/// 歪曲とザイデル係数の行は使い、5° の構成の行だけを飛ばす（前は開いた構成 1 だけを見て使える行を飛ばすか、全部止まった）
#[test]
fn zmx_merit_rows_are_checked_in_their_own_configuration() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let b = std::fs::read(format!("{root}/tests/refs/A0/system.zmx")).unwrap();
    let u: Vec<u16> = b[2..]
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let text = String::from_utf16_lossy(&u);
    let lines: Vec<&str> = text.lines().collect();
    // 像面の前に座標ブレークを足し、面の後の行（評価関数・マルチコンフィグ）を書き直す
    let image = lines.iter().rposition(|l| l.starts_with("SURF")).unwrap();
    let n: usize = lines[image][5..].trim().parse().unwrap();
    let end = image
        + 1
        + lines[image + 1..]
            .iter()
            .take_while(|l| l.starts_with(' '))
            .count();
    let head = lines[..image].join("\n");
    let last = lines[image + 1..end].join("\n");
    let rest: Vec<&str> = (lines[end..].iter().copied())
        .filter(|l| !["BLNK", "MNUM"].iter().any(|k| l.starts_with(k)))
        .collect();
    let dir = std::env::temp_dir().join(format!("lensbench-mce-merit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (tilt, whole) in [([5, 0], 2), ([0, 5], 1)] {
        let mut z = format!(
            "{head}\nSURF {n}\n  TYPE COORDBRK\n  CURV 0 0 0 0 0 \"\"\n  DISZ 0\n  DIAM 0 0 0 0 1 \"\"\n"
        );
        for k in 1..=6 {
            z += &format!("  PARM {k} 0\n");
        }
        z += &format!("SURF {}\n{last}\n", n + 1);
        for c in 1..=2 {
            z += &format!("CONF {c} 0 0 0 0 0 0 0 0 0\nEFFL 0 2 0 0 0 0 50 1 0 0\n");
            z += "DIMX 0 2 0 0 0 0 0 1 0 0\nSPHA 0 2 0 0 0 0 0 1 0 0\nEFLX 1 2 0 0 0 0 50 1 0 0\n";
        }
        z += &format!("{}\nMNUM 2 1\n", rest.join("\n"));
        for (c, t) in (1..).zip(tilt) {
            z += &format!("PRAM {n} {c} {t} 0 3 0 1 1 1 0 0 \"\" 0\n");
        }
        let f = dir.join(format!("m{whole}.zmx"));
        std::fs::write(&f, z).unwrap();
        let f = f.display().to_string();
        let (ok, out, err) = run(&[
            "optimize",
            &f,
            "--zmx-merit",
            "--var",
            "1.c",
            "--iters",
            "1",
            "--glass-dir",
            "tests/glass",
            "--json",
        ]);
        assert!(ok, "{tilt:?}: {err}");
        // 傾いた構成の DIMX・SPHA・EFLX の行だけ
        let bad = 5 * (2 - whole);
        for (row, op) in [(bad + 3, "DIMX"), (bad + 4, "SPHA"), (bad + 5, "EFLX")] {
            assert!(err.contains(&format!("row {row} ({op}")), "{tilt:?}: {err}");
        }
        assert_eq!(err.matches("; skipped").count(), 3, "{tilt:?}: {err}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        let used = v["terms"].as_array().unwrap();
        assert_eq!(used.len(), 5, "{tilt:?}: {v}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 状態・光束を別に読む解析（状態の比較）も、レポートに HTML・Excel とも中身が出る
#[test]
fn report_puts_in_the_analyses_that_read_the_states() {
    let dir = std::env::temp_dir().join(format!("lensbench-report-states-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for ext in ["html", "xlsx"] {
        let f = dir.join(format!("r.{ext}")).display().to_string();
        let (ok, out, err) = run(&[
            "report",
            "examples/projects/P17_zoom_three_groups.json",
            "--glass-dir",
            "tests/glass",
            "--analyses",
            "state-compare",
            "-o",
            &f,
            "--json",
        ]);
        assert!(ok, "{err}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert!(!v["notes"].to_string().contains("system file"), "{v}");
        if ext == "html" {
            let h = std::fs::read_to_string(&f).unwrap();
            let sec = h.split("id=\"state-compare\"").nth(1).unwrap();
            assert!(["wide", "mid", "tele"].iter().all(|n| sec.contains(n)));
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
