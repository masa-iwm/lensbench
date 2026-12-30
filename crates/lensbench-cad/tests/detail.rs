//! 詳しい形（STEP の三角形化）が、面を欠かさず余らせず、壊れた STEP でも落ちたり止まったりしないこと
#![cfg(all(feature = "mesh", not(lensbench_no_mesh)))]

use std::f64::consts::PI;

/// 管（外の面が有理 B スプラインの円筒、内が円筒、両端が平面）と、半径 0.15 mm の半球
const TUBE_BALL: &str = include_str!("data/tube_ball.stp");

type Tri = [[f64; 3]; 3];

fn tris_of(text: &str) -> Vec<Tri> {
    lensbench_cad::detail::detail_of_step(text, None, None)
        .expect("三角形にできる")
        .tris
}

/// 三角形の面積の和
fn area<'a>(tris: impl IntoIterator<Item = &'a Tri>) -> f64 {
    (tris.into_iter())
        .map(|[a, b, c]| {
            let d = |p: &[f64; 3]| [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
            let (u, v) = (d(b), d(c));
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            n[0].hypot(n[1]).hypot(n[2]) / 2.0
        })
        .sum()
}

/// 半球の側の殻の三角形か（管は高さ 3.5 mm まで、半球は z 9.85〜10.15 mm）。
/// 管を光軸に沿って置くので、光軸の向きの座標で分ける
fn of_ball(t: &Tri) -> bool {
    t.iter().all(|p| p.iter().any(|x| x.abs() > 9.0))
}

/// 有理 B スプラインの円筒・円筒・穴のある平面と、細かさ（0.2 mm）より小さい球の面が、どれも正しい面積で出る
#[test]
fn every_face_is_drawn_with_its_area() {
    let tris = tris_of(TUBE_BALL);
    let tube = 2.0 * PI * (2.5 + 1.5) * 3.5 + 2.0 * PI * (2.5f64.powi(2) - 1.5f64.powi(2));
    let ball = 3.0 * PI * 0.15f64.powi(2);
    let got = (
        area(tris.iter().filter(|t| !of_ball(t))),
        area(tris.iter().filter(|t| of_ball(t))),
    );
    // 円を折れ線にする分だけ小さい
    assert!((0.96..1.0).contains(&(got.0 / tube)), "{got:?} {tube}");
    assert!((0.8..1.0).contains(&(got.1 / ball)), "{got:?} {ball}");
}

/// 外の境が無く穴が 1 つだけの球の面（先を平らに落としたボール）は、穴の側の帽子でなく、残りの球が出る
#[test]
fn a_ball_with_a_flat_is_drawn_as_the_ball() {
    // 半径 2 の球を、中心から 1.2 の平面（軸の向きは球の軸と直交）で落とした残り
    let ball = "#901=CARTESIAN_POINT('',(0.,0.,30.));\n#902=DIRECTION('',(0.,0.,1.));\n\
#903=DIRECTION('',(1.,0.,0.));\n#904=AXIS2_PLACEMENT_3D('',#901,#902,#903);\n\
#905=SPHERICAL_SURFACE('',#904,2.);\n#906=CARTESIAN_POINT('',(1.2,0.,30.));\n\
#907=AXIS2_PLACEMENT_3D('',#906,#903,#902);\n#908=CIRCLE('',#907,1.6);\n\
#909=CARTESIAN_POINT('',(1.2,0.,31.6));\n#910=VERTEX_POINT('',#909);\n\
#911=EDGE_CURVE('',#910,#910,#908,.T.);\n#912=ORIENTED_EDGE('',*,*,#911,.F.);\n\
#913=EDGE_LOOP('',(#912));\n#914=FACE_BOUND('',#913,.T.);\n\
#915=ADVANCED_FACE('',(#914),#905,.T.);\n#916=OPEN_SHELL('',(#915));\n\
#917=SHELL_BASED_SURFACE_MODEL('',(#916));\n";
    let end = TUBE_BALL.rfind("ENDSEC;").unwrap();
    let text = format!("{}{ball}{}", &TUBE_BALL[..end], &TUBE_BALL[end..]);
    let got = area(&tris_of(&text)) - area(&tris_of(TUBE_BALL));
    let want = 2.0 * PI * 2.0 * (2.0 + 1.2);
    // 帽子なら 2π・2・0.8 = 10
    assert!((0.9..1.0).contains(&(got / want)), "{got} {want}");
}

/// 平らに落とした縁の円が球の軸の端（極）を通るボールも、面が抜けずに残りの球が出る
#[test]
fn a_ball_cut_through_its_pole_is_drawn() {
    // 半径 2 の球を、軸（z）から 0.6 rad 傾いた法線の、軸の端を通る平面で落とした残り
    let (s, c) = 0.6f64.sin_cos();
    let (r, d) = (2.0 * s, 2.0 * c);
    let centre = [d * s, 0.0, 30.0 + d * c];
    let ball = format!(
        "#901=CARTESIAN_POINT('',(0.,0.,30.));\n#902=DIRECTION('',(0.,0.,1.));\n\
#903=DIRECTION('',(1.,0.,0.));\n#904=AXIS2_PLACEMENT_3D('',#901,#902,#903);\n\
#905=SPHERICAL_SURFACE('',#904,2.);\n#906=CARTESIAN_POINT('',({x:?},0.,{z:?}));\n\
#918=DIRECTION('',({s:?},0.,{c:?}));\n#919=DIRECTION('',(0.,1.,0.));\n\
#907=AXIS2_PLACEMENT_3D('',#906,#918,#919);\n#908=CIRCLE('',#907,{r:?});\n\
#909=CARTESIAN_POINT('',({x:?},{r:?},{z:?}));\n#910=VERTEX_POINT('',#909);\n\
#911=EDGE_CURVE('',#910,#910,#908,.T.);\n#912=ORIENTED_EDGE('',*,*,#911,.F.);\n\
#913=EDGE_LOOP('',(#912));\n#914=FACE_BOUND('',#913,.T.);\n\
#915=ADVANCED_FACE('',(#914),#905,.T.);\n#916=OPEN_SHELL('',(#915));\n\
#917=SHELL_BASED_SURFACE_MODEL('',(#916));\n",
        x = centre[0],
        z = centre[2],
    );
    let end = TUBE_BALL.rfind("ENDSEC;").unwrap();
    let text = format!("{}{ball}{}", &TUBE_BALL[..end], &TUBE_BALL[end..]);
    let got = area(&tris_of(&text)) - area(&tris_of(TUBE_BALL));
    let want = 2.0 * PI * 2.0 * (2.0 + d);
    assert!((0.9..1.0).contains(&(got / want)), "{got} {want}");
}

/// 円筒の面の境が 2 つ・3 つ（両端の円と、横の四角い窓）あるとき、窓を塞がず、縁の外にも出ない。窓が面の継ぎ目
/// （角度 0）をまたいでも同じ
#[test]
fn a_window_in_a_cylinder_stays_open() {
    const R: f64 = 10.0;
    const H: f64 = 20.0;
    let circle = |id: u32, z: f64| {
        format!(
            "#{id}=CARTESIAN_POINT('',(0.,0.,{z:?}));\n#{}=AXIS2_PLACEMENT_3D('',#{id},#2,#3);\n#{}=CIRCLE('',#{},{R:?});\n",
            id + 1,
            id + 2,
            id + 1
        )
    };
    let vertex = |id: u32, a: f64, z: f64| {
        format!(
            "#{id}=CARTESIAN_POINT('',({:?},{:?},{z:?}));\n#{}=VERTEX_POINT('',#{id});\n",
            R * a.cos(),
            R * a.sin(),
            id + 1
        )
    };
    let step = |window: Option<(f64, f64)>| {
        let mut t = String::from(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\n\
FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n#1=CARTESIAN_POINT('',(0.,0.,0.));\n\
#2=DIRECTION('',(0.,0.,1.));\n#3=DIRECTION('',(1.,0.,0.));\n#4=AXIS2_PLACEMENT_3D('',#1,#2,#3);\n",
        );
        t += &(circle(10, 0.0) + &circle(20, H));
        t += &(vertex(30, 0.0, 0.0) + &vertex(32, 0.0, H));
        t += "#40=EDGE_CURVE('',#31,#31,#12,.T.);\n#41=EDGE_CURVE('',#33,#33,#22,.T.);\n\
#42=ORIENTED_EDGE('',*,*,#40,.T.);\n#43=ORIENTED_EDGE('',*,*,#41,.F.);\n#44=EDGE_LOOP('',(#42));\n\
#45=EDGE_LOOP('',(#43));\n#46=FACE_BOUND('',#44,.T.);\n#47=FACE_BOUND('',#45,.T.);\n\
#48=CYLINDRICAL_SURFACE('',#4,10.);\n";
        let mut bounds = "#46,#47";
        if let Some((a, b)) = window {
            // 窓の角（下の 2 つと上の 2 つ）と、下と上の弧・左右の線
            t += &(circle(50, 5.0) + &circle(60, 12.0));
            t += &(vertex(70, a, 5.0) + &vertex(72, b, 5.0));
            t += &(vertex(74, b, 12.0) + &vertex(76, a, 12.0));
            t += "#80=VECTOR('',#2,1.);\n#81=LINE('',#70,#80);\n#82=LINE('',#72,#80);\n\
#83=EDGE_CURVE('',#71,#73,#52,.T.);\n#84=EDGE_CURVE('',#73,#75,#82,.T.);\n\
#85=EDGE_CURVE('',#77,#75,#62,.T.);\n#86=EDGE_CURVE('',#71,#77,#81,.T.);\n\
#87=ORIENTED_EDGE('',*,*,#86,.T.);\n#88=ORIENTED_EDGE('',*,*,#85,.T.);\n\
#89=ORIENTED_EDGE('',*,*,#84,.F.);\n#90=ORIENTED_EDGE('',*,*,#83,.F.);\n\
#91=EDGE_LOOP('',(#87,#88,#89,#90));\n#92=FACE_BOUND('',#91,.T.);\n";
            bounds = "#46,#47,#92";
        }
        t + &format!(
            "#100=ADVANCED_FACE('',({bounds}),#48,.F.);\n#101=OPEN_SHELL('',(#100));\n\
#102=SHELL_BASED_SURFACE_MODEL('',(#101));\nENDSEC;\nEND-ISO-10303-21;\n"
        )
    };
    let whole = 2.0 * PI * R * H;
    for (window, want) in [
        (None, whole),
        (Some((1.0, 2.5)), whole - 1.5 * R * 7.0),
        (Some((-0.6, 0.9)), whole - 1.5 * R * 7.0),
        (Some((2.6, 4.1)), whole - 1.5 * R * 7.0),
    ] {
        let got = area(&tris_of(&step(window)));
        assert!((got / want - 1.0).abs() < 0.02, "{window:?}: {got} {want}");
    }
}

/// 壊れた STEP（ノットが並んでいない面・半径が桁外れの円・桁外れの制御点）でも終わり、壊れていない半球の殻は全部描く
#[test]
fn a_broken_shell_leaves_the_others() {
    let ball = area(tris_of(TUBE_BALL).iter().filter(|t| of_ball(t)));
    for (from, to) in [
        ("(0.,4.,8.,12.,16.)", "(0.,8.,4.,12.,16.)"),
        ("#10=CIRCLE('',#9,2.5);", "#10=CIRCLE('',#9,1.E300);"),
        ("(-2.5,2.5,0.0)", "(-2.5,1.E300,0.0)"),
    ] {
        let text = TUBE_BALL.replace(from, to);
        assert_ne!(text, TUBE_BALL);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(tris_of(&text)));
        let tris = rx
            .recv_timeout(std::time::Duration::from_secs(60))
            .expect("60 秒で終わる");
        let got = area(tris.iter().filter(|t| of_ball(t)));
        assert!((got / ball - 1.0).abs() < 1e-9, "{to}: {got} {ball}");
    }
}

