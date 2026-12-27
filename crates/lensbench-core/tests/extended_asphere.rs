//! 拡張の非球面（XASPHERE・XOSPHERE、係数は拡張データ）を OpticStudio と比べる。
//!
//! 基準は tests/extended_asphere_os（OpticStudio 26.1.1 で組んで保存した .zmx と、測った値の .json。面 2 が試す面）。
//! - xa: 偶数次 10 項・円錐つき、xa_flat: 平面に 3 項、xo: 奇数次 12 項・円錐つき、xo_no_cone: 奇数次 5 項（ρ¹ は 0）
//!
//! `rays` は [Hy, Px, Py, 面 2 の [X,Y,Z,L,M,N], 面 4 の同じ 6 つ, OPDC]。

use std::path::PathBuf;

use lensbench_analysis::analysis;
use lensbench_core::param::{Kind, Param};
use lensbench_core::surface::SurfType;
use lensbench_core::{FieldSel, System};
use lensbench_formats::zmx::{self, LoadOptions};
use lensbench_formats::zmx_write;
use serde_json::Value;

const CASES: [&str; 4] = ["xa", "xa_flat", "xo", "xo_no_cone"];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn text(name: &str) -> String {
    std::fs::read_to_string(root().join("tests/extended_asphere_os").join(name)).unwrap()
}

fn parse(txt: &str) -> lensbench_core::Result<System> {
    let opt = LoadOptions {
        catalog_dirs: vec![root().join("tests/glass")],
        ..Default::default()
    };
    zmx::load_text_with(txt, std::path::Path::new("x.zmx"), &opt)
}

fn load(name: &str) -> System {
    parse(&text(&format!("{name}.zmx"))).unwrap()
}

