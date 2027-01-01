//! 非順次の追跡（`nsc`）の図: エネルギーの収支の行、検出器ごとの照度の図（線形・対数、経路ごとの寄与）、
//! 経路ごとのパワーの表と、レイアウト図に重ねる枝の折れ線（[`StrayLines`]）

use egui::{RichText, Ui};
use serde_json::Value;
use std::sync::Arc;

use crate::figures::{heatmap, memo, weak, Cmap, FigState, Grid};
use lensbench_core::text::fmt_sig;
use lensbench_draw::stray::{StrayLines, DECADES};
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_gui_model::nsc;
pub(crate) use lensbench_gui_model::nsc::{NscAct, NscFig};

/// 照度の図（線形か対数）
fn irradiance_map(ui: &mut Ui, salt: (u64, usize, usize), g: &Grid, log: bool, h: f32) {
    if log {
        let (lg, lo, hi) = g.log10(DECADES);
        heatmap(
            ui,
            salt.0,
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
            salt.0,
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
    ui.label(weak(ui, nsc::budget_line(v)));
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
        let Some(d) = nsc::detector_of(v, row) else {
            return false;
        };
        ui.label(nsc::path_line(*path, row));
        let k = *path;
        let g = memo(ui, id, ("nsc-path-grid", id, k), gen, || {
            nsc::path_grid(d, row)
        });
        if let Some(g) = &*g {
            irradiance_map(ui, (id, k, 1), g, st.log, h);
        }
    } else {
        let grids = memo(ui, id, ("nsc-grid", id), gen, || {
            dets.iter().map(nsc::nsc_grid).collect::<Vec<_>>()
        });
        for (k, (d, g)) in dets.iter().zip(grids.iter()).enumerate() {
            ui.label(nsc::detector_line(d));
            if let Some(g) = g {
                irradiance_map(ui, (id, k, 0), g, st.log, h);
            }
        }
    }
    if rows.is_empty() {
        return true;
    }
    ui.label(nsc::paths_line(v));
    ui.label(weak(
        ui,
        tr("Click a row to see the irradiance of that path only"),
    ));
    let seq = rows.iter().any(|r| !r["sequential"].is_null());
    let area = egui::ScrollArea::horizontal().id_salt(("nsc-paths", id));
    lensbench_gui_kit::widgets::scrolled(ui, area, |ui| {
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
                    let mark = RichText::new(r["rank"].to_string())
                        .color(lensbench_gui_kit::draw::color(nsc::path_color(k)));
                    let tip = tr("Show this path only (click again for all)");
                    let mut hit = ui
                        .selectable_label(*path == k, mark)
                        .on_hover_text(tip)
                        .clicked();
                    // 行のどこを押しても選べる
                    let mut cell = |ui: &mut Ui, t: String| {
                        let t = match *path == k {
                            true => RichText::new(t).strong(),
                            false => RichText::new(t),
                        };
                        let l = egui::Label::new(t)
                            .selectable(false)
                            .sense(egui::Sense::click());
                        hit |= ui.add(l).on_hover_text(tip).clicked();
                    };
                    let word = |k: &str| r[k].as_str().unwrap_or_default().to_string();
                    cell(ui, word("detector"));
                    cell(ui, r["reflections"].to_string());
                    cell(ui, n(&r["power_w"]));
                    cell(ui, n(&r["fraction"]));
                    cell(ui, r["rays"].to_string());
                    if seq {
                        if let Some(a) = sequential_cell(ui, &r["sequential"]) {
                            request(ui.ctx(), a);
                        }
                    }
                    cell(ui, word("events"));
                    ui.end_row();
                    if hit {
                        *path = if *path == k { 0 } else { k };
                    }
                }
            });
    });
    true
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

/// 経路の表の「順次」の欄（[`nsc::sequential`]）
fn sequential_cell(ui: &mut Ui, q: &Value) -> Option<NscAct> {
    let c = nsc::sequential(q);
    let r = match c.button {
        true => ui.add_enabled(c.act.is_some(), egui::Button::new(c.text).small()),
        false => ui.label(c.text),
    };
    let clicked = r.clicked();
    if !c.tip.is_empty() {
        r.on_hover_text(c.tip);
    }
    c.act.filter(|_| clicked)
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
        result(*id).map(|v| Arc::new(StrayLines::from_result(v, st.refl, *path, &nsc::path_color)))
    });
    ctx.data_mut(|d| d.insert_temp(stray_id(), (key, lines)));
}
