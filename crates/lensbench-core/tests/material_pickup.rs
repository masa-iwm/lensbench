//! 材料のピックアップ（.zmx の GLAS 名前 2 元の面 …）。Ghost Focus Generator が保存するゴーストの系は戻りの面の
//! 材料をこの形で書く（名前と nd・vd は保存時のもので、使わない）。

use lensbench_core::param::Kind;
use lensbench_core::system::{FieldSel, System};
use lensbench_formats::zmx;
use lensbench_formats::zmx_write;

const HEAD: &str =
    "VERS 260327 42\nMODE SEQ\nUNIT MM X W X CM MR CPMM\nENPD 8\nFTYP 0 0 2 2 0 0 0\n\
XFLN 0 1\nYFLN 0 2\nFWGN 1 1\nWAVM 1 0.5876 1\nWAVM 2 0.4861 1\nPWAV 1\n\
SURF 0\n  TYPE STANDARD\n  CURV 0.0\n  DISZ INFINITY\n";

/// 単レンズの後ろの平面鏡で折り返し、同じレンズを戻る系。戻りの面 5 は面 1 の材料（分散ありのモデルガラス）を、
/// 面 4 は面 2（空気）を、面 6 は面 5 をピックアップする（連なり）
fn text(m4: &str, m5: &str, m6: &str) -> String {
    format!(
        "{HEAD}SURF 1\n  STOP\n  TYPE STANDARD\n  CURV 0.02\n  DISZ 4\n  GLAS ___BLANK 1 0 1.62 36.4 0 0 0 0 0\n\
SURF 2\n  TYPE STANDARD\n  CURV -0.01\n  DISZ 10\n\
SURF 3\n  TYPE STANDARD\n  CURV 0.0\n  DISZ -10\n  GLAS MIRROR 0 0 1.5 40 0 0 0 0 0 0\n\
SURF 4\n  TYPE STANDARD\n  CURV -0.01\n  DISZ -4\n{m4}\
SURF 5\n  TYPE STANDARD\n  CURV 0.02\n  DISZ -2\n{m5}\
SURF 6\n  TYPE STANDARD\n  CURV 0.0\n  DISZ -1\n{m6}\
SURF 7\n  TYPE STANDARD\n  CURV 0.0\n  DISZ -20\n\
SURF 8\n  TYPE STANDARD\n  CURV 0.0\n  DISZ 0\n"
    )
}

fn picked() -> String {
    text(
        "  GLAS ___BLANK 2 2 1.5 40 0 0 0 0 0 0\n",
        "  GLAS ___BLANK 2 1 1.5 40 0 0 0 0 0 0\n",
        "  GLAS F2 2 4 1.5 40 0 0 0 0 0 0\n",
    )
}

/// 同じ材料を直接書いた系
fn explicit() -> String {
    let g = "  GLAS ___BLANK 1 0 1.62 36.4 0 0 0 0 0\n";
    text("", g, "")
}

fn build(txt: &str) -> System {
    let raw = zmx::parse_text(txt).unwrap();
    zmx::build(&raw, &Default::default(), &[], None).unwrap()
}

fn bits(s: &System) -> Vec<u64> {
    let px = [0.0, 0.5, -0.3, 0.2];
    let py = [0.0, 0.1, 0.6, -0.7];
    let mut v = Vec::new();
    for w in 0..s.wavelengths.len() {
        for f in 0..s.fields.len() {
            let t = s
                .try_trace(FieldSel::Index(f), &px, &py, Some(w), None, false)
                .unwrap();
            for r in &t.rays {
                assert!(r.status.is_ok());
                v.extend([r.xyz[0], r.xyz[1], r.lmn[0], r.opl].map(f64::to_bits));
            }
        }
    }
    v
}

#[test]
fn resolves_to_source_material() {
    let s = build(&picked());
    let e = build(&explicit());
    for k in 0..s.surfaces.len() {
        assert_eq!(s.n(k), e.n(k), "面 {k}");
    }
    assert_eq!(s.surfaces[5].mat, s.surfaces[1].mat);
    assert_eq!(s.n(4), vec![1.0, 1.0]);
    assert_eq!(s.n(6), vec![1.0, 1.0]);
    assert_eq!(bits(&s), bits(&e));
    let k = |d: usize| -> Vec<Kind> {
        s.pickups
            .iter()
            .filter(|q| q.dst == d)
            .map(|q| q.what)
            .collect()
    };
    assert_eq!(k(5), vec![Kind::Dn, Kind::Disp]);
}

