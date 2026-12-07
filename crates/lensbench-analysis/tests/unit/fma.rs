//! 積和の融合（FMA、lensbench_core::fma）の有無で、解析の値が数値の約束（docs/numerics.md: CPU の種類・Web 版の差は
//! 相対 1e-12 程度まで）に入ること。融合しない計算は FMA のない CPU・Web 版と同じ。融合する版を選ぶのは AVX2・FMA の
//! ある CPU だけで、無い CPU ではどちらも同じ計算になる

use lensbench_analysis::analysis::mtf;
use lensbench_analysis::huygens::{huygens_mtf, huygens_psf, HuygensDevice, HuygensOpts};
use lensbench_core::par::with_fma;
use lensbench_core::system::{FieldSel, System};
use lensbench_core::Waves;
use lensbench_formats::zmx::{self, LoadOptions};
use std::path::PathBuf;

fn load(name: &str) -> System {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let opt = LoadOptions {
        cfg: 1,
        catalog_dirs: vec![root.join("tests/glass")],
        ..Default::default()
    };
    zmx::load_with(&root.join("tests/refs").join(name).join("system.zmx"), &opt).unwrap()
}

/// 2 つの列の差の最大を、列の絶対値の最大で割ったもの
fn rel_diff(a: &[f64], b: &[f64]) -> f64 {
    assert_eq!(a.len(), b.len());
    let scale = a.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    let d = a
        .iter()
        .zip(b)
        .fold(0.0f64, |m, (x, y)| m.max((x - y).abs()));
    d / scale
}

/// 融合する CPU では値が変わっていること（融合する版が選ばれていること）も見る
fn check(what: &str, a: &[f64], b: &[f64], tol: f64) {
    let d = rel_diff(a, b);
    assert!(d <= tol, "{what}: 相対の差 {d:e}");
    if lensbench_core::fma::cpu() {
        assert!(
            d > 0.0,
            "{what}: 融合しても同じ値（融合する版が選ばれていない）"
        );
    }
}

#[test]
fn mtf_with_and_without_fma_agree() {
    // C0 の視野 4（x・y とも 10°、瞳の補間と sin・cos の両方を通る）
    let s = load("C0");
    let freqs = [10.0, 30.0, 60.0, 100.0];
    let f = FieldSel::Index(3);
    let a = mtf(&s, f, Waves::All, None, &freqs).unwrap();
    let b = with_fma(false, || mtf(&s, f, Waves::All, None, &freqs)).unwrap();
    let ab = [a.tan, a.sag].concat();
    let bb = [b.tan, b.sag].concat();
    check("mtf", &ab, &bb, 1e-12);
}

#[test]
fn huygens_with_and_without_fma_agree() {
    let s = load("C0");
    let f = FieldSel::Index(3);
    let w = Waves::One(1);
    let o = HuygensOpts {
        image: 64,
        device: HuygensDevice::Cpu,
        ..Default::default()
    };
    let a = huygens_psf(&s, f, w, o).unwrap();
    let b = with_fma(false, || huygens_psf(&s, f, w, o)).unwrap();
    check("huygens-psf", a.i.data(), b.i.data(), 1e-12);
    let freqs = [10.0, 30.0, 60.0];
    let a = huygens_mtf(&s, f, w, o, &freqs).unwrap();
    let b = with_fma(false, || huygens_mtf(&s, f, w, o, &freqs)).unwrap();
    check(
        "huygens-mtf",
        &[a.tan, a.sag].concat(),
        &[b.tan, b.sag].concat(),
        1e-12,
    );
}
