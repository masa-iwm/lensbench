//! 公差の結果: 統計・逆感度（[`head`]）、評価関数の累積分布と合格率（[`merit`]）、補償子の分布（[`Comps`]。選んだ 1 つの図）、感度と相関（[`tail`]）

use lensbench_core::text::fmt_num;
use lensbench_design::tol_report::{ConfigStats, InverseInfo, StatsInfo};
use lensbench_design::tolerance::ToleranceReport;
use lensbench_gui_base::i18n::{tr, trf};
use serde::{Deserialize, Serialize};

use super::{num, texts, with_unit, Bars, Cell, Grid, Line, Look, Part, Plot};

/// 結果の図の見方
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TolView {
    /// 選んだ補償子（補償子、続いて傾きの大きさ）
    pub sel: usize,
    /// 補償子を累積分布で出すか（false はヒストグラム）
    pub cdf: bool,
    /// 評価関数の合格の線（この値以下が合格。None は引かない）
    pub pass: Option<f64>,
}

fn cell(v: Option<f64>) -> Cell {
    Cell::Text(num(v))
}

/// 分布の表の、百分位の列の見出し
fn percent_heads(s: &StatsInfo) -> impl Iterator<Item = String> + '_ {
    s.percentiles.iter().map(|x| format!("{}%", fmt_num(x.0)))
}

/// 小さい順に並んだ値 v の、n 個のうちの累積分布（値, [%]）
fn cumulative(v: &[f64], n: usize) -> Vec<Line> {
    let n = n as f64;
    let at = |(i, &x): (usize, &f64)| [x, 100.0 * (i + 1) as f64 / n];
    vec![Line {
        name: tr("Cumulative distribution").into(),
        points: v.iter().enumerate().map(at).collect(),
        dots: false,
        cumulative: true,
    }]
}

/// 合格の線を引き始める値（10 回のうち 9 回が合格する値）
pub fn first_pass(r: &ToleranceReport) -> Option<f64> {
    let i = (r.cdf.len() * 9).div_ceil(10).checked_sub(1)?;
    r.cdf.get(i).copied()
}

/// 評価関数が limit 以下の試行の割合 [%] と数。追跡できなかった試行も分母に入れる（不合格）
pub fn pass_rate(r: &ToleranceReport, limit: f64) -> (f64, usize) {
    let n = r.cdf.partition_point(|x| *x <= limit);
    (100.0 * n as f64 / r.trials.max(1) as f64, n)
}

/// 評価関数の累積分布。合格の線を引いていれば合格率も
pub fn merit(r: &ToleranceReport, v: &TolView) -> Vec<Part> {
    if r.cdf.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut at: Vec<_> = nominal_line(nominal_merit(r)).into_iter().collect();
    if let Some(limit) = v.pass {
        let (rate, n) = pass_rate(r, limit);
        let t = trf(
            "Pass rate: {} % ({} of {} trials)",
            &[&format!("{rate:.1}"), &n, &r.trials],
        );
        out.push(Part::line(t, Look::Strong));
        at.push((tr("Pass limit").into(), limit));
    }
    out.push(Part::Plot(Plot {
        id: "tol_cdf",
        height: 180.0,
        x: tr("Merit function").into(),
        y: Some(tr("Cumulative [%]").into()),
        lines: cumulative(&r.cdf, r.trials),
        at,
        ..Plot::default()
    }));
    out
}

fn nominal_merit(r: &ToleranceReport) -> Option<f64> {
    (r.nominal.as_ref().map(|e| e.merit)).filter(|x| x.is_finite())
}

fn nominal_line(x: Option<f64>) -> Option<(String, f64)> {
    x.map(|x| (tr("Nominal").into(), x))
}

