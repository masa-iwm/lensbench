//! 解析の登録簿（[`lensbench_analysis::Analyses`]）のサブコマンド: 引数は設定のスキーマから作り、
//! 解釈した引数を設定の JSON にして [`lensbench_analysis::DynAnalysis::run_json`] に渡す。

use std::path::PathBuf;

use clap::{Arg, ArgAction, ArgMatches, Args as _, Command, FromArgMatches as _};
use lensbench_analysis::{DynAnalysis, Param, ParamTy};
use lensbench_core::system::{ImageAt, ImageOffset};
use serde_json::{Map, Value};

use crate::Common;

/// 解析のサブコマンドを解釈したもの
#[derive(Clone)]
pub(crate) struct AnalysisCmd {
    /// 解析の名前
    pub name: String,
    pub c: Common,
    /// 設定（JSON のオブジェクト。省いた鍵は既定値）
    pub params: Value,
    /// 図を書き出すファイル（--plot、.svg）
    pub plot: Option<PathBuf>,
    /// 比べる相手の系のファイル（--compare。同じ設定で計算し、結果の JSON に相手の値と差を並べ、図に重ねる）
    pub compare: Option<PathBuf>,
}

/// clap に渡す 'static の文。同じ文は 1 度だけ残す（watch は回すたびに引数を読み直す）
fn leak(s: String) -> &'static str {
    use lensbench_core::LockExt;
    static KEPT: std::sync::Mutex<std::collections::BTreeSet<&'static str>> =
        std::sync::Mutex::new(std::collections::BTreeSet::new());
    let mut kept = KEPT.lock_ok();
    if let Some(t) = kept.get(s.as_str()) {
        return t;
    }
    let t: &'static str = Box::leak(s.into_boxed_str());
    kept.insert(t);
    t
}

fn flag_of(name: &str) -> String {
    name.replace('_', "-")
}

/// 既定値を `--help` に出す文字
fn default_text(p: &Param) -> Option<String> {
    match &p.default {
        Value::Null | Value::Bool(_) => None,
        Value::Array(a) if a.is_empty() => None,
        Value::Array(a) => Some(
            a.iter()
                .map(|x| x.to_string())
                .collect::<Vec<_>>()
                .join(","),
        ),
        Value::String(s) => Some(s.clone()),
        v => Some(v.to_string()),
    }
}

/// 既定が真の真偽の項目
fn on_by_default(p: &Param) -> bool {
    p.ty == ParamTy::Flag && p.default == Value::Bool(true)
}

/// 設定の 1 項目の旗
fn arg_of(p: &Param) -> Arg {
    let mut help = p.doc.clone();
    if !p.unit.is_empty() && !help.contains(&p.unit) {
        help = format!("{e} [{unit}]", e = help, unit = p.unit);
    }
    let mut a = Arg::new(leak(p.name.clone()))
        .long(leak(flag_of(&p.name)))
        .help(help);
    // 書き出し先は手書きのサブコマンドと同じく -o でも
    if p.name == "out" {
        a = a.short('o');
    }
    a = match p.ty {
        // 既定が真の旗は値なしで真、`=false` で切る（値を取らない旗では既定の真を切れない）。使い方は --help の
        // `--旗[=<true|false>]` で示し、説明の文は訳せるよう p.doc のまま
        ParamTy::Flag if on_by_default(p) => a
            .value_parser(clap::value_parser!(bool))
            .num_args(0..=1)
            .require_equals(true)
            .default_missing_value("true")
            .value_name("true|false")
            .action(ArgAction::Set),
        ParamTy::Flag => a.action(ArgAction::SetTrue),
        ParamTy::Count => a.value_parser(clap::value_parser!(u64)),
        ParamTy::Int => a.value_parser(clap::value_parser!(i64)),
        ParamTy::Num => a.value_parser(clap::value_parser!(f64)),
        // `-y` のように - で始まる選択肢（視野を振る向き）は `--axis -y` と空白で区切っても値として読む
        ParamTy::Choice => a
            .allow_hyphen_values(p.choices.iter().any(|c| c.starts_with('-')))
            .value_parser(clap::builder::PossibleValuesParser::new(
                p.choices
                    .iter()
                    .map(|c| leak(c.clone()))
                    .collect::<Vec<_>>(),
            )),
        ParamTy::Str | ParamTy::Nums | ParamTy::Json | ParamTy::Surface | ParamTy::Surfaces => {
            a.allow_hyphen_values(p.ty == ParamTy::Nums)
        }
        ParamTy::Path => a.value_parser(clap::value_parser!(PathBuf)),
        ParamTy::Paths => a
            .value_parser(clap::value_parser!(PathBuf))
            .action(ArgAction::Append),
    };
    if p.ty != ParamTy::Flag && p.ty != ParamTy::Paths {
        a = a.action(ArgAction::Set);
        if let Some(d) = default_text(p) {
            a = a.default_value(leak(d));
        }
    }
    // 数の並びで既定が空で省けないもの（スルーフォーカスの周波数など）は必須（設定のファイルで渡すときは省ける）
    if p.required() {
        a = a.required_unless_present(PARAMS_FILE);
    }
    a
}

