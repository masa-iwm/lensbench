//! 最適化の結果: 評価関数の履歴、変数と項の前と後、大域の探索・Hammer・非球面の面の探索・ガラスの置き換え

use lensbench_core::text::fmt_num;
use lensbench_design::views::{AsphereView, OptimizeView, SolutionView, TermValue};
use lensbench_docedit::runs::by_number;
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::Value;

use super::{texts, Cell, Grid, Line, Look, Part, Plot};
use crate::run_apply::opt::problem_states;
use crate::run_set::opt::sheets::fmt_g;
use crate::run_set::opt::{term_json, OptSet};

/// 項の表の値の列: 結果 r を出した設定 params の項と同じ行なら、結果の（後の）値と寄与
pub fn term_vals(p: &OptSet, run: Option<(&OptimizeView, &Value)>) -> Vec<Option<(f64, f64)>> {
    let Some((r, params)) = run else {
        return vec![None; p.terms.len()];
    };
    let extra: Vec<&TermValue> = r.terms.iter().filter(|t| !t.default).collect();
    // 結果の項はコメントの行を飛ばした順
    let mut k = 0;
    p.terms
        .iter()
        .enumerate()
        .map(|(i, t)| {
            if t.ty == "comment" {
                return None;
            }
            k += 1;
            (term_json(t).ok().as_ref() == params["terms"].get(i))
                .then(|| extra.get(k - 1).map(|v| (v.value, v.contrib)))
                .flatten()
        })
        .collect()
}

/// 並べた状態 states の中の番号 c（1 始まり）の状態の名前の並び（.zmx のコンフィグは「State 2」）
fn state_list(states: &[String], c: &[usize]) -> String {
    let one = |k: &usize| match k.checked_sub(1).and_then(|i| states.get(i)) {
        Some(n) if n.parse::<usize>().is_err() => n.clone(),
        n => trf("State {}", &[n.unwrap_or(&k.to_string())]),
    };
    let list: Vec<String> = c.iter().map(one).collect();
    list.join(", ")
}

/// 結果 r の変数の、画面に出す名前。一部の状態だけに効く変数には、回した設定 params の状態の名前を付ける（`G2.shift (mid)`）
pub fn var_labels(r: &OptimizeView, params: &Value) -> Vec<String> {
    let states = problem_states(params);
    (r.names.iter().enumerate())
        .map(|(i, n)| match r.configs.get(i) {
            Some(Some(c)) => {
                format!("{n} ({})", state_list(&states, c))
            }
            _ => n.clone(),
        })
        .collect()
}

/// 評価関数の履歴（反復ごと）の図。(scale, unit) は評価関数の単位（無ければ空）
pub fn history(h: &[f64], (scale, unit): (f64, &str)) -> Part {
    let points = (h.iter().enumerate())
        .filter(|(_, v)| **v > 0.0)
        .map(|(i, v)| [i as f64, (v * scale).log10()])
        .collect();
    Part::Plot(Plot {
        id: "opt_history",
        height: 140.0,
        // 縦軸の名前は図の上に書く（縦書きの名前は図の高さより長く、上の行に重なる）
        title: Some(match unit {
            "" => tr("Merit (log scale)").into(),
            u => trf("Merit [{}] (log scale)", &[&u]),
        }),
        log: true,
        x: tr("Iteration").into(),
        lines: vec![Line {
            points,
            ..Line::default()
        }],
        ..Plot::default()
    })
}

fn stop_label(s: &str) -> &'static str {
    match s {
        "converged" => tr("Converged"),
        "small_step" => tr("Variables barely move"),
        "no_progress" => tr("No further decrease (local minimum)"),
        "max_iter" => tr("Max iterations"),
        "cancelled" => tr("Stopped"),
        _ => "",
    }
}

