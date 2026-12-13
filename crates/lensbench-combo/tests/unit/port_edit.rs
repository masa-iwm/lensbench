//! `lensbench_combo::port_edit` の試験: BS の分岐の欄の編集の操作が、組合せに当てて書き出した文書と同じになる（前の
//! 当て方、例題の全部）

use lensbench_combo::combo::{Combo, ElemKind, Pick};
use lensbench_combo::port_edit::{port_on_combo, port_ops, PortEdit};
use lensbench_project::doc_ops::{apply, diff as diff_ops};

/// 例題と BS の照合の系の全部の BS で、分岐の入り切り・口の先の空気・足す・消すの操作が組合せに当てた文書と同じ
#[test]
fn port_ops_match_the_combination() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files: Vec<std::path::PathBuf> = ["examples/projects", "tests/splitter"]
        .iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).unwrap())
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    files.push(root.join("crates/lensbench-combo/tests/data/bs_in_group.json"));
    let (mut same, mut both_err, mut refused) = (0, 0, 0);
    for file in files {
        let f = file.file_stem().unwrap().to_string_lossy().into_owned();
        let Ok(v) =
            serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&file).unwrap())
        else {
            continue;
        };
        let Ok(mut c) = Combo::from_project(&v, file.parent().unwrap()) else {
            continue;
        };
        c.freeze_ids();
        let Ok(p) = c.to_project() else { continue };
        let mut edits = Vec::new();
        for (loc, id) in c.ids_all() {
            let Some(b) = c.get(&loc).filter(|b| b.kind() == ElemKind::Splitter) else {
                continue;
            };
            edits.push(PortEdit::Branch {
                bs: id.clone(),
                on: !b.is_branched(),
            });
            if !b.is_branched() {
                continue;
            }
            for port in 0..3 {
                edits.push(PortEdit::Air {
                    bs: id.clone(),
                    port,
                    t: 12.25,
                });
                let mut m = Pick::new(ElemKind::Mirror);
                m.set_mirror_tilt([0.0; 2]);
                let mut picks = vec![Pick::new(ElemKind::Lens), m];
                // 合流は並びが合流・分岐した BS で終わっていなければ（欄もそのときだけ出す）
                let l = b.ports()[port].elems();
                if !l.last().is_some_and(|p| p.is_join() || p.is_branched()) {
                    picks.push(Pick::join(&id, "d"));
                }
                for pick in picks {
                    edits.push(PortEdit::Add {
                        bs: id.clone(),
                        port,
                        pick: Box::new(pick),
                    });
                }
                for e in b.ports()[port].elems().iter() {
                    edits.push(PortEdit::Remove {
                        bs: id.clone(),
                        port,
                        id: e.id().to_string(),
                    });
                }
            }
        }
        for e in &edits {
            let Some(ops) = port_ops(&p, e) else {
                refused += 1;
                continue;
            };
            let mut a = c.clone();
            port_on_combo(&mut a, e);
            // 分岐した BS の後に足した要素は口の先へ（組み直しと同じ。しないと書き出しで落ちる）
            a.normalize();
            // 組合せの書き出しは検査しない（往路を戻る鏡の後に足す・合流の入る BS を消すなど）ので、元の文書からの差を
            // 当てて検査を通るものだけ比べる
            let x = a
                .to_project()
                .and_then(|q| diff_ops(&p, &q).and_then(|o| apply(&p, &o)))
                .map(|q| serde_json::to_value(q).unwrap());
            let y = ops
                .and_then(|ops| apply(&p, &ops))
                .map(|q| serde_json::to_value(q).unwrap());
            match (x, y) {
                (Ok(x), Ok(y)) => {
                    assert!(x == y, "{f} {e:?}: {}", diff(&x, &y, String::new()));
                    same += 1;
                }
                (Err(_), Err(_)) => both_err += 1,
                (x, y) => panic!(
                    "{f} {e:?}: {:?} / {:?} {}",
                    x.as_ref().err(),
                    y.err(),
                    x.as_ref()
                        .map(|v| v["blocks"].to_string())
                        .unwrap_or_default()
                ),
            }
        }
    }
    eprintln!("same {same} both refused {both_err} not ops {refused}");
    assert!(same > 50, "{same}");
}

fn diff(a: &serde_json::Value, b: &serde_json::Value, at: String) -> String {
    use serde_json::Value as V;
    match (a, b) {
        (V::Object(x), V::Object(y)) => {
            for k in x.keys().chain(y.keys()) {
                match (x.get(k), y.get(k)) {
                    (Some(p), Some(q)) if p == q => {}
                    (Some(p), Some(q)) => return diff(p, q, format!("{at}.{k}")),
                    (p, q) => return format!("{at}.{k}: {p:?} / {q:?}"),
                }
            }
            String::new()
        }
        (V::Array(x), V::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                if p != q {
                    return diff(p, q, format!("{at}[{i}]"));
                }
            }
            String::new()
        }
        _ => format!("{at}: {a} / {b}"),
    }
}
