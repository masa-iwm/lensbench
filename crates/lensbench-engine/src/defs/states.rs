//! 状態の比較（state-compare）: 状態（.zmx はコンフィグ）を列に、焦点距離・F 値・全長・視野ごとの RMS スポットなどを行に並べた表。
//!
//! 数は、その状態を選んだときの `prescription` の一般のデータと `spot` の値そのもの。ズームなどの動きの位置を当てている間は、
//! 状態の列は状態のまま、今の位置の列を最後に足す。

use lensbench_analysis::defs::{PrescriptionOut, SpotOut};
use lensbench_analysis::figure::{
    sig, Arg, Axis, Figure, FigureCx, Panel, Row, Series, Text, Tick, Tone, View,
};
use lensbench_analysis::{Analyses, Analysis, Cx, Meta, Variant};
use lensbench_core::{Error, Result, System};
use lensbench_project::motions::MotionPos;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// 状態の比較の設定
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct StateCompareParams {
    /// States to compare, in this order, separated by commas (wide,tele): state names of a project, or configuration numbers (from 1) of a .zmx file (all if omitted)
    pub states: Option<String>,
    /// Wavelength number of the RMS spot (from 1; polychromatic if omitted)
    pub wave: Option<usize>,
}

/// 1 つの状態の値。求まらない値は null
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct StateColumn {
    /// 状態の名前（.zmx はコンフィグの番号。今の位置の列は `zoom=85` のような動きの位置、状態の無い系は空）
    pub name: String,
    /// 当ててある動きの位置の列か
    pub position: bool,
    /// 物体距離（無限遠は null）
    pub object_distance: Option<f64>,
    /// 空気換算の焦点距離
    pub effl: Option<f64>,
    /// 近軸倍率（物体が無限遠なら null）
    pub magnification: Option<f64>,
    /// 像側 F 値
    pub image_fno: Option<f64>,
    /// 作動 F 値
    pub working_fno: Option<f64>,
    /// 全長
    pub total_track: Option<f64>,
    /// バックフォーカス
    pub bfl: Option<f64>,
    /// 最大の視野の大きさ
    pub max_field: Option<f64>,
    /// 視野の単位
    pub field_unit: String,
    /// 近軸の像高
    pub image_height: Option<f64>,
    /// 視野の (x, y)
    pub fields: Vec<[f64; 2]>,
    /// 視野ごとの RMS スポット半径（重心基準）
    pub rms_spot: Vec<Option<f64>>,
    /// RMS スポット半径の単位
    pub spot_unit: String,
}

/// 状態の比較の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct StateCompareOut {
    /// 長さの単位
    pub unit: String,
    pub states: Vec<StateColumn>,
    pub warnings: Vec<String>,
}

pub(super) struct StateCompare;

/// 並べる状態の名前（.zmx はコンフィグの番号）。1 つも無ければ空
fn names(cx: &Cx<'_>, asked: Option<&str>) -> Result<Vec<String>> {
    let src = cx.source()?;
    let all = if src.is_project() {
        src.states()?
    } else {
        let n = cx.system.configs.as_ref().map_or(1, |c| c.n);
        (1..=n).filter(|_| n > 1).map(|k| k.to_string()).collect()
    };
    let asked: Vec<String> = (asked.unwrap_or_default().split(','))
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .collect();
    if asked.is_empty() {
        return Ok(all);
    }
    for (i, n) in asked.iter().enumerate() {
        if !all.contains(n) {
            return Err(Error::Invalid(format!(
                "no state {n} (there are {})",
                all.join(", ")
            )));
        }
        if asked[..i].contains(n) {
            return Err(Error::Invalid(format!("state {n} is given twice")));
        }
    }
    Ok(asked)
}

/// 系 s の列
fn column(s: &System, wave: Option<usize>, notes: &mut Vec<String>) -> Result<StateColumn> {
    let all = Analyses::builtin();
    let cx = Cx::new(s);
    let run = |name: &str, p: Value| {
        (all.get(name))
            .ok_or_else(|| Error::Invalid(format!("no analysis {name}")))?
            .run_typed(&cx, &p)
    };
    let some = |x: f64| x.is_finite().then_some(x);
    let t = run("prescription", json!({}))?;
    let pr: &PrescriptionOut = t.get().ok_or("the prescription result has another type")?;
    let g = &pr.general;
    notes.extend(pr.warnings.iter().cloned());
    let object_distance = some(s.surfaces[0].t);
    let mut c = StateColumn {
        object_distance,
        effl: some(g.effl),
        magnification: object_distance.and(some(g.paraxial_mag)),
        image_fno: some(g.image_fno),
        working_fno: some(g.wfno),
        total_track: some(g.total_track),
        bfl: some(g.bfl),
        max_field: some(g.max_field),
        field_unit: match g.field_type.as_str() {
            "angle" => "deg".into(),
            "solve" => String::new(),
            _ => pr.unit.clone(),
        },
        image_height: some(g.paraxial_image_height),
        fields: pr.fields.iter().map(|f| [f.x, f.y]).collect(),
        ..StateColumn::default()
    };
    // スポットが求まらない状態も、近軸の値は出す
    match run("spot", json!({ "wave": wave })) {
        Ok(t) => {
            let sp: &SpotOut = t.get().ok_or("the spot result has another type")?;
            notes.extend(sp.warnings.iter().cloned());
            c.rms_spot = sp.spot.iter().map(|r| some(r.rms_centroid)).collect();
            c.spot_unit = sp.unit.clone();
        }
        Err(e) => {
            notes.push(e.warning_text());
            c.rms_spot = vec![None; c.fields.len()];
        }
    }
    Ok(c)
}

