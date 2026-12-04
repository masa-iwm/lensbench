//! System Summary Graphic（OpticStudio の System Summary Graphic）: 系の要点（焦点距離・F 値・瞳・像高・全長・視野・波長など）の表と
//! レイアウトの断面（yz、視野ごとの y の扇）を 1 枚の図にする。GUI の解析の窓・`--plot`・レポートの先頭に載る。
//!
//! 数は処方（`prescription` の一般のデータ）と同じ。断面はレイアウト図（`layout`）の既定と同じ場面から取る。

use lensbench_analysis::defs::PrescriptionOut;
use lensbench_analysis::figure::{
    sig, Arg, Axis, Figure, FigureCx, Panel, Row, Series, Text, Tone, View,
};
use lensbench_analysis::{Analyses, Analysis, Cx, Meta};
use lensbench_core::{Result, System};
use lensbench_export::d2::{self, Layer};
use lensbench_export::scene;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// 設定（無し）
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub(super) struct SummaryParams {}

/// 要点の 1 行
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SummaryRow {
    /// 名前（英語）
    pub label: String,
    /// 値（数は有効数字 6 桁の文字、視野の種類などは英語の名前）
    pub value: String,
    /// 単位（無ければ空）
    pub unit: String,
}

/// 断面の光線 1 本
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SummaryRay {
    /// 視野の番号（1 始まり）
    pub field: usize,
    /// 点 [z, y]（大域、mm）
    pub points: Vec<[f64; 2]>,
}

/// System Summary Graphic の結果
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SummaryOut {
    /// 系の名前
    pub name: String,
    /// レンズの単位
    pub unit: String,
    /// 要点の表
    pub rows: Vec<SummaryRow>,
    /// 玉・ミラー・機構部品の外形（閉じた折れ線 [z, y]）
    pub outlines: Vec<Vec<[f64; 2]>>,
    /// 物体面・像面などの面（折れ線 [z, y]）
    pub surfaces: Vec<Vec<[f64; 2]>>,
    pub rays: Vec<SummaryRay>,
    pub warnings: Vec<String>,
}

pub(super) struct Summary;

impl Analysis for Summary {
    type Params = SummaryParams;
    type Output = SummaryOut;
    fn meta(&self) -> Meta {
        Meta {
            name: "system-summary",
            about: "System summary graphic: the key numbers of the system and the layout in one figure",
            help: "OpticStudio's System Summary Graphic: a table of the effective focal length, back focal length, total track, F-numbers, NA, pupils, paraxial image height, magnification, field, wavelengths and surfaces (the same numbers as prescription) next to the yz layout (the default of layout: a y fan per field)",
        }
    }
    fn run(&self, cx: &Cx<'_>, _: &SummaryParams) -> Result<SummaryOut> {
        let s = cx.system;
        let t = Analyses::builtin()
            .get("prescription")
            .ok_or("no analysis prescription")?
            .run_typed(cx, &json!({}))?;
        let pr: &PrescriptionOut = t.get().ok_or("the prescription result has another type")?;
        let mut warnings = pr.warnings.clone();
        let (outlines, surfaces, rays) = match section(s) {
            Ok(x) => x,
            Err(e) => {
                warnings.push(format!("layout: {e}"));
                Default::default()
            }
        };
        Ok(SummaryOut {
            name: s.name.clone(),
            unit: pr.unit.clone(),
            rows: rows(pr),
            outlines,
            surfaces,
            rays,
            warnings,
        })
    }
    fn figure(&self, o: &SummaryOut, fx: &FigureCx) -> Option<Figure> {
        figure(o, fx)
    }
    fn has_figure(&self) -> bool {
        true
    }
    fn read_output(&self, v: &Value) -> Option<SummaryOut> {
        lensbench_analysis::read_json(v)
    }
}

/// 数の文字（有限でなければ空）
fn num(v: f64) -> String {
    if v.is_finite() {
        sig(v, 6)
    } else {
        String::new()
    }
}

/// 処方の一般のデータから要点の行
fn rows(pr: &PrescriptionOut) -> Vec<SummaryRow> {
    let g = &pr.general;
    let u = pr.unit.as_str();
    let row = |label: &str, value: String, unit: &str| SummaryRow {
        label: label.into(),
        value,
        unit: unit.into(),
    };
    let field_type = match g.field_type.as_str() {
        "angle" => "Angle",
        "object_height" => "Object height",
        "paraxial_image_height" => "Paraxial image height",
        "real_image_height" => "Real image height",
        other => other,
    };
    let field_unit = if g.field_type == "angle" { "°" } else { u };
    let waves: Vec<String> = pr
        .wavelengths
        .iter()
        .map(|w| sig(w.wavelength, 4))
        .collect();
    let mut v = vec![
        row("Effective focal length", num(g.effl), u),
        row("Back focal length", num(g.bfl), u),
        row("Total track", num(g.total_track), u),
        row("Image space F/#", num(g.image_fno), ""),
        row("Working F/#", num(g.wfno), ""),
        row("Image space NA", num(g.image_na), ""),
        row("Object space NA", num(g.object_na), ""),
        row("Entrance pupil diameter", num(g.epd), u),
        row("Entrance pupil position", num(g.enpp), u),
        row("Exit pupil diameter", num(g.expd), u),
        row("Exit pupil position", num(g.expp), u),
        row("Paraxial image height", num(g.paraxial_image_height), u),
        row("Paraxial magnification", num(g.paraxial_mag), ""),
        row("Field type", field_type.into(), ""),
        row("Maximum field", num(g.max_field), field_unit),
        row("Wavelengths", waves.join(", "), "µm"),
        row("Primary wavelength", num(g.primary_wavelength), "µm"),
        row("Surfaces", g.surfaces.to_string(), ""),
        row("Stop surface", g.stop.to_string(), ""),
    ];
    if pr.total_mass.is_finite() && pr.total_mass > 0.0 {
        v.push(row("Total mass of the lenses", sig(pr.total_mass, 4), "g"));
    }
    v
}

