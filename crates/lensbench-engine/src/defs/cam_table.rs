//! カムの表（cam-table）: プロジェクトの動き（ズーム・フォーカス）の、位置ごとの動かす量の値と、要素の群の光軸方向の移動。
//! 行の取り方（角度を何に比例させるか）を選べ、csv・xlsx などに書き出せる。

use lensbench_analysis::figure::{Axis, Figure, FigureCx, Panel, Series, Text, Tone, View};
use lensbench_analysis::{Analysis, Cx, Meta, Saved, Variant};
use lensbench_core::math::{dot, sub};
use lensbench_core::mem::{size, Load};
use lensbench_core::system::ElementPlace;
use lensbench_core::{Error, Result};
use lensbench_export::{table, xlsx};
use lensbench_project::motions::Motion;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::motion_check::{value_unit, Placed};
use super::motion_curve::{
    across, axis_name, motion_of, place, position_axis, project_of, with_unit, Notes,
};

/// カムの表の設定
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct CamTableParams {
    /// Name of the motion (if omitted, the zoom motion, or the focus motion of a project without a zoom motion)
    pub motion: Option<String>,
    /// Number of rows, at equal steps of the cam angle
    #[schemars(extend("x-min" = 2))]
    pub points: usize,
    /// What the cam angle is proportional to: if omitted, the scale of the motion (the logarithm of a focal length or a magnification, the reciprocal of an object distance), position for the position itself, or the name of a quantity that the motion moves (such as G2.shift), which then moves by equal steps and must not turn back
    pub by: Option<String>,
    /// Cam rotation from the start to the end of the motion [°] (if omitted, no column of angles)
    pub angle: Option<f64>,
}

impl Default for CamTableParams {
    fn default() -> Self {
        CamTableParams {
            motion: None,
            points: 41,
            by: None,
            angle: None,
        }
    }
}

/// 動かす量 1 つ
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CamValue {
    /// 量の住所（`G2.shift`・`d12.t`）
    pub value: String,
    pub unit: String,
    /// 値の列（`table` の鍵）
    pub column: String,
}

/// いっしょに動く要素の群
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CamGroup {
    /// 初めの面・終わりの面
    pub first: usize,
    pub last: usize,
    /// 像面に対する始めからの移動（像の側が正）の列（`table` の鍵）
    pub column: String,
}

/// カムの表
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CamTableOut {
    /// 動きの名前
    pub motion: String,
    /// 位置の数の意味（efl・pmag・object_distance・free）
    pub axis: String,
    /// 角度を比例させた量（省くと動きの目盛り）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// 位置の列（`table` の鍵）
    pub position: String,
    /// カムの角度の列（`table` の鍵）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<String>,
    pub moved: Vec<CamValue>,
    pub groups: Vec<CamGroup>,
    /// 列の見出し（単位つき）→ 行ごとの値。書き出す表と同じ並び（物体距離の無限遠と、求まらない値は null）
    pub table: serde_json::Map<String, Value>,
    pub warnings: Vec<String>,
}

impl CamTableOut {
    /// 列 key の値（null は NaN）
    fn column(&self, key: &str) -> Vec<f64> {
        (self.table.get(key).and_then(Value::as_array).into_iter())
            .flatten()
            .map(|x| x.as_f64().unwrap_or(f64::NAN))
            .collect()
    }
}

/// 見出しに添える単位
fn header(name: &str, unit: &str) -> String {
    match unit {
        "" => name.into(),
        "°" => format!("{name} [deg]"),
        u => format!("{name} [{u}]"),
    }
}

/// 要素の群と、始めからの移動
type Travel = ((usize, usize), Vec<Option<f64>>);

