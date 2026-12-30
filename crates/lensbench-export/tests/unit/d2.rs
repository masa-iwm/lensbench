//! `lensbench_export::d2` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_export::Rgb;

use lensbench_export::d2::*;

#[test]
fn raster_fill_and_line() {
    let mut r = Raster {
        w: 20,
        h: 20,
        px: vec![[1.0; 4]; 400],
    };
    r.fill(
        &[[2.0, 2.0], [10.0, 2.0], [10.0, 10.0], [2.0, 10.0]],
        Rgb(0, 0, 0),
    );
    // 内側は黒、外側は白、縁の画素はちょうど覆われる
    assert_eq!(r.px[5 * 20 + 5], [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(r.px[15 * 20 + 15], [1.0; 4]);
    assert_eq!(r.px[2 * 20 + 2], [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(r.px[20 + 1], [1.0; 4]);
    r.line([12.0, 15.5], [19.0, 15.5], Rgb(0, 0, 0), 1.0);
    assert_eq!(r.px[15 * 20 + 15], [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(r.px[14 * 20 + 15], [1.0; 4]);
}

#[test]
fn numbers_are_short() {
    assert_eq!(num(1.0), "1");
    assert_eq!(num(-0.0000001), "0");
    assert_eq!(num(2.5), "2.5");
}