/// 参照の切れた面と、境の中身が空の面だけが抜け、同じ殻のほかの面は残る。抜けた面は数える
#[test]
fn a_face_with_a_broken_reference_leaves_its_shell() {
    let whole = area(tris_of(TUBE_BALL).iter().filter(|t| !of_ball(t)));
    let cap = PI * (2.5f64.powi(2) - 1.5f64.powi(2));
    for (from, to) in [
        ("#181=PLANE('',#6)", "#181=PLANE('',#9999)"),
        ("#183=EDGE_LOOP('',(#182))", "#183=EDGE_LOOP('',())"),
    ] {
        let text = TUBE_BALL.replace(from, to);
        assert_ne!(text, TUBE_BALL);
        let missing = |t: &str| {
            let d = lensbench_cad::detail::detail_of_step(t, None, None);
            d.expect("三角形にできる").missing
        };
        assert_eq!((missing(TUBE_BALL), missing(&text)), (0, 1), "{to}");
        let lost = whole - area(tris_of(&text).iter().filter(|t| !of_ball(t)));
        assert!((lost / cap - 1.0).abs() < 0.05, "{to}: {lost} {cap}");
    }
}

/// 読めない殻が 1 つあると殻を 1 つずつ読み直す。その時間は殻の数に比例する（2 乗だと 200 個で十数秒掛かった）
#[test]
fn rereading_shells_takes_a_linear_time() {
    // 改行は付けずに探す（Windows の checkout では CRLF になる）
    let (head, rest) = TUBE_BALL.split_once("DATA;").unwrap();
    let (data, _) = rest.split_once("ENDSEC;").unwrap();
    // `copies` 組の管と半球。最後の組は、haecceity の読めない曲面があり、まとめては読めない
    let text = |copies: usize| {
        let mut t = format!("{head}DATA;\n");
        for k in 0..copies {
            let part = data.split('#').enumerate().map(|(i, s)| {
                let n = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
                match s[..n].parse::<usize>() {
                    Ok(id) if i > 0 => format!("#{}{}", id + 1000 * k, &s[n..]),
                    _ => s.to_string(),
                }
            });
            let part: String = part.collect();
            t += &if k + 1 == copies {
                part.replace(
                    "=PLANE('',",
                    "=RECTANGULAR_TRIMMED_SURFACE('',#1,0.,1.,0.,1.,.T.,.T.);\n#999999=PLANE('',",
                )
            } else {
                part
            };
        }
        t + "ENDSEC;\nEND-ISO-10303-21;\n"
    };
    let time = |copies: usize| {
        let t = text(copies);
        let start = std::time::Instant::now();
        let n = tris_of(&t).len();
        (start.elapsed().as_secs_f64(), n)
    };
    let one = tris_of(TUBE_BALL).len();
    time(5);
    let (small, large) = (time(20), time(160));
    // 読めない組のほかは全部出る
    assert!(
        small.1 >= 19 * one && large.1 >= 159 * one,
        "{small:?} {large:?} {one}"
    );
    // 8 倍の殻。比例なら 8 倍、2 乗なら 64 倍
    assert!(large.0 < 24.0 * small.0, "{small:?} {large:?}");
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
