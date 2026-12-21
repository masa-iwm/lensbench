//! 光軸を折る機構部品（45° のミラーマウント）の STEP の測り（`read_step_fold`）

/// 軸の向き `a`（単位）の円柱の面。`o` は軸の上の点、`t` は軸に沿う範囲。返すのは面の番号
fn cyl(
    d: &mut String,
    id: &mut u32,
    o: [f64; 3],
    a: [f64; 3],
    t: (f64, f64),
    r: f64,
    inward: bool,
) -> String {
    let n = *id;
    // 軸に直交する参照の向き
    let x = if a[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let ax = |s: f64| [o[0] + a[0] * s, o[1] + a[1] * s, o[2] + a[2] * s];
    let (p0, p1) = (ax(t.0), ax(t.1));
    // 縁の頂点: 中心から軸と参照の向きに直交する向きへ r
    let c = [
        a[1] * x[2] - a[2] * x[1],
        a[2] * x[0] - a[0] * x[2],
        a[0] * x[1] - a[1] * x[0],
    ];
    let cl = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
    let c = [c[0] / cl, c[1] / cl, c[2] / cl];
    let v = |p: [f64; 3]| [p[0] + r * c[0], p[1] + r * c[1], p[2] + r * c[2]];
    let (v0, v1) = (v(p0), v(p1));
    let f = |p: [f64; 3]| format!("({},{},{})", p[0], p[1], p[2]);
    // 参照の向きは軸に直交させる（a × c）
    let rx = [
        a[1] * c[2] - a[2] * c[1],
        a[2] * c[0] - a[0] * c[2],
        a[0] * c[1] - a[1] * c[0],
    ];
    *d += &format!(
        "#{da}=DIRECTION('',{fa});\n#{dx}=DIRECTION('',{fx});\n\
#{q0}=CARTESIAN_POINT('',{fp0});\n#{b0}=AXIS2_PLACEMENT_3D('',#{q0},#{da},#{dx});\n\
#{q1}=CARTESIAN_POINT('',{fp1});\n#{b1}=AXIS2_PLACEMENT_3D('',#{q1},#{da},#{dx});\n\
#{c0}=CIRCLE('',#{b0},{r});\n#{c1}=CIRCLE('',#{b1},{r});\n#{s}=CYLINDRICAL_SURFACE('',#{b0},{r});\n\
#{w0}=CARTESIAN_POINT('',{fv0});\n#{x0}=VERTEX_POINT('',#{w0});\n#{e0}=EDGE_CURVE('',#{x0},#{x0},#{c0},.T.);\n\
#{w1}=CARTESIAN_POINT('',{fv1});\n#{x1}=VERTEX_POINT('',#{w1});\n#{e1}=EDGE_CURVE('',#{x1},#{x1},#{c1},.T.);\n\
#{fc}=ADVANCED_FACE('',(#{e0},#{e1}),#{s},.{o}.);\n",
        fa = f(a),
        fx = f(rx),
        fp0 = f(p0),
        fp1 = f(p1),
        fv0 = f(v0),
        fv1 = f(v1),
        da = n,
        dx = n + 1,
        q0 = n + 2,
        b0 = n + 3,
        q1 = n + 4,
        b1 = n + 5,
        c0 = n + 6,
        c1 = n + 7,
        s = n + 8,
        w0 = n + 9,
        x0 = n + 10,
        e0 = n + 11,
        w1 = n + 12,
        x1 = n + 13,
        e1 = n + 14,
        fc = n + 15,
        o = if inward { "F" } else { "T" },
    );
    *id += 20;
    format!("#{}", n + 15)
}

/// 45° のミラーマウント: 入る口は z の負の側（Ø12、z −15〜−5）、出る口は y の正の側（Ø10、y 5〜15）、素子の穴（Ø25.5）は
/// 折れる点（原点）から素子の裏へ 8 mm。外形は z 軸の Ø30（z −15〜15）
fn mount() -> String {
    let mut d = String::from("ISO-10303-21;\nDATA;\n");
    let mut id = 100;
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let fs = [
        cyl(
            &mut d,
            &mut id,
            [0.0; 3],
            [0.0, 0.0, 1.0],
            (-15.0, -5.0),
            6.0,
            true,
        ),
        cyl(
            &mut d,
            &mut id,
            [0.0; 3],
            [0.0, 1.0, 0.0],
            (5.0, 15.0),
            5.0,
            true,
        ),
        // 素子の表は (0, 1, −1) の向き。穴は裏の側（−n）へ
        cyl(
            &mut d,
            &mut id,
            [0.0; 3],
            [0.0, s, -s],
            (-8.0, 0.0),
            12.75,
            true,
        ),
        cyl(
            &mut d,
            &mut id,
            [0.0; 3],
            [0.0, 0.0, 1.0],
            (-15.0, 15.0),
            15.0,
            false,
        ),
    ];
    d += &format!(
        "#900=CLOSED_SHELL('',({}));\n#901=MANIFOLD_SOLID_BREP('part',#900);\nENDSEC;\n",
        fs.join(",")
    );
    d
}

/// 入る側は z の向きで、穴は入る口の Ø12（折れる点の手前、穴の半径 6 mm まで）。出る側は y の向きで、Ø10 の穴は折れる点から 5 mm
/// 先から。折る角 90°、保持径は素子の穴
#[test]
fn folding_mount_is_measured_on_two_axes() {
    let m = lensbench_catalog::step::read_step_fold(&mount(), 25.4).unwrap();
    assert!(m.mech, "{m:?}");
    let f = m.frame.unwrap();
    let fold = f.fold.clone().expect("fold");
    assert_eq!(fold.angle, 90.0);
    assert_eq!(f.holds.unwrap().diameter, 25.5);
    let zf = fold.z;
    let b: Vec<_> = f.bores.iter().map(|b| (b.z1 - b.z0, b.diameter)).collect();
    assert_eq!(b, [(9.0, 12.0)], "{f:?}");
    assert!((f.bores[0].z1 - (zf - 6.0)).abs() < 1e-9, "{f:?}");
    let e: Vec<_> = fold
        .exit
        .bores
        .iter()
        .map(|b| (b.z0, b.z1, b.diameter))
        .collect();
    assert_eq!(e, [(5.0, 15.0, 10.0)], "{fold:?}");
    // 素子径に合う斜めの穴が無ければ誤り
    assert!(lensbench_catalog::step::read_step_fold(&mount(), 12.7).is_err());
}

/// 平面の面（外向きの法線 `n`、点 `o` を通る）。縁は持たない（測りは面の置き方と向きだけを見る）
fn plane(d: &mut String, id: &mut u32, o: [f64; 3], n: [f64; 3]) -> String {
    let k = *id;
    let f = |p: [f64; 3]| format!("({},{},{})", p[0], p[1], p[2]);
    *d += &format!(
        "#{k}=DIRECTION('',{});\n#{}=CARTESIAN_POINT('',{});\n#{}=AXIS2_PLACEMENT_3D('',#{},#{k},$);\n\
#{}=PLANE('',#{});\n#{}=ADVANCED_FACE('',(),#{},.T.);\n",
        f(n),
        k + 1,
        f(o),
        k + 2,
        k + 1,
        k + 3,
        k + 2,
        k + 4,
        k + 3,
    );
    *id += 10;
    format!("#{}", k + 4)
}

/// ダイクロイックのキューブ: 素通りの軸は z（Ø12 の口が z −15〜−11 と 11〜15）、横の口は y の正の側（Ø12、y 11〜15）、
/// 素子の面は原点を通り外向きの法線が (0, 1, 1)。外形は z 軸の Ø30（z −15〜15）
fn cube(side_neg: bool) -> String {
    let mut d = String::from("ISO-10303-21;\nDATA;\n");
    let mut id = 100;
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let y = if side_neg { -1.0 } else { 1.0 };
    let fs = [
        cyl(
            &mut d,
            &mut id,
            [0.0; 3],
            [0.0, 0.0, 1.0],
            (-15.0, -11.0),
            6.0,
            true,
        ),
        cyl(
            &mut d,
            &mut id,
            [0.0; 3],
            [0.0, 0.0, 1.0],
            (11.0, 15.0),
            6.0,
            true,
        ),
        cyl(
            &mut d,
            &mut id,
            [0.0; 3],
            [0.0, y, 0.0],
            (11.0, 15.0),
            6.0,
            true,
        ),
        cyl(
            &mut d,
            &mut id,
            [0.0; 3],
            [0.0, 0.0, 1.0],
            (-15.0, 15.0),
            15.0,
            false,
        ),
        plane(&mut d, &mut id, [0.0; 3], [0.0, s, s]),
        // 素子の裏の面（3 mm 奥）と、外形の角の 45° の面取り（折れる点から遠い）は素子の面にしない
        plane(&mut d, &mut id, [0.0, -3.0 * s, -3.0 * s], [0.0, -s, -s]),
        plane(&mut d, &mut id, [0.0, 14.0, 14.0], [0.0, s, -s]),
    ];
    d += &format!(
        "#900=CLOSED_SHELL('',({}));\n#901=MANIFOLD_SOLID_BREP('part',#900);\nENDSEC;\n",
        fs.join(",")
    );
    d
}

/// 光を分けるキューブ: 素子の面の外向きの側の口（z の正の側）から入り、素通りの軸に沿う 2 つの口は入る側の筒に、
/// 反射した向き（y の正）の口は出る側の筒になる。横の口が反射の向きに無ければ、素通りの軸の向こうの口から入る。
/// 穴は口から折れる点のまわりの空き（穴の半径）まで続く（口と素子の間に壁が無い）
#[test]
fn splitting_cube_is_measured_with_its_through_axis() {
    for side_neg in [false, true] {
        let m = lensbench_catalog::step::read_step_fold(&cube(side_neg), 20.0).unwrap();
        let f = m.frame.unwrap();
        let fold = f.fold.clone().expect("fold");
        assert!(fold.through && fold.angle == 90.0, "{fold:?}");
        assert_eq!(fold.z, 15.0, "{fold:?}");
        let b: Vec<_> = f.bores.iter().map(|b| (b.z0, b.z1, b.diameter)).collect();
        assert_eq!(b, [(0.0, 9.0, 12.0), (21.0, 30.0, 12.0)], "{f:?}");
        let e: Vec<_> = fold
            .exit
            .bores
            .iter()
            .map(|b| (b.z0, b.z1, b.diameter))
            .collect();
        assert_eq!(e, [(6.0, 15.0, 12.0)], "{fold:?}");
    }
}

/// 置き方 `m`（STEP の座標 → 部品の座標）で点を写す
fn apply(m: &[[f64; 4]; 3], p: [f64; 3]) -> [f64; 3] {
    let mut q = [0.0; 3];
    for (i, r) in m.iter().enumerate() {
        q[i] = r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3];
    }
    q
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9)
}

