//! `lensbench_catalog::step::geom` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use serde_json::json;

/// 枠（外径 25、長さ 3.5、z 0〜0.4 は内径 21.2 の縁、その先は内径 24.08）と、厚さ 2・径 23.9 のガラスの組立。
/// ガラスは部品の座標で z 0〜2 に書き、組立で z 0.4 へ置く。`nauo` なら組立の関係を子 → 親の順に書き、
/// 親子は NEXT_ASSEMBLY_USAGE_OCCURRENCE で示す（無ければ rep_1 が親）
pub(crate) fn assembly_step(nauo: bool) -> String {
    let mut d = String::from(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('CONFIG_CONTROL_DESIGN'));\nENDSEC;\nDATA;\n\
#1=CARTESIAN_POINT('',(0.,0.,0.));\n#2=DIRECTION('',(0.,0.,1.));\n#3=DIRECTION('',(1.,0.,0.));\n\
#4=AXIS2_PLACEMENT_3D('',#1,#2,#3);\n\
#10=CARTESIAN_POINT('',(0.,0.,2.));\n#11=AXIS2_PLACEMENT_3D('',#10,#2,#3);\n#12=CIRCLE('',#4,11.95);\n\
#13=CIRCLE('',#11,11.95);\n#14=CYLINDRICAL_SURFACE('',#4,11.95);\n#15=CARTESIAN_POINT('',(11.95,0.,0.));\n\
#16=VERTEX_POINT('',#15);\n#17=CARTESIAN_POINT('',(11.95,0.,2.));\n#18=VERTEX_POINT('',#17);\n\
#19=ADVANCED_FACE('',(#12,#13,#16,#18),#14,.T.);\n#20=CLOSED_SHELL('',(#19));\n\
#21=MANIFOLD_SOLID_BREP('glass',#20);\n\
#30=CARTESIAN_POINT('',(0.,0.,3.5));\n#31=AXIS2_PLACEMENT_3D('',#30,#2,#3);\n\
#32=CARTESIAN_POINT('',(0.,0.,0.4));\n#33=AXIS2_PLACEMENT_3D('',#32,#2,#3);\n\
#34=CIRCLE('',#4,12.5);\n#35=CIRCLE('',#31,12.5);\n#36=CYLINDRICAL_SURFACE('',#4,12.5);\n\
#38=CARTESIAN_POINT('',(12.5,0.,0.));\n#37=VERTEX_POINT('',#38);\n\
#40=CARTESIAN_POINT('',(12.5,0.,3.5));\n#39=VERTEX_POINT('',#40);\n\
#41=ADVANCED_FACE('',(#34,#35,#37,#39),#36,.T.);\n\
#42=CYLINDRICAL_SURFACE('',#4,10.6);\n#43=CIRCLE('',#4,10.6);\n#44=CIRCLE('',#33,10.6);\n\
#45=ADVANCED_FACE('',(#43,#44),#42,.F.);\n\
#46=CYLINDRICAL_SURFACE('',#4,12.04);\n#47=CIRCLE('',#33,12.04);\n#48=CIRCLE('',#31,12.04);\n\
#49=ADVANCED_FACE('',(#47,#48),#46,.F.);\n#50=CLOSED_SHELL('',(#41,#45,#49));\n\
#51=MANIFOLD_SOLID_BREP('frame',#50);\n\
#60=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#21,#4),#99);\n\
#61=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#51,#4),#99);\n\
#64=CARTESIAN_POINT('',(0.,0.,0.4));\n#63=AXIS2_PLACEMENT_3D('',#64,#2,#3);\n\
#62=SHAPE_REPRESENTATION('asm',(#4,#63),#99);\n\
#72=ITEM_DEFINED_TRANSFORMATION('','',#4,#4);\n",
    );
    if nauo {
        d += "#70=ITEM_DEFINED_TRANSFORMATION('','',#4,#63);\n\
#71=( REPRESENTATION_RELATIONSHIP('','',#60,#62) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#70) SHAPE_REPRESENTATION_RELATIONSHIP() );\n\
#73=( REPRESENTATION_RELATIONSHIP('','',#61,#62) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#72) SHAPE_REPRESENTATION_RELATIONSHIP() );\n\
#80=PRODUCT_DEFINITION('','',#98,#97);\n#81=PRODUCT_DEFINITION('','',#98,#97);\n#82=PRODUCT_DEFINITION('','',#98,#97);\n\
#83=PRODUCT_DEFINITION_SHAPE('','',#80);\n#84=SHAPE_DEFINITION_REPRESENTATION(#83,#62);\n\
#85=PRODUCT_DEFINITION_SHAPE('','',#81);\n#86=SHAPE_DEFINITION_REPRESENTATION(#85,#60);\n\
#87=PRODUCT_DEFINITION_SHAPE('','',#82);\n#88=SHAPE_DEFINITION_REPRESENTATION(#87,#61);\n\
#89=NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','','',#80,#81,$);\n#90=PRODUCT_DEFINITION_SHAPE('','',#89);\n\
#91=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#71,#90);\n\
#92=NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','','',#80,#82,$);\n#93=PRODUCT_DEFINITION_SHAPE('','',#92);\n\
#94=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#73,#93);\n";
    } else {
        d += "#70=ITEM_DEFINED_TRANSFORMATION('','',#63,#4);\n\
#71=( REPRESENTATION_RELATIONSHIP('','',#62,#60) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#70) SHAPE_REPRESENTATION_RELATIONSHIP() );\n\
#73=( REPRESENTATION_RELATIONSHIP('','',#62,#61) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#72) SHAPE_REPRESENTATION_RELATIONSHIP() );\n";
    }
    d += "ENDSEC;\nEND-ISO-10303-21;\n";
    d
}

/// 組立の置き方を当てて、ガラスと枠を分けて測る（親子の書き方の 2 通り）
#[test]
fn framed_assembly_splits_glass_and_frame() {
    for nauo in [false, true] {
        let s = lensbench_catalog::step::read_step(&assembly_step(nauo), None).unwrap();
        assert_eq!(s.thickness, 2.0, "{nauo}: {s:?}");
        assert_eq!(s.diameter, json!(23.9));
        let f = s.frame.expect("枠");
        assert_eq!(f.length, 3.5);
        assert_eq!(f.outer_diameter, 25.0);
        let b: Vec<[f64; 3]> = f.bores.iter().map(|b| [b.z0, b.z1, b.diameter]).collect();
        assert_eq!(b, vec![[0.0, 0.4, 21.2], [0.4, 3.5, 24.08]], "{nauo}");
        let h = f.holds.unwrap();
        assert_eq!((h.seat_z, h.diameter), (0.4, 24.08), "{nauo}");
    }
}

/// 組の間に関係を何本も書いた STEP。循環（根の組がガラスの組の子でもある）は見ずに測り、重ねるたびに置く数が
/// 増える組立は、数え切る前に誤りにする
#[test]
fn hostile_assemblies_end() {
    let head = assembly_step(false);
    let end = "ENDSEC;\nEND-ISO-10303-21;\n";
    let rel = |id: usize, parent: usize, child: usize| {
        format!(
            "#{id}=( REPRESENTATION_RELATIONSHIP('','',#{parent},#{child}) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#72) SHAPE_REPRESENTATION_RELATIONSHIP() );\n"
        )
    };
    let body = head.strip_suffix(end).unwrap();
    // 2 つの組の間を 10 本ずつの関係で行き来する
    let back: String = (0..10).map(|k| rel(200 + k, 60, 62)).collect();
    let s = lensbench_catalog::step::read_step(&format!("{body}{back}{end}"), None).unwrap();
    assert_eq!(s.thickness, 2.0, "{s:?}");
    // 組を 8 段、段ごとに 10 本: 10^8 通りの置き方
    let mut deep = String::new();
    for k in 0..8 {
        deep += &format!("#{}=SHAPE_REPRESENTATION('a',(#4),#99);\n", 300 + k);
        let child = if k == 0 { 62 } else { 299 + k };
        for m in 0..10 {
            deep += &rel(400 + 10 * k + m, 300 + k, child);
        }
    }
    let e = lensbench_catalog::step::read_step(&format!("{body}{deep}{end}"), None).unwrap_err();
    assert!(e.to_string().contains("10000 times"), "{e}");
}

/// ガラスと枠が 1 つの立体（外径 25.4、長さ 6.3、両端の縁は内径 21、z ±2.65 にガラスの面）
#[test]
fn merged_solid_splits_between_caps() {
    let d = "ISO-10303-21;\nDATA;\n\
#1=DIRECTION('',(0.,0.,1.));\n#2=DIRECTION('',(1.,0.,0.));\n\
#3=CARTESIAN_POINT('',(0.,0.,-3.15));\n#4=AXIS2_PLACEMENT_3D('',#3,#1,#2);\n\
#5=CARTESIAN_POINT('',(0.,0.,3.15));\n#6=AXIS2_PLACEMENT_3D('',#5,#1,#2);\n\
#7=CARTESIAN_POINT('',(0.,0.,-2.65));\n#8=AXIS2_PLACEMENT_3D('',#7,#1,#2);\n\
#9=CARTESIAN_POINT('',(0.,0.,2.65));\n#10=AXIS2_PLACEMENT_3D('',#9,#1,#2);\n\
#11=CIRCLE('',#4,12.7);\n#12=CIRCLE('',#6,12.7);\n#13=CYLINDRICAL_SURFACE('',#4,12.7);\n\
#14=ADVANCED_FACE('',(#11,#12),#13,.T.);\n\
#15=CIRCLE('',#4,10.5);\n#16=CIRCLE('',#8,10.5);\n#17=CYLINDRICAL_SURFACE('',#4,10.5);\n\
#18=ADVANCED_FACE('',(#15,#16),#17,.F.);\n\
#19=CIRCLE('',#10,10.5);\n#20=CIRCLE('',#6,10.5);\n#21=ADVANCED_FACE('',(#19,#20),#17,.F.);\n\
#22=PLANE('',#8);\n#23=FACE_OUTER_BOUND('',#16,.T.);\n#24=ADVANCED_FACE('',(#23),#22,.F.);\n\
#25=PLANE('',#10);\n#26=FACE_OUTER_BOUND('',#19,.T.);\n#27=ADVANCED_FACE('',(#26),#25,.T.);\n\
#28=PLANE('',#4);\n#29=FACE_OUTER_BOUND('',#11,.T.);\n#30=FACE_BOUND('',#15,.T.);\n\
#31=ADVANCED_FACE('',(#29,#30),#28,.F.);\n\
#32=CLOSED_SHELL('',(#14,#18,#21,#24,#27,#31));\n#33=MANIFOLD_SOLID_BREP('one',#32);\nENDSEC;\n";
    let s = lensbench_catalog::step::read_step(d, None).unwrap();
    assert_eq!(
        (s.thickness, s.diameter.clone()),
        (5.3, json!(21.0)),
        "{s:?}"
    );
    let f = s.frame.expect("枠");
    assert_eq!((f.length, f.outer_diameter), (6.3, 25.4));
    let b: Vec<[f64; 3]> = f.bores.iter().map(|b| [b.z0, b.z1, b.diameter]).collect();
    assert_eq!(b, vec![[0.0, 6.3, 21.0]]);
    assert_eq!(f.holds.unwrap().seat_z, 0.5);
    assert!(s.note.contains("one solid"), "{}", s.note);
}

