//! 実行の設定の変更を、利用者の言葉の「何が: どの値 → どの値」に直す（履歴の段の題とホバーの文）

use std::collections::BTreeMap;

use lensbench_gui_base::argform::{value_text, ArgSpec};
use lensbench_gui_base::i18n::{tr, trf};
use serde_json::{Map, Value};

use crate::run_set::desc::Desc;
use crate::run_set::tol::catalog::FIELDS as TOL_FIELDS;

/// 設定 `a` から `b` への変更（どちらも設定の型の serde の形）。`desc` は欄の値 `set` の記述
pub(super) fn lines(desc: Option<&Desc>, a: &Value, b: &Value) -> Vec<String> {
    let (Some(a), Some(b)) = (a.as_object(), b.as_object()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (k, y) in b {
        let x = a.get(k).unwrap_or(&Value::Null);
        if x == y || k.starts_with("new_") {
            continue;
        }
        match (k.as_str(), desc, x, y) {
            ("set", Some(d), _, _) => fields(d, x, y, &mut out),
            // 公差の補償子・評価関数の項
            ("opt", ..) => out.extend(lines(None, x, y)),
            (_, _, Value::Array(p), Value::Array(q)) => table(k, p, q, &mut out),
            (_, _, Value::Object(p), Value::Object(q)) => rows_by_name(k, p, q, &mut out),
            _ => out.push(change(&label(k), &cell(x), &cell(y))),
        }
    }
    out
}

fn change(what: &str, a: &str, b: &str) -> String {
    let show = |t: &str| if t.is_empty() { "—" } else { t }.to_string();
    format!("{what}: {} → {}", show(a), show(b))
}

/// 値を欄に出す字
fn cell(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(true) => tr("On").into(),
        Value::Bool(false) => tr("Off").into(),
        _ => value_text(v),
    }
}

/// 設定の欄の変更。空の欄は設定の型の既定の値で書く
fn fields(d: &Desc, a: &Value, b: &Value, out: &mut Vec<String>) {
    let read = |v: &Value| -> BTreeMap<String, String> {
        serde_json::from_value(v.clone()).unwrap_or_default()
    };
    let (a, b) = (read(a), read(b));
    for s in d.specs() {
        if a.get(&s.name) == b.get(&s.name) {
            continue;
        }
        let show = |m: &BTreeMap<String, String>| match m.get(&s.name) {
            // 読めない字も、打ったまま見せる
            Some(t) if s.value(t).is_err() => t.clone(),
            _ => match d.val(m, &s.name) {
                Value::String(t) => s.choice_text(&t),
                v => cell(&v),
            },
        };
        let (x, y) = (show(&a), show(&b));
        if x == y {
            continue;
        }
        out.push(change(&title(d, s), &x, &y));
    }
}

/// 欄 `s` の名前。入切の組の中の欄は、組の名前を付ける（「リング数」がいくつもある）
fn title(d: &Desc, s: &ArgSpec) -> String {
    let group = (s.name.split_once('.')).and_then(|(g, _)| d.specs().iter().find(|s| s.name == g));
    match group {
        Some(g) => format!("{} · {}", g.title(), s.title()),
        None => s.title(),
    }
}

/// 実行の設定の JSON の中の場所（`hammer.rings`・`vars[0].hi`）の、画面での名前。欄にも表にも無い鍵はそのまま
pub(crate) fn place_name(desc: Option<&Desc>, at: &str) -> String {
    let own = desc.and_then(|d| Some((d, d.specs().iter().find(|s| s.name == at)?)));
    if let Some((d, s)) = own {
        return title(d, s);
    }
    let one = |k: &str| {
        let (name, row) = match k.split_once('[') {
            Some((n, i)) => (n, i.trim_end_matches(']').parse::<usize>().ok()),
            None => (k, None),
        };
        let name = known(name).unwrap_or(name);
        row.map_or_else(|| name.to_owned(), |i| format!("{name} {}", i + 1))
    };
    at.split('.').map(one).collect::<Vec<_>>().join(" · ")
}

/// 表・欄の名前（名前の無い鍵は「設定」）
fn label(k: &str) -> String {
    known(k).unwrap_or(tr("Settings")).into()
}

fn known(k: &str) -> Option<&'static str> {
    Some(match k {
        "vars" => tr("Variables"),
        "state_vars" => tr("Variables per state"),
        "terms" => tr("Merit terms"),
        "slots" => tr("Lenses to swap"),
        "starts" => tr("Starting points"),
        "states" => tr("States"),
        "top" => tr("Table rows"),
        "catalog_tols" => tr("Tolerances by vendor"),
        "lenses" => tr("Lens tolerances"),
        "groups" => tr("Groups"),
        "tols" => tr("Tolerances"),
        "temps" => tr("Temperatures [°C]"),
        "pressures" => tr("Pressures [atm]"),
        "housing_tce" => tr("Housing expansion [1e-6/°C]"),
        "pmag" => tr("Paraxial magnification"),
        "steps" => tr("Points between states"),
        "min_gap" => crate::run_set::gap::label(),
        "merit" => tr("Merit function"),
        "reference" => tr("Reference"),
        "rings" => tr("Pupil rings"),
        "iters" => tr("Max iterations"),
        "tol" => tr("Target tolerance (relative)"),
        "glass_states_only" => tr("Write substituted glasses only to the states"),
        "name" | "block" | "param" => tr("Name"),
        "lo" => tr("Min"),
        "hi" => tr("Max"),
        "configs" | "config" => tr("States"),
        "weight" => tr("Weight"),
        "ty" => tr("Type"),
        "target" => tr("Target"),
        "vendor" => tr("Vendor"),
        "efl" => tr("Focal length"),
        "dia" => tr("Diameter"),
        "flip" => tr("Reversed"),
        "parts" => tr("Part"),
        "pair" | "mixed" => tr("Pair"),
        "gap" | "gap_range" => tr("Gap"),
        "decenter" => tr("Decenter"),
        "tilt" => tr("Tilt"),
        "shift" => tr("Shift"),
        "pm" => tr("Tolerance"),
        "dist" => tr("Distribution"),
        "preset" => tr("Preset"),
        "scale" => tr("Scale"),
        "label" => tr("Label"),
        _ => return None,
    })
}