fn os(name: &str) -> Value {
    serde_json::from_str(&text(&format!("{name}.json"))).unwrap()
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

#[test]
fn sag_and_first_order_match_opticstudio() {
    for name in CASES {
        let (s, v) = (load(name), os(name));
        for p in v["sag"].as_array().unwrap() {
            let z = s.surfaces[2].shape().sag(num(&p[0]), num(&p[1])).0;
            assert!((z - num(&p[2])).abs() < 1e-14, "{name}: {p} {z:e}");
        }
        // xo_no_cone はほぼアフォーカル（パワーは打ち消しの残り）なので、パワーの差で見る
        let (f, g) = (s.paraxial().efl, num(&v["EFFL"]));
        assert!((1.0 / f - 1.0 / g).abs() < 1e-15, "{name}: EFFL {f} {g}");
        // 焦点距離は ρ² の項だけで変わる
        let step = if s.surfaces[2].typ() == SurfType::EvenAsph {
            2
        } else {
            1
        };
        for (i, g) in v["EFFL_coef_zeroed"].as_array().unwrap().iter().enumerate() {
            let mut t = s.clone();
            t.set_param(Param::new(2, Kind::Asph(i as u8)), 0.0)
                .unwrap();
            let f = t.paraxial().efl;
            let n = step * (i + 1);
            assert!(
                (1.0 / f - 1.0 / num(g)).abs() < 1e-15,
                "{name}: r^{n} を 0 にした EFFL {f} {g}"
            );
        }
    }
}

#[test]
fn rays_and_opd_match_opticstudio() {
    for name in CASES {
        let (s, v) = (load(name), os(name));
        let (mut dp, mut dd, mut dw) = (0.0f64, 0.0f64, 0.0f64);
        for r in v["rays"].as_array().unwrap() {
            let h = FieldSel::Norm(0.0, num(&r[0]));
            let (px, py) = ([num(&r[1])], [num(&r[2])]);
            let t = s.try_trace(h, &px, &py, Some(0), None, false).unwrap();
            let q = &t.rays[0];
            assert!(q.status.is_ok(), "{name}: {r}");
            for j in 0..3 {
                dp = dp.max((q.xyz[j] - num(&r[4][j])).abs());
                dd = dd.max((q.lmn[j] - num(&r[4][3 + j])).abs());
            }
            let o = analysis::opd(&s, h, &px, &py, Some(0), true).unwrap();
            dw = dw.max((o.opd[0] - num(&r[5])).abs());
        }
        println!("{name}: 位置 {dp:.1e} mm、方向 {dd:.1e}、OPD {dw:.1e} 波");
        assert!(dp < 1e-11 && dd < 1e-12, "{name}: 位置 {dp:e} 方向 {dd:e}");
        // xo_no_cone（ρ¹ が 0）の射出瞳は、lensbench は近軸、OpticStudio は微小な実光線で決めるので、参照球がわずかに違う
        let tol = if name == "xo_no_cone" { 1e-4 } else { 1e-6 };
        assert!(dw < tol, "{name}: OPD {dw:e}");
    }
}

/// 書いて読むと同じ系に戻る。8 項までは PARM の非球面、それより多ければ拡張の非球面で書く
#[test]
fn writes_back_the_same_system() {
    for (name, typ) in [
        ("xa", "XASPHERE"),
        ("xa_flat", "EVENASPH"),
        ("xo", "XOSPHERE"),
        ("xo_no_cone", "ODDASPHE"),
    ] {
        let s = load(name);
        let txt = zmx_write::write(&s).unwrap();
        assert!(txt.contains(&format!("TYPE {typ}\r\n")), "{name}: {txt}");
        assert!(!txt.contains("PARM 9 "), "{name}");
        let b = parse(&txt).unwrap();
        for i in 0..240 {
            let p = Param::new(2, Kind::Asph(i));
            let (x, y) = (s.get_param(p).unwrap(), b.get_param(p).unwrap());
            assert_eq!(x.to_bits(), y.to_bits(), "{name}: 項 {i}");
        }
        assert_eq!(s.surfaces[2].c, b.surfaces[2].c, "{name}");
        assert_eq!(s.surfaces[2].k, b.surfaces[2].k, "{name}");
    }
}

/// レンズ単位が cm・in でも、同じ数を mm で書いた系の長さの倍率になる
#[test]
fn other_lens_units_scale_the_extended_data() {
    for (unit, f) in [("CM", 10.0), ("IN", 25.4)] {
        for name in CASES {
            let a = load(name);
            let b =
                parse(&text(&format!("{name}.zmx")).replace("UNIT MM", &format!("UNIT {unit}")))
                    .unwrap();
            for r in [0.5, 3.0, 8.5] {
                let x = a.surfaces[2].shape().sag(0.0, r).0 * f;
                let y = b.surfaces[2].shape().sag(0.0, r * f).0;
                assert!((x - y).abs() < 1e-13 * f, "{name} {unit}: {x} {y}");
            }
        }
    }
}

/// 9 番目からの項も名前（a18・a20 …）で読み書きでき、ピックアップでつなげる
#[test]
fn terms_beyond_the_eighth_are_parameters() {
    let mut s = load("xa");
    let p = s.param("2.a20").unwrap();
    assert_eq!(s.get_param(p).unwrap(), -0.001 / 1e20);
    s.set_param(p, 2e-23).unwrap();
    assert_eq!(s.surfaces[2].asph()[9], 2e-23);
    // 0 を入れるだけなら項は増えない（書く面タイプが変わらない）
    let mut t = load("xa_flat");
    t.set_param(Param::new(2, Kind::Asph(9)), 0.0).unwrap();
    assert!(t.surfaces[2].asph().len() <= 8);
    // PARM の無い面タイプの限りは 8 個のまま
    let q = Param::new(3, Kind::Asph(9));
    assert!(s.check_param(q).is_err());
    assert!(s.param("2.a482").is_err());
}

/// 高次の係数だけがわずかな値で違う系も、1 つの .zmx のコンフィグに分けて書く（回帰。前は絶対値 1e-10 までの違いを同じと
/// みて、全部の構成を最初の系の係数で書いた）
#[test]
fn small_coefficient_differences_reach_the_configurations() {
    let s = load("xa");
    // a20 だけ、a8 だけ
    for (i, v) in [(9, 9e-22), (3, 5e-11)] {
        let mut t = s.clone();
        t.set_param(Param::new(2, Kind::Asph(i)), v).unwrap();
        assert_ne!(t.surfaces[2].asph(), s.surfaces[2].asph());
        let names = ["p".to_string(), "q".to_string()];
        let txt = zmx_write::write_configs(&[s.clone(), t.clone()], &names).unwrap();
        let m = parse(&txt).unwrap();
        for (k, want) in [(1, &s), (2, &t)] {
            let c = m.config(k).unwrap();
            let used = c
                .surfaces
                .iter()
                .find(|d| !d.ignore && !d.asph().is_empty());
            for (g, w) in used.unwrap().asph().iter().zip(want.surfaces[2].asph()) {
                assert!((g - w).abs() <= 1e-12 * w.abs(), "{i} {k}: {g:e} {w:e}");
            }
        }
    }
}

/// 項の数・正規化半径がおかしいファイルと、当てはめ先の無い PARM のピックアップは理由を出して断る
#[test]
fn broken_extended_data_is_refused() {
    let good = text("xa.zmx");
    for (from, to, why) in [
        (
            "XDAT 1 1.000000000000E+01",
            "XDAT 1 2.5",
            "number of extended asphere terms",
        ),
        (
            "XDAT 1 1.000000000000E+01",
            "XDAT 1 1e9",
            "number of extended asphere terms",
        ),
        (
            "XDAT 2 1.000000000000E+01",
            "XDAT 2 0",
            "normalization radius",
        ),
        ("XDAT 2 1.000000000000E+01", "XDAT 2 1e-300", "out of range"),
        (
            "  XDAT 1 ",
            "  PPAR 1 1 1 0 0\n  XDAT 1 ",
            "parameter pickup on an extended asphere",
        ),
    ] {
        assert!(good.contains(from), "{from}");
        let e = parse(&good.replacen(from, to, 1)).unwrap_err().to_string();
        assert!(e.contains(why), "{to}: {e}");
    }
}

#[test]
fn seidel_matches_opticstudio() {
    for name in ["xa", "xa_flat"] {
        let (s, v) = (load(name), os(name));
        let x = lensbench_core::seidel::seidel(&s, 0).unwrap();
        let w = x.waves(2);
        for (i, k) in ["SPHA", "COMA", "ASTI"].iter().enumerate() {
            let g = num(&v[*k]);
            assert!(
                (w[i] - g).abs() < 1e-9 * g.abs(),
                "{name} {k}: {} {g}",
                w[i]
            );
        }
    }
}