type Section = (Vec<Vec<[f64; 2]>>, Vec<Vec<[f64; 2]>>, Vec<SummaryRay>);

/// レイアウト図の既定（yz、視野ごとの y の扇）の断面
fn section(s: &System) -> Result<Section> {
    let so = crate::layout::RaySel::default().options(s, crate::layout::View::YZ)?;
    let sc = scene::build(s, &so)?;
    let (o2, _) = crate::layout::Draw::default().options(false)?;
    let (mut outlines, mut surfaces) = (Vec::new(), Vec::new());
    for sh in d2::shapes(&sc, &o2) {
        match sh.layer {
            Layer::Lens | Layer::Mirror | Layer::Mech => {
                let mut p = sh.pts;
                if let Some(&a) = p.first() {
                    p.push(a);
                }
                outlines.push(p);
            }
            Layer::Surface => surfaces.push(sh.pts),
            Layer::Rays => {}
        }
    }
    let rays = sc
        .rays
        .iter()
        .filter(|r| r.points.len() >= 2)
        .map(|r| SummaryRay {
            field: r.field + 1,
            points: r.points.iter().map(|p| [p[2], p[1]]).collect(),
        })
        .collect();
    Ok((outlines, surfaces, rays))
}

/// 図の記述: レイアウトの断面（縦横同じ縮尺）と要点の表
fn figure(o: &SummaryOut, fx: &FigureCx) -> Option<Figure> {
    let mut lay = Panel::new(
        Axis::new(Text::raw("z [mm]")).unit("mm"),
        Axis::new(Text::raw("y [mm]")).unit("mm"),
    );
    lay.equal = true;
    lay.legend = false;
    for p in &o.outlines {
        lay.series
            .push(Series::new(Text::new("Lens"), Tone::Ink, p.clone()).hidden());
    }
    for p in &o.surfaces {
        lay.series
            .push(Series::new(Text::new("Surface"), Tone::Ref, p.clone()).hidden());
    }
    for r in &o.rays {
        lay.series.push(
            Series::new(
                fx.field_name(r.field),
                Tone::Field(r.field),
                r.points.clone(),
            )
            .hidden(),
        );
    }
    let table = Panel::rows(
        o.rows
            .iter()
            .map(|r| {
                let label = if r.unit.is_empty() {
                    Text::new(&r.label)
                } else {
                    Text::of(
                        "{} [{}]",
                        vec![Arg::Text(Text::new(&r.label)), Arg::Raw(r.unit.clone())],
                    )
                };
                let value = match r.label.as_str() {
                    "Field type" => Text::new(&r.value),
                    _ => Text::raw(&r.value),
                };
                Row::new(label, value)
            })
            .collect(),
    );
    let mut panels = Vec::new();
    if lay.has_content() {
        panels.push(lay);
    }
    panels.push(table);
    let view = View {
        columns: 1,
        panels,
        ..Default::default()
    };
    let mut f = Figure::new(Text::new("System summary"), fx, vec![view]);
    if !o.name.is_empty() {
        f = f.note(Text::raw(&o.name));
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

    #[test]
    fn numbers_and_layout_in_one_figure() {
        let s = a0();
        let o = Summary.run(&Cx::new(&s), &SummaryParams {}).unwrap();
        let efl = o
            .rows
            .iter()
            .find(|r| r.label == "Effective focal length")
            .unwrap();
        let info = crate::analyses()
            .get("info")
            .unwrap()
            .run_json(&Cx::new(&s), &json!({}))
            .unwrap();
        let want = info["effl"].as_f64().unwrap();
        let got: f64 = efl.value.parse().unwrap();
        assert!((got - want).abs() < 1e-5 * want.abs(), "{got} {want}");
        assert!(!o.outlines.is_empty() && !o.rays.is_empty());
        assert!(o
            .rays
            .iter()
            .all(|r| (1..=s.fields.len()).contains(&r.field)));
        let f = Summary.figure(&o, &FigureCx::of(&s)).unwrap();
        let v = &f.views[0];
        assert_eq!(v.panels.len(), 2);
        assert!(v.panels[0].equal && v.panels[1].table.len() == o.rows.len());
        // JSON を通しても同じ図
        let back = Summary
            .read_output(&serde_json::to_value(&o).unwrap())
            .unwrap();
        assert_eq!(Summary.figure(&back, &FigureCx::of(&s)), Some(f));
    }
}
