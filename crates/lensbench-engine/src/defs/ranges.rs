//! 動かす量の範囲の確かめ（`range-check`）: プロジェクトの状態・光束を全部回して、範囲（`ranges`）の外の値、機構部品の
//! 当たり（`mech-check` の `fit`）、機構のケラレの割合を 1 つの表にする

use lensbench_core::mem::Load;
use lensbench_core::{Error, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use lensbench_analysis::{Analysis, Cx, Meta};

/// 範囲の確かめの設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct RangeCheckParams {
    /// Rays over the pupil for the mechanical vignetting (as in mech-check)
    #[schemars(extend("x-min" = 1))]
    pub rays: usize,
}

impl Default for RangeCheckParams {
    fn default() -> Self {
        RangeCheckParams {
            rays: lensbench_core::mech::PUPIL_RAYS,
        }
    }
}

pub(super) struct RangeCheck;

/// 確かめる組: 状態と光束の名前（無ければ状態を当てない 1 つ）
fn cases(p: &lensbench_project::Project) -> Vec<Option<String>> {
    let mut v: Vec<Option<String>> = p
        .states
        .iter()
        .map(|s| Some(s.name.clone()))
        .chain(p.beams.iter().map(|b| Some(b.name.clone())))
        .collect();
    if v.is_empty() {
        v.push(None);
    }
    v
}

impl Analysis for RangeCheck {
    type Params = RangeCheckParams;
    type Output = Value;
    fn meta(&self) -> Meta {
        Meta {
            name: "range-check",
            about: "Range check: values outside the ranges, mechanical collisions and vignetting for every state and beam",
            help: "Range check of a project file over every state and beam (the project itself if it has neither): the values of the quantities given in ranges (air thickness, group shift, decenter, tilt, system values) and whether each is inside its range (a range from a catalog stage is its center ± half the travel), the mechanical fit issues of mech-check (collision, overlap, protrude, loose, rod) and the largest fraction of rays first clipped by a mechanical part over the fields and wavelengths (mech_clipped_max_pct). ok is false when a value is outside its range or a fit issue is an error",
        }
    }
    fn memory(&self, cx: &Cx<'_>, a: &RangeCheckParams) -> Vec<Load> {
        vec![Load::new("rays", &[a.rays, cx.system.fields.len()], 320)]
    }
    fn run(&self, cx: &Cx<'_>, a: &RangeCheckParams) -> Result<Value> {
        let src = cx.source()?;
        let Some(text) = src.project_text()? else {
            return Err(Error::Invalid(
                "range-check is only for project files (.json)".into(),
            ));
        };
        if a.rays == 0 {
            return Err(Error::Invalid("rays must be 1 or more".into()));
        }
        let written = lensbench_project::Project::from_json(&text)?;
        if written.ranges.is_empty() && written.mechanics.is_empty() {
            return Err(Error::Invalid(
                "the project has no ranges and no mechanical parts".into(),
            ));
        }
        let mut notes = Vec::new();
        // ステージの品を引く範囲は、品のストロークを入れたもの
        let p = if written.has_stage_ranges() {
            let t = src.project_devices(&mut notes)?.unwrap_or(text);
            lensbench_project::Project::from_json(&t)?
        } else {
            written.clone()
        };
        let ranges: Vec<Value> = p
            .ranges
            .iter()
            .zip(&written.ranges)
            .map(|(r, w)| {
                let stage = w.stage.as_ref().map(|s| format!("{}:{}", s.vendor, s.part));
                json!({"value": r.value, "min": r.min, "max": r.max, "stage": stage})
            })
            .collect();
        let (px, py) = lensbench_core::mech::pupil_points(a.rays);
        let mut rows = Vec::new();
        let mut all_ok = true;
        let moves: Vec<lensbench_project::motions::MotionPos> = (src.motions()?.into_iter())
            .map(|(name, at)| lensbench_project::motions::MotionPos { name, at })
            .collect();
        for case in cases(&p) {
            let q = match &case {
                Some(n) => p.with_state(n)?,
                None => p.clone(),
            }
            .with_positions(&moves, case.as_deref())?;
            let what = case.clone().unwrap_or_default();
            let values: Vec<Value> = q
                .range_values()
                .map_err(|e| format!("{what}: {e}"))?
                .iter()
                .map(|v| json!({"value": p.ranges[v.range].value, "v": v.value, "ok": v.ok}))
                .collect();
            let out = values.iter().filter(|v| v["ok"] == false).count();
            let (mut fit, mut clipped) = (Vec::new(), Value::Null);
            let mut fit_errors = 0;
            if !p.mechanics.is_empty() {
                let s = match &case {
                    Some(n) => src.variant(n, &mut notes)?,
                    None => cx.system.clone(),
                };
                for f in lensbench_core::mech::fit_check(&s, &s.mechanics)? {
                    fit_errors += usize::from(f.error);
                    fit.push(json!({
                        "kind": f.kind, "error": f.error,
                        "part": s.mechanics[f.part].name,
                        "other": f.other.map(|o| s.mechanics[o].name.clone()),
                        "surface": f.surface, "value": f.value, "message": f.message,
                    }));
                }
                let fields: Vec<usize> = (0..s.fields.len()).collect();
                let waves: Vec<usize> = (0..s.wavelengths.len()).collect();
                let v =
                    lensbench_core::mech::vignetting(&s, &s.mechanics, &fields, &waves, &px, &py)?;
                // 部品が最初に切った光線の割合（部品より先に開口で切れた光線は数えない）の、視野・波長で最大
                let worst = v
                    .iter()
                    .map(|r| {
                        let n: usize = r.first.iter().sum();
                        100.0 * n as f64 / r.launched.max(1) as f64
                    })
                    .fold(0.0, f64::max);
                clipped = json!(worst);
            }
            let ok = out == 0 && fit_errors == 0;
            all_ok &= ok;
            rows.push(json!({
                "state": case, "ok": ok, "out_of_range": out, "values": values,
                "fit": fit, "mech_clipped_max_pct": clipped,
            }));
        }
        let mut seen = std::collections::HashSet::new();
        notes.retain(|n| seen.insert(n.clone()));
        Ok(json!({
            "ok": all_ok, "ranges": ranges, "pupil_rays": px.len(),
            "states": rows, "notes": notes,
        }))
    }
}
