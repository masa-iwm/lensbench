//! プロジェクト・系ファイルの `coating_tables`（膜の実測表のファイル）: 開くだけで使い、CLI と serve（GUI）で同じ結果、
//! 解析の `--coatings` で渡したのと同じ
use crate::serve::Server;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn run(args: &[&str]) -> Value {
    run_in(Path::new(ROOT), args)
}

fn run_in(dir: &Path, args: &[&str]) -> Value {
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(dir)
        .args(args)
        .env_remove("LENSBENCH_GLASSCAT")
        .env_remove("LENSBENCH_COATINGS")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{args:?}: {err}");
    serde_json::from_slice(&o.stdout).unwrap()
}

/// 面 1 に膜 MEAS（膜ファイルに無い）を付けた単レンズ。tables は `coating_tables`
fn project(tables: &[&str]) -> Value {
    json!({
        "format": "lensbench-project",
        "format_version": 2,
        "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0], [0, 5]]},
        "coating_tables": tables,
        "blocks": [
            {"type": "stop", "semi": 2},
            {"type": "air", "t": 5},
            {"type": "lens", "id": "L", "source": {"surfaces": [
                {"radius": 50.0, "semi": 5.0, "t": 4.0, "medium": "N-BK7", "coating": "MEAS"},
                {"radius": -50.0, "semi": 5.0}
            ]}},
            {"type": "air", "t": 40}
        ]
    })
}

/// 位相のある実測表（s と p で位相が違う）
fn table() -> String {
    let mut t = "LBCT 1\nKEY MEAS|AIR|N-BK7\nWAVE 0.55\n".to_string();
    for a in 0..=80 {
        let a = a as f64;
        let (ps, pp) = (0.3 + 0.002 * a, -0.4 + 0.004 * a);
        let (m, n) = (0.97, 0.96 - 0.0005 * a);
        t += &format!(
            "{a:?} {} {} {} {}\n",
            m * f64::cos(ps),
            m * f64::sin(ps),
            n * f64::cos(pp),
            n * f64::sin(pp)
        );
    }
    t
}

#[test]
fn project_coating_tables_match_cli_and_serve() {
    let dir = std::env::temp_dir().join(format!("lb_coat_tables_{}", std::process::id()));
    std::fs::create_dir_all(dir.join("coat")).unwrap();
    std::fs::write(dir.join("coat/meas.lbct"), table()).unwrap();
    let with = dir.join("with.json");
    std::fs::write(&with, project(&["coat/meas.lbct"]).to_string()).unwrap();
    let without = dir.join("without.json");
    std::fs::write(&without, project(&[]).to_string()).unwrap();
    let glass = Path::new(ROOT).join("tests/glass").display().to_string();
    let (with, without) = (with.display().to_string(), without.display().to_string());
    let table = dir.join("coat/meas.lbct").display().to_string();

    // 表が無ければ実測表が要る、プロジェクトの表で measured
    let c0 = run(&["coatings", &without, "--glass-dir", &glass, "--json"]);
    assert_eq!(c0["needs_table"].as_array().unwrap().len(), 1, "{c0}");
    let c1 = run(&["coatings", &with, "--glass-dir", &glass, "--json"]);
    assert_eq!(c1["needs_table"], json!([]), "{c1}");
    let ifs = &c1["configurations"][0]["interfaces"];
    assert_eq!(ifs[0]["key"], "MEAS|AIR|N-BK7", "{c1}");
    assert_eq!(ifs[0]["kind"], "measured", "{c1}");
    // 解析に --coatings で渡したのと同じ
    let c2 = run(&[
        "coatings",
        &without,
        "--glass-dir",
        &glass,
        "--coatings",
        &table,
        "--json",
    ]);
    assert_eq!(c1["configurations"], c2["configurations"]);

    // 偏光の追跡（系の膜を使う）: CLI と serve（GUI が使う口）で同じ、表の位相が効く
    let prt = [
        "pol-ray-trace",
        "--glass-dir",
        &glass,
        "--py",
        "0.7",
        "--json",
    ];
    let cli = run(&[&[prt[0], with.as_str()], &prt[1..]].concat());
    let mut sv = Server::start(&[]);
    sv.call("load", json!({ "file": with, "glass_dirs": [glass] }));
    let serve = sv.call("analyze", json!({ "cmd": "pol-ray-trace", "py": 0.7 }));
    sv.stop();
    assert_eq!(cli["surfaces"], serve["surfaces"]);
    // 膜 MEAS の面（絞りの次）: 表の位相（s は正、p は負）が係数に入る
    let t = &cli["surfaces"][1]["ray_t"];
    let im = |k: usize| t[k][1].as_f64().unwrap();
    assert!(im(0) > 0.28 && im(1) < -0.35, "{t}");

    // 系ファイルに書き出すと表のパスも残り（書く先のフォルダからの相対パス）、読み直しても同じ。プロジェクトを
    // 相対パスで渡しても、フォルダごと動かしても
    let up = dir.parent().unwrap();
    let name = dir.file_name().unwrap().to_str().unwrap().to_string();
    let (proj, out) = (format!("{name}/with.json"), format!("{name}/out/sys.json"));
    std::fs::create_dir_all(dir.join("out")).unwrap();
    run_in(
        up,
        &[
            "convert",
            &proj,
            "--glass-dir",
            &glass,
            "-o",
            &out,
            "--json",
        ],
    );
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("out/sys.json")).unwrap()).unwrap();
    assert_eq!(v["system"]["coating_tables"], json!(["../coat/meas.lbct"]));
    let moved = dir.with_file_name(format!("{name}_moved"));
    std::fs::remove_dir_all(&moved).ok();
    std::fs::rename(&dir, &moved).unwrap();
    let dir = moved;
    let sys = dir.join("out/sys.json").display().to_string();
    let again = run(&[&[prt[0], sys.as_str()], &prt[1..]].concat());
    assert_eq!(cli["surfaces"], again["surfaces"]);

    // 取り込んだプロジェクトの表も、取り込む側の系に入る（別のフォルダから取り込んでも、表のパスは取り込んだファイルから）
    std::fs::create_dir_all(dir.join("outer")).unwrap();
    let outer = json!({
        "format": "lensbench-project",
        "format_version": 2,
        "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{"um": 0.55}],
        "aperture": {"type": "epd", "value": 4},
        "fields": {"type": "angle", "points": [[0, 0], [0, 5]]},
        "blocks": [
            {"type": "stop", "semi": 2},
            {"type": "import", "id": "T", "source": {"file": {"path": "../with.json"}}}
        ]
    });
    let outer_p = dir.join("outer/outer.json");
    std::fs::write(&outer_p, outer.to_string()).unwrap();
    let c3 = run(&[
        "coatings",
        &outer_p.display().to_string(),
        "--glass-dir",
        &glass,
        "--json",
    ]);
    assert_eq!(c3["needs_table"], json!([]), "{c3}");
    std::fs::remove_dir_all(&dir).ok();
}

