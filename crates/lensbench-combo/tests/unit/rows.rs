//! 文書の行（`lensbench_project::rows`）が、組合せの経路に沿った要素の並び（`Combo::chain`）と同じになる

use lensbench_combo::block_read::BlockRead;
use lensbench_combo::combo::{Combo, ElemKind};
use lensbench_combo::combo_tree::Gap;
use lensbench_combo::row_view;
use lensbench_combo::sys_parts::SysParts;
use lensbench_project::rows::rows;
use lensbench_project::Project;

fn root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 組合せ c の行が、組合せの経路と同じ（id・口・ON・後ろの空気）。状態ごとにも
fn same_rows(c: &Combo, name: &str, bad: &mut Vec<String>) {
    let p = Project::from_json(&c.project().to_string()).unwrap_or_else(|e| panic!("{name}: {e}"));
    let ids = c.ids();
    let chain = c.chain();
    let mut states: Vec<Option<&str>> = vec![None];
    states.extend(c.state_names().map(Some));
    for st in states {
        let q = match st {
            Some(n) => p.with_state(n).unwrap(),
            None => p.clone(),
        };
        // 経路を変える状態は、組合せの経路（状態の経路を見ない）と比べない
        if q.path != p.path {
            continue;
        }
        let r = rows(&q);
        let got: Vec<&str> = r.iter().map(|x| x.id.as_str()).collect();
        if got != ids {
            bad.push(format!("{name} {st:?}: id") + &format!(": {:?} != {:?}", got, ids));
            return;
        }
        for (k, (s, x)) in chain.iter().zip(&r).enumerate() {
            let pk = c.get(&s.loc).unwrap();
            if pk.kind() != ElemKind::Raw {
                let (a, b) = (row_view::kind(&x.block), pk.kind());
                if a != b {
                    bad.push(format!("{name} {k} {}: kind {a:?} != {b:?}", x.id));
                    return;
                }
                // 図の要素の半径（面を JSON の行にせず読む）が、面の行の半直径の最大と同じ
                if matches!(a, ElemKind::Lens | ElemKind::Plate) {
                    let rs = x
                        .block
                        .lens_rows()
                        .iter()
                        .map(|r| r.semi)
                        .fold(0.0, f64::max);
                    if x.block.drawn_semi() != rs {
                        bad.push(format!(
                            "{name} {k} {}: semi {} != {rs}",
                            x.id,
                            x.block.drawn_semi()
                        ));
                        return;
                    }
                }
                let (a, b) = (row_view::label(x), pk.label().trim().to_string());
                if a != b {
                    bad.push(format!("{name} {k} {}: label {a:?} != {b:?}", x.id));
                    return;
                }
            }
            if x.port != s.port {
                bad.push(
                    format!("{name} {st:?} {k}: port") + &format!(": {:?} != {:?}", x.port, s.port),
                );
                return;
            }
            if x.on() != c.on_in(&s.loc, st) {
                bad.push(
                    format!("{name} {st:?} {k}: on")
                        + &format!(": {:?} != {:?}", x.on(), c.on_in(&s.loc, st)),
                );
                return;
            }
            let want = match &s.after {
                // 空気のブロックが無い（要素の後に空気が無い形）: 行にも空気が無い
                Some(Gap::Air(l)) if !c.has_air_at(l) => None,
                Some(Gap::Air(l)) => Some(c.air_at(l, st)),
                Some(Gap::Lead(l, port)) => c.lead_air(l, *port),
                Some(Gap::Stop) | None => None,
            };
            if x.air_t() != want {
                bad.push(
                    format!("{name} {st:?} {k} {}: air", x.id)
                        + &format!(": {:?} != {:?}", x.air_t(), want),
                );
                return;
            }
            let lead = match &s.before {
                Some(Gap::Lead(l, 2)) => c.lead_air(l, 2),
                Some(Gap::Stop) => Some(c.stop_gap()),
                None if k == 0 => c.front_air(),
                _ => None,
            };
            if x.lead.as_ref().map(|a| a.t) != lead {
                bad.push(
                    format!("{name} {st:?} {k}: lead")
                        + &format!(": {:?} != {:?}", x.lead.as_ref().map(|a| a.t), lead),
                );
                return;
            }
        }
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

/// examples と tests のブロックのプロジェクト・.zmx を組合せにして、行が経路と同じ
#[test]
fn rows_follow_the_combo_chain() {
    let gd = vec![root().join("tests/glass")];
    let mut js = Vec::new();
    files(&root().join("examples"), "json", &mut js);
    files(&root().join("tests"), "json", &mut js);
    js.sort();
    let mut n = 0;
    let mut bad = Vec::new();
    for f in &js {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(
            &std::fs::read_to_string(f).unwrap_or_default(),
        ) else {
            continue;
        };
        if v.get("blocks").is_none() {
            continue;
        }
        let Ok(c) = Combo::from_project(&v, f.parent().unwrap()) else {
            continue;
        };
        same_rows(
            &c,
            &f.strip_prefix(root()).unwrap_or(f).display().to_string(),
            &mut bad,
        );
        n += 1;
    }
    let mut zs = Vec::new();
    files(&root().join("tests/refs"), "zmx", &mut zs);
    files(&root().join("examples"), "zmx", &mut zs);
    zs.sort();
    for f in &zs {
        let Ok(c) = Combo::from_zmx(f, &gd, &[]) else {
            continue;
        };
        same_rows(
            &c,
            &f.strip_prefix(root()).unwrap_or(f).display().to_string(),
            &mut bad,
        );
        n += 1;
    }
    assert!(bad.is_empty(), "{bad:#?}");
    assert!(n >= 70, "{n}");
}
