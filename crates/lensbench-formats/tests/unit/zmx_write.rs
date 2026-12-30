//! `lensbench_formats::zmx_write` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_formats::zmx::merit::MeritRow;
use lensbench_formats::zmx_write::insert_merit;

#[test]
fn merit_before_mnum() {
    let rows = [
        MeritRow::blank("a\nb"),
        MeritRow::new("EFFL", [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], 50.0, 0.5),
    ];
    let block = "BLNK a b\r\nEFFL 0 1 0 0 0 0 50 0.5 0 0\r\n";
    let t = "SURF 0\r\n  DISZ 0\r\nMNUM 2 1\r\nTHIC 1 1 5 0 0 0 1 1 1 0 0 \"\" 0\r\n";
    let got = insert_merit(t, &rows);
    assert_eq!(
        got,
        format!("SURF 0\r\n  DISZ 0\r\n{block}MNUM 2 1\r\nTHIC 1 1 5 0 0 0 1 1 1 0 0 \"\" 0\r\n")
    );
    assert_eq!(
        insert_merit("SURF 0\r\n", &rows),
        format!("SURF 0\r\n{block}")
    );
}

/// マルチコンフィグの表の無い系では、構成 2 以降の行（最初の CONF n > 1 から後）を書かずに注意を返す
#[test]
fn merit_without_mce_drops_later_configs() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s = lensbench_formats::zmx::load_with(
        &root.join("tests/refs/A0/system.zmx"),
        &lensbench_formats::zmx::LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap();
    let z = [0.0; 8];
    let rows = [
        MeritRow::new("EFFL", [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], 50.0, 1.0),
        MeritRow::new("CONF", [2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], 0.0, 0.0),
        MeritRow::new("TOTR", z, 80.0, 1.0),
    ];
    let dir = std::env::temp_dir().join(format!("lb_merit_mce_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("out.zmx");
    let notes = lensbench_formats::zmx_write::save_with_merit(&path, &s, &rows).unwrap();
    assert!(
        notes
            .iter()
            .any(|n| n.contains("configurations 2 and later")),
        "{notes:?}"
    );
    let mf = lensbench_formats::zmx::merit::merit_function(&path).unwrap();
    let ops: Vec<&str> = mf.rows.iter().map(|r| r.op.as_str()).collect();
    assert_eq!(ops, ["EFFL"]);
    std::fs::remove_dir_all(&dir).ok();
}

/// 名前・コメントの改行は空白にする（次の行が別の行の指定として読まれない）
#[test]
fn line_breaks_in_names_stay_on_their_line() {
    use lensbench_formats::zmx;
    let t = "MODE SEQ\nUNIT MM\nENPD 1\nFTYP 0 0 1 1 0 0 0\nXFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.55 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  DISZ 100\nSURF 1\n  TYPE STANDARD\n  STOP\n  DISZ 50\nSURF 2\n  TYPE STANDARD\n  DISZ 0\n";
    let opt = zmx::LoadOptions::default();
    let read = |t: &str| zmx::build(&zmx::parse_text(t).unwrap(), &opt, &[], None).unwrap();
    let mut s = read(t);
    s.edit_raw(|p| {
        p.name = "a\nENPD 7".into();
        p.surfaces[1].comment = "b\r\n  DISZ 9".into();
        Ok(())
    })
    .unwrap();
    let back = read(&lensbench_formats::zmx_write::write(&s).unwrap());
    assert_eq!(back.name, "a ENPD 7");
    assert_eq!(back.surfaces[1].comment, "b    DISZ 9");
    assert_eq!((back.aperture.1, back.surfaces[1].t), (1.0, 50.0));
    // 膜ファイルの名前も 1 行に書く
    s.edit_raw(|p| {
        p.coating_file = Some("c\nENPD 7".into());
        Ok(())
    })
    .unwrap();
    let t = lensbench_formats::zmx_write::write(&s).unwrap();
    assert!(!t.lines().any(|l| l == "ENPD 7"), "{t}");
    // 材料とカタログの名前も
    s.edit_raw(|p| {
        let g = lensbench_core::glass::Glass {
            name: "g\nENPD 7".into(),
            catalog: "k\nENPD 7".into(),
            formula: 1,
            c: vec![2.25, 0.0, 0.0, 0.0, 0.0, 0.0],
            td: [0.0; 7],
            ld: None,
            it: Vec::new(),
            props: None,
            status: None,
            no_substitute: false,
        };
        p.surfaces[1].mat = lensbench_core::surface::Material::Glass(g.name.clone());
        std::sync::Arc::make_mut(&mut p.glasses).insert(g.name.clone(), g);
        Ok(())
    })
    .unwrap();
    let t = lensbench_formats::zmx_write::write(&s).unwrap();
    assert!(!t.lines().any(|l| l.starts_with("ENPD 7")), "{t}");
    assert!(
        t.contains("GCAT k ENPD 7") && t.contains("GLAS g ENPD 7 "),
        "{t}"
    );
}
