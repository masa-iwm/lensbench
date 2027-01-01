//! `lensbench_engine::ext` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::catalog::LensCatalogSource;
use lensbench_project::detectors::DetectorKind;
use std::sync::Arc;

use lensbench_core::catalog::CatalogLens;
use lensbench_engine::ext::*;
use std::path::Path;

struct Dummy;
impl LensCatalogSource for Dummy {
    fn extensions(&self) -> &[&str] {
        &["lbext-test"]
    }
    fn load(&self, _: &Path) -> lensbench_core::Result<Vec<CatalogLens>> {
        Ok(Vec::new())
    }
}

/// merge した 2 つの分がどちらも入り、組み込みと同じ名前の検出器は誤りになる
#[test]
fn install_merged_and_rejects_builtin_names() {
    let k = |name: &'static str| DetectorKind {
        name,
        doc: "",
        check: |_| Ok(()),
        schema: None,
    };
    let a = Extensions::new().catalog_source(Arc::new(Dummy));
    let b = Extensions::new().detector(k("ext-test-detector"));
    a.merge(b).unwrap().install().unwrap();
    let has = |e: &str| {
        lensbench_core::ext::current()
            .catalog_sources()
            .iter()
            .any(|s| s.extensions() == [e])
    };
    assert!(has("lbext-test"));
    assert!(lensbench_project::detectors::get("ext-test-detector").is_some());
    let bad = lensbench_project::BUILTIN_BLOCKS[0];
    assert!(Extensions::new().detector(k(bad)).install().is_err());
    // 表を値で渡せば、その計算だけに効く（プロセスの既定に漏れない）
    let e = Extensions::new()
        .detector(k("ext-test-scoped"))
        .ext()
        .unwrap();
    lensbench_core::ext::with(Arc::new(e), || {
        assert!(lensbench_project::detectors::get("ext-test-scoped").is_some());
    });
    assert!(lensbench_project::detectors::get("ext-test-scoped").is_none());
}

/// 2 つの拡張が同じ名前のものを足すと merge が誤り（replacing なら後の方が勝つ）。表に足す関数も merge で残る
#[test]
fn merge_rejects_the_same_name_from_two_extensions() {
    let k = DetectorKind {
        name: "ext-test-twice",
        doc: "",
        check: |_| Ok(()),
        schema: None,
    };
    let a = Extensions::named("a").detector(k);
    let b = Extensions::named("b").detector(k);
    let e = a
        .clone()
        .merge(b)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(
        e.contains("extensions a and b both add detector ext-test-twice"),
        "{e}"
    );
    let b = Extensions::named("b").detector(k).replacing();
    assert!(a.clone().merge(b).is_ok());

    #[derive(Clone, Default)]
    struct Mark(u32);
    let c = Extensions::named("c").with_ext(|e| e.slot_mut::<Mark>().0 += 1);
    let t = a.merge(c).unwrap().ext().unwrap();
    assert_eq!(t.slot::<Mark>().map(|m| m.0), Some(1));
}

/// 表を値で渡す拡張の誤りの文も訳す。同じ中身の表は 1 回だけ足す（頭のアドレスが同じでも、中身が違えば別の表）
#[test]
fn messages_of_a_scoped_extension_are_translated() {
    const ALL: &str = "ext-test scoped {n}\t拡張の試験 {n}\next-test second {n}\t二つ目 {n}\n";
    let first = &ALL[..ALL.find('\n').unwrap() + 1];
    for t in [first, ALL] {
        Extensions::new().messages(t).ext().unwrap();
    }
    let ja = lensbench_core::i18n::translate;
    assert_eq!(ja("ext-test scoped 3"), "拡張の試験 3");
    assert_eq!(ja("ext-test second 4"), "二つ目 4");
}
