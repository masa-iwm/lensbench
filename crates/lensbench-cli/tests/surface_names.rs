//! 解析に渡す面をブロックの面の名前（`id:i`・`id:i:back`）で: 番号で渡したときと同じ結果

use std::process::Command;

fn json(args: &[&str]) -> serde_json::Value {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let o = Command::new(env!("CARGO_BIN_EXE_lensbench"))
        .current_dir(root)
        .args(args)
        .env_remove("LENSBENCH_GLASSCAT")
        .output()
        .unwrap();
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
