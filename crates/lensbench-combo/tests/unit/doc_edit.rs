//! `lensbench_combo::doc_edit` の試験: 群にする・解く操作が、組合せの群の操作と同じ文書になる

use lensbench_combo::combo::Combo;
use lensbench_combo::doc_edit::{group_ops, ungroup_ops};
use lensbench_project::doc_ops::apply;

fn open(name: &str) -> Combo {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
    let f = dir.join(format!("{name}.json"));
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    let mut c = Combo::from_project(&v, &dir).unwrap();
    c.freeze_ids();
    c
}

fn json(c: &Combo) -> serde_json::Value {
    serde_json::to_value(c.to_project().unwrap()).unwrap()
}

/// 経路に沿った要素の連続した範囲ごとに群にする操作が、組合せの群にする操作と同じ文書になる（断るときは両方）。
/// 群を解く操作も同じ
#[test]
fn group_ops_match_the_combination() {
    let mut same = 0;
    for f in [
        "P5_triplet_blocks",
        "P8_catalog_two",
        "P9_catalog_three",
        "P17_zoom_three_groups",
        "P3_fold",
        "P20_mach_zehnder",
    ] {
        let c = open(f);
        let p = c.to_project().unwrap();
        let chain = c.chain();
        let ids = c.span_ids();
        let n = chain.len().min(ids.len());
        for a in 0..n {
            for b in a..n.min(a + 3) {
                let locs: Vec<_> = (a..=b).map(|k| chain[k].loc.clone()).collect();
                let mut old = c.clone();
                let o = old.make_group(&locs, "GX").map(|()| json(&old));
                let new = group_ops(&p, &ids[a], &ids[b], "GX")
                    .and_then(|ops| apply(&p, &ops))
                    .map(|q| serde_json::to_value(q).unwrap());
                match (o, new) {
                    (Ok(x), Ok(y)) => {
                        assert_eq!(x, y, "{f} group {a}..={b}");
                        same += 1;
                    }
                    (Err(_), Err(_)) => {}
                    (x, y) => panic!("{f} group {a}..={b}: {:?} / {:?}", x.err(), y.err()),
                }
            }
        }
        for g in c.group_names() {
            let mut old = c.clone();
            let o = old.ungroup(&g).map(|()| json(&old));
            let Some(ops) = ungroup_ops(&p, &g) else {
                continue;
            };
            let new = apply(&p, &ops).map(|q| serde_json::to_value(q).unwrap());
            assert_eq!(o.ok(), new.ok(), "{f} ungroup {g}");
            same += 1;
        }
    }
    assert!(same > 20, "{same}");
}
