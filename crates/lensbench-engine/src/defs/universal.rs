//! Universal Plot（OpticStudio の Universal Plot 1-D・2-D）: 評価関数の項 1 つの値を、系のパラメータか項の鍵を振って描く。
//!
//! 量は評価関数の項（[`lensbench_design::merit`] の JSON、`optimize --term` と同じ）か、OpticStudio の演算子の行
//! （`EFFL 0 1`・`RSCE 3 0 0 1`。[`lensbench_design::merit_zmx`] で項に写す）。値は評価関数のエディタの値と同じ
//! （目標のある項は量そのもの、ない項は RMS。[`lensbench_optim::TermValue`]）。
//!
//! 振る変数は系のパラメータ（[`lensbench_core::param`] の名前: `3.t`・`STOP.r`・`G1.shift`・`wave1`・`fy2`・`temp` など。
//! 系のパネルの「パラメータ」と同じ）か、`@` を付けた項の鍵（`@px`・`@freq` など。`@hx`・`@hy` は項の視野を正規化視野
//! [hx, hy] にする）。範囲を省くと、パラメータは今の値の ±10%（0 なら ±1）、瞳・視野の座標は −1〜1。
//! 点ごとに系を作り直して項を評価する（厚さのソルブなどは解き直す。[`System::with_params`]）。評価できない点は
//! null にして、理由を warnings に残す。

use lensbench_core::param::Param;
use lensbench_core::{Error, Result, System};
use lensbench_optim::Problem;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use lensbench_analysis::figure::{
    sig, Axis, Colormap, Figure, FigureCx, Image, Panel, Series, Text, Tone, View,
};
use lensbench_analysis::{Analysis, Cx, Meta};

/// warnings に残す評価できなかった点の数（ほかは数だけ）
const MAX_POINT_WARNINGS: usize = 8;

/// Universal Plot の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct UniversalPlotParams {
    /// Quantity to plot: a merit function term as JSON (the same as optimize --term, e.g. {"type": "paraxial", "q": "efl"}) or an OpticStudio operand row (EFFL 0 1, RSCE 3 0 0 1)
    #[schemars(with = "String")]
    pub term: Value,
    /// Variable of the horizontal axis: a system parameter (3.t, STOP.r, G1.shift, wave1, fy2, temp; the thickness before the image surface if omitted) or a key of the term with @ (@px, @py, @hx, @hy, @freq)
    pub x: String,
    /// Start of x (the current value minus 10% if omitted; -1 for @px, @py, @hx, @hy)
    pub x_min: Option<f64>,
    /// End of x (the current value plus 10% if omitted; 1 for @px, @py, @hx, @hy)
    pub x_max: Option<f64>,
    /// Number of x values
    #[schemars(extend("x-min" = 2))]
    pub x_steps: usize,
    /// Variable of the vertical axis for a 2-D plot (the same names as x; a 1-D plot if omitted)
    pub y: Option<String>,
    /// Start of y
    pub y_min: Option<f64>,
    /// End of y
    pub y_max: Option<f64>,
    /// Number of y values
    #[schemars(extend("x-min" = 2))]
    pub y_steps: usize,
}

impl Default for UniversalPlotParams {
    fn default() -> Self {
        UniversalPlotParams {
            term: json!(r#"{"type": "spot", "field": 1}"#),
            x: String::new(),
            x_min: None,
            x_max: None,
            x_steps: 21,
            y: None,
            y_min: None,
            y_max: None,
            y_steps: 11,
        }
    }
}

/// Universal Plot の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UniversalPlotOut {
    /// 描いた項（JSON。演算子の行から写したときも写した後の項）
    pub term: Value,
    /// 演算子の行から写したときの元の行（JSON の項なら空）
    pub operand: String,
    /// 横軸の変数の名前と値、今の値（項の鍵で、今の項に数の値が無ければ null）
    pub x: String,
    pub x_values: Vec<f64>,
    pub x_now: Option<f64>,
    /// 縦軸の変数（1-D なら空）
    pub y: String,
    pub y_values: Vec<f64>,
    pub y_now: Option<f64>,
    /// 値 [縦の番号][横の番号]（1-D は 1 行）。評価できない点は null
    pub values: Vec<Vec<Option<f64>>>,
    /// 今の系の値（評価できなければ null）
    pub now: Option<f64>,
    /// 評価できた点の最小・最大（1 点も無ければ null）
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub warnings: Vec<String>,
}

/// 振る変数
#[derive(Debug, Clone)]
enum Var {
    /// 系のパラメータ
    Param(Param),
    /// 項の鍵（`@` の後）
    Key(String),
}

