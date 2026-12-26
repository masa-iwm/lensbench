//! 結果の鍵の名前と単位

use lensbench_gui_model::results::labels::*;

fn units<'a>(cmd: &'a str, unit: &'a str, with: Option<&'a str>) -> Units<'a> {
    Units {
        cmd,
        unit: Some(unit),
        with,
    }
}

#[test]
fn spot_columns_in_um() {
    let u = units("spot", "mm", None);
    assert_eq!(
        u.column("rms_centroid"),
        ("RMS radius (centroid) [µm]".into(), 1e3)
    );
    assert_eq!(u.column("centroid[2]"), ("Centroid y [µm]".into(), 1e3));
    assert_eq!(u.column("field").1, 1.0);
    // 光線の数の内訳
    assert_eq!(u.column("rays.vignetted").0, "Rays · Vignetted");
    assert_eq!(u.column("rays.aim_failed").0, "Rays · Ray aiming failed");
    assert_eq!(
        units("info", "mm", None).column("paraxial_mag").0,
        "Paraxial magnification"
    );
    assert_eq!(u.column("what_ever"), ("what ever".into(), 1.0));
    assert_eq!(units("wavefront", "waves", None).column("rms").1, 1.0);
    // 比べる相手の値と差の列
    let c = units("spot", "mm", Some("B"));
    assert_eq!(
        c.column("rms_centroid_other"),
        ("RMS radius (centroid) [µm] — B".into(), 1e3)
    );
    assert!(c.column("rms_centroid_diff").0.starts_with("Δ "));
    assert_eq!(u.column("rms_diff").0, "rms diff");
}

/// 中のオブジェクトの単位は、値に無ければ外の鍵から
#[test]
fn nested_columns() {
    let u = units("cardinal", "mm", None);
    assert_eq!(u.column("focal.image").0, "Focal point · Image side [mm]");
    let u = units("curvature-centers", "mm", None);
    assert_eq!(
        u.column("back_vertex.vergence").0,
        "Vertex (back) · vergence [1/m]"
    );
    assert_eq!(
        u.title("surfaces[2].back_vertex"),
        "Surface 2 · Vertex (back)"
    );
    assert_eq!(u.title(""), "");
}

/// 同じ解析の同じ鍵を 2 度書かない
#[test]
fn labels_are_unique() {
    let mut seen = std::collections::HashSet::new();
    for l in labelled() {
        assert!(seen.insert(l), "{} {}", l.0, l.1);
    }
}
