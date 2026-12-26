//! 近い実在のガラス（`glass-near`）: 計算は [`lensbench_design::glass_near`]。ここは設定と候補の表（カタログの読み込み）

use std::collections::HashSet;

use lensbench_analysis::{Analysis, Cx, Meta};
use lensbench_core::glass::{base_name, qualified, Glass};
use lensbench_core::{Error, Result, SurfList, System};
use lensbench_design::dls_spec::OptimizeParams;
use lensbench_design::glass_near::{model_surfaces, near, NearOut};
use lensbench_design::glass_sub::Closeness;
use lensbench_optim::Problem;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// 近い実在のガラスの設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct GlassNearParams {
    /// Surfaces whose glass to look for (all the surfaces with a model glass if omitted)
    pub surfaces: SurfList,
    /// Glass catalogs to choose from, separated by commas (SCHOTT,OHARA). All the catalogs in the glass folders and the built-in ones if omitted
    pub catalogs: String,
    /// Number of glasses for each surface, closest first. If none of them covers the system's wavelengths, the closest one that does is added
    #[schemars(extend("x-min" = 1))]
    pub count: usize,
    /// Step of nd in the closeness (Δnd / nd_step)² + (Δvd / vd_step)²
    pub nd_step: f64,
    /// Step of vd in the closeness
    pub vd_step: f64,
    /// Adds (ΔPgF / dpgf_step)² to the closeness (ΔPgF is not compared if omitted)
    pub dpgf_step: Option<f64>,
    /// Merit function to compare the glasses with: settings of optimize (merit, reference, rings, terms and so on; variables and searches are not used). RMS spot radius if omitted
    #[schemars(with = "Map<String, Value>", extend("x-kind" = "json"))]
    pub merit: Option<Box<OptimizeParams>>,
}

impl Default for GlassNearParams {
    fn default() -> Self {
        let c = Closeness::default();
        GlassNearParams {
            surfaces: SurfList::default(),
            catalogs: String::new(),
            count: 8,
            nd_step: c.nd_step,
            vd_step: c.vd_step,
            dpgf_step: c.dpgf_step,
            merit: None,
        }
    }
}

pub(super) struct GlassNear;

/// 候補の表: 系に読み込んだガラスは系の名前のまま、ほかはフォルダと同梱のカタログから `名前@カタログ`（系に同じカタログの同じ
/// ガラスがあれば足さない）。catalogs が空なら全部のカタログ
fn pool(s: &System, dirs: &[std::path::PathBuf], catalogs: &str) -> Result<Vec<(String, Glass)>> {
    let names = catalogs.split(',').map(str::trim);
    let want: Vec<&str> = names.filter(|c| !c.is_empty()).collect();
    let wanted = |c: &str| want.is_empty() || want.iter().any(|w| w.eq_ignore_ascii_case(c));
    let sets = crate::browse::glass_sets(dirs);
    let missing = want.iter().filter(|w| {
        let is = |c: &str| c.eq_ignore_ascii_case(w);
        !sets.iter().any(|(n, _, _)| is(n)) && !s.glasses.values().any(|g| is(&g.catalog))
    });
    let missing: Vec<&str> = missing.copied().collect();
    if !missing.is_empty() {
        let list = missing.join(", ");
        return Err(Error::Invalid(format!("glass catalogs not found: {list}")));
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    // 名前だけで引けるものを先に（同じガラスが `名前@カタログ` でも引けるとき）
    let mut own: Vec<(&String, &Glass)> = s.glasses.iter().collect();
    own.sort_by_key(|(n, _)| (n.contains('@'), n.as_str()));
    for (n, g) in own {
        let first = seen.insert((base_name(n).to_uppercase(), g.catalog.to_uppercase()));
        if first && wanted(&g.catalog) {
            out.push((n.clone(), g.clone()));
        }
    }
    for (stem, _, gs) in &sets {
        for (n, g) in gs.iter().filter(|_| wanted(stem)) {
            let c = if g.catalog.is_empty() {
                stem
            } else {
                &g.catalog
            };
            if seen.insert((n.to_uppercase(), c.to_uppercase())) {
                out.push((qualified(n, c), g.clone()));
            }
        }
    }
    Ok(out)
}

/// 系 s の評価関数（変数・構成は見ない）と注意。光線の届かない視野の項のように、今の系で値の無い項は外す
fn merit_of(s: &System, op: Option<&OptimizeParams>) -> Result<(Problem, Option<String>)> {
    let mut op = op.cloned().unwrap_or_default();
    op.vars.clear();
    op.configs.clear();
    let (mut p, _) = op.problem_with(vec![s.clone()], &[])?;
    p.check()?;
    let Err(e) = p.merit(&[]) else {
        return Ok((p, None));
    };
    // 止まる光線のある系（広角の系の端の視野など）は、止まった光線をけられと同じに外して比べる
    p.stopped_as_vignetted = true;
    if p.merit(&[]).is_ok() {
        return Ok((p, None));
    }
    let n = p.terms.len();
    let terms = std::mem::take(&mut p.terms);
    for t in terms {
        let mut one = p.clone();
        one.terms = vec![t.clone()];
        match one.merit(&[]) {
            Ok(_) => p.terms.push(t),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(_) => {}
        }
    }
    if p.terms.is_empty() {
        return Err(e);
    }
    let left = n - p.terms.len();
    let note = format!("{left} of the {n} merit function terms have no value in this system (such as fields with no rays) and are left out");
    Ok((p, Some(note)))
}

impl Analysis for GlassNear {
    type Params = GlassNearParams;
    type Output = NearOut;
    fn meta(&self) -> Meta {
        Meta {
            name: "glass-near",
            about: "Real glasses close to the model glass of a surface, with the merit function after only changing the glass",
            help: "Real glasses close to the index and dispersion of surfaces (model glasses, media given only by an index, or catalog glasses), closest first by sqrt((Δnd / nd_step)² + (Δvd / vd_step)²), the same closeness as the glass substitution of optimize. Each glass comes with nd, vd and ΔPgF at the system's temperature and pressure and their differences, whether the system's wavelengths are inside the range of its dispersion formula, the relative cost and status of the catalog, and the merit function when only the glass is changed (nothing is optimized; merit0 is the current value, merit_all the value with every surface on its closest glass). The system is not changed. glass is the name to write as the material: name@catalog when the catalog is not one of the system's",
        }
    }
    fn run(&self, cx: &Cx<'_>, a: &GlassNearParams) -> Result<NearOut> {
        let s = cx.system;
        let mut faces = a.surfaces.indices(s)?;
        if faces.is_empty() {
            faces = model_surfaces(s);
        }
        if faces.is_empty() {
            return Err(Error::Invalid(
                "the system has no model glass (give surfaces to look for glasses close to a catalog glass)"
                    .into(),
            ));
        }
        let mut seen = HashSet::new();
        faces.retain(|j| seen.insert(*j));
        let dirs = cx.source.map_or(&[][..], |s| s.glass_dirs());
        let pool = pool(s, dirs, &a.catalogs)?;
        let near_by = Closeness {
            nd_step: a.nd_step,
            vd_step: a.vd_step,
            dpgf_step: a.dpgf_step,
        };
        // 評価関数が計算できない系・項でも、候補は出す
        let (merit, note) = match merit_of(s, a.merit.as_deref()) {
            Ok((p, note)) => (Some(p), note),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => (None, Some(format!("the merit function has no value: {e}"))),
        };
        let mut out = near(s, &faces, &pool, a.count, &near_by, merit.as_ref())?;
        out.notes.extend(note);
        Ok(out)
    }
}
