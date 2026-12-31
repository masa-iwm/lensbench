//! 公差のパネルの設定の欄: 型・既定・範囲は設定の型 [`TolSpec`] のスキーマから取り、ここには欄の名前・説明・
//! 並びだけを置く（[`crate::run_set::desc`]）。玉・群・個別の公差の表、補償子・評価関数の項・構成は欄でなく
//! 表と最適化のパネルの欄で持つ。

use lensbench_design::tol_spec::TolSpec;

use crate::run_set::desc::{Desc, Field};

/// 入切の組（省けばしない設定のオブジェクト）
const SECTIONS: [&str; 3] = ["radial", "along", "inverse"];

pub const FIELDS: &[Field] = &[
    Field::new("preset", "Lens tolerance set")
        .ty("choice")
        .choices(
            &["commercial", "precision", "high", "none"],
            &["Commercial", "Precision", "High", "Off"],
        )
        .tip("A set covers radius, center thickness, wedge, index, dispersion, lens decenter and tilt, and the air gap after the lens (commercial: ±0.2%, ±0.15 mm, 3′, ±0.001, ±1%, ±0.1 mm, 3′, ±0.1 mm)."),
    Field::new("catalog", "Catalog tolerances").tip("Catalog lenses use catalog tolerances (catalog_tols in the settings; otherwise center thickness ±0.1 mm, focal length ±2%, centration 5′)"),
    Field::new("dist", "Distribution")
        .ty("choice")
        .choices(
            &["normal", "uniform", "end"],
            &["Normal (±2σ)", "Uniform", "End (± limits)"],
        ),
    Field::new("radial", "Pair x/y in a circle").tip("Pair x/y of decenters, tilts and wedges within a circle (magnitude at most the tolerance)"),
    Field::new("radial.dist", "Distribution in the circle")
        .ty("choice")
        .choices(&["uniform", "normal"], &["Uniform", "Normal (radius 2σ)"])
        .tip("Isotropic 2D normal truncated at the circle; 86% fall within 2σ"),
    Field::new("wedge_face", "Wedge face")
        .labels(&["Back face", "Front face"])
        .tip("Front/back refer to the lens's own orientation (as in the catalog or .zmx). The same face is used for reversed lenses and lenses traversed twice via a mirror"),
    Field::new("along", "Along a zoom or focus motion").tip("Evaluates positions over the whole motion of the project at once (the states are not used). The other tolerances shift every position by the same amount"),
    Field::new("along.motion", "Motion").hint("Zoom, or the first motion"),
    Field::new("along.points", "Positions"),
    Field::new("along.cam", "Cam error ± [mm]")
        .ty("json")
        .hint("None")
        .tip("Error of each moved group shift or gap, drawn separately at each position. One number for all of them (such as 0.02), or {\"G2.shift\": 0.02, \"G3.shift\": 0.01}. Empty: no cam error"),
    Field::new("along.focus", "Focus adjustment")
        .labels(&["Once for all positions", "At each position"])
        .tip("Once: the compensators move by the same amount at every position (adjusted at assembly and kept while zooming). At each position: re-adjusted at every position"),
    Field::new("trials", "Trials"),
    Field::new("seed", "Random seed"),
    Field::new("comp_iters", "Compensator iterations"),
    Field::new("sensitivity", "Sensitivities").tip("Also compute sensitivities (each tolerance at its limits)"),
    Field::new("comp_mode", "Compensation")
        .labels(&["Optimize (DLS)", "Paraxial focus", "None"])
        .tip("Paraxial focus keeps the paraxial image distance by the thickness before the image (the compensators are not used); None evaluates without compensation"),
    Field::new("method", "Evaluation")
        .labels(&["Surrogate model", "Full trace of each trial"])
        .tip("The surrogate model evaluates the trials and sensitivities from first-order sensitivities at the nominal system, checks some of them by full traces, and traces every trial fully when the difference exceeds the allowed value"),
    Field::new("surrogate_tol", "Allowed difference").tip("Largest difference between the surrogate model and full traces in the merit function and each term, relative to their change (surrogate_tol)"),
    Field::new("inverse", "Inverse sensitivity").tip("Tightens each tolerance limit (each side separately) until the criterion reaches the value; limits are never widened. Monte Carlo then uses the tightened limits"),
    Field::new("inverse.limit", "Limit (criterion value)").example("0.02"),
    Field::new("inverse.increment", "Increment (change from nominal)").example("0.003"),
    Field::new("inverse.skip", "Do not adjust")
        .ty("names")
        .example("lens1 dx, 3.t"),
    Field::new("inverse.rtol", "Solve tolerance").tip("Stop tightening when the criterion is within this fraction of the limit"),
    Field::new("stopped_as_vignetted", "Skip rays that cannot be traced").tip("Rays stopped by total reflection or by missing a surface are left out like vignetted rays. Off: such a trial fails"),
    Field::new("percentiles", "Percentiles"),
    Field::new("merit", "Default").labels(&["RMS wavefront", "RMS spot", "Off"]),
    Field::new("rings", "Rings"),
    Field::new("reference", "Reference").labels(&["Centroid", "Chief ray"]),
    Field::new("threads", "Threads").hint("Auto"),
    Field::new("samples", "Samples").tip("Include each trial's deltas and evaluation in the result (samples)"),
];

fn schema() -> serde_json::Value {
    lensbench_project::schema::gen::<TolSpec>()
}

/// 公差の設定の記述
pub static DESC: Desc = Desc::new("tol", FIELDS, &SECTIONS, schema);

impl super::TolSet {
    /// 公差の組に続けて出す欄（分布・x/y の組・くさびの面）
    pub fn dist_fields(&self) -> Vec<&'static str> {
        let mut v = vec!["dist", "radial"];
        if DESC.on(&self.set, "radial") {
            v.push("radial.dist");
        }
        v.push("wedge_face");
        v
    }

    /// 既定の評価関数を足すか（足さなければ項だけ）
    pub fn has_merit(&self) -> bool {
        DESC.val(&self.set, "merit") != "none"
    }

    /// 既定の評価関数の欄
    pub fn merit_fields(&self) -> Vec<&'static str> {
        match self.has_merit() {
            true => vec!["merit", "rings", "reference"],
            false => vec!["merit"],
        }
    }

    /// 動きに沿って評価するか（構成の並びは使わない）
    pub fn along(&self) -> bool {
        DESC.on(&self.set, "along")
    }

    /// 評価する状態の欄（動きに沿って評価するときは、位置を並べるので無い）
    pub fn state_fields(&self) -> Vec<&'static str> {
        match self.along() {
            true => Vec::new(),
            false => vec!["configs"],
        }
    }

    /// 試行の欄
    pub fn run_fields(&self) -> Vec<&'static str> {
        let mut v = vec!["along"];
        if self.along() {
            v.extend(["along.motion", "along.points", "along.cam", "along.focus"]);
        }
        v.extend([
            "trials",
            "seed",
            "comp_iters",
            "sensitivity",
            "comp_mode",
            "method",
        ]);
        if DESC.val(&self.set, "method") == "surrogate" {
            v.push("surrogate_tol");
        }
        v.push("inverse");
        if DESC.on(&self.set, "inverse") {
            v.extend([
                "inverse.limit",
                "inverse.increment",
                "inverse.skip",
                "inverse.rtol",
            ]);
        }
        v.extend(["stopped_as_vignetted", "percentiles", "threads", "samples"]);
        v
    }
}