/// 補償子の分布より上: 試行の数、誤り、統計の表、代理モデル・逆感度
pub fn head(r: &ToleranceReport) -> Vec<Part> {
    let mut out = vec![Part::line(
        trf(
            "{} trials ({} failed to trace), seed {}",
            &[&r.trials, &r.failed, &r.seed],
        ),
        Look::Body,
    )];
    if r.cancelled {
        out.push(Part::line(tr("Stopped (finished trials only)"), Look::Weak));
    }
    out.extend(r.errors.iter().map(|e| Part::line(e, Look::Warn)));
    let notes = r.notes.iter().flatten();
    out.extend(notes.map(|n| Part::line(lensbench_core::i18n::tr(n), Look::SmallWarn)));
    out.push(stats(r, nominal_merit(r)));
    configs(&mut out, r);
    if let Some(e) = r.rss_estimate {
        let t = trf(
            "Estimate from sensitivities (nominal + √Σ change²): {}",
            &[&fmt_num(e)],
        );
        out.push(Part::line(t, Look::Note));
    }
    if r.comp_mode != "optimize" {
        let m = if r.comp_mode == "paraxial" {
            tr("Paraxial focus")
        } else {
            tr("None")
        };
        out.push(Part::line(trf("Compensation: {}", &[&m]), Look::Note));
    }
    if let Some(s) = &r.surrogate {
        let t = trf(
            "Surrogate model: largest difference {} in {} full-trace checks",
            &[&fmt_num(s.max_err), &s.checks.len()],
        );
        out.push(Part::line(t, Look::Note));
        if let Some(t) = s.worst_term.and_then(|k| r.terms.get(k)) {
            let t = trf("The largest difference is in the term {}", &[&t.label]);
            out.push(Part::line(t, Look::Note));
        }
        if s.fell_back {
            let t = match r.cancelled {
                true => tr("The surrogate model differed by more than the allowed value, so only the trials traced fully are shown"),
                false => tr("The surrogate model differed by more than the allowed value, so every trial was traced fully"),
            };
            out.push(Part::line(t, Look::Warn));
        }
    }
    if let Some(inv) = &r.inverse {
        inverse(&mut out, inv);
    }
    out
}

/// 統計の表（評価関数と項）
fn stats(r: &ToleranceReport, nom_merit: Option<f64>) -> Part {
    let mut rows: Vec<(String, Option<f64>, &StatsInfo)> =
        vec![(tr("Merit function").into(), nom_merit, &r.merit)];
    for t in &r.terms {
        // 項の単位を名前に添える（spot は mm かアフォーカルの角度、wavefront・opd は波）
        let label = t.label.clone();
        let unit = term_unit(&label, &r.spot_unit);
        rows.push((
            if unit.is_empty() {
                label
            } else {
                format!("{label} [{unit}]")
            },
            t.nominal.filter(|x| x.is_finite()),
            &t.stats,
        ));
    }
    let mut head = texts(["", tr("Nominal"), tr("Mean"), tr("Std. dev."), tr("Max")]);
    head.extend(percent_heads(&r.merit));
    let row = |(name, nom, st): (String, Option<f64>, &StatsInfo)| {
        let mut v = vec![Cell::Text(name)];
        v.extend([nom, st.mean, st.std, st.max].map(cell));
        v.extend(st.percentiles.iter().map(|x| cell(x.1)));
        v
    };
    Part::Grid(Grid {
        id: "tol_stats",
        wide: true,
        head,
        rows: rows.into_iter().map(row).collect(),
        ..Grid::default()
    })
}

