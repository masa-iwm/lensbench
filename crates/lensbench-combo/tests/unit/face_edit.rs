//! `lensbench_combo::face_edit` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_combo::face_edit::*;

fn map(
    rows: Vec<FaceRow>,
    fwd: Vec<(String, Vec<[usize; 2]>)>,
    back: Vec<(String, Vec<[usize; 2]>)>,
) -> FaceMap {
    FaceMap {
        rows,
        spans: vec![Some([1, 3])],
        ids: vec!["L".to_string()],
        fwd,
        back,
    }
}

/// 座標ブレークの行は要素の面に数えない
#[test]
fn face_of_skips_cb_rows() {
    let mut rows = vec![FaceRow::default(); 5];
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
    let mut rows = vec![FaceRow::default(); 12];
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
            back: true
        })
    );
    let first = m.pass_row(7).unwrap();
    assert_eq!(
        first,
        PassRow {
            own: 1,
            prev: None,
            back: true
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
            back: false
        })
    );
    assert_eq!(m.pass_row(10).unwrap().row_for("t"), Some(2));
}