impl Analysis for StateCompare {
    type Params = StateCompareParams;
    type Output = StateCompareOut;
    fn meta(&self) -> Meta {
        Meta {
            name: "state-compare",
            about: "Focal length, F-number, total track and RMS spot of every state side by side",
            help: "Comparison of the states: one column for each state of a project (or configuration of a .zmx file) with the object distance, effective focal length, paraxial magnification, F-numbers, total track, back focal length, maximum field, paraxial image height and the RMS spot radius of each field. The numbers are those of prescription and spot with the state selected. While a motion position is set (--at zoom=85), the states are shown as they are, without the positions that replace their values, and the current position is added as the last column",
        }
    }
    fn run(&self, cx: &Cx<'_>, p: &StateCompareParams) -> Result<StateCompareOut> {
        if let Some(w) = p.wave {
            lensbench_core::waves::index(w, cx.system.wavelengths.len())?;
        }
        let src = cx.source()?;
        let mut warnings: Vec<String> = Vec::new();
        let mut warn = |name: &str, notes: Vec<String>| {
            for n in notes {
                let n = match name {
                    "" => n,
                    _ => format!("{name}: {n}"),
                };
                if !warnings.contains(&n) {
                    warnings.push(n);
                }
            }
        };
        let mut states = Vec::new();
        for name in names(cx, p.states.as_deref())? {
            let mut notes = Vec::new();
            let v = Variant {
                beam: Some(name.clone()),
                as_state: true,
                ..Variant::default()
            };
            // 組めない状態があっても、ほかの状態は並べる
            let c = src
                .load(&v, &mut notes)
                .and_then(|s| column(&s, p.wave, &mut notes));
            let c = c.unwrap_or_else(|e| {
                notes.push(e.warning_text());
                StateColumn::default()
            });
            warn(&name, notes);
            states.push(StateColumn { name, ..c });
        }
        let at: Vec<String> = (src.motions()?.into_iter())
            .map(|(name, at)| MotionPos { name, at }.to_string())
            .collect();
        if states.is_empty() || !at.is_empty() {
            let name = at.join(", ");
            let mut notes = Vec::new();
            let c = column(cx.system, p.wave, &mut notes)?;
            warn(&name, notes);
            states.push(StateColumn {
                name,
                position: !at.is_empty(),
                ..c
            });
        }
        Ok(StateCompareOut {
            unit: "mm".into(),
            states,
            warnings,
        })
    }
    fn figure(&self, o: &StateCompareOut, fx: &FigureCx) -> Option<Figure> {
        figure(o, fx)
    }
    fn has_figure(&self) -> bool {
        true
    }
    fn read_output(&self, v: &Value) -> Option<StateCompareOut> {
        lensbench_analysis::read_json(v)
    }
}

/// 列の見出し: 状態の名前（.zmx はコンフィグの番号）
fn title(c: &StateColumn) -> Text {
    match c.name.as_str() {
        "" => Text::new("System"),
        n if n.bytes().all(|b| b.is_ascii_digit()) => Text::with("State {}", &[&n]),
        n => Text::raw(n),
    }
}

/// 全部の列で同じ値（列が違えば None）
fn same<T: PartialEq>(v: impl IntoIterator<Item = T>) -> Option<T> {
    let mut v = v.into_iter();
    let first = v.next()?;
    v.all(|x| x == first).then_some(first)
}

/// 角度の単位は短く（deg → °）
fn short(unit: &str) -> &str {
    match unit {
        "deg" => "°",
        u => u,
    }
}

