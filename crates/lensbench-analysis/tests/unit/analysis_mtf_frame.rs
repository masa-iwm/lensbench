//! `lensbench_analysis::analysis::mtf_frame` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::analysis::mtf_frame::MtfFrame;

#[test]
fn identity_and_rotated_pupil_points() {
    assert_eq!(MtfFrame::IDENTITY.pupil_xy(0.3, -0.2), (0.3, -0.2));
    let t = [0.6, 0.8];
    let f = MtfFrame {
        s: [t[1], -t[0]],
        t,
        id: false,
        ..MtfFrame::IDENTITY
    };
    // 子午の 1 は t、球欠の 1 は s
    assert_eq!(f.pupil_xy(0.0, 1.0), (0.6, 0.8));
    let (x, y) = f.pupil_xy(1.0, 0.5);
    assert!((x - (0.8 + 0.3)).abs() < 1e-15 && (y - (-0.6 + 0.4)).abs() < 1e-15);
}
