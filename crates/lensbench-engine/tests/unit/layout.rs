//! `lensbench_engine::layout` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_export::d2::ColorBy;
use lensbench_export::scene::Fan;

use lensbench_engine::layout::*;

#[test]
fn defaults_follow_the_view() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = lensbench_formats::zmx::LoadOptions {
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    let s =
        lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap();
    let r = RaySel::default();
    assert_eq!(r.options(&s, View::YZ).unwrap().fan, Fan::Y);
    assert_eq!(r.options(&s, View::XZ).unwrap().fan, Fan::X);
    let o = r.options(&s, View::D3).unwrap();
    assert_eq!((o.fan, o.rays), (Fan::Ring, 12));
    let r = RaySel {
        fields: Some(Pick::List(vec![9])),
        ..Default::default()
    };
    assert!(r.options(&s, View::YZ).is_err());
    // Present は系にある番号だけ（無ければ省略と同じ）
    let present = |v: &[usize]| {
        let r = RaySel {
            fields: Some(Pick::Present(v.to_vec())),
            waves: Some(Pick::Present(v.to_vec())),
            ..Default::default()
        };
        let o = r.options(&s, View::YZ).unwrap();
        (o.fields, o.waves)
    };
    assert_eq!(present(&[2, 9]), (Some(vec![1]), Some(vec![1])));
    assert_eq!(present(&[9]), (None, None));
    let r = RaySel {
        unfold: true,
        rays: Some(1000),
        ..Default::default()
    };
    assert!(r.options(&s, View::D3).is_err());
    assert_eq!(r.options(&s, View::YZ).unwrap().rays, RAYS.1);
    let d = Draw::default();
    assert_eq!(d.color(true), ColorBy::Config);
    let (a, b) = d.options(false).unwrap();
    assert_eq!((a.width, b.rings), (1600, 16));
    assert!(offset(&[1.0, 2.0]).is_err());
}