/// 膜ファイル（プロジェクトの相対パスの `coating_file`）を使う系の hash は作業フォルダによらず、隣の自動の表も入る。
/// 系ファイルには書く先からの相対パスで書き、別の作業フォルダで読んでも注意は出ず hash も同じ
#[test]
fn coating_file_hash_is_independent_of_the_working_folder() {
    let dir = std::env::temp_dir().join(format!("lb_coat_cwd_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        Path::new(ROOT).join("tests/ghost/LBGHOST.DAT"),
        dir.join("COAT.DAT"),
    )
    .unwrap();
    std::fs::write(dir.join("MEAS.lbct"), table()).unwrap();
    let mut p = project(&[]);
    p["coating_file"] = json!("COAT.DAT");
    std::fs::write(dir.join("p.json"), p.to_string()).unwrap();
    let glass = Path::new(ROOT).join("tests/glass").display().to_string();
    let up = dir.parent().unwrap();
    let name = dir.file_name().unwrap().to_str().unwrap().to_string();
    let convert = |cwd: &Path, src: &str, out: &str| {
        run_in(
            cwd,
            &["convert", src, "--glass-dir", &glass, "-o", out, "--json"],
        );
        let o = if cwd == up {
            up.join(out)
        } else {
            dir.join(out)
        };
        serde_json::from_str::<Value>(&std::fs::read_to_string(o).unwrap()).unwrap()
    };
    let a = convert(&dir, "p.json", "a.json");
    let b = convert(up, &format!("{name}/p.json"), &format!("{name}/b.json"));
    assert_eq!(a["hash"], b["hash"]);
    assert_eq!(
        a["system"]["coating_file"],
        json!("COAT.DAT"),
        "{}",
        a["system"]
    );
    let files: Vec<&str> = a["system"]["coating_files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(files, ["COAT.DAT", "MEAS.lbct"]);
    // 系ファイルを別の作業フォルダで読む
    let c = convert(up, &format!("{name}/a.json"), &format!("{name}/c.json"));
    assert_eq!(c["hash"], a["hash"]);
    let info = run_in(
        up,
        &[
            "info",
            &format!("{name}/a.json"),
            "--glass-dir",
            &glass,
            "--json",
        ],
    );
    assert_eq!(info["system_hash"], a["hash"], "{info}");
    let notes = info["notes"].to_string();
    assert!(!notes.contains("coating file"), "{notes}");
    std::fs::remove_dir_all(&dir).ok();
}
