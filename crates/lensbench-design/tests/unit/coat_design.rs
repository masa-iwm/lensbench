//! `lensbench_design::coat_design` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::coating::C64;

use lensbench_design::coat_design::*;

fn flat(name: &str, n: f64) -> Material {
    Material {
        name: name.into(),
        rows: vec![[0.3, n, 0.0], [2.0, n, 0.0]],
    }
}

#[test]
fn recovers_a_two_layer_ar_from_its_reflectance() {
    // 既知の 2 層の膜の反射率（0° と 45° の s・p）から、同じ曲線の膜を当てはめる
    let (l, h) = (flat("L", 1.38), flat("H", 2.1));
    let truth = [(C64::new(1.38, 0.0), 0.1), (C64::new(2.1, 0.0), 0.065)];
    let ns = C64::new(1.52, 0.0);
    let mut ts = Vec::new();
    for i in 0..=30 {
        let wl = 0.4 + 0.3 * i as f64 / 30.0;
        for (a, pol) in [(0.0, Pol::Avg), (45.0, Pol::S), (45.0, Pol::P)] {
            let t = Target {
                wl,
                angle_deg: a,
                pol,
                q: Quantity::R,
                value: 0.0,
                weight: 1.0,
            };
            ts.push(Target {
                value: eval(&t, &truth, ns, 1.0),
                ..t
            });
        }
    }
    let o = Options {
        materials: vec![l.clone(), h.clone()],
        layers: (1, 3),
        starts: 8,
        ..Default::default()
    };
    let all = fit_all(&ts, &|_| ns, &o).unwrap();
    let d = pick(&all, 0.5).unwrap();
    assert_eq!(d.layers.len(), 2, "{all:?}");
    assert!(d.max_err < 1e-6, "{d:?}");
    assert!(
        (d.layers[0].1 - 0.1).abs() < 1e-4 && (d.layers[1].1 - 0.065).abs() < 1e-4,
        "{d:?}"
    );
    // 書いた膜ファイルを読むと同じ層になる
    let txt = format_lbcs("X", d, &o.materials, &[0, 1], "test");
    let f = lensbench_core::coating::CoatingFile::parse(&txt).unwrap();
    assert_eq!(f.coat["X"].len(), 2);
    assert!(f.coat["X"][0].absolute && f.mate.contains_key("H"));
}
