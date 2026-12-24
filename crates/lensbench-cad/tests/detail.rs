//! 詳しい形（STEP の三角形化）が、truck の苦手な面で落ちたり止まったりしないこと
#![cfg(all(feature = "mesh", not(lensbench_no_mesh)))]

use truck_meshalgo::prelude::*;
use truck_stepio::r#in::Table;

/// 管（外の面が有理 B スプラインの円筒、内が円筒、両端が平面）と、半径 0.15 mm の半球
const TUBE_BALL: &str = include_str!("data/tube_ball.stp");

/// 三角形の細かさ（0.2 mm）より小さい球の面は、truck が「Tolerance is larger than the radius of sphere」で
/// panic していた。球の面を除いて、ほかの形は描く
#[test]
fn sphere_smaller_than_the_tolerance_is_left_out() {
    let d = lensbench_cad::detail::detail_of_step(TUBE_BALL, None, None).expect("三角形にできる");
    // 管は全部残る（外径 5 mm。軸の向きは管の高さ 3.5 mm から、半球の残った平らな面 z = 10 mm まで）
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in d.tris.iter().flatten() {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    let ext: Vec<f64> = (0..3).map(|i| hi[i] - lo[i]).collect();
    let mut ext_sorted = ext.clone();
    ext_sorted.sort_by(f64::total_cmp);
    assert!((ext_sorted[0] - 5.0).abs() < 1e-6, "{ext:?}");
    assert!((ext_sorted[1] - 5.0).abs() < 1e-6, "{ext:?}");
    assert!((ext_sorted[2] - 10.0).abs() < 1e-6, "{ext:?}");
}

/// 有理 B スプラインの面の分割は、範囲がノットから大きく外れると（周期の面の境の逆写像を取り違えたとき、
/// 1e15 を超える範囲が来る）細かくなり続けて終わらなかった。分割の点の数に上限がある
#[test]
fn division_far_outside_the_knots_ends() {
    let table = Table::from_step(TUBE_BALL).expect("truck が読める");
    let mut n = 0;
    for sh in table.shell.values() {
        let cs = table.to_compressed_shell(sh).expect("殻");
        for f in &cs.faces {
            if !matches!(
                f.surface,
                truck_stepio::r#in::alias::Surface::NurbsSurface(_)
            ) {
                continue;
            }
            let (u, v) = f
                .surface
                .parameter_division(((-8.0, 2.75e15), (-1.0, 0.4)), 0.2);
            assert!(u.len() * v.len() <= 1 << 16, "{} × {}", u.len(), v.len());
            n += 1;
        }
    }
    assert_eq!(n, 1);
}

/// 壊れた STEP（ノットが並んでいない面・半径が桁外れの円）で truck が panic していた。panic した殻を除き、
/// ほかの殻（半球の残りの平らな面）は描く
#[test]
fn panics_in_truck_drop_the_shell() {
    let ball = |text: &str| {
        let d = lensbench_cad::detail::detail_of_step(text, None, None)
            .expect("半球の殻は三角形にできる");
        let z: Vec<f64> = d.tris.iter().flatten().map(|p| p[2]).collect();
        let (lo, hi) = (
            z.iter().copied().fold(f64::INFINITY, f64::min),
            z.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        );
        assert!(lo > 9.0 && hi < 11.0, "管の殻が残った: z {lo}〜{hi}");
    };
    // 読み替えの unwrap（NotSortedVector）
    let knots = TUBE_BALL.replace("(0.,4.,8.,12.,16.)", "(0.,8.,4.,12.,16.)");
    assert_ne!(knots, TUBE_BALL);
    ball(&knots);
    // 円の分割の「tolerance must be no less than 1e-6」（許容差を半径で割る。rayon のスレッドで panic する）
    let circle = TUBE_BALL.replace("#10=CIRCLE('',#9,2.5);", "#10=CIRCLE('',#9,1.E300);");
    assert_ne!(circle, TUBE_BALL);
    ball(&circle);
}

/// 弦からの距離が有限でない曲線（座標が桁外れで 2 乗があふれる、NaN の点）は、曲線の分割が深さの上限（100）まで
/// 全区間を割り続けて終わらなかった（点が 2^100）。距離が有限でなければ割らず、割る回数にも上限がある
#[test]
fn curve_division_with_non_finite_distance_ends() {
    use truck_stepio::r#in::alias::{BSplineCurve, KnotVec};
    let line = BSplineCurve::new(
        KnotVec::bezier_knot(2),
        vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(0.0, 1e300, 0.0),
            Point3::new(1.0, 0.0, 0.0),
        ],
    );
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(line.parameter_division((0.0, 1.0), 0.2).0.len());
    });
    let n = rx
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("60 秒で分割が終わる");
    assert!(n <= 1 << 12, "{n}");
}

/// 三角形と、書き出す STEP に写した実体
fn tris_and_copy(text: &str) -> (Vec<[[f64; 3]; 3]>, Vec<String>) {
    struct V(Vec<String>);
    impl lensbench_export::step_embed::Sink for V {
        fn next_id(&self) -> usize {
            self.0.len() + 1
        }
        fn push(&mut self, body: String) -> usize {
            self.0.push(body);
            self.0.len()
        }
    }
    let d = lensbench_cad::detail::detail_of_step(text, None, None).expect("三角形にできる");
    let src = d.step.expect("元の STEP");
    let mut v = V(Vec::new());
    let one = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for (shell, m) in &src.shells {
        lensbench_export::step_embed::embed_shell(
            &mut v,
            &src.file,
            (*shell, m),
            1.0,
            (&one, [0.0; 3]),
            "x",
            |x| format!("{x:?}"),
            &mut Default::default(),
        )
        .expect("写せる");
    }
    (d.tris, v.0)
}

