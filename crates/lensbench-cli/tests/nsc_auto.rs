//! 非順次の追跡の分け方の auto と、出来事の数の上限: 面の多い系では決まった分岐の枝が面数の何乗にも
//! 増えるので、光源の一部を先に追って見積もり、多すぎればモンテカルロにする。上限で止めた光が多ければ誤り

use std::process::Command;

fn run(args: &[&str]) -> (bool, serde_json::Value, String) {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(root)
        .args(args)
        .env_remove("LENSBENCH_GLASSCAT")
        .output()
        .unwrap();
    (
        o.status.success(),
        serde_json::from_slice(&o.stdout).unwrap_or(serde_json::Value::Null),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

/// 空気中に膜の無い板（n = 1.5、厚さ 2、間隔 3）を n 枚並べた系（境界 2n）
fn plates(n: usize) -> String {
    let mut t = String::from(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 4\nFTYP 0 0 1 1 0 0 0\n\
         XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
         SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
         SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 3\n",
    );
    for i in 0..n {
        let j = 2 + 2 * i;
        t += &format!(
            "SURF {j}\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 2\n  GLAS ___BLANK 1 0 1.5 0 0 0 0 0 0\n  DIAM 5 1\n\
             SURF {}\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 3\n  DIAM 5 1\n",
            j + 1
        );
    }
    t += &format!(
        "SURF {}\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
        2 + 2 * n
    );
    t
}

fn write(name: &str, text: &str) -> String {
    let dir = std::env::temp_dir().join(format!("lb-nsc-auto-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(name);
    std::fs::write(&f, text).unwrap();
    f.display().to_string()
}

/// 板 1 枚は決まった分岐のまま、板 12 枚（境界 24）は決まった分岐の枝が多すぎるのでモンテカルロにして知らせる。
/// split を deterministic と明示すれば見積もらない（ここでは光源を 3 × 3 に減らして回す）
#[test]
fn auto_split_switches_to_monte_carlo_when_branches_explode() {
    let one = write("plates1.zmx", &plates(1));
    let (ok, v, err) = run(&["nsc", &one, "--json"]);
    assert!(ok, "{err}");
    assert_eq!(v["split"], "deterministic", "{v}");

    let many = write("plates12.zmx", &plates(12));
    let (ok, v, err) = run(&["nsc", &many, "--json"]);
    assert!(ok, "{err}");
    assert_eq!(v["split"], "monte-carlo");
    let w = v["warnings"].to_string();
    assert!(w.contains("split auto used monte-carlo"), "{w}");
    assert_eq!(v["budget"]["truncated_w"], 0.0, "{}", v["budget"]);

    let (ok, v, err) = run(&[
        "nsc",
        &many,
        "--split",
        "deterministic",
        "--grid",
        "3",
        "--json",
    ]);
    assert!(ok, "{err}");
    assert_eq!(v["split"], "deterministic");
    assert!(!v["warnings"].to_string().contains("split auto"));
}

/// 出来事の数の上限で光源のパワーの 1 % を超えて止まれば誤り
#[test]
fn many_truncated_rays_are_an_error() {
    let one = write("plates1b.zmx", &plates(1));
    let (ok, _, err) = run(&["nsc", &one, "--max-events", "2", "--json"]);
    assert!(!ok);
    assert!(err.contains("stopped at the event limit"), "{err}");
}
