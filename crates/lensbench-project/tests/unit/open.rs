//! `lensbench_project::open` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::error::code;
use std::path::Path;

use lensbench_project::open::*;

#[test]
fn missing_file_is_io() {
    let o = OpenSpec {
        cfg: 1,
        ..Default::default()
    };
    for f in ["nosuch.zmx", "nosuch.json", "nosuch.lbsys.json"] {
        let e = open(Path::new(f), &o).unwrap_err();
        assert_eq!(e.kind(), "io", "{f}: {e}");
        assert_eq!(e.code(), code::FILE_NOT_FOUND, "{f}: {e}");
    }
}

#[test]
fn bad_arguments_are_invalid() {
    let o = OpenSpec {
        cfg: 0,
        ..Default::default()
    };
    let e = open(Path::new("x.zmx"), &o).unwrap_err();
    assert_eq!((e.kind(), e.code()), ("invalid", code::BAD_ARGUMENT));
}

#[test]
fn file_kinds() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let prj = root.join("examples/projects/P10_catalog_four.json");
    assert_eq!(FileKind::of(&prj), FileKind::Project);
    assert_eq!(
        FileKind::of(&root.join("tests/refs/A0/system.zmx")),
        FileKind::Zmx
    );
    let a0 = lensbench_formats::zmx::load_with(
        &root.join("tests/refs/A0/system.zmx"),
        &lensbench_formats::zmx::LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap();
    let s = lensbench_project::sysfile::to_string(&a0).unwrap();
    let dir = std::env::temp_dir().join(format!("lb_open_kind_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("sys.JSON");
    std::fs::write(&f, s).unwrap();
    assert_eq!(FileKind::of(&f), FileKind::SystemFile);
    let _ = std::fs::remove_dir_all(&dir);
}

/// プロジェクトでも追跡する波長を置き換えて読める（重みは 1、主波長の番号はそのまま。番号が並びを越えれば誤り）
#[test]
fn project_with_replaced_wavelengths() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let glass = [root.join("tests/glass")];
    let src = Source::read(&root.join("examples/projects/P16_twyman_green.json")).unwrap();
    let o = OpenSpec {
        glass_dirs: &glass,
        cfg: 1,
        state: Some("reference arm"),
        wavelengths: Some(vec![0.84, 0.83, 0.85]),
        ..Default::default()
    };
    let s = src.open(&o).unwrap().system;
    assert_eq!(s.wavelengths, vec![0.84, 0.83, 0.85]);
    assert_eq!(s.weights, vec![1.0; 3]);
    assert_eq!(s.primary, 0);
    let plain = src
        .open(&OpenSpec {
            wavelengths: None,
            ..o.clone()
        })
        .unwrap()
        .system;
    assert_eq!(s.surfaces.len(), plain.surfaces.len());
    let e = src
        .open(&OpenSpec {
            wavelengths: Some(Vec::new()),
            ..o
        })
        .unwrap_err();
    assert!(e.to_string().contains("primary wavelength 1"), "{e}");
}

/// 波長を置き換えるときに主波長の番号も決められる（元の番号が新しい並びを越えていても読める）。.zmx も同じ
#[test]
fn replaced_wavelengths_with_their_primary() {
    let dir = std::env::temp_dir().join(format!("lb_open_primary_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let z = dir.join("s.zmx");
    std::fs::write(
        &z,
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 5\nFTYP 0 0 1 3 0 0 0\nXFLN 0\nYFLN 0\nFWGN 1\n\
WAVM 1 0.48 1\nWAVM 2 0.55 1\nWAVM 3 0.65 1\nPWAV 2\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 10\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
    )
    .unwrap();
    let p = dir.join("p.json");
    std::fs::write(
        &p,
        r#"{"wavelengths": [{"um": 0.48}, {"um": 0.55}, {"um": 0.65}], "primary": 2,
            "aperture": {"type": "epd", "value": 5}, "fields": {"type": "angle", "points": [[0, 0]]},
            "blocks": [{"type": "stop", "semi": 5}, {"type": "air", "t": 10}]}"#,
    )
    .unwrap();
    for f in [&z, &p] {
        let src = Source::read(f).unwrap();
        let o = OpenSpec {
            cfg: 1,
            wavelengths: Some(vec![0.84]),
            primary: Some(1),
            ..Default::default()
        };
        let s = src.open(&o).unwrap().system;
        assert_eq!((s.wavelengths.clone(), s.primary), (vec![0.84], 0));
        // 番号を与えなければ元の番号のまま
        let e = src.open(&OpenSpec { primary: None, ..o }).unwrap_err();
        assert!(e.to_string().contains("primary wavelength 2"), "{e}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// プロジェクトは 1 回読んで、状態・経路・状態ごとの系をそこから引く（ファイルから直に読んだものと同じ）
#[test]
fn source_reads_the_project_once() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let glass = [root.join("tests/glass")];
    for f in ["P16_twyman_green.json", "P6_states_focus_group.json"] {
        let path = root.join("examples/projects").join(f);
        let src = Source::read(&path).unwrap();
        assert_eq!(src.kind(), FileKind::Project);
        assert!(src.project_text().is_some());
        let names = src.states();
        assert_eq!(names, src.project().unwrap().state_names());
        let mut states: Vec<Option<&str>> = vec![None];
        states.extend(names.iter().map(|s| Some(s.as_str())));
        for st in states {
            let o = OpenSpec {
                glass_dirs: &glass,
                cfg: 1,
                state: st,
                ..Default::default()
            };
            let direct = open(&path, &o).unwrap().system;
            let s = src.open(&o).unwrap().system;
            // ガラスの表は HashMap で並びが毎回変わるので、鍵で並べて別に比べる
            let text = |x: &lensbench_core::System| {
                let mut rx = x.clone().into_prescription();
                let g: std::collections::BTreeMap<String, String> = rx
                    .glasses
                    .iter()
                    .map(|(k, v)| (k.clone(), format!("{v:?}")))
                    .collect();
                rx.glasses = Default::default();
                format!("{rx:?} {g:?}")
            };
            assert_eq!(text(&s), text(&direct), "{f} {st:?}");
            src.paths(&o).unwrap();
        }
    }
}

/// 誤りの符号は読む所を通っても残る（状態の名前・ガラス）
#[test]
fn codes_survive_open() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let glass = [root.join("tests/glass")];
    let p = root.join("examples/projects/P6_states_focus_group.json");
    let o = OpenSpec {
        glass_dirs: &glass,
        cfg: 1,
        state: Some("nosuch"),
        ..Default::default()
    };
    let e = open(&p, &o).unwrap_err();
    assert_eq!(
        (e.kind(), e.code()),
        ("invalid", code::STATE_NOT_FOUND),
        "{e}"
    );
    // ガラスのフォルダが空で、同梱にも無いカタログ（SCHOTT・OHARA は同梱から取る）
    let empty = std::env::temp_dir().join(format!("lb_open_code_{}", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    let src = std::fs::read_to_string(root.join("examples/projects/P5_triplet_blocks.json"))
        .unwrap()
        .replace("\"SCHOTT\"", "\"NOSUCHCAT\"")
        .replace(
            "../../tests/refs",
            &root
                .join("tests/refs")
                .display()
                .to_string()
                .replace('\\', "/"),
        );
    let proj = empty.join("p.json");
    std::fs::write(&proj, src).unwrap();
    let dirs = [empty.clone()];
    let o = OpenSpec {
        glass_dirs: &dirs,
        cfg: 1,
        ..Default::default()
    };
    let e = open(&proj, &o).unwrap_err();
    let _ = std::fs::remove_dir_all(&empty);
    assert_eq!(e.code(), code::GLASS_NOT_FOUND, "{e}");
    assert!(e.to_string().contains("--glass-dir"), "{e}");
}

#[test]
fn folder_is_io_with_its_own_message() {
    let o = OpenSpec {
        cfg: 1,
        ..Default::default()
    };
    let e = open(Path::new("."), &o).unwrap_err();
    assert_eq!((e.kind(), e.code()), ("io", code::IS_FOLDER));
    assert!(e.message().unwrap_or_default().contains("a folder"), "{e}");
}