/// 設定のファイルの旗の id（解析の設定の鍵と重ならないよう、鍵に使わない形）
const PARAMS_FILE: &str = "--params-file";

/// 図の書き出しの旗の id（[`PARAMS_FILE`] と同じく設定の鍵と重ならない形）
const PLOT: &str = "--plot";

/// 比べる相手の旗の id
const COMPARE: &str = "--compare";

/// 比べる相手の系を与える旗（どの解析にも）
fn compare_arg() -> Arg {
    Arg::new(COMPARE)
        .long("compare")
        .value_name("FILE")
        .value_parser(clap::value_parser!(PathBuf))
        .action(ArgAction::Set)
        .help(
            "Also run the same analysis on another system file (read with the same --glass-dir, --cfg and so on) \
             and put its values (key_other) and the difference (key_diff = this - other) next to each value of \
             the result. With --plot the other result is overlaid on the figure. --save writes this system's \
             result only",
        )
}

/// 図を SVG に書く旗（図の記述を作る解析だけ）
fn plot_arg() -> Arg {
    Arg::new(PLOT)
        .long("plot")
        .value_name("SVG")
        .value_parser(clap::value_parser!(PathBuf))
        .action(ArgAction::Set)
        .help("Write the figure of the result to an SVG file (the same figure as the GUI and the report)")
}

/// 途中の面を像面にする旗の id（像面で決まる解析だけ。設定の `image_at` になる）
const IMAGE_AT: &str = "--image-at";
const IMAGE_OFFSET: &str = "--image-offset";
const IMAGE_AFOCAL: &str = "--image-afocal";

/// 途中の面を像面にする旗
fn image_at_args() -> [Arg; 3] {
    [
        Arg::new(IMAGE_AT)
            .long("image-at")
            .value_name("SURFACE")
            .action(ArgAction::Set)
            .help(
                "Evaluate the light just after an intermediate surface instead of at the image (number or name such as \
                 L1:1, or L1:1:back for the return pass): the surfaces after it are left out, a flat image plane is put \
                 there, and the light is the same as in the whole system. The camera at the image is not used. The \
                 file is not changed",
            ),
        Arg::new(IMAGE_OFFSET)
            .long("image-offset")
            .value_name("MM|focus")
            .requires(IMAGE_AT)
            .allow_hyphen_values(true)
            .value_parser(clap::value_parser!(ImageOffset))
            .action(ArgAction::Set)
            .help(
                "Distance from the --image-at surface to the image plane in the direction the light travels [mm] \
                 (negative: before the surface), or focus for the paraxial focus (0 if omitted)",
            ),
        Arg::new(IMAGE_AFOCAL)
            .long("image-afocal")
            .requires(IMAGE_AT)
            .action(ArgAction::SetTrue)
            .help(
                "Evaluate the light at --image-at as collimated: angles, and the wavefront against a plane wave",
            ),
    ]
}

