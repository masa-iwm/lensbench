//! 文書の行（`lensbench_project::rows`）の試験: examples と tests のブロックのプロジェクト・.zmx の行（id・種類・
//! 名前・図の半径・口・ON・後ろと前の空気、状態ごとにも）が期待値（`tests/data/expect/rows.txt`。組合せの経路に沿った
//! 要素の並びと同じだったもの）と同じ

use super::expect::{digest, open_file, root, Expect};
use lensbench_docedit::block_read::BlockRead;
use lensbench_docedit::combo::ElemKind;
use lensbench_docedit::row_view;
use lensbench_project::rows::rows;
use lensbench_project::Project;

/// 文書 p の行の要約（状態ごとに 1 行）
fn summary(p: &Project, name: &str, ex: &mut Expect) {
    let mut states: Vec<Option<&str>> = vec![None];
    states.extend(p.state_names().into_iter().map(Some));
    for st in states {
        let q = match st {
            Some(n) => p.with_state(n).unwrap(),
            None => p.clone(),
        };
        let r: Vec<String> = rows(&q)
            .iter()
            .map(|x| {
                let kind = row_view::kind(&x.block);
                let semi = if matches!(kind, ElemKind::Lens | ElemKind::Plate) {
                    // 図の要素の半径（面を JSON の行にせず読む）は、面の行の半直径の最大
                    let rs = x
                        .block
                        .lens_rows()
                        .iter()
                        .map(|r| r.semi)
                        .fold(0.0, f64::max);
                    assert_eq!(x.block.drawn_semi(), rs, "{name} {}", x.id);
                    Some(rs)
                } else {
                    None
                };
                format!(
                    "{} {kind:?} {:?} {semi:?} {:?} {} {:?} {:?}",
                    x.id,
                    row_view::label(x),
                    x.port,
                    x.on(),
                    x.air_t(),
                    x.lead.as_ref().map(|a| a.t)
                )
            })
            .collect();
        ex.line(
            format!("{name} {st:?}"),
            format!("{} {}", r.len(), digest(&r)),
        );
    }
}

fn files(dir: &std::path::Path, ext: &str, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, ext, out)
        } else if p.extension().is_some_and(|x| x == ext) {
            out.push(p)
        }
    }
}

/// examples と tests のブロックのプロジェクト・.zmx を開いた文書の行が期待値と同じ
#[test]
fn rows_give_the_expected_chain() {
    let gd = vec![root().join("tests/glass")];
    let mut js = Vec::new();
    files(&root().join("examples"), "json", &mut js);
    files(&root().join("tests"), "json", &mut js);
    js.sort();
    let mut ex = Expect::new("rows");
    let name = |f: &std::path::Path| {
        f.strip_prefix(root())
            .unwrap_or(f)
            .display()
            .to_string()
            .replace('\\', "/")
    };
    for f in &js {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(
            &std::fs::read_to_string(f).unwrap_or_default(),
        ) else {
            continue;
        };
        if v.get("blocks").is_none() {
            continue;
        }
        let Some(p) = open_file(f) else { continue };
        summary(&p, &name(f), &mut ex);
    }
    let mut zs = Vec::new();
    files(&root().join("tests/refs"), "zmx", &mut zs);
    files(&root().join("examples"), "zmx", &mut zs);
    zs.sort();
    for f in &zs {
        let Ok((p, _)) = lensbench_docedit::combo_from::zmx_doc(f, &gd, &[]) else {
            continue;
        };
        summary(&p, &name(f), &mut ex);
    }
    assert!(ex.len() >= 70, "{}", ex.len());
    ex.check();
}
