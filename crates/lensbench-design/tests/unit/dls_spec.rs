//! `lensbench_design::dls_spec` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_design::dls_spec::*;
use serde_json::json;

#[test]
fn var_forms() {
    let v: VarSpec = serde_json::from_value(json!("7.t=0.5:")).unwrap();
    let d = v.resolve(1).unwrap();
    assert_eq!((d.name.as_str(), d.lo, d.hi), ("7.t", 0.5, f64::INFINITY));
    let v: VarSpec =
        serde_json::from_value(json!({"name": "7.t", "hi": 3.0, "configs": [2]})).unwrap();
    let d = v.resolve(2).unwrap();
    assert_eq!(
        (d.lo, d.hi, d.configs),
        (f64::NEG_INFINITY, 3.0, Some(vec![1]))
    );
    assert!(v.resolve(1).is_err());
    assert!(VarSpec::from("7.t=1").resolve(1).is_err());
}

#[test]
fn optimize_params_read() {
    let p: OptimizeParams =
        serde_json::from_value(json!({"vars": ["3.t"], "merit": null})).unwrap();
    assert_eq!(p.merit, Merit::None);
    assert_eq!(p.rings, OptimizeParams::default().rings);
    let p: OptimizeParams = serde_json::from_value(json!({})).unwrap();
    assert_eq!(p.merit, Merit::Spot);
    assert!(serde_json::from_value::<OptimizeParams>(json!({"ring": 3})).is_err());
    assert!(serde_json::from_value::<OptimizeParams>(json!({"jac": "x"})).is_err());
    assert_eq!("Wavefront".parse::<Merit>().unwrap(), Merit::Wavefront);
    // 別名 wfe は受けない
    assert!("wfe".parse::<Merit>().is_err());
    assert!("x"
        .parse::<Jac>()
        .unwrap_err()
        .contains("auto, fd, forward"));
}

/// 止まった光線の扱いは JSON（serve）から問題とズームの設定まで届く
#[test]
fn stopped_as_vignetted_reaches_the_problem() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s = lensbench_formats::zmx::load_with(
        &root.join("tests/refs/A0/system.zmx"),
        &lensbench_formats::zmx::LoadOptions {
            cfg: 1,
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        },
    )
    .unwrap();
    let p: OptimizeParams = read(&json!({"merit": "none"})).unwrap();
    assert!(!p.problem(vec![s.clone()]).unwrap().0.stopped_as_vignetted);
    let p: OptimizeParams = read(&json!({"merit": "none", "stopped_as_vignetted": true})).unwrap();
    assert!(p.problem(vec![s]).unwrap().0.stopped_as_vignetted);
    let z: ZoomParams = read(&json!({"stopped_as_vignetted": true})).unwrap();
    assert!(z.stopped_as_vignetted && !ZoomParams::default().stopped_as_vignetted);
}

#[test]
fn targets_text_and_list() {
    assert_eq!(
        Targets::Text("50, -,80".into()).values().unwrap(),
        vec![Some(50.0), None, Some(80.0)]
    );
    let z: ZoomParams =
        serde_json::from_value(json!({"vars": ["G2.shift"], "efl": [50.0, null]})).unwrap();
    assert_eq!(z.efl.unwrap().values().unwrap(), vec![Some(50.0), None]);
    // null は空、項 1 つのオブジェクトは 1 つの並び
    let o: OptimizeParams = serde_json::from_value(
        json!({"vars": null, "configs": null, "terms": {"type": "paraxial", "q": "efl", "target": 50.0}}),
    )
    .unwrap();
    assert!(o.vars.is_empty() && o.configs.is_empty() && o.terms.len() == 1);
    // 誤りにはどの鍵かを付ける
    let e = read::<ZoomParams>(&json!({"vars": ["7.t"], "qr": 1})).unwrap_err();
    assert!(e.message().unwrap_or_default().starts_with("qr: "), "{e}");
    // gtol の負の数は読みの誤り（serve の要求の誤り）
    let e = read::<OptimizeParams>(&json!({"gtol": -1.0})).unwrap_err();
    assert!(
        e.message()
            .unwrap_or_default()
            .starts_with("gtol: must be 0 or more"),
        "{e}"
    );
    assert!(read::<ZoomParams>(&json!({"gtol": -0.5})).is_err());
    assert!(parse_non_negative("-1").is_err() && parse_non_negative("x").is_err());
    assert_eq!(parse_non_negative("1e-6").unwrap(), 1e-6);
    let e = read::<ZoomParams>(&json!({"method": "exact"})).unwrap_err();
    assert!(
        e.message()
            .unwrap_or_default()
            .starts_with("method: exact (one of penalty, lagrange)"),
        "{e}"
    );
}

/// プロジェクトの `design.zoom` の既定（[`lensbench_project::ZoomSaved::default`]）は `ZoomParams` の既定と同じ値。
/// 欄を省いた `design.zoom` も読める
#[test]
fn zoom_saved_defaults_match_zoom_params() {
    let z = lensbench_project::ZoomSaved::default();
    let p: ZoomParams = read(&z.params(&[]).unwrap()).unwrap();
    assert_eq!(p, ZoomParams::default());
    let part: lensbench_project::ZoomSaved =
        serde_json::from_value(json!({"states": {"wide": {"target": "20"}}, "steps": 4})).unwrap();
    assert_eq!(part.steps, 4);
    assert_eq!(part.rings, z.rings);
    assert_eq!(part.merit, z.merit);
}
