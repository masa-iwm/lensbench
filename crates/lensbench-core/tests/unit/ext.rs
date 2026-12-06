//! `lensbench_core::ext` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::catalog::LensCatalogSource;
use lensbench_core::error::Result;
use std::sync::Arc;

use lensbench_core::catalog::CatalogLens;
use lensbench_core::ext::*;
use std::path::Path;

struct Src(&'static str);
impl LensCatalogSource for Src {
    fn extensions(&self) -> &[&str] {
        std::slice::from_ref(&self.0)
    }
    fn load(&self, _: &Path) -> Result<Vec<CatalogLens>> {
        Ok(Vec::new())
    }
}

fn exts(e: &Ext) -> Vec<String> {
    e.catalog_sources()
        .iter()
        .map(|s| s.extensions()[0].to_string())
        .collect()
}

/// 文脈で渡した表は、その計算と作業のスレッドだけに効き、外（既定）には漏れない
#[test]
fn scoped_table_does_not_leak() {
    let mut a = Ext::new();
    a.add_catalog_source(Arc::new(Src("lbext-a")));
    let a = Arc::new(a);
    with(a.clone(), || {
        assert_eq!(exts(&current())[0], "lbext-a");
        let v = lensbench_core::with_threads(Some(3), || {
            lensbench_core::par::map(&[1, 2, 3, 4], |_| exts(&current())[0].clone())
        });
        assert!(v.iter().all(|x| x == "lbext-a"), "{v:?}");
    });
    assert!(!exts(&current()).contains(&"lbext-a".to_string()));
    // 同梱の形式は最後、足したものは新しい順
    let mut b = Ext::new();
    b.add_catalog_source(Arc::new(Src("x")))
        .add_catalog_source(Arc::new(Src("y")));
    assert_eq!(exts(&b), ["y", "x", "lbcat", "zmx"]);
}

/// 同梱の面のモデルがあり、無い名前は誤り。merge は other が勝つ
#[test]
fn surface_models_and_merge() {
    let e = Ext::default();
    assert!(e.surface_model("ideal_mapping").is_ok());
    assert!(e.surface_model("nope").is_err());
    let mut a = Ext::new();
    a.remove_surface_model("ideal_mapping");
    assert!(a.surface_models().is_empty());
    a.merge(&e);
    assert_eq!(a.surface_models(), ["ideal_mapping"]);
}

/// 上の層の表は型ごと。写した表を変えても元は変わらない
#[test]
fn slots_are_per_type_and_copy_on_write() {
    #[derive(Clone, Default, Debug, PartialEq)]
    struct Names(Vec<&'static str>);
    let mut a = Ext::new();
    assert!(a.slot::<Names>().is_none());
    a.slot_mut::<Names>().0.push("x");
    let mut b = a.clone();
    b.slot_mut::<Names>().0.push("y");
    assert_eq!(a.slot::<Names>().unwrap().0, ["x"]);
    assert_eq!(b.slot::<Names>().unwrap().0, ["x", "y"]);
    assert!(a.slot::<u32>().is_none());
    with(Arc::new(b), || {
        assert_eq!(current().slot::<Names>().unwrap().0.len(), 2);
    });
}

#[test]
fn update_default_can_read_the_table() {
    // f の中で今の表を読んでも止まらない（表は変えない: ほかの試験と共有のプロセスの既定）
    let n = update_default(|_| exts(&current()).len());
    assert_eq!(n, exts(&default_ext()).len());
}