/// ガラスの無い機構部品: SM1 のねじ（内径 1.035 in）のチューブ（端に内径 24 の段、付属の止め輪つき）と、30 mm ケージ板（一辺 40.64、ロッドの穴 4 つ）
#[test]
fn mech_parts_are_measured_as_frames() {
    let tube = "ISO-10303-21;\nDATA;\n\
#1=DIRECTION('',(0.,0.,1.));\n#2=DIRECTION('',(1.,0.,0.));\n\
#3=CARTESIAN_POINT('',(0.,0.,0.));\n#4=AXIS2_PLACEMENT_3D('',#3,#1,#2);\n\
#5=CARTESIAN_POINT('',(0.,0.,10.));\n#6=AXIS2_PLACEMENT_3D('',#5,#1,#2);\n\
#11=CIRCLE('',#4,15.24);\n#12=CIRCLE('',#6,15.24);\n#13=CYLINDRICAL_SURFACE('',#4,15.24);\n\
#14=ADVANCED_FACE('',(#11,#12),#13,.T.);\n\
#7=CARTESIAN_POINT('',(0.,0.,2.));\n#8=AXIS2_PLACEMENT_3D('',#7,#1,#2);\n\
#15=CIRCLE('',#8,13.1445);\n#16=CIRCLE('',#6,13.1445);\n#17=CYLINDRICAL_SURFACE('',#8,13.1445);\n\
#18=ADVANCED_FACE('',(#15,#16),#17,.F.);\n\
#19=CIRCLE('',#4,12.);\n#20=CIRCLE('',#8,12.);\n#21=CYLINDRICAL_SURFACE('',#4,12.);\n\
#22=ADVANCED_FACE('',(#19,#20),#21,.F.);\n\
#32=CLOSED_SHELL('',(#14,#18,#22));\n#33=MANIFOLD_SOLID_BREP('tube',#32);\n\
#40=CARTESIAN_POINT('',(0.,0.,8.));\n#41=AXIS2_PLACEMENT_3D('',#40,#1,#2);\n\
#42=CIRCLE('',#41,13.1);\n#43=CIRCLE('',#6,13.1);\n#44=CYLINDRICAL_SURFACE('',#41,13.1);\n\
#45=ADVANCED_FACE('',(#42,#43),#44,.T.);\n\
#46=CIRCLE('',#41,11.4554);\n#47=CIRCLE('',#6,11.4554);\n#48=CYLINDRICAL_SURFACE('',#41,11.4554);\n\
#49=ADVANCED_FACE('',(#46,#47),#48,.F.);\n\
#50=CLOSED_SHELL('',(#45,#49));\n#51=MANIFOLD_SOLID_BREP('ring',#50);\nENDSEC;\n";
    let s = lensbench_catalog::step::read_step(tube, None).unwrap();
    assert!(s.mech, "{s:?}");
    let f = s.frame.clone().expect("枠");
    assert_eq!((f.length, f.outer_diameter), (10.0, 30.48));
    assert_eq!(f.outline, lensbench_project::MechOutline::Round);
    let b: Vec<[f64; 3]> = f.bores.iter().map(|b| [b.z0, b.z1, b.diameter]).collect();
    assert_eq!(b, vec![[0.0, 2.0, 24.0], [2.0, 10.0, 26.289]]);
    assert_eq!(f.thread, "SM1");
    // 座は、保持する素子（25.4）より細い z 0〜2 の穴の段
    assert_eq!(f.holds.map(|h| (h.diameter, h.seat_z)), Some((25.4, 2.0)));
    assert!(s.note.contains("bore step narrower"), "{}", s.note);
    // 後ろの端は SM1 のメス（z 2〜10 の内壁）、前の端はねじでない
    assert_eq!(f.front_thread, None);
    let b = f.back_thread.clone().unwrap();
    assert_eq!((b.thread.as_str(), b.male, b.length), ("SM1", false, 8.0));
    assert_eq!(f.rod_spacing, 0.0);
    assert_eq!((s.thickness, s.diameter.clone()), (10.0, json!(30.48)));
    // 付属の止め輪（z 8〜10、内径 22.91）は枠の穴に含めず、別に返す
    assert_eq!(s.retaining_rings.len(), 1, "{s:?}");
    let r = s.retaining_rings[0];
    assert_eq!(
        (r.z0, r.z1, r.inner_diameter, r.outer_diameter),
        (8.0, 10.0, 22.9108, 26.2)
    );
    assert!(
        s.note.contains("the supplied retaining ring ("),
        "{}",
        s.note
    );
    // ケージ板: 角の頂点 8 つ、光軸の穴（内径 22.9）、ロッドの穴（内径 6）が ±15 mm に 4 つ
    let mut d = String::from(
        "ISO-10303-21;\nDATA;\n#1=DIRECTION('',(0.,0.,1.));\n#2=DIRECTION('',(1.,0.,0.));\n\
#3=CARTESIAN_POINT('',(0.,0.,0.));\n#4=AXIS2_PLACEMENT_3D('',#3,#1,#2);\n\
#5=CARTESIAN_POINT('',(0.,0.,8.));\n#6=AXIS2_PLACEMENT_3D('',#5,#1,#2);\n\
#15=CIRCLE('',#4,11.45);\n#16=CIRCLE('',#6,11.45);\n#17=CYLINDRICAL_SURFACE('',#4,11.45);\n\
#18=ADVANCED_FACE('',(#15,#16),#17,.F.);\n",
    );
    let mut faces = vec!["#18".to_string()];
    let mut id = 100;
    for (x, y) in [(15.0, 15.0), (-15.0, 15.0), (-15.0, -15.0), (15.0, -15.0)] {
        d += &format!(
            "#{a}=CARTESIAN_POINT('',({x},{y},0.));\n#{b}=AXIS2_PLACEMENT_3D('',#{a},#1,#2);\n\
#{c}=CARTESIAN_POINT('',({x},{y},8.));\n#{e}=AXIS2_PLACEMENT_3D('',#{c},#1,#2);\n\
#{f}=CIRCLE('',#{b},3.);\n#{g}=CIRCLE('',#{e},3.);\n#{h}=CYLINDRICAL_SURFACE('',#{b},3.);\n\
#{i}=ADVANCED_FACE('',(#{f},#{g}),#{h},.F.);\n",
            a = id,
            b = id + 1,
            c = id + 2,
            e = id + 3,
            f = id + 4,
            g = id + 5,
            h = id + 6,
            i = id + 7
        );
        faces.push(format!("#{}", id + 7));
        id += 10;
    }
    let mut verts = Vec::new();
    for (x, y) in [
        (20.32, 20.32),
        (-20.32, 20.32),
        (-20.32, -20.32),
        (20.32, -20.32),
    ] {
        for z in [0.0, 8.0] {
            d += &format!(
                "#{id}=CARTESIAN_POINT('',({x},{y},{z}));\n#{}=VERTEX_POINT('',#{id});\n",
                id + 1
            );
            verts.push(format!("#{}", id + 1));
            id += 2;
        }
    }
    d += &format!(
        "#{id}=PLANE('',#4);\n#{}=ADVANCED_FACE('',({}),#{id},.T.);\n",
        id + 1,
        verts.join(",")
    );
    faces.push(format!("#{}", id + 1));
    d += &format!(
        "#900=CLOSED_SHELL('',({}));\n#901=MANIFOLD_SOLID_BREP('plate',#900);\nENDSEC;\n",
        faces.join(",")
    );
    let s = lensbench_catalog::step::read_step(&d, None).unwrap();
    let f = s.frame.clone().expect("枠");
    assert!(s.mech);
    assert_eq!(
        (f.length, f.outer_diameter, f.rod_spacing),
        (8.0, 40.64, 30.0),
        "{s:?}"
    );
    assert_eq!(f.outline, lensbench_project::MechOutline::Square);
    assert_eq!(f.thread, "");
    assert_eq!(f.holds.unwrap().diameter, 22.9);
    assert!(s.note.contains("cage plate"), "{}", s.note);
}

/// 手元の STEP を測って見る（`LB_STEP_FILES` に ; 区切りのパス）
#[test]
#[ignore]
fn print_local_steps() {
    let Ok(v) = std::env::var("LB_STEP_FILES") else {
        return;
    };
    for p in v.split(';').filter(|x| !x.is_empty()) {
        let t = String::from_utf8_lossy(&std::fs::read(p).unwrap()).into_owned();
        println!(
            "== {p}\n{:#?}",
            lensbench_catalog::step::read_step(&t, None)
        );
    }
}

/// 円柱の面（`inward` なら内壁）を 1 つ書く。返すのは面の番号
fn cyl_face(
    d: &mut String,
    id: &mut u32,
    c: (f64, f64),
    z: (f64, f64),
    r: f64,
    inward: bool,
) -> String {
    arc_face(d, id, c, z, r, inward, None)
}

/// 円柱の面。縁は辺（EDGE_CURVE）で、`span` が無ければ全周、あれば角度 [rad] の範囲の弧
fn arc_face(
    d: &mut String,
    id: &mut u32,
    c: (f64, f64),
    z: (f64, f64),
    r: f64,
    inward: bool,
    span: Option<(f64, f64)>,
) -> String {
    let n = *id;
    let (x, y) = c;
    let (t0, t1) = span.unwrap_or((0.0, 0.0));
    let p = |t: f64| (x + r * t.cos(), y + r * t.sin());
    let (p0, p1) = (p(t0), p(t1));
    *d += &format!(
        "#{a}=CARTESIAN_POINT('',({x},{y},{z0}));\n#{b}=AXIS2_PLACEMENT_3D('',#{a},#1,#2);\n\
#{c}=CARTESIAN_POINT('',({x},{y},{z1}));\n#{e}=AXIS2_PLACEMENT_3D('',#{c},#1,#2);\n\
#{f}=CIRCLE('',#{b},{r});\n#{g}=CIRCLE('',#{e},{r});\n#{h}=CYLINDRICAL_SURFACE('',#{b},{r});\n",
        z0 = z.0,
        z1 = z.1,
        a = n,
        b = n + 1,
        c = n + 2,
        e = n + 3,
        f = n + 4,
        g = n + 5,
        h = n + 6,
    );
    // 縁の頂点と辺（全周なら始めと終わりが同じ頂点）
    let mut edges = Vec::new();
    for (k, (zz, circ)) in [(z.0, n + 4), (z.1, n + 5)].into_iter().enumerate() {
        let m = n + 10 + 10 * k as u32;
        *d += &format!(
            "#{q0}=CARTESIAN_POINT('',({},{},{zz}));\n#{v0}=VERTEX_POINT('',#{q0});\n\
#{q1}=CARTESIAN_POINT('',({},{},{zz}));\n#{v1}=VERTEX_POINT('',#{q1});\n\
#{ec}=EDGE_CURVE('',#{v0},#{ve},#{circ},.T.);\n",
            p0.0,
            p0.1,
            p1.0,
            p1.1,
            q0 = m,
            v0 = m + 1,
            q1 = m + 2,
            v1 = m + 3,
            ve = if span.is_some() { m + 3 } else { m + 1 },
            ec = m + 4,
        );
        edges.push(format!("#{}", m + 4));
    }
    *d += &format!(
        "#{i}=ADVANCED_FACE('',({}),#{h},.{o}.);\n",
        edges.join(","),
        i = n + 7,
        h = n + 6,
        o = if inward { "F" } else { "T" },
    );
    *id += 40;
    format!("#{}", n + 7)
}

fn solid(faces: &[(f64, f64, f64, f64, f64, bool)]) -> String {
    let mut d = String::from(
        "ISO-10303-21;\nDATA;\n#1=DIRECTION('',(0.,0.,1.));\n#2=DIRECTION('',(1.,0.,0.));\n",
    );
    let mut id = 100;
    let fs: Vec<String> = faces
        .iter()
        .map(|f| cyl_face(&mut d, &mut id, (f.0, f.1), (f.2, f.3), f.4, f.5))
        .collect();
    d += &format!(
        "#900=CLOSED_SHELL('',({}));\n#901=MANIFOLD_SOLID_BREP('part',#900);\nENDSEC;\n",
        fs.join(",")
    );
    d
}

