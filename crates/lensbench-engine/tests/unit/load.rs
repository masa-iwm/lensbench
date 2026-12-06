//! `lensbench_engine::load` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_engine::load::*;

/// 途中で止まるマクロのソルブ: 既定は注意だけで読み、strict_macros なら誤り
#[test]
fn strict_macros_turns_the_macro_warning_into_an_error() {
    let d = std::env::temp_dir().join(format!("lb_strict_macros_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(
        d.join("LBMID.ZPL"),
        "SOLVERETURN -0.03\nx = nosuchvar\nSOLVERETURN 1\n",
    )
    .unwrap();
    let zmx = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 3 1 0 0 0\n\
XFLN 0 0 0\nYFLN 0 14 20\nFWGN 1 1 1\nWAVM 1 0.5876 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 5\n  GLAS ___BLANK 1 0 1.5168 64.17 0 0 0 0 0\n  DIAM 6 1 0 0 1 \"\"\n\
SURF 2\n  TYPE STANDARD\n  CURV -1.23e-2 12 0 0 0 \"LBMID\"\n  DISZ 45\n  DIAM 6 1 0 0 1 \"\"\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n";
    let f = d.join("s.zmx");
    std::fs::write(&f, zmx).unwrap();
    let mut c = SysSpec {
        file: f,
        cfg: 1,
        ..Default::default()
    };
    let (s, notes) = load_file_notes(&c).unwrap();
    assert_eq!(s.surfaces[2].c, -0.03);
    assert!(notes.iter().any(|n| n.contains("LBMID")), "{notes:?}");
    c.strict_macros = true;
    let e = load_file_notes(&c).unwrap_err().to_string();
    assert!(e.contains("strict macros") && e.contains("LBMID"), "{e}");
    // 和訳で外の文と中の注意の両方が訳される（中の注意は「: 」を跨ぐ {e}）
    lensbench_lang::register();
    let ja = lensbench_core::i18n::translate(&e);
    assert!(
        ja.contains("厳密な読込") && ja.contains("面 2 の") && !ja.contains("macro solve"),
        "{ja}"
    );
    let _ = std::fs::remove_dir_all(&d);
}
