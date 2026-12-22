//! 最適化のパネルの大域の探索とガラスの置き換え: 設定の欄、設定の JSON、結果の表、システムに当てる材料

use egui::{RichText, Ui};
use serde_json::Value;

use super::OptPanel;
use lensbench_engine::session::views::OptimizeView;
use lensbench_gui_base::i18n::{tr, trf};

pub(super) fn search_ui(ui: &mut Ui, p: &mut OptPanel) {
    p.fields_ui(ui, "starts", &["starts"]);
    if p.starts() >= 2 || p.on("hammer") {
        p.fields_ui(ui, "global", &["seed", "keep", "spread"]);
    }
    p.fields_ui(ui, "hammer", &["hammer"]);
    if p.on("hammer") {
        ui.indent("opt_hammer", |ui| {
            p.fields_ui(
                ui,
                "hammer.",
                &["hammer.rounds", "hammer.seconds", "hammer.batch"],
            );
        });
    }
    p.fields_ui(ui, "asph", &["best_asphere"]);
    if p.on("best_asphere") {
        ui.indent("opt_asph", |ui| {
            p.fields_ui(
                ui,
                "asph.",
                &[
                    "best_asphere.surfaces",
                    "best_asphere.terms",
                    "best_asphere.conic",
                ],
            );
        });
    }
    p.fields_ui(ui, "glass", &["glass"]);
    if p.on("glass") {
        ui.indent("opt_glass", |ui| {
            p.fields_ui(
                ui,
                "glass.",
                &[
                    "glass.surfaces",
                    "glass.catalogs",
                    "glass.candidates",
                    "glass.passes",
                    "glass.max_cost",
                    "glass.max_cr",
                    "glass.max_fr",
                    "glass.max_sr",
                    "glass.max_ar",
                    "glass.max_pr",
                    "glass.exclude_incomplete",
                    "glass.status",
                    "glass.exclude",
                    "glass.nd_step",
                    "glass.vd_step",
                    "glass.dpgf_step",
                ],
            );
        });
    }
}

/// 結果の大域の探索・Hammer（残した解）とガラスの置き換え（置き換えの表）。v は評価関数の値の書き方
pub(super) fn result_ui(
    ui: &mut Ui,
    r: &OptimizeView,
    v: &dyn Fn(f64) -> String,
    weak: egui::Color32,
) {
    if let Some(g) = &r.global_search {
        ui.label(trf(
            "Global search: {} start points ({} could not be traced), best from start {}",
            &[&g.ran, &g.failed, &g.best_start],
        ));
        if g.skipped > 0 {
            ui.label(
                RichText::new(trf("{} start points were not run (stopped)", &[&g.skipped]))
                    .small()
                    .color(weak),
            );
        }
        egui::Grid::new("opt_res_global")
            .striped(true)
            .show(ui, |ui| {
                ui.label(RichText::new(tr("Solution")).small().color(weak));
                ui.label(RichText::new(tr("Start point")).small().color(weak));
                ui.label(RichText::new(tr("Merit function")).small().color(weak));
                ui.end_row();
                for (i, s) in g.solutions.iter().enumerate() {
                    ui.label(format!("{}", i + 1));
                    ui.monospace(format!("{}", s.start));
                    ui.monospace(v(s.merit));
                    ui.end_row();
                }
            });
    }
    if let Some(a) = &r.best_asphere {
        asphere_ui(ui, a, v, weak);
    }
    if let Some(h) = &r.hammer {
        ui.label(trf(
            "Hammer: {} rounds, {} trials ({} could not be traced), best from trial {}",
            &[&h.rounds, &h.tried, &h.failed, &h.best_trial],
        ));
        let why = match h.end.as_str() {
            "time" => tr("Stopped at the time limit"),
            "cancelled" => tr("Stopped"),
            _ => tr("Stopped at the round limit"),
        };
        ui.label(
            RichText::new(trf(
                "{} after {} s; moved {} times, went back to the best {} times",
                &[&why, &format!("{:.1}", h.elapsed), &h.accepted, &h.restarts],
            ))
            .small()
            .color(weak),
        );
        egui::Grid::new("opt_res_hammer")
            .striped(true)
            .show(ui, |ui| {
                ui.label(RichText::new(tr("Solution")).small().color(weak));
                ui.label(RichText::new(tr("Trial")).small().color(weak));
                ui.label(RichText::new(tr("Merit function")).small().color(weak));
                ui.end_row();
                for (i, s) in h.solutions.iter().enumerate() {
                    ui.label(format!("{}", i + 1));
                    ui.monospace(format!("{}", s.start));
                    ui.monospace(v(s.merit));
                    ui.end_row();
                }
            });
    }
    if let Some(g) = &r.glass {
        ui.label(trf(
            "Glass substitution: merit {} → {} ({} candidates tried)",
            &[&v(g.merit_before), &v(r.merit), &g.tried],
        ));
        if g.changes.is_empty() {
            ui.label(
                RichText::new(tr("No glass was changed (none improved the merit)"))
                    .small()
                    .color(weak),
            );
        } else {
            egui::Grid::new("opt_res_glass")
                .striped(true)
                .show(ui, |ui| {
                    for h in [
                        tr("Surface"),
                        tr("Before"),
                        tr("After"),
                        "nd",
                        "vd",
                        tr("Merit function"),
                    ] {
                        ui.label(RichText::new(h).small().color(weak));
                    }
                    ui.end_row();
                    for c in &g.changes {
                        match &c.configs {
                            Some(k) => ui.label(trf(
                                "{} (configurations {})",
                                &[
                                    &c.surface,
                                    &k.iter()
                                        .map(|x| x.to_string())
                                        .collect::<Vec<_>>()
                                        .join(", "),
                                ],
                            )),
                            None => ui.label(format!("{}", c.surface)),
                        };
                        ui.monospace(&c.from);
                        ui.monospace(&c.to);
                        ui.monospace(format!("{:.5}", c.nd));
                        ui.monospace(format!("{:.2}", c.vd));
                        ui.monospace(v(c.merit));
                        ui.end_row();
                    }
                });
        }
    }
}