/// Edmund の描き方: メスのねじは山の径（内径）の円柱（SM05 は 12.9794）。丸いケージ板のロッドの穴は外形の円の内側で、
/// 間隔 26.87（ロッドの円の直径 38）。数の多い穴の組（絞りの羽根のピンなど）はロッドとしない
#[test]
fn edmund_threads_and_round_cage_plate() {
    // 10 mm の SM05 のチューブ: z 0〜3 はオスのねじ（外径 13.589）、z 3〜13 は外径 15.97、内側は z 0〜5 が内径 10、
    // z 6〜13 がメスのねじ
    let tube = solid(&[
        (0.0, 0.0, 0.0, 3.0, 6.7945, false),
        (0.0, 0.0, 3.0, 13.0, 7.985, false),
        (0.0, 0.0, 0.0, 5.0, 5.0, true),
        (0.0, 0.0, 5.0, 6.0, 6.8945, true),
        (0.0, 0.0, 6.0, 13.0, 6.4897, true),
    ]);
    let f = lensbench_catalog::step::read_step(&tube, None)
        .unwrap()
        .frame
        .unwrap();
    assert_eq!(f.thread, "SM05", "{f:?}");
    let ft = f.front_thread.clone().unwrap();
    assert_eq!(
        (ft.thread.as_str(), ft.male, ft.length),
        ("SM05", true, 3.0)
    );
    let bt = f.back_thread.clone().unwrap();
    assert_eq!(
        (bt.thread.as_str(), bt.male, bt.length),
        ("SM05", false, 7.0)
    );
    // C マウントのチューブ（Thorlabs の描き方）: 前はオス（外径 25.4）、後ろはメス（外径 25.4 の円柱と、奥の逃げの
    // 溝 26.416）
    let cml = solid(&[
        (0.0, 0.0, 0.0, 4.064, 12.7, false),
        (0.0, 0.0, 4.064, 14.064, 15.24, false),
        (0.0, 0.0, 0.0, 4.826, 11.557, true),
        (0.0, 0.0, 4.826, 5.588, 13.208, true),
        (0.0, 0.0, 5.588, 14.064, 12.7, true),
    ]);
    let f = lensbench_catalog::step::read_step(&cml, None)
        .unwrap()
        .frame
        .unwrap();
    let ft = f.front_thread.clone().unwrap();
    assert_eq!((ft.thread.as_str(), ft.male), ("C-Mount", true), "{f:?}");
    let bt = f.back_thread.clone().unwrap();
    assert_eq!(
        (bt.thread.as_str(), bt.male, bt.length),
        ("C-Mount", false, 8.476)
    );
    // 25.4 の素通しの穴は C マウントのメスとしない
    let ring = solid(&[
        (0.0, 0.0, 0.0, 10.0, 14.975, false),
        (0.0, 0.0, 0.0, 10.0, 12.7, true),
    ]);
    let f = lensbench_catalog::step::read_step(&ring, None)
        .unwrap()
        .frame
        .unwrap();
    assert_eq!((f.thread.as_str(), &f.front_thread), ("", &None), "{f:?}");
    // 丸いケージ板（外径 49.25、内径 25）とロッドの穴 4 つ
    let q = 13.435;
    let mut plate = vec![
        (0.0, 0.0, 0.0, 10.0, 24.625, false),
        (0.0, 0.0, 0.0, 10.0, 12.5, true),
    ];
    for (x, y) in [(q, q), (-q, q), (-q, -q), (q, -q)] {
        plate.push((x, y, 0.0, 10.0, 3.01, true));
    }
    let f = lensbench_catalog::step::read_step(&solid(&plate), None)
        .unwrap()
        .frame
        .unwrap();
    assert_eq!((f.outer_diameter, f.rod_spacing), (49.25, 26.87), "{f:?}");
    assert_eq!(f.outline, lensbench_project::MechOutline::Round);
    // 7 つのピンの穴（規格に合わない間隔）はロッドとしない
    let mut iris = vec![
        (0.0, 0.0, 0.0, 10.0, 15.75, false),
        (0.0, 0.0, 0.0, 10.0, 6.0, true),
    ];
    for k in 0..7 {
        let t = (k as f64) * std::f64::consts::TAU / 7.0;
        iris.push((17.05 * t.cos(), 17.05 * t.sin(), 0.0, 10.0, 1.5, true));
    }
    // 90° おきの組を作るため、ピンの 1 つの直交の向きにも置く
    let t = std::f64::consts::FRAC_PI_2;
    iris.push((17.05 * t.cos(), 17.05 * t.sin(), 0.0, 10.0, 1.5, true));
    let f = lensbench_catalog::step::read_step(&solid(&iris), None)
        .unwrap()
        .frame
        .unwrap();
    assert_eq!(f.rod_spacing, 0.0, "{f:?}");
}

/// 角の板（一辺 40、厚さ 10）: 円柱の面と、角の頂点を持つ面。`arcs` は (中心, 半径, 角度の範囲) の弧の溝
/// 弧: (中心, 半径, 角度の範囲)
type Arc = ((f64, f64), f64, (f64, f64));

fn square_plate(holes: &[(f64, f64, f64)], arcs: &[Arc]) -> String {
    let mut d = String::from(
        "ISO-10303-21;\nDATA;\n#1=DIRECTION('',(0.,0.,1.));\n#2=DIRECTION('',(1.,0.,0.));\n\
#3=CARTESIAN_POINT('',(0.,0.,0.));\n#4=AXIS2_PLACEMENT_3D('',#3,#1,#2);\n",
    );
    let mut id = 100;
    let mut faces: Vec<String> = holes
        .iter()
        .map(|h| cyl_face(&mut d, &mut id, (h.0, h.1), (0.0, 10.0), h.2, true))
        .collect();
    for a in arcs {
        faces.push(arc_face(
            &mut d,
            &mut id,
            a.0,
            (0.0, 10.0),
            a.1,
            true,
            Some(a.2),
        ));
    }
    let mut verts = Vec::new();
    for (x, y) in [(20.0, 20.0), (-20.0, 20.0), (-20.0, -20.0), (20.0, -20.0)] {
        for z in [0.0, 10.0] {
            d += &format!(
                "#{id}=CARTESIAN_POINT('',({x},{y},{z}));\n#{}=VERTEX_POINT('',#{id});\n",
                id + 1
            );
            verts.push(format!("#{}", id + 1));
            id += 2;
        }
    }
    d += &format!(
        "#{id}=PLANE('',#4);\n#{}=ADVANCED_FACE('',({}),#{id},.T.);\n",
        id + 1,
        verts.join(",")
    );
    faces.push(format!("#{}", id + 1));
    d += &format!(
        "#9000=CLOSED_SHELL('',({}));\n#9001=MANIFOLD_SOLID_BREP('plate',#9000);\nENDSEC;\n",
        faces.join(",")
    );
    d
}

/// OptoSigma の描き方: ロッドの穴の周りの溝は、ロッドの穴を中心とする半径の大きい短い弧。光軸は半周以上の弧の
/// 円のうち最大のもの（光軸の穴）に取る。穴の無い板はロッドの穴の正方形の中心を光軸にする。ロッドの間隔の規格に
/// 合う組が 2 つなら大きい方（穴の並びの順によらない）
#[test]
fn optosigma_grooves_blank_plate_and_two_rod_patterns() {
    let rods = |r: f64| {
        [
            (15.0, 15.0, r),
            (-15.0, 15.0, r),
            (-15.0, -15.0, r),
            (15.0, -15.0, r),
        ]
    };
    // 光軸の穴（内径 25）・ロッドの穴（1 つだけ逃げの大きい 3.1）・ロッドの穴の周りの半径 45 の溝の弧
    let mut holes = vec![(0.0, 0.0, 12.5)];
    holes.extend(rods(3.0).into_iter().take(3));
    holes.push((15.0, -15.0, 3.1));
    let t = 200f64.to_radians();
    let plate = square_plate(&holes, &[((15.0, 15.0), 45.0, (t, t + 0.05))]);
    let f = lensbench_catalog::step::read_step(&plate, None)
        .unwrap()
        .frame
        .unwrap();
    assert_eq!(
        (f.outer_diameter, f.holds.map(|h| h.diameter), f.rod_spacing),
        (40.0, Some(25.0), 30.0),
        "{f:?}"
    );
    assert_eq!(f.outline, lensbench_project::MechOutline::Square);
    // 穴の無い板（中心に細い穴も無い）: ロッドの穴の正方形の中心が光軸で、一辺 40
    let blank = square_plate(&rods(3.0), &[]);
    let s = lensbench_catalog::step::read_step(&blank, None).unwrap();
    assert_eq!(s.diameter, json!(40.0), "{s:?}");
    // 中心に細い穴のある穴の無い板は、枠として測る
    let mut h = vec![(0.0, 0.0, 1.0)];
    h.extend(rods(3.0));
    let f = lensbench_catalog::step::read_step(&square_plate(&h, &[]), None)
        .unwrap()
        .frame
        .unwrap();
    assert_eq!((f.outer_diameter, f.rod_spacing), (40.0, 30.0), "{f:?}");
    // ロッドの間隔を変える板: 16 と 30 の組は 30
    let mut h = vec![(0.0, 0.0, 6.35)];
    h.extend(rods(3.0));
    h.extend([
        (8.0, 8.0, 2.0),
        (-8.0, 8.0, 2.0),
        (-8.0, -8.0, 2.0),
        (8.0, -8.0, 2.0),
    ]);
    for _ in 0..4 {
        let f = lensbench_catalog::step::read_step(&square_plate(&h, &[]), None)
            .unwrap()
            .frame
            .unwrap();
        assert_eq!(f.rod_spacing, 30.0, "{f:?}");
        h.rotate_left(1);
    }
}

/// 外に出ていない円柱はオスのねじとしない: 後ろの端の付属の止め輪は部品のメスのねじの中、カバーの筒の下はねじ込めない。
/// ねじの長さは、ねじより太い段（肩）まで
#[test]
fn only_an_exposed_male_thread_is_read() {
    let threads = |txt: &str| {
        let f = lensbench_catalog::step::read_step(txt, None)
            .unwrap()
            .frame
            .unwrap();
        let end = |t: Option<lensbench_project::ThreadEnd>| t.map(|t| (t.thread, t.male, t.length));
        (end(f.front_thread), end(f.back_thread))
    };
    let near = |t: &Option<(String, bool, f64)>, name: &str, male: bool, length: f64| {
        let ok = t
            .as_ref()
            .is_some_and(|t| t.0 == name && t.1 == male && (t.2 - length).abs() < 1e-6);
        assert!(ok, "{name} {male} {length}: {t:?}");
    };
    // SM1 のメスの枠と、後ろの端に入った止め輪（端の面取りの所は枠の穴の外）
    let mount: &[Face] = &[
        (0.0, 0.0, 0.0, 10.16, 15.24, false),
        (0.0, 0.0, 0.0, 1.016, 11.8745, true),
        (0.0, 0.0, 1.016, 9.8, 12.8016, true),
    ];
    let ring: &[Face] = &[
        (0.0, 0.0, 8.38, 9.97, 13.1445, false),
        (0.0, 0.0, 8.38, 10.16, 11.4554, true),
    ];
    let (front, back) = threads(&solids(&[mount, ring]));
    assert_eq!(front, None);
    near(&back, "SM1", false, 9.144);
    // 全長にわたる外径 26.289 の筒と、それを囲むカバー。後ろの端に出ているのは 3 mm だけ
    let tube: &[Face] = &[
        (0.0, 0.0, 0.0, 54.0, 13.1445, false),
        (0.0, 0.0, 0.0, 54.0, 11.5, true),
    ];
    let cover: &[Face] = &[
        (0.0, 0.0, 0.0, 51.0, 17.0, false),
        (0.0, 0.0, 0.0, 51.0, 13.2, true),
    ];
    near(&threads(&solids(&[tube, cover])).1, "SM1", true, 3.0);
    // ねじ 4 mm の後ろに、ねじより太く外径より細い胴
    let stepped = solid(&[
        (0.0, 0.0, 0.0, 4.0, 12.7, false),
        (0.0, 0.0, 4.0, 40.0, 14.0, false),
        (0.0, 0.0, 40.0, 50.0, 18.0, false),
        (0.0, 0.0, 0.0, 50.0, 10.0, true),
    ]);
    near(&threads(&stepped).0, "C-Mount", true, 4.0);
}

/// 外径の差が 0.04 mm の SM1（26.289）と M26.25×0.75 は、近い方に読む。M26.25 のメスは外径の円柱だけで、
/// 内径（25.55 など、1 インチの素子の素の穴と同じ）では読まない
#[test]
fn m26_25_is_not_sm1() {
    for (d, want) in [(26.289, "SM1"), (26.25, "M26.25x0.75")] {
        let tube = solid(&[
            (0.0, 0.0, 0.0, 7.0, 15.0, false),
            (0.0, 0.0, 7.0, 13.5, d / 2.0, false),
            (0.0, 0.0, 0.0, 6.0, d / 2.0, true),
            (0.0, 0.0, 6.0, 13.5, 11.0, true),
        ]);
        let f = lensbench_catalog::step::read_step(&tube, None)
            .unwrap()
            .frame
            .unwrap();
        let ends = [f.front_thread.clone(), f.back_thread.clone()].map(|t| {
            let t = t.unwrap();
            (t.thread, t.male)
        });
        assert_eq!(ends, [(want.into(), false), (want.into(), true)], "{f:?}");
        assert_eq!((f.thread.as_str(), f.holds.unwrap().diameter), (want, 25.4));
    }
    let bore = [lensbench_project::BoreSpec {
        z0: 0.0,
        z1: 10.0,
        diameter: 25.5,
    }];
    assert_eq!(
        lensbench_catalog::step::geom::measure::pick_hold(&bore).0,
        ""
    );
}

