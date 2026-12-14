//! `lensbench_combo::combo_from::zmx_doc` の試験: 試験の木と見本の .zmx の全部を開く文書の形（ブロックの種類と id の
//! 並び、状態の名前）を、期待値（`tests/data/zmx_outline.txt`）と比べる。開けないファイルは止まった段

use lensbench_combo::combo_from::zmx_doc;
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
        std::fs::read_to_string(root.join("crates/lensbench-combo/tests/data/zmx_outline.txt"))
            .unwrap_or_default();
    if got != want {
        let at = std::env::temp_dir().join("zmx_outline.txt");
        std::fs::write(&at, &got).unwrap();
        panic!(
            "the documents differ from tests/data/zmx_outline.txt (now: {})",
            at.display()
        );
    }
}