/// ガラスの置き換えで変わった 1 つの面の、問題の構成ごとの材料
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GlassApply {
    pub surface: usize,
    /// 問題の構成 i（0 から）の (置き換える前, 最後) の材料。その構成を置き換えなかったら None
    pub per: Vec<Option<(String, String)>>,
}

/// 結果のガラスの置き換えで変わった面の、問題の構成（n 個、0 は 1 個とみなす）ごとの材料。置き換えた順
pub(crate) fn result_glass_configs(r: &OptimizeView, n: usize) -> Vec<GlassApply> {
    let Some(g) = &r.glass else {
        return Vec::new();
    };
    let n = n.max(1);
    // 構成 i（0 から）に効く置き換え
    let hits = |c: &lensbench_engine::session::views::GlassChangeView, i: usize| {
        c.configs.as_ref().is_none_or(|k| k.contains(&(i + 1)))
    };
    let mut out: Vec<GlassApply> = Vec::new();
    for c in &g.changes {
        if out.iter().any(|a| a.surface == c.surface) {
            continue;
        }
        let j = c.surface;
        let per = (0..n)
            .map(|i| {
                let first = g.changes.iter().find(|c| c.surface == j && hits(c, i))?;
                let last = g
                    .config_materials
                    .iter()
                    .find(|(k, _)| *k == j)
                    .and_then(|(_, v)| v.get(i))
                    .or_else(|| g.materials.iter().find(|(k, _)| *k == j).map(|x| &x.1))
                    .unwrap_or(&first.to);
                Some((first.from.clone(), last.clone()))
            })
            .collect();
        out.push(GlassApply { surface: j, per });
    }
    out
}

/// ガラスの置き換えを当てる前の材料（元に戻す）。状態の上書きを先に、面の材料を後に当てた順
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum GlassUndo {
    /// 系の面 j の材料（要素の面の材料）
    Base(usize, String),
    /// 要素 id の面 face（座標ブレークを除いた番号）の状態 state の材料の上書き。None は上書きが無かった
    State {
        id: String,
        face: usize,
        state: String,
        old: Option<Value>,
    },
}

/// ガラスの置き換えで 0 にした、変数でない dn・disp の値 (名前, 値)。before なら置き換える前の値、でなければ 0
pub(crate) fn result_resets(r: &OptimizeView, before: bool) -> Vec<(String, f64)> {
    r.glass
        .iter()
        .flat_map(|g| &g.reset)
        .map(|(n, x)| (n.clone(), if before { *x } else { 0.0 }))
        .collect()
}

/// 要素の 1 つの面への、ガラスの置き換えの書き方（[`plan_glass`]）
#[derive(Debug, Default, PartialEq)]
pub(crate) struct GlassPlan {
    /// 要素の面の材料（基本の系）の (前, 後)。None は面の材料を変えない
    pub base: Option<(String, String)>,
    /// 状態の材料の上書き (状態, 材料)
    pub writes: Vec<(String, String)>,
    /// 基本の系にも書く設定なのに、状態の上書きだけにした（面の材料に従う状態の前のガラスが分からない）
    pub base_kept: bool,
}