/// メスのねじの長さは、同じ径の内壁が端から続くところまで（短い輪の内壁と本体の長い内壁が同じ径でも、面の並びに
/// よらず本体の長さ）
#[test]
fn female_thread_reaches_the_longest_wall() {
    for order in [false, true] {
        let mut f = vec![
            (0.0, 0.0, 0.0, 26.0, 16.637, false),
            (0.0, 0.0, 17.3, 26.0, 12.0, true),
        ];
        let walls = [
            (0.0, 0.0, 0.0, 3.81, 13.1445, true),
            (0.0, 0.0, 0.0, 17.3, 13.1445, true),
        ];
        if order {
            f.extend(walls.iter().rev());
        } else {
            f.extend(walls);
        }
        let m = lensbench_catalog::step::read_step(&solid(&f), None)
            .unwrap()
            .frame
            .unwrap();
        let t = m.front_thread.clone().unwrap();
        assert_eq!(
            (t.thread.as_str(), t.male, t.length),
            ("SM1", false, 17.3),
            "{order}: {m:?}"
        );
    }
}

/// 保持する素子の選び方: ねじ → 座（溝を除く） → 最も長い穴
#[test]
fn pick_hold_order() {
    let b = |z0: f64, z1: f64, diameter: f64| lensbench_project::BoreSpec { z0, z1, diameter };
    // 素子の入る短い SM1 のメスねじは、より長い別の穴より優先
    let sm1 = 1.035 * 25.4;
    let r =
        lensbench_catalog::step::geom::measure::pick_hold(&[b(0.0, 3.0, sm1), b(3.0, 20.0, 30.0)]);
    assert_eq!((r.0.as_str(), r.1), ("SM1", 25.4));
    // 座: 長い入口の穴（20）より、肩（11）の手前の 12.7 の区間。間の 0.6 mm の溝（13.5）は除く
    let r = lensbench_catalog::step::geom::measure::pick_hold(&[
        b(0.0, 8.0, 20.0),
        b(8.0, 9.5, 12.7),
        b(9.5, 10.1, 13.5),
        b(10.1, 10.6, 12.7),
        b(10.6, 12.0, 11.0),
    ]);
    assert_eq!((r.0.as_str(), r.1), ("", 12.7));
    // となりが細すぎる（0.75 倍未満）なら座ではなく、最も長い穴
    let r =
        lensbench_catalog::step::geom::measure::pick_hold(&[b(0.0, 2.0, 20.0), b(2.0, 10.0, 8.0)]);
    assert_eq!((r.0.as_str(), r.1), ("", 8.0));
    // 素子を入れないねじ（C マウントのメス）の穴は、径はそのままでねじの名前を付ける
    let r = lensbench_catalog::step::geom::measure::pick_hold(&[b(0.0, 9.525, 24.5364)]);
    assert_eq!((r.0.as_str(), r.1), ("C-Mount", 24.5364));
}

/// 保持径の手がかり（素子径）: 最大の円の軸の穴に合う穴が無ければ、それに平行で中心が円の中にある合う内壁を光軸にする。
/// 円の外の穴（取付け・調整ねじ）と合わない手がかりでは光軸を変えない
#[test]
fn hold_hint_moves_the_axis_to_the_fitting_bore() {
    let part = solid(&[
        // 外形の円（最大の円）と、調整機構の大きい穴
        (0.0, 0.0, 0.0, 10.0, 30.0, false),
        (0.0, 0.0, 0.0, 10.0, 20.0, true),
        // 素子（25.4）の入る穴: 最大の円の軸から 5 mm ずれた所、長さ 6
        (5.0, 0.0, 2.0, 8.0, 12.75, true),
        // 最大の円の外の同じ径の穴（取付けの穴）は使わない
        (45.0, 0.0, 0.0, 10.0, 12.7, true),
    ]);
    let frame = |hold: Option<f64>| {
        lensbench_catalog::step::read_step(&part, hold)
            .unwrap()
            .frame
            .unwrap()
    };
    let plain = frame(None);
    assert_eq!(plain.holds.unwrap().diameter, 40.0, "{plain:?}");
    let f = frame(Some(25.4));
    assert_eq!(f.holds.unwrap().diameter, 25.5, "{f:?}");
    assert_eq!(
        f.bores.iter().map(|b| b.diameter).collect::<Vec<_>>(),
        [25.5]
    );
    // 品の保持径（25.5）を手がかりにしても同じ（アプリが品を作ったときと同じ光軸に置く）
    assert_eq!(frame(Some(25.5)), f);
    // 合う穴が無い手がかり（12.7: 円の中に合う穴が無い）は、手がかりの無いときと同じ
    assert_eq!(frame(Some(12.7)), plain);
}

/// 円柱の面 `(x, y, z0, z1, 半径, 内向き)`（[`solid`]）
pub(super) type Face = (f64, f64, f64, f64, f64, bool);

/// 立体を並べた STEP（組立の置き方なし。立体ごとに円柱の面の並び）
pub(super) fn solids(parts: &[&[Face]]) -> String {
    let mut d = String::from(
        "ISO-10303-21;\nDATA;\n#1=DIRECTION('',(0.,0.,1.));\n#2=DIRECTION('',(1.,0.,0.));\n",
    );
    let mut id = 100;
    for (i, faces) in parts.iter().enumerate() {
        let fs: Vec<String> = faces
            .iter()
            .map(|f| cyl_face(&mut d, &mut id, (f.0, f.1), (f.2, f.3), f.4, f.5))
            .collect();
        let n = 90_000 + 10 * i;
        d += &format!(
            "#{n}=CLOSED_SHELL('',({}));\n#{}=MANIFOLD_SOLID_BREP('part{i}',#{n});\n",
            fs.join(","),
            n + 1
        );
    }
    d + "ENDSEC;\n"
}

/// 保持径の手がかりのある品（機構部品）では、穴の無い別の同軸の立体（キネマティックマウントのつまみ・素子の見本）を
/// ガラスにしない。手がかりが無ければ今までどおりガラスと枠に分ける。見本は枠の中にあるので、長さ・穴は枠のまま
#[test]
fn hold_hint_does_not_read_a_knob_as_glass() {
    let step = solids(&[
        // 枠: 外径 30、長さ 10、素子（25.4）の入る穴 25.5
        &[
            (0.0, 0.0, 0.0, 10.0, 15.0, false),
            (0.0, 0.0, 0.0, 10.0, 12.75, true),
        ],
        // 穴に入った素子の見本（穴の無い径 25.4 の円柱、z 2〜5）
        &[(0.0, 0.0, 2.0, 5.0, 12.7, false)],
    ]);
    let plain = lensbench_catalog::step::read_step(&step, None).unwrap();
    assert!(!plain.mech, "{plain:?}");
    assert_eq!(plain.diameter, json!(25.4), "{plain:?}");
    let s = lensbench_catalog::step::read_step(&step, Some(25.4)).unwrap();
    assert!(s.mech, "{s:?}");
    let f = s.frame.unwrap();
    assert_eq!(f.holds.unwrap().diameter, 25.5, "{f:?}");
    assert_eq!(f.length, 10.0, "{f:?}");
    assert_eq!(f.outer_diameter, 30.0, "{f:?}");
    assert_eq!(
        f.bores
            .iter()
            .map(|b| [b.z0, b.z1, b.diameter])
            .collect::<Vec<_>>(),
        [[0.0, 10.0, 25.5]]
    );
    // 品の保持径を手がかりにしても同じ（アプリが同じ光軸に置く）
    assert_eq!(
        lensbench_catalog::step::read_step(&step, Some(25.5))
            .unwrap()
            .frame
            .unwrap(),
        f
    );
}

/// 手がかりのある保持径の選び方: ふつうに選んだ穴が合えばそれ、合わなければ合う穴のうち手がかりに近いもの
#[test]
fn pick_hold_near_prefers_the_fitting_bore() {
    use lensbench_catalog::step::geom::measure::pick_hold_near;
    let b = |z0: f64, z1: f64, diameter: f64| lensbench_project::BoreSpec { z0, z1, diameter };
    // 最も長い穴（62）と座（28.5、となりの 25.4 が肩）は素子径 25 に合わないので、合う 25.4 の穴
    let r = pick_hold_near(
        &[b(0.0, 30.0, 62.0), b(30.0, 34.0, 25.4), b(34.0, 36.0, 28.5)],
        25.0,
    );
    assert_eq!((r.0.as_str(), r.1), ("", 25.4));
    // ふつうに選んだ SM1 のねじは素子径 25.4 に合うのでそのまま
    let sm1 = 1.035 * 25.4;
    let r = pick_hold_near(&[b(0.0, 3.0, sm1), b(3.0, 20.0, 30.0)], 25.4);
    assert_eq!((r.0.as_str(), r.1), ("SM1", 25.4));
    // 合う穴が無ければ、ふつうに選んだ穴
    let r = pick_hold_near(&[b(0.0, 10.0, 40.0)], 12.7);
    assert_eq!((r.0.as_str(), r.1), ("", 40.0));
    // Polaris の Ø1/2" の並び（10.0 → 14.5 → 13.5）: ふつうに選ぶ 14.5（接着の溝の区間が 1 mm を超える）より、素子 12.7 が
    // 収まる細い 13.5。溝が短く除かれる並び（B05G）と同じになる
    let r = pick_hold_near(
        &[
            b(0.0, 15.7, 10.0),
            b(15.7, 16.75, 14.5),
            b(16.75, 26.0, 13.5),
        ],
        12.7,
    );
    assert_eq!((r.0.as_str(), r.1), ("", 13.5));
    let r = pick_hold_near(
        &[
            b(0.0, 9.29, 10.0),
            b(9.29, 10.08, 14.5),
            b(10.08, 20.0, 13.5),
        ],
        12.7,
    );
    assert_eq!((r.0.as_str(), r.1), ("", 13.5));
}

/// 手がかりの軸の候補の順は、円柱を読む順によらない。軸からの距離が近い同士（a≈b・b≈c）でも遠い組（a<c）がある
/// 3 つで、近さの幅の中を「等しい」とする比べ方は巡回し、並べた結果が入力の順で変わっていた
#[test]
fn hold_candidates_do_not_depend_on_the_reading_order() {
    use lensbench_catalog::step::geom::measure::hold_candidates;
    let z = [0.0, 0.0, 1.0];
    let at = |deg: f64, rho: f64, d: f64| {
        let t = deg.to_radians();
        ([rho * t.cos(), rho * t.sin(), 1.0], z, d, rho)
    };
    let ds = |v: Vec<(usize, lensbench_catalog::step::geom::measure::HoldCandidate)>| {
        v.iter().map(|x| (x.0, x.1 .2)).collect::<Vec<_>>()
    };
    // 最大の円の半径 30（近さの幅 0.03 mm）、手がかり 12.7。差が幅の中でつながる 3 つは 1 つの組で、径が手がかりに近い順
    let a = at(0.0, 5.00, 13.0);
    let b = at(120.0, 5.02, 12.9);
    let c = at(240.0, 5.04, 12.8);
    let want = hold_candidates(vec![a, b, c], z, 30.0, 12.7);
    for p in [[a, c, b], [b, a, c], [b, c, a], [c, a, b], [c, b, a]] {
        assert_eq!(hold_candidates(p.to_vec(), z, 30.0, 12.7), want);
    }
    assert_eq!(ds(want), [(0, 12.8), (0, 12.9), (0, 13.0)]);
    // 固定の幅の区間の境（0.03 × 167.5 = 5.025）をまたぐごく近い 2 つも同じ組。幅を超えて離れた候補は軸に近い順
    let p = at(0.0, 5.0249, 13.0);
    let q = at(90.0, 5.0251, 12.8);
    let r = at(180.0, 5.2, 12.7);
    assert_eq!(
        ds(hold_candidates(vec![r, p, q], z, 30.0, 12.7)),
        [(0, 12.8), (0, 13.0), (1, 12.7)]
    );
    // 同じ軸（中心が軸の向きにだけずれる）の 2 つは、入力の順によらず同じ 1 つを残す
    let p = ([1.0, 0.0, 0.0], z, 12.8, 1.0);
    let q = ([1.0, 0.0, 5.0], z, 12.8, 1.0);
    let one = hold_candidates(vec![p, q], z, 30.0, 12.7);
    assert_eq!(one, hold_candidates(vec![q, p], z, 30.0, 12.7));
    assert_eq!(one, vec![(0, p)]);
}

