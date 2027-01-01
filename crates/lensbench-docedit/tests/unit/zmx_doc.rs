//! `lensbench_docedit::doc_from::zmx_doc` の試験: 試験の木と見本の .zmx の全部を開く文書の形（ブロックの種類と id の
//! 並び、状態の名前）を、期待値（`tests/data/zmx_outline.txt`）と比べる。開けないファイルは止まった段

use lensbench_docedit::doc_from::zmx_doc;
use lensbench_project::Block;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// ブロックの並びの形（`種類:id`、群の中と BS の口の先は括弧の中）
fn outline(bs: &[Block]) -> String {
    bs.iter()
        .map(|b| {
            let mut s = b.type_name().to_string();
            if !b.id().is_empty() {
                s = format!("{s}:{}", b.id());
            }
            match b {
                Block::Group { blocks, .. } => format!("{s}({})", outline(blocks)),
                Block::Splitter { spec, .. } if !spec.ports.is_empty() => {
                    let p = &spec.ports;
                    format!(
                        "{s}(b {}; c {}; d {})",
                        outline(&p.b),
                        outline(&p.c),
                        outline(&p.d)
                    )
                }
                _ => s,
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn zmx_files(d: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            zmx_files(&p, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("zmx")) {
            out.push(p);
        }
    }
}

/// 期待値と違う行（最初の 8 行まで。CI のログで違いが分かるように）
fn changed_lines(got: &str, want: &str) -> String {
    let w: Vec<&str> = want.lines().collect();
    let mut out = String::new();
    for (i, g) in got
        .lines()
        .enumerate()
        .filter(|(i, g)| w.get(*i) != Some(g))
        .take(8)
    {
        out.push_str(&format!(
            "\n  line {}: {g:?}\n     want: {:?}",
            i + 1,
            w.get(i).unwrap_or(&"")
        ));
    }
    if got.lines().count() != w.len() {
        out.push_str(&format!("\n  {} / {} lines", got.lines().count(), w.len()));
    }
    out
}

#[test]
fn zmx_files_open_as_the_expected_documents() {
    let root = root();
    let glass = vec![root.join("tests/glass")];
    let mut files = Vec::new();
    zmx_files(&root.join("tests"), &mut files);
    zmx_files(&root.join("examples"), &mut files);
    files.sort();
    let mut got = String::new();
    for f in &files {
        let name = f
            .strip_prefix(&root)
            .unwrap()
            .display()
            .to_string()
            .replace('\\', "/");
        let line = match zmx_doc(f, &glass, &[]) {
            Ok((p, comments)) => {
                let states: Vec<&str> = p.states.iter().map(|s| s.name.as_str()).collect();
                let mut l = outline(&p.blocks);
                if !states.is_empty() {
                    l = format!("{l} | states {}", states.join(", "));
                }
                if !comments.is_empty() {
                    l = format!("{l} | comments {}", comments.len());
                }
                l
            }
            Err(e) => format!("! {}", e.stage()),
        };
        got.push_str(&format!("{name}: {line}\n"));
    }
    let want =
        std::fs::read_to_string(root.join("crates/lensbench-docedit/tests/data/zmx_outline.txt"))
            .unwrap_or_default()
            // Windows の autocrlf で改行が CRLF になっていても同じ
            .replace("\r\n", "\n");
    if got != want {
        let at = std::env::temp_dir().join("zmx_outline.txt");
        std::fs::write(&at, &got).unwrap();
        panic!(
            "the documents differ from tests/data/zmx_outline.txt (now: {}){}",
            at.display(),
            changed_lines(&got, &want)
        );
    }
}

/// 拡張の非球面（XASPHERE・XOSPHERE）の .zmx を要素に分けて開いた文書も、展開すると元の系と同じで、係数は全部の項が同じビット
#[test]
fn extended_asphere_zmx_keeps_every_term_in_the_document() {
    let root = root();
    let gd = vec![root.join("tests/glass")];
    let lo = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: gd.clone(),
        ..Default::default()
    };
    for (name, terms) in [("xa", 10), ("xa_flat", 3), ("xo", 12), ("xo_no_cone", 5)] {
        let f = root.join(format!("tests/extended_asphere_os/{name}.zmx"));
        let s = lensbench_formats::zmx::load_with(&f, &lo).unwrap();
        let (p, _) = zmx_doc(&f, &gd, &[]).unwrap_or_else(|e| panic!("{name}: {e}"));
        let env = lensbench_project::Env::in_dir(f.parent().unwrap(), &gd, None);
        let t = lensbench_project::expand(&p, &env, &Default::default())
            .unwrap()
            .system;
        lensbench_project::same_system(&s, &t).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(s.surfaces[2].asph().len(), terms, "{name}");
        assert_eq!(s.surfaces[2].asph(), t.surfaces[2].asph(), "{name}");
        assert_eq!(s.surfaces[2].typ(), t.surfaces[2].typ(), "{name}");
    }
}

/// マルチコンフィグの .zmx（`tests/bs_configs`）は構成ごとの状態（名前は「Config k」か構成の題名）を持つ文書になる。どれも構成 1 で要素に分け、
/// 構成の違い（面・座標ブレークの無視や値・鏡の無視）は状態の値に。文書の形は期待値と同じで、状態 k を展開した系は
/// 構成 k の系と同じ
#[test]
fn multi_config_zmx_opens_with_states() {
    let root = root();
    // tests/bs_configs の .zmx はガラスのカタログ LBSCH（試験の SCHOTT.AGF と同じもの）を使う
    let lb = std::env::temp_dir().join(format!("lb_combo_lbsch_{}", std::process::id()));
    std::fs::create_dir_all(&lb).unwrap();
    std::fs::copy(root.join("tests/glass/SCHOTT.AGF"), lb.join("LBSCH.AGF")).unwrap();
    let gd = vec![root.join("tests/glass"), lb.clone()];
    let mut got = String::new();
    for name in [
        "mich",
        "p6",
        "tg",
        "p7",
        "p16",
        "cube",
        "plate",
        "plate_back",
        "states",
    ] {
        let f = root.join(format!("tests/bs_configs/{name}.zmx"));
        let lo = lensbench_formats::zmx::LoadOptions {
            cfg: 1,
            catalog_dirs: gd.clone(),
            ..Default::default()
        };
        let all = lensbench_formats::zmx::load_configs(&f, &lo, &[]).unwrap();
        let (q, _) = zmx_doc(&f, &gd, &[]).unwrap_or_else(|e| panic!("{name}: {e}"));
        // 全部 1 の重みは書かない
        let w = &q.fields.weights;
        assert!(w.is_empty() || w.iter().any(|w| *w != 1.0), "{name}: {w:?}");
        // 構成の題名（LTTL）があれば状態の名前になる
        let names: Vec<String> = match name {
            "states" => ["Wide", "Mid, 2x", "Tele", "Telecentric"]
                .map(String::from)
                .into(),
            _ => (1..=all.len()).map(|k| format!("Config {k}")).collect(),
        };
        let states: Vec<&str> = q.states.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(states, names, "{name}");
        got.push_str(&format!("{name}: {}\n", outline(&q.blocks)));
        // 状態ごとに値を書く要素の id と項目
        for s in &q.states {
            let set = serde_json::to_value(&s.set).unwrap();
            let items: Vec<String> = set
                .as_object()
                .into_iter()
                .flatten()
                .map(|(id, v)| {
                    let ks: Vec<&str> = v
                        .as_object()
                        .into_iter()
                        .flatten()
                        .map(|(k, _)| k.as_str())
                        .collect();
                    format!(" {id}.{}", ks.join("+"))
                })
                .collect();
            got.push_str(&format!("  {}:{}\n", s.name, items.concat()));
        }
        let env = lensbench_project::Env::in_dir(f.parent().unwrap(), &gd, None);
        for (sk, n) in all.iter().zip(&names) {
            let t = lensbench_project::expand(&q.with_state(n).unwrap(), &env, &Default::default())
                .unwrap_or_else(|e| panic!("{name} {n}: {e}"))
                .system;
            lensbench_project::same_system(sk, &t).unwrap_or_else(|e| panic!("{name} {n}: {e}"));
        }
        if name == "p7" {
            // p7 は構成で座標ブレークの無視が変わる（状態の座標ブレークの上書き）
            let v = serde_json::to_string(&q.states).unwrap();
            assert!(v.contains("\"coordinate_break\""), "{name}: {v}");
        }
    }
    let _ = std::fs::remove_dir_all(&lb);
    let want =
        std::fs::read_to_string(root.join("crates/lensbench-docedit/tests/data/zmx_configs.txt"))
            .unwrap_or_default()
            // Windows の autocrlf で改行が CRLF になっていても同じ
            .replace("\r\n", "\n");
    if got != want {
        let at = std::env::temp_dir().join(format!("zmx_configs_{}.txt", std::process::id()));
        std::fs::write(&at, &got).unwrap();
        panic!(
            "the documents differ from tests/data/zmx_configs.txt (now: {}){}",
            at.display(),
            changed_lines(&got, &want)
        );
    }
}

/// 平板と 2 面の自作のレンズは、半直径を書いてあっても（.zmx では半直径に合わせた開口 FLAP が付く）同じ種類のまま欄で直せる
#[test]
fn a_plate_stays_a_plate_through_zmx() {
    use lensbench_docedit::elem::{prelude::*, ElemKind};
    let face = |n: usize, curv: f64, t: f64, glass: &str, semi: f64| {
        let glass = match glass {
            "" => String::new(),
            g => format!("  GLAS {g} 0 0 1.5 40 0 0 0 0 0 0\n"),
        };
        format!("SURF {n}\n  TYPE STANDARD\n  CURV {curv}\n  DISZ {t}\n{glass}  DIAM {semi} 1 0 0 1 \"\"\n  FLAP 0 {semi} 0\n")
    };
    let text = [
        "VERS 130415 0 0 0\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 1 1 0 0 0\nXFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\nGCAT SCHOTT\n".to_string(),
        "SURF 0\n  TYPE STANDARD\n  CURV 0\n  DISZ INFINITY\n  DIAM 0 0 0 0 1 \"\"\n".into(),
        "SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0\n  DISZ 5\n  DIAM 5 1 0 0 1 \"\"\n".into(),
        face(2, 0.0, 3.0, "N-BK7", 8.0),
        face(3, 0.0, 5.0, "", 8.0),
        face(4, 0.02, 5.0, "N-BK7", 9.0),
        face(5, -0.02, 45.0, "", 9.0),
        "SURF 6\n  TYPE STANDARD\n  CURV 0\n  DISZ 0\n  DIAM 0 0 0 0 1 \"\"\n".into(),
    ]
    .concat();
    let glass = [root().join("tests/glass")];
    let f = std::env::temp_dir().join(format!("lb_plate_{}.zmx", std::process::id()));
    std::fs::write(&f, text).unwrap();
    let (q, _) = zmx_doc(&f, &glass, &[]).unwrap();
    std::fs::remove_file(&f).unwrap();
    let lenses: Vec<&Block> = (q.blocks.iter())
        .filter(|b| b.type_name() == "lens")
        .collect();
    assert_eq!(lenses[0].kind(), ElemKind::Plate);
    assert_eq!(lenses[1].kind(), ElemKind::Lens);
    assert!(lenses.iter().all(|b| b.lens_simple()));
}
