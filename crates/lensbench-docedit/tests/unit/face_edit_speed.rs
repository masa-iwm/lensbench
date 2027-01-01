//! 面の表の値の変更 1 回（[`lensbench_docedit::doc_edit::face_ops`] の操作を作って当てる）の時間。系は平板 124 枚（248 面）・
//! 16 状態。時間は環境で変わるので普段は回さない:
//! `cargo test --profile ci -p lensbench-docedit -- --ignored face_edit_speed --nocapture`

use super::doc_look::{doc_of, elems};
use lensbench_docedit::elem::prelude::*;
use lensbench_docedit::elem::{Block, ElemKind};
use lensbench_docedit::face_edit::FaceWrite;
use lensbench_project::doc_ops::apply;
use serde_json::{json, Map, Value};

#[test]
#[ignore]
fn face_edit_speed() {
    let plate = Block::new(ElemKind::Plate);
    let ids: Vec<(String, String)> = (1..=124)
        .map(|i| (format!("P{i}"), format!("a{i}")))
        .collect();
    let list: Vec<(&str, &Block, &str, f64)> = ids
        .iter()
        .map(|(id, air)| (id.as_str(), &plate, air.as_str(), 5.0))
        .collect();
    let states: Vec<Value> = (0..16)
        .map(|i| {
            let mut set = Map::new();
            set.insert(format!("a{}", i * 7 + 1), json!({ "t": 3.0 + i as f64 }));
            json!({ "name": format!("C{}", i + 1), "set": set })
        })
        .collect();
    let p0 = doc_of(&list, Value::Array(states));
    let ids: Vec<String> = elems(&p0).into_iter().map(|e| e.id).collect();
    assert_eq!(ids.len(), 124);
    let n = 20;
    let t = std::time::Instant::now();
    for k in 0..n {
        let w = FaceWrite::Gap {
            k: 3,
            t: 10.0 + k as f64,
        };
        let ops = lensbench_docedit::doc_edit::face_ops(&p0, &ids, &[], None, &[w])
            .unwrap()
            .unwrap();
        let _ = apply(&p0, &ops).unwrap();
    }
    let ms = t.elapsed().as_secs_f64() * 1e3 / n as f64;
    println!("face edit (ops + apply) {ms:.2} ms");
}
