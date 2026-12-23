//! パラメータの名前の候補と、ブロックの住所の名前との行き来

use lensbench_gui_model::run_set::names::{complete_lower, names, param_desc, Set, Sys};
use lensbench_gui_model::run_set::var_names::{motion, to_block, to_system};

/// 打った文字に合う候補（前方一致を先に、次に名前・説明の部分一致）。多すぎるときは先頭だけ。
/// 小文字を先に作る [`complete_lower`] の基準
fn complete(all: Vec<(String, String)>, text: &str) -> Vec<(String, String)> {
    let q = text.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let (mut head, mut rest) = (Vec::new(), Vec::new());
    for (n, d) in all {
        match lensbench_gui_base::choices::match_rank(&n.to_lowercase(), &d.to_lowercase(), &q) {
            Some(true) => head.push((n, d)),
            Some(false) => rest.push((n, d)),
            None => {}
        }
    }
    head.extend(rest);
    head.truncate(200);
    head
}

/// 面 0 物体、1 偶数次非球面、2 座標ブレーク、3 トロイダル、4 鏡、5 像面
fn sys() -> Sys {
    Sys {
        surfs: vec![
            ("STANDARD".into(), String::new(), false),
            ("EVENASPH".into(), "L1".into(), false),
            ("COORDBRK".into(), String::new(), false),
            ("TOROIDAL".into(), String::new(), false),
            ("STANDARD".into(), String::new(), true),
            ("STANDARD".into(), String::new(), false),
        ],
        units: vec!["G1".into()],
        waves: 2,
        ..Default::default()
    }
}

/// 小文字を先に作った絞り込みは、前の complete と同じ結果
#[test]
fn complete_lower_matches_complete() {
    let all = names(&sys(), Set::Any);
    let low: Vec<_> = all
        .iter()
        .map(|(n, d)| (n.clone(), d.clone(), n.to_lowercase(), d.to_lowercase()))
        .collect();
    for t in ["", "1", "1.", "G", "wave", "k", "thick", "zz"] {
        assert_eq!(complete_lower(&low, t), complete(all.clone(), t), "{t}");
    }
}

#[test]
fn names_by_set() {
    let s = sys();
    let has = |set: Set, n: &str| names(&s, set).iter().any(|x| x.0 == n);
    assert!(has(Set::Var { combo: false }, "1.c") && has(Set::Var { combo: false }, "G1.shift"));
    assert!(!has(Set::Var { combo: false }, "objx"));
    let combo = names(&s, Set::Var { combo: true });
    // 組合せ: 厚さ・半径・コーニックと形の係数（偏心・曲率・玉・群は無い）
    assert!(combo.iter().all(|x| {
        let k = x.0.rsplit_once('.').unwrap().1;
        !matches!(k, "c" | "dx" | "dy" | "tx" | "ty" | "tz" | "shift")
    }));
    assert!(has(Set::Var { combo: true }, "1.a4") && has(Set::Var { combo: true }, "1.r"));
    assert!(has(Set::Any, "wave2") && has(Set::Any, "1.dn") && !has(Set::Any, "wave3"));
    let gaps = [("d1".to_string(), "lens1 の後".to_string())];
    let sw = names(&s, Set::Swap { gaps: &gaps });
    assert_eq!(sw[0], ("d1.t".to_string(), "lens1 の後".to_string()));
    assert!(sw.iter().any(|x| x.0 == "G1.shift"));
}

/// core の check_param が断る名前は候補に出さない（面 0 の曲率・傾き偏心、像面の厚さ、鏡の dn、曲率の無い面タイプ）
#[test]
fn names_follow_check_param() {
    let s = sys();
    for set in [
        Set::Var { combo: false },
        Set::Var { combo: true },
        Set::Any,
    ] {
        let n: Vec<String> = names(&s, set).into_iter().map(|x| x.0).collect();
        for bad in [
            "0.r", "0.c", "0.k", "0.dx", "0.tx", "3.r", "3.k", "5.t", "4.dn", "4.disp", "2.dn",
        ] {
            assert!(!n.contains(&bad.to_string()), "{set:?} {bad}");
        }
        assert!(
            n.contains(&"0.t".to_string()) && n.contains(&"4.t".to_string()),
            "{set:?}"
        );
    }
    let any: Vec<String> = names(&s, Set::Any).into_iter().map(|x| x.0).collect();
    assert!(any.contains(&"3.t".to_string()) && any.contains(&"3.dn".to_string()));
    assert!(any.contains(&"5.r".to_string()) && any.contains(&"4.r".to_string()));
    assert!(!any.contains(&"3.a4".to_string()) && any.contains(&"1.a16".to_string()));
}

#[test]
fn completion_order() {
    let s = sys();
    let c = |t: &str| -> Vec<String> {
        complete(names(&s, Set::Any), t)
            .into_iter()
            .map(|x| x.0)
            .collect()
    };
    assert_eq!(c("g1.s"), vec!["G1.shift".to_string()]);
    assert_eq!(c("2.t")[..2], ["2.t".to_string(), "2.tx".to_string()]);
    assert!(c("").is_empty());
    assert_eq!(param_desc("3.t"), "Surface 3 Thickness");
    assert_eq!(param_desc("G1.shift"), "G1 Shift");
    assert_eq!(param_desc("wave2"), "Wave 2");
}

fn block_sys() -> Sys {
    Sys {
        faces: vec![
            None,
            Some(("L1".into(), 0)),
            Some(("L1".into(), 1)),
            None,
            Some(("L2".into(), 0)),
        ],
        airs: vec![None, None, Some("L1_air".into()), None, None],
        ..Default::default()
    }
}

/// 面の番号の名前とブロックの住所の名前を行き来する（空気の厚さは空気の id、中の厚さは面の住所）
#[test]
fn names_go_both_ways() {
    let s = block_sys();
    assert_eq!(to_block(&s, "1.c").as_deref(), Some("L1:0.c"));
    assert_eq!(to_block(&s, "1.t").as_deref(), Some("L1:0.t"));
    assert_eq!(to_block(&s, "2.t").as_deref(), Some("L1_air.t"));
    assert_eq!(to_block(&s, "4.a6").as_deref(), Some("L2:0.a6"));
    assert_eq!(to_block(&s, "3.t"), None);
    assert_eq!(to_block(&s, "1.dx"), None);
    assert_eq!(to_block(&s, "G1.shift"), None);
    for n in ["1.c", "1.t", "2.t", "4.a6"] {
        let b = to_block(&s, n).unwrap();
        assert_eq!(to_system(&s, &b).as_deref(), Some(n));
    }
    assert_eq!(to_system(&s, "L1:1.radius").as_deref(), Some("2.r"));
    assert_eq!(to_system(&s, "L9:0.c"), None);
    assert_eq!(motion("L1.decenter/1"), Some(("L1", 1)));
    assert_eq!(motion("L1.tz"), Some(("L1", 4)));
    assert_eq!(motion("G1.shift"), Some(("G1", 5)));
    assert_eq!(motion("L1:0.c"), None);
    assert_eq!(motion("7.dx"), None);
}