/// 行の位置: 比例させる量で等間隔の n 点
fn rows_at(m: &Motion, placed: &Placed, by: Option<&str>, n: usize) -> Result<Vec<Option<f64>>> {
    let part = |i: usize| i as f64 / (n - 1) as f64;
    let bad = |t: String| Err(Error::Invalid(t));
    // 位置の割合 f での、比例させる量
    let of = |f: f64| -> Result<Option<f64>> {
        let at = m.at_fraction(f);
        match by {
            Some("position") | None => Ok(at),
            Some(k) => Ok((placed.at(at)?.1.iter()).find(|x| x.0 == k).map(|x| x.1)),
        }
    };
    let Some(name) = by else {
        return Ok((0..n).map(|i| m.at_fraction(part(i))).collect());
    };
    let known: Vec<String> = (placed.at(m.at_fraction(0.0))?.1.into_iter())
        .map(|x| x.0)
        .collect();
    if name != "position" && !known.iter().any(|k| k == name) {
        return bad(format!(
            "by {name}: the motion doesn't move it (position, {})",
            known.join(", ")
        ));
    }
    // 細かく見て、折り返していないか確かめる
    const FINE: usize = 200;
    let mut y = Vec::with_capacity(FINE + 1);
    for i in 0..=FINE {
        match of(i as f64 / FINE as f64)? {
            Some(v) => y.push(v),
            None => {
                return bad(format!(
                "by {name}: it is infinite at an end of the motion, so equal steps can't be made"
            ))
            }
        }
    }
    let way = (y[FINE] - y[0]).signum();
    if y[FINE] == y[0] || y.windows(2).any(|w| way * (w[1] - w[0]) <= 0.0) {
        return bad(format!(
            "by {name}: it turns back or stops along the motion, so the cam angle can't be proportional to it"
        ));
    }
    (0..n)
        .map(|i| {
            if i == 0 || i == n - 1 {
                return Ok(m.at_fraction(part(i)));
            }
            let want = y[0] + (y[FINE] - y[0]) * part(i);
            let k = y.partition_point(|v| way * (v - want) < 0.0).clamp(1, FINE);
            let (mut a, mut b) = ((k - 1) as f64 / FINE as f64, k as f64 / FINE as f64);
            for _ in 0..50 {
                let c = 0.5 * (a + b);
                match way * (of(c)?.unwrap_or(f64::NAN) - want) < 0.0 {
                    true => a = c,
                    false => b = c,
                }
            }
            Ok(m.at_fraction(0.5 * (a + b)))
        })
        .collect()
}

pub(super) struct CamTable;

