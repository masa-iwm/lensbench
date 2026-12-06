//! `lensbench_core::pickup` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::param::Kind;
use lensbench_core::surface::{SurfType, Surface};

use lensbench_core::pickup::*;

/// ピックアップの量の名前はパラメータの名前と同じ表（別名も同じ）で、名前の行き来が戻る（対応表を 1 か所にした）
#[test]
fn pickup_names_share_the_param_names() {
    for (n, w) in [
        ("c", Kind::Curv),
        ("curv", Kind::Curv),
        ("radius", Kind::Radius),
        ("thickness", Kind::Thick),
        ("thick", Kind::Thick),
        ("CONIC", Kind::Conic),
        ("dn", Kind::Dn),
        ("disp", Kind::Disp),
        ("p3", Kind::Parm(3)),
        ("before2", Kind::Before(2)),
        ("coat", Kind::Coating),
    ] {
        assert_eq!(pick_kind_parse(n).unwrap(), w, "{n}");
        assert_eq!(pick_kind_parse(&pick_kind_name(w)).unwrap(), w, "{n}");
    }
    assert!(pick_kind_parse("dx").is_err());
}

/// 面の係数のパラメータ（a2・a4…）と .zmx の PARM の番号の対応は面タイプによらず 1 か所:
/// 自由曲面でもピックアップの量になり、PARM の値が読み書きできる（前は偶数次非球面だけで、奇数次非球面などの
/// PPAR のピックアップは読込で外れた）
#[test]
fn asphere_parms_follow_one_table() {
    for (typ, base) in [
        (SurfType::EvenAsph, 1u8),
        (SurfType::OddAsph, 1),
        (SurfType::Irregular, 1),
        (SurfType::TiltSurf, 1),
    ] {
        let mut d = Surface {
            form: lensbench_core::form::Form::of(typ),
            ..Default::default()
        };
        d.set_asph(vec![0.1, 0.2, 0.3]);
        assert!(takes_asph(&d), "{typ:?}");
        let w = pick_kind(&d, Kind::Asph(1)).unwrap();
        assert_eq!(w, Kind::Parm(base + 1), "{typ:?}");
        assert_eq!(kind_of_pick(&d, w), Some(Kind::Asph(1)), "{typ:?}");
        assert_eq!(pick_get(&d, w), Some(0.2), "{typ:?}");
        assert!(pick_set(&mut d, w, 0.5));
        assert_eq!(d.asph()[1], 0.5);
    }
    // トロイダル: PARM 1 は回転半径、係数は PARM 2 から。a2 などのパラメータは持たない
    let d = Surface {
        form: lensbench_core::form::Form::Toroidal {
            cx: 0.02,
            asph: vec![0.1, 0.2],
        },
        ..Default::default()
    };
    assert_eq!(surf_parm(&d, 1), Some(50.0));
    assert_eq!(surf_parm(&d, 3), Some(0.2));
    assert_eq!(surf_parm(&d, 9), None);
    assert!(!takes_asph(&d));
    assert_eq!(pick_kind(&d, Kind::Asph(0)), None);
    // フレネルは PARM 1〜8 が係数（パラメータ a2 は持たない）
    let d = Surface {
        form: lensbench_core::form::Form::Fresnel { asph: vec![0.4] },
        ..Default::default()
    };
    assert_eq!(surf_parm(&d, 1), Some(0.4));
    assert_eq!(kind_of_pick(&d, Kind::Parm(1)), None);
}