/// 三角形の数と、写した STEP の立体・面のモデルの数
fn tris_and_models(text: &str) -> (usize, usize, usize) {
    let (tris, copy) = tris_and_copy(text);
    let count = |ty: &str| copy.iter().filter(|b| b.starts_with(ty)).count();
    (
        tris.len(),
        count("MANIFOLD_SOLID_BREP"),
        count("SHELL_BASED_SURFACE_MODEL"),
    )
}

/// 書き出しの癖で詳しい形が 1 つも出なかった STEP（どれもメーカーの部品にある書き方）を、癖の無い STEP と同じに読む
#[test]
fn writer_quirks_do_not_drop_the_shape() {
    let (n, solids, surfaces) = tris_and_models(TUBE_BALL);
    assert_eq!((solids, surfaces), (2, 0));
    let edit = |pairs: &[(&str, &str)]| {
        pairs.iter().fold(TUBE_BALL.to_string(), |t, (a, b)| {
            assert!(t.contains(a), "{a}");
            t.replace(a, b)
        })
    };
    // 名前が `$`
    let t = edit(&[("SHELL('',", "SHELL($,"), ("FACE('',", "FACE($,")]);
    assert_eq!(tris_and_models(&t), (n, 2, 0));
    // 文字の中の引用符（製品の名前のインチの印など）
    let t = edit(&[("FACE('',", "FACE('1''''x',")]);
    assert_eq!(tris_and_models(&t), (n, 2, 0));
    // 境の無い面（球の全体）。その面だけ描かない
    let t = edit(&[
        ("(#160,#170,#180,#190)", "(#160,#170,#180,#190,#900)"),
        ("#191=", "#900=ADVANCED_FACE('',(),#206,.T.);\n#191="),
    ]);
    assert_eq!(tris_and_models(&t).0, n);
    // 開いた殻を並べた面のモデル。写すときも立体にしない
    let t = edit(&[
        ("CLOSED_SHELL", "OPEN_SHELL"),
        (
            "MANIFOLD_SOLID_BREP('tube',#191)",
            "SHELL_BASED_SURFACE_MODEL('',(#191,#216))",
        ),
        ("#217=MANIFOLD_SOLID_BREP('ball',#216);", ""),
    ]);
    assert_eq!(tris_and_models(&t), (n, 0, 2));
    // 部品の外の面が中の殻（空洞の書き方）に入っている立体
    let t = edit(&[
        (
            "MANIFOLD_SOLID_BREP('tube',#191)",
            "BREP_WITH_VOIDS('',#216,(#900))",
        ),
        (
            "#217=MANIFOLD_SOLID_BREP('ball',#216);",
            "#900=ORIENTED_CLOSED_SHELL($,*,#191,.F.);",
        ),
    ]);
    assert_eq!(tris_and_models(&t), (n, 1, 1));
}

/// 円錐の半頂角は、角度の単位が度の STEP でも rad の STEP と同じ形・同じ写しになる（書き出す STEP の単位は rad）
#[test]
fn cone_angle_follows_the_angle_unit() {
    // 管の外の面を、z = 0 で半径 2.5、z = 3.5 で半径 6 の円錐（半頂角 45°）にする
    let cone = |angle: &str, unit: &str| {
        let mut t = TUBE_BALL.to_string();
        for (a, b) in [
            ("#11=CIRCLE('',#14,2.5)", "#11=CIRCLE('',#14,6.)".to_string()),
            (
                "#22=CARTESIAN_POINT('',(2.5,0.,3.5))",
                "#22=CARTESIAN_POINT('',(6.,0.,3.5))".into(),
            ),
            (
                "(#152,#155),#140,.F.)",
                format!(
                    "(#152,#155),#910,.F.);\n#910=CONICAL_SURFACE('',#4,2.5,{angle});\n\
#911=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));\n\
#912=PLANE_ANGLE_MEASURE_WITH_UNIT(PLANE_ANGLE_MEASURE(0.0174532925199433),#911);\n\
#913=(CONVERSION_BASED_UNIT('DEGREE',#912)NAMED_UNIT(*)PLANE_ANGLE_UNIT());\n\
#914=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT(({unit}))REPRESENTATION_CONTEXT('',''))"
                ),
            ),
        ] {
            assert!(t.contains(a), "{a}");
            t = t.replace(a, &b);
        }
        tris_and_copy(&t)
    };
    let (rad, copy) = cone("0.785398163397448", "#911");
    let (deg, copy_deg) = cone("45.", "#913");
    // 円錐の面の三角形（法線が管の軸 z から 45° 傾く）が出ている
    let slanted = |t: &[[[f64; 3]; 3]]| {
        (t.iter())
            .filter(|[a, b, c]| {
                let d = |p: &[f64; 3]| [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
                let (u, v) = (d(b), d(c));
                let n = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let cos = n[2].abs() / (n[0].hypot(n[1])).hypot(n[2]);
                (cos - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.02
            })
            .count()
    };
    assert!(slanted(&rad) > 10, "{}", slanted(&rad));
    assert_eq!(slanted(&deg), slanted(&rad));
    assert_eq!(deg.len(), rad.len());
    for (a, b) in deg.iter().flatten().zip(rad.iter().flatten()) {
        assert!((0..3).all(|i| (a[i] - b[i]).abs() < 1e-6), "{a:?} {b:?}");
    }
    let angle = |copy: &[String]| -> f64 {
        let c = (copy.iter())
            .find(|b| b.starts_with("CONICAL_SURFACE"))
            .unwrap();
        c.trim_end_matches(')')
            .rsplit(',')
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    for c in [&copy, &copy_deg] {
        assert!((angle(c) - std::f64::consts::FRAC_PI_4).abs() < 1e-12);
    }
}