/// 同じ距離・同じ径の合う穴が複数あるとき: 同じ形（フィルタホイールの穴）なら測り直し、形が違えば（どちらを選ぶかが
/// 座標の順だけで決まるので）光軸を変えない
#[test]
fn hold_hint_needs_the_tied_bores_to_agree() {
    let frame = |extra: (f64, f64, f64, f64, f64, bool), hold: Option<f64>| {
        let part = solid(&[
            (0.0, 0.0, 0.0, 10.0, 30.0, false),
            (0.0, 0.0, 0.0, 10.0, 20.0, true),
            (5.0, 0.0, 2.0, 8.0, 12.75, true),
            extra,
        ]);
        lensbench_catalog::step::read_step(&part, hold)
            .unwrap()
            .frame
            .unwrap()
    };
    let same = (-5.0, 0.0, 2.0, 8.0, 12.75, true);
    let f = frame(same, Some(25.4));
    assert_eq!(f.holds.unwrap().diameter, 25.5, "{f:?}");
    // 径 25.3 も手がかりとの差は 0.1 で同じ
    let other = (-5.0, 0.0, 2.0, 8.0, 12.65, true);
    assert_eq!(frame(other, Some(25.4)), frame(other, None));
    let part = solid(&[
        (0.0, 0.0, 0.0, 10.0, 30.0, false),
        (0.0, 0.0, 0.0, 10.0, 20.0, true),
        (5.0, 0.0, 2.0, 8.0, 12.75, true),
        other,
    ]);
    let m = lensbench_catalog::step::read_step(&part, Some(25.4)).unwrap();
    assert!(
        m.note.contains("lie on several axes with different shapes"),
        "{}",
        m.note
    );
}

/// x 軸の円柱の面（中心 (y, z)、x の範囲 `x`）を 1 つ書く。`#3`・`#4` は向き (1,0,0)・(0,0,1)。返すのは面の番号
fn cyl_face_x(
    d: &mut String,
    id: &mut u32,
    c: (f64, f64),
    x: (f64, f64),
    r: f64,
    inward: bool,
) -> String {
    let n = *id;
    let (y, z) = c;
    *d += &format!(
        "#{a}=CARTESIAN_POINT('',({x0},{y},{z}));\n#{b}=AXIS2_PLACEMENT_3D('',#{a},#3,#4);\n\
#{c}=CARTESIAN_POINT('',({x1},{y},{z}));\n#{e}=AXIS2_PLACEMENT_3D('',#{c},#3,#4);\n\
#{f}=CIRCLE('',#{b},{r});\n#{g}=CIRCLE('',#{e},{r});\n#{h}=CYLINDRICAL_SURFACE('',#{b},{r});\n\
#{q0}=CARTESIAN_POINT('',({x0},{y},{zr}));\n#{v0}=VERTEX_POINT('',#{q0});\n#{e0}=EDGE_CURVE('',#{v0},#{v0},#{f},.T.);\n\
#{q1}=CARTESIAN_POINT('',({x1},{y},{zr}));\n#{v1}=VERTEX_POINT('',#{q1});\n#{e1}=EDGE_CURVE('',#{v1},#{v1},#{g},.T.);\n\
#{i}=ADVANCED_FACE('',(#{e0},#{e1}),#{h},.{o}.);\n",
        x0 = x.0,
        x1 = x.1,
        zr = z + r,
        a = n,
        b = n + 1,
        c = n + 2,
        e = n + 3,
        f = n + 4,
        g = n + 5,
        h = n + 6,
        q0 = n + 10,
        v0 = n + 11,
        e0 = n + 12,
        q1 = n + 13,
        v1 = n + 14,
        e1 = n + 15,
        i = n + 16,
        o = if inward { "F" } else { "T" },
    );
    *id += 40;
    format!("#{}", n + 16)
}

/// ポストの上のレンズホルダー（OptoSigma の LHF-10S の形）: 最大の円はポスト（z 軸）で、素子の穴はそれに直交する
/// x 軸にある。平行な穴に合うものが無ければ、ポストの軸に直交しその軸の近くを通る合う穴を光軸にする
#[test]
fn hold_hint_takes_the_bore_across_a_post() {
    let part = |y: f64| post_holder(y);
    let d = part(0.0);
    let m = |hold: Option<f64>| lensbench_catalog::step::read_step(&d, hold).unwrap();
    // 手がかりが無ければポストを光軸に読み、機構部品にならない
    assert!(!m(None).mech, "{:?}", m(None));
    let s = m(Some(10.0));
    assert!(s.mech, "{s:?}");
    assert!(
        s.note.contains("perpendicular to the largest circle"),
        "{}",
        s.note
    );
    let f = s.frame.unwrap();
    assert_eq!(f.holds.unwrap().diameter, 10.0, "{f:?}");
    assert_eq!(
        f.bores
            .iter()
            .map(|b| (b.z1 - b.z0, b.diameter))
            .collect::<Vec<_>>(),
        [(2.0, 7.0), (10.0, 10.0)]
    );
    assert_eq!(f.length, 12.0);
    // ほかの合う手がかり（10.5）でも同じ（アプリが品の保持径で測り直しても同じ光軸に置く）
    assert_eq!(m(Some(10.5)).frame, Some(f));
    // ポストの軸から最大の円の半径より離れた所を通る直交する穴は使わない
    assert!(
        !lensbench_catalog::step::read_step(&part(40.0), Some(10.0))
            .unwrap()
            .mech
    );
}

/// ポスト（Ø12、z −45〜10）と、高さ 15・ポストの軸から y だけ離れた x 軸の素子の穴（x 0〜2 は開口 Ø7、x 2〜12 は保持 Ø10）
fn post_holder(y: f64) -> String {
    post_part(&[(y, 15.0, 0.0, 2.0, 3.5), (y, 15.0, 2.0, 12.0, 5.0)])
}

/// ポスト（Ø12、z −45〜10）と、x 軸の内壁の円柱 (y, z, x0, x1, 半径) の立体
fn post_part(holes: &[(f64, f64, f64, f64, f64)]) -> String {
    let mut d = String::from(
        "ISO-10303-21;\nDATA;\n#1=DIRECTION('',(0.,0.,1.));\n#2=DIRECTION('',(1.,0.,0.));\n\
#3=DIRECTION('',(1.,0.,0.));\n#4=DIRECTION('',(0.,0.,1.));\n",
    );
    let mut id = 100;
    let mut fs = vec![cyl_face(
        &mut d,
        &mut id,
        (0.0, 0.0),
        (-45.0, 10.0),
        6.0,
        false,
    )];
    for h in holes {
        fs.push(cyl_face_x(
            &mut d,
            &mut id,
            (h.0, h.1),
            (h.2, h.3),
            h.4,
            true,
        ));
    }
    d += &format!(
        "#900=CLOSED_SHELL('',({}));\n#901=MANIFOLD_SOLID_BREP('part',#900);\nENDSEC;\n",
        fs.join(",")
    );
    d
}

/// 直交する軸の向きは、座（開口の段）が前に来る向き（STEP の座標の向きによらない）。ポストに沿って高さの違う、形の
/// 違う 2 つの合う穴は別の軸として比べ、光軸を決めず注意を出す。最大の円の軸で機構部品に読める品は直交の穴を使わない
#[test]
fn hold_hint_across_a_post_orients_and_compares_axes() {
    let read = |d: &str| lensbench_catalog::step::read_step(d, Some(10.0)).unwrap();
    let f = read(&post_holder(0.0)).frame;
    // 開口を x 10〜12 に置いた形でも、座は段（2）
    let rev = read(&post_part(&[
        (0.0, 15.0, 0.0, 10.0, 5.0),
        (0.0, 15.0, 10.0, 12.0, 3.5),
    ]));
    assert!(rev.mech, "{rev:?}");
    assert_eq!(rev.frame, f);
    // 最大の円の軸に穴があり機構部品に読める品（ケージキューブ: 外形 Ø30 の軸に Ø23 の穴、横に Ø25.6 のポート）は、
    // 合う穴が平行に無くても直交するポートを光軸にしない
    let cube = {
        let mut d = String::from(
            "ISO-10303-21;\nDATA;\n#1=DIRECTION('',(0.,0.,1.));\n#2=DIRECTION('',(1.,0.,0.));\n\
#3=DIRECTION('',(1.,0.,0.));\n#4=DIRECTION('',(0.,0.,1.));\n",
        );
        let mut id = 100;
        let fs = [
            cyl_face(&mut d, &mut id, (0.0, 0.0), (-15.0, 15.0), 15.0, false),
            cyl_face(&mut d, &mut id, (0.0, 0.0), (-15.0, 15.0), 11.5, true),
            cyl_face_x(&mut d, &mut id, (0.0, 0.0), (11.5, 15.0), 12.8, true),
        ];
        d += &format!(
            "#900=CLOSED_SHELL('',({}));\n#901=MANIFOLD_SOLID_BREP('part',#900);\nENDSEC;\n",
            fs.join(",")
        );
        d
    };
    let plain = lensbench_catalog::step::read_step(&cube, None).unwrap();
    assert!(plain.mech, "{plain:?}");
    let hinted = lensbench_catalog::step::read_step(&cube, Some(25.4)).unwrap();
    assert_eq!(hinted.frame, plain.frame);
    assert!(!hinted.note.contains("perpendicular"), "{}", hinted.note);
    // 高さ 15 と 25 に、形の違う合う穴
    let two = read(&post_part(&[
        (0.0, 15.0, 0.0, 2.0, 3.5),
        (0.0, 15.0, 2.0, 12.0, 5.0),
        (0.0, 25.0, 0.0, 8.0, 5.0),
    ]));
    assert!(
        two.note
            .contains("lie on several axes with different shapes"),
        "{}",
        two.note
    );
}

/// 内ねじを螺旋の曲面で描いた板（Thorlabs の CP38T の形）: 光軸をふさぐ面が無く、両端の面に同じ径の円があり、頂点の
/// 最小の距離がメスねじ（SM1）の内径なら、そのねじの穴とする。そのねじにねじ込む付属の輪は止め輪
#[test]
fn threaded_bore_drawn_without_a_cylinder() {
    let mut d = String::from(
        "ISO-10303-21;\nDATA;\n#1=DIRECTION('',(0.,0.,1.));\n#2=DIRECTION('',(1.,0.,0.));\n",
    );
    let mut id = 100;
    // 板: 外径 51.689（SM2 のオス）、厚さ 8.89
    let outer = cyl_face(&mut d, &mut id, (0.0, 0.0), (0.0, 8.89), 25.8445, false);
    // 内ねじの面（円柱でない面）: 両端の縁の円 Ø26.111 と、山の頂の頂点（光軸から 12.8016）
    d += "#50=CARTESIAN_POINT('',(0.,0.,0.));\n#51=AXIS2_PLACEMENT_3D('',#50,#1,#2);\n\
#52=CARTESIAN_POINT('',(0.,0.,8.89));\n#53=AXIS2_PLACEMENT_3D('',#52,#1,#2);\n\
#54=CIRCLE('',#51,13.0556);\n#55=CIRCLE('',#53,13.0556);\n\
#56=CARTESIAN_POINT('',(13.0556,0.,0.));\n#57=VERTEX_POINT('',#56);\n#58=EDGE_CURVE('',#57,#57,#54,.T.);\n\
#59=CARTESIAN_POINT('',(13.0556,0.,8.89));\n#60=VERTEX_POINT('',#59);\n#61=EDGE_CURVE('',#60,#60,#55,.T.);\n\
#62=CARTESIAN_POINT('',(0.,12.8016,4.));\n#63=VERTEX_POINT('',#62);\n\
#64=PLANE('',#51);\n#65=ADVANCED_FACE('',(#58,#61,#63),#64,.T.);\n";
    d +=
        &format!("#900=CLOSED_SHELL('',({outer},#65));\n#901=MANIFOLD_SOLID_BREP('plate',#900);\n");
    // 付属の止め輪（SM1RR の形: 外径 26.289、内径 22.9108、板の奥の端の 2.032）
    let ro = cyl_face(&mut d, &mut id, (0.0, 0.0), (6.858, 8.89), 13.1445, false);
    let ri = cyl_face(&mut d, &mut id, (0.0, 0.0), (6.858, 8.89), 11.4554, true);
    d += &format!(
        "#910=CLOSED_SHELL('',({ro},{ri}));\n#911=MANIFOLD_SOLID_BREP('ring',#910);\nENDSEC;\n"
    );
    for hold in [None, Some(25.4)] {
        let s = lensbench_catalog::step::read_step(&d, hold).unwrap();
        assert!(s.mech, "{s:?}");
        let f = s.frame.clone().unwrap();
        assert_eq!(f.thread, "SM1", "{f:?}");
        assert_eq!(f.holds.unwrap().diameter, 25.4);
        assert_eq!(
            f.bores
                .iter()
                .map(|b| (b.z0, b.z1, b.diameter))
                .collect::<Vec<_>>(),
            [(0.0, 8.89, 25.6032)]
        );
        assert_eq!(s.retaining_rings.len(), 1, "{s:?}");
        assert_eq!(s.retaining_rings[0].inner_diameter, 22.9108);
    }
}

