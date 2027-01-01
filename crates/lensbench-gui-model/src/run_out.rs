//! 実行の結果のカードの中身: 上から並べる字・表・図・畳める節（[`Part`]）を、結果の型から作る。どう描くか（色・字の大きさ・
//! 部品）は使う側が [`Look`]・[`Cell`] から決める
//!
//! - 最適化（[`opt`]）・差し替え探索（[`swap`]）・ズーム軌跡（[`zoom`]）・フォーカスカーブ（[`focus`]）・公差（[`tol`]）・熱の構成（[`thermal`]）
//! - どの種類にも共通の、進みの字（[`progress_text`]）・履歴の行（[`mark_text`]）・2 つの実行の比べ（[`versus`]）

pub mod focus;
pub mod opt;
pub mod swap;
pub mod thermal;
pub mod tol;
pub mod zoom;

use lensbench_analysis::figure::{
    Axis, Figure, Key, Panel, Rule, Series, Stroke, Text, Tone, View,
};
use lensbench_core::text::{fmt_num, fmt_sig};
use lensbench_docedit::runs::{
    compare, metric_label, plan_text, Pair, Progress, Run, RunKind, RunState, Runs,
};
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::Value;

use crate::undo::set_lines::place_name;

/// 字の見せ方
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Body,
    Strong,
    /// 薄い字
    Weak,
    /// 小さい字
    Small,
    /// 小さく薄い字（説明）
    Note,
    /// 注意の色
    Warn,
    /// 小さい字で、注意の色
    SmallWarn,
}

/// 列の見出し `name` に単位を添える（単位が無ければそのまま）
fn with_unit(name: &str, unit: &str) -> String {
    if unit.is_empty() {
        name.into()
    } else {
        format!("{name} [{unit}]")
    }
}

/// 上から並べる物
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Line {
        text: String,
        look: Look,
        /// 指すと出る説明
        tip: Option<String>,
    },
    Grid(Grid),
    Plot(Plot),
    /// 畳める節
    Fold {
        id: String,
        title: String,
        /// 題を太字に
        strong: bool,
        /// 初めから開いておく
        open: bool,
        parts: Vec<Part>,
    },
}

impl Part {
    pub fn line(text: impl Into<String>, look: Look) -> Part {
        Part::Line {
            text: text.into(),
            look,
            tip: None,
        }
    }

    /// 計算の側の英語の文 t を訳した、小さく薄い行
    pub(crate) fn note(t: &str) -> Part {
        Part::line(lensbench_core::i18n::tr(t), Look::Note)
    }
}

/// 表のセル
#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Text(String),
    /// 数（幅のそろった字で）
    Num(String),
    /// 字の見せ方つき
    Look(String, Look),
    /// この行の物を使うボタン（false は押せない）
    Use(bool),
}

/// 見るだけの表
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Grid {
    pub id: &'static str,
    /// 列が多く、横に送って見る
    pub wide: bool,
    /// 残りの幅を最後の列に渡す
    pub fill: bool,
    pub head: Vec<String>,
    /// 見出しを太字に（false は小さく薄い字）
    pub strong: bool,
    pub rows: Vec<Vec<Cell>>,
}

/// 折れ線・棒の図
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plot {
    pub id: &'static str,
    pub height: f32,
    /// 図の上に書く名前
    pub title: Option<String>,
    pub x: String,
    pub y: Option<String>,
    /// 縦の値は元の値の log10（目盛りは元の値で出す）
    pub log: bool,
    pub legend: bool,
    pub lines: Vec<Line>,
    pub bars: Option<Bars>,
    /// 縦の線（名前・横の値）。1 本目は破線、2 本目は点線
    pub at: Vec<(String, f64)>,
}

