//! 差し替え探索のパネルの設定の欄: 型・既定・範囲は設定の型 [`SwapSpec`] のスキーマから取り、ここには欄の名前・説明・
//! 並びだけを置く（[`crate::run_set::desc`]）。

use lensbench_design::swap::SwapSpec;

use crate::run_set::desc::{Desc, Field};

/// 入切の組（省けばしない設定のオブジェクト）
const SECTIONS: [&str; 4] = ["prescreen", "beam", "hammer", "paraxial"];

/// 一緒に使えない組（入れた組のほかを切る）
pub const METHODS: [&str; 3] = ["prescreen", "beam", "hammer"];

/// いつも出す欄
pub const RUN_FIELDS: &[&str] = &[
    "merit",
    "reference",
    "rings",
    "iters",
    "efl",
    "max_count",
    "clear_aperture",
    "jac",
];

/// 入切のある組と、入れたときの欄
pub const SECTION_FIELDS: [(&str, &[&str]); 4] = [
    ("prescreen", &["prescreen.rings", "prescreen.keep"]),
    ("beam", &["beam.width", "beam.passes"]),
    (
        "hammer",
        &[
            "hammer.rounds",
            "hammer.seconds",
            "hammer.batch",
            "hammer.seed",
        ],
    ),
    ("paraxial", &["paraxial.efl_tol"]),
];

pub const FIELDS: &[Field] = &[
    Field::new("merit", "Merit function").labels(&["RMS spot", "RMS wavefront"]),
    Field::new("reference", "Reference").labels(&["Centroid", "Chief ray"]),
    Field::new("rings", "Rings"),
    Field::new("iters", "Iterations per set"),
    Field::new("efl", "Target focal length").hint("Off"),
    Field::new("max_count", "Max sets"),
    Field::new("clear_aperture", "Clear aperture condition").tip("Require the pupil-edge rays of every field to stay inside the radius on each surface of the swapped lenses"),
    Field::new("jac", "Derivatives").labels(&[
        "All forward differences",
        "All finite differences",
        "Analytic (where possible)",
    ]),
    Field::new("prescreen", "Coarse prescreen").tip("Optimize all sets with fewer rings first, then re-optimize only the best sets with the full settings (faster with many sets)"),
    Field::new("prescreen.rings", "Rings"),
    Field::new("prescreen.keep", "Keep"),
    Field::new("beam", "Beam search per lens").tip("Instead of all sets, advance one lens at a time, trying all its candidates and keeping the best choices (much fewer sets; may miss the best of the full search)"),
    Field::new("beam.width", "Keep"),
    Field::new("beam.passes", "Passes"),
    Field::new("hammer", "Hammer").tip("Instead of all sets, start from the project's lenses and repeatedly try nearby choices (by focal length) per round, moving to better sets (sometimes a worse one) until the limit or until stopped. The same seed and rounds give the same result; may miss the best of the full search"),
    Field::new("hammer.rounds", "Rounds").tip("Maximum number of rounds. 0: until stopped (or the time limit)"),
    Field::new("hammer.seconds", "Time limit [s]").tip("Stop at the end of the round after this many seconds. 0: no limit"),
    Field::new("hammer.batch", "Trials per round"),
    Field::new("hammer.seed", "Random seed"),
    Field::new("paraxial", "Paraxial prescreen").tip("Drop sets that cannot reach the target focal length anywhere in the gap ranges, without tracing rays (needs a target focal length)"),
    Field::new("paraxial.efl_tol", "Focal length tolerance").example("1 %"),
];

fn schema() -> serde_json::Value {
    lensbench_project::schema::gen::<SwapSpec>()
}

/// 差し替え探索の設定の記述
pub static DESC: Desc = Desc::new("swap", FIELDS, &SECTIONS, schema);