/// 縁の辺の並び（FACE_OUTER_BOUND → EDGE_LOOP → ORIENTED_EDGE）で面を書く。`edges` は (辺の番号, たどる向きが辺の向きか)。
/// 返すのは面の番号
fn bounded_face(d: &mut String, id: &mut u32, edges: &[(u32, bool)], surface: u32) -> String {
    let n = *id;
    let oes: Vec<String> = edges
        .iter()
        .enumerate()
        .map(|(i, (e, fwd))| {
            *d += &format!(
                "#{}=ORIENTED_EDGE('',*,*,#{e},.{}.);\n",
                n + i as u32,
                if *fwd { "T" } else { "F" }
            );
            format!("#{}", n + i as u32)
        })
        .collect();
    let m = n + edges.len() as u32;
    *d += &format!(
        "#{m}=EDGE_LOOP('',({}));\n#{}=FACE_OUTER_BOUND('',#{m},.T.);\n#{}=ADVANCED_FACE('',(#{}),#{surface},.T.);\n",
        oes.join(","),
        m + 1,
        m + 2,
        m + 1
    );
    *id += 20;
    format!("#{}", m + 2)
}

/// B スプラインで描いた円柱の帯（中心 (x, y)、z の範囲、半径）。縁は両端の円と継ぎ目の線で、外向きの法線が軸を向く
/// （`inward`）かは縁をたどる向きだけで書く（面の形の向きは見ない）
fn spline_band(
    d: &mut String,
    id: &mut u32,
    c: (f64, f64),
    z: (f64, f64),
    r: f64,
    inward: bool,
) -> String {
    let n = *id;
    let (x, y) = c;
    *d += &format!(
        "#{a}=CARTESIAN_POINT('',({x},{y},{z0}));\n#{b}=AXIS2_PLACEMENT_3D('',#{a},#1,#2);\n\
#{c}=CARTESIAN_POINT('',({x},{y},{z1}));\n#{e}=AXIS2_PLACEMENT_3D('',#{c},#1,#2);\n\
#{f}=CIRCLE('',#{b},{r});\n#{g}=CIRCLE('',#{e},{r});\n\
#{p0}=CARTESIAN_POINT('',({xr},{y},{z0}));\n#{v0}=VERTEX_POINT('',#{p0});\n\
#{p1}=CARTESIAN_POINT('',({xr},{y},{z1}));\n#{v1}=VERTEX_POINT('',#{p1});\n\
#{e0}=EDGE_CURVE('',#{v0},#{v0},#{f},.T.);\n#{e1}=EDGE_CURVE('',#{v1},#{v1},#{g},.T.);\n\
#{lv}=VECTOR('',#1,1.);\n#{ln}=LINE('',#{p0},#{lv});\n#{es}=EDGE_CURVE('',#{v0},#{v1},#{ln},.T.);\n\
#{s}=B_SPLINE_SURFACE_WITH_KNOTS('',1,1,((#{p0},#{p1}),(#{p0},#{p1})),.UNSPECIFIED.,.F.,.F.,.F.,(2,2),(2,2),(0.,1.),(0.,1.),.UNSPECIFIED.);\n",
        z0 = z.0,
        z1 = z.1,
        xr = x + r,
        a = n,
        b = n + 1,
        c = n + 2,
        e = n + 3,
        f = n + 4,
        g = n + 5,
        p0 = n + 6,
        v0 = n + 7,
        p1 = n + 8,
        v1 = n + 9,
        e0 = n + 10,
        e1 = n + 11,
        lv = n + 12,
        ln = n + 13,
        es = n + 14,
        s = n + 15,
    );
    *id += 20;
    // 外向きの法線が軸から離れる帯は、下の円を軸の周りに正の向きにたどる（面は縁の左）
    bounded_face(
        d,
        id,
        &[
            (n + 10, !inward),
            (n + 14, true),
            (n + 11, inward),
            (n + 14, false),
        ],
        n + 15,
    )
}

/// 面を全部 B スプラインにし、組立の部品を 1 つの面のモデル（SHELL_BASED_SURFACE_MODEL）の閉じた殻として書き出した
/// STEP: 殻ごとに部品とし、縁の円で円柱を読む（内壁か外壁かは縁をたどる向き）
#[test]
fn spline_cylinders_in_a_shell_model() {
    let mut d = String::from(
        "ISO-10303-21;\nDATA;\n#1=DIRECTION('',(0.,0.,1.));\n#2=DIRECTION('',(1.,0.,0.));\n",
    );
    let mut id = 100;
    // 枠: 外径 30・長さ 10、z 0〜2 は開口 Ø22、z 2〜10 は素子（25.4）の入る Ø25.5
    let frame = [
        spline_band(&mut d, &mut id, (0.0, 0.0), (0.0, 10.0), 15.0, false),
        spline_band(&mut d, &mut id, (0.0, 0.0), (0.0, 2.0), 11.0, true),
        spline_band(&mut d, &mut id, (0.0, 0.0), (2.0, 10.0), 12.75, true),
    ];
    // 離れた所の別の部品（ねじ）
    let screw = [spline_band(
        &mut d,
        &mut id,
        (40.0, 0.0),
        (0.0, 6.0),
        1.5,
        false,
    )];
    d += &format!(
        "#900=CLOSED_SHELL('',({}));\n#901=CLOSED_SHELL('',({}));\n#902=SHELL_BASED_SURFACE_MODEL('',(#900,#901));\nENDSEC;\n",
        frame.join(","),
        screw.join(",")
    );
    let s = lensbench_catalog::step::read_step(&d, Some(25.4)).unwrap();
    assert!(s.mech, "{s:?}");
    assert!(s.note.starts_with("measured 2 solids"), "{}", s.note);
    let f = s.frame.unwrap();
    assert_eq!(f.outer_diameter, 30.0, "{f:?}");
    assert_eq!(f.length, 10.0, "{f:?}");
    assert_eq!(
        f.bores
            .iter()
            .map(|b| (b.z0, b.z1, b.diameter))
            .collect::<Vec<_>>(),
        [(0.0, 2.0, 22.0), (2.0, 10.0, 25.5)]
    );
    assert_eq!(f.holds.unwrap().diameter, 25.5);
}

/// 円柱の面と B スプラインの面を混ぜて書き出した STEP: 保持径の手がかりがあれば、B スプラインで描いた前の縁と素子の穴も
/// 枠の穴に読む（後ろの止め輪だけを円柱に読むと、前の縁のケラレを落とす）。手がかりが無ければ円柱の面だけを読む
#[test]
fn spline_lip_next_to_cylinder_faces() {
    let mut d = String::from(
        "ISO-10303-21;\nDATA;\n#1=DIRECTION('',(0.,0.,1.));\n#2=DIRECTION('',(1.,0.,0.));\n",
    );
    let mut id = 100;
    let fs = [
        cyl_face(&mut d, &mut id, (0.0, 0.0), (0.0, 12.0), 26.0, false),
        spline_band(&mut d, &mut id, (0.0, 0.0), (0.0, 2.0), 13.0, true),
        spline_band(&mut d, &mut id, (0.0, 0.0), (2.0, 8.0), 15.0, true),
        cyl_face(&mut d, &mut id, (0.0, 0.0), (8.0, 12.0), 13.5, true),
    ];
    d += &format!(
        "#900=CLOSED_SHELL('',({}));\n#901=MANIFOLD_SOLID_BREP('part',#900);\nENDSEC;\n",
        fs.join(",")
    );
    let read = |hold| {
        let f = lensbench_catalog::step::read_step(&d, hold)
            .unwrap()
            .frame
            .unwrap();
        let bores: Vec<_> = f.bores.iter().map(|b| (b.z0, b.z1, b.diameter)).collect();
        (bores, f.holds.unwrap())
    };
    let (bores, holds) = read(Some(30.0));
    assert_eq!(
        bores,
        [(0.0, 2.0, 26.0), (2.0, 8.0, 30.0), (8.0, 12.0, 27.0)]
    );
    assert_eq!((holds.diameter, holds.seat_z), (30.0, 2.0));
    assert!(read(None).0.iter().all(|b| b.2 == 27.0));
}

/// 円柱の面のある STEP では、B スプラインで描いた 4 つの穴（ケージでないマウントの取り付けの穴）をロッドの穴に読まない。
/// 円柱の面の穴なら読む
#[test]
fn spline_holes_next_to_cylinder_faces_are_not_rods() {
    let spacing = |spline: bool| {
        let mut d = String::from(
            "ISO-10303-21;\nDATA;\n#1=DIRECTION('',(0.,0.,1.));\n#2=DIRECTION('',(1.,0.,0.));\n",
        );
        let mut id = 100;
        let mut fs = vec![
            cyl_face(&mut d, &mut id, (0.0, 0.0), (0.0, 12.0), 30.0, false),
            cyl_face(&mut d, &mut id, (0.0, 0.0), (0.0, 12.0), 12.75, true),
        ];
        for (x, y) in [(15.0, 15.0), (-15.0, 15.0), (-15.0, -15.0), (15.0, -15.0)] {
            fs.push(if spline {
                spline_band(&mut d, &mut id, (x, y), (0.0, 12.0), 3.0, true)
            } else {
                cyl_face(&mut d, &mut id, (x, y), (0.0, 12.0), 3.0, true)
            });
        }
        d += &format!(
            "#900=CLOSED_SHELL('',({}));\n#901=MANIFOLD_SOLID_BREP('part',#900);\nENDSEC;\n",
            fs.join(",")
        );
        lensbench_catalog::step::read_step(&d, Some(25.4))
            .unwrap()
            .frame
            .unwrap()
            .rod_spacing
    };
    assert_eq!((spacing(false), spacing(true)), (30.0, 0.0));
}

/// 縁に円のほかの辺（線・B スプライン）を持つ面（ねじの山の螺旋の面）は、縁の円が 1 つでも光軸をふさぐ面（ガラスの面）に
/// しない（枠とガラスが 1 つの立体と読み、機構部品にならなかった）
#[test]
fn thread_flank_is_not_a_glass_face() {
    let mut d = String::from(
        "ISO-10303-21;\nDATA;\n#1=DIRECTION('',(0.,0.,1.));\n#2=DIRECTION('',(1.,0.,0.));\n",
    );
    let mut id = 100;
    let mut fs = vec![
        cyl_face(&mut d, &mut id, (0.0, 0.0), (0.0, 10.0), 15.0, false),
        cyl_face(&mut d, &mut id, (0.0, 0.0), (0.0, 10.0), 12.75, true),
    ];
    // ねじの山の面 2 つ（z 1 と 3 の Ø24 の円と、山に沿う線を縁に持つ B スプラインの面）
    for (k, z) in [1.0, 3.0].into_iter().enumerate() {
        let n = 600 + 40 * k as u32;
        d += &format!(
            "#{a}=CARTESIAN_POINT('',(0.,0.,{z}));\n#{b}=AXIS2_PLACEMENT_3D('',#{a},#1,#2);\n#{c}=CIRCLE('',#{b},12.);\n\
#{p0}=CARTESIAN_POINT('',(12.,0.,{z}));\n#{v0}=VERTEX_POINT('',#{p0});\n\
#{p1}=CARTESIAN_POINT('',(12.,0.,{z1}));\n#{v1}=VERTEX_POINT('',#{p1});\n\
#{ec}=EDGE_CURVE('',#{v0},#{v0},#{c},.T.);\n#{lv}=VECTOR('',#1,1.);\n#{ln}=LINE('',#{p0},#{lv});\n\
#{el}=EDGE_CURVE('',#{v0},#{v1},#{ln},.T.);\n\
#{s}=B_SPLINE_SURFACE_WITH_KNOTS('',1,1,((#{p0},#{p1}),(#{p0},#{p1})),.UNSPECIFIED.,.F.,.F.,.F.,(2,2),(2,2),(0.,1.),(0.,1.),.UNSPECIFIED.);\n",
            z1 = z + 1.0,
            a = n,
            b = n + 1,
            c = n + 2,
            p0 = n + 3,
            v0 = n + 4,
            p1 = n + 5,
            v1 = n + 6,
            ec = n + 7,
            lv = n + 8,
            ln = n + 9,
            el = n + 10,
            s = n + 11,
        );
        let mut fid = n + 20;
        fs.push(bounded_face(
            &mut d,
            &mut fid,
            &[(n + 7, true), (n + 10, true)],
            n + 11,
        ));
    }
    d += &format!(
        "#900=CLOSED_SHELL('',({}));\n#901=MANIFOLD_SOLID_BREP('part',#900);\nENDSEC;\n",
        fs.join(",")
    );
    for hold in [None, Some(25.4)] {
        let s = lensbench_catalog::step::read_step(&d, hold).unwrap();
        assert!(s.mech && !s.merged, "{s:?}");
        assert_eq!(s.frame.unwrap().holds.unwrap().diameter, 25.5);
    }
}

