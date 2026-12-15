//! 最適化のパネルの設定の欄: 型・既定・範囲は設定の型 [`OptimizeParams`] のスキーマから取り、ここには欄の名前・説明・
//! 並びだけを置く（[`crate::argform::schema`]）。

use std::sync::OnceLock;

use lensbench_design::dls_spec::OptimizeParams;
use lensbench_design::glass_sub::STATUS_NAMES;

use crate::argform::schema::Field;
use crate::argform::ArgSpec;

/// 入切の組（省けばしない設定のオブジェクト）
pub(crate) const SECTIONS: [&str; 3] = ["hammer", "best_asphere", "glass"];

pub(crate) const FIELDS: &[Field] = &[
    Field::new("merit", "Default").labels(&["RMS spot", "RMS wavefront", "Off"]),
    Field::new("rings", "Rings"),
    Field::new("reference", "Reference").labels(&["Centroid", "Chief ray"]),
    Field::new("iters", "Max iterations"),
    Field::new("jac", "Derivatives").labels(&[
        "Analytic (where possible)",
        "All finite differences",
        "All forward differences",
    ]),
    Field::new("qr", "Solve steps by QR").tip("Solve each step by QR instead of the normal equations (no squaring of the condition number; the path can differ by rounding on ill-conditioned problems)"),
    Field::new("active_set", "Hold variables at their bounds").tip("Bounds: fix variables that a step would take out of range at the bound and solve again for the rest (instead of clipping each component)"),
    Field::new("stopped_as_vignetted", "Drop stopped rays").tip("Drop stopped rays (total internal reflection, missing a surface) like vignetted rays instead of failing the evaluation"),
    Field::new("gtol", "Gradient stop").tip("Stop when the largest cosine between the residuals and a variable's column is below this (0: no gradient test)"),
    Field::new("configs", "Config")
        .ty("keys")
        .hint("Open system only")
        .tip("To optimize several configurations together, list .zmx configuration numbers or state names separated by commas (configuration numbers of terms and variables follow this order)."),
    Field::new("starts", "Start points").tip("Global search: optimize from this many start points (the current values first) in parallel and keep the best solutions. Variables with both bounds are drawn in their range, others around their value. 0 or 1: local optimization only"),
    Field::new("seed", "Random seed"),
    Field::new("keep", "Solutions to keep").tip("Number of distinct solutions to keep (best first)"),
    Field::new("spread", "Spread of unbounded variables").tip("Spread of variables without bounds, relative to max(|value|, typical size of the kind)"),
    Field::new("hammer", "Hammer").tip("After the optimization (or the global search), repeatedly perturb the current solution strongly and optimize it locally, keeping the best solutions (OpticStudio's Hammer). The same seed and rounds give the same result. Uses the seed, solutions to keep and spread above"),
    Field::new("hammer.rounds", "Rounds").tip("Maximum number of rounds. 0: until stopped (or the time limit)"),
    Field::new("hammer.seconds", "Time limit [s]").tip("Stop at the end of the round after this many seconds. 0: no limit"),
    Field::new("hammer.batch", "Trials per round").tip("Perturbed solutions optimized in parallel in each round"),
    Field::new("best_asphere", "Find the best asphere").tip("After the optimization, make each candidate surface an even asphere in turn, optimize with its conic and even terms added level by level, and rank the surfaces (like OpticStudio's Find Best Asphere). The system is not changed"),
    Field::new("best_asphere.surfaces", "Surfaces")
        .hint("All")
        .tip("Candidate surfaces (comma-separated). Empty: every refracting or reflecting standard or even asphere surface"),
    Field::new("best_asphere.terms", "Even terms up to").tip("Highest number of even terms from r⁴ (1: r⁴, 2: up to r⁶ ...)"),
    Field::new("best_asphere.conic", "Conic"),
    Field::new("glass", "Substitute glasses after optimizing").tip("Choose the glass of the listed surfaces from catalog glasses: for each surface, the candidates nearest in nd and vd to its current medium are tried with the variables re-optimized. Model glasses and surfaces with dn/disp are always replaced by a real glass; real glasses only when the merit improves"),
    Field::new("glass.surfaces", "Surfaces to substitute")
        .example("1, 3, 6")
        .required(),
    Field::new("glass.catalogs", "Glass catalogs")
        .hint("System glasses")
        .tip("To apply a substituted glass, its catalog must be one of the system's glass catalogs."),
    Field::new("glass.candidates", "Candidates per surface"),
    Field::new("glass.passes", "Max passes"),
    Field::new("glass.max_cost", "Max relative cost").tip("Candidates: upper limits from the catalog (relative cost and resistance classes). Empty: no limit. With no filter at all, the system's glass substitution template (GSTD of a .zmx) is used when it is on. Glasses without the value are kept unless excluded"),
    Field::new("glass.max_cr", "Max CR class"),
    Field::new("glass.max_fr", "Max FR class"),
    Field::new("glass.max_sr", "Max SR class"),
    Field::new("glass.max_ar", "Max AR class"),
    Field::new("glass.max_pr", "Max PR class"),
    Field::new("glass.exclude_incomplete", "Exclude glasses without the value").tip("Drop candidates that have no value for a property with a limit (a relative cost or class of 0 counts as no value, except FR)"),
    Field::new("glass.status", "Catalog status")
        .ty("set")
        .choices(&STATUS_NAMES, &["Standard", "Preferred", "Obsolete", "Special", "Melt"])
        .tip("Candidates: only glasses of the checked statuses. None checked: all. Glasses without a status are kept"),
    Field::new("glass.exclude", "Excluded glasses")
        .example("N-LASF9, F2@OHARA")
        .tip("Glasses never used as candidates (comma-separated; NAME@CATALOG for one catalog's glass). A current glass that fails the filter is always replaced"),
    Field::new("glass.nd_step", "nd step").tip("Candidates are the nearest in (Δnd / nd step)² + (Δvd / vd step)² (+ (ΔPgF / ΔPgF step)² when given)"),
    Field::new("glass.vd_step", "vd step"),
    Field::new("glass.dpgf_step", "ΔPgF step").hint("None"),
];

/// 欄の一覧（プロセスの中で 1 度だけ作る）
pub(crate) fn specs() -> &'static [ArgSpec] {
    static S: OnceLock<Vec<ArgSpec>> = OnceLock::new();
    S.get_or_init(|| {
        crate::argform::schema::specs(&lensbench_project::schema::gen::<OptimizeParams>(), FIELDS)
    })
}
