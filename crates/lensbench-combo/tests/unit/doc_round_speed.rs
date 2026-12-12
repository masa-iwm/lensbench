//! 編集 1 回の往復（組合せ → プロジェクト → 差の操作 → 当てる → 組合せ）の時間（4a の速さの線: 249 面・16 構成で
//! 5 ms 以下）。時間は環境で変わるので普段は回さない: `cargo test --profile ci -p lensbench-combo -- --ignored round_trip_speed --nocapture`

use lensbench_combo::combo::*;
use lensbench_combo::sys_parts::SysParts;
use lensbench_project::doc_ops::{apply, diff, diff_applied};
use lensbench_project::Project;

fn big() -> Combo {
    let mut c = Combo::default();
    for _ in 0..124 {
        c.push_elem(Pick::new(ElemKind::Plate));
    }
    let names: Vec<String> = (1..=16).map(|i| format!("C{i}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    c.set_state_names(&refs);
    for (i, n) in names.iter().enumerate() {
        c.set_state_air(&[i * 7], n, Some(3.0 + i as f64));
    }
    c
}

fn project(c: &Combo) -> Project {
    serde_json::from_value(c.project()).unwrap()
}

#[test]
#[ignore]
fn round_trip_speed() {
    let base = big();
    let p0 = project(&base);
    let n = 20;
    let t = std::time::Instant::now();
    for k in 0..n {
        let mut c = base.clone();
        c.set_state_air(&[3], "C2", Some(10.0 + k as f64));
        let p1 = project(&c);
        let ops = diff(&p0, &p1).unwrap();
        let q = apply(&p0, &ops).unwrap();
        let back = Combo::from_project(
            &serde_json::to_value(&q).unwrap(),
            std::path::Path::new("."),
        )
        .unwrap();
        assert_eq!(back.elems().len(), 124);
    }
    let per = t.elapsed().as_secs_f64() * 1e3 / n as f64;
    // 内訳
    let t = std::time::Instant::now();
    for _ in 0..n {
        let _ = project(&base);
    }
    let pj = t.elapsed().as_secs_f64() * 1e3 / n as f64;
    let v = serde_json::to_value(&p0).unwrap();
    let t = std::time::Instant::now();
    for _ in 0..n {
        let _ = Combo::from_project(&v, std::path::Path::new(".")).unwrap();
    }
    let fp = t.elapsed().as_secs_f64() * 1e3 / n as f64;
    let mut c = base.clone();
    c.set_state_air(&[3], "C2", Some(10.0));
    let p1 = project(&c);
    let t = std::time::Instant::now();
    let mut ops = Vec::new();
    for _ in 0..n {
        ops = diff(&p0, &p1).unwrap();
    }
    let df = t.elapsed().as_secs_f64() * 1e3 / n as f64;
    let t = std::time::Instant::now();
    for _ in 0..n {
        let _ = apply(&p0, &ops).unwrap();
    }
    let ap = t.elapsed().as_secs_f64() * 1e3 / n as f64;
    println!("diff {df:.2} ms, apply {ap:.2} ms, ops {}", ops.len());
    // 組合せを作り直さない形: 下書きの組合せのプロジェクト → 差の操作と当てた正
    let t = std::time::Instant::now();
    for k in 0..n {
        let mut c = base.clone();
        c.set_state_air(&[3], "C2", Some(10.0 + k as f64));
        let (ops, _q) = diff_applied(&p0, &project(&c)).unwrap();
        assert!(!ops.is_empty());
    }
    let edit = t.elapsed().as_secs_f64() * 1e3 / n as f64;
    let time = |f: &mut dyn FnMut()| {
        let t = std::time::Instant::now();
        for _ in 0..n {
            f();
        }
        t.elapsed().as_secs_f64() * 1e3 / n as f64
    };
    let tv = time(&mut || {
        let _ = serde_json::to_value(&p0).unwrap();
    });
    let fv = time(&mut || {
        let _: Project = serde_json::from_value(v.clone()).unwrap();
    });
    let cp = time(&mut || {
        let _ = base.project();
    });
    let dg = time(&mut || {
        let _ = lensbench_project::refs::dangling(&v);
    });
    println!("to_value {tv:.2}, from_value {fv:.2}, combo.project {cp:.2}, dangling {dg:.2}");
    println!("edit without rebuilding the combination {edit:.2} ms");
    println!(
        "round trip {per:.2} ms (project {pj:.2}, from_project {fp:.2}), surfaces ~{}",
        124 * 2
    );
}

/// 面の表の値の変更 1 回: 前の当て方（組合せに書いてプロジェクトの差を取る）と、文書の操作にして当て組合せを作り直す
/// 当て方（[`lensbench_combo::doc_edit::face_ops`]）と、組合せを変わった所だけ合わせる当て方（`Combo::follow_doc`）。普段は回さない:
/// `cargo test --profile ci -p lensbench-combo -- --ignored face_edit_speed --nocapture`
#[test]
#[ignore]
fn face_edit_speed() {
    use lensbench_combo::face_edit::FaceWrite;
    let mut base = big();
    base.freeze_ids();
    let p0 = project(&base);
    let ids = base.span_ids();
    let n = 20;
    let time = |f: &mut dyn FnMut(usize)| {
        let t = std::time::Instant::now();
        for k in 0..n {
            f(k);
        }
        t.elapsed().as_secs_f64() * 1e3 / n as f64
    };
    let w = |k: usize| FaceWrite::Gap {
        k: 3,
        t: 10.0 + k as f64,
    };
    let old = time(&mut |k| {
        let mut c = base.clone();
        c.apply_face_write(w(k)).unwrap();
        let (_, _q) = diff_applied(&p0, &project(&c)).unwrap();
    });
    let new = time(&mut |k| {
        let ops = lensbench_combo::doc_edit::face_ops(&p0, &ids, None, &[w(k)])
            .unwrap()
            .unwrap();
        let q = apply(&p0, &ops).unwrap();
        let _ = Combo::from_project(
            &serde_json::to_value(&q).unwrap(),
            std::path::Path::new("."),
        )
        .unwrap();
    });
    let follow = time(&mut |k| {
        let ops = lensbench_combo::doc_edit::face_ops(&p0, &ids, None, &[w(k)])
            .unwrap()
            .unwrap();
        let q = apply(&p0, &ops).unwrap();
        let mut c = base.clone();
        assert!(c.follow_doc(&q, &ops), "{ops:?}");
    });
    let ops_only = time(&mut |k| {
        let ops = lensbench_combo::doc_edit::face_ops(&p0, &ids, None, &[w(k)])
            .unwrap()
            .unwrap();
        let _ = apply(&p0, &ops).unwrap();
    });
    println!(
        "combination edit + diff {old:.2} ms, ops + rebuild {new:.2} ms, ops + follow {follow:.2} ms (ops alone {ops_only:.2} ms)"
    );
}