impl Var {
    fn parse(s: &System, name: &str) -> Result<Var> {
        let t = name.trim();
        if let Some(k) = t.strip_prefix('@') {
            let k = k.trim();
            if k.is_empty() || matches!(k, "type" | "weight" | "config") {
                return Err(Error::Invalid(format!(
                    "{t}: give a numeric key of the term after @ (@px, @hy, @freq)"
                )));
            }
            return Ok(Var::Key(k.to_string()));
        }
        Ok(Var::Param(s.param(t)?))
    }

    /// 今の値（項の鍵で数でなければ None）
    fn now(&self, s: &System, term: &Value) -> Result<Option<f64>> {
        match self {
            Var::Param(p) => Ok(Some(s.get_param(*p)?)),
            Var::Key(k) => Ok(match k.as_str() {
                "hx" => term["field"][0].as_f64(),
                "hy" => term["field"][1].as_f64(),
                _ => term[k.as_str()].as_f64(),
            }),
        }
    }

    /// 瞳・視野の座標（範囲の既定が −1〜1）
    fn unit_range(&self) -> bool {
        matches!(self, Var::Key(k) if matches!(k.as_str(), "px" | "py" | "hx" | "hy"))
    }

    /// 範囲（省いた端は今の値の ±10%、今の値が 0 か無ければ ±1。瞳・視野の座標は −1〜1）
    fn range(&self, now: Option<f64>, lo: Option<f64>, hi: Option<f64>) -> (f64, f64) {
        let (a, b) = if self.unit_range() {
            (-1.0, 1.0)
        } else {
            match now.filter(|v| *v != 0.0 && v.is_finite()) {
                Some(v) => (v - 0.1 * v.abs(), v + 0.1 * v.abs()),
                None => (now.unwrap_or(0.0) - 1.0, now.unwrap_or(0.0) + 1.0),
            }
        };
        (lo.unwrap_or(a), hi.unwrap_or(b))
    }
}

/// 項の JSON（演算子の行なら写したものと元の行）
fn term_json(s: &System, t: &Value) -> Result<(Value, String)> {
    let text = match t {
        Value::Object(_) => return Ok((t.clone(), String::new())),
        Value::String(x) => x.trim(),
        _ => {
            return Err(Error::Invalid(format!(
                "term must be a term as JSON or an OpticStudio operand row ({t})"
            )))
        }
    };
    if text.starts_with('{') {
        let v: Value = serde_json::from_str(text)
            .map_err(|e| Error::Invalid(format!("term JSON can't be read: {e}")))?;
        return Ok((v, String::new()));
    }
    Ok((operand_term(s, text)?, text.to_string()))
}

/// OpticStudio の演算子の行（`名前 Int1 Int2 Hx Hy Px Py …`）を項に写す
fn operand_term(s: &System, text: &str) -> Result<Value> {
    use lensbench_design::merit_zmx::{terms_from_zmx, ZmxSys};
    use lensbench_formats::zmx::merit::{MeritFunction, MeritRow};
    let mut it = text.split(|c: char| c.is_whitespace() || c == ',');
    let op = it.next().unwrap_or("").to_ascii_uppercase();
    let mut p = [0.0; 8];
    for (n, w) in it.filter(|w| !w.is_empty()).enumerate() {
        if n == p.len() {
            return Err(Error::Invalid(format!(
                "operand row {text}: at most 8 numbers after the name"
            )));
        }
        p[n] = w
            .parse::<f64>()
            .map_err(|_| Error::Invalid(format!("operand row {text}: {w} is not a number")))?;
    }
    if op.len() != 4 {
        return Err(Error::Invalid(format!(
            "operand row {text}: start with a 4-letter operand name (EFFL, RSCE, …)"
        )));
    }
    let mf = MeritFunction {
        rows: vec![MeritRow::new(&op, p, 0.0, 1.0)],
        lens_unit_mm: 1.0,
        mce: Vec::new(),
    };
    let z = terms_from_zmx(&mf, s.primary + 1, s.image(), &ZmxSys::of(s));
    match z.terms.into_iter().next() {
        Some(t) => Ok(t),
        None => Err(Error::Invalid({
            let why = if z.notes.is_empty() {
                "it has no lensbench term".to_string()
            } else {
                z.notes.join("; ")
            };
            format!("operand {op} can't be plotted: {why}")
        })),
    }
}

