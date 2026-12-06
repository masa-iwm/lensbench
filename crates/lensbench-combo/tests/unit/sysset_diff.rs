//! `lensbench_combo::sysset::diff` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_combo::sysset::{SysSnap, WavePt};

use lensbench_combo::sysset::diff::*;

/// 基本の点を消す・足す・入れ替えると、状態で変えた点は同じ点に付いていく
#[test]
fn state_points_follow_base_points() {
    let w = |v: &[f64]| v.iter().map(|&u| WavePt::um(u)).collect::<Vec<_>>();
    let mut base = SysSnap {
        waves: w(&[0.4, 0.5, 0.6]),
        ..Default::default()
    };
    let mut st = base.clone();
    st.waves[2].um = 0.65;
    let mut d = SysDiff::of(&base, &st);
    // 基本の 2 番目を消す
    let before = base.clone();
    base.waves.remove(1);
    let m = list_map(&before.waves, &base.waves).unwrap();
    assert_eq!(m, [Some(0), None, Some(1)]);
    d.waves.remap(&m, 3, 2);
    let um: Vec<f64> = d.apply(&base).waves.iter().map(|x| x.um).collect();
    assert_eq!(um, [0.4, 0.65]);
    // 前に足す
    let before = base.clone();
    base.waves.insert(0, WavePt::um(0.3));
    d.waves
        .remap(&list_map(&before.waves, &base.waves).unwrap(), 2, 3);
    let um: Vec<f64> = d.apply(&base).waves.iter().map(|x| x.um).collect();
    assert_eq!(um, [0.3, 0.4, 0.65]);
    // 入れ替える
    let before = base.clone();
    base.waves.swap(1, 2);
    d.waves
        .remap(&list_map(&before.waves, &base.waves).unwrap(), 3, 3);
    let um: Vec<f64> = d.apply(&base).waves.iter().map(|x| x.um).collect();
    assert_eq!(um, [0.3, 0.65, 0.4]);
    // 値を変えただけなら対応は無い（番号のまま）
    let mut b2 = base.clone();
    b2.waves[0].um = 0.35;
    assert!(list_map(&base.waves, &b2.waves).is_none());
}

/// 状態で無限遠にした物体距離は、JSON に書いて読んでも（元に戻す・記録の書き換えの形）残る
#[test]
fn infinite_object_distance_round_trips() {
    let d = SysDiff {
        object_distance: Some(None),
        ..Default::default()
    };
    let v = serde_json::to_value(&d).unwrap();
    assert_eq!(v["object_distance"], serde_json::Value::Null);
    let back: SysDiff = serde_json::from_value(v).unwrap();
    assert_eq!(back, d);
    let e: SysDiff = serde_json::from_value(serde_json::json!({})).unwrap();
    assert_eq!(e.object_distance, None);
}
