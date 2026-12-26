//! `lensbench_engine::source` の試験（`detector_block` の高速化が `block_map` と完全に一致すること）

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lensbench_analysis::{Source as _, Variant};
use lensbench_engine::load::SysSpec;
use lensbench_engine::session::{Files, Session};
use lensbench_engine::source::FileSource;
use serde_json::json;

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lb_src_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn lbd_catalog() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/lenses/LBD")
}

fn assert_matches_block_map(spec: &SysSpec, v: &Variant) {
    let src = FileSource::new(spec, None);
    let fast = src.detector_block(v);
    let full = src.block_map(v);
    match (&fast, &full) {
        (Ok(a), Ok(b)) => assert_eq!(
            *a,
            b.as_ref().map(|m| (m.detector.clone(), m.notes.clone()))
        ),
        (Err(e1), Err(e2)) => assert_eq!(e1.to_string(), e2.to_string()),
        (a, b) => panic!("detector_block ({a:?}) != block_map ({b:?})"),
    }

    let sess_spec = SysSpec {
        state: v.beam.clone().or_else(|| spec.state.clone()),
        path: v.path.clone().or_else(|| spec.path.clone()),
        ..spec.clone()
    };
    if let Ok(rf) = lensbench_engine::load::read_file_notes(&sess_spec) {
        if v.beam.is_none() && v.path.is_none() && v.wavelengths.is_none() {
            let replay = |s: lensbench_core::System,
                          _: &[Option<lensbench_project::FaceId>],
                          _: bool,
                          _: &str,
                          _: &mut Vec<String>| Ok(s);
            let loaded_src = FileSource::loaded(spec, Arc::new(rf.src), &rf.sys, &replay)
                .with_detector(Arc::new(rf.detector));
            assert_eq!(
                loaded_src.detector_block(v).unwrap(),
                *fast.as_ref().unwrap()
            );
        }
        let sess = Arc::new(Session::with_files(Files::Any));
        sess.open(sess_spec, Some(1)).unwrap();
        let spot = sess
            .call("analyze", &json!({ "cmd": "spot", "field": 1 }), Some(1))
            .unwrap();
        let has_sensor = spot.get("pixel_um").is_some();
        assert_eq!(
            has_sensor,
            full.as_ref()
                .unwrap()
                .as_ref()
                .is_some_and(|m| { m.detector.as_ref().and_then(|d| d.get("sensor")).is_some() })
        );
        let mtf = sess
            .call(
                "analyze",
                &json!({ "cmd": "mtf", "field": 1, "pixel_mtf": has_sensor }),
                Some(1),
            )
            .unwrap();
        assert_eq!(mtf.get("nyquist").is_some(), has_sensor);
        if !has_sensor {
            let err = sess
                .call(
                    "analyze",
                    &json!({ "cmd": "mtf", "field": 1, "pixel_mtf": true }),
                    Some(1),
                )
                .unwrap_err();
            assert!(
                err.message
                    .contains("pixel_mtf needs a project with a detector with a sensor"),
                "unexpected error: {err:?}"
            );
        }
    }
}