/// 行の名前（名前の無い行は番号）
fn row_name(v: &Value, i: usize) -> String {
    let own = v.as_str().map(str::to_owned);
    let key = |k: &str| v[k].as_str().filter(|t| !t.is_empty()).map(str::to_owned);
    let keys = ["name", "block", "param", "vendor", "ty"];
    (own.or_else(|| keys.into_iter().find_map(key))).unwrap_or_else(|| (i + 1).to_string())
}

/// 表の変更: 行の出し入れか、行の中の欄
fn table(k: &str, a: &[Value], b: &[Value], out: &mut Vec<String>) {
    let what = label(k);
    if a.len() == b.len() {
        for (i, (x, y)) in a.iter().zip(b).enumerate().filter(|(_, (x, y))| x != y) {
            row(&format!("{what} {}", row_name(y, i)), x, y, out);
        }
        return;
    }
    // 片方にだけある行（同じ行がいくつもあれば、その数だけ対にする）
    let only = |v: &[Value], other: &[Value]| -> Vec<String> {
        let mut rest: Vec<&Value> = other.iter().collect();
        let gone = |x: &&(usize, &Value)| match rest.iter().position(|y| *y == x.1) {
            Some(i) => {
                rest.swap_remove(i);
                false
            }
            None => true,
        };
        let rows: Vec<(usize, &Value)> = v.iter().enumerate().collect();
        let mut gone = gone;
        rows.iter()
            .filter(|x| gone(x))
            .map(|x| row_name(x.1, x.0))
            .collect()
    };
    let (less, more) = (only(a, b), only(b, a));
    if !less.is_empty() {
        out.push(trf("{}: removed {}", &[&what, &less.join(", ")]));
    }
    if !more.is_empty() {
        out.push(trf("{}: added {}", &[&what, &more.join(", ")]));
    }
}

/// 名前で引く行の変更（ズームの状態）
fn rows_by_name(k: &str, a: &Map<String, Value>, b: &Map<String, Value>, out: &mut Vec<String>) {
    let mut names: Vec<&String> = a.keys().chain(b.keys()).collect();
    names.sort_unstable();
    names.dedup();
    for n in names {
        let of = |m: &Map<String, Value>| m.get(n).cloned().unwrap_or(Value::Null);
        let (x, y) = (of(a), of(b));
        if x != y {
            row(&format!("{} {n}", label(k)), &x, &y, out);
        }
    }
}

/// 1 行の中の欄の変更
fn row(what: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
    let Some(b) = b.as_object() else {
        return out.push(match (a.as_str(), b.as_str()) {
            (Some(x), Some(y)) => change(what, x, y),
            _ => what.to_owned(),
        });
    };
    for (k, y) in b {
        let x = &a[k];
        if x == y {
            continue;
        }
        match (k.as_str(), x, y) {
            ("on", ..) => out.push(change(what, &cell(x), &cell(y))),
            // レンズの公差の項目
            ("fields", Value::Array(p), Value::Array(q)) => {
                for ((f, x), y) in TOL_FIELDS.iter().zip(p).zip(q).filter(|x| x.0 .1 != x.1) {
                    out.push(change(&format!("{what} · {}", tr(f.1)), &cell(x), &cell(y)));
                }
            }
            // 評価関数の項の欄（名前と値の組）
            ("vals", Value::Array(p), Value::Array(q)) => {
                let get = |v: &[Value], k: &Value| {
                    v.iter()
                        .find(|x| x[0] == *k)
                        .map_or(Value::Null, |x| x[1].clone())
                };
                for t in q.iter().filter(|t| get(p, &t[0]) != t[1]) {
                    let key = t[0].as_str().unwrap_or_default();
                    let name = match key {
                        "target" => label(key),
                        _ => key.to_owned(),
                    };
                    let (x, y) = (cell(&get(p, &t[0])), cell(&t[1]));
                    out.push(change(&format!("{what} · {name}"), &x, &y));
                }
            }
            // 範囲（下限と上限）
            (_, Value::Array(p), Value::Array(q))
                if q.len() == 2 && q.iter().all(Value::is_string) =>
            {
                let range = |v: &[Value]| match v.iter().map(cell).collect::<Vec<_>>() {
                    v if v.iter().all(String::is_empty) => String::new(),
                    v => v.join(" – "),
                };
                out.push(change(
                    &format!("{what} · {}", label(k)),
                    &range(p),
                    &range(q),
                ));
            }
            (_, Value::Array(_), _) => out.push(format!("{what} · {}", label(k))),
            _ => out.push(change(
                &format!("{what} · {}", label(k)),
                &cell(x),
                &cell(y),
            )),
        }
    }
}