impl Analysis for CamTable {
    type Params = CamTableParams;
    type Output = CamTableOut;
    fn meta(&self) -> Meta {
        Meta {
            name: "cam-table",
            about: "Cam table: the values of a zoom or focus motion and the travel of each group, for the mechanical design",
            help: "Cam table of a motion of a project file (a zoom or focus motion): in each row the position, the value of every quantity that the motion moves (moved) and the travel of each group of elements along the axis from the start, positive toward the image, with the image surface fixed (groups); the numbers are in table, by the headings of the columns. The rows are at equal steps of the cam angle, which is proportional to the scale of the motion (the logarithm of a focal length, the reciprocal of an object distance), to the position (by position) or to one of the moved quantities (by G2.shift); angle adds the column of angles. Write it with an extension of csv, xlsx, npz or json",
        }
    }
    fn memory(&self, cx: &Cx<'_>, p: &CamTableParams) -> Vec<Load> {
        // 行ごとに、面の間の間隔・要素の位置と、表の列（JSON の値）
        let ns = cx.system.surfaces.len() as u64;
        vec![Load::new("points", &[p.points], 16 * ns * size::CELL)]
    }
    fn run(&self, cx: &Cx<'_>, p: &CamTableParams) -> Result<CamTableOut> {
        if !(2..=1000).contains(&p.points) {
            return Err(Error::Invalid("points must be 2 to 1000".into()));
        }
        if let Some(a) = p.angle.filter(|a| !(a.is_finite() && *a != 0.0)) {
            return Err(Error::Invalid(format!("angle {a} (not 0)")));
        }
        let doc = project_of(cx)?;
        let m = motion_of(&doc, p.motion.as_deref())?;
        let src = cx.source()?;
        let by = p.by.as_deref().map(str::trim).filter(|b| !b.is_empty());
        let placed = Placed::new(cx, &doc, &m.name)?;
        let at = rows_at(m, &placed, by, p.points)?;
        let mut notes = Notes::default();
        let mut moved: Vec<(String, Vec<Option<f64>>)> = Vec::new();
        let mut seen = Vec::with_capacity(at.len());
        for (i, &x) in at.iter().enumerate() {
            lensbench_core::par::check_cancel()?;
            for (k, v) in placed.at(x)?.1 {
                let c = match moved.iter().position(|c| c.0 == k) {
                    Some(c) => c,
                    None => {
                        moved.push((k, vec![None; at.len()]));
                        moved.len() - 1
                    }
                };
                moved[c].1[i] = Some(v);
            }
            let v = Variant {
                motion: Some((m.name.clone(), x)),
                ..Variant::default()
            };
            let mut n = Vec::new();
            let s = src.load(&v, &mut n);
            if let Err(e) = &s {
                n.push(e.warning_text());
            }
            notes.add(&place(&m.name, x), n);
            seen.push(s.ok().map(|s| (s.air_gaps(), s.element_places())));
        }
        let mut table = serde_json::Map::new();
        let mut add = |name: &str, unit: &str, v: Value| {
            let key = header(name, unit);
            table.insert(key.clone(), v);
            key
        };
        let step = 1.0 / (at.len() - 1) as f64;
        let angle = p.angle.map(|a| {
            let v: Vec<f64> = (0..at.len()).map(|i| a * i as f64 * step).collect();
            add("angle", "°", json!(v))
        });
        let (name, u) = match axis_name(m).as_str() {
            "efl" => ("focal length", "mm"),
            "pmag" => ("magnification", ""),
            "object_distance" => ("object distance", "mm"),
            _ => ("position", ""),
        };
        let position = add(name, u, json!(at));
        let moved = (moved.into_iter())
            .map(|(value, v)| {
                let unit = value_unit(&value);
                CamValue {
                    column: add(&value, unit, json!(v)),
                    value,
                    unit: unit.into(),
                }
            })
            .collect();
        let groups = (groups(&seen).into_iter())
            .map(|((first, last), v)| CamGroup {
                first,
                last,
                column: add(&format!("travel S{first}-S{last}"), "mm", json!(v)),
            })
            .collect();
        Ok(CamTableOut {
            motion: m.name.clone(),
            axis: axis_name(m),
            by: by.map(Into::into),
            position,
            angle,
            moved,
            groups,
            table,
            warnings: notes.lines(),
        })
    }
    fn figure(&self, o: &CamTableOut, fx: &FigureCx) -> Option<Figure> {
        figure(o, fx)
    }
    fn has_figure(&self) -> bool {
        true
    }
    fn read_output(&self, v: &Value) -> Option<CamTableOut> {
        lensbench_analysis::read_json(v)
    }
    /// json 以外は、行ごとの表
    fn save(&self, o: &CamTableOut, path: &std::path::Path) -> Option<Result<Saved>> {
        let is = |e: &str| (path.extension()).is_some_and(|x| x.eq_ignore_ascii_case(e));
        if is("json") {
            return None;
        }
        let written = |r: Result<()>| {
            let mut v = serde_json::to_value(o).map_err(|e| Error::Invalid(e.to_string()))?;
            r?;
            v["written"] = json!(path.display().to_string());
            Ok(Saved::Written(v))
        };
        // 物体距離の null は無限遠
        let cols: Vec<(String, Vec<f64>)> = (o.table.keys())
            .map(|k| {
                let mut v = o.column(k);
                if *k == o.position {
                    v.iter_mut()
                        .filter(|x| x.is_nan())
                        .for_each(|x| *x = f64::INFINITY);
                }
                (k.clone(), v)
            })
            .collect();
        if is("xlsx") {
            let mut s = xlsx::Sheet::new("Cam table");
            let head: Vec<String> = cols.iter().map(|c| c.0.clone()).collect();
            let row = |i: usize| cols.iter().map(|c| c.1[i].into()).collect();
            s.table(&head, (0..cols[0].1.len()).map(row).collect());
            s.freeze = (1, 0);
            let r = lensbench_core::vfs::write(path, xlsx::write(&[s]))
                .map_err(Error::io_at(path.display()));
            return Some(written(r));
        }
        let mut t = table::Table::default();
        (t.cols).extend(cols.into_iter().map(|(h, c)| (h, table::Col::F64(c))));
        t.meta.insert("motion".into(), json!(o.motion));
        Some(written(t.save(path)))
    }
}

