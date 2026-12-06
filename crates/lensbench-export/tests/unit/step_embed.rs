//! `lensbench_export::step_embed` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_step::split;

use lensbench_export::step_embed::*;

fn real(x: f64) -> String {
    format!("{x:?}")
}

/// 双曲線・放物線と、複合の実体の部分の長さにも単位の倍率を掛ける
#[test]
fn lengths_in_conics_and_complex_entities_are_scaled() {
    let (ty, a) = split("HYPERBOLA('',#5,2.,1.5)").unwrap();
    assert_eq!(
        scaled(ty, &a, length_args(ty), 25.4, real),
        "HYPERBOLA('',#5,50.8,38.099999999999994)"
    );
    let (ty, a) = split("PARABOLA('',#5,1.)").unwrap();
    assert_eq!(
        scaled(ty, &a, length_args(ty), 25.4, real),
        "PARABOLA('',#5,25.4)"
    );
    let body =
        "( CONIC() CIRCLE(2.) CURVE() GEOMETRIC_REPRESENTATION_ITEM() REPRESENTATION_ITEM('') )";
    let parts = complex_parts(body).unwrap();
    assert_eq!(parts.len(), 5);
    let (ty, a) = split(parts[1]).unwrap();
    assert_eq!(
        scaled(ty, &a, own_length_args(ty), 25.4, real),
        "CIRCLE(50.8)"
    );
    assert!(complex_parts("CIRCLE('',#1,2.)").is_none());
    assert_eq!(
        complex_parts("(A('x)y') B(1,(2,3)))").unwrap(),
        ["A('x)y')", "B(1,(2,3))"]
    );
}

/// 長さを直す表に無く実数を持つ型を拾う。B スプラインの節点・参照の番号・文字列の中の数は数えない
#[test]
fn unknown_types_with_reals_are_reported() {
    let t = |b: &str, own: bool| {
        let (ty, a) = split(b).unwrap();
        unscaled_type(ty, &a, own).map(String::from)
    };
    assert_eq!(
        t(
            "TRIMMED_CURVE('',#4,(PARAMETER_VALUE(0.)),(PARAMETER_VALUE(2.5)),.T.,.PARAMETER.)",
            false
        )
        .as_deref(),
        Some("TRIMMED_CURVE")
    );
    assert_eq!(t("B_SPLINE_CURVE_WITH_KNOTS('',3,(#1,#2,#3,#4),.UNSPECIFIED.,.F.,.F.,(4,4),(0.,1.),.UNSPECIFIED.)", false), None);
    assert_eq!(t("CIRCLE('',#5,2.)", false), None);
    assert_eq!(t("EDGE_CURVE('1.5',#12,#13,#14,.T.)", false), None);
    assert_eq!(t("SURFACE_OF_REVOLUTION('',#3,#4)", false), None);
    assert_eq!(t("CIRCLE(2.)", true), None);
    assert_eq!(t("MYSTERY(1.5)", true).as_deref(), Some("MYSTERY"));
}
