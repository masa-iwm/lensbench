//! 非順次の追跡（`nsc`）の結果の見せ方: 要約の行、検出器ごとの照度の格子（全体・経路ごと）、経路の表の「順次」の欄と
//! そこから頼む操作、経路の色、カードに出す図（[`figure`]）

use lensbench_analysis::figure::{Axis, Colormap, Figure, Image, Panel, Row, Text, View};
use lensbench_core::text::fmt_sig;
use lensbench_draw::color::Rgba;
use lensbench_draw::raster::Grid;
use lensbench_gui_base::colors;
use lensbench_gui_base::i18n::{tr, trf};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::run_out::Cell;

/// 数の並び（数でない物は NaN）
fn f64s(v: &Value) -> Vec<f64> {
    let all = v.as_array().into_iter().flatten();
    all.map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()
}

/// 4 桁の数
pub(crate) fn n4(x: &Value) -> String {
    fmt_sig(x.as_f64().unwrap_or(f64::NAN), 4)
}

/// 非順次の図の見せ方（解析のパネルごと）。どの経路を
/// 見るかは図の見方（0 は全部の経路、k は表の k 行目）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NscFig {
    /// 照度を対数（log10）で
    pub log: bool,
    /// レイアウト図に枝を重ねる
    pub layout: bool,
    /// レイアウト図に重ねる枝の反射の回数（最小・最大。経路を選んでいる間は使わない）
    pub refl: [usize; 2],
}

impl Default for NscFig {
    fn default() -> Self {
        NscFig {
            log: true,
            layout: true,
            refl: [0, 99],
        }
    }
}

/// 非順次の検出器の照度の格子（`irradiance`、番号 j·nx + i、j は +y の向き）。上の行から並べ直す
pub fn nsc_grid(d: &Value) -> Option<Grid> {
    let g = f64s(&d["irradiance"]);
    grid_of(d, &g)
}

/// 検出器 d の大きさで、値 g（番号 j·nx + i）を上の行からの格子に
fn grid_of(d: &Value, g: &[f64]) -> Option<Grid> {
    let xs = f64s(&d["x"]);
    let ys = f64s(&d["y"]);
    let (nx, ny) = (xs.len(), ys.len());
    let h = f64s(&d["half_mm"]);
    if h.len() != 2 {
        return None;
    }
    Grid::from_bottom_rows(nx, ny, g, [-h[0], h[0], -h[1], h[1]])
}

/// 経路の表の行 row（`pixels` の [画素, 照度] の疎な並び）の照度を、その検出器 d の格子に
pub fn path_grid(d: &Value, row: &Value) -> Option<Grid> {
    let n = d["nx"].as_u64()? as usize * d["ny"].as_u64()? as usize;
    let mut g = vec![0.0; n];
    for p in row["pixels"].as_array()? {
        let (Some(q), Some(w)) = (p[0].as_u64(), p[1].as_f64()) else {
            continue;
        };
        if let Some(x) = g.get_mut(q as usize) {
            *x = w;
        }
    }
    grid_of(d, &g)
}

/// 経路の表の行から頼む操作
#[derive(Debug, Clone, PartialEq)]
pub enum NscAct {
    /// 組合せに迷光の光束を足す（BS の経路・玉の面で折り返す面の並び）
    AddBeam {
        path: Option<String>,
        turn: Vec<lensbench_project::TurnFace>,
    },
    /// ゴーストの順次の系（書き出した .zmx）を開く
    Open(std::path::PathBuf),
}

/// 経路の表の行の順次の系（結果の `sequential`）から頼む操作
pub fn sequential_act(q: &Value) -> Option<NscAct> {
    match q["kind"].as_str()? {
        "beam" => Some(NscAct::AddBeam {
            path: q["path"].as_str().map(str::to_string),
            // turn は 1 つならオブジェクト、2 つ以上は並び
            turn: match &q["turn"] {
                Value::Array(_) => serde_json::from_value(q["turn"].clone()).ok()?,
                t => vec![serde_json::from_value(t.clone()).ok()?],
            },
        }),
        "ghost" => Some(NscAct::Open(q["file"].as_str()?.into())),
        _ => None,
    }
}