/// 状態・動きの位置ごとの評価関数の表と、位置を横軸にした図
fn configs(out: &mut Vec<Part>, r: &ToleranceReport) {
    let Some(all) = &r.worst_config else {
        return;
    };
    let along = r.along.as_ref();
    let title = match along {
        Some(a) if a.focus == "each" => trf(
            "Merit function at each position of {} (compensators adjusted at each position)",
            &[&a.motion],
        ),
        Some(a) => trf(
            "Merit function at each position of {} (compensators adjusted once)",
            &[&a.motion],
        ),
        None => tr("Merit function of each state").into(),
    };
    out.push(Part::line(title, Look::Strong));
    let mut head = texts(["", tr("Nominal"), tr("Mean"), tr("Std. dev."), tr("Max")]);
    head.extend(percent_heads(all));
    head.push(tr("Worst in [trials]").into());
    let row = |name: &str, nominal: Option<f64>, st: &StatsInfo, n: String| {
        let mut v = vec![Cell::Text(name.into())];
        v.extend([nominal, st.mean, st.std, st.max].map(cell));
        v.extend(st.percentiles.iter().map(|x| cell(x.1)));
        v.push(Cell::Text(n));
        v
    };
    let mut rows: Vec<_> = (r.configs.iter())
        .map(|c| row(&c.label, c.nominal, &c.stats, c.worst.to_string()))
        .collect();
    let worst = (r.configs.iter().filter_map(|c| c.nominal)).reduce(f64::max);
    rows.push(row(tr("Worst of them"), worst, all, String::new()));
    out.push(Part::Grid(Grid {
        id: "tol_configs",
        wide: true,
        head,
        rows,
        ..Grid::default()
    }));
    let Some(a) = along else {
        return;
    };
    let line = |name: String, y: &dyn Fn(&ConfigStats) -> Option<f64>| Line {
        name,
        points: (a.at.iter().zip(&r.configs))
            .filter_map(|(x, c)| Some([(*x)?, y(c)?]))
            .collect(),
        dots: true,
        cumulative: false,
    };
    let mut lines = vec![
        line(tr("Nominal").into(), &|c| c.nominal),
        line(tr("Mean").into(), &|c| c.stats.mean),
    ];
    if let Some(p) = all.percentiles.last().map(|x| x.0) {
        lines.push(line(format!("{}%", fmt_num(p)), &|c| {
            c.stats.percentiles.last()?.1
        }));
    }
    lines.push(line(tr("Max").into(), &|c| c.stats.max));
    let (x, unit) = match a.axis.as_str() {
        "efl" => (tr("Focal length"), "mm"),
        "pmag" => (tr("Paraxial magnification"), ""),
        "object_distance" => (tr("Object distance"), "mm"),
        _ => (tr("Position"), ""),
    };
    out.push(Part::Plot(Plot {
        id: "tol_along",
        height: 200.0,
        x: with_unit(x, unit),
        y: Some(tr("Merit function").into()),
        legend: true,
        lines,
        ..Plot::default()
    }));
}

/// 逆感度で締めた公差の表（締めた公差だけ。元の範囲 → 締めた範囲）
fn inverse(out: &mut Vec<Part>, inv: &InverseInfo) {
    let head = if inv.mode == "increment" {
        trf(
            "Inverse sensitivity: increment {} (criterion limit {}), {} tolerances tightened",
            &[
                &fmt_num(inv.value),
                &fmt_num(inv.limit),
                &inv.tightened.to_string(),
            ],
        )
    } else {
        trf(
            "Inverse sensitivity: limit {}, {} tolerances tightened",
            &[&fmt_num(inv.limit), &inv.tightened.to_string()],
        )
    };
    out.push(Part::line(head, Look::Strong));
    let side = |v0: f64, v: f64, t: bool| {
        if t {
            Cell::Text(format!("{} → {}", fmt_num(v0), fmt_num(v)))
        } else {
            Cell::Look(fmt_num(v), Look::Weak)
        }
    };
    let rows: Vec<Vec<Cell>> = (inv.tolerances.iter())
        .filter(|t| t.tightened_lo || t.tightened_hi)
        .map(|t| {
            vec![
                Cell::Text(t.label.clone()),
                side(t.lo0, t.lo, t.tightened_lo),
                side(t.hi0, t.hi, t.tightened_hi),
            ]
        })
        .collect();
    if rows.is_empty() {
        let t = tr("No tolerance reaches the criterion; the limits are unchanged");
        out.push(Part::line(t, Look::Note));
        return;
    }
    out.push(Part::Grid(Grid {
        id: "tol_inverse_grid",
        head: texts([tr("Tolerance"), tr("Min"), tr("Max")]),
        strong: true,
        rows,
        ..Grid::default()
    }));
}