/// 途中の面を像面にする旗から、設定の `image_at`
fn image_at_of(m: &ArgMatches) -> lensbench_core::Result<Option<Value>> {
    let Some(surface) = m.get_one::<String>(IMAGE_AT) else {
        return Ok(None);
    };
    let at = ImageAt {
        surface: surface.as_str().into(),
        offset: m.get_one(IMAGE_OFFSET).copied().unwrap_or_default(),
        afocal: m.get_flag(IMAGE_AFOCAL).then_some(true),
    };
    let v = serde_json::to_value(at).map_err(|e| e.to_string())?;
    Ok(Some(v))
}

/// 設定を JSON のファイルから読む旗
fn params_file_arg() -> Arg {
    Arg::new(PARAMS_FILE)
        .long("params-file")
        .value_name("JSON")
        .value_parser(clap::value_parser!(PathBuf))
        .action(ArgAction::Set)
        .help(
            "Settings from a JSON file: an object with the same keys as the flags (underscores, as in the GUI \
             and Python). Flags given on the command line take precedence; relative paths in the file are \
             relative to the file",
        )
}

/// 設定のファイルを読む（JSON のオブジェクト。知らない鍵は解析が断る）。パスの鍵の相対パスはファイルの場所から
fn read_params_file(
    a: &dyn DynAnalysis,
    path: &std::path::Path,
) -> lensbench_core::Result<Map<String, Value>> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("--params-file {} can't be read: {e}", path.display()))?;
    let Value::Object(mut o) = serde_json::from_str::<Value>(&text)
        .map_err(|e| format!("--params-file {} JSON can't be read: {e}", path.display()))?
    else {
        return Err(format!("--params-file {} must be a JSON object", path.display()).into());
    };
    let base = path.parent().unwrap_or(std::path::Path::new(""));
    let rel = |v: &mut Value| {
        if let Value::String(s) = v {
            let q = std::path::Path::new(s.as_str());
            if q.is_relative() && !s.is_empty() {
                *s = base.join(q).display().to_string();
            }
        }
    };
    for p in a.params() {
        match (p.ty, o.get_mut(&p.name)) {
            (ParamTy::Path, Some(v)) => rel(v),
            (ParamTy::Paths, Some(Value::Array(vs))) => vs.iter_mut().for_each(rel),
            _ => {}
        }
    }
    Ok(o)
}

/// 解析のサブコマンド（系の読み方の引数＋設定の旗）
pub(crate) fn command(a: &dyn DynAnalysis) -> Command {
    let m = a.meta();
    // Common の augment_args は説明を Common の doc で上書きするので、説明は後から付ける
    let mut c = Common::augment_args(Command::new(m.name)).about(m.about);
    if !m.help.is_empty() {
        c = c.long_about(m.help);
    }
    for p in a.params() {
        c = c.arg(arg_of(&p));
    }
    if a.at_image() {
        c = c.args(image_at_args());
    }
    if a.has_figure() {
        c = c.arg(plot_arg());
    }
    c.arg(compare_arg()).arg(params_file_arg())
}

fn nums(s: &str, p: &Param) -> lensbench_core::Result<Value> {
    let v: Vec<f64> = s
        .split(',')
        .filter(|t| !t.trim().is_empty())
        .map(|t| {
            t.trim()
                .parse::<f64>()
                .map_err(|_| format!("--{} number can't be read ({t})", flag_of(&p.name)))
        })
        .collect::<Result<_, _>>()?;
    if let Some(n) = p.len {
        if v.len() != n {
            return Err(format!(
                "--{} is {n} comma-separated numbers ({s})",
                flag_of(&p.name)
            )
            .into());
        }
    }
    // 整数の並び（視野・面の番号）にも渡せるよう、整数の値は整数で（実数の並びは整数でも受ける）
    Ok(Value::from(
        v.into_iter()
            .map(|x| {
                if x.fract() == 0.0 && x.abs() < 9.0e15 {
                    Value::from(x as i64)
                } else {
                    Value::from(x)
                }
            })
            .collect::<Vec<_>>(),
    ))
}