/// 要約の行（波長・光線の数・エネルギーの収支）
pub fn budget_line(v: &Value) -> String {
    let b = &v["budget"];
    let lost = ["discarded_w", "truncated_w"].map(|k| b[k].as_f64().unwrap_or(0.0));
    trf(
        "{} µm · {} source rays · source {} W · detected {} W · absorbed {} W · escaped {} W · dropped {} W",
        &[
            &n4(&v["wavelength_um"]),
            &v["source_rays"],
            &n4(&b["source_w"]),
            &n4(&b["detected_w"]),
            &n4(&b["absorbed_w"]),
            &n4(&b["escaped_w"]),
            &fmt_sig(lost[0] + lost[1], 4),
        ],
    )
}

/// 検出器 d の行
pub fn detector_line(d: &Value) -> String {
    trf(
        "Detector {}: {} W, peak {} W/mm²",
        &[
            &d["label"].as_str().unwrap_or_default(),
            &n4(&d["power_w"]),
            &n4(&d["peak_w_mm2"]),
        ],
    )
}

/// 表の k 行目（1 始まり）の経路だけを見ているときの行
pub fn path_line(k: usize, row: &Value) -> String {
    trf(
        "Path {} on {}: {} W ({} of the source)",
        &[
            &k,
            &row["detector"].as_str().unwrap_or_default(),
            &n4(&row["power_w"]),
            &n4(&row["fraction"]),
        ],
    )
}

/// 経路の表の題
pub fn paths_line(v: &Value) -> String {
    let n = v["paths"].as_array().map_or(0, Vec::len);
    trf(
        "Ray paths by detected power ({} of {})",
        &[&n, &v["path_count"]],
    )
}

/// 経路の行 row の検出器（名前が無ければ最初の検出器）
pub fn detector_of<'a>(v: &'a Value, row: &Value) -> Option<&'a Value> {
    let all = v["detectors"].as_array()?;
    let hit = all.iter().find(|d| d["label"] == row["detector"]);
    hit.or(all.first())
}

/// 経路の表の順位 k（1 始まり、0 は表に無い経路）の色
pub fn path_color(k: usize) -> Rgba {
    match k {
        0 => Rgba::rgb(140, 140, 140),
        _ => colors::series(k - 1),
    }
}

/// 経路の表の「順次」の欄
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sequential {
    pub text: String,
    /// 指したときの説明（無ければ空）
    pub tip: String,
    /// ボタンにする（`act` が無ければ押せない）
    pub button: bool,
    pub act: Option<NscAct>,
}

/// 経路の表の「順次」の欄: 場面の系そのものは名前、ゴーストは系を開くボタン、光束に書ける経路は足すボタン、
/// 戻せない経路は「—」（理由は説明）
pub fn sequential(q: &Value) -> Sequential {
    let act = sequential_act(q);
    let plain = |text: &str, tip: &str| Sequential {
        text: text.into(),
        tip: tip.into(),
        ..Default::default()
    };
    let button = |text: String, tip: &str| Sequential {
        text,
        tip: tip.into(),
        button: true,
        act: act.clone(),
    };
    match q["kind"].as_str() {
        Some("system") => plain(
            q["name"].as_str().unwrap_or_default(),
            tr("The path of this system of the scene"),
        ),
        Some("ghost") => button(
            trf("Ghost {}–{}", &[&q["a"], &q["b"]]),
            tr("Open the ghost system (sequential, unfolded at the two reflecting surfaces) to see its spots and MTF"),
        ),
        Some("beam") => button(
            trf("+ {}", &[&tr("Beam")]),
            tr("Add this path to the beams of the system (stray light role, turned back at the lens surface)"),
        ),
        Some(_) => {
            let why = q["reason"].as_str().unwrap_or_default();
            plain("—", &lensbench_core::i18n::tr(why))
        }
        None => Sequential::default(),
    }
}