/// 補償子の分布の 1 つ: 名前・公称・統計・試行の値（追跡できた試行だけ）
pub struct CompDist<'a> {
    pub name: String,
    pub nominal: Option<f64>,
    pub stats: &'a StatsInfo,
    pub values: Vec<f64>,
}

/// 補償子の分布（補償子、続いて傾きの大きさ [分]）
pub struct Comps<'a> {
    pub dists: Vec<CompDist<'a>>,
    tilts: bool,
}

impl<'a> Comps<'a> {
    pub fn of(r: &'a ToleranceReport) -> Comps<'a> {
        let vals = |v: &[Option<f64>]| -> Vec<f64> {
            (v.iter().flatten().copied())
                .filter(|x| x.is_finite())
                .collect()
        };
        let comps = r.compensators.iter().map(|c| CompDist {
            name: c.name.clone(),
            nominal: c.nominal,
            stats: &c.stats,
            values: vals(&c.values),
        });
        let tilts = r.tilt_magnitudes.iter().map(|t| CompDist {
            name: format!("{} [′]", t.name),
            nominal: t.nominal,
            stats: &t.stats,
            values: vals(&t.values),
        });
        Comps {
            dists: comps.chain(tilts).collect(),
            tilts: !r.tilt_magnitudes.is_empty(),
        }
    }

    /// 分布の表。補償子が無ければ空
    pub fn table(&self) -> Vec<Part> {
        let Some(first) = self.dists.first() else {
            return Vec::new();
        };
        let mut head = texts([
            tr("Name"),
            tr("Nominal"),
            tr("Mean"),
            tr("Std. dev."),
            tr("Min"),
            tr("Max"),
        ]);
        head.extend(percent_heads(first.stats));
        let row = |d: &CompDist| {
            let st = d.stats;
            let mut v = vec![Cell::Text(d.name.clone())];
            v.extend([d.nominal, st.mean, st.std, st.min, st.max].map(cell));
            v.extend(st.percentiles.iter().map(|x| cell(x.1)));
            v
        };
        let mut out = vec![
            Part::line(tr("Compensators"), Look::Strong),
            Part::Grid(Grid {
                id: "tol_comps",
                wide: true,
                head,
                rows: self.dists.iter().map(row).collect(),
                ..Grid::default()
            }),
        ];
        if self.tilts {
            let t = tr("\".tilt [′]\" is the magnitude √(tx² + ty²) of the tilt pair tx, ty of the same lens, group or surface (arcmin).");
            out.push(Part::line(t, Look::Note));
        }
        out
    }

    /// 図にする値があるか（無ければ、選ぶ欄も図も出さない）
    pub fn has_plot(&self) -> bool {
        self.dists.iter().any(|d| !d.values.is_empty())
    }

    /// v が選んでいる分布（結果が変わって番号が外れていれば最後の物）
    pub fn picked(&self, v: &TolView) -> usize {
        v.sel.min(self.dists.len().saturating_sub(1))
    }

    /// v が選んでいる分布の図
    pub fn plot(&self, v: &TolView) -> Option<Part> {
        let d = self.dists.get(self.picked(v))?;
        let mut p = Plot {
            id: "tol_comp_plot",
            height: 180.0,
            x: d.name.clone(),
            at: nominal_line(d.nominal).into_iter().collect(),
            ..Plot::default()
        };
        if v.cdf {
            let mut x = d.values.clone();
            x.sort_by(f64::total_cmp);
            p.y = Some(tr("Cumulative [%]").into());
            p.lines = cumulative(&x, x.len());
        } else {
            p.y = Some(tr("Trials").into());
            p.bars = Some(Bars {
                name: tr("Histogram").into(),
                bars: histogram(&d.values),
            });
        }
        Some(Part::Plot(p))
    }
}

/// ヒストグラムの区間: (下端, 幅, 数)。区間の数は √n（5〜50）
pub fn histogram(v: &[f64]) -> Vec<(f64, f64, f64)> {
    let (lo, hi) = (v.iter()).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &x| {
        (a.min(x), b.max(x))
    });
    if v.is_empty() || !lo.is_finite() {
        return Vec::new();
    }
    let nb = ((v.len() as f64).sqrt().round() as usize).clamp(5, 50);
    let w = if hi > lo {
        (hi - lo) / nb as f64
    } else {
        lo.abs().max(1e-12) * 1e-3
    };
    let mut cnt = vec![0usize; nb];
    for &x in v {
        let i = (((x - lo) / w) as usize).min(nb - 1);
        cnt[i] += 1;
    }
    (cnt.into_iter().enumerate())
        .map(|(i, c)| (lo + i as f64 * w, w, c as f64))
        .collect()
}