/// 項を今の系で読めるか先に確かめる（点ごとに同じ誤りを並べない）。目標の要る項（近軸量など）で目標・min・max が
/// 無ければ目標 0 を足す（値は目標に依らない）
fn with_target(s: &System, term: Value) -> Result<Value> {
    let sys = std::slice::from_ref(s);
    let e = match lensbench_design::merit::term_from_json(&term, sys) {
        Ok(_) => return Ok(term),
        Err(e) => e,
    };
    if term.get("target").is_none() && term.get("min").is_none() && term.get("max").is_none() {
        let mut t = term.clone();
        t["target"] = json!(0.0);
        if lensbench_design::merit::term_from_json(&t, sys).is_ok() {
            return Ok(t);
        }
    }
    Err(e)
}

/// 項の鍵 k に v を入れる（`hx`・`hy` は視野を [hx, hy] に。もう一方は項の視野が [hx, hy] ならその値、なければ 0）
fn set_key(t: &mut Value, k: &str, v: f64) {
    match k {
        "hx" | "hy" => {
            let f = &t["field"];
            let mut xy = [f[0].as_f64().unwrap_or(0.0), f[1].as_f64().unwrap_or(0.0)];
            if !f.is_array() {
                xy = [0.0, 0.0];
            }
            xy[usize::from(k == "hy")] = v;
            t["field"] = json!(xy);
        }
        _ => t[k] = json!(v),
    }
}

/// 刻み（n 点、両端を含む）
fn steps(a: f64, b: f64, n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| a + (b - a) * i as f64 / (n - 1) as f64)
        .collect()
}

/// 1 点の値: 系のパラメータを変え、項の鍵を変えた項を評価する
fn eval(s: &System, term: &Value, vars: &[(&Var, f64)]) -> Result<f64> {
    let mut t = term.clone();
    let mut changes = Vec::new();
    for (v, x) in vars {
        match v {
            Var::Param(p) => changes.push((*p, *x)),
            Var::Key(k) => set_key(&mut t, k, *x),
        }
    }
    let sys = if changes.is_empty() {
        s.clone()
    } else {
        s.with_params(&changes)?
    };
    let term = lensbench_design::merit::term_from_json(&t, std::slice::from_ref(&sys))?;
    let mut p = Problem::single(sys);
    p.terms.push(term);
    let v = p.term_values(&[])?;
    Ok(v.first().map_or(f64::NAN, |v| v.value()))
}

pub(super) struct UniversalPlot;

