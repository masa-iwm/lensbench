//! 差し替え探索の結果: 候補だけ数えたときは玉ごとの候補、回したときは良い順の表

use lensbench_core::text::fmt_num;
use lensbench_design::swap::{SwapCand, SwapPart, SwapReply};
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::Value;

use super::{Cell, Grid, Look, Part};

fn lens_text(vendor: &str, part: &str, reversed: bool) -> String {
    format!("{vendor} {part}{}", if reversed { " ↺" } else { "" })
}

/// 玉（2 枚組なら「前 + 後」）
fn pair_text(vendor: &str, part: &str, reversed: bool, second: Option<&SwapPart>) -> String {
    let a = lens_text(vendor, part, reversed);
    match second {
        Some(b) => format!("{a} + {}", lens_text(&b.vendor, &b.part, b.reversed)),
        None => a,
    }
}

fn cand_text(l: &SwapCand) -> String {
    pair_text(&l.vendor, &l.part, l.reversed, l.second.as_ref())
}

/// 結果 r の中身。params は回した設定、used は組合せに入れた行。表の [`Cell::Use`] は、その行の組を組合せに入れる
pub fn parts(r: &SwapReply, params: &Value, used: Option<usize>) -> Vec<Part> {
    let Some(rows) = &r.results else {
        return counted(r, params);
    };
    let head = trf(
        "{} sets ({} evaluated, {} failed, {} s){}",
        &[
            &r.count,
            &r.done.unwrap_or(0),
            &r.failed.unwrap_or(0),
            &fmt_num((r.seconds.unwrap_or(0.0) * 10.0).round() / 10.0),
            &if r.cancelled == Some(true) {
                tr(", stopped")
            } else {
                ""
            },
        ],
    );
    // 焦点距離の目標があれば、評価関数と像だけの値が違う
    let with_efl = (rows.iter().filter_map(|x| x.fit.as_ref()))
        .any(|f| f.image_merit.is_some() && f.image_merit != f.merit);
    let vars = rows.iter().find_map(|x| x.fit.as_ref().map(|f| &f.vars));
    let nvars = vars.map_or(0, Vec::len);
    let mut hs = vec![tr("Rank").to_string(), String::new()];
    hs.push(tr("Lens").into());
    hs.push(tr("Merit function").into());
    if with_efl {
        hs.push(tr("Image merit").into());
    }
    hs.push("EFL".into());
    hs.push(tr("Total track").into());
    hs.extend(vars.into_iter().flatten().map(|x| x.name.clone()));
    let row = |(i, x): (usize, &_)| {
        let x: &lensbench_design::swap::SwapResult = x;
        let mark = if used == Some(i) { " ✔" } else { "" };
        let ls: Vec<String> = (x.lenses.iter())
            .map(|l| pair_text(&l.vendor, &l.part, l.reversed, l.second.as_ref()))
            .collect();
        let mut out = vec![
            Cell::Text(format!("{}{mark}", i + 1)),
            Cell::Use(x.error.is_none()),
            Cell::Text(ls.join(" / ")),
        ];
        let fit = match (&x.error, &x.fit) {
            (None, Some(f)) => f,
            (e, _) => {
                let e = e.as_deref().unwrap_or("");
                out.push(Cell::Look(e.into(), Look::Note));
                return out;
            }
        };
        let nan = |v: Option<f64>| v.unwrap_or(f64::NAN);
        let short = |v: Option<f64>| Cell::Num(format!("{:.4}", nan(v)));
        out.push(Cell::Num(format!("{:.4e}", nan(fit.merit))));
        if with_efl {
            out.push(Cell::Num(format!("{:.4e}", nan(fit.image_merit))));
        }
        out.push(short(fit.efl));
        out.push(short(fit.total_track));
        out.extend((0..nvars).map(|k| short(fit.vars.get(k).and_then(|v| v.x))));
        out
    };
    vec![
        Part::line(head, Look::Body),
        Part::Grid(Grid {
            id: "swap_res",
            wide: true,
            head: hs,
            rows: rows.iter().enumerate().map(row).collect(),
            ..Grid::default()
        }),
    ]
}

/// 数えただけの結果: 組の数と、玉ごとの候補
fn counted(r: &SwapReply, params: &Value) -> Vec<Part> {
    let per: Vec<String> = r.slots.iter().map(|s| s.len().to_string()).collect();
    let head = trf(
        "{} sets (candidates per lens {})",
        &[&r.count, &per.join(" × ")],
    );
    let slot = |(k, s): (usize, &Vec<SwapCand>)| {
        let names: Vec<String> = s.iter().map(cand_text).collect();
        let b = params["slots"][k]["block"].as_str().unwrap_or("");
        Part::Fold {
            id: format!("swap_cands{k}"),
            title: format!("{b}: {}", names.len()),
            strong: false,
            open: false,
            parts: vec![Part::line(names.join(tr(", ")), Look::Small)],
        }
    };
    let mut out = vec![Part::line(head, Look::Body)];
    out.extend(r.slots.iter().enumerate().map(slot));
    out
}
