//! 機構部品のある系の .zmx への書き出し: 往復・ビームスプリッターの経路・屈折率分布の玉で、読み戻した系の光線と
//! ケラレが元の系と同じか、違うことを注意に出す

use lensbench_core::system::FieldSel;
use lensbench_core::System;
use lensbench_formats::{zmx, zmx_write};
use lensbench_project::{expand, Env, ExpandOpts, Project};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 見本 `name`（`blocks` があればブロックを替える。見本のレンズのカタログは読まない）に機構部品 `mechanics` を足した系
fn system(name: &str, blocks: Option<&str>, mechanics: &str, path: Option<&str>) -> System {
    let t = std::fs::read_to_string(root().join("examples/projects").join(name)).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&t).unwrap();
    v["mechanics"] = serde_json::from_str(mechanics).unwrap();
    if let Some(b) = blocks {
        v["blocks"] = serde_json::from_str(b).unwrap();
    }
    let env = Env {
        step_files: None,
        base: root().join("examples/projects"),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    let opts = ExpandOpts {
        path,
        ..Default::default()
    };
    expand(&Project::from_json(&v.to_string()).unwrap(), &env, &opts)
        .unwrap()
        .system
}

/// .zmx に書いて読み戻した系と、書き出しの注意
fn written(s: &System, tag: &str) -> (System, Vec<String>) {
    let p = std::env::temp_dir().join(format!("lb_mechzmx_{}_{tag}.zmx", std::process::id()));
    let notes = zmx_write::save(&p, s).unwrap();
    let opt = zmx::LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    let back = zmx::load_configs(&p, &opt, &[]).unwrap().remove(0);
    let _ = std::fs::remove_file(&p);
    (back, notes)
}

/// 全視野・主波長で、通った光線の像面の位置・方向・光路長が同じことを見て、ケラレの違う光線の数と、元の系で切れた数を返す
fn compare(a: &System, b: &System, what: &str) -> (usize, usize) {
    let (px, py) = lensbench_core::opd::pupil_grid(101);
    let (mut differ, mut cut) = (0, 0);
    for f in 0..a.fields.len() {
        let trace = |s: &System| {
            s.try_trace(FieldSel::Index(f), &px, &py, None, None, false)
                .unwrap()
                .rays
        };
        for (i, (p, q)) in trace(a).iter().zip(&trace(b)).enumerate() {
            let dead = [p, q].map(|r| r.vig != 0 || r.status.surf().is_some());
            cut += usize::from(dead[0]);
            if dead[0] != dead[1] {
                differ += 1;
            } else if !dead[0] {
                let d = (0..3)
                    .map(|k| (p.p[k] - q.p[k]).abs().max((p.k[k] - q.k[k]).abs()))
                    .fold((p.opl - q.opl).abs(), f64::max);
                assert!(d < 1e-9, "{what} F{f} {i}: {d}");
            }
        }
    }
    (differ, cut)
}

fn plate(on: &str, z: f64, bore: f64) -> String {
    format!(
        r#"[{{"name": "PLATE", "mech": {{"bores": [{{"z0": 0, "z1": 2, "diameter": {bore}}}], "length": 2, "outer_diameter": 30}},
        "on": {{"block": "{on}"}}, "offset": [0, 0, {z}]}}]"#
    )
}

fn marks(s: &System) -> usize {
    s.surfaces
        .iter()
        .filter(|d| d.comment.starts_with("MECH "))
        .count()
}

/// 平面ミラーで折り返す系: 復路の間隔は往路の間隔のピックアップ。分けた往路の前の長さだけを写さず、開口は往路と復路の両方に置く
#[test]
fn a_part_in_a_double_pass_keeps_the_return_path() {
    let blocks = r#"[{"type": "air", "t": 44},
        {"type": "lens", "id": "L", "stop": 0, "source": {"surfaces": [
          {"radius": 45, "t": 4, "semi": 12, "medium": "N-BK7"}, {"radius": -45, "semi": 12}]}},
        {"type": "air", "t": 20}, {"type": "mirror", "back": true, "surface": {"semi": 12}}]"#;
    let s = system(
        "P11_flat_double_pass.json",
        Some(blocks),
        &plate("L", 15.0, 6.4),
        None,
    );
    let (b, notes) = written(&s, "p11");
    let (differ, cut) = compare(&s, &b, "P11");
    assert!(differ == 0 && cut > 20, "{differ} {cut}");
    assert_eq!(marks(&b), 4);
    let (f0, f1) = (s.paraxial().efl, b.paraxial().efl);
    assert!((f0 - f1).abs() < 1e-9 * f0.abs(), "{f0} {f1}");
    let n = |t: &str| notes.iter().filter(|n| n.contains(t)).count();
    assert_eq!(n("were written as values"), 1, "{notes:?}");
    assert_eq!(n("not written"), 0, "{notes:?}");
    assert_eq!(n("differently in the written file"), 0, "{notes:?}");
}

/// ビームスプリッターの経路: 共有する間隔・往復する腕の部品のケラレが同じ。キューブの中の部品の壁を反射した光が斜めに横切る
/// 経路は、開口の面では表せないので違う本数を注意に出す
#[test]
fn parts_in_splitter_paths_cut_the_same_rays_or_are_noted() {
    for path in ["TT", "TR", "RT", "RR"] {
        let on = |m: &str| system("P16_twyman_green.json", None, m, Some(path));
        for (k, m) in [plate("BS", -8.0, 4.4), plate("TEST", 12.0, 4.4)]
            .iter()
            .enumerate()
        {
            let s = on(m);
            let (b, notes) = written(&s, &format!("{path}{k}"));
            let (differ, _) = compare(&s, &b, path);
            assert_eq!(differ, 0, "{path} {k} {notes:?}");
            assert!(
                notes.iter().all(|n| !n.contains("differently")),
                "{notes:?}"
            );
        }
        // キューブの中
        let s = on(&plate("BS", 7.0, 24.0));
        let (b, notes) = written(&s, path);
        let (differ, _) = compare(&s, &b, path);
        let noted = notes
            .iter()
            .any(|n| n.contains(&format!("mechanical parts cut {differ} of ")));
        assert_eq!(noted, differ > 0, "{path} {differ} {notes:?}");
        assert_eq!(differ > 0, path != "TT", "{path} {differ}");
    }
}

