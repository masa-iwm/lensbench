//! `lensbench_formats::zmx::tol` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_formats::zmx::tol::*;

#[test]
fn reads_rows_in_order() {
    let txt = [
        "VERS 260327 42",
        "MODE SEQ",
        "UNIT IN X W X CM MR CPMM",
        "ENPD 10",
        "SURF 0",
        "  TYPE STANDARD",
        "  DISZ INFINITY",
        "SURF 1",
        "  STOP",
        "  TYPE STANDARD",
        "  DISZ 5",
        "SURF 2",
        "  TYPE STANDARD",
        "  DISZ 0",
        "EFFL 0 1 0 0 0 0 100 1 0 0",
        "TOL TOFF   0   0 0.0000000000000000E+00 0.0000000000000000E+00   0 0 0 0 0",
        "TOL TTHI   1   1 -5.0000000000000003E-02 5.0000000000000003E-02   0 0 0 0 0",
        "TOL TEDX   1   2 -2.0E-02 2.0E-02   0 0 0 0 0",
        "MNUM 1 1",
    ]
    .join("\n");
    let d = tolerance_data_text(&txt).unwrap();
    assert_eq!(d.lens_unit_mm, 25.4);
    assert_eq!(d.rows.len(), 3);
    assert_eq!(d.rows[1].op, "TTHI");
    assert_eq!(d.rows[1].row, 2);
    assert_eq!(d.rows[1].ints, [1, 1]);
    assert_eq!(d.rows[1].min, -0.05);
    assert_eq!(d.rows[2].ints, [1, 2]);
    assert_eq!(d.rows[2].max, 0.02);
    assert_eq!(d.rows[2].rest, vec![0.0; 5]);
}