/// 結果 r の中身。params は回した設定、(scale, unit) は評価関数の単位（項の単位が混ざると単位なし）
pub fn parts(r: &OptimizeView, params: &Value, (scale, unit): (f64, &str)) -> Vec<Part> {
    let v = |x: f64| {
        if unit.is_empty() {
            fmt_g(x)
        } else {
            format!("{} {unit}", fmt_g(x * scale))
        }
    };
    // 「評価」: 変数を動かしていないので、前と後・反復・変数は無い
    let still = r.stop == "no_vars";
    let head = if still {
        trf("Merit {}", &[&v(r.merit)])
    } else {
        trf(
            "Merit {} → {} ({} iterations, {})",
            &[
                &v(r.merit0),
                &v(r.merit),
                &r.iterations,
                &stop_label(&r.stop),
            ],
        )
    };
    let mut out = vec![Part::Line {
        text: head,
        look: Look::Body,
        tip: unit.is_empty().then(|| {
            tr("The merit is √(Σ weight × residual² / Σ weight). Its terms have different units, so it has none").into()
        }),
    }];
    let notes = r.notes.iter();
    out.extend(notes.map(|n| Part::line(lensbench_core::i18n::tr(n), Look::SmallWarn)));
    if !still && !r.history.is_empty() {
        let h: Vec<f64> = (r.history.iter().copied())
            .filter(|x| x.is_finite())
            .collect();
        out.push(history(&h, (scale, unit)));
    }
    let at = |v: &[f64], i: usize| Cell::Num(fmt_num(v.get(i).copied().unwrap_or(f64::NAN)));
    // 並べた状態の群の移動・間隔は、開いている状態によらずそれぞれの状態に入る
    let listed = (problem_states(params).iter()).any(|n| n.parse::<usize>().is_err());
    let per_state = |n: &str| {
        let gap = n.ends_with(".t") && !n.contains(':') && !by_number(n);
        listed && (gap || n.ends_with(".shift"))
    };
    let labels = var_labels(r, params);
    let var = |(i, n): (usize, &String)| {
        // 要素の物は、範囲・要素の欄と同じ、光の進む向きで書いた値（面の番号の物は面の表の値）
        let (x0, x) = if by_number(n) {
            (&r.x0, &r.x)
        } else {
            (&r.own0, &r.own)
        };
        let mut row = vec![Cell::Text(labels[i].clone()), at(x0, i), at(x, i)];
        if r.applicable.get(i) == Some(&false) && !per_state(n) {
            let t = tr("Does not apply to the open system's state");
            row.push(Cell::Look(t.into(), Look::Note));
        }
        row
    };
    if !still {
        out.push(Part::Grid(Grid {
            id: "opt_res_vars",
            head: texts([tr("Variables"), tr("Before"), tr("After")]),
            rows: r.names.iter().enumerate().map(var).collect(),
            ..Grid::default()
        }));
    }
    search(&mut out, r, &problem_states(params), &v);
    let extra: Vec<&TermValue> = r.terms.iter().filter(|t| !t.default).collect();
    if !extra.is_empty() {
        let row = |(i, t): (usize, &&TermValue)| {
            let ty = params["terms"][i]["type"].as_str().unwrap_or("");
            vec![
                Cell::Text(format!("{} {ty}", i + 1)),
                Cell::Num(fmt_g(t.value0)),
                Cell::Num(fmt_g(t.value)),
            ]
        };
        out.push(Part::Grid(Grid {
            id: "opt_res_terms",
            head: texts([tr("Term"), tr("Before"), tr("After")]),
            rows: extra.iter().enumerate().map(row).collect(),
            ..Grid::default()
        }));
    }
    out
}