/// 1 行の系の、空気の間隔と要素の位置
type Seen = Option<(Vec<(usize, usize, f64)>, Vec<ElementPlace>)>;

/// 間隔の変わらない要素どうしを 1 つの群にし、像面に対する始めからの移動（要素に入る光軸の向き、像の側が正）を出す。
/// 間隔の和でなく位置から求める（ミラーで光が戻る区間では、間隔が広がると前の要素でなく後ろの要素が離れることもある）
fn groups(rows: &[Seen]) -> Vec<Travel> {
    let Some((gaps, places)) = rows.iter().flatten().next() else {
        return Vec::new();
    };
    // 面 k と j の間隔が、どこかの行で変わるか
    let moves = |k: usize, j: usize, t: f64| {
        (rows.iter().flatten())
            .filter_map(|r| r.0.iter().find(|g| (g.0, g.1) == (k, j)))
            .any(|g| (g.2 - t).abs() > 1e-9)
    };
    let cuts: Vec<usize> = (gaps.iter())
        .filter(|&&(k, j, t)| moves(k, j, t))
        .map(|g| g.0)
        .collect();
    if cuts.is_empty() {
        return Vec::new();
    }
    (places.chunk_by(|a, _| !cuts.contains(&a.last)))
        .map(|group| {
            let from = &group[0];
            let travel = (rows.iter())
                .map(|r| {
                    let now = (r.as_ref()?.1.iter()).find(|p| p.first == from.first)?;
                    let d = dot(sub(now.at, from.at), from.axis);
                    // 動かない群に出る丸めの差は 0 にする
                    Some(if d.abs() < 1e-12 { 0.0 } else { d })
                })
                .collect();
            ((from.first, group[group.len() - 1].last), travel)
        })
        .collect()
}

fn figure(o: &CamTableOut, fx: &FigureCx) -> Option<Figure> {
    let (x, axis) = match &o.angle {
        Some(a) => (o.column(a), Axis::new(Text::new("Cam angle [°]"))),
        None => {
            let at = o.table.get(&o.position).and_then(Value::as_array)?;
            (
                at.iter().map(|a| across(&o.axis, a.as_f64())).collect(),
                position_axis(&o.motion, &o.axis),
            )
        }
    };
    let mut views = Vec::new();
    let mut add = |label: &str, p: Panel| {
        if p.has_content() {
            views.push(View {
                label: Text::new(label),
                ..View::single(p)
            });
        }
    };
    let y = with_unit("Travel from the start (positive toward the image)", "mm");
    let mut p = Panel::new(axis.clone(), Axis::new(y).include(&[0.0]));
    for (i, g) in o.groups.iter().enumerate() {
        let name = Text::raw(format!("S{}-S{}", g.first, g.last));
        (p.series).push(Series::xy(name, Tone::Index(i), &x, &o.column(&g.column)));
    }
    add("Travel of each group", p);
    // 量は単位ごとに 1 枚
    for unit in ["mm", "°"] {
        let mut p = Panel::new(axis.clone(), Axis::new(with_unit("Value", unit)));
        for (i, c) in o.moved.iter().filter(|c| c.unit == unit).enumerate() {
            let name = Text::raw(c.value.clone());
            (p.series).push(Series::xy(name, Tone::Index(i), &x, &o.column(&c.column)));
        }
        add("Moved values", p);
    }
    if views.is_empty() {
        return None;
    }
    let f = Figure::new(Text::new("Cam table"), fx, views);
    Some(f.warnings(&o.warnings))
}
