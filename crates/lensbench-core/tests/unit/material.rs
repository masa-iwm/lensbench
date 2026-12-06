//! `lensbench_core::material` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::material::*;

#[test]
fn names_round_trip() {
    for s in [
        "",
        "MIRROR",
        "-",
        "N-BK7",
        "1.5168,64.17",
        "1.6,30,0.01",
        "1.523456789,0",
    ] {
        let m = Material::parse(s);
        assert_eq!(Material::parse(&m.name()), m, "{s}");
    }
    assert_eq!(Material::parse("AIR"), Material::Air);
    assert_eq!(Material::parse("1.52,0.0"), Material::Index(1.52));
    assert_eq!(Material::Index(1.5234).label(), "1.52,0.0");
}
