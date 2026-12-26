//! `lensbench_design::merit` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::{FieldSel, System};
use lensbench_optim::{ParaxQ, Quad, RayQ, SpotAxis, TermKind};
use serde_json::Value;

use lensbench_design::merit::*;

fn sys() -> System {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    lensbench_formats::zmx::load_with(
        &root.join("tests/refs/A0/system.zmx"),
        &lensbench_formats::zmx::LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn parse_terms() {
    let s = sys();
    let v: Value = serde_json::from_str(
        r#"[
        {"type": "ray", "field": 1, "py": 1, "q": "y", "target": 0.1, "weight": 2},
        {"type": "paraxial", "q": "EFFL", "target": 50},
        {"type": "opd", "field": [0, 0.5], "wave": 1, "px": 0.5},
        {"type": "zernike", "field": 1, "term": 9},
        {"type": "spot", "field": 1, "wave": null, "reference": "chief"},
        {"type": "mtf", "field": 1, "freq": 30, "dir": "tan"}
    ]"#,
    )
    .unwrap();
    let t = terms_from_json(&v, std::slice::from_ref(&s)).unwrap();
    assert_eq!(t.len(), 6);
    assert_eq!(t[0].weight, 2.0);
    assert_eq!(
        t[0].kind,
        TermKind::Ray {
            field: FieldSel::Index(0),
            wave: None,
            px: 0.0,
            py: 1.0,
            surf: None,
            q: RayQ::Y,
            target: 0.1
        }
    );
    assert_eq!(
        t[1].kind,
        TermKind::Paraxial {
            q: ParaxQ::Efl,
            wave: None,
            target: 50.0
        }
    );
    assert!(matches!(
        t[2].kind,
        TermKind::Opd {
            field: FieldSel::Norm(_, _),
            wave: Some(0),
            ..
        }
    ));
    assert!(matches!(t[5].kind, TermKind::Mtf { target, .. } if target == 1.0));
    // 評価関数の Wizard の求積（腕・格子）と、スポットの向き
    let w = serde_json::json!({"type": "spot", "field": 1, "quadrature": "opticstudio", "arms": 6, "axis": "y"});
    assert!(matches!(
        term_from_json(&w, std::slice::from_ref(&s)).unwrap().kind,
        TermKind::Spot {
            quad: Quad::Arms(6),
            axis: SpotAxis::Y,
            ..
        }
    ));
    let w = serde_json::json!({"type": "wavefront", "field": 1, "quadrature": "grid", "n": 4});
    assert!(matches!(
        term_from_json(&w, std::slice::from_ref(&s)).unwrap().kind,
        TermKind::Wavefront {
            quad: Quad::Grid(4),
            ..
        }
    ));
    let mut p = lensbench_optim::Problem::single(s.clone());
    p.terms = t;
    p.check().unwrap();
    // 間違い
    for bad in [
        r#"{"type": "ray", "field": 1, "q": "y", "taget": 1}"#,
        r#"{"type": "ray", "field": 9, "q": "y"}"#,
        r#"{"type": "paraxial", "q": "foo", "target": 1}"#,
        r#"{"type": "nope"}"#,
        r#"{"field": 1}"#,
        r#"{"type": "spot", "field": 1, "arms": 6}"#,
        r#"{"type": "spot", "field": 1, "quadrature": "opticstudio", "arms": 0}"#,
        r#"{"type": "spot", "field": 1, "quadrature": "grid"}"#,
        r#"{"type": "spot", "field": 1, "n": 4}"#,
        r#"{"type": "wavefront", "field": 1, "axis": "x"}"#,
        r#"{"type": "calc", "op": "diff", "args": [1]}"#,
        r#"{"type": "calc", "op": "abs", "args": [{"type": "spot", "field": 1}]}"#,
        r#"{"type": "calc", "op": "sum", "args": []}"#,
        r#"{"type": "calc", "op": "sum", "args": [{"type": "paraxial", "q": "efl", "target": 0, "weight": 2}]}"#,
        r#"{"type": "thickness", "surf": 1, "to": 3, "each": "air", "target": 1}"#,
        r#"{"type": "thickness", "surf": 1, "zone": 0.5, "target": 1}"#,
        r#"{"type": "thickness", "surf": 1, "edge": true, "zone": 0, "target": 1}"#,
        r#"{"type": "ray", "field": 1, "to": 3, "q": "opth"}"#,
        r#"{"type": "ray", "field": 1, "surf": 1, "to": 3, "paraxial": true, "q": "y"}"#,
        r#"{"type": "ray", "field": 1, "surf": 1, "to": 3, "q": "aoi", "target": 10}"#,
        r#"{"type": "cardinal", "q": "focal", "target": 0}"#,
        r#"{"type": "cardinal", "q": "efl"}"#,
        r#"{"type": "fnum", "field": 1, "dir": "both", "target": 3}"#,
        r#"{"type": "fnum", "field": 1}"#,
        r#"{"type": "seidel", "q": "petz", "target": 0}"#,
        r#"{"type": "distortion"}"#,
        r#"{"type": "longitudinal", "zone": 0.5}"#,
        r#"{"type": "lateral_color", "target": 0}"#,
        r#"{"type": "semi", "surf": 1, "target": 5}"#,
    ] {
        let v: Value = serde_json::from_str(bad).unwrap();
        assert!(
            term_from_json(&v, std::slice::from_ref(&s)).is_err(),
            "{bad}"
        );
    }
}

/// ミラーのある系の近軸の量（OpticStudio で確かめていない）は項の誤り
#[test]
fn mirror_terms_rejected() {
    let raw = lensbench_formats::zmx::parse_text(
        "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 8\nFTYP 0 0 1 1 0 0 0\n\
YFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\nSURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n\
SURF 1\n  STOP\n  TYPE STANDARD\n  CURV -0.01\n  DISZ -50\n  GLAS MIRROR 0 0 1.5 40 0 0 0 0 0 0\n\
SURF 2\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n",
    )
    .unwrap();
    let s = lensbench_formats::zmx::build(&raw, &Default::default(), &[], None).unwrap();
    let check = |v: Value| {
        let mut p = lensbench_optim::Problem::single(s.clone());
        p.terms = terms_from_json(&serde_json::json!([v]), std::slice::from_ref(&s)).unwrap();
        p.check()
    };
    for v in [
        serde_json::json!({"type": "paraxial", "q": "petc", "target": 0}),
        serde_json::json!({"type": "paraxial", "q": "petz", "target": 0}),
        serde_json::json!({"type": "paraxial", "q": "linv", "target": 0}),
        serde_json::json!({"type": "surface", "surf": 1, "q": "power", "target": 0}),
        serde_json::json!({"type": "surface", "surf": 2, "q": "ynip", "target": 0}),
    ] {
        assert!(check(v.clone()).is_err(), "{v}");
    }
    check(serde_json::json!({"type": "paraxial", "q": "efl", "target": 0})).unwrap();
}

#[test]
fn zplm_term() {
    let s = sys();
    let d = std::env::temp_dir().join(format!("lb_zplm_{}", std::process::id()));
    lensbench_core::vfs::create_dir_all(&d).unwrap();
    lensbench_core::vfs::write(d.join("ZPL07.ZPL"), "OPTRETURN 2, THIC(1) + PVHY()\n").unwrap();
    lensbench_core::vfs::write(d.join("lbEfl.zpl"), "OPTRETURN 0, CURV(1)\n").unwrap();
    let dirs = d.to_string_lossy().into_owned();
    let v = serde_json::json!([
        {"type": "zplm", "macro": 7, "data": 2, "hy": 0.5, "target": 1.0, "macro_dirs": [dirs], "weight": 3},
        {"type": "zplm", "file": d.join("lbEfl.zpl").to_string_lossy()}
    ]);
    let t = terms_from_json(&v, std::slice::from_ref(&s)).unwrap();
    assert_eq!(t[0].weight, 3.0);
    let mut p = lensbench_optim::Problem::single(s.clone());
    p.terms = t;
    p.check().unwrap();
    let r = p.residuals(&[]).unwrap();
    let want = [3f64.sqrt() * (s.surfaces[1].t + 0.5 - 1.0), s.surfaces[1].c];
    assert!((r[0] - want[0]).abs() < 1e-14 && r[1] == want[1], "{r:?}");
    // 間違い
    for bad in [
        serde_json::json!({"type": "zplm"}),
        serde_json::json!({"type": "zplm", "macro": 100}),
        serde_json::json!({"type": "zplm", "macro": "NOPE_NOT_THERE"}),
        serde_json::json!({"type": "zplm", "macro": 7, "field": 1, "macro_dirs": [dirs]}),
        serde_json::json!({"type": "zplm", "macro": 7, "default_dirs": false}),
    ] {
        assert!(
            term_from_json(&bad, std::slice::from_ref(&s)).is_err(),
            "{bad}"
        );
    }
}

/// 種類を省いた Zernike は、係数の解析・視野の解析・プラグイン・メリットファンクションの項で同じ種類（fringe）
#[test]
fn zernike_default_kind_is_the_same_everywhere() {
    use lensbench_analysis::registry::{Analyses, Cx};
    let s = sys();
    let cx = Cx::new(&s);
    let ana = |name: &str, p: serde_json::Value| {
        let v = Analyses::builtin()
            .get(name)
            .unwrap()
            .run_json(&cx, &p)
            .unwrap();
        assert_eq!(v["kind"], "fringe", "{name}");
        v
    };
    let card = ana("zernike", serde_json::json!({"field": 1, "wave": 1}))["zernike"][0]["coef"][3]
        .as_f64()
        .unwrap();
    let field = ana("zernike-field", serde_json::json!({"wave": 1, "points": 2}));
    assert_eq!(field["terms"][3]["term"], 4);
    let v = serde_json::json!([
        {"type": "zernike", "field": 1, "wave": 1, "term": 4},
        {"type": "zernike", "field": 1, "wave": 1, "term": 4, "kind": "standard"},
        {"type": "plugin", "name": "zernike", "field": 1, "output": "coef", "args": {"wave": 1}, "index": 3}
    ]);
    let mut p = lensbench_optim::Problem::single(s.clone());
    p.terms = terms_from_json(&v, std::slice::from_ref(&s)).unwrap();
    let r = p.residuals(&[]).unwrap();
    assert!((r[0] - card).abs() < 1e-9 * card.abs(), "{r:?} {card}");
    assert!((r[2] - card).abs() < 1e-9 * card.abs(), "{r:?} {card}");
    assert!((r[1] - card).abs() > 0.1 * card.abs(), "{r:?} {card}");
}

#[test]
fn plugin_term() {
    let s = sys();
    let v = serde_json::json!([
        {"type": "plugin", "name": "rms", "field": 1, "output": "wfe", "args": {"rings": 4}},
        {"type": "plugin", "name": "rms", "inputs": {"field": [0.0, 1.0]}, "output": "wfe", "target": 1e-3, "weight": 4},
        {"type": "plugin", "name": "zernike", "field": 1, "output": "coef", "args": {"terms": 9}, "index": 3}
    ]);
    let t = terms_from_json(&v, std::slice::from_ref(&s)).unwrap();
    let mut p = lensbench_optim::Problem::single(s.clone());
    p.terms = t;
    p.check().unwrap();
    let r = p.residuals(&[]).unwrap();
    assert_eq!(r.len(), 3);
    let reg = lensbench_design::plugins::builtin();
    let ctx_sys = std::sync::Arc::new(s.clone());
    let ctx = lensbench_core::plugin::Context::with_system(&ctx_sys);
    let f1 = lensbench_core::plugin::Arrays::from([(
        "field".into(),
        lensbench_core::plugin::Array::scalar(1.0),
    )]);
    let cfg = |k: &str, x: f64| {
        lensbench_core::plugin::Config::from([(
            k.to_string(),
            lensbench_core::plugin::Value::Num(x),
        )])
    };
    let wfe = reg
        .prepare("rms", &cfg("rings", 4.0))
        .unwrap()
        .run(&ctx, &f1)
        .unwrap()["wfe"]
        .as_f64()
        .unwrap()[0];
    assert_eq!(r[0], wfe);
    let z = reg
        .prepare("zernike", &cfg("terms", 9.0))
        .unwrap()
        .run(&ctx, &f1)
        .unwrap()["coef"]
        .as_f64()
        .unwrap()[3];
    assert_eq!(r[2], z);
    let fn1 = lensbench_core::plugin::Arrays::from([(
        "field".into(),
        lensbench_core::plugin::Array::f64(vec![2], vec![0.0, 1.0]).unwrap(),
    )]);
    let a = reg
        .prepare("rms", &lensbench_core::plugin::Config::new())
        .unwrap()
        .run(&ctx, &fn1)
        .unwrap()["wfe"]
        .as_f64()
        .unwrap()[0];
    assert!((r[1] - 2.0 * (a - 1e-3)).abs() < 1e-15);
    // 間違い
    for bad in [
        serde_json::json!({"type": "plugin", "name": "nope", "field": 1, "output": "x"}),
        serde_json::json!({"type": "plugin", "name": "rms", "field": 1}),
        serde_json::json!({"type": "plugin", "name": "rms", "field": 1, "output": "nope"}),
        serde_json::json!({"type": "plugin", "name": "rms", "output": "wfe"}),
        serde_json::json!({"type": "plugin", "name": "rms", "field": 1, "output": "wfe", "target": [1, 2]}),
        serde_json::json!({"type": "plugin", "name": "rms", "field": 1, "inputs": {"field": 1}, "output": "wfe"}),
    ] {
        assert!(
            term_from_json(&bad, std::slice::from_ref(&s)).is_err(),
            "{bad}"
        );
    }
}