/// キネマティックマウントで最大の円が別の部品（調整ねじのつまみ）のとき: その円の中に合う穴が無ければ、円の外の
/// 平行な合う穴を光軸にする
#[test]
fn hold_hint_takes_a_bore_away_from_the_largest_circle() {
    let step = solids(&[
        // 前の板: 素子（12.7）の入る Ø13.9 と、奥の縁 Ø10.9（つまみの軸から 30 mm）
        &[
            (30.0, 0.0, 0.0, 5.0, 6.95, true),
            (30.0, 0.0, 5.0, 20.0, 5.45, true),
        ],
        // 調整ねじのつまみ: 外径 16（最大の円）、ねじの穴 Ø11
        &[
            (0.0, 0.0, -5.0, 20.0, 8.0, false),
            (0.0, 0.0, -5.0, 20.0, 5.5, true),
        ],
    ]);
    let plain = lensbench_catalog::step::read_step(&step, None).unwrap();
    assert_eq!(plain.frame.unwrap().bores[0].diameter, 11.0);
    let s = lensbench_catalog::step::read_step(&step, Some(12.7)).unwrap();
    assert!(s.mech, "{s:?}");
    assert!(
        s.note.contains("away from the largest circle"),
        "{}",
        s.note
    );
    let f = s.frame.unwrap();
    assert_eq!(f.holds.unwrap().diameter, 13.9, "{f:?}");
    assert_eq!(
        f.bores.iter().map(|b| b.diameter).collect::<Vec<_>>(),
        [13.9, 10.9]
    );
    // 品の保持径を手がかりにしても同じ
    assert_eq!(
        lensbench_catalog::step::read_step(&step, Some(13.9))
            .unwrap()
            .frame
            .unwrap(),
        f
    );
}

/// 大きいミラーのマウント: 座ぐり Ø203.2 は素子（200）より 2.6 mm を超えて太いので合う穴に数えないが、光軸はその軸。
/// 素子径と同じ Ø200 の弧（40°）の切り欠きの軸（最大の円の中にも外にもある）は光軸にしない
#[test]
fn hold_hint_does_not_take_a_notch_over_a_wide_bore() {
    let mut d = String::from(
        "ISO-10303-21;\nDATA;\n#1=DIRECTION('',(0.,0.,1.));\n#2=DIRECTION('',(1.,0.,0.));\n",
    );
    let mut id = 100;
    let mut fs = vec![
        cyl_face(&mut d, &mut id, (0.0, 0.0), (0.0, 40.0), 140.0, false),
        cyl_face(&mut d, &mut id, (0.0, 0.0), (0.0, 34.0), 101.6, true),
        cyl_face(&mut d, &mut id, (0.0, 0.0), (34.0, 40.0), 95.6, true),
    ];
    for (c, z) in [((79.0, 0.0), 0.0), ((-250.0, 0.0), 5.0)] {
        let span = Some((0.0, 40f64.to_radians()));
        fs.push(arc_face(&mut d, &mut id, c, (z, 30.0), 100.0, true, span));
    }
    d += &format!(
        "#90000=CLOSED_SHELL('',({}));\n#90001=MANIFOLD_SOLID_BREP('part',#90000);\nENDSEC;\n",
        fs.join(",")
    );
    let f = lensbench_catalog::step::read_step(&d, Some(200.0)).unwrap();
    let bores: Vec<f64> = (f.frame.unwrap().bores.iter().map(|b| b.diameter)).collect();
    assert_eq!(bores, [203.2, 191.2]);
    let p = lensbench_catalog::step::step_shell_poses(&d, Some(200.0)).unwrap();
    let m = p[0].1;
    assert!(m[0][3].hypot(m[1][3]) < 1e-9, "{m:?}");
}

/// ポストの軸に素子よりずっと細い穴（ポストのねじ穴）があって機構部品に読めても、直交する合う穴を光軸にする
#[test]
fn hold_hint_crosses_a_post_with_a_thin_bore() {
    let mut d = String::from(
        "ISO-10303-21;\nDATA;\n#1=DIRECTION('',(0.,0.,1.));\n#2=DIRECTION('',(1.,0.,0.));\n\
#3=DIRECTION('',(1.,0.,0.));\n#4=DIRECTION('',(0.,0.,1.));\n",
    );
    let mut id = 100;
    let fs = [
        cyl_face(&mut d, &mut id, (0.0, 0.0), (-45.0, 10.0), 6.0, false),
        cyl_face(&mut d, &mut id, (0.0, 0.0), (-45.0, -35.0), 2.0, true),
        cyl_face_x(&mut d, &mut id, (0.0, 15.0), (0.0, 2.0), 3.5, true),
        cyl_face_x(&mut d, &mut id, (0.0, 15.0), (2.0, 12.0), 5.0, true),
    ];
    d += &format!(
        "#900=CLOSED_SHELL('',({}));\n#901=MANIFOLD_SOLID_BREP('part',#900);\nENDSEC;\n",
        fs.join(",")
    );
    assert!(lensbench_catalog::step::read_step(&d, None).unwrap().mech);
    let s = lensbench_catalog::step::read_step(&d, Some(10.0)).unwrap();
    assert!(
        s.note.contains("perpendicular to the largest circle"),
        "{}",
        s.note
    );
    assert_eq!(s.frame.unwrap().holds.unwrap().diameter, 10.0);
}

/// 内ねじを円柱で描かない STEP（枠の穴は素子より太く、素子を挟む止め輪の外径がねじの谷の径）: 保持径の手がかりに合う
/// 穴がどの軸にも無ければ、止め輪の外側の面を素子の穴に読む（外径がねじの谷の径なら、そのねじ）。手がかりなしは今までどおり枠の穴
#[test]
fn hold_hint_reads_a_retaining_ring_outer_surface() {
    let step = solids(&[
        // 枠: 外径 40、長さ 10、穴 30（素子 25.4 より 4.6 太い）
        &[
            (0.0, 0.0, 0.0, 10.0, 20.0, false),
            (0.0, 0.0, 0.0, 10.0, 15.0, true),
        ],
        // 止め輪 2 つ: 外径 25.6、内径 22（z 1〜2 と 6〜7）
        &[
            (0.0, 0.0, 1.0, 2.0, 12.8, false),
            (0.0, 0.0, 1.0, 2.0, 11.0, true),
        ],
        &[
            (0.0, 0.0, 6.0, 7.0, 12.8, false),
            (0.0, 0.0, 6.0, 7.0, 11.0, true),
        ],
    ]);
    let plain = lensbench_catalog::step::read_step(&step, None).unwrap();
    assert_eq!(plain.frame.unwrap().bores[0].diameter, 30.0);
    let s = lensbench_catalog::step::read_step(&step, Some(25.4)).unwrap();
    assert!(s.mech, "{s:?}");
    assert!(
        s.note.contains("outer surface of retaining rings"),
        "{}",
        s.note
    );
    // 止め輪は枠に入れず、外径を穴として読む
    assert_eq!(s.retaining_rings.len(), 2, "{:?}", s.retaining_rings);
    let f = s.frame.unwrap();
    // 止め輪の外径 25.6 は SM1 のねじの谷の径なので SM1 の素子径、座は前の止め輪の裏
    assert_eq!(f.thread, "SM1");
    let hd = f.holds.unwrap();
    assert_eq!((hd.diameter, hd.seat_z), (25.4, 2.0), "{f:?}");
    assert_eq!(
        f.bores
            .iter()
            .map(|b| (b.z0, b.z1, b.diameter))
            .collect::<Vec<_>>(),
        [
            (0.0, 1.0, 30.0),
            (1.0, 2.0, 25.6),
            (2.0, 6.0, 30.0),
            (6.0, 7.0, 25.6),
            (7.0, 10.0, 30.0)
        ]
    );
}

/// 素子の外周を凸部で受ける座ぐり（座ぐりは素子より 3.2 mm 太く、内壁から出た 2 か所の円柱の凸部の内側の端が素子径）:
/// 手がかりに合う穴がどの軸にも無ければ、凸部の内側の端の径を穴に読む
#[test]
fn hold_hint_reads_bumps_locating_the_element() {
    let (a, b) = (0.6f64, 2.5f64);
    let step = solids(&[&[
        // 外径 70、座ぐり 54（z 0〜9）、縁 47（z 9〜11）
        (0.0, 0.0, 0.0, 11.0, 35.0, false),
        (0.0, 0.0, 0.0, 9.0, 27.0, true),
        (0.0, 0.0, 9.0, 11.0, 23.5, true),
        // 凸部: 半径 2 の円柱を軸から 27.4 に 2 か所（内側の端の径 50.8）
        (27.4 * a.cos(), 27.4 * a.sin(), 0.0, 9.0, 2.0, false),
        (27.4 * b.cos(), 27.4 * b.sin(), 0.0, 9.0, 2.0, false),
    ]]);
    let plain = lensbench_catalog::step::read_step(&step, None).unwrap();
    assert_eq!(plain.frame.unwrap().bores[0].diameter, 54.0);
    let s = lensbench_catalog::step::read_step(&step, Some(50.8)).unwrap();
    assert!(s.note.contains("bumps locating the edge"), "{}", s.note);
    let f = s.frame.unwrap();
    assert_eq!(f.holds.unwrap().diameter, 50.8, "{f:?}");
    assert_eq!(
        f.bores.iter().map(|b| b.diameter).collect::<Vec<_>>(),
        [50.8, 47.0]
    );
}

/// 枠の後ろの、本体の穴の外にある短い輪（キネマティックマウントの後ろの板の、素子の座ぐり。板は角で、光軸と同じ軸の
/// 外径が無い）は止め輪でなく枠の一部: 枠の長さに入れ、手がかりがあれば座ぐりを素子の穴に読む。座ぐりを止め輪と
/// 読むと、枠の後ろへはみ出した止め輪になり、手がかりの測りで凸部を穴に読んで穴が枠を超えていた。
/// 前の穴 13（SM05 の山の径の幅）は、手がかりが無ければ SM05 のメスに読み、手がかり（6.35）が SM05 の素子径 12.7 と
/// 違えば素の穴（Edmund 72-570〜573 の図面と STEP では素の Ø13.0 の穴）
#[test]
fn plate_behind_the_body_is_not_a_retaining_ring() {
    let step = solids(&[
        // 本体: 外径 14、穴 13（SM05、z 0.5〜10）、z 0〜10.5
        &[
            (0.0, 0.0, 0.0, 10.5, 7.0, false),
            (0.0, 0.0, 0.5, 10.0, 6.5, true),
        ],
        // 後ろの板: 縁 5.35（z 15.1〜15.6）、座ぐり 7.35（z 15.6〜19.6）。外径の円柱は無い
        &[
            (0.0, 0.0, 15.1, 15.6, 2.675, true),
            (0.0, 0.0, 15.6, 19.6, 3.675, true),
        ],
    ]);
    for hint in [None, Some(6.35)] {
        let s = lensbench_catalog::step::read_step(&step, hint).unwrap();
        assert!(s.retaining_rings.is_empty(), "{:?}", s.retaining_rings);
        let f = s.frame.unwrap();
        assert_eq!(f.length, 19.6, "{f:?}");
        assert!(f.bores.iter().all(|b| b.z1 <= f.length), "{f:?}");
        let front = f.front_thread.as_ref().map(|t| t.thread.as_str());
        assert_eq!(front, hint.is_none().then_some("SM05"), "{f:?}");
        assert_eq!(
            f.bores
                .iter()
                .map(|b| (b.z0, b.z1, b.diameter))
                .collect::<Vec<_>>(),
            [(0.0, 15.1, 13.0), (15.1, 15.6, 5.35), (15.6, 19.6, 7.35)]
        );
        if hint.is_some() {
            assert_eq!(f.holds.unwrap().diameter, 7.35, "{f:?}");
        }
    }
    // ねじのままの 2 通り: 手がかりがねじの素子径（12.7）のとき、前の内壁をねじの外径（13.589）で描いたとき
    let front = |r: f64, hint: f64| {
        let step = solids(&[
            &[
                (0.0, 0.0, 0.0, 10.5, 7.0, false),
                (0.0, 0.0, 0.5, 10.0, r, true),
            ],
            &[
                (0.0, 0.0, 15.1, 15.6, 2.675, true),
                (0.0, 0.0, 15.6, 19.6, 3.675, true),
            ],
        ]);
        let f = lensbench_catalog::step::read_step(&step, Some(hint))
            .unwrap()
            .frame
            .unwrap();
        f.front_thread.map(|t| t.thread)
    };
    assert_eq!(front(6.5, 12.7).as_deref(), Some("SM05"));
    assert_eq!(front(6.7945, 6.35).as_deref(), Some("SM05"));
}

