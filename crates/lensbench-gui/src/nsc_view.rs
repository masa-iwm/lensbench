//! 非順次の追跡（`nsc`）の図: エネルギーの収支の行、検出器ごとの照度の図（線形・対数、経路ごとの寄与）、
//! 経路ごとのパワーの表と、レイアウト図に重ねる枝の折れ線（[`StrayLines`]）

use egui::{Color32, RichText, Ui};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;

use crate::figures::{f64s, heatmap, memo, weak, Cmap, FigState, Grid};
use lensbench_core::text::fmt_sig;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_kit::theme;

/// 対数の図で見せる桁の数（ピークから下へ）
const DECADES: f64 = 6.0;

/// 非順次の図の見せ方（解析のパネルごと、[`crate::figures::FigState::nsc`]。設定の欄 [`fields`] で変える）。どの経路を
/// 見るかは図の見方（[`FigState::view`]、0 は全部の経路、k は表の k 行目）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct NscFig {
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
pub(crate) fn nsc_grid(d: &Value) -> Option<Grid> {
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
pub(crate) fn path_grid(d: &Value, row: &Value) -> Option<Grid> {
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

/// 照度の図（線形か対数）
fn irradiance_map(ui: &mut Ui, salt: (u64, usize, usize), g: &Grid, log: bool, h: f32) {
    if log {
        let (lg, lo, hi) = g.log10(DECADES);
        heatmap(
            ui,
            ("nsc", salt, true),
            &lg,
            Cmap::Viridis,
            lo,
            hi,
            ("x [mm]", "y [mm]", tr("log10 irradiance [W/mm²]")),
            h,
        );
    } else {
        let peak = g.range().map(|r| r.1).filter(|x| *x > 0.0).unwrap_or(1.0);
        heatmap(
            ui,
            ("nsc", salt, false),
            g,
            Cmap::Viridis,
            0.0,
            peak,
            ("x [mm]", "y [mm]", tr("Irradiance [W/mm²]")),
            h,
        );
    }
}

/// 設定の中の、図の見せ方の欄: 照度の対数、レイアウト図に重ねるかと反射の回数の範囲。rays は結果に枝があるか、path は
/// 見ている経路（0 は全部）
pub(crate) fn fields(ui: &mut Ui, st: &mut NscFig, rays: bool, path: usize) {
    use lensbench_gui_kit::widgets::Num;
    ui.checkbox(&mut st.log, tr("Log (log10)"));
    ui.add_enabled(
        rays,
        egui::Checkbox::new(&mut st.layout, tr("Show on the layout")),
    )
    .on_hover_text(tr(
        "Draw the detected branches of some source rays on the layout, colored by their row in the path table (gray: not in the table). Choose a row to draw only that path",
    ));
    ui.add_enabled_ui(rays && st.layout && path == 0, |ui| {
        ui.horizontal(|ui| {
            ui.label(tr("Reflections"));
            let [lo, hi] = &mut st.refl;
            ui.add(Num::new(lo).range(0..=99))
                .accessible_name(tr("Fewest reflections"));
            ui.label("–");
            ui.add(Num::new(hi).range(0..=99))
                .accessible_name(tr("Most reflections"));
            *hi = (*hi).max(*lo);
        });
    });
}

/// 非順次の追跡: エネルギーの収支、検出器ごとの照度の図、経路ごとのパワーの表。経路は図の見方として選ぶ
pub(crate) fn show(ui: &mut Ui, id: u64, gen: u64, v: &Value, fig: &mut FigState) -> bool {
    let Some(dets) = v["detectors"].as_array() else {
        return false;
    };
    let n = |x: &Value| fmt_sig(x.as_f64().unwrap_or(f64::NAN), 4);
    let b = &v["budget"];
    ui.label(weak(
        ui,
        trf(
            "{} µm · {} source rays · source {} W · detected {} W · absorbed {} W · escaped {} W · dropped {} W",
            &[
                &n(&v["wavelength_um"]),
                &v["source_rays"],
                &n(&b["source_w"]),
                &n(&b["detected_w"]),
                &n(&b["absorbed_w"]),
                &n(&b["escaped_w"]),
                &fmt_sig(
                    b["discarded_w"].as_f64().unwrap_or(0.0)
                        + b["truncated_w"].as_f64().unwrap_or(0.0),
                    4,
                ),
            ],
        ),
    ));
    for w in v["warnings"].as_array().into_iter().flatten() {
        if let Some(t) = w.as_str() {
            ui.label(
                RichText::new(lensbench_core::i18n::tr(t))
                    .small()
                    .color(theme::warn(ui.visuals())),
            );
        }
    }
    let empty = Vec::new();
    let rows = v["paths"].as_array().unwrap_or(&empty);
    if fig.view > rows.len() {
        fig.view = 0;
    }
    let mut views = Vec::new();
    if !rows.is_empty() {
        views.push(tr("All paths").to_string());
        views.extend((1..=rows.len()).map(|k| trf("Path {}", &[&k])));
    }
    let rays = v["rays"].as_array().is_some_and(|r| !r.is_empty());
    crate::figure_view::set_head(
        ui,
        id,
        crate::figure_view::Head {
            cmd: "nsc".into(),
            views,
            nsc: Some(rays),
            ..Default::default()
        },
    );
    let (st, path) = (&fig.nsc, &mut fig.view);
    let h = (ui.available_height() * 0.5 / dets.len().max(1) as f32).clamp(160.0, 480.0);
    if *path > 0 {
        // 選んだ経路だけの照度（その経路の検出器）
        let row = &rows[*path - 1];
        let d = dets
            .iter()
            .find(|d| d["label"] == row["detector"])
            .unwrap_or(&dets[0]);
        ui.label(trf(
            "Path {} on {}: {} W ({} of the source)",
            &[
                &*path,
                &row["detector"].as_str().unwrap_or_default(),
                &n(&row["power_w"]),
                &n(&row["fraction"]),
            ],
        ));
        let k = *path;
        let g = memo(ui, ("nsc-path-grid", id, k), gen, || path_grid(d, row));
        if let Some(g) = &*g {
            irradiance_map(ui, (id, k, 1), g, st.log, h);
        }
    } else {
        let grids = memo(ui, ("nsc-grid", id), gen, || {
            dets.iter().map(nsc_grid).collect::<Vec<_>>()
        });
        for (k, (d, g)) in dets.iter().zip(grids.iter()).enumerate() {
            ui.label(trf(
                "Detector {}: {} W, peak {} W/mm²",
                &[
                    &d["label"].as_str().unwrap_or_default(),
                    &n(&d["power_w"]),
                    &n(&d["peak_w_mm2"]),
                ],
            ));
            if let Some(g) = g {
                irradiance_map(ui, (id, k, 0), g, st.log, h);
            }
        }
    }
    if rows.is_empty() {
        return true;
    }
    ui.label(trf(
        "Ray paths by detected power ({} of {})",
        &[&rows.len(), &v["path_count"]],
    ));
    ui.label(weak(
        ui,
        tr("Click a row to see the irradiance of that path only"),
    ));
    let seq = rows.iter().any(|r| !r["sequential"].is_null());
    egui::ScrollArea::horizontal()
        .id_salt(("nsc-paths", id))
        .show(ui, |ui| {
            egui::Grid::new(("nsc-paths-grid", id))
                .striped(true)
                .spacing([14.0, 4.0])
                .show(ui, |ui| {
                    ui.strong("#");
                    ui.strong(tr("Detector"));
                    ui.strong(tr("Reflections"));
                    ui.strong(tr("Power [W]"));
                    ui.strong(tr("Fraction"));
                    ui.strong(tr("Rays"));
                    if seq {
                        ui.strong(tr("Sequential"));
                    }
                    ui.strong(tr("Events"));
                    ui.end_row();
                    for (i, r) in rows.iter().enumerate() {
                        let k = i + 1;
                        let mark = RichText::new(r["rank"].to_string()).color(path_color(k));
                        if ui
                            .selectable_label(*path == k, mark)
                            .on_hover_text(tr("Show this path only (click again for all)"))
                            .clicked()
                        {
                            *path = if *path == k { 0 } else { k };
                        }
                        ui.label(r["detector"].as_str().unwrap_or_default());
                        ui.label(r["reflections"].to_string());
                        ui.label(n(&r["power_w"]));
                        ui.label(n(&r["fraction"]));
                        ui.label(r["rays"].to_string());
                        if seq {
                            if let Some(a) = sequential_cell(ui, &r["sequential"]) {
                                request(ui.ctx(), a);
                            }
                        }
                        ui.label(r["events"].as_str().unwrap_or_default());
                        ui.end_row();
                    }
                });
        });
    true
}

/// 経路の表の行から頼む操作（画面の一時データに置き、[`take_request`] でアプリが受ける）
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum NscAct {
    /// 組合せに迷光の光束を足す（BS の経路・玉の面で折り返す面の並び）
    AddBeam {
        path: Option<String>,
        turn: Vec<lensbench_project::TurnFace>,
    },
    /// ゴーストの順次の系（書き出した .zmx）を開く
    Open(std::path::PathBuf),
}

/// ゴーストの系を書く一時フォルダ（プロセスごと。いくつも開いた GUI で上書きし合わない。Web 版は無し）
pub(crate) fn ghost_dir() -> Option<std::path::PathBuf> {
    #[cfg(target_arch = "wasm32")]
    return None;
    #[cfg(not(target_arch = "wasm32"))]
    Some(
        std::env::temp_dir()
            .join("lensbench")
            .join(format!("nsc-ghosts-{}", std::process::id())),
    )
}

fn request_id() -> egui::Id {
    egui::Id::unique("lensbench-nsc-request")
}

fn request(ctx: &egui::Context, a: NscAct) {
    ctx.data_mut(|d| d.insert_temp(request_id(), Some(a)));
}

/// 経路の表の行から頼まれた操作（1 回だけ返す）
pub(crate) fn take_request(ctx: &egui::Context) -> Option<NscAct> {
    ctx.data_mut(|d| d.remove_temp::<Option<NscAct>>(request_id()))
        .flatten()
}

/// 経路の表の行の順次の系（結果の `sequential`）から頼む操作
pub(crate) fn sequential_act(q: &Value) -> Option<NscAct> {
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

/// 経路の表の「順次」の欄: 場面の系そのものは名前、ゴーストは系を開くボタン、光束に書ける経路は足すボタン、
/// 戻せない経路は「—」（理由はホバー）
fn sequential_cell(ui: &mut Ui, q: &Value) -> Option<NscAct> {
    let act = sequential_act(q);
    match q["kind"].as_str() {
        Some("system") => {
            ui.label(q["name"].as_str().unwrap_or_default())
                .on_hover_text(tr("The path of this system of the scene"));
        }
        Some("ghost") => {
            let text = trf("Ghost {}–{}", &[&q["a"], &q["b"]]);
            let clicked = ui
                .add_enabled(act.is_some(), egui::Button::new(text).small())
                .on_hover_text(tr(
                    "Open the ghost system (sequential, unfolded at the two reflecting surfaces) to see its spots and MTF",
                ))
                .clicked();
            return act.filter(|_| clicked);
        }
        Some("beam") => {
            let clicked = ui
                .small_button(trf("+ {}", &[&tr("Beam")]))
                .on_hover_text(tr(
                    "Add this path to the beams of the combination (stray light role, turned back at the lens surface)",
                ))
                .clicked();
            return act.filter(|_| clicked);
        }
        Some(_) => {
            let why = q["reason"].as_str().unwrap_or_default();
            ui.label("—").on_hover_text(lensbench_core::i18n::tr(why));
        }
        None => {
            ui.label("");
        }
    }
    None
}

/// 経路の表の順位 k（1 始まり、0 は表に無い経路）の色
pub(crate) fn path_color(k: usize) -> Color32 {
    if k == 0 {
        Color32::from_gray(140)
    } else {
        theme::series(k - 1)
    }
}

/// レイアウト図に重ねる枝（画面の一時データ）の鍵: 作った解析のパネル・結果の世代・見せ方・見ている経路（0 は全部）
type StrayKey = Option<(u64, u64, NscFig, usize)>;

fn stray_id() -> egui::Id {
    egui::Id::unique("lensbench-nsc-stray")
}

/// レイアウト図に重ねる枝（[`set_stray`] で置いたもの）
pub(crate) fn stray(ctx: &egui::Context) -> Option<Arc<StrayLines>> {
    ctx.data(|d| d.get_temp::<(StrayKey, Option<Arc<StrayLines>>)>(stray_id()))
        .and_then(|x| x.1)
}

/// レイアウト図に重ねる枝を、鍵 key（None は重ねない）の結果から置く。鍵が前と同じなら作り直さない。
/// result はパネルの番号から結果を引く
pub(crate) fn set_stray<'a>(
    ctx: &egui::Context,
    key: StrayKey,
    result: impl FnOnce(u64) -> Option<&'a Value>,
) {
    let old = ctx.data(|d| d.get_temp::<(StrayKey, Option<Arc<StrayLines>>)>(stray_id()));
    if old.as_ref().is_some_and(|o| o.0 == key) {
        return;
    }
    let lines = key.as_ref().and_then(|(id, _, st, path)| {
        result(*id).map(|v| Arc::new(StrayLines::from_result(v, st, *path)))
    });
    ctx.data_mut(|d| d.insert_temp(stray_id(), (key, lines)));
}

/// レイアウト図に重ねる枝の折れ線（大域座標 mm）: 色と点
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct StrayLines {
    pub lines: Vec<(Color32, Vec<[f64; 3]>)>,
}

impl StrayLines {
    /// 結果 v の `rays` を、見せ方 st と見ている経路 path（0 は全部）で選んで色を付ける。パワーの小さい枝ほど
    /// 薄く（ピークから [`DECADES`] 桁で）
    pub(crate) fn from_result(v: &Value, st: &NscFig, path: usize) -> StrayLines {
        let Some(rays) = v["rays"].as_array() else {
            return StrayLines::default();
        };
        let keep = |r: &&Value| {
            let k = r["path"].as_u64().unwrap_or(0) as usize;
            if path > 0 {
                return k == path;
            }
            let m = r["reflections"].as_u64().unwrap_or(0) as usize;
            (st.refl[0]..=st.refl[1]).contains(&m)
        };
        let chosen: Vec<&Value> = rays.iter().filter(keep).collect();
        let top = chosen
            .iter()
            .filter_map(|r| r["power_w"].as_f64())
            .fold(0.0, f64::max);
        let lines = chosen
            .into_iter()
            .filter_map(|r| {
                let p = r["power_w"].as_f64().unwrap_or(0.0);
                let t = if top > 0.0 && p > 0.0 {
                    (1.0 + (p / top).log10() / DECADES).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let pts: Vec<[f64; 3]> = r["pts"]
                    .as_array()?
                    .iter()
                    .filter_map(|q| Some([q[0].as_f64()?, q[1].as_f64()?, q[2].as_f64()?]))
                    .collect();
                let k = r["path"].as_u64().unwrap_or(0) as usize;
                // 表に無い経路は控えめに
                let a = (0.2 + 0.7 * t as f32) * if k == 0 { 0.4 } else { 1.0 };
                (pts.len() >= 2).then(|| (k, path_color(k).gamma_multiply(a), pts))
            })
            .collect::<Vec<_>>();
        // 表に無い経路を先に（表の経路が上に描かれる）。表の経路は順位の大きい方から
        let mut lines = lines;
        lines.sort_by_key(|x| if x.0 == 0 { usize::MAX } else { x.0 });
        lines.reverse();
        StrayLines {
            lines: lines.into_iter().map(|x| (x.1, x.2)).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn result() -> Value {
        json!({
            "detectors": [{"label": "IMA", "half_mm": [1.0, 1.0], "nx": 2, "ny": 2,
                "x": [-0.5, 0.5], "y": [-0.5, 0.5], "irradiance": [1.0, 2.0, 3.0, 4.0]}],
            "paths": [
                {"rank": 1, "detector": "IMA", "pixels": [[0, 1.0], [3, 4.0]]},
                {"rank": 2, "detector": "IMA", "pixels": [[2, 3.0]]},
            ],
            "rays": [
                {"path": 1, "reflections": 0, "power_w": 1.0, "pts": [[0, 0, 0], [0, 0, 10]]},
                {"path": 2, "reflections": 2, "power_w": 1e-3, "pts": [[0, 0, 0], [0, 1, 10]]},
                {"path": 0, "reflections": 4, "power_w": 1e-9, "pts": [[0, 0, 0], [0, 2, 10]]},
            ],
        })
    }

    /// 経路の画素の疎な並びは、全体の照度と同じ並べ方（上の行から）の格子になる
    #[test]
    fn path_grid_matches_the_detector_layout() {
        let v = result();
        let d = &v["detectors"][0];
        assert_eq!(nsc_grid(d).unwrap().v, [3.0, 4.0, 1.0, 2.0]);
        let g = path_grid(d, &v["paths"][0]).unwrap();
        assert_eq!(g.v, [0.0, 4.0, 1.0, 0.0]);
        assert_eq!(g.extent, [-1.0, 1.0, -1.0, 1.0]);
    }

    /// 重ねる枝は選んだ経路か反射の回数で選び、パワーの小さいものほど薄い
    #[test]
    fn stray_lines_follow_the_choice() {
        let v = result();
        let all = StrayLines::from_result(&v, &NscFig::default(), 0);
        assert_eq!(all.lines.len(), 3);
        // 表に無い経路が先、順位 1 が最後（上に描く）。パワーの大きいものほど濃い
        assert_eq!(all.lines[0].1[1], [0.0, 2.0, 10.0]);
        assert_eq!(all.lines[2].1[1], [0.0, 0.0, 10.0]);
        assert!(all.lines[2].0.a() > all.lines[1].0.a());
        assert!(all.lines[1].0.a() > all.lines[0].0.a());
        let st = NscFig {
            refl: [2, 2],
            ..Default::default()
        };
        assert_eq!(StrayLines::from_result(&v, &st, 0).lines.len(), 1);
        // 経路を選んでいる間は反射の回数で絞らない
        let one = StrayLines::from_result(&v, &st, 1);
        assert_eq!(one.lines.len(), 1);
        assert_eq!(one.lines[0].1[1], [0.0, 0.0, 10.0]);
        assert!(StrayLines::from_result(&json!({}), &st, 0).lines.is_empty());
    }

    /// 経路の表の「順次」の欄: 光束に書ける行は足す、ゴーストは書いた系を開く、ほかは何もしない
    #[test]
    fn sequential_rows_ask_for_actions() {
        let beam = json!({"kind": "beam", "path": "TT", "turn": {"block": "L1", "surface": 1}});
        let Some(NscAct::AddBeam { path, turn }) = sequential_act(&beam) else {
            panic!("{beam}");
        };
        assert_eq!(path.as_deref(), Some("TT"));
        assert_eq!(turn.len(), 1);
        assert_eq!(
            (turn[0].block.as_str(), turn[0].surface, turn[0].pass),
            ("L1", Some(1), 0)
        );
        // 2 回以上の折り返しは並び
        let two = json!({"kind": "beam", "path": null,
            "turn": [{"block": "L1", "surface": 1}, {"block": "L1", "surface": 0}]});
        let Some(NscAct::AddBeam { path, turn }) = sequential_act(&two) else {
            panic!("{two}");
        };
        assert_eq!(path, None);
        assert_eq!(
            turn.iter().map(|t| t.surface).collect::<Vec<_>>(),
            [Some(1), Some(0)]
        );
        let g = json!({"kind": "ghost", "system": "system", "a": 5, "b": 3, "file": "/tmp/ghost_5_3.zmx"});
        assert_eq!(
            sequential_act(&g),
            Some(NscAct::Open("/tmp/ghost_5_3.zmx".into()))
        );
        // 書いていない（Web 版）ゴースト・系そのもの・戻せない行は頼まない
        assert_eq!(
            sequential_act(&json!({"kind": "ghost", "a": 5, "b": 3})),
            None
        );
        assert_eq!(
            sequential_act(&json!({"kind": "system", "name": "system"})),
            None
        );
        assert_eq!(
            sequential_act(&json!({"kind": "none", "reason": "x"})),
            None
        );
        assert_eq!(sequential_act(&Value::Null), None);
    }
}
