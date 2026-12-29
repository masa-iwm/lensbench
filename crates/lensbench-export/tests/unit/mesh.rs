//! `lensbench_export::mesh` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_export::mesh::*;

#[test]
fn base64_matches_rfc4648() {
    assert_eq!(base64(b""), "");
    assert_eq!(base64(b"f"), "Zg==");
    assert_eq!(base64(b"fo"), "Zm8=");
    assert_eq!(base64(b"foo"), "Zm9v");
    assert_eq!(base64(b"foobar"), "Zm9vYmFy");
}

/// 光軸を折る部品: STEP は入る側の部品が持ち、`fold` の置き方で読む。詳しい形を描けた部品の対の枝（出る側）は簡易外形を
/// 描かない。読めなければ両方とも簡易外形
#[test]
fn folding_part_detail_hides_its_exit_branch() {
    use lensbench_export::detail::{Detail, Details, Fold};
    use lensbench_export::scene::MechShape;
    use std::sync::{Arc, Mutex};
    let shape = |name: &str, step: Option<&str>, with: &str| MechShape {
        name: name.into(),
        frame: lensbench_core::system::Frame {
            o: [0.0; 3],
            r: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        },
        rings: vec![[0.0, 10.0, 5.0, 10.0]],
        square: false,
        step: step.map(|s| (s.to_string(), false)),
        hold: Some(25.4),
        fold: Some(Fold::Reversed),
        fold_with: with.into(),
    };
    let ms = [
        shape("H45", Some("h45.step"), "H45 exit"),
        shape("H45 exit", None, "H45"),
        shape("other exit", None, "other"),
    ];
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let ok = Details::new(move |p: &str, h: Option<f64>, f: Option<Fold>| {
        log.lock().unwrap().push((p.to_string(), h, f));
        Some(Arc::new(Detail {
            tris: vec![[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]],
            step: None,
            missing: 0,
        }))
    });
    assert_eq!(ok.hidden(&ms), [false, true, false]);
    assert_eq!(
        seen.lock().unwrap()[0],
        ("h45.step".to_string(), Some(25.4), Some(Fold::Reversed))
    );
    let none = Details::new(|_: &str, _: Option<f64>, _: Option<Fold>| None);
    assert_eq!(none.hidden(&ms), [false, false, false]);
}
