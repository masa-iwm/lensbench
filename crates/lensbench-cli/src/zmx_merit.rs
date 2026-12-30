//! `optimize --zmx-merit`・`tolerance --zmx-merit`: .zmx に保存したメリットファンクションを最適化・公差の評価の項にする。
//! `tolerance --zmx-tol`: .zmx に保存した公差の行を公差の設定に足す（`tolerance` の設定の組み立てもここ）

use crate::{overlay_systems, text_out::warn_notes, AppError, Common, ConfigSel};
use lensbench_core::System;
use lensbench_formats::zmx::merit::MeritRow;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// .zmx から読んだメリットファンクション
pub(crate) struct ZmxMerit {
    /// 写した項
    pub terms: Vec<Value>,
    /// 項が 2 つ以上の構成を使うときは構成 1〜n の系（1 つなら空）
    pub systems: Vec<System>,
    /// --out の .zmx にそのまま書き戻す行（写せなかった行も含む。レンズ単位が mm でなければ空）
    pub rows: Vec<MeritRow>,
}

/// .zmx の評価関数を写した項。写せない行は標準エラーへ。out は --out があるとき（読んだ行を書けなければ注意する）
pub(crate) fn terms(c: &Common, s: &System, out: bool) -> Result<ZmxMerit, AppError> {
    need_zmx(c, "--zmx-merit")?;
    let mf = lensbench_formats::zmx::merit::merit_function(&c.file)?;
    let z = lensbench_design::merit_zmx::terms_from_zmx(
        &mf,
        s.primary + 1,
        s.image(),
        &lensbench_design::merit_zmx::ZmxSys::with_configs(s),
    );
    warn_notes(z.notes);
    // 書き出す .zmx は mm なので、ほかの単位の行は長さの目標が合わない
    let rows = if mf.lens_unit_mm == 1.0 {
        mf.rows.clone()
    } else {
        if out {
            warn_notes(vec![
                "the merit function rows read from the .zmx are not written to --out (its lens unit is not mm)".into(),
            ]);
        }
        Vec::new()
    };
    let systems = if z.configs <= 1 {
        vec![]
    } else {
        let sel = ConfigSel {
            cfgs: Some(
                (1..=z.configs)
                    .map(|i| i.to_string())
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            ..Default::default()
        };
        overlay_systems(c, &sel)?
            .into_iter()
            .map(|(_, s)| s)
            .collect()
    };
    // 項にできないもの（構成・視野の番号が系に無いなど）と、その行の構成の系で計算できないもの（実像高の視野の歪曲、
    // 回転対称でない系のザイデル係数など）は、行の番号つきで飛ばす
    let check: &[System] = if systems.is_empty() {
        std::slice::from_ref(s)
    } else {
        &systems
    };
    let mut terms = Vec::new();
    let mut notes = Vec::new();
    for (t, row) in z.terms.into_iter().zip(z.sources) {
        let read = lensbench_design::merit::term_from_json(&t, check);
        match read.and_then(|t| t.check(check)) {
            Ok(()) => terms.push(t),
            Err(e) => {
                let op = mf.rows.iter().find(|r| r.row == row).map_or("", |r| &r.op);
                notes.push(format!(
                    ".zmx merit function row {row} ({op}): {e}; skipped"
                ));
            }
        }
    }
    warn_notes(notes);
    if terms.is_empty() {
        return Err(AppError::usage(format!(
            "{}: no merit function terms to use",
            c.file.display()
        )));
    }
    Ok(ZmxMerit {
        terms,
        systems,
        rows,
    })
}

/// --out の .zmx に書くメリットファンクションの行: .zmx から読んだ行と、--term・--terms の項を写した行
pub(crate) fn rows_to_write(
    zmx_rows: Vec<MeritRow>,
    terms: &[Value],
    systems: &[System],
) -> Vec<MeritRow> {
    let (more, notes) = lensbench_design::merit_zmx::rows_from_terms(terms, systems, &zmx_rows);
    warn_notes(notes);
    // 読めない行は番号（OPGT などの参照）を保つために BLNK にして元の文字をコメントに残す
    let mut rows: Vec<MeritRow> = zmx_rows
        .into_iter()
        .map(|r| {
            if r.readable() {
                r
            } else {
                MeritRow::blank(&r.text())
            }
        })
        .collect();
    rows.extend(more);
    rows
}

fn need_zmx(c: &Common, flag: &str) -> Result<(), AppError> {
    let is_zmx = c
        .file
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("zmx"));
    if !is_zmx {
        return Err(AppError::usage(format!("{flag} needs a .zmx file")));
    }
    Ok(())
}