/// 解釈した引数から解析のサブコマンドを作る
pub(crate) fn parse(a: &dyn DynAnalysis, m: &ArgMatches) -> lensbench_core::Result<AnalysisCmd> {
    let c = Common::from_arg_matches(m).map_err(|e| e.to_string())?;
    let mut o = match m.get_one::<PathBuf>(PARAMS_FILE) {
        Some(f) => read_params_file(a, f)?,
        None => Map::new(),
    };
    for p in a.params() {
        let id = p.name.as_str();
        // 設定のファイルにある鍵は、コマンド行で明示した旗だけが上書きする（旗の既定値では上書きしない）
        if o.contains_key(id) && m.value_source(id) != Some(clap::parser::ValueSource::CommandLine)
        {
            continue;
        }
        let v = match p.ty {
            ParamTy::Flag if on_by_default(&p) => m.get_one::<bool>(id).map(|x| Value::Bool(*x)),
            ParamTy::Flag => m.get_flag(id).then_some(Value::Bool(true)),
            ParamTy::Count => m.get_one::<u64>(id).map(|x| Value::from(*x)),
            ParamTy::Int => m.get_one::<i64>(id).map(|x| Value::from(*x)),
            ParamTy::Num => m.get_one::<f64>(id).map(|x| Value::from(*x)),
            ParamTy::Choice | ParamTy::Str | ParamTy::Surfaces => {
                m.get_one::<String>(id).map(|x| Value::from(x.clone()))
            }
            // 面: 数字だけなら番号、ほかは名前
            ParamTy::Surface => m
                .get_one::<String>(id)
                .map(|x| match x.trim().parse::<u64>() {
                    Ok(j) => Value::from(j),
                    Err(_) => Value::from(x.clone()),
                }),
            ParamTy::Nums => m.get_one::<String>(id).map(|x| nums(x, &p)).transpose()?,
            ParamTy::Json => m
                .get_one::<String>(id)
                .map(|x| {
                    serde_json::from_str::<Value>(x)
                        .map_err(|e| format!("--{} JSON can't be read: {e}", flag_of(&p.name)))
                })
                .transpose()?,
            ParamTy::Path => m
                .get_one::<PathBuf>(id)
                .map(|x| Value::from(x.display().to_string())),
            ParamTy::Paths => m
                .get_many::<PathBuf>(id)
                .map(|xs| Value::from(xs.map(|x| x.display().to_string()).collect::<Vec<_>>())),
        };
        if let Some(v) = v {
            o.insert(p.name.clone(), v);
        }
    }
    if a.at_image() {
        if let Some(v) = image_at_of(m)? {
            o.insert(lensbench_analysis::image_at::KEY.into(), v);
        }
    }
    let plot = if a.has_figure() {
        m.get_one::<PathBuf>(PLOT).cloned()
    } else {
        None
    };
    if plot.is_some() {
        // 図に要る設定（波面の格子など）
        a.figure_params(&mut o);
    }
    if let Some(p) = &plot {
        let svg = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("svg"));
        if !svg {
            return Err(format!("--plot {}: write a .svg file", p.display()).into());
        }
    }
    Ok(AnalysisCmd {
        name: a.meta().name.to_string(),
        c,
        params: Value::Object(o),
        plot,
        compare: m.get_one::<PathBuf>(COMPARE).cloned(),
    })
}

