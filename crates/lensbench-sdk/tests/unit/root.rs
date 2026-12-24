//! `lensbench_sdk` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_engine::Extensions;

use lensbench_sdk::*;

use std::sync::Arc;

/// 同梱の利用者定義の面（反転の約束を守る）は検査を通る。組み込みと同じ名前の検出器は表を作れずに挙がる
#[test]
fn check_passes_a_good_model_and_reports_errors() {
    let m = lensbench_core::ext::current()
        .surface_model("ideal_mapping")
        .unwrap();
    let ok = Extensions::named("t").surface_model(m);
    assert!(check(&ok).is_empty(), "{:?}", check(&ok));
    let bad = lensbench_project::BUILTIN_BLOCKS[0];
    let e = Extensions::named("t").detector(detector::DetectorKind {
        name: bad,
        doc: "",
        check: |_| Ok(()),
        schema: None,
    });
    assert_eq!(check(&e).len(), 1);
    // 同梱のガラスのカタログと同じ名前の材料のカタログは表を作れない（大文字小文字は問わない）
    let e = Extensions::named("t").material_catalog("schott", Vec::new());
    let c = check(&e);
    assert!(
        c.len() == 1 && c[0].contains("has the name of a built-in glass catalog"),
        "{c:?}"
    );
    assert!(e.ext().is_err());
}

/// 既定値の無いパラメータがあって試しの設定を作れないモデルは、確かめていないと挙げる
#[test]
fn check_reports_a_model_without_an_example() {
    use lensbench_core::plugin::{Config, ParamSpec, ParamType};
    use lensbench_core::usersource::{SourceInstance, SourceModel};
    struct NoDefault;
    impl SourceModel for NoDefault {
        fn name(&self) -> &str {
            "sdk-test-source"
        }
        fn params(&self) -> Vec<ParamSpec> {
            vec![ParamSpec::new("w", ParamType::Num, None, "mm", "Waist")]
        }
        fn prepare(&self, _: &Config) -> lensbench_core::Result<Arc<dyn SourceInstance>> {
            unreachable!("not prepared without a config")
        }
    }
    let c = check(&Extensions::named("t").source_model(Arc::new(NoDefault)));
    assert!(
        c.len() == 1 && c[0].contains("source model sdk-test-source was not checked"),
        "{c:?}"
    );
}

/// GUI の見せ方の無い検出器を挙げ、足せば挙げない
#[cfg(feature = "gui")]
#[test]
fn check_reports_a_detector_without_gui_fields() {
    use gui::GuiExtensions;
    let k = detector::DetectorKind {
        name: "sdk-test-detector",
        doc: "",
        check: |_| Ok(()),
        schema: None,
    };
    let e = Extensions::named("t").detector(k);
    assert_eq!(
        check(&e),
        ["detector sdk-test-detector has no GUI fields (gui_detector)"]
    );
    let e = e.gui_detector(gui::Detector::new(
        "sdk-test-detector",
        gui::ObjectArg::new("", "", Vec::new),
    ));
    assert!(check(&e).is_empty());
}