/// 屈折率分布は面が持つので、玉の途中に面を足せない。穴の端が玉の中に来たら、書かずに注意
#[test]
fn a_bore_end_inside_a_gradient_index_lens_is_noted() {
    let kind = lensbench_core::grin::GrinKind::Grad9 {
        mat: lensbench_core::grin::Grad9Mat {
            b: 1.6,
            c: 0.01,
            k0: 0.01,
            k1: 0.0,
            k2: 0.0,
        },
        tan: [0.0, 0.0],
    };
    let blocks = format!(
        r#"[{{"type": "air", "t": 44}},
        {{"type": "lens", "id": "G", "stop": 0, "source": {{"surfaces": [
          {{"t": 4, "semi": 6, "medium": {{"grin": {{"name": "LBG9", "profile": {}, "dt": 0.5}}}}}}, {{"semi": 6}}]}}}},
        {{"type": "air", "t": 20}}]"#,
        serde_json::to_string(&kind).unwrap()
    );
    let s = system(
        "P11_flat_double_pass.json",
        Some(&blocks),
        &plate("G", 3.0, 5.0),
        None,
    );
    // 読み戻すには材料のファイルが要るので、書く系で比べる
    let b = lensbench_core::mech::as_apertures(&s).unwrap().0;
    let notes = zmx_write::write_notes(&s);
    let txt = zmx_write::write(&s).unwrap();
    assert!(txt.contains("MECH PLATE z1"), "{txt}");
    assert_eq!(marks(&b), 1);
    compare(&s, &b, "grin");
    assert!(
        notes.iter().any(|n| n.contains(
            "bore end 0 of mechanical part PLATE was not written (it lies in a gradient-index"
        )),
        "{notes:?}"
    );
}

/// 折った腕を横切る細い棒: 部品の軸と平行な間隔が折る前にあるので「書かなかった」の注意は出ない。違う本数の注意で分かる
#[test]
fn a_thin_rod_across_a_folded_arm_is_noted() {
    let t = r#"{"wavelengths": [{"um": 0.5876}], "aperture": {"type": "epd", "value": 16},
        "fields": {"points": [[0, 0]]},
        "blocks": [{"type": "stop", "id": "S"}, {"type": "air", "t": 30}, {"type": "mirror", "id": "M", "fold": [45, 0]},
          {"type": "air", "t": 50}],
        "mechanics": [{"name": "ROD", "mech": {"bores": [], "length": 60, "outer_diameter": 0.3},
          "on": {"block": "S"}, "offset": [0.4, SIDE, 10]}]}"#;
    let env = Env {
        step_files: None,
        base: root(),
        glass_dirs: vec![root().join("tests/glass")],
        catalog: None,
    };
    // 折った腕は y の片側にある: 腕のある側では注意が出て、無い側では出ない
    let seen = ["20.4", "-20.4"].map(|y| {
        let p = Project::from_json(&t.replace("SIDE", y)).unwrap();
        let s = expand(&p, &env, &ExpandOpts::default()).unwrap().system;
        let (px, py) = lensbench_core::opd::pupil_grid(101);
        let r = s
            .try_trace(FieldSel::Index(0), &px, &py, None, None, false)
            .unwrap()
            .rays;
        let cut = r.iter().filter(|r| r.vig != 0).count();
        let notes = zmx_write::write_notes(&s);
        let noted = notes
            .iter()
            .any(|n| n.contains(&format!("mechanical parts cut {cut} of ")));
        assert_eq!(noted, cut > 0, "{y} {cut} {notes:?}");
        cut > 0
    });
    assert_ne!(seen[0], seen[1]);
}

/// 面の誤差は .zmx に書かないので、平面の頂点にある穴の端は、誤差があっても設計の形で置く
#[test]
fn a_figure_error_keeps_the_bore_end_on_a_flat_vertex() {
    let marks_of = |error: &str| {
        let blocks = format!(
            r#"[{{"type": "stop"}}, {{"type": "air", "t": 10}},
            {{"type": "lens", "id": "L", "source": {{"surfaces": [
              {{"radius": 60, "t": 4, "semi": 6, "medium": "N-BK7"}}, {{"semi": 6{error}}}]}}}},
            {{"type": "air", "t": 60}}]"#
        );
        let s = system(
            "P11_flat_double_pass.json",
            Some(&blocks),
            &plate("L", 4.0, 5.5),
            None,
        );
        assert_eq!(
            s.surfaces.iter().any(|d| d.figure_error.is_some()),
            !error.is_empty()
        );
        let notes = zmx_write::write_notes(&s);
        assert!(notes.iter().all(|n| !n.contains("bore end")), "{notes:?}");
        marks(&lensbench_core::mech::as_apertures(&s).unwrap().0)
    };
    let error = r#", "figure_error": {"zernike": {"fringe": true, "norm": 6, "coef": [0, 0, 0, 0, 1], "extrapolate": true},
        "size": {"value": 0.05, "measure": "rms"}}"#;
    assert_eq!((marks_of(""), marks_of(error)), (2, 2));
}