/// `tolerance` の .zmx の引数
#[derive(clap::Args, Debug, Clone, Default)]
pub(crate) struct TolZmxArgs {
    /// Add the tolerances and compensators saved in the .zmx (Tolerance Data Editor rows that can be written as lensbench tolerances; the others are skipped with a warning). Without "preset" in the settings, the default lens tolerance set is not added ("preset": "none")
    #[arg(long = "zmx-tol")]
    pub zmx_tol: bool,
    /// Use the merit function saved in the .zmx as the criterion (its terms are added and the default merit is not used: "merit": "none")
    #[arg(long = "zmx-merit")]
    pub zmx_merit: bool,
}

/// `tolerance` の設定: --spec のファイル（無ければプロジェクトの design.tolerance）に --set の上書き、--zmx-merit・--zmx-tol、--trials・--seed の順に入れる。
/// 公差を回す構成の系も返す（.zmx の評価関数が 2 つ以上の構成を使えば構成 1〜n、でなければ s だけ）
pub(crate) fn tolerance_settings(
    c: &Common,
    spec: Option<&std::path::Path>,
    set: &[String],
    (trials, seed): (Option<usize>, Option<u64>),
    a: &TolZmxArgs,
    s: System,
) -> Result<(Value, Vec<System>), AppError> {
    let mut v = match spec {
        Some(f) => {
            let txt = lensbench_core::vfs::read_to_string(f).map_err(AppError::io_at(f))?;
            serde_json::from_str::<Value>(&txt)
                .map_err(|x| AppError::usage(format!("{}: {x}", f.display())))?
        }
        // 設定のファイルが無ければ、プロジェクトの design.tolerance
        None => {
            design_of(&c.file, "tolerance")?.unwrap_or_else(|| Value::Object(Default::default()))
        }
    };
    for t in set {
        let o: Value =
            serde_json::from_str(t).map_err(|x| AppError::usage(format!("--set {t}: {x}")))?;
        let Value::Object(o) = o else {
            return Err(AppError::usage(format!("--set {t} must be an object")));
        };
        let m = v.as_object_mut().ok_or("settings must be an object")?;
        m.extend(o);
    }
    let configs = tolerance_flags(c, a, &mut v, s)?;
    if let Some(n) = trials {
        v["trials"] = Value::from(n);
    }
    if let Some(n) = seed {
        v["seed"] = Value::from(n);
    }
    Ok((v, configs))
}

/// 設定 v と構成の系から公差の計算を組む。`along`（動きに沿った評価）があれば、系は位置ごとのものに替える
pub(crate) fn tolerance_spec(
    c: &Common,
    v: &Value,
    configs: Vec<System>,
    vendors: &HashMap<String, String>,
    reversed: &HashSet<String>,
) -> Result<
    (
        lensbench_design::montecarlo::McSpec,
        Option<lensbench_design::tol_report::AlongInfo>,
    ),
    AppError,
> {
    use lensbench_design::tolerance::{read_spec, spec_from_read};
    let mut m = read_spec(v)?;
    let Some(a) = along_systems(c, &mut m)? else {
        return Ok((spec_from_read(m, configs, vendors, reversed)?, None));
    };
    let mut ms = spec_from_read(m, a.systems, vendors, reversed)?;
    ms.names = a.names;
    ms.comp_moved = true;
    Ok((ms, Some(a.info)))
}