/// 補償子の分布より下: 感度（悪い順）と相関
pub fn tail(r: &ToleranceReport) -> Vec<Part> {
    /// 出す行の数
    const SENS: usize = 20;
    const CORR: usize = 15;
    let mut out = Vec::new();
    let sens = &r.sensitivity;
    if !sens.is_empty() {
        let rows = (sens.iter().take(SENS))
            .map(|s| {
                let mut v = vec![Cell::Text(item_name(&s.label))];
                v.extend([Some(s.lo), Some(s.hi), s.change_lo, s.change_hi].map(cell));
                v
            })
            .collect();
        let mut parts = vec![Part::Grid(Grid {
            id: "tol_sens_g",
            head: texts([
                tr("Tolerance"),
                tr("Min"),
                tr("Max"),
                tr("Change (min)"),
                tr("Change (max)"),
            ]),
            rows,
            ..Grid::default()
        })];
        if sens.len() > SENS {
            let t = trf("{} more items", &[&(sens.len() - SENS)]);
            parts.push(Part::line(t, Look::Note));
        }
        out.push(Part::Fold {
            id: "tol_sens".into(),
            title: tr("Largest contributors (sensitivity, worst first)").into(),
            strong: true,
            open: true,
            parts,
        });
    }
    let corr = &r.correlation;
    if corr.iter().any(|c| c.r.is_some()) {
        let rows = (corr.iter().take(CORR))
            .map(|c| vec![Cell::Text(item_name(&c.label)), cell(c.r), cell(c.r_abs)])
            .collect();
        out.push(Part::Fold {
            id: "tol_corr".into(),
            title: tr("Correlation with trials").into(),
            strong: true,
            open: false,
            parts: vec![Part::Grid(Grid {
                id: "tol_corr_g",
                head: texts([
                    tr("Tolerance"),
                    tr("Correlation with deviation"),
                    tr("Correlation with |deviation|"),
                ]),
                rows,
                ..Grid::default()
            })],
        });
    }
    out
}

/// 公差の項目名（「L1 decenter x」など英語が元）を表示の言語で
fn item_name(label: &str) -> String {
    lensbench_core::i18n::tr_item(label)
}

/// 公差の項の名前（"spot #1"・"wavefront #2 (config 1)" など）から値の単位。spot_unit は結果の、スポットの大きさの単位
pub fn term_unit<'a>(label: &str, spot_unit: &'a str) -> &'a str {
    // ray は量（x・y の mm か l・m・n の方向余弦）で単位が違い、名前からは決まらないので添えない
    match label.split([' ', '#']).next().unwrap_or_default() {
        "spot" | "centroid" => spot_unit,
        "wavefront" | "opd" | "zernike" => tr("waves"),
        _ => "",
    }
}