/// 値の行。単位が全部の列で同じなら名前に、違えば値に付ける
fn row(name: Text, cells: Vec<(Option<f64>, String)>) -> Row {
    let used = || cells.iter().filter(|c| c.0.is_some()).map(|c| c.1.as_str());
    let unit = same(used());
    let label = match unit {
        Some(u) if !u.is_empty() => Text::of("{} [{}]", vec![Arg::Text(name), Arg::Raw(u.into())]),
        _ => name,
    };
    let mut v = cells.iter().map(|(x, u)| {
        Text::raw(match x {
            None => "—".into(),
            Some(x) if unit.is_some() || u.is_empty() => sig(*x, 5),
            Some(x) => format!("{} {u}", sig(*x, 5)),
        })
    });
    let first = v.next().unwrap_or_default();
    Row {
        more: v.collect(),
        ..Row::new(label, first)
    }
}

/// 図の記述: 状態を列にした表と、状態に対する視野ごとの RMS スポット
fn figure(o: &StateCompareOut, fx: &FigureCx) -> Option<Figure> {
    if o.states.is_empty() {
        return None;
    }
    let cols = &o.states;
    let lens = |name: &str, f: fn(&StateColumn) -> Option<f64>, unit: &str| {
        let cells = cols.iter().map(|c| (f(c), unit.to_string()));
        row(Text::new(name), cells.collect())
    };
    let u = o.unit.as_str();
    let mut rows = Vec::new();
    if cols.iter().any(|c| c.object_distance.is_some()) {
        rows.push(lens("Object distance", |c| c.object_distance, u));
        rows.push(lens("Paraxial magnification", |c| c.magnification, ""));
    }
    rows.push(lens("Effective focal length", |c| c.effl, u));
    rows.push(lens("Image space F/#", |c| c.image_fno, ""));
    rows.push(lens("Working F/#", |c| c.working_fno, ""));
    rows.push(lens("Total track", |c| c.total_track, u));
    rows.push(lens("Back focal length", |c| c.bfl, u));
    rows.push(row(
        Text::new("Maximum field"),
        (cols.iter())
            .map(|c| (c.max_field, short(&c.field_unit).into()))
            .collect(),
    ));
    rows.push(lens("Paraxial image height", |c| c.image_height, u));

    let n = cols.iter().map(|c| c.fields.len()).max().unwrap_or(0);
    // スポットは µm（アフォーカルは角度の単位のまま）
    let spot = |c: &StateColumn, i: usize| -> (Option<f64>, String) {
        let x = c.rms_spot.get(i).copied().flatten();
        match c.spot_unit.as_str() {
            "mm" => (x.map(|x| 1e3 * x), "µm".into()),
            u => (x, u.into()),
        }
    };
    // 視野の値は、どの状態でも同じときだけ名前に書く
    let field = |i: usize| -> Text {
        let has = || cols.iter().filter(|c| i < c.fields.len());
        match same(has().map(|c| (c.fields[i], c.field_unit.as_str()))) {
            Some(([x, y], u)) => {
                let at = match x == 0.0 {
                    true => format!("{} {}", sig(y, 4), short(u)),
                    false => format!("({}, {}) {}", sig(x, 4), sig(y, 4), short(u)),
                };
                Text::with("Field {}: {}", &[&(i + 1), &at.trim_end()])
            }
            None => Text::with("Field {}", &[&(i + 1)]),
        }
    };
    for i in 0..n {
        rows.push(row(
            Text::of("RMS spot, {}", vec![Arg::Text(field(i))]),
            cols.iter().map(|c| spot(c, i)).collect(),
        ));
    }
    let mut table = Panel::rows(rows);
    table.head = vec![Text::raw("")];
    table.head.extend(cols.iter().map(title));
    let mut views = vec![View {
        label: Text::new("Table"),
        ..View::single(table)
    }];

    // 単位の違う状態（アフォーカルと結像）は 1 つの軸に並べられない
    let unit = same(
        cols.iter()
            .filter(|c| !c.spot_unit.is_empty())
            .map(|c| spot(c, 0).1),
    );
    if let (Some(unit), true) = (unit, cols.len() > 1) {
        let at: Vec<f64> = (0..cols.len()).map(|k| k as f64).collect();
        let ticks = at.iter().zip(cols);
        let ticks = ticks.map(|(&at, c)| Tick {
            at,
            label: title(c),
            ..Tick::default()
        });
        let mut p = Panel::new(
            Axis::new(Text::new("State")).ticks(ticks.collect()),
            Axis::new(Text::of(
                "{} [{}]",
                vec![Arg::Text(Text::new("RMS spot radius")), Arg::Raw(unit)],
            ))
            .include(&[0.0]),
        );
        for i in 0..n {
            let y: Vec<f64> = (cols.iter())
                .map(|c| spot(c, i).0.unwrap_or(f64::NAN))
                .collect();
            p.series
                .push(Series::xy(field(i), Tone::Field(i + 1), &at, &y).dots());
        }
        if p.has_content() {
            views.push(View {
                label: Text::new("Spot"),
                ..View::single(p)
            });
        }
    }
    Some(Figure::new(Text::new("State comparison"), fx, views).warnings(&o.warnings))
}