/// 元の面の屈折率のずれ（dn・disp）に追従し、ピックアップ先そのものは変えられない
#[test]
fn follows_index_change() {
    let s = build(&picked());
    let c = s
        .with_params(&[
            (s.param("1.dn").unwrap(), 2e-3),
            (s.param("1.disp").unwrap(), 0.05),
        ])
        .unwrap();
    assert_eq!(c.surfaces[5].dn, 2e-3);
    assert_eq!(c.surfaces[5].disp, 0.05);
    assert_eq!(c.n(5), c.n(1));
    assert_ne!(c.n(5), s.n(5));
    let e = s.with_params(&[(s.param("5.dn").unwrap(), 1e-3)]);
    assert!(e
        .unwrap_err()
        .message()
        .unwrap_or_default()
        .contains("pickup"));
}

/// 元の面のモデルガラスの数にも追従し、光路長の微分も先の面の分を足す
#[test]
fn follows_model_glass_numbers() {
    let s = build(&picked());
    for (n, h) in [("1.nd", 1e-4), ("1.vd", 1e-2), ("1.dpgf", 1e-4)] {
        let p = s.param(n).unwrap();
        let x = s.get_param(p).unwrap();
        let at = |d: f64| s.with_params(&[(p, x + d)]).unwrap();
        let c = at(h);
        assert_eq!(c.surfaces[5].mat, c.surfaces[1].mat, "{n}");
        assert_eq!(c.n(5), c.n(1), "{n}");
        // 軸上の主光線は、間隔 × 屈折率の和
        let trace = |s: &System| {
            let spec = s.object_spec(0.0, 0.0).unwrap();
            let o = lensbench_core::TraceOpts::new().record();
            s.trace_spec(spec, &[0.0], &[0.0], 1, o)
        };
        let g = s.opl_grad(&trace(&s), 1, &[p]).unwrap()[0];
        let fd = (trace(&c).rays[0].opl - trace(&at(-h)).rays[0].opl) / (2.0 * h);
        assert!((g - fd).abs() < 1e-7 * (1.0 + g.abs()), "{n}: {g} {fd}");
    }
}

/// 書き出して読み戻してもつながりが残る
#[test]
fn round_trip_keeps_links() {
    let s = build(&picked());
    let b = build(&zmx_write::write(&s).unwrap());
    assert_eq!(s.pickups, b.pickups);
    assert_eq!(bits(&s), bits(&b));
}

#[test]
fn cycle_and_missing_source_are_errors() {
    let t = picked().replace(
        "  GLAS ___BLANK 1 0 1.62 36.4 0 0 0 0 0\n",
        "  GLAS ___BLANK 2 5 1.5 40 0 0 0 0 0 0\n",
    );
    let e = zmx::build(
        &zmx::parse_text(&t).unwrap(),
        &Default::default(),
        &[],
        None,
    );
    assert!(e
        .unwrap_err()
        .message()
        .unwrap_or_default()
        .contains("loop"));
    let t = picked().replace("___BLANK 2 2 ", "___BLANK 2 99 ");
    assert!(zmx::build(
        &zmx::parse_text(&t).unwrap(),
        &Default::default(),
        &[],
        None
    )
    .is_err());
}

/// 元の面の材料を変えると、ピックアップ先の材料も変わる（名前と屈折率）。先の材料は直接は変えられない
#[test]
fn follows_material_change() {
    let mut s = build(&picked());
    s.set_material(1, "1.7,30").unwrap();
    assert_eq!(s.surfaces[5].mat, "1.7,30");
    assert_eq!(s.n(5), s.n(1));
    let f = [(
        "material".to_string(),
        lensbench_core::edit::SurfValue::Text("1.5,60".into()),
    )];
    let e = s.set_surface_fields(5, &f);
    assert!(e
        .unwrap_err()
        .message()
        .unwrap_or_default()
        .contains("pickup"));
}

/// 膜のピックアップ: 元の面の膜の名前を写す。.zmx には書かない（OpticStudio に無い）
#[test]
fn coating_pickup_copies_name() {
    use lensbench_core::pickup::Pickup;
    let mut s = build(&explicit());
    s.set_coating(1, "AR").unwrap();
    s.add_pickup(Pickup::new(2, 1, Kind::Coating, 1.0, 0.0))
        .unwrap();
    assert_eq!(s.surfaces[2].coat, "AR");
    s.set_coating(1, "HR").unwrap();
    assert_eq!(s.surfaces[2].coat, "HR");
    assert!(zmx_write::write(&s).is_ok());
}
