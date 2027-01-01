//! 面を選ぶ解析。解析に渡す面をブロックの面の名前（`id:i`・`id:i:back`）で: 番号で渡したときと同じ結果

use std::process::Command;

fn output(args: &[&str]) -> std::process::Output {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(root)
        .args(args)
        .env_remove("LENSBENCH_GLASSCAT")
        .output()
        .unwrap()
}

fn json(args: &[&str]) -> serde_json::Value {
    let o = output(args);
    assert!(
        o.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    serde_json::from_slice(&o.stdout).unwrap()
}

/// 鏡で往復する系（玉 L を往きと戻りで通る）で、戻りの面を名前で
#[test]
fn surfaces_by_block_names() {
    let p = "examples/projects/P4_double_pass.json";
    let fwd = json(&["surface-data", p, "--surf", "L:0", "--json"]);
    let back = json(&["surface-data", p, "--surf", "L:0:back", "--json"]);
    let (jf, jb) = (
        fwd["surf"].as_u64().unwrap(),
        back["surf"].as_u64().unwrap(),
    );
    assert!(jb > jf, "{jf} {jb}");
    let by_number = json(&["surface-data", p, "--surf", &jb.to_string(), "--json"]);
    assert_eq!(back, by_number);
    // 省ける面の引数（footprint の surface）と並び（trace の surface）も
    let a = json(&["footprint", p, "--surface", "L:1:back", "--json"]);
    let b = json(&["footprint", p, "--surface", &(jb - 1).to_string(), "--json"]);
    assert_eq!(a, b);
    // 無い名前は誤り
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(root)
        .args(["surface-data", p, "--surf", "L:9"])
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("L:9"));
}

/// プロジェクトを .zmx に書いて読み直しても、footprint の半直径・埋まり方・輪郭は同じ。.zmx では半直径を決めていない面が
/// 自動（光線の届く半径）になるが、それは光束の大きさで面の縁ではない
#[test]
fn a_footprint_is_the_same_through_a_zmx() {
    let dir = std::env::temp_dir().join(format!("lb_footprint_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.join("p.zmx").display().to_string();
    let (mut open, mut edged) = (0, 0);
    for p in ["P1_tilted", "P16_twyman_green", "P20_mach_zehnder"] {
        let p = format!("examples/projects/{p}.json");
        assert!(output(&["zmx", &p, "--out", &to]).status.success());
        for j in 1.. {
            let surf = j.to_string();
            let args = |p| ["footprint", p, "--surface", &surf, "--rays", "5", "--json"];
            let o = output(&args(&p));
            if !o.status.success() {
                break;
            }
            let a: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
            // ほかの経路だけにある面は、.zmx では無視する面になる
            let o = output(&args(&to));
            if String::from_utf8_lossy(&o.stderr).contains("is ignored") {
                continue;
            }
            let b: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
            let near = |x: &serde_json::Value, y: &serde_json::Value| match (x.as_f64(), y.as_f64())
            {
                (Some(x), Some(y)) => (x - y).abs() < 1e-6,
                _ => x == y,
            };
            for k in ["semi", "fill", "max_radius"] {
                assert!(near(&a[k], &b[k]), "{p} {j} {k}: {} {}", a[k], b[k]);
            }
            let lines = |v: &serde_json::Value| v["aperture"].as_array().unwrap().len();
            assert_eq!(lines(&a), lines(&b), "{p} {j}");
            match a["semi"].is_null() {
                true => open += 1,
                false => edged += 1,
            }
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(open > 5 && edged > 5, "{open} {edged}");
}