impl Analysis for UniversalPlot {
    type Params = UniversalPlotParams;
    type Output = UniversalPlotOut;
    fn figure(&self, o: &UniversalPlotOut, fx: &FigureCx) -> Option<Figure> {
        figure(o, fx)
    }
    fn has_figure(&self) -> bool {
        true
    }
    fn read_output(&self, v: &Value) -> Option<UniversalPlotOut> {
        lensbench_analysis::read_json(v)
    }
    fn meta(&self) -> Meta {
        Meta {
            name: "universal-plot",
            about: "Universal plot: a merit function term against one or two system parameters",
            help: "OpticStudio's Universal Plot 1-D and 2-D: the value of one merit function term (as JSON, the same as optimize --term, or an OpticStudio operand row such as EFFL 0 1) while a system parameter (3.t, STOP.r, G1.shift, wave1, fy2, temp; the names of the Parameters of the System panel) or a key of the term (@px, @py, @hx, @hy, @freq) is swept. Give y for a 2-D plot. The value is the one the merit function editor shows: the quantity for terms with a target, the RMS for the others. The system is rebuilt at each point (solves are solved again); points that can't be evaluated are null with the reason in warnings",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &UniversalPlotParams) -> Result<UniversalPlotOut> {
        let s = cx.system;
        if p.x_steps < 2 || p.y_steps < 2 {
            return Err(Error::Invalid(
                "x_steps and y_steps must be 2 or more".into(),
            ));
        }
        if p.x_steps
            .saturating_mul(if p.y.is_some() { p.y_steps } else { 1 })
            > 100_000
        {
            return Err(Error::Invalid(
                "too many points (x_steps × y_steps is at most 100000)".into(),
            ));
        }
        let (term, operand) = term_json(s, &p.term)?;
        let term = with_target(s, term)?;
        let xname = if p.x.trim().is_empty() {
            let j = s.image().checked_sub(1).ok_or_else(|| {
                Error::Invalid("the system has no surface before the image".into())
            })?;
            format!("{j}.t")
        } else {
            p.x.trim().to_string()
        };
        let xv = Var::parse(s, &xname)?;
        let yv =
            p.y.as_deref()
                .filter(|y| !y.trim().is_empty())
                .map(|y| Ok::<_, Error>((y.trim().to_string(), Var::parse(s, y)?)))
                .transpose()?;
        let x_now = xv.now(s, &term)?;
        let (x0, x1) = xv.range(x_now, p.x_min, p.x_max);
        let xs = steps(x0, x1, p.x_steps);
        let (y_now, ys) = match &yv {
            Some((_, v)) => {
                let now = v.now(s, &term)?;
                let (a, b) = v.range(now, p.y_min, p.y_max);
                (now, steps(a, b, p.y_steps))
            }
            None => (None, vec![f64::NAN]),
        };
        for (n, a, b) in [("x", x0, x1), ("y", ys[0], ys[ys.len() - 1])] {
            if yv.is_none() && n == "y" {
                continue;
            }
            if !(a.is_finite() && b.is_finite()) || a == b {
                return Err(Error::Invalid(format!(
                    "the {n} range must be two different finite values ({a} to {b})"
                )));
            }
        }
        let pts: Vec<(usize, usize)> = (0..ys.len())
            .flat_map(|j| (0..xs.len()).map(move |i| (j, i)))
            .collect();
        let vals = lensbench_core::par::map(&pts, |&(j, i)| {
            let mut vars = vec![(&xv, xs[i])];
            if let Some((_, v)) = &yv {
                vars.push((v, ys[j]));
            }
            eval(s, &term, &vars)
        });
        let mut values = vec![vec![None; xs.len()]; ys.len()];
        let mut warnings = Vec::new();
        let mut failed = 0usize;
        for (&(j, i), r) in pts.iter().zip(vals) {
            match r {
                Ok(v) if v.is_finite() => values[j][i] = Some(v),
                r => {
                    failed += 1;
                    if failed <= MAX_POINT_WARNINGS {
                        let why = match r {
                            Err(e) => e.to_string(),
                            Ok(_) => "the value is not finite".to_string(),
                        };
                        let at = match &yv {
                            Some((yn, _)) => format!("{xname} = {}, {yn} = {}", xs[i], ys[j]),
                            None => format!("{xname} = {}", xs[i]),
                        };
                        warnings.push(format!("{at}: {why}"));
                    }
                }
            }
        }
        if failed > MAX_POINT_WARNINGS {
            let n = failed - MAX_POINT_WARNINGS;
            warnings.push(format!("{n} more points can't be evaluated"));
        }
        let now = eval(s, &term, &[]).ok().filter(|v| v.is_finite());
        let fin = values.iter().flatten().flatten().copied();
        let min = fin.clone().reduce(f64::min);
        let max = fin.reduce(f64::max);
        let (y, y_values) = match yv {
            Some((n, _)) => (n, ys),
            None => (String::new(), Vec::new()),
        };
        Ok(UniversalPlotOut {
            term,
            operand,
            x: xname,
            x_values: xs,
            x_now,
            y,
            y_values,
            y_now,
            values,
            now,
            min,
            max,
            warnings,
        })
    }
}

/// 描いた量の名前（演算子の行ならその行、JSON の項なら種類と量）
fn term_label(o: &UniversalPlotOut) -> String {
    if !o.operand.is_empty() {
        return o.operand.clone();
    }
    let t = &o.term;
    let ty = t["type"].as_str().unwrap_or("term");
    match t["q"].as_str() {
        Some(q) => format!("{ty} {q}"),
        None => ty.to_string(),
    }
}

/// 図の記述: 1-D は折れ線と今の値の点、2-D は色の図（縦横の単位が違うので縮尺はそろえない）
fn figure(o: &UniversalPlotOut, fx: &FigureCx) -> Option<Figure> {
    let name = term_label(o);
    let row =
        |r: &Vec<Option<f64>>| -> Vec<f64> { r.iter().map(|v| v.unwrap_or(f64::NAN)).collect() };
    let panel = if o.y.is_empty() {
        let ys = row(o.values.first()?);
        let mut p = Panel::new(Axis::new(Text::raw(&o.x)), Axis::new(Text::raw(&name)));
        p.series.push(Series::xy(
            Text::raw(&name),
            Tone::Index(0),
            &o.x_values,
            &ys,
        ));
        if let (Some(x), Some(v)) = (o.x_now, o.now) {
            p.series
                .push(Series::new(Text::new("Current"), Tone::Index(1), vec![[x, v]]).dots());
        }
        p
    } else {
        if o.x_values.len() < 2 || o.y_values.len() < 2 {
            return None;
        }
        let rows: Vec<Vec<f64>> = o.values.iter().map(row).collect();
        let im = Image::from_rows(&o.x_values, &o.y_values, &rows)?
            .auto(Colormap::Viridis, Text::raw(&name));
        let mut p = Panel::image(Axis::new(Text::raw(&o.x)), Axis::new(Text::raw(&o.y)), im);
        p.equal = false;
        p
    };
    let mut f = Figure::new(Text::new("Universal plot"), fx, vec![View::single(panel)]);
    if let Some(v) = o.now {
        f = f.note(Text::with("Current value {}", &[&sig(v, 6)]));
    }
    if let (Some(a), Some(b)) = (o.min, o.max) {
        f = f.note(Text::with("Min {} · max {}", &[&sig(a, 6), &sig(b, 6)]));
    }
    Some(f.warnings(&o.warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a0() -> System {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let opt = lensbench_formats::zmx::LoadOptions {
            catalog_dirs: vec![root.join("tests/glass")],
            ..Default::default()
        };
        lensbench_formats::zmx::load_with(&root.join("tests/refs/A0/system.zmx"), &opt).unwrap()
    }

    fn run(s: &System, p: Value) -> Result<UniversalPlotOut> {
        let p: UniversalPlotParams = serde_json::from_value(p).unwrap();
        UniversalPlot.run(&Cx::new(s), &p)
    }

    /// 焦点距離は像面の手前の厚さに依らない。値は今の系の値と同じ
    #[test]
    fn efl_against_back_focus_is_flat() {
        let s = a0();
        let o = run(&s, json!({"term": "EFFL", "x_steps": 5})).unwrap();
        assert_eq!(o.x, format!("{}.t", s.image() - 1));
        assert_eq!(o.values.len(), 1);
        let now = o.now.unwrap();
        for v in &o.values[0] {
            assert!((v.unwrap() - now).abs() < 1e-9 * now.abs());
        }
        // 範囲は今の値の ±10%（0 なら ±1）
        let t = o.x_now.unwrap();
        if t == 0.0 {
            assert_eq!(o.x_values, vec![-1.0, -0.5, 0.0, 0.5, 1.0]);
            return;
        }
        assert!(
            (o.x_values[0] - (t - 0.1 * t.abs())).abs() < 1e-12,
            "{t} {:?}",
            o.x_values
        );
        assert!((o.x_values[4] - (t + 0.1 * t.abs())).abs() < 1e-12);
        assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    }

    /// JSON の項と演算子の行が同じ値。面の曲率を振ると焦点距離が変わる
    #[test]
    fn json_term_and_operand_row_agree() {
        let s = a0();
        let a = run(
            &s,
            json!({"term": {"type": "paraxial", "q": "efl"}, "x": "1.c", "x_steps": 3}),
        )
        .unwrap();
        let b = run(&s, json!({"term": "EFFL 0 0", "x": "1.c", "x_steps": 3})).unwrap();
        assert_eq!(a.values, b.values);
        assert_eq!(b.operand, "EFFL 0 0");
        let v: Vec<f64> = a.values[0].iter().map(|v| v.unwrap()).collect();
        assert!(v[0] != v[2]);
        // 中の点は今の系
        assert!((v[1] - a.now.unwrap()).abs() < 1e-9);
    }

    /// 2-D: 瞳の座標の鍵を振る（既定の範囲 −1〜1）。並びは [y][x]
    #[test]
    fn two_d_over_term_keys() {
        let s = a0();
        let o = run(
            &s,
            json!({"term": {"type": "ray", "field": 1, "q": "y"}, "x": "@px", "y": "@py",
                   "x_steps": 3, "y_steps": 5}),
        )
        .unwrap();
        assert_eq!(o.values.len(), 5);
        assert_eq!(o.values[0].len(), 3);
        assert_eq!(o.x_values, vec![-1.0, 0.0, 1.0]);
        assert_eq!(o.y_values[0], -1.0);
        // 光線の y は py に従って増え、px には（軸上の視野で）対称
        let at = |j: usize, i: usize| o.values[j][i].unwrap();
        assert!(at(0, 1) * at(4, 1) < 0.0);
        assert!((at(2, 0) - at(2, 2)).abs() < 1e-9);
    }

    /// 誤り: 知らない演算子・パラメータ、同じ両端
    #[test]
    fn errors() {
        let s = a0();
        let e = |p: Value| run(&s, p).unwrap_err().to_string();
        assert!(e(json!({"term": "XXXX"})).contains("XXXX"));
        assert!(e(json!({"term": "EFFL", "x": "nope"})).contains("nope"));
        assert!(
            e(json!({"term": "EFFL", "x": "1.c", "x_min": 0.1, "x_max": 0.1})).contains("range")
        );
        assert!(e(json!({"term": "EFFL", "x": "@"})).contains("@"));
    }
}
