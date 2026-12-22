//! 品の STEP の測りと、品の簡易外形との比べ（`cad-step`）

/// 素子の表が外に出たマウント（入射角 45°、素子の穴 Ø25.5・深さ 6）
const EXPOSED: &str = include_str!("data/exposed_mount.stp");

/// 素子の表が外に出たマウントの品は `catalog-step --fold` と同じ読み方で測って比べる（ふつうの読み方では、外形の円柱の軸の
/// 長さと比べて食い違いを出していた）。寸法の違う品は食い違いを出す
#[test]
fn exposed_mount_is_compared_with_its_own_reading() {
    let item = |length: f64| -> lensbench_project::UserItem {
        serde_json::from_value(serde_json::json!({
            "kind": "mount",
            "mech": {
                "bores": [{ "z0": 0.0, "z1": 6.0, "diameter": 25.5 }],
                "length": length,
                "outer_diameter": 30.0,
                "holds": { "diameter": 25.5, "seat_z": 6.0, "seat_back": true },
                "incidence": 45.0,
            },
        }))
        .unwrap()
    };
    let (m, notes) = lensbench_cad::detail::measure(&item(25.213203), EXPOSED.as_bytes());
    assert_eq!(m.unwrap().frame.unwrap().incidence, Some(45.0));
    assert!(notes.is_empty(), "{notes:?}");
    let (_, notes) = lensbench_cad::detail::measure(&item(30.0), EXPOSED.as_bytes());
    assert_eq!(notes.len(), 1, "{notes:?}");
}