/// 後ろの板の座ぐりに後ろから素子を入れる枠（キネマティックマウントの動く板。図面で、座ぐりは板の外の面から開き、
/// 奥の縁に素子の前の面が当たる）: 手がかりがあれば座は座ぐりの前の端。座ぐりが SM05 と同じ径 13 でも、手がかりが
/// ねじの素子径 12.7 と違えば素の穴（後ろのねじにしない）。手がかりが 12.7 なら板に切ったねじ（後ろの板に SM ねじの
/// あるキネマティックマウント）のまま、座は枠の端
#[test]
fn element_goes_into_the_rear_plate_pocket_from_the_back() {
    let step = |pocket: f64| {
        solids(&[
            &[
                (0.0, 0.0, 0.0, 10.5, 7.0, false),
                (0.0, 0.0, 0.5, 10.0, 6.5, true),
            ],
            &[
                (0.0, 0.0, 15.1, 15.6, 2.675, true),
                (0.0, 0.0, 15.6, 19.6, 0.5 * pocket, true),
            ],
        ])
    };
    let seat = |pocket: f64, hint: Option<f64>| {
        let s = lensbench_catalog::step::read_step(&step(pocket), hint).unwrap();
        let f = s.frame.unwrap();
        let h = f.holds.unwrap();
        (
            h.diameter,
            h.seat_z,
            h.seat_back,
            f.back_thread.map(|t| t.thread),
            s.note,
        )
    };
    let (d, z, back, rear, note) = seat(7.35, Some(6.35));
    assert_eq!((d, z, back, rear), (7.35, 15.6, false, None));
    assert!(
        note.contains("pocket of the rear plate from the back"),
        "{note}"
    );
    assert_eq!(seat(7.35, None).1, 0.0);
    let (d, z, _, rear, _) = seat(13.0, Some(12.0));
    assert_eq!((d, z, rear), (13.0, 15.6, None));
    let (d, z, _, rear, note) = seat(13.0, Some(12.7));
    assert_eq!((d, z, rear.as_deref()), (12.7, 0.0, Some("SM05")), "{note}");
    // 座ぐりに合わない手がかり（SM05 の板に 6.35）は、ねじのまま
    let (_, z, _, rear, note) = seat(13.0, Some(6.35));
    assert_eq!((z, rear.as_deref()), (0.0, Some("SM05")), "{note}");
}

/// 前に付属の止め輪がある SM1 の枠（z 0〜8 のメスのねじ、z 8〜10 は素子より細い内径 24 の縁）: 素子は止め輪で奥の縁に
/// 押し当てるので、座は縁（z 8）で素子の後ろの面を受ける（seat_back。止め輪は素子の厚さに合わせて動く）。止め輪と縁の
/// 間にもう 1 個の止め輪があれば、素子は 2 個の間に挟むので、座は前の止め輪の裏のまま
#[test]
fn ring_retained_seat_is_the_lip_behind_the_ring() {
    let body: &[Face] = &[
        (0.0, 0.0, 0.0, 10.0, 15.24, false),
        (0.0, 0.0, 0.0, 8.0, 13.1445, true),
        (0.0, 0.0, 8.0, 10.0, 12.0, true),
    ];
    let ring = |z0: f64| {
        [
            (0.0, 0.0, z0, z0 + 2.0, 13.1, false),
            (0.0, 0.0, z0, z0 + 2.0, 11.4554, true),
        ]
    };
    let s = lensbench_catalog::step::read_step(&solids(&[body, &ring(0.0)]), None).unwrap();
    let f = s.frame.clone().expect("枠");
    assert_eq!(s.retaining_rings.len(), 1, "{s:?}");
    let h = f.holds.unwrap();
    assert_eq!(
        (h.diameter, h.seat_z, h.seat_back),
        (25.4, 8.0, true),
        "{f:?}"
    );
    assert_eq!(h.front_z(3.0), 5.0);
    assert!(
        s.note.contains("fixed lip behind the retaining ring"),
        "{}",
        s.note
    );
    let s =
        lensbench_catalog::step::read_step(&solids(&[body, &ring(0.0), &ring(5.0)]), None).unwrap();
    let h = s.frame.unwrap().holds.unwrap();
    assert_eq!((h.seat_z, h.seat_back), (2.0, false), "{h:?}");
    assert!(
        s.note.contains("face behind the retaining ring"),
        "{}",
        s.note
    );
}

type Bores = Vec<(f64, f64, f64)>;

/// 外径 40、長さ 10 の枠に、穴 `bores`（z の範囲と径）と面取り `cone`（両端の z と径）。素子の径 25.4 で測った穴と座
fn read_chamfered(bores: &[(f64, f64, f64)], cone: [(f64, f64); 2]) -> (Bores, f64) {
    let mut walls = vec![(0.0, 0.0, 0.0, 10.0, 20.0, false)];
    walls.extend(bores.iter().map(|b| (0.0, 0.0, b.0, b.1, 0.5 * b.2, true)));
    let s = solid(&walls);
    let [(z0, d0), (z1, d1)] = cone;
    let (r0, r1) = (0.5 * d0, 0.5 * d1);
    // STEP の円すいは、軸の向きに半径が増える
    let (dir, zc, rc) = if r1 > r0 { (1, z0, r0) } else { (3, z1, r1) };
    let half = ((r1 - r0).abs() / (z1 - z0)).atan();
    let extra = format!(
        "#3=DIRECTION('',(0.,0.,-1.));\n#800=CARTESIAN_POINT('',(0.,0.,{zc}));\n\
#801=AXIS2_PLACEMENT_3D('',#800,#{dir},#2);\n#802=CONICAL_SURFACE('',#801,{rc},{half});\n\
#803=CARTESIAN_POINT('',({r0},0.,{z0}));\n#804=VERTEX_POINT('',#803);\n\
#805=CARTESIAN_POINT('',({r1},0.,{z1}));\n#806=VERTEX_POINT('',#805);\n\
#807=ADVANCED_FACE('',(#804,#806),#802,.F.);\n#900=CLOSED_SHELL('',(#807,"
    );
    let s = s.replace("#900=CLOSED_SHELL('',(", &extra);
    let f = lensbench_catalog::step::read_step(&s, Some(25.4))
        .unwrap()
        .frame
        .expect("枠");
    let b: Vec<_> = f.bores.iter().map(|b| (b.z0, b.z1, b.diameter)).collect();
    (b, f.holds.unwrap().seat_z)
}

/// 縁の面取り（円すいの内壁）: 縁の細い穴を、径が素子の径より細くなる最初の z まで延ばし、座も一緒に移す。面取りが素子の穴まで
/// 続く形では、素子の径になる所。座の無い側の縁と、縁に接していない円すいも見る
#[test]
fn seat_is_where_the_chamfer_of_the_lip_starts() {
    // 外径 30、長さ 10。縁は z 0〜`lip` で径 22、その先に `cone`（z の範囲と両端の径）、素子の穴は径 25.6
    // 縁の径 22、素子の穴の径 25.6
    let read = |lip: (f64, f64), wall: (f64, f64), cone| {
        read_chamfered(&[(lip.0, lip.1, 22.0), (wall.0, wall.1, 25.6)], cone)
    };
    // 段のある縁（面取りの外の径 23 < 素子 25.4）: 面取りの始まり
    let (b, seat) = read((0.0, 2.0), (2.5, 10.0), [(2.0, 22.0), (2.5, 23.0)]);
    assert_eq!(b, [(0.0, 2.5, 22.0), (2.5, 10.0, 25.6)]);
    assert_eq!(seat, 2.5);
    // 素子の穴（25.6）まで続く面取り: 径が素子の径 25.4 になる z = 2 + 1.8·3.4/3.6
    let (b, seat) = read((0.0, 2.0), (3.8, 10.0), [(2.0, 22.0), (3.8, 25.6)]);
    assert_eq!(b, [(0.0, 3.7, 22.0), (3.7, 10.0, 25.6)]);
    assert_eq!(seat, 3.7);
    // 縁が奥にあり、素子の穴が手前の形。座は枠の端のまま（決め手が無い）で、縁の穴だけを直す
    let (b, seat) = read((8.0, 10.0), (0.0, 7.5), [(7.5, 23.0), (8.0, 22.0)]);
    assert_eq!(b, [(0.0, 7.5, 25.6), (7.5, 10.0, 22.0)]);
    assert_eq!(seat, 0.0);
    // 縁に接していない円すいは使わない
    let (b, seat) = read((0.0, 2.0), (2.0, 10.0), [(6.0, 22.0), (6.5, 23.0)]);
    assert_eq!(b, [(0.0, 2.0, 22.0), (2.0, 10.0, 25.6)]);
    assert_eq!(seat, 2.0);
    // つなぎ目の許容（0.02 mm）より小さい円すいでも、同じ円すいを繰り返し読まずに終わる
    let (b, seat) = read((0.0, 2.0), (2.01, 10.0), [(2.0, 22.0), (2.01, 22.02)]);
    assert_eq!(b, [(0.0, 2.01, 22.0), (2.01, 10.0, 25.6)]);
    assert_eq!(seat, 2.01);
}

#[test]
fn chamfer_on_the_far_side_of_the_lip_is_not_a_seat() {
    // 縁 z 4〜6（径 22）。手前に素子の穴、奥に光の逃げ（径 32）と、その側の面取り: 縁の寸法は変わらない
    let back = [(6.0, 22.0), (6.5, 23.0)];
    let (b, _) = read_chamfered(
        &[(0.0, 4.0, 25.6), (4.0, 6.0, 22.0), (6.5, 10.0, 32.0)],
        back,
    );
    assert_eq!(b, [(0.0, 4.0, 25.6), (4.0, 6.0, 22.0), (6.0, 10.0, 32.0)]);
    // z の向きが逆の枠
    let front = [(3.5, 23.0), (4.0, 22.0)];
    let (b, _) = read_chamfered(
        &[(0.0, 3.5, 32.0), (4.0, 6.0, 22.0), (6.0, 10.0, 25.6)],
        front,
    );
    assert_eq!(b[1], (4.0, 6.0, 22.0));
    // 両側が同じ太さなら、素子の入る側が決まらないので延ばさない
    let (b, _) = read_chamfered(
        &[(0.0, 4.0, 25.6), (4.0, 6.0, 22.0), (6.5, 10.0, 25.6)],
        back,
    );
    assert_eq!(b[1], (4.0, 6.0, 22.0));
    // 座（手前の細い段 z 1）が縁の手前にあれば、奥の穴が素子の径に近くても延ばさない
    let (b, seat) = read_chamfered(
        &[
            (0.0, 1.0, 20.0),
            (1.0, 4.0, 25.6),
            (4.0, 6.0, 22.0),
            (6.5, 10.0, 26.6),
        ],
        back,
    );
    assert_eq!((b[2], seat), ((4.0, 6.0, 22.0), 1.0));
    // 座の決め手が無く、面取りの側の穴が素子の径に近ければ延ばす（反対側は径 25.6）
    let (b, _) = read_chamfered(
        &[(0.0, 3.5, 26.6), (4.0, 6.0, 22.0), (6.0, 10.0, 25.6)],
        front,
    );
    assert_eq!(b[1], (3.5, 6.0, 22.0));
}
