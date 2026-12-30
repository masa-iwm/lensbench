//! 書き出しの形（光線の表・画像）や系の読み方の要る解析の定義。解析の登録簿（[`lensbench_analysis::Analyses`]）に
//! 同梱の解析と並べて足す（lensbench-analysis は書き出しの lensbench-export より下の層なので、ここに置く。段階 2-3 の engine 層へ移す）

mod beams;
#[doc(hidden)]
pub mod bom;
mod cam_table;
pub use cam_table::{CamGroup, CamTableOut, CamValue};
pub mod figs;
mod glass_near;
mod imagesim;
mod interference;
mod irradiance;
mod irradiance_wave;
mod motion_check;
pub use motion_check::{
    MotionCheckOut, MotionFit, MotionGap, MotionJump, MotionMove, MotionRange, MotionTurn,
};
mod motion_curve;
pub use motion_curve::{MotionCurveOut, MotionQty, MotionWorst};
mod nsc;
mod nsc_seq;
mod pop_beam;
mod power;
pub use power::{beam_source, detector_light};
mod power_link;
mod pst;
mod sensor;
pub mod source_waves;
pub use source_waves::{SourceWavesOut, SourceWavesParams};
mod ranges;
mod states;
pub use states::{StateColumn, StateCompareOut};
#[doc(hidden)]
pub mod summary;
#[doc(hidden)]
pub mod trace;
#[doc(hidden)]
pub mod universal;

pub use summary::SummaryOut;
pub use universal::UniversalPlotOut;

/// 登録簿に足す
pub fn register(a: &mut lensbench_analysis::Analyses) {
    a.add(interference::Info);
    a.add(trace::Rays);
    a.add(trace::Pop);
    a.add(pop_beam::PopBeam);
    a.add(trace::MechCheck);
    a.add(ranges::RangeCheck);
    a.add(trace::Elements);
    a.add(interference::Interference);
    a.add(imagesim::ImageSim);
    a.add(beams::Beams);
    a.add(power::PowerBudget);
    a.add(irradiance::Irradiance);
    a.add(glass_near::GlassNear);
    a.add(bom::Bom);
    a.add(source_waves::SourceWaves);
    a.add(nsc::Nsc);
    a.add(pst::Pst);
    a.add(universal::UniversalPlot);
    a.add(summary::Summary);
    a.add(states::StateCompare);
    a.add(motion_curve::MotionCurve);
    a.add(motion_check::MotionCheck);
    a.add(cam_table::CamTable);
}
