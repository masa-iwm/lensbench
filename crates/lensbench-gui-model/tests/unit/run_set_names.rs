//! パラメータの名前の候補と、ブロックの住所の名前との行き来

use lensbench_gui_model::run_set::names::{cands, complete, names, param_desc, AutoLens, Set, Sys};
use lensbench_gui_model::run_set::var_names::{motion, to_block, to_system};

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
    // 不規則性は公差だけ、形で光を曲げる面だけ（座標ブレーク・理想レンズ・物体・像の面には無い）
    let tol = names(&s, Set::Tol);
    let irr: Vec<&str> = (tol.iter().map(|x| x.0.as_str()))
        .filter(|n| n.ends_with(".irr"))
        .collect();
    assert_eq!(irr, ["1.irr", "3.irr", "4.irr"]);
    assert!(!has(Set::Any, "1.irr") && has(Set::Tol, "wave2"));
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
    // 項が 8 個より多い非球面は、ある項まで出す
    assert!(!any.contains(&"1.a18".to_string()));
    let more = Sys {
        terms: vec![0, 130],
        ..s
    };
    let any: Vec<_> = names(&more, Set::Any);
    let last = any
        .iter()
        .rfind(|x| x.0.starts_with("1.a") && x.0[3..].parse::<u16>().is_ok());
    assert_eq!(last.unwrap().0, "1.a260");
    assert!(param_desc("1.a260").contains("260"));
}

#[test]
fn completion_order() {
    let s = sys();
    let c = |t: &str| -> Vec<String> {
        complete(&cands(&s, Set::Any), t)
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

/// 欄に面の番号で打った名前は、その番号の面の候補だけを出す。要素の中の番号（`L1:1.r`）や、同じ字を含む動きの名前
/// （`L2.tilt/0`）は出さない
#[test]
fn a_typed_surface_number_finds_that_surface() {
    let row = |t: &str| (t.to_string(), String::new(), false);
    let s = Sys {
        surfs: ["STANDARD"; 5].map(row).to_vec(),
        points: vec![None; 5],
        moves: vec![("L2".into(), true, false)],
        ..block_sys()
    };
    let c = |t: &str| -> Vec<String> {
        let all = complete(&cands(&s, Set::Var { combo: true }), t);
        all.into_iter().map(|x| x.0).collect()
    };
    assert_eq!(c("1.r"), ["L1:0.r"]);
    assert_eq!(c("2.r"), ["L1:1.r"]);
    assert_eq!(c("2.t"), ["L1_air.t"]);
    // 名前の無い面は番号のまま
    assert_eq!(c("3.r"), ["3.r"]);
    // 無い面・その面に無い値では、ほかの面を出さない
    assert!(c("9.r").is_empty() && c("4.tilt").is_empty());
    // 番号でない字は、これまでどおり名前と説明から
    assert_eq!(c("l2.t")[0], "L2.tilt/0");
    assert!(c("1").contains(&"L1:1.r".to_string()));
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

/// 自動の玉の名前は、同じ玉のブロックの名前があれば候補に並べない。光束が 2 回通る玉は、動きが違うので両方並べる
#[test]
fn an_automatic_lens_name_is_not_listed_beside_its_block() {
    let auto = |auto: &str, block: &str, whole| AutoLens {
        auto: auto.into(),
        block: block.into(),
        whole,
    };
    let s = Sys {
        units: ["lens1", "lens2", "lens3", "L1", "L2"]
            .map(String::from)
            .into(),
        autos: vec![auto("lens1", "L1", true), auto("lens2", "L2", false)],
        ..Default::default()
    };
    let gaps = [];
    for set in [
        Set::Var { combo: false },
        Set::Any,
        Set::Swap { gaps: &gaps },
    ] {
        let all = names(&s, set);
        let shifts: Vec<&str> = (all.iter())
            .filter_map(|x| x.0.strip_suffix(".shift"))
            .collect();
        assert_eq!(shifts, ["lens2", "lens3", "L1", "L2"], "{set:?}");
    }
}

/// 「群の移動を足す」の候補: 同じ玉を指す自動の名前（lens1）は、付けた名前（L1）があれば並べない
#[test]
fn a_lens_is_offered_once_for_its_shift() {
    let auto = |auto: &str, whole| AutoLens {
        auto: auto.into(),
        block: "L1".into(),
        whole,
    };
    let s = Sys {
        units: ["lens1", "L1", "lens2", "G1"].map(String::from).to_vec(),
        autos: vec![auto("lens1", true), auto("lens2", false)],
        ..sys()
    };
    let v: Vec<&String> = s.shift_units().collect();
    assert_eq!(v, ["L1", "lens2", "G1"]);
}