impl Plot {
    /// ポインタの所（横の値 x）に出す文。累積分布は、その値以下の割合。ほかの図は None
    pub fn read(&self, x: f64) -> Option<String> {
        let l = self.lines.iter().find(|l| l.cumulative)?;
        let n = l.points.partition_point(|p| p[0] <= x);
        let y = n.checked_sub(1).map_or(0.0, |i| l.points[i][1]);
        Some(trf(
            "{} or less: {} %",
            &[&fmt_sig(x, 4), &format!("{y:.1}")],
        ))
    }

    /// 解析と同じ図の記述に
    pub fn figure(&self) -> Figure {
        let raw = |t: &str| Text::raw(t);
        let mut g = Panel::new(
            Axis::new(raw(&self.x)),
            Axis::new(raw(self.y.as_deref().unwrap_or_default())),
        );
        g.y.log = self.log;
        g.title = self.title.as_deref().map(raw);
        g.legend = self.legend;
        for (i, l) in self.lines.iter().enumerate() {
            let line = Series::new(raw(&l.name), Tone::Index(i), l.points.clone());
            if l.dots {
                g.series.push(line.clone().hidden().dots());
            }
            g.series.push(line);
        }
        if let Some(b) = &self.bars {
            g.bars.push(lensbench_analysis::figure::Bars {
                name: raw(&b.name),
                tone: Tone::Index(0),
                bars: b.bars.iter().map(|b| [b.0 + b.1 / 2.0, b.2]).collect(),
                width: b.bars.first().map_or(1.0, |b| b.1),
                labels: Vec::new(),
            });
            g.y = g.y.include(&[0.0]);
        }
        let mut key = Vec::new();
        for (i, (name, x)) in self.at.iter().enumerate() {
            let stroke = match i {
                0 => Stroke::Dashed,
                _ => Stroke::Dotted,
            };
            g.x = std::mem::take(&mut g.x).include(&[*x]);
            g.rules.push(Rule {
                vertical: true,
                at: *x,
                tone: Tone::Ref,
                stroke,
            });
            key.push(Key {
                tone: None,
                stroke: Some(stroke),
                cross: false,
                label: raw(name),
            });
        }
        Figure {
            views: vec![View {
                columns: 1,
                panels: vec![g],
                key,
                ..View::default()
            }],
            ..Figure::default()
        }
    }
}

/// 折れ線
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Line {
    pub name: String,
    pub points: Vec<[f64; 2]>,
    /// 点も描き、色を並びの順の色に
    pub dots: bool,
    /// 累積分布（小さい順の値と、その値以下の割合 [%]）
    pub cumulative: bool,
}

/// 棒
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bars {
    pub name: String,
    /// 下端・幅・高さ
    pub bars: Vec<(f64, f64, f64)>,
}

/// 値の無い数は「—」
fn num(v: Option<f64>) -> String {
    v.map_or("—".into(), fmt_num)
}

fn texts<const N: usize>(t: [&str; N]) -> Vec<String> {
    t.map(str::to_string).to_vec()
}

/// 進みの割合の文字（残りの見込みつき）。secs は始めてからの時間
pub fn progress_text(k: RunKind, p: &Progress, params: &Value, secs: f64) -> String {
    let t = p.text(k, params);
    match p.fraction() {
        // 始めのうちは見込みが大きく外れるので出さない
        Some(f) if f > 0.02 && f < 1.0 && secs > 2.0 => {
            let left = secs * (1.0 - f) / f;
            format!("{t} {}", trf("({} s left)", &[&format!("{left:.0}")]))
        }
        _ => t,
    }
}

/// 秒の文字
pub fn secs_text(s: f64) -> String {
    trf("{} s", &[&format!("{s:.1}")])
}

/// 計算の量の見込みと、前に終わりまで回したときの時間（どちらも無ければ空）
pub fn plan_line<T>(runs: &Runs<T>, k: RunKind, params: &Value) -> String {
    let last = (runs.list().iter().rev())
        .filter(|r| r.kind == k && !r.check && r.state == RunState::Done)
        .find_map(|r| r.secs);
    let last = last.map(|s| trf("last run {}", &[&secs_text(s)]));
    let parts = [plan_text(k, params), last.unwrap_or_default()];
    let parts: Vec<&str> = (parts.iter().map(String::as_str))
        .filter(|t| !t.is_empty())
        .collect();
    parts.join(" · ")
}

