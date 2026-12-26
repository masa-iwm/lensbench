//! `lensbench_core::text` の試験

use lensbench_core::text::*;

#[test]
fn numbers() {
    assert_eq!(fmt_num(2.0), "2");
    assert_eq!(fmt_num(-0.5), "-0.5");
    assert_eq!(fmt_num(0.1234567), "0.123457");
    assert_eq!(fmt_num(1e-3), "0.001");
    assert_eq!(fmt_num(9.99e-4), "9.99000e-4");
    assert_eq!(fmt_num(1e6 + 0.5), "1.00000e6");
    assert_eq!(fmt_sig(123.456, 3), "123");
    assert_eq!(fmt_sig(0.0012345, 2), "0.0012");
    assert_eq!(fmt_sig(0.0, 3), "0");
    assert_eq!(fmt_sig(3.2345e-7, 3), "3.23e-7");
    assert_eq!(fmt_sig(-9.996e-4, 3), "-0.001");
    // 整数は fmt_num と同じく、そのまま書く
    assert_eq!(fmt_sig(1.5e8, 2), "150000000");
}

#[test]
fn holes() {
    assert_eq!(fill("{} and {}", &[&1, &"b"]), "1 and b");
    assert_eq!(fill("{1} before {0}", &[&"a", &"b"]), "b before a");
    assert_eq!(fill("{} {}", &[&1]), "1 ");
    assert_eq!(fill("open { brace", &[]), "open { brace");
    assert_eq!(fill("{x} stays", &[&1]), "{x} stays");
}