/// 解析の結果 out の図（[`lensbench_analysis::DynAnalysis::figure`]）を SVG に書く（--plot）。比べる相手
/// （系・結果・名前）があれば重ねる（[`lensbench_analysis::figure::Figure::overlay`]）
pub(crate) fn write_plot(
    def: &dyn lensbench_analysis::DynAnalysis,
    s: &lensbench_core::System,
    out: &Value,
    other: Option<(&lensbench_core::System, &Value, &str)>,
    path: &std::path::Path,
) -> Result<(), crate::AppError> {
    let name = def.meta().name;
    let fig = |s: &lensbench_core::System, v: &Value| {
        let t = lensbench_analysis::Typed::json(name, v.clone());
        def.figure(&t, &lensbench_analysis::figure::FigureCx::of(s))
    };
    let mut f = fig(s, out).filter(|f| f.has_content()).ok_or_else(|| {
        crate::AppError::from(format!("--plot: the {name} result has nothing to plot"))
    })?;
    if let Some((os, ov, with)) = other {
        if let Some(g) = fig(os, ov) {
            f = f.overlay(
                &g,
                &lensbench_analysis::figure::Overlay::Other(lensbench_analysis::figure::Text::raw(
                    with,
                )),
            );
        }
    }
    std::fs::write(path, lensbench_engine::report::figure_svg(&f))
        .map_err(crate::AppError::io_at(path))
}

/// 比べる相手（--compare）の系・結果・名前: 同じ読み方（系のファイルだけ替える）・同じ設定で計算する。横軸が今の結果 now と
/// 違えば、解析が受けられるなら今の横軸で計算し直す
pub(crate) fn run_other(
    def: &dyn DynAnalysis,
    a: &AnalysisCmd,
    now: &Value,
    load: impl Fn(&Common) -> Result<lensbench_core::System, crate::AppError>,
) -> Result<Option<(lensbench_core::System, Value, String)>, crate::AppError> {
    let Some(f) = &a.compare else {
        return Ok(None);
    };
    let c = Common {
        file: f.clone(),
        ..a.c.clone()
    };
    let s = load(&c)?;
    let spec = c.spec();
    let src = lensbench_engine::source::FileSource::new(&spec, None);
    let cx = lensbench_analysis::Cx {
        system: &s,
        source: Some(&src),
    };
    let err = |x: lensbench_core::Error| {
        crate::AppError::from(x.map_message(|x| format!("--compare {}: {x}", f.display())))
    };
    let run = |p: &Value| {
        crate::progress::with_analysis(a.c.json, || def.run_save(&cx, p, None))
            .map(|r| r.0)
            .map_err(err)
    };
    let mut v = run(&a.params)?;
    // 横軸（周波数など）を自動で決める解析は、相手を今の横軸で計算し直す（差を補間でなく同じ点どうしで）
    let given = a.params.as_object().cloned().unwrap_or_default();
    if let Some(extra) = lensbench_analysis::compare::align_params(now, &v, def.axes(), &given) {
        let mut p = given;
        p.extend(extra);
        v = run(&Value::Object(p))?;
    }
    // 名前はファイル名（今のファイルと同じ名前なら親のフォルダも）
    let name = lensbench_analysis::compare::distinct_name(f, [a.c.file.as_path()]);
    Ok(Some((s, v, name)))
}

/// 結果の注意（warnings・notes）を標準エラーに出し（相手の注意は名前を付けて）、相手があれば相手の値と差を並べた結果
/// （[`lensbench_analysis::compare::merge`]）
pub(crate) fn say_and_merge(
    out: Value,
    other: Option<&(lensbench_core::System, Value, String)>,
    axes: &[lensbench_analysis::compare::AxisKey],
) -> Value {
    let say = |v: &Value, who: Option<&str>| {
        for k in ["warnings", "notes"] {
            for w in v[k]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                let w = lensbench_core::i18n::warning(w);
                match who {
                    Some(n) => eprintln!("{n}: {w}"),
                    None => eprintln!("{w}"),
                }
            }
        }
    };
    say(&out, None);
    match other {
        Some((_, v, n)) => {
            say(v, Some(n));
            lensbench_analysis::compare::merge(&out, v, n, axes)
        }
        None => out,
    }
}
