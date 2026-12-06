//! `lensbench_core::waves` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_core::waves::*;

#[test]
fn wave_numbers_are_one_based() {
    assert_eq!(index(1, 3).unwrap(), 0);
    assert_eq!(index(3, 3).unwrap(), 2);
    for n in [0, 4] {
        let e = index(n, 3).unwrap_err();
        assert_eq!(
            e.message(),
            Some(format!("no wavelength {n} (1 to 3)").as_str())
        );
    }
    assert_eq!(index_opt(None, 1).unwrap(), None);
}