/// 光軸を折る部品の STEP は、系に置いた入る側の部品の座標に置く: z は入る光軸の向きで折れる点が fold.z、y は出る光軸の側。
/// reversed は出る口から入る（z は出る口から折れる点へ、折れる点は出る側の筒の長さ）
#[test]
fn folding_mount_step_is_placed_on_the_entering_axis() {
    let text = mount();
    let f = lensbench_step::StepFile::parse(&text).unwrap();
    let fold = lensbench_catalog::step::read_step_fold(&text, 25.4)
        .unwrap()
        .frame
        .unwrap();
    let (zf, le) = (
        fold.fold.as_ref().unwrap().z,
        fold.fold_swapped().fold.unwrap().z,
    );
    let p = lensbench_catalog::step::fold_shell_poses(&f, 25.4, false).unwrap();
    assert_eq!(p.len(), 1);
    let m = &p[0].1;
    // 折れる点（原点）・入る口（z の負）・出る口（y の正）
    assert!(near(apply(m, [0.0; 3]), [0.0, 0.0, zf]), "{m:?}");
    assert!(
        near(apply(m, [0.0, 0.0, -10.0]), [0.0, 0.0, zf - 10.0]),
        "{m:?}"
    );
    assert!(near(apply(m, [0.0, 10.0, 0.0]), [0.0, 10.0, zf]), "{m:?}");
    let r = lensbench_catalog::step::fold_shell_poses(&f, 25.4, true).unwrap();
    let m = &r[0].1;
    assert!(near(apply(m, [0.0; 3]), [0.0, 0.0, le]), "{m:?}");
    assert!(
        near(apply(m, [0.0, 10.0, 0.0]), [0.0, 0.0, le - 10.0]),
        "{m:?}"
    );
    assert!(near(apply(m, [0.0, 0.0, -10.0]), [0.0, 10.0, le]), "{m:?}");
    // 回転は鏡映にならない
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    assert!((det - 1.0).abs() < 1e-9, "{det}");
}

/// 光を分けるキューブ: 入る口（z の正）から素通りの軸の向きが z、横の口が y。reversed は向こうの口から入り、横の口は y のまま
#[test]
fn splitting_cube_step_is_placed_on_the_through_axis() {
    let text = cube(false);
    let f = lensbench_step::StepFile::parse(&text).unwrap();
    let p = lensbench_catalog::step::fold_shell_poses(&f, 20.0, false).unwrap();
    let m = &p[0].1;
    assert!(near(apply(m, [0.0; 3]), [0.0, 0.0, 15.0]), "{m:?}");
    assert!(near(apply(m, [0.0, 0.0, 13.0]), [0.0, 0.0, 2.0]), "{m:?}");
    assert!(near(apply(m, [0.0, 13.0, 0.0]), [0.0, 13.0, 15.0]), "{m:?}");
    let r = lensbench_catalog::step::fold_shell_poses(&f, 20.0, true).unwrap();
    let m = &r[0].1;
    assert!(near(apply(m, [0.0, 0.0, -13.0]), [0.0, 0.0, 2.0]), "{m:?}");
    assert!(near(apply(m, [0.0, 13.0, 0.0]), [0.0, 13.0, 15.0]), "{m:?}");
}
