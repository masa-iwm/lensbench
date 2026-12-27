//! 壊れた .zmx で panic・メモリ確保の暴走をしない（数の欄を 1 つずつ壊して読む。誤りを返すのはよい）

use lensbench_formats::zmx::{self, LoadOptions};
use std::path::PathBuf;

#[test]
fn broken_numbers_do_not_panic() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let txt = lensbench_core::glass::read_text(&root.join("tests/refs/A0/system.zmx")).unwrap();
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let lines: Vec<&str> = txt.lines().collect();
    let mut cases = 0;
    let mut panics = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        for k in 1..toks.len() {
            if toks[k].parse::<f64>().is_err() {
                continue;
            }
            for bad in ["-1", "1e9", "1e300", "abc", "NaN", "2.5"] {
                let mut t2 = toks.clone();
                t2[k] = bad;
                let indent = if line.starts_with("  ") { "  " } else { "" };
                let mut l2 = lines.clone();
                let new = format!("{indent}{}", t2.join(" "));
                l2[i] = &new;
                let src = l2.join("\n");
                cases += 1;
                let r = std::panic::catch_unwind(|| {
                    if let Ok(raw) = zmx::parse_text(&src) {
                        let _ = zmx::build(&raw, &opt, &opt.catalog_dirs, None);
                    }
                });
                if r.is_err() {
                    panics.push(new.clone());
                }
            }
        }
    }
    assert!(cases > 200, "{cases}");
    assert!(
        panics.is_empty(),
        "panic した行（{} / {cases}）:\n{}",
        panics.len(),
        panics.join("\n")
    );
}

/// 面の番号・構成の番号が大きく外れたマルチコンフィグの行でも、行の数や番号だけ回らずにすぐ終わる
#[test]
fn far_multi_configuration_numbers_end_at_once() {
    let head = |unit: &str| {
        format!(
            "MODE SEQ\nUNIT {unit}\nENPD 1\nFTYP 0 0 1 1 0 0 0\nXFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  DISZ 100\nSURF 1\n  TYPE STANDARD\n  STOP\n  DISZ 50\nSURF 2\n  TYPE STANDARD\n  DISZ 0\n"
        )
    };
    for unit in ["MM", "IN"] {
        for rows in [
            "MNUM 1 1\nIGNM -1000000000 1 1 0 1\n",
            "MNUM 1 1\nIGNM -9223372036854775808 1 1 0 9223372036854775807\n",
            "MNUM 1 1\nTHIC 0 9000000000000000000 1\n",
            "MNUM 1 1\nWAVE -9223372036854775808 1 0.5\n",
            "MNUM 1 1\nPRAM 1 1 1 0 9223372036854775807\n",
        ] {
            let t0 = std::time::Instant::now();
            if let Ok(raw) = zmx::parse_text(&(head(unit) + rows)) {
                assert!(raw.mce.len() < 10, "{rows}: {} rows", raw.mce.len());
                let _ = zmx::build(&raw, &LoadOptions::default(), &[], None);
            }
            assert!(t0.elapsed().as_secs() < 5, "{unit} {rows}");
        }
    }
}