/// 設定 m の `along`（動きに沿った評価）の、位置ごとの系。m は位置の数だけの構成の設定になる
fn along_systems(
    c: &Common,
    m: &mut lensbench_design::tol_spec::TolSpec,
) -> Result<Option<lensbench_design::tolerance::AlongSystems>, AppError> {
    if m.along.is_none() {
        return Ok(None);
    }
    let spec = c.spec();
    let src = lensbench_project::open::Source::read(&spec.file)?;
    let mut seen: Vec<String> = Vec::new();
    let files = lensbench_engine::source::FileSource::new(&spec, None);
    let r = lensbench_design::tolerance::place_along(m, src.project(), |at| {
        let v = lensbench_analysis::Variant {
            motion: Some((at.name.clone(), at.at)),
            ..Default::default()
        };
        let mut notes = Vec::new();
        let s = lensbench_analysis::Source::load(&files, &v, &mut notes)?;
        for n in notes {
            if !seen.contains(&n) {
                seen.push(n);
            }
        }
        Ok(s)
    })?;
    warn_notes(seen);
    Ok(r)
}

/// `tolerance --zmx-merit`・`--zmx-tol` を設定 v に入れ、公差を回す構成の系を返す
fn tolerance_flags(
    c: &Common,
    a: &TolZmxArgs,
    v: &mut Value,
    s: System,
) -> Result<Vec<System>, AppError> {
    let mut configs = vec![s];
    if a.zmx_merit {
        let z = terms(c, &configs[0], false)?;
        if !z.systems.is_empty() {
            configs = z.systems;
        }
        add_terms(v, z.terms)?;
        v.as_object_mut()
            .ok_or("settings must be an object")?
            .entry("merit")
            .or_insert(Value::from("none"));
    }
    if a.zmx_tol {
        add_tolerances(c, v, &mut configs)?;
    }
    Ok(configs)
}

/// 公差の設定 v の `terms` に項を足す
fn add_terms(v: &mut Value, terms: Vec<Value>) -> Result<(), AppError> {
    let o = v.as_object_mut().ok_or("settings must be an object")?;
    let e = o.entry("terms").or_insert_with(|| Value::Array(Vec::new()));
    let Value::Array(a) = e else {
        return Err(AppError::usage("terms in the settings must be an array"));
    };
    a.extend(terms);
    Ok(())
}

/// .zmx の公差の行を公差の設定 v に足す（写せない行は標準エラーへ）。玉の偏心・傾きの範囲の玉が無ければ configs に作る。
/// v に preset が無ければ玉の既定の公差は足さない
fn add_tolerances(c: &Common, v: &mut Value, configs: &mut [System]) -> Result<(), AppError> {
    need_zmx(c, "--zmx-tol")?;
    let d = lensbench_formats::zmx::tol::tolerance_data(&c.file)?;
    let z = lensbench_design::tol_zmx::tols_from_zmx(&d, configs);
    warn_notes(z.notes.clone());
    if z.tols.is_empty() {
        return Err(AppError::usage(format!(
            "{}: no tolerance rows to use",
            c.file.display()
        )));
    }
    v.as_object_mut()
        .ok_or("settings must be an object")?
        .entry("preset")
        .or_insert(Value::from("none"));
    z.merge_into(v);
    Ok(())
}

/// file がプロジェクト（.json）なら、その設計の設定 `design.<key>`（無ければ None）
pub(crate) fn design_of(file: &std::path::Path, key: &str) -> Result<Option<Value>, AppError> {
    if lensbench_project::open::FileKind::of(file) != lensbench_project::open::FileKind::Project {
        return Ok(None);
    }
    let txt = lensbench_core::vfs::read_to_string(file).map_err(AppError::io_at(file))?;
    let v: Value = serde_json::from_str(&txt)
        .map_err(|x| AppError::usage(format!("{}: {x}", file.display())))?;
    Ok(v.pointer(&format!("/design/{key}")).cloned())
}
