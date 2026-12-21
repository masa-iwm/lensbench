//! `lensbench_docedit::face_edit` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_docedit::face_edit::*;
use lensbench_docedit::sys_parts::SysParts;
use serde_json::{json, Map};

fn map(
    rows: Vec<FaceAt>,
    fwd: Vec<(String, Vec<[usize; 2]>)>,
    back: Vec<(String, Vec<[usize; 2]>)>,
) -> FaceMap {
    FaceMap {
        rows,
        spans: vec![Some([1, 3])],
        ids: vec!["L".to_string()],
        fwd,
        back,
        ..Default::default()
    }
}

/// 座標ブレークの行は要素の面に数えない
#[test]
fn face_of_skips_cb_rows() {
    let mut rows = vec![FaceAt::default(); 5];
    rows[2].cb = true;
    let m = map(rows, Vec::new(), Vec::new());
    assert_eq!(m.face_of(3), Some((0, 1)));
    assert_eq!(m.face_of(2), None);
    assert_eq!(m.face_of(4), None);
}

/// 復路の行は同じ面の往路の行へ、後ろの媒質・間隔は往路の 1 つ前の面の行へ。往路の 2 回目は同じ番号の面
#[test]
fn later_pass_rows_map_to_the_element_span() {
    // 物体・玉 L（面 1〜3）・鏡 4・復路の L（5〜7）・像。L の往路の 2 回目に見立てた範囲 8〜10
    let mut rows = vec![FaceAt::default(); 12];
    rows[9].cb = true;
    let back = vec![("L".to_string(), vec![[5, 7]])];
    let m = map(rows.clone(), Vec::new(), back);
    assert_eq!(m.pass_row(2), None, "範囲の中");
    assert_eq!(m.pass_row(4), None, "鏡");
    assert_eq!(
        m.pass_row(5),
        Some(PassRow {
            own: 3,
            prev: Some(2),
            back: true,
            turned: false,
            exit: false,
        })
    );
    let first = m.pass_row(7).unwrap();
    assert_eq!(
        first,
        PassRow {
            own: 1,
            prev: None,
            back: true,
            turned: false,
            exit: false,
        }
    );
    assert_eq!(first.row_for("r"), Some(1));
    assert_eq!(first.row_for("t"), None);
    assert_eq!(m.pass_row(6).unwrap().row_for("material"), Some(1));
    let fwd = vec![("L".to_string(), vec![[1, 3], [8, 10]])];
    let m = map(rows, fwd, Vec::new());
    assert_eq!(m.pass_row(9), None, "座標ブレーク");
    assert_eq!(
        m.pass_row(10),
        Some(PassRow {
            own: 2,
            prev: None,
            back: false,
            turned: false,
            exit: false,
        })
    );
    assert_eq!(m.pass_row(10).unwrap().row_for("t"), Some(2));
}

/// 玉の中で折り返した範囲は面の番号で引く: 折り返す面と折り返した後の媒質・間隔は当てず、要素の後ろへ出る行の
/// 厚さだけ要素の後の空気に
#[test]
fn turned_rows_map_by_the_face_number() {
    use lensbench_docedit::elem::ElemKind;
    // 面 0・1 の玉を通り、面 1 と面 0 で折り返して後ろへ出る
    let mut rows = vec![FaceAt::default(); 6];
    for (j, t) in [(1, 5.0), (2, -5.0), (3, 5.0), (4, 40.0)] {
        rows[j].t = t;
    }
    rows[2].mirror = true;
    rows[3].mirror = true;
    let l = |v: &[[usize; 2]]| vec![("L".to_string(), v.to_vec())];
    let mut m = map(rows, l(&[[1, 2], [4, 4]]), l(&[[3, 3]]));
    m.spans = vec![Some([1, 2])];
    m.turned = l(&[[1, 0], [2, 1], [3, 0], [4, 1]]);
    let own = |j: usize| m.pass_row(j).map(|p| (p.own, p.back, p.exit));
    assert_eq!(own(3), Some((1, true, false)));
    assert_eq!(own(4), Some((2, false, true)));
    let set = |j: usize, key: &str, x: f64| {
        let f = Map::from_iter([(key.to_string(), json!(x))]);
        m.route(j, f, &|_, _| None, &|_| Some(ElemKind::Lens))
            .map(|r| r.0)
    };
    assert!(set(2, "t", -6.0).is_err() && set(3, "t", 6.0).is_err());
    assert_eq!(
        set(4, "t", 41.0),
        Ok(vec![FaceWrite::Gap { k: 0, t: 41.0 }])
    );
    let face = |rel, key: &str, x: f64| FaceWrite::Face {
        k: 0,
        rel,
        key: key.into(),
        value: json!(x),
    };
    assert_eq!(set(1, "t", 6.0), Ok(vec![face(0, "t", 6.0)]));
    assert_eq!(set(4, "semi", 6.0), Ok(vec![face(1, "semi", 6.0)]));
}

/// 物体面の厚さは物体距離: 今の状態が自分の物体距離を持てばその状態の値を、持たなければ基本の値を変える（最初の
/// 空気は残す）。像面の厚さ・材料は断って写しを変えない
#[test]
fn object_thickness_follows_the_state() {
    use lensbench_docedit::elem::end_face::end_fields;
    use lensbench_docedit::sys_doc::SysDoc;
    use lensbench_docedit::sys_parts::SysHead;
    let f = super::expect::root().join("examples/projects/P6_states_focus_group.json");
    let p = super::expect::open_file(&f).unwrap();
    let mut c = SysDoc::new(&p, Some("near"), &Default::default());
    let lead = if c.lead_stop() {
        0.0
    } else {
        c.front_air().unwrap_or(0.0)
    };
    let t = |x: f64| json!({ "t": x }).as_object().unwrap().clone();
    end_fields(&mut c, false, 0, 500.0 + lead, t(700.0 + lead)).unwrap();
    assert_eq!(c.state_snap("near").unwrap().object_distance, Some(700.0));
    assert_eq!(c.sys().object_distance, Some(1000.0));
    c.state = None;
    end_fields(&mut c, false, 0, 1000.0 + lead, t(1200.0 + lead)).unwrap();
    assert_eq!(c.sys().object_distance, Some(1200.0));
    assert_eq!(c.state_snap("near").unwrap().object_distance, Some(700.0));
    let inf = json!({ "t": { "$f": "inf" } }).as_object().unwrap().clone();
    end_fields(&mut c, false, 0, 1200.0 + lead, inf).unwrap();
    assert_eq!(c.sys().object_distance, None);
    let before = c.clone();
    assert!(end_fields(&mut c, true, 9, 0.0, t(1.0)).is_err());
    let mat = json!({ "material": "N-BK7" }).as_object().unwrap().clone();
    assert!(end_fields(&mut c, true, 9, 0.0, mat).is_err());
    assert_eq!(c, before);
}
