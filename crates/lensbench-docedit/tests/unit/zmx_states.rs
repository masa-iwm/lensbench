//! 状態のある文書を .zmx に書いて読み戻す: 全部の状態が構成として残り、構成ごとの系が状態の系と同じ

use lensbench_core::system::FieldSel;
use lensbench_core::System;
use lensbench_docedit::doc::Doc;
use lensbench_docedit::doc_from;
use lensbench_formats::{zmx, zmx_write};
use lensbench_project::{expand, Env, ExpandOpts, Project};
use std::path::{Path, PathBuf};

const PX: [f64; 6] = [0.0, 0.0, 0.0, 0.5, -0.6, 0.9];
const PY: [f64; 6] = [0.0, 0.6, -1.0, 0.3, 0.5, 0.0];

fn root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn glass() -> Vec<PathBuf> {
    let mut v = vec![root().join("tests/glass")];
    if let Some(d) = std::env::var_os("LB_MERGE_GLASS") {
        v.splice(0..0, std::env::split_paths(&d));
    }
    v
}

/// 近軸の値と、全部の視野・波長の像面の光線が違えばその説明
fn difference(a: &System, b: &System) -> Option<String> {
    if (a.fields.len(), a.wavelengths.len()) != (b.fields.len(), b.wavelengths.len()) {
        return Some("視野・波長の数".into());
    }
    let near = |x: f64, y: f64, t: f64| {
        x == y || (x.is_nan() && y.is_nan()) || (x - y).abs() <= t * (1.0 + x.abs())
    };
    let (p, q) = (a.paraxial(), b.paraxial());
    for (n, x, y) in [
        ("efl", p.efl, q.efl),
        ("epd", p.epd, q.epd),
        ("enpp", p.enpp, q.enpp),
    ] {
        if !near(x, y, 1e-9) {
            return Some(format!("{n} {x} {y}"));
        }
    }
    for w in 0..a.wavelengths.len() {
        if a.wavelengths[w] != b.wavelengths[w] || a.weights[w] != b.weights[w] {
            return Some(format!("波長 {w}"));
        }
        for f in 0..a.fields.len() {
            let t = |s: &System| s.try_trace(FieldSel::Index(f), &PX, &PY, Some(w), None, false);
            let (x, y) = match (t(a), t(b)) {
                (Ok(x), Ok(y)) => (x, y),
                (Err(_), Err(_)) => continue,
                (x, y) => return Some(format!("視野 {f} 波長 {w}: {:?} {:?}", x.err(), y.err())),
            };
            for (r, q) in x.rays.iter().zip(&y.rays) {
                let ok = r.status.surf().is_none();
                if (ok, r.vig != 0) != (q.status.surf().is_none(), q.vig != 0) {
                    return Some(format!("視野 {f} 波長 {w}: けられ・エラー"));
                }
                if ok && (0..3).any(|k| !near(r.p[k], q.p[k], 1e-8) || !near(r.k[k], q.k[k], 1e-8))
                {
                    return Some(format!("視野 {f} 波長 {w}: {:?} {:?}", r.p, q.p));
                }
            }
        }
    }
    None
}

/// 文書の状態ごとの系（読めないファイルを使う系は None）
fn try_state_systems(p: &Project, base: &Path) -> Option<Vec<System>> {
    let env = Env {
        step_files: None,
        base: base.to_path_buf(),
        glass_dirs: glass(),
        catalog: None,
    };
    p.state_names()
        .iter()
        .map(|n| {
            let q = p.with_state(n).ok()?;
            Some(expand(&q, &env, &ExpandOpts::default()).ok()?.system)
        })
        .collect()
}

fn state_systems(p: &Project, base: &Path) -> Vec<System> {
    try_state_systems(p, base).unwrap()
}

