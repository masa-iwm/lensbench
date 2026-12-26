//! `lensbench optimize`（減衰最小二乗の最適化）

use std::path::PathBuf;

use clap::Args;
use lensbench_design::dls_spec::{Jac, Merit, OptimizeParams, Reference, VarSpec};
use lensbench_formats::zmx_write;
use serde_json::{json, Value};

use crate::config_sel::{self, ConfigSel};
use crate::error::AppError;
use crate::search_cmd::{self, Given};
use crate::text_out::{warn_notes, warn_only_first};
use crate::{progress, zmx_merit, Common};

/// 設定の既定値（旗の既定はここから）
static OPT: std::sync::LazyLock<OptimizeParams> = std::sync::LazyLock::new(OptimizeParams::default);

#[derive(Args)]
pub(crate) struct OptimizeArgs {
    #[command(flatten)]
    pub(crate) c: Common,
    /// Settings JSON file (vars, merit, terms, configs, etc.; the format of design.optimize). Default: design.optimize of the project
    #[arg(long)]
    pub(crate) spec: Option<PathBuf>,
    /// Variables ("7.t", "lens2.tx", "G1.shift", etc.; a range is "7.t=0.5:3", one-sided "7.t=0.5:" or "7.t=:3"). More than one allowed. Replaces the variables of the settings
    #[arg(long = "var")]
    pub(crate) vars: Vec<String>,
    /// Default merit function: spot, wavefront or none (only the --term terms)
    #[arg(long, default_value_t = OPT.merit)]
    pub(crate) merit: Merit,
    /// Terms to add (JSON, e.g. '{"type":"paraxial","q":"efl","target":50,"weight":10}'; see the optimization terms in the docs for kinds and keys). More than one allowed
    #[arg(long = "term")]
    pub(crate) terms: Vec<String>,
    /// JSON file of terms to add (an array of terms)
    #[arg(long = "terms")]
    pub(crate) terms_file: Option<PathBuf>,
    /// Use the merit function saved in the .zmx (operators that can be written as terms; the others are skipped with a warning). The default merit function of --merit is not added, and every configuration the merit function uses is optimized together
    #[arg(long = "zmx-merit")]
    pub(crate) zmx_merit: bool,
    /// Reference: centroid or chief (chief ray)
    #[arg(long = "reference", default_value_t = OPT.reference)]
    pub(crate) reference: Reference,
    /// Number of rings of the Gaussian pupil quadrature
    #[arg(long, default_value_t = OPT.rings)]
    pub(crate) rings: usize,
    /// Maximum number of iterations
    #[arg(long, default_value_t = OPT.iters)]
    pub(crate) iters: usize,
    /// Jacobian: auto (analytic for terms with 2 or more analytic columns, central differences for fewer), fd (all central differences) or forward (all forward differences)
    #[arg(long, default_value_t = OPT.jac)]
    pub(crate) jac: Jac,
    #[command(flatten)]
    pub(crate) dls: search_cmd::DlsArgs,
    #[command(flatten)]
    pub(crate) search: Box<search_cmd::SearchArgs>,
    /// .zmx to write the optimized system to (the first configuration)
    #[arg(long, short)]
    pub(crate) out: Option<PathBuf>,
    #[command(flatten)]
    pub(crate) sel: ConfigSel,
    #[arg(skip)]
    pub(crate) given: search_cmd::Given,
}

