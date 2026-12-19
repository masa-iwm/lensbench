//! `lensbench_catalog::step` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_catalog::step::*;
use serde_json::json;

/// 厚さ t・半径 r の円板の B-rep（上下の円と側面の円柱）
fn disc_step(t: f64, r: f64, unit: &str) -> String {
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n\
#1=CARTESIAN_POINT('',(0.,0.,0.));\n#2=DIRECTION('',(0.,0.,1.));\n#3=DIRECTION('',(1.,0.,0.));\n\
#4=AXIS2_PLACEMENT_3D('',#1,#2,#3);\n#5=CIRCLE('',#4,{r});\n#6=CARTESIAN_POINT('',(0.,0.,{t}));\n\
#7=AXIS2_PLACEMENT_3D('',#6,#2,#3);\n#8=CIRCLE('',#7,{r});\n#9=CYLINDRICAL_SURFACE('',#4,{r});\n\
#10=CARTESIAN_POINT('',({r},0.,0.));\n#11=CARTESIAN_POINT('',({r},0.,{t}));\n\
#12=VERTEX_POINT('',#10);\n#13=VERTEX_POINT('',#11);\n#14=PLANE('',#7);\n\
#20=( LENGTH_UNIT() NAMED_UNIT(*) {unit} );\nENDSEC;\nEND-ISO-10303-21;\n"
    )
}

#[test]
fn step_disc_size() {
    let s = read_step(&disc_step(3.0, 12.5, "SI_UNIT(.MILLI.,.METRE.)"), None).unwrap();
    assert_eq!(s.thickness, 3.0);
    assert_eq!(s.diameter, json!(25.0));
    assert_eq!(s.unit_mm, 1.0);
    // インチの STEP
    let s = read_step(
        &disc_step(0.25, 0.5, "CONVERSION_BASED_UNIT('INCH',#21)"),
        None,
    )
    .unwrap();
    assert_eq!(s.thickness, 6.35);
    assert_eq!(s.diameter, json!(25.4));
    assert!(read_step("not a step", None).is_err());
}

#[test]
fn step_box_size() {
    let mut d = String::from("ISO-10303-21;\nDATA;\n");
    let mut n = 1;
    for x in [0.0, 25.0] {
        for y in [0.0, 35.0] {
            for z in [0.0, 1.1] {
                d += &format!(
                    "#{n}=CARTESIAN_POINT('',({x},{y},{z}));\n#{}=VERTEX_POINT('',#{n});\n",
                    n + 1
                );
                n += 2;
            }
        }
    }
    d += "ENDSEC;\n";
    let s = read_step(&d, None).unwrap();
    assert_eq!(s.thickness, 1.1);
    assert_eq!(s.diameter, json!([25.0, 35.0]));
}