/// 有効数字 n 桁。整数（組の数・試行の数など）は桁が多くても丸めない（結果のカードの数と食い違うため）
fn short(x: f64, n: i32) -> String {
    if x.fract() == 0.0 && x.abs() < 1e10 {
        // -0 は 0 と書く
        format!("{:.0}", x + 0.0)
    } else {
        fmt_sig(x, n)
    }
}

/// 履歴の行の、止めたか・一番大事な数・かかった時間
pub fn mark_text<T>(r: &Run<T>) -> String {
    let mut t: Vec<String> = Vec::new();
    if matches!(r.state, RunState::Stopped) {
        t.push(tr("Stopped").into());
    }
    if let Some((n, x, u)) = r.summary.metrics.first() {
        let v = short(*x, 4);
        t.push(format!("{} {v} {u}", metric_label(n)).trim_end().into());
    }
    if let Some(s) = r.secs {
        t.push(secs_text(s));
    }
    if let Some(o) = r.outdated {
        t.push(o.mark().into());
    }
    t.join(" · ")
}

/// 比べる表の値（数は 6 桁）
fn value_text(v: &Option<Value>) -> String {
    match v {
        None | Some(Value::Null) => "—".into(),
        Some(Value::Number(n)) => n.as_f64().map_or_else(|| n.to_string(), |x| short(x, 6)),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(true)) => tr("On").into(),
        Some(Value::Bool(false)) => tr("Off").into(),
        // 既定のままの組（省けばしない探し方など）
        Some(Value::Object(m)) if m.is_empty() => tr("On").into(),
        Some(v) => v.to_string(),
    }
}

/// 2 つの実行を比べる表: 要の数・求めた値・違う設定。幅は使う側で横に送る
pub fn versus<T>(a: &Run<T>, b: &Run<T>) -> Vec<Part> {
    let c = compare(a, b);
    let other = c.systems.then(|| {
        let t = tr("These runs started from different systems (or from another state or beam)");
        Part::line(t, Look::Warn)
    });
    let desc = crate::run_set::desc_of(a.kind);
    let settings: Vec<Pair> = (c.settings.iter())
        .map(|(n, x, y)| {
            // 解析と同じ欄の実行（ゴースト・ノンシーケンシャルなど）は、解析の欄の名前
            let form = lensbench_gui_base::argform::analysis_label(a.kind.name(), n);
            let name = form.map_or_else(|| place_name(desc, n), str::to_owned);
            (name, x.clone(), y.clone())
        })
        .collect();
    let parts: [(&str, &[Pair]); 3] = [
        (tr("Result"), &c.metrics),
        (tr("Solved values"), &c.values),
        (tr("Settings that differ"), &settings),
    ];
    let mut rows = Vec::new();
    for (title, pairs) in parts.into_iter().filter(|p| !p.1.is_empty()) {
        rows.push(vec![Cell::Look(title.into(), Look::Strong)]);
        for (n, x, y) in pairs {
            let num = |v: &Option<Value>| v.as_ref().and_then(Value::as_f64);
            let d = match (num(x), num(y)) {
                (Some(x), Some(y)) => short(y - x, 4),
                _ => String::new(),
            };
            rows.push(vec![
                Cell::Text(n.clone()),
                Cell::Num(value_text(x)),
                Cell::Num(value_text(y)),
                Cell::Num(d),
            ]);
        }
    }
    let table = Part::Grid(Grid {
        id: "run_versus",
        head: vec![String::new(), a.title(), b.title(), tr("Difference").into()],
        rows,
        ..Grid::default()
    });
    other.into_iter().chain([table]).collect()
}