/// 状態のある組合せの要素の面への置き換えの書き方。users は面の材料に従う（その面の材料の上書きの無い）状態と
/// その .zmx の構成の番号（状態の並びの順）、hits は置き換えた状態の (状態, 前, 後)、base_cfg は基本の系の構成の番号。
/// states_only なら置き換えた状態の上書きだけを書く。そうでなければ基本の系も置き換える: 面の材料を基本の構成の
/// 状態（面の材料に従う最初のもの）の新しいガラスにし、ほかの状態は上書きで今の（置き換えたならその）ガラスのままにする
pub(crate) fn plan_glass(
    users: &[(String, usize)],
    hits: &[(String, String, String)],
    base_cfg: usize,
    states_only: bool,
) -> GlassPlan {
    let hit = |n: &str| hits.iter().find(|h| h.0 == n);
    let only_own = |base_kept| GlassPlan {
        base: None,
        writes: hits.iter().map(|h| (h.0.clone(), h.2.clone())).collect(),
        base_kept,
    };
    if states_only {
        return only_own(false);
    }
    // 基本の構成で面の材料に従う状態（無ければ、どの状態も上書きを持つので面の材料は変えない）。置き換えて
    // いなければ基本の系もそのまま
    let Some(b) = users.iter().find(|u| u.1 == base_cfg) else {
        return only_own(false);
    };
    let Some((_, from, to)) = hit(&b.0) else {
        return only_own(false);
    };
    let mut writes = Vec::new();
    for (n, cfg) in users {
        let m = match hit(n) {
            Some(h) => h.2.clone(),
            // 置き換えなかった状態は前のガラスで上書き（同じ構成の、置き換えた状態の前のガラス）
            None => match users
                .iter()
                .find(|u| u.1 == *cfg && hit(&u.0).is_some())
                .and_then(|u| hit(&u.0))
            {
                Some(h) => h.1.clone(),
                None => return only_own(true),
            },
        };
        if m != *to {
            writes.push((n.clone(), m));
        }
    }
    // 面の材料の上書きを持つ状態は、置き換えたらその上書きを
    for (n, _, m) in hits {
        if !users.iter().any(|u| u.0 == *n) {
            writes.push((n.clone(), m.clone()));
        }
    }
    GlassPlan {
        base: Some((from.clone(), to.clone())),
        writes,
        base_kept: false,
    }
}

/// 結果の「システムに反映」「反映を元に戻す」と、ガラスの置き換えを状態だけに書くかのチェック
pub(super) fn apply_ui(
    ui: &mut Ui,
    p: &mut OptPanel,
    r: &OptimizeView,
    acts: &mut Vec<super::Action>,
) {
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(tr("Apply to system"))
            .on_hover_text(tr(
                "Apply the optimized values to the open system (combination)",
            ))
            .clicked()
        {
            acts.push(super::Action::Apply);
        }
        if ui
            .add_enabled(
                p.undo.is_some() || p.undo_glass.is_some(),
                egui::Button::new(tr("Undo apply")),
            )
            .clicked()
        {
            acts.push(super::Action::Undo);
        }
        // ガラスを置き換えたときだけ（状態の無い組合せでは効かない）
        if r.glass.as_ref().is_some_and(|g| !g.changes.is_empty()) {
            ui.checkbox(&mut p.glass_states_only, tr("Glass only in the states"))
                .on_hover_text(tr("Writes the substituted glass only as overrides of the states, leaving the base system (no state open) as it is. Unchecked, the base system takes the new glass of the state for the base configuration"));
        }
    });
}

/// どの面を非球面にするかの探索の結果: 面ごとの最良（良い順）
fn asphere_ui(
    ui: &mut Ui,
    a: &lensbench_engine::session::views::AsphereView,
    v: &dyn Fn(f64) -> String,
    weak: egui::Color32,
) {
    ui.label(trf("Best asphere: spherical merit {}", &[&v(a.base_merit)]));
    let mut seen: Vec<usize> = Vec::new();
    egui::Grid::new("opt_res_asphere")
        .striped(true)
        .show(ui, |ui| {
            for h in [
                tr("Surface"),
                tr("Added variables"),
                tr("Merit function"),
                tr("Merit change"),
            ] {
                ui.label(RichText::new(h).small().color(weak));
            }
            ui.end_row();
            for t in &a.tries {
                if !t.merit.is_finite() || seen.contains(&t.surface) {
                    continue;
                }
                seen.push(t.surface);
                ui.monospace(format!("{}", t.surface));
                let names: Vec<&str> = t
                    .added
                    .iter()
                    .map(|(n, _)| n.rsplit('.').next().unwrap_or(n))
                    .collect();
                ui.monospace(names.join(" "));
                ui.monospace(v(t.merit));
                ui.monospace(format!("{:+.1} %", 100.0 * (t.merit / a.base_merit - 1.0)));
                ui.end_row();
            }
        });
}
