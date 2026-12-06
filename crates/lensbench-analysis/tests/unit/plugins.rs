//! `lensbench_analysis::plugins` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::plugin::{Config, Registry, Value};

use lensbench_analysis::plugins::*;

/// どの同梱プラグインも、prepare が既定値を使う項目に既定値がある（省いた設定で準備できる）。
/// 登録簿にある項目は登録簿の既定値になる
#[test]
fn every_plugin_prepares_with_defaults_from_the_registry() {
    let mut r = Registry::new();
    register(&mut r);
    for p in r.plugins() {
        let mut cfg = Config::new();
        if p.name() == "pop" {
            cfg.insert("surface".into(), Value::Num(1.0));
        }
        p.prepare(&cfg)
            .unwrap_or_else(|e| panic!("{}: {e}", p.name()));
    }
    let spot = r.get("spot").unwrap().params();
    let rings = spot.iter().find(|s| s.name == "rings").unwrap();
    assert_eq!(rings.default, Some(Value::Num(6.0)));
    let psf = r.get("huygens_psf").unwrap().params();
    let image = psf.iter().find(|s| s.name == "image").unwrap();
    assert_eq!(image.default, Some(Value::Num(128.0)));
}
