//! 非順次の経路の表の行の順次の系（`nsc --sequential`）: 系そのもの・ゴースト（.zmx に書く）・プロジェクトに足す光束

use std::process::Command;

fn run(args: &[&str]) -> serde_json::Value {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(root)
        .args(args)
        .env_remove("LENSBENCH_GLASSCAT")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{err}");
    serde_json::from_slice(&o.stdout).unwrap_or(serde_json::Value::Null)
}

const OPTS: [&str; 10] = [
    "--glass-dir",
    "tests/glass",
    "--grid",
    "5",
    "--pixels",
    "8",
    "--paths",
    "15",
    "--sequential",
    "--json",
];

/// 単レンズの系: 反射なしの経路は系そのもの、2 回反射の経路はゴーストで、書いた .zmx は読める
#[test]
fn ghost_rows_write_their_systems() {
    let dir = std::env::temp_dir().join(format!("lb-nsc-seq-{}", std::process::id()));
    let out = dir.display().to_string();
    let mut a = vec!["nsc", "tests/refs/A0/system.zmx"];
    a.extend(OPTS);
    a.extend(["--out", &out]);
    let v = run(&a);
    let rows = v["paths"].as_array().unwrap();
    assert_eq!(rows[0]["sequential"]["kind"], "system");
    let g = rows
        .iter()
        .find(|r| r["reflections"] == 2 && r["sequential"]["kind"] == "ghost")
        .expect("a ghost row");
    let q = &g["sequential"];
    assert!(q["b"].as_u64() < q["a"].as_u64(), "{q}");
    let f = q["file"].as_str().unwrap();
    assert!(std::path::Path::new(f).is_file(), "{f}");
    let i = run(&["info", f, "--glass-dir", "tests/glass", "--json"]);
    assert!(i["effl"].is_number(), "{i}");
    for r in rows.iter().filter(|r| r["reflections"].as_u64() > Some(2)) {
        assert_eq!(r["sequential"]["kind"], "none", "{r}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// トワイマン・グリーン: BS の経路は系そのもの、玉の面で折り返す経路は光束（BS の腕の中の玉も）。2 回以上の
/// 折り返しは turn の並び（経路の系の鏡の前後の面 2 つで反射する経路は、その系のゴースト）
#[test]
fn turn_rows_are_beams() {
    let mut a = vec!["nsc", "examples/projects/P16_twyman_green.json"];
    a.extend(OPTS);
    // 玉の中で 2 回折り返す経路まで
    let k = a.iter().position(|x| *x == "--paths").unwrap();
    a[k + 1] = "30";
    let v = run(&a);
    let rows = v["paths"].as_array().unwrap();
    assert!(rows
        .iter()
        .any(|r| r["sequential"]["kind"] == "system" && r["sequential"]["name"] == "path RT"));
    let beams: Vec<&serde_json::Value> = rows
        .iter()
        .map(|r| &r["sequential"])
        .filter(|q| q["kind"] == "beam")
        .collect();
    assert!(beams.len() >= 2, "{rows:?}");
    for q in &beams {
        let turns = match q["turn"].as_array() {
            Some(v) => v.clone(),
            None => vec![q["turn"].clone()],
        };
        assert!(turns.iter().all(|t| t["block"] == "TEST"), "{q}");
    }
    assert!(beams.iter().any(|q| q["path"] == "TT"), "{beams:?}");
    assert!(
        beams
            .iter()
            .any(|q| q["turn"].as_array().is_some_and(|v| v.len() >= 2)),
        "{beams:?}"
    );
}

/// 平らな面で接した 2 枚の玉: 前の玉の後ろの面でも、後の玉の前の面でも、折り返す経路は光束になる
#[test]
fn turns_at_lenses_in_contact_are_beams() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let dir = std::env::temp_dir().join(format!("lb-nsc-contact-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let txt = std::fs::read_to_string(format!("{root}/examples/projects/P16_twyman_green.json"));
    let mut v: serde_json::Value = serde_json::from_str(&txt.unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("beams");
    let arm = v["blocks"][2]["ports"]["b"].as_array_mut().unwrap();
    let i = arm.iter().position(|b| b["id"] == "TEST").unwrap();
    let lens = |id: &str, surfaces: serde_json::Value| serde_json::json!({"type": "lens", "id": id, "source": {"surfaces": surfaces}});
    arm.splice(
        i..=i,
        [
            lens(
                "T1",
                serde_json::json!([{"radius": 60, "semi": 10, "t": 4, "medium": "N-BK7"}, {"semi": 10}]),
            ),
            lens(
                "T2",
                serde_json::json!([{"semi": 10, "t": 4, "medium": "F2"}, {"radius": -60, "semi": 10}]),
            ),
        ],
    );
    let f = dir.join("contact.json");
    std::fs::write(&f, v.to_string()).unwrap();
    let f = f.display().to_string();
    let mut a = vec!["nsc", &f];
    a.extend(OPTS);
    let k = a.iter().position(|x| *x == "--paths").unwrap();
    a[k + 1] = "60";
    let v = run(&a);
    let turns: Vec<&serde_json::Value> = v["paths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r["sequential"])
        .filter(|q| q["kind"] == "beam")
        .map(|q| &q["turn"])
        .collect();
    for (block, surface) in [("T1", 1), ("T2", 0)] {
        assert!(
            turns
                .iter()
                .any(|t| t["block"] == block && t["surface"] == surface),
            "{block}: {turns:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// キューブの BS のマイケルソン: BS の面（分けない面）で反射する経路は、その面で折り返す光束（`face`）。BS の中で
/// 反射して分ける面をもう一度通る経路も、経路の文字と一緒に光束になる
#[test]
fn bs_face_rows_are_beams() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let dir = std::env::temp_dir().join(format!("lb-nsc-bs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let txt = std::fs::read_to_string(format!("{root}/tests/splitter/mich_RT.json")).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&txt).unwrap();
    // 膜のファイルの要らない分岐比で
    let bs = v["blocks"][2].as_object_mut().unwrap();
    bs.remove("ar");
    bs.remove("coat");
    bs.insert("ratio".into(), 0.5.into());
    let f = dir.join("mich.json");
    std::fs::write(&f, v.to_string()).unwrap();
    let f = f.display().to_string();
    let mut a = vec!["nsc", &f];
    a.extend(OPTS);
    let k = a.iter().position(|x| *x == "--paths").unwrap();
    a[k + 1] = "60";
    let v = run(&a);
    let rows = v["paths"].as_array().unwrap();
    let faces: Vec<(&serde_json::Value, &serde_json::Value)> = rows
        .iter()
        .map(|r| &r["sequential"])
        .filter(|q| q["kind"] == "beam" && q["turn"]["block"] == "BS")
        .map(|q| (&q["path"], &q["turn"]["face"]))
        .collect();
    for want in [("TT", "b"), ("TR", "b"), ("RR", "c")] {
        assert!(
            faces.iter().any(|(p, f)| *p == want.0 && *f == want.1),
            "{want:?}: {faces:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// 鏡で折り返す系（往復）: 主の経路の鏡の反射を含む 3 回・5 回反射の経路もゴーストの行になり、その組はゴーストの
/// 解析の一覧にある。鏡の面はゴーストの反射の面にならない（鏡で戻るだけの経路は none）
#[test]
fn round_trip_ghost_rows_are_ghosts() {
    let dir = std::env::temp_dir().join(format!("lb-nsc-rt-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut t = String::from(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 4\nFTYP 0 0 1 1 0 0 0\n\
         XFLN 0 0\nYFLN 0 1\nFWGN 1 1\nWAVM 1 0.8 1\nPWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n",
    );
    let glass = "  GLAS ___BLANK 1 0 1.5 0 0 0 0 0 0\n";
    let mirror = "  GLAS MIRROR 0 0 0 0 0 0 0 0 0\n";
    let surfs = [
        (0.0, 5.0, ""),
        (0.02, 10.0, glass),
        (0.0, 20.0, ""),
        (0.0, -20.0, mirror),
        (0.0, -10.0, glass),
        (0.02, -5.0, ""),
    ];
    for (k, (c, d, g)) in surfs.iter().enumerate() {
        t += &format!("SURF {}\n", k + 1);
        if k == 0 {
            t += "  STOP\n";
        }
        t += &format!("  TYPE STANDARD\n  CURV {c}\n  DISZ {d}\n{g}");
    }
    t += "SURF 7\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let f = dir.join("rt.zmx");
    std::fs::write(&f, t).unwrap();
    let f = f.display().to_string();
    let mut a = vec!["nsc", &f];
    a.extend(OPTS);
    let v = run(&a);
    let rows = v["paths"].as_array().unwrap();
    let got: Vec<(u64, u64, u64)> = rows
        .iter()
        .filter(|r| r["sequential"]["kind"] == "ghost")
        .map(|r| {
            let q = &r["sequential"];
            (
                r["reflections"].as_u64().unwrap(),
                q["a"].as_u64().unwrap(),
                q["b"].as_u64().unwrap(),
            )
        })
        .collect();
    // 往きの面 2 で戻す 3 回反射、戻りの面 5・3、6・2 の 5 回反射（鏡を 3 回）、戻りの面 6・5 の 3 回反射
    for want in [(3, 3, 2), (5, 5, 3), (5, 6, 2), (3, 6, 5)] {
        assert!(got.contains(&want), "{want:?} not in {got:?}");
    }
    let g = run(&["ghost", &f, "--json"]);
    let pairs: Vec<(u64, u64)> = g["ghosts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["a"].as_u64().unwrap(), r["b"].as_u64().unwrap()))
        .collect();
    for (_, a, b) in &got {
        assert!(pairs.contains(&(*a, *b)), "({a}, {b}) not in {pairs:?}");
    }
    // 鏡（面 4）で戻るだけの 3 回反射（戻りの面 3 で反射して鏡へ）はゴーストでない
    let back = rows
        .iter()
        .find(|r| {
            r["events"].as_str().unwrap().starts_with(
                "lens1.S2 T > lens1.S3 T > mirror1.S4 R > lens1.S3 R > mirror1.S4 R > lens1.S3 T",
            ) && r["reflections"] == 3
        })
        .expect("the path back from the mirror");
    assert_eq!(back["sequential"]["kind"], "none", "{back}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 遅延線（P25、像面の大きさを書いていない折り返しの系）: 既定の検出器は像面に着く光束の大きさで、像面の位置を
/// 横切る途中の光束（V ブロックの 1 回目の反射の後）を受けない。前は系の面の半直径の最大（V ブロックの口、半幅
/// 22.4 mm）で、1 位が順次の系に無い鏡 2 回の経路（パワー 1）になっていた。1 位は順次の系（反射 6 回、N-BK7 の
/// 裸の面 2 回の透過）
#[test]
fn delay_line_detector_takes_the_image_beam() {
    let mut a = vec!["nsc", "examples/projects/P25_delay_line.json"];
    a.extend(OPTS);
    let v = run(&a);
    let d = &v["detectors"][0];
    let h = d["half_mm"][0].as_f64().unwrap();
    assert!(h > 1.0 && h < 3.0, "{d}");
    let r = &v["paths"][0];
    assert_eq!(r["sequential"]["kind"], "system", "{r}");
    assert_eq!(r["reflections"], 6, "{r}");
    let p = r["power_w"].as_f64().unwrap();
    assert!((p - 0.917873).abs() < 1e-5, "{p}");
}
