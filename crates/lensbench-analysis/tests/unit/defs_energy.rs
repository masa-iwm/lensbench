//! `lensbench_analysis::defs::energy` の試験（元はソースの中の単体試験。ライブラリを試験用に二重にビルドしないよう結合試験へ移した）

use lensbench_analysis::defs::energy::EnergyMethod;
use lensbench_analysis::huygens::{self};

use lensbench_analysis::defs::energy::*;

/// 自動の瞳の格子が上限に当たったときだけ注意する（Huygens は上限 256、FFT は 1024 以上、幾何と瞳を与えたときはなし）
#[test]
fn heavy_pupil_note_follows_psf() {
    let cap = huygens::HUYGENS_PUPIL_CAP;
    let n = dist_heavy_note(EnergyMethod::Huygens, None, &[(0, 64), (2, cap)]).unwrap();
    assert!(n.contains(&format!("up to {cap} at field 3")), "{n}");
    assert!(n.contains("smaller pupil"), "{n}");
    assert!(dist_heavy_note(EnergyMethod::Huygens, None, &[(0, cap - 2)]).is_none());
    assert!(dist_heavy_note(EnergyMethod::Huygens, Some(cap), &[(0, cap)]).is_none());
    assert!(dist_heavy_note(EnergyMethod::Fft, None, &[(0, cap)]).is_none());
    assert!(dist_heavy_note(EnergyMethod::Fft, None, &[(1, 1024)]).is_some());
    assert!(dist_heavy_note(EnergyMethod::Geometric, None, &[(0, 4096)]).is_none());
}