#[test]
fn detector_block_matches_block_map_across_layouts() {
    let dir = temp_dir("layouts");

    // 1. .zmx はどちらも None
    let zmx = "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 10\nFTYP 0 0 3 1 0 0 0\n\
        XFLN 0\nYFLN 0\nFWGN 1\nWAVM 1 0.5876 1\nPWAV 1\n\
        SURF 0\n  TYPE STANDARD\n  CURV 0\n  DISZ INFINITY\n\
        SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 5\n  GLAS N-BK7\n  DIAM 6\n\
        SURF 2\n  TYPE STANDARD\n  CURV 0\n  DISZ 40\n  DIAM 6\n\
        SURF 3\n  TYPE STANDARD\n  CURV 0\n  DISZ 0\n";
    let zmx_path = dir.join("s.zmx");
    std::fs::write(&zmx_path, zmx).unwrap();
    assert_matches_block_map(
        &SysSpec {
            file: zmx_path,
            cfg: 1,
            ..Default::default()
        },
        &Variant::default(),
    );

    // 2. 検出器なしプロジェクト
    let no_det = dir.join("no_det.json");
    std::fs::write(
        &no_det,
        json!({
            "wavelengths": [{ "um": 0.5875618 }],
            "aperture": { "type": "epd", "value": 4.0 },
            "blocks": [
                { "type": "stop", "semi": 2.0 },
                { "type": "air", "t": 5.0 },
                { "type": "lens", "id": "L1", "source": { "surfaces": [
                    { "radius": 40.0, "t": 4.0, "medium": "N-BK7", "semi": 8.0 },
                    { "radius": -60.0, "semi": 8.0 }
                ]}},
                { "type": "air", "t": 60.0 }
            ]
        })
        .to_string(),
    )
    .unwrap();
    assert_matches_block_map(
        &SysSpec {
            file: no_det.clone(),
            cfg: 1,
            ..Default::default()
        },
        &Variant::default(),
    );

    // 3. 通常の検出器 + 状態によるセンサ変化 + カタログのカメラ参照
    let with_det = dir.join("with_det.json");
    std::fs::write(
        &with_det,
        json!({
            "wavelengths": [{ "um": 0.5875618 }],
            "aperture": { "type": "epd", "value": 4.0 },
            "states": [
                {
                    "name": "CAM_CAT",
                    "set": {
                        "D": {
                            "sensor": { "catalog": { "vendor": "LB", "part": "CAM-5M-GE" } }
                        }
                    }
                }
            ],
            "blocks": [
                { "type": "stop", "semi": 2.0 },
                { "type": "air", "t": 5.0 },
                { "type": "lens", "id": "L1", "source": { "surfaces": [
                    { "radius": 40.0, "t": 4.0, "medium": "N-BK7", "semi": 8.0 },
                    { "radius": -60.0, "semi": 8.0 }
                ]}},
                { "type": "air", "t": 60.0 },
                { "type": "camera", "id": "D", "sensor": { "pixel_um": 3.45, "pixels": [1280, 1024] } }
            ]
        })
        .to_string(),
    )
    .unwrap();
    let spec_det = SysSpec {
        file: with_det.clone(),
        lens_catalog: vec![lbd_catalog()],
        cfg: 1,
        ..Default::default()
    };
    assert_matches_block_map(&spec_det, &Variant::default());
    assert_matches_block_map(
        &spec_det,
        &Variant {
            beam: Some("CAM_CAT".into()),
            ..Default::default()
        },
    );

    // 4. 分岐（BS の口）ごとの検出器有無
    let splitter = dir.join("splitter.json");
    std::fs::write(
        &splitter,
        json!({
            "wavelengths": [{ "um": 0.5875618 }],
            "aperture": { "type": "epd", "value": 4.0 },
            "path": "T",
            "blocks": [
                { "type": "stop", "semi": 2.0 },
                { "type": "air", "t": 5.0 },
                { "type": "lens", "id": "L1", "source": { "surfaces": [
                    { "radius": 40.0, "t": 4.0, "medium": "N-BK7", "semi": 8.0 },
                    { "radius": -60.0, "semi": 8.0 }
                ]}},
                { "type": "air", "t": 5.0 },
                {
                    "type": "splitter",
                    "id": "BS",
                    "form": "plate",
                    "semi": 6.0,
                    "t": 2.0,
                    "medium": "N-BK7",
                    "ports": {
                        "b": [
                            { "type": "air", "t": 40.0 },
                            { "type": "camera", "id": "CAM_T", "sensor": { "pixel_um": 4.5, "pixels": [640, 480] } }
                        ],
                        "c": [
                            { "type": "air", "t": 40.0 }
                        ],
                        "d": []
                    }
                }
            ]
        })
        .to_string(),
    )
    .unwrap();
    let spec_sp = SysSpec {
        file: splitter,
        cfg: 1,
        ..Default::default()
    };
    assert_matches_block_map(&spec_sp, &Variant::default());
    assert_matches_block_map(
        &spec_sp,
        &Variant {
            path: Some("R".into()),
            ..Default::default()
        },
    );

    // 5. 群の中の検出器は展開の誤りになる（block_map と同じ誤りを返す）
    let bad_group = dir.join("bad_group.json");
    std::fs::write(
        &bad_group,
        json!({
            "wavelengths": [{ "um": 0.5875618 }],
            "aperture": { "type": "epd", "value": 4.0 },
            "blocks": [
                { "type": "stop", "semi": 2.0 },
                {
                    "type": "group",
                    "id": "G1",
                    "blocks": [
                        { "type": "camera", "id": "BAD" }
                    ]
                }
            ]
        })
        .to_string(),
    )
    .unwrap();
    assert_matches_block_map(
        &SysSpec {
            file: bad_group,
            cfg: 1,
            ..Default::default()
        },
        &Variant::default(),
    );

    // 6. Import 元プロジェクトが検出器を持っていても、外側の detector は None のままで block_map と一致する
    let sub_det = dir.join("sub_det.json");
    std::fs::write(
        &sub_det,
        json!({
            "wavelengths": [{ "um": 0.5875618 }],
            "aperture": { "type": "epd", "value": 4.0 },
            "blocks": [
                { "type": "stop", "semi": 2.0 },
                { "type": "lens", "id": "L1", "source": { "surfaces": [
                    { "radius": 40.0, "t": 4.0, "medium": "N-BK7", "semi": 8.0 },
                    { "radius": -60.0, "semi": 8.0 }
                ]}},
                { "type": "air", "t": 37.0 },
                { "type": "camera", "id": "SUB_CAM", "sensor": { "pixel_um": 5.0, "pixels": [512, 512] } }
            ]
        })
        .to_string(),
    )
    .unwrap();
    let import_proj = dir.join("import_proj.json");
    std::fs::write(
        &import_proj,
        json!({
            "wavelengths": [{ "um": 0.5875618 }],
            "aperture": { "type": "epd", "value": 4.0 },
            "blocks": [
                { "type": "import", "id": "IMP", "file": sub_det.to_string_lossy() }
            ]
        })
        .to_string(),
    )
    .unwrap();
    assert_matches_block_map(
        &SysSpec {
            file: import_proj,
            cfg: 1,
            ..Default::default()
        },
        &Variant::default(),
    );

    // 7. 検出器がない系でも、不正な beam / path の Variant は block_map と同じ誤りを返す
    let spec_no_det = SysSpec {
        file: no_det,
        cfg: 1,
        ..Default::default()
    };
    assert_matches_block_map(
        &spec_no_det,
        &Variant {
            beam: Some("MISSING_BEAM".into()),
            ..Default::default()
        },
    );
    assert_matches_block_map(
        &spec_no_det,
        &Variant {
            path: Some("BAD".into()),
            ..Default::default()
        },
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// 読んだ後に state・path の違う再読込や set・doc_edit・undo/redo を回しても Current.detector と block_map が一致する
#[test]
fn session_state_path_edit_and_undo_keep_detector_consistent() {
    let dir = temp_dir("sess_det");
    let proj = dir.join("det_states.json");
    std::fs::write(
        &proj,
        json!({
            "wavelengths": [{ "um": 0.5875618 }],
            "aperture": { "type": "epd", "value": 4.0 },
            "blocks": [
                { "type": "stop", "semi": 2.0 },
                { "type": "air", "id": "A0", "t": 5.0 },
                { "type": "lens", "id": "L1", "source": { "surfaces": [
                    { "radius": 40.0, "t": 4.0, "medium": "N-BK7", "semi": 8.0 },
                    { "radius": -60.0, "semi": 8.0 }
                ]}},
                { "type": "splitter", "id": "BS1", "form": "cube", "size": 20.0, "glass": "N-BK7", "angle": [45.0, 0.0], "arm": "t", "ports": {
                    "b": [
                        { "type": "air", "t": 25.0 }
                    ],
                    "c": [
                        { "type": "air", "t": 25.0 },
                        { "type": "camera", "id": "CAM_C", "sensor": { "pixel_um": 5.0, "pixels": [128, 128], "qe": 0.6 } }
                    ]
                }}
            ],
            "states": [
                { "name": "WithSensor", "system": { "path": "R" } },
                { "name": "NoSensor", "system": { "path": "T" } }
            ]
        })
        .to_string(),
    )
    .unwrap();

    let sess = Arc::new(Session::with_files(Files::Any));
    let check = |state: &str, expect_px: Option<f64>| {
        let spot = sess
            .call("analyze", &json!({ "cmd": "spot", "field": 1 }), Some(1))
            .unwrap();
        assert_eq!(
            spot.get("pixel_um").cloned(),
            expect_px.map(|p| json!([p, p]))
        );
        let spec = SysSpec {
            file: proj.clone(),
            cfg: 1,
            state: Some(state.to_string()),
            ..Default::default()
        };
        let src = FileSource::new(&spec, None);
        let bm = src.block_map(&Variant::default()).unwrap().unwrap();
        assert_eq!(bm.detector.is_some(), expect_px.is_some());
    };

    sess.call(
        "load",
        &json!({ "file": proj.display().to_string(), "state": "WithSensor" }),
        Some(1),
    )
    .unwrap();
    check("WithSensor", Some(5.0));

    // set で間隔を変えても Current.detector は維持される
    sess.call("set", &json!({ "values": { "1.t": 6.0 } }), Some(1))
        .unwrap();
    check("WithSensor", Some(5.0));

    // undo しても Current.detector は一致する
    sess.call("undo", &json!({}), Some(1)).unwrap();
    check("WithSensor", Some(5.0));

    // 別状態（検出器なし）に切り替え
    sess.call(
        "load",
        &json!({ "file": proj.display().to_string(), "state": "NoSensor" }),
        Some(1),
    )
    .unwrap();
    check("NoSensor", None);

    // 検出器あり状態へ戻し、doc_edit で pixel_um を変えてから undo / redo する
    sess.call(
        "load",
        &json!({ "file": proj.display().to_string(), "state": "WithSensor" }),
        Some(1),
    )
    .unwrap();
    sess.call(
        "doc_edit",
        &json!({ "ops": [{
            "op": "set_block",
            "block": "CAM_C",
            "fields": { "sensor": { "pixel_um": 8.0, "pixels": [128, 128], "qe": 0.6 } }
        }]}),
        Some(1),
    )
    .unwrap();
    let spot8 = sess
        .call("analyze", &json!({ "cmd": "spot", "field": 1 }), Some(1))
        .unwrap();
    assert_eq!(spot8.get("pixel_um").cloned(), Some(json!([8.0, 8.0])));

    sess.call("undo", &json!({}), Some(1)).unwrap();
    let spot5 = sess
        .call("analyze", &json!({ "cmd": "spot", "field": 1 }), Some(1))
        .unwrap();
    assert_eq!(spot5.get("pixel_um").cloned(), Some(json!([5.0, 5.0])));

    sess.call("redo", &json!({}), Some(1)).unwrap();
    let spot8_again = sess
        .call("analyze", &json!({ "cmd": "spot", "field": 1 }), Some(1))
        .unwrap();
    assert_eq!(
        spot8_again.get("pixel_um").cloned(),
        Some(json!([8.0, 8.0]))
    );

    let _ = std::fs::remove_dir_all(&dir);
}