/// カードの図: 見方は全部の経路（検出器ごと）と、表の経路 1 つずつ。経路の表は全部の経路の見方の下に
pub fn figure(v: &Value) -> Option<Figure> {
    let dets = v["detectors"].as_array().filter(|d| !d.is_empty())?;
    let map = |g: Grid, title: String| {
        let im = Image {
            w: g.w,
            h: g.h,
            values: g.v,
            extent: g.extent,
            log: true,
            ..Default::default()
        }
        .auto(Colormap::Viridis, Text::raw(tr("Irradiance [W/mm²]")));
        let hi = im.range[1].max(1e-300);
        let [x, y] = ["x [mm]", "y [mm]"].map(|t| Axis::new(Text::raw(t)));
        Panel {
            title: Some(Text::raw(title)),
            ..Panel::image(x, y, im.range(0.0, hi))
        }
    };
    let all = dets
        .iter()
        .filter_map(|d| Some(map(nsc_grid(d)?, detector_line(d))));
    let none = Vec::new();
    let rows = v["paths"].as_array().unwrap_or(&none);
    let mut all = View {
        label: Text::raw(tr("All paths")),
        columns: 1,
        panels: all.collect(),
        ..Default::default()
    };
    if !rows.is_empty() {
        all.panels.push(Panel {
            title: Some(Text::raw(paths_line(v))),
            ..path_panel(rows, true)
        });
    }
    let mut views = vec![all];
    views.extend(rows.iter().enumerate().filter_map(|(i, r)| {
        let g = path_grid(detector_of(v, r)?, r)?;
        Some(View {
            label: Text::with("Path {}", &[&(i + 1)]),
            notes: vec![Text::raw(r["events"].as_str().unwrap_or_default())],
            ..View::single(map(g, path_line(i + 1, r)))
        })
    }));
    Some(Figure {
        notes: vec![Text::raw(budget_line(v))],
        views,
        ..Default::default()
    })
}

/// 経路の表の見出し（tr の鍵）と行の字（`on` なら検出器の列も）
fn path_rows(rows: &[Value], on: bool) -> (Vec<&'static str>, Vec<Vec<String>>) {
    let mut head = vec![
        "#",
        "Detector",
        "Reflections",
        "Power [W]",
        "Fraction",
        "Rays",
        "Events",
    ];
    let line = |r: &Value| {
        let word = |k: &str| r[k].as_str().unwrap_or_default().to_owned();
        let mut c = vec![
            r["rank"].to_string(),
            word("detector"),
            r["reflections"].to_string(),
            n4(&r["power_w"]),
            n4(&r["fraction"]),
            r["rays"].to_string(),
            word("events"),
        ];
        if !on {
            c.remove(1);
        }
        c
    };
    if !on {
        head.remove(1);
    }
    (head, rows.iter().map(line).collect())
}

/// 経路の表（`on` なら検出器の列も）
pub fn path_table(rows: &[Value], on: bool) -> crate::run_out::Grid {
    let (head, rows) = path_rows(rows, on);
    crate::run_out::Grid {
        id: "paths",
        wide: true,
        head: head.into_iter().map(|t| tr(t).to_owned()).collect(),
        rows: (rows.into_iter())
            .map(|r| r.into_iter().map(Cell::Num).collect())
            .collect(),
        ..Default::default()
    }
}

/// [`path_table`] を、カードの図の中の表に
pub(crate) fn path_panel(rows: &[Value], on: bool) -> Panel {
    let (head, rows) = path_rows(rows, on);
    let line = |r: Vec<String>| {
        let mut c = r.into_iter().map(Text::raw);
        let [label, value] = [(); 2].map(|_| c.next().unwrap_or_default());
        Row {
            more: c.collect(),
            ..Row::new(label, value)
        }
    };
    Panel {
        head: head.into_iter().map(|t| Text::raw(tr(t))).collect(),
        ..Panel::rows(rows.into_iter().map(line).collect())
    }
}