/// 状態の系を 1 つの .zmx に書き、読み戻した構成と書いた文
fn written(
    ss: &[System],
    names: &[String],
    tag: &str,
) -> Result<(Vec<System>, String, Vec<String>), String> {
    let dir = std::env::temp_dir().join(format!("lb_states_zmx_{}_{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("out.zmx");
    let r = zmx_write::save_configs(&f, ss, names).map_err(|e| e.to_string());
    let r = r.and_then(|notes| {
        let opt = zmx::LoadOptions {
            catalog_dirs: glass(),
            ..Default::default()
        };
        let txt = lensbench_core::glass::read_text(&f).unwrap();
        let v = zmx::load_configs(&f, &opt, &[]).map_err(|e| format!("読み戻し: {e}"))?;
        Ok((v, txt, notes))
    });
    std::fs::remove_dir_all(&dir).ok();
    r
}

/// 開口・視野・間隔・曲率・材料・波長・絞り・温度が構成で変わる 2 枚玉
const ZOOM: &str = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 6\nFTYP 0 0 2 1 0 0 0\n\
    XFLN 0 0\nYFLN 0 2\nFWGN 1 1\nWAVM 1 0.5876 1\nPWAV 1\n\
    SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
    SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 5\n  DIAM 5 0 0 0 1 \"\"\n\
    SURF 2\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 4\n  GLAS N-BK7 0 0 1.5168 64.17 0 0 0 0 0\n  DIAM 8 0 0 0 1 \"\"\n\
    SURF 3\n  TYPE STANDARD\n  CURV -0.01\n  DISZ 20\n  DIAM 8 0 0 0 1 \"\"\n\
    SURF 4\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 3\n  DIAM 5 0 0 0 1 \"\"\n\
    SURF 5\n  TYPE STANDARD\n  CURV 0.015\n  DISZ 3\n  GLAS N-BK7 0 0 1.5168 64.17 0 0 0 0 0\n  DIAM 8 0 0 0 1 \"\"\n\
    SURF 6\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 40\n  DIAM 8 0 0 0 1 \"\"\n\
    SURF 7\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";

/// 行（演算子と番号）と構成ごとの値
const ROWS: [(&str, [&str; 3]); 8] = [
    ("THIC 3", ["20", "12", "6"]),
    ("THIC 6", ["40", "45", "52"]),
    ("CRVT 5", ["0.015", "0.02", "0.02"]),
    ("GLSS 5", ["N-BK7", "F2", "N-BK7"]),
    ("APER 0", ["6", "5", "4"]),
    ("YFIE 2", ["2", "1.5", "1"]),
    ("WAVE 1", ["0.5876", "0.6563", "0.5876"]),
    ("STPS 0", ["1", "1", "4"]),
];

fn zoom_text() -> String {
    let mut s = format!("{ZOOM}MNUM 3 1\n");
    for (k, n) in ["Wide", "Mid, 2x", "Tele"].iter().enumerate() {
        s += &format!("LTTL 0 {} \"{n}\" 0 0 0 1 1 0 0.0 \"\" 0\n", k + 1);
    }
    for (op, v) in ROWS {
        for (k, x) in v.iter().enumerate() {
            s += &format!("{op} {} {x} 0 0 0 1 1 1 0 0 \"\" 0\n", k + 1);
        }
    }
    s
}

/// マルチコンフィグの .zmx を開き、今見ていない状態の値を直して書くと、全部の状態が構成として残る。面は 1 組のまま、
/// 題名（状態の名前）も残る
#[test]
fn every_state_stays_a_configuration_after_an_edit() {
    let dir = std::env::temp_dir().join(format!("lb_states_zmx_in_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("zoom.zmx");
    std::fs::write(&f, zoom_text()).unwrap();
    let (mut p, _) = doc_from::zmx_doc(&f, &glass(), &[]).unwrap();
    assert_eq!(p.state_names(), ["Wide", "Mid, 2x", "Tele"]);
    // 3 つ目の状態の開口を直す
    let before = state_systems(&p, &dir);
    let mut v = serde_json::to_value(&p).unwrap();
    v["states"][2]["system"]["aperture"]["value"] = serde_json::json!(3.0);
    p = Project::from_json(&v.to_string()).unwrap();
    let ss = state_systems(&p, &dir);
    assert_eq!((before[2].aperture.1, ss[2].aperture.1), (4.0, 3.0));
    let names: Vec<String> = p.state_names().iter().map(|s| s.to_string()).collect();
    let (back, txt, notes) = written(&ss, &names, "edit").unwrap();
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(back.len(), 3);
    for (k, (a, b)) in ss.iter().zip(&back).enumerate() {
        assert_eq!(difference(a, b), None, "{}", names[k]);
        assert_eq!(a.surfaces.len(), b.surfaces.len());
    }
    for (op, _) in ROWS {
        let n = txt
            .lines()
            .filter(|l| l.starts_with(&format!("{op} ")))
            .count();
        assert_eq!(n, 3, "{op}");
    }
    assert!(!txt.contains("IGNR "), "surfaces are kept as one set");
    // 書いた物を文書に開くと、状態の名前も同じ
    std::fs::write(&f, &txt).unwrap();
    let (q, _) = doc_from::zmx_doc(&f, &glass(), &[]).unwrap();
    assert_eq!(q.state_names(), p.state_names());
    std::fs::remove_dir_all(&dir).ok();
}

fn plain(aperture: f64, fields: &str, telecentric: bool) -> System {
    let ap = if telecentric { "na" } else { "epd" };
    let p = Project::from_json(&format!(
        r#"{{"wavelengths": [{{"um": 0.5876}}], "aperture": {{"type": "{ap}", "value": {aperture}}},
        "object_distance": 80, "telecentric": {telecentric}, "fields": {{"type": "object_height", "points": {fields}}},
        "blocks": [{{"type": "stop", "id": "stop", "semi": 6}}, {{"type": "air", "t": 20}},
          {{"type": "surfaces", "id": "L", "surfaces": [{{"semi": 12}}]}}, {{"type": "air", "t": 50}}]}}"#
    ))
    .unwrap();
    let env = Env {
        step_files: None,
        base: PathBuf::new(),
        glass_dirs: glass(),
        catalog: None,
    };
    expand(&p, &env, &ExpandOpts::default()).unwrap().system
}

/// 物体空間テレセントリックと開口の種類が状態で変わっても書ける
#[test]
fn telecentric_and_the_aperture_type_can_differ() {
    let ss = [
        plain(5.0, "[[0, 0], [0, 1]]", false),
        plain(0.05, "[[0, 0], [0, 1]]", true),
    ];
    let (back, txt, _) = written(&ss, &[], "tele").unwrap();
    assert!(txt.contains("TELE 0 2 1 "), "{txt}");
    for (a, b) in ss.iter().zip(&back) {
        assert_eq!((a.telecentric, a.aperture), (b.telecentric, b.aperture));
        assert_eq!(difference(a, b), None);
    }
}

/// .zmx の構成で表せない違い（視野の数）は、書かずに状態と項目を挙げて断る
#[test]
fn a_difference_without_a_row_is_refused_by_name() {
    let ss = [
        plain(5.0, "[[0, 0]]", false),
        plain(5.0, "[[0, 0], [0, 1]]", false),
    ];
    let e = written(&ss, &[], "refuse").unwrap_err();
    assert!(
        e.contains("configuration 2: the number of fields can't be written"),
        "{e}"
    );
    assert!(e.contains("write one state at a time"), "{e}");
}

/// 見本のプロジェクトに状態を付けた系
fn sample_states(file: &str, states: serde_json::Value) -> Vec<System> {
    let f = root().join("examples/projects").join(file);
    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    v["states"] = states;
    let p = Project::from_json(&v.to_string()).unwrap();
    state_systems(&p, f.parent().unwrap())
}

/// 絞り径で決まる開口の状態は、自動の半直径の絞りでも瞳が変わらない（値を行にし、固定にしたことを知らせる）。どの状態が
/// 先でも同じ
#[test]
fn a_float_aperture_keeps_its_pupil_with_an_automatic_stop() {
    let narrow = serde_json::json!({"name": "a", "system": {
        "fields": {"type": "angle", "points": [[0, 0], [0, 11.268], [0, 13.923], [8.322, 8.237]]}}});
    let float = serde_json::json!({"name": "b", "system": {
        "aperture": {"type": "float"}, "wavelengths": [{"um": 0.5}, {"um": 0.6}, {"um": 0.67}]}});
    for v in [[&narrow, &float], [&float, &narrow]] {
        let mut ss = sample_states("P7_zmx_groups.json", serde_json::json!(v));
        // 自動の絞りの半直径は状態ごとの光線で決まる
        let j = ss[0].stop();
        assert!(ss.iter().all(|s| s.surfaces[j].semi_auto));
        assert_ne!(ss[0].surfaces[j].semi, ss[1].surfaces[j].semi);
        let (back, txt, notes) = written(&ss, &[], "float").unwrap();
        assert!(txt.contains("SDIA "), "{txt}");
        assert!(
            notes
                .iter()
                .any(|n| n.contains("semi-diameter of the stop")),
            "{notes:?}"
        );
        for (a, b) in ss.drain(..).zip(&back) {
            assert_eq!(difference(&a, b), None);
        }
    }
}

/// 群の偏心が状態で変わる文書（面の並びが状態で違い、ほかの状態の面を無視して書く）を .zmx に書いて開き直しても、
/// 要素に分かれて状態の値も残る。無視している面の自動の半直径は、書いたときの値がどれでも同じ
#[test]
fn a_written_file_with_ignored_surfaces_opens_as_elements() {
    let f = root().join("examples/projects/P7_zmx_groups.json");
    let p = Project::from_json(&std::fs::read_to_string(&f).unwrap()).unwrap();
    let ss = state_systems(&p, f.parent().unwrap());
    let names: Vec<String> = p.state_names().iter().map(|s| s.to_string()).collect();
    let dir = std::env::temp_dir().join(format!("lb_states_open_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let g = dir.join("out.zmx");
    zmx_write::save_configs(&g, &ss, &names).unwrap();
    let (q, _) = doc_from::zmx_doc(&g, &glass(), &[]).unwrap();
    let back = state_systems(&q, &dir);
    std::fs::remove_dir_all(&dir).ok();
    let left = |s: &System| s.surfaces.iter().any(|d| d.ignore && d.semi_auto);
    assert!(back.iter().any(left));
    assert!(
        q.blocks.len() > 1 && q.blocks.iter().all(|b| b.type_name() != "import"),
        "{:?}",
        q.blocks.iter().map(|b| b.type_name()).collect::<Vec<_>>()
    );
    assert_eq!(q.state_names(), p.state_names());
    for (a, b) in ss.iter().zip(&back) {
        assert_eq!(difference(a, b), None);
    }
}

/// 膜のある要素を外す状態・膜を付ける状態も書ける。膜の表は、どの状態が使っていても膜ファイルに入る
#[test]
fn a_coated_element_can_be_in_only_some_states() {
    let on = serde_json::json!({"name": "in"});
    let off = serde_json::json!({"name": "out", "set": {"ND": {"on": false, "off": "air"}}});
    let bare = serde_json::json!({"name": "bare", "set": {
        "ND": {"surface_edits": [{"surface": 0, "set": {"coating": ""}}]}}});
    for v in [[&on, &off], [&off, &on], [&on, &bare], [&bare, &on]] {
        let ss = sample_states("P27_power_budget.json", serde_json::json!(v));
        let coated = |s: &System| {
            let d = s.surfaces.iter().find(|d| !d.ignore && !d.coat.is_empty());
            d.map(|d| (d.coat.clone(), s.coat_tables.contains_key(&d.coat)))
        };
        let (back, txt, _) = written(&ss, &[], "nd").unwrap();
        assert!(txt.contains("COFN out_coat.dat"), "{v:?}");
        for (a, b) in ss.iter().zip(&back) {
            assert_eq!(difference(a, b), None);
            assert_eq!(coated(a).map(|c| c.0), coated(b).map(|c| c.0));
            assert!(b.coating_file.is_some(), "{v:?}");
        }
    }
}

fn walk(d: &Path, out: &mut Vec<PathBuf>) {
    for p in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = p.path();
        match p.is_dir() {
            true => walk(&p, out),
            false => out.push(p),
        }
    }
}

/// 見本と試験の木の、状態が 2 つ以上あるファイルの総当たり: 書けたものは読み戻した構成が状態の系と同じ。別の木で回すときは
/// LB_MERGE_ROOT（その木のガラスは LB_MERGE_GLASS）
#[test]
fn documents_with_states_round_trip() {
    let mut files = Vec::new();
    match std::env::var_os("LB_MERGE_ROOT") {
        Some(d) => walk(Path::new(&d), &mut files),
        None => ["examples", "tests"]
            .iter()
            .for_each(|d| walk(&root().join(d), &mut files)),
    }
    files.retain(|f| f.extension().is_some_and(|x| x == "zmx" || x == "json"));
    files.sort();
    let (mut ok, mut refused, mut bad) = (0, Vec::new(), Vec::new());
    for (i, f) in files.iter().enumerate() {
        let Ok((d, _)) = Doc::open_file(f, &glass(), &[]) else {
            continue;
        };
        let p = &d.project;
        if p.states.len() < 2 || p.state_names().iter().any(|n| p.with_state(n).is_err()) {
            continue;
        }
        let names: Vec<String> = p.state_names().iter().map(|s| s.to_string()).collect();
        let Some(ss) = try_state_systems(p, f.parent().unwrap()) else {
            continue;
        };
        match written(&ss, &names, &format!("s{i}")) {
            Err(e) => refused.push(format!("{}: {e}", f.display())),
            Ok((back, ..)) => {
                let d = ss.iter().zip(&back).find_map(|(a, b)| difference(a, b));
                match d.or((back.len() != ss.len()).then(|| "構成の数".into())) {
                    Some(d) => bad.push(format!("{}: {d}", f.display())),
                    None => ok += 1,
                }
            }
        }
    }
    println!(
        "{ok} 個は同じ、断り {}:\n{}",
        refused.len(),
        refused.join("\n")
    );
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    assert!(ok > 0);
}