/// 最適化して結果を返す（--out があれば最適化したシステムを .zmx に）
pub(crate) fn optimize(a: OptimizeArgs) -> Result<(bool, Value), AppError> {
    let e = AppError::from;
    let OptimizeArgs {
        c,
        spec,
        vars,
        mut merit,
        terms,
        terms_file,
        zmx_merit,
        mut reference,
        mut rings,
        mut iters,
        mut jac,
        mut dls,
        mut search,
        out,
        mut sel,
        given,
    } = a;
    // 土台の設定（--spec のファイルか design.optimize）に、明示した引数を上書きする
    let base = optimize_base(&c, spec.as_deref())?;
    given.or("merit", &mut merit, base.merit);
    given.or("reference", &mut reference, base.reference);
    given.or("rings", &mut rings, base.rings);
    given.or("iters", &mut iters, base.iters);
    given.or("jac", &mut jac, base.jac);
    dls.seed(
        &given,
        (
            base.qr,
            base.gtol,
            base.active_set,
            base.stopped_as_vignetted,
        ),
    );
    search.seed(&given, &base);
    base_configs(&c, &given, &base.configs, &mut sel);
    let mut vars = if given.has("vars") {
        VarSpec::parse_all(&vars).map_err(AppError::usage_of)?
    } else {
        base.vars.clone()
    };
    if vars.is_empty() {
        return Err(AppError::usage(
            "optimize: give --var, or the variables in --spec or design.optimize of the project",
        ));
    }
    let (mut systems, mut spans, states) = config_sel::optimize_systems(&c, &sel)?;
    let src = lensbench_project::open::Source::read(&c.file).ok();
    let p = src
        .as_ref()
        .and_then(|s| s.project())
        .map(|p| {
            p.with_stage_ranges(|| lensbench_project::Registered::load(&c.spec().lens_catalog))
        })
        .transpose()?;
    let s = systems[0].clone();
    let mut specs: Vec<Value> = Vec::new();
    let mut zmx_rows = Vec::new();
    if zmx_merit {
        let z = zmx_merit::terms(&c, &s, out.is_some())?;
        specs.extend(z.terms);
        if !z.systems.is_empty() {
            (systems, spans) = (z.systems, Vec::new());
        }
        zmx_rows = z.rows;
        merit = Merit::None;
    }
    lensbench_design::var_states::split_by_value(&mut vars, &systems, &spans);
    // 範囲を書いていない変数は、プロジェクトの ranges の範囲（構成ごとの状態を当てた値から）
    for w in lensbench_design::dls_spec::fill_ranges(&mut vars, p.as_deref(), &states) {
        eprintln!("{}", lensbench_core::i18n::warning(&w));
    }
    let n_zmx = specs.len();
    specs.extend(base.terms.iter().map(|t| t.to_value()));
    for t in &terms {
        specs.push(
            serde_json::from_str(t).map_err(|x| AppError::usage(format!("--term {t}: {x}")))?,
        );
    }
    if let Some(f) = &terms_file {
        let txt = lensbench_core::vfs::read_to_string(f).map_err(AppError::io_at(f))?;
        let v: Value = serde_json::from_str(&txt)
            .map_err(|x| AppError::usage(format!("{}: {x}", f.display())))?;
        match v {
            Value::Array(a) => specs.extend(a),
            v => specs.push(v),
        }
    }
    let specs = lensbench_design::merit_term::MeritTerm::list(&Value::Array(specs))
        .map_err(lensbench_core::Error::Invalid)?;
    let mut op = OptimizeParams {
        vars,
        merit,
        terms: specs,
        reference,
        rings,
        iters,
        jac,
        qr: dls.qr,
        gtol: dls.gtol,
        active_set: dls.active_set,
        stopped_as_vignetted: dls.stopped_as_vignetted,
        ..OptimizeParams::default()
    };
    search.fill(&mut op).map_err(AppError::usage)?;
    let (p, n_default) = op.problem_with(systems, &spans).map_err(e)?;
    p.check().map_err(e)?;
    let run = progress::with(c.json, || op.run_in(&p, &c.glass_dir)).map_err(e)?;
    let r = &run.result;
    if let Some(path) = &out {
        let extra: Vec<Value> = op.terms[n_zmx..].iter().map(|t| t.to_value()).collect();
        let rows = zmx_merit::rows_to_write(zmx_rows, &extra, &r.systems);
        warn_notes(zmx_write::save_with_merit(path, &r.systems[0], &rows).map_err(e)?);
        warn_only_first(&r.systems);
    }
    let stop = r.stop.as_str();
    let names = op.var_names(&p);
    let vs = search_cmd::vars_json(&names, &p, &run);
    let mut notes = run.notes(&p, &names);
    notes.extend(lensbench_design::var_states::merged_notes(
        &names, &r.x0, &run.x,
    ));
    for n in &notes {
        eprintln!("{}", lensbench_core::i18n::warning(n));
    }
    if let Some(n) = &r.note {
        eprintln!("{}", lensbench_core::i18n::warning(n));
    }
    // 足した項の値（最適化の前と後）
    let tv0 = p.term_values(&r.x0).map_err(e)?;
    let tv = run.problem.term_values(&r.x).map_err(e)?;
    let ts: Vec<Value> = op
        .terms
        .iter()
        .enumerate()
        .map(|(i, v)| json!({ "term": v, "value0": tv0[n_default + i].value(), "value": tv[n_default + i].value(), "value_kind": tv[n_default + i].kind_name() }))
        .collect();
    let mut out_v = json!({
        "merit": merit.as_str(), "merit0": r.merit0, "merit_final": r.merit, "iterations": r.iterations,
        "evals": r.evals, "stop": stop, "note": r.note, "vars": vs, "terms": ts, "history": r.history,
        "notes": notes,
    });
    search_cmd::add_search_json(&run, &mut out_v);
    Ok((c.json, out_v))
}

/// optimize の土台の設定: --spec のファイル、無ければプロジェクトの design.optimize、どちらも無ければ既定
fn optimize_base(c: &Common, spec: Option<&std::path::Path>) -> Result<OptimizeParams, AppError> {
    let v = match spec {
        Some(f) => {
            let txt = lensbench_core::vfs::read_to_string(f).map_err(AppError::io_at(f))?;
            let v: Value = serde_json::from_str(&txt)
                .map_err(|x| AppError::usage(format!("{}: {x}", f.display())))?;
            Some((f.display().to_string(), v))
        }
        None => zmx_merit::design_of(&c.file, "optimize")?
            .map(|v| (format!("{}: design.optimize", c.file.display()), v)),
    };
    match v {
        Some((at, v)) => {
            lensbench_design::dls_spec::read(&v).map_err(|x| AppError::usage(format!("{at}: {x}")))
        }
        None => Ok(OptimizeParams::default()),
    }
}

/// 土台の設定の configs（構成の番号か状態の名前）を、--cfgs・--states・--beam-paths・--beams を与えていなければ使う
fn base_configs(c: &Common, given: &Given, configs: &[Value], sel: &mut ConfigSel) {
    if configs.is_empty()
        || ["cfgs", "states", "paths", "beams"]
            .iter()
            .any(|k| given.has(k))
    {
        return;
    }
    let list = configs
        .iter()
        .map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string))
        .collect::<Vec<_>>()
        .join(",");
    if lensbench_project::open::FileKind::of(&c.file) == lensbench_project::open::FileKind::Project
    {
        sel.states = Some(list);
    } else {
        sel.cfgs = Some(list);
    }
}