/// 大域の探索・非球面の面の探索・Hammer（残した解）と、ガラスの置き換え（置き換えの表）。v は評価関数の値の書き方
fn search(out: &mut Vec<Part>, r: &OptimizeView, states: &[String], v: &dyn Fn(f64) -> String) {
    // 残した解の表。start は始点（試し）の列の見出し
    let solutions = |id: &'static str, start: &str, s: &[SolutionView]| {
        let row = |(i, s): (usize, &SolutionView)| {
            vec![
                Cell::Text(format!("{}", i + 1)),
                Cell::Num(s.start.to_string()),
                Cell::Num(v(s.merit)),
            ]
        };
        Part::Grid(Grid {
            id,
            head: texts([tr("Solution"), start, tr("Merit function")]),
            rows: s.iter().enumerate().map(row).collect(),
            ..Grid::default()
        })
    };
    if let Some(g) = &r.global_search {
        out.push(Part::line(
            trf(
                "Global search: {} start points ({} could not be traced), best from start {}",
                &[&g.ran, &g.failed, &g.best_start],
            ),
            Look::Body,
        ));
        if g.skipped > 0 {
            let t = trf("{} start points were not run (stopped)", &[&g.skipped]);
            out.push(Part::line(t, Look::Note));
        }
        out.push(solutions("opt_res_global", tr("Start point"), &g.solutions));
    }
    if let Some(a) = &r.best_asphere {
        asphere(out, a, v);
    }
    if let Some(h) = &r.hammer {
        out.push(Part::line(
            trf(
                "Hammer: {} rounds, {} trials ({} could not be traced), best from trial {}",
                &[&h.rounds, &h.tried, &h.failed, &h.best_trial],
            ),
            Look::Body,
        ));
        let why = match h.end.as_str() {
            "time" => tr("Stopped at the time limit"),
            "cancelled" => tr("Stopped"),
            _ => tr("Stopped at the round limit"),
        };
        out.push(Part::line(
            trf(
                "{} after {} s; moved {} times, went back to the best {} times",
                &[&why, &format!("{:.1}", h.elapsed), &h.accepted, &h.restarts],
            ),
            Look::Note,
        ));
        out.push(solutions("opt_res_hammer", tr("Trial"), &h.solutions));
    }
    let Some(g) = &r.glass else {
        return;
    };
    out.push(Part::line(
        trf(
            "Glass substitution: merit {} → {} ({} candidates tried)",
            &[&v(g.merit_before), &v(r.merit), &g.tried],
        ),
        Look::Body,
    ));
    if g.changes.is_empty() {
        let t = tr("No glass was changed (none improved the merit)");
        out.push(Part::line(t, Look::Note));
        return;
    }
    let rows = (g.changes.iter())
        .map(|c| {
            let surface = match &c.configs {
                Some(k) => format!("{} ({})", c.surface, state_list(states, k)),
                None => c.surface.to_string(),
            };
            vec![
                Cell::Text(surface),
                Cell::Num(c.from.clone()),
                Cell::Num(c.to.clone()),
                Cell::Num(format!("{:.5}", c.nd)),
                Cell::Num(format!("{:.2}", c.vd)),
                Cell::Num(v(c.merit)),
            ]
        })
        .collect();
    out.push(Part::Grid(Grid {
        id: "opt_res_glass",
        head: texts([
            tr("Surface"),
            tr("Before"),
            tr("After"),
            "nd",
            "vd",
            tr("Merit function"),
        ]),
        rows,
        ..Grid::default()
    }));
}

/// どの面を非球面にするかの探索の結果: 面ごとの最良（良い順）
fn asphere(out: &mut Vec<Part>, a: &AsphereView, v: &dyn Fn(f64) -> String) {
    let head = trf("Best asphere: spherical merit {}", &[&v(a.base_merit)]);
    out.push(Part::line(head, Look::Body));
    let mut seen: Vec<usize> = Vec::new();
    let mut rows = Vec::new();
    for t in a.tries.iter().filter(|t| t.merit.is_finite()) {
        if seen.contains(&t.surface) {
            continue;
        }
        seen.push(t.surface);
        let names: Vec<&str> = (t.added.iter())
            .map(|(n, _)| n.rsplit('.').next().unwrap_or(n))
            .collect();
        rows.push(vec![
            Cell::Num(t.surface.to_string()),
            Cell::Num(names.join(" ")),
            Cell::Num(v(t.merit)),
            Cell::Num(format!("{:+.1} %", 100.0 * (t.merit / a.base_merit - 1.0))),
        ]);
    }
    out.push(Part::Grid(Grid {
        id: "opt_res_asphere",
        head: texts([
            tr("Surface"),
            tr("Added variables"),
            tr("Merit function"),
            tr("Merit change"),
        ]),
        rows,
        ..Grid::default()
    }));
}
