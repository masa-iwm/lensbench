//! 視野・波長・状態を番号や名前で指す所を、行を足す・消す・並べ替えるときに一緒に直す（[`crate::refs`] のブロックの参照と同じく、
//! 文書の操作 [`crate::doc_ops`] が呼ぶ）。指す所は次のとおり:
//!
//! - 設計の設定（`design` の最適化・公差・差し替え）の項の `field`・`wave`・`wave2`・`config` と、変数・補償子の `configs`、
//!   状態の名前の並び（`configs`・`states`）、ズームの状態の表
//! - 実行のパネルの解析・系のまとめ・結果のカードの引数の `field`・`wave`・`fields`・`waves` と、状態の名前（[`STATE_ARGS`]）、
//!   カードに留めた条件（`pin`）
//! - 状態のピックアップと動かす量の範囲（`ranges`）の、系の値の住所（`fields/points/1/1`・`wavelengths/0/um`）、GUI の見え方の
//!   マルチコンフィグの表の行の並び（`mc_order`）
//!
//! 行が無くなったら、設計の項・ピックアップ・範囲は並びから外し、解析の引数の番号には印 [`GONE`] を付ける（計算は断る）。
//! 省いた番号は既定（1 番目の視野・状態、主波長）を指すので、変えない。
//!
//! 状態は自分の視野・波長の並びを持てる（状態の `system`）。項はその項の構成の並びの行を指すので、並びを変えた所だけを直す

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeSet;

use crate::doc_ops::DocOp;
use crate::refs::arr_mut;
use crate::Project;

/// 無くなった物を指す番号・名前の印（`2?`・`L1?:0`）。計算の側に無い書き方なので、回すと断られる
pub const GONE: char = '?';

/// 解析の引数のうち、状態（か光束）を名前で指すもの。`beams` はカンマ区切りの並び
pub const STATE_ARGS: [&str; 5] = ["beam", "beam1", "beam2", "beams", "state"];

/// 行の並びの種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RowList {
    /// 視野の点
    Fields,
    /// 波長
    Wavelengths,
}

/// 視野か波長の行の動き: 前の i 番（0 始まり）の行は `map[i]` 番になった（null は消した行）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RowMove {
    /// 視野か波長か
    pub list: RowList,
    /// 自分の並びを持つ状態の名前（省くとプロジェクトの並び。自分の並びを持たない状態も）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// 前の行の番号ごとの、後の番号（0 始まり、null は消した行）
    pub map: Vec<Option<usize>>,
}

impl RowMove {
    /// 1 始まりの番号 n の行の、後の番号（None は消した行）。並びの外の番号はそのまま
    pub fn number(&self, n: usize) -> Option<usize> {
        match n.checked_sub(1).and_then(|i| self.map.get(i)) {
            Some(x) => x.map(|j| j + 1),
            None => Some(n),
        }
    }

    /// どの行も動いていない
    pub fn is_still(&self) -> bool {
        self.map.iter().enumerate().all(|(i, x)| *x == Some(i))
    }
}

/// 並び a の行が並び b のどこへ行ったか（行を足す・消す・動かす操作の記録が無いとき、値から決める）。同じ値の行をつなぎ、残りは
/// 前後のつながった行の間の数が同じなら順につなぐ（その場で書き換えた行）。同じ値の行が 1 つも無ければ、新しく書いた
/// 並びとみて番号のまま
pub fn follow_rows(a: &[Value], b: &[Value]) -> Vec<Option<usize>> {
    let mut map: Vec<Option<usize>> = vec![None; a.len()];
    let mut used = vec![false; b.len()];
    let same_len = a.len() == b.len();
    if same_len {
        for i in 0..a.len() {
            if a[i] == b[i] {
                (map[i], used[i]) = (Some(i), true);
            }
        }
    } else {
        for (i, j) in common(a, b) {
            (map[i], used[j]) = (Some(j), true);
        }
    }
    if map.iter().all(Option::is_none) && !a.iter().any(|x| b.contains(x)) {
        return (0..a.len()).map(|i| (i < b.len()).then_some(i)).collect();
    }
    // 離れた所へ動いた行
    for i in 0..a.len() {
        if map[i].is_none() {
            if let Some(j) = (0..b.len()).find(|&j| !used[j] && b[j] == a[i]) {
                map[i] = Some(j);
                used[j] = true;
            }
        }
    }
    // その場で書き換えた行
    if same_len {
        for i in 0..a.len() {
            if map[i].is_none() && !used[i] {
                map[i] = Some(i);
                used[i] = true;
            }
        }
        return map;
    }
    let mut i = 0;
    while i < a.len() {
        if map[i].is_some() {
            i += 1;
            continue;
        }
        let end = (i..a.len()).find(|&k| map[k].is_some()).unwrap_or(a.len());
        let from = i.checked_sub(1).map_or(0, |k| map[k].map_or(0, |j| j + 1));
        let to = map.get(end).copied().flatten().unwrap_or(b.len());
        if to >= from && to - from == end - i && !used[from..to].contains(&true) {
            for k in i..end {
                map[k] = Some(from + k - i);
                used[from + k - i] = true;
            }
        }
        i = end;
    }
    map
}

/// a と b の、順を保った一番長い共通の並びの (a の番号, b の番号)
fn common(a: &[Value], b: &[Value]) -> Vec<(usize, usize)> {
    let mut n = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            n[i][j] = if a[i] == b[j] {
                n[i + 1][j + 1] + 1
            } else {
                n[i + 1][j].max(n[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            out.push((i, j));
            i += 1;
            j += 1;
        } else if n[i + 1][j] >= n[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// 数を小数にそろえる（操作の JSON の `2` と、文書を書いた `2.0` を同じ値とみる）
fn plain(x: &mut Value) {
    match x {
        Value::Number(n) => *x = n.as_f64().map_or(Value::Null, Value::from),
        Value::Array(a) => a.iter_mut().for_each(plain),
        Value::Object(o) => o.values_mut().for_each(plain),
        _ => {}
    }
}

impl RowList {
    /// 全部の並び
    pub const ALL: [RowList; 2] = [RowList::Fields, RowList::Wavelengths];

    /// プロジェクト（と状態の `system`）の鍵
    pub fn name(self) -> &'static str {
        match self {
            RowList::Fields => "fields",
            RowList::Wavelengths => "wavelengths",
        }
    }

    /// プロジェクト（か状態の `system`）x の並びの行。書いていなければ None
    fn rows(self, x: &Value) -> Option<Vec<Value>> {
        match self {
            RowList::Wavelengths => {
                let mut rows = x.get("wavelengths")?.as_array()?.clone();
                for r in &mut rows {
                    plain(r);
                    if let Some(o) = r.as_object_mut() {
                        o.retain(|k, x| !(x.is_null() || k == "weight" && *x == 1.0));
                    }
                }
                Some(rows)
            }
            RowList::Fields => {
                let f = x.get("fields")?;
                let part = |k: &str, i: usize| f[k].get(i).cloned();
                let row = |(i, p): (usize, &Value)| {
                    let w = part("weights", i).unwrap_or_else(|| Value::from(1.0));
                    let mut row = Value::Array(vec![
                        p.clone(),
                        w,
                        part("vignetting", i).unwrap_or_default(),
                    ]);
                    plain(&mut row);
                    row
                };
                Some(
                    (f["points"].as_array()?.iter().enumerate())
                        .map(row)
                        .collect(),
                )
            }
        }
    }

    /// 系の値の住所 s（`fields/points/1/1`・`wavelengths/0/um`）の、行の番号の前・番号・後
    fn split(self, s: &str) -> Option<(&str, usize, &str)> {
        let heads: &[&str] = match self {
            RowList::Fields => &["fields/points/", "fields/weights/", "fields/vignetting/"],
            RowList::Wavelengths => &["wavelengths/"],
        };
        let head = heads
            .iter()
            .find_map(|h| s.strip_prefix(h).map(|_| h.len()))?;
        let rest = &s[head..];
        let n = rest.find('/').unwrap_or(rest.len());
        Some((&s[..head], rest[..n].parse().ok()?, &rest[n..]))
    }

    /// 項・引数の、この並びの行を指すキー（番号 1 つ、番号の並び）
    pub fn keys(self) -> (&'static [&'static str], &'static [&'static str]) {
        match self {
            RowList::Fields => (&["field"], &["fields"]),
            RowList::Wavelengths => (&["wave", "wave2"], &["waves", "rgb_waves"]),
        }
    }
}

/// 自分の並びを持つ状態の名前
fn owners(v: &Value, list: RowList) -> BTreeSet<String> {
    let sts = v["states"].as_array().into_iter().flatten();
    sts.filter(|s| list.rows(&s["system"]).is_some())
        .filter_map(|s| s["name"].as_str().map(str::to_string))
        .collect()
}

/// 1 つの並びの動き maps のうち、状態 s（None はプロジェクト）の行の動き。own は自分の並びを持つ状態
fn which(maps: &[RowMove], own: &BTreeSet<String>, s: Option<&str>) -> Option<usize> {
    let mine = maps.iter().position(|m| m.state.as_deref() == s);
    let base = || maps.iter().position(|m| m.state.is_none());
    mine.or_else(|| base().filter(|_| !s.is_some_and(|s| own.contains(s))))
}

/// 視野・波長の行の動きと、動く前の文書でどの状態が自分の並びを持つか（文書の外の設定を付いて行かせるとき）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Moved {
    /// 視野・波長（[`RowList::ALL`] の順）の動き
    maps: [Vec<RowMove>; 2],
    own: [BTreeSet<String>; 2],
}

impl Moved {
    /// 文書 before の行が moves のとおりに動いた
    pub fn new(before: &Project, moves: &[RowMove]) -> Moved {
        let v = serde_json::json!({ "states": before.states });
        let of = |l: RowList| {
            let mine = moves.iter().filter(|m| m.list == l && !m.is_still());
            mine.cloned().collect()
        };
        Moved {
            maps: RowList::ALL.map(of),
            own: RowList::ALL.map(|l| owners(&v, l)),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.maps.iter().all(Vec::is_empty)
    }

    /// 状態 s（None はプロジェクト）が使う並び list の動き
    pub fn of(&self, list: RowList, s: Option<&str>) -> Option<&RowMove> {
        let k = usize::from(list == RowList::Wavelengths);
        which(&self.maps[k], &self.own[k], s).map(|i| &self.maps[k][i])
    }
}

/// 操作 ops で a から b にしたときの行の動き（操作に書いてあればそれ、無ければ前後の値から）
pub fn moves_of(ops: &[DocOp], a: &Project, b: &Project) -> Vec<RowMove> {
    let mut out: Vec<RowMove> = Vec::new();
    for o in ops {
        let (state, fields, rows) = match o {
            DocOp::SetProject { fields, rows } => (None, fields, rows),
            DocOp::SetState {
                state,
                block: None,
                fields,
                rows,
            } => (Some(state), fields, rows),
            _ => continue,
        };
        let lists = ["fields", "wavelengths", "states"];
        match rows {
            Some(r) => out.extend(r.iter().map(|m| RowMove {
                state: state.cloned().or_else(|| m.state.clone()),
                ..m.clone()
            })),
            None if lists.iter().any(|k| fields.contains_key(*k)) => return moves_between(a, b),
            None => {}
        }
    }
    out
}

/// 状態 s（None はプロジェクト）が使う並びの行の数
pub fn row_count(p: &Project, list: RowList, s: Option<&str>) -> usize {
    let v = lists_of(p);
    rows_of(&v, list, s).len()
}

/// 状態 s が自分の並びを持つか
pub fn owns_rows(p: &Project, list: RowList, s: &str) -> bool {
    owners(&lists_of(p), list).contains(s)
}

fn lists_of(p: &Project) -> Value {
    serde_json::json!({ "fields": p.fields, "wavelengths": p.wavelengths, "states": p.states })
}

/// 文書 a から b への行の動き（値から決める）
pub fn moves_between(a: &Project, b: &Project) -> Vec<RowMove> {
    moves(&lists_of(a), &lists_of(b))
}

/// 前の文書 a から後の文書 b への視野・波長の行の動き（動いた所だけ）。値から決める（[`follow_rows`]）
pub(crate) fn moves(a: &Value, b: &Value) -> Vec<RowMove> {
    let mut out = Vec::new();
    for list in RowList::ALL {
        let base = [a, b].map(|x| list.rows(x).unwrap_or_default());
        let mut add = |state: Option<&str>, x: &[Value], y: &[Value]| {
            let m = RowMove {
                list,
                state: state.map(str::to_string),
                map: follow_rows(x, y),
            };
            if !m.is_still() {
                out.push(m);
            }
        };
        if base[0] != base[1] {
            add(None, &base[0], &base[1]);
        }
        for s in a["states"].as_array().into_iter().flatten() {
            let n = s["name"].as_str().unwrap_or_default();
            let own = |x: &Value| {
                let mut sts = x["states"].as_array().into_iter().flatten();
                list.rows(&sts.find(|s| s["name"] == n)?["system"])
            };
            // 後の文書で自分の並びを持つ状態だけ（持たなければプロジェクトの並びの動きのとおり）
            let (x, y) = (own(a), own(b));
            if x.is_none() && y.is_none() {
                continue;
            }
            let (x, y) = (
                x.unwrap_or_else(|| base[0].clone()),
                y.unwrap_or_else(|| base[1].clone()),
            );
            add(Some(n), &x, &y);
        }
    }
    out
}

/// 設計の設定 1 つ（最適化・公差・差し替え）の、構成の番号が指す状態
#[derive(Debug, Clone, PartialEq)]
pub enum Configs<'a> {
    /// 構成を並べていない（読み込んだ系だけ）
    One,
    /// 全部の状態（文書の並びの順）
    All,
    /// 名前を並べた状態
    Named(Vec<&'a str>),
}

impl<'a> Configs<'a> {
    /// 構成の並び（`configs`・`states`）の値 x から
    pub fn of(x: &'a Value) -> Configs<'a> {
        match x {
            Value::String(s) => Configs::text(s),
            Value::Array(a) => match a.as_slice() {
                [] => Configs::One,
                [Value::String(s)] => Configs::text(s),
                _ => Configs::Named(a.iter().map(|x| x.as_str().unwrap_or_default()).collect()),
            },
            _ => Configs::One,
        }
    }

    /// カンマ区切りの並びの字から
    pub fn text(s: &'a str) -> Configs<'a> {
        match s.trim() {
            "" => Configs::One,
            t if t.eq_ignore_ascii_case("all") => Configs::All,
            t => Configs::Named(t.split(',').map(str::trim).collect()),
        }
    }

    /// 構成 n（1 始まり。None は項に書いていない＝1 番目）の状態の名前。states は文書の状態の名前の並び
    pub fn state(&self, n: Option<usize>, states: &'a [String]) -> Option<&'a str> {
        let k = n.unwrap_or(1).checked_sub(1)?;
        match self {
            Configs::One => None,
            Configs::All => states.get(k).map(String::as_str),
            Configs::Named(v) => v.get(k).copied(),
        }
    }
}

/// 状態の並び（名前）の動き: 前の i 番の状態は `map[i]` 番になった（None は消した状態）
pub fn state_map(
    before: &[String],
    after: &[String],
    renamed: Option<(&str, &str)>,
) -> Vec<Option<usize>> {
    let now = |n: &String| match renamed {
        Some((a, b)) if n == a => b.to_string(),
        _ => n.clone(),
    };
    (before.iter())
        .map(|n| after.iter().position(|x| *x == now(n)))
        .collect()
}

pub(crate) fn state_names(v: &Value) -> Vec<String> {
    let sts = v["states"].as_array().into_iter().flatten();
    sts.map(|s| s["name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// 番号の値 x（1 始まり）を f で付け替える。無くなった行を指せば true
fn number(x: &mut Value, f: &dyn Fn(usize) -> Option<usize>) -> bool {
    let Some(n) = x.as_u64() else {
        return false;
    };
    match f(n as usize) {
        Some(m) => {
            if m as u64 != n {
                *x = Value::from(m);
            }
            false
        }
        None => true,
    }
}

/// 設計の設定 d の、構成を並べる節（最適化・公差・差し替え）と、その並びのキー
fn sections(d: &mut Value) -> impl Iterator<Item = (&'static str, &mut Value)> {
    let keys = [
        ("optimize", "configs"),
        ("tolerance", "configs"),
        ("swap", "states"),
    ];
    let o = d.as_object_mut().into_iter().flatten();
    o.filter_map(move |(k, x)| Some((keys.iter().find(|y| y.0 == k)?.1, x)))
}

/// 項 t の中の番号（`spread` の `term`・`calc` の `args` の中の項も）を直す。無くなった行を指せば true
fn term(
    t: &mut Value,
    list: RowList,
    scope: &dyn Fn(Option<usize>) -> Option<usize>,
    maps: &[RowMove],
    config: Option<usize>,
) -> bool {
    match t {
        Value::Array(a) => {
            let mut dead = false;
            for x in a {
                dead |= term(x, list, scope, maps, config);
            }
            dead
        }
        Value::Object(o) => {
            let config = (o.get("config").and_then(Value::as_u64).map(|c| c as usize)).or(config);
            let plugin = o.get("type").is_some_and(|t| t == "plugin");
            let mut dead = false;
            for (k, x) in o.iter_mut() {
                if list.keys().0.contains(&k.as_str()) && x.is_number() {
                    if let Some(m) = scope(config) {
                        dead |= number(x, &|n| maps[m].number(n));
                    }
                } else if !plugin && matches!(x, Value::Object(_) | Value::Array(_)) {
                    dead |= term(x, list, scope, maps, config);
                }
            }
            dead
        }
        _ => false,
    }
}

/// 項 t と中の項（[`term`] と同じ所）の構成の番号を f で付け替える。無くなった構成を指せば true
fn term_configs(t: &mut Value, f: &dyn Fn(usize) -> Option<usize>) -> bool {
    match t {
        Value::Array(a) => a.iter_mut().fold(false, |d, x| term_configs(x, f) | d),
        Value::Object(o) => {
            let plugin = o.get("type").is_some_and(|t| t == "plugin");
            let mut dead = false;
            for (k, x) in o.iter_mut() {
                if k == "config" {
                    dead |= number(x, f);
                } else if !plugin {
                    dead |= term_configs(x, f);
                }
            }
            dead
        }
        _ => false,
    }
}

/// 項の並び（か 1 つの項）x から、f が true の項を外す
fn drop_terms(x: &mut Value, mut f: impl FnMut(&mut Value) -> bool) {
    match x {
        Value::Array(a) => a.retain_mut(|t| !f(t)),
        Value::Object(_) => {
            let dead = f(x);
            if dead {
                *x = Value::Array(Vec::new());
            }
        }
        _ => {}
    }
}

/// 解析の引数（名前 → 値）を持つ所の全部: 実行のパネルの解析・系のまとめの項目・結果のカード
pub(crate) fn each_params(v: &mut Value, f: &mut dyn FnMut(&mut Map<String, Value>)) {
    if let Some(a) = v
        .pointer_mut("/design/analyses")
        .and_then(Value::as_object_mut)
    {
        a.values_mut()
            .filter_map(Value::as_object_mut)
            .for_each(&mut *f);
    }
    for x in v
        .pointer_mut("/design/report/items")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if let Some(p) = x.get_mut("params").and_then(Value::as_object_mut) {
            f(p);
        }
    }
    each_card(v, &mut |c| {
        if let Some(p) = c
            .pointer_mut("/analysis/params")
            .and_then(Value::as_object_mut)
        {
            f(p);
        }
    });
}

/// 結果のカードの全部（組むの場と、ほかの場）
fn each_card(v: &mut Value, f: &mut dyn FnMut(&mut Value)) {
    let Some(b) = v.pointer_mut("/gui/board") else {
        return;
    };
    arr_mut(b, "cards").for_each(&mut *f);
    let spaces = b.get_mut("spaces").and_then(Value::as_object_mut);
    for s in spaces.into_iter().flat_map(|m| m.values_mut()) {
        s.as_array_mut().into_iter().flatten().for_each(&mut *f);
    }
}

/// 番号に印を付ける
fn mark(x: &Value) -> Value {
    Value::from(format!("{x}{GONE}"))
}

/// 視野・波長の行が動いた（moves）ように、行を番号で指す所を直す。v は動かす前の文書（どの状態が自分の並びを持つかを見る）、
/// after は動かした後の文書（主波長の行が消えたとき、並びの中に収める）
///
/// 光源のつなぐ元の視野（`from_beam`）の行が消えるなら、置く所が無くなるので断る
pub(crate) fn follow_moves(v: &mut Value, moves: &[RowMove], after: &Value) -> Result<(), String> {
    let states = state_names(v);
    for list in RowList::ALL {
        let maps: Vec<RowMove> = (moves.iter())
            .filter(|m| m.list == list && !m.is_still())
            .cloned()
            .collect();
        if maps.is_empty() {
            continue;
        }
        let own = owners(v, list);
        let of = |s: Option<&str>| which(&maps, &own, s);
        if list == RowList::Wavelengths {
            let rows = |s: Option<&str>| rows_of(after, list, s).len();
            let was = v.get("primary").cloned().unwrap_or_else(|| 1.into());
            if let (Some(m), Some(x)) = (of(None), v.get_mut("primary")) {
                primary(x, &maps[m], rows(None));
            }
            let now = v.get("primary").cloned().unwrap_or_else(|| 1.into());
            for st in arr_mut(v, "states") {
                let me = st["name"].as_str().map(str::to_string);
                let m = of(me.as_deref()).map(|m| &maps[m]);
                let x = st.get_mut("system").and_then(|s| s.get_mut("primary"));
                if let Some(x) = x.filter(|x| !x.is_null()) {
                    if let Some(m) = m {
                        primary(x, m, rows(me.as_deref()));
                    }
                    continue;
                }
                // 自分の並びを持ち、主波長はプロジェクトの番号を使う状態: 番号が合わなくなるなら、状態に書く
                let mine = me.as_ref().is_some_and(|n| own.contains(n));
                if !mine && m.is_none_or(|m| m.state.is_none()) {
                    continue;
                }
                let mut x = was.clone();
                if let Some(m) = m {
                    primary(&mut x, m, rows(me.as_deref()));
                }
                if x != now || after.get("primary").is_some_and(|p| *p != x) {
                    st["system"]["primary"] = x;
                }
            }
        }
        if list == RowList::Fields {
            from_beams(v, after, &|s| of(s).map(|m| &maps[m]))?;
        }
        if let Some(d) = v.get_mut("design") {
            for (key, x) in sections(d) {
                let list_of = x.get(key).cloned().unwrap_or_default();
                let configs = Configs::of(&list_of);
                let scope = |n: Option<usize>| of(configs.state(n, &states));
                if let Some(ts) = x.get_mut("terms") {
                    drop_terms(ts, |t| term(t, list, &scope, &maps, None));
                }
            }
        }
        // 状態のピックアップ。元の行を省いたものは、先と元の並びの動きが違えば元の行を書く
        for st in arr_mut(v, "states") {
            let me = st["name"].as_str().map(str::to_string);
            let Some(Value::Array(picks)) = st.get_mut("picks") else {
                continue;
            };
            picks.retain_mut(|p| {
                let from = p["from"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let to = p["to"].clone();
                let src = p.get("src").filter(|x| !x.is_null()).cloned();
                let moved = |at: &Value, s: Option<&str>| -> Option<Value> {
                    let Some(m) = of(s) else {
                        return Some(at.clone());
                    };
                    match at["system"].as_str().map(|x| address(x, &maps[m])) {
                        Some(Some(x)) => Some(serde_json::json!({ "system": x })),
                        Some(None) => None,
                        None => Some(at.clone()),
                    }
                };
                let new = moved(&to, me.as_deref());
                let from = moved(src.as_ref().unwrap_or(&to), from.as_deref());
                let (Some(new), Some(from)) = (new, from) else {
                    return false;
                };
                if src.is_some() || from != new {
                    p["src"] = from;
                }
                p["to"] = new;
                true
            });
        }
        let Some(m) = maps.iter().find(|m| m.state.is_none()) else {
            continue;
        };
        if let Some(Value::Array(a)) = v.get_mut("ranges") {
            a.retain_mut(|r| match r["value"].as_str().map(|s| address(s, m)) {
                Some(Some(s)) => {
                    r["value"] = Value::from(s);
                    true
                }
                Some(None) => false,
                None => true,
            });
        }
        crate::motions::map_moved(v, &|s| Some(address(s, m)));
        let heads: &[&str] = match list {
            RowList::Fields => &["fx", "fy", "fwt"],
            RowList::Wavelengths => &["wave", "wwt"],
        };
        if let Some(Value::Array(a)) = v.pointer_mut("/gui/view/mc_order") {
            a.retain_mut(|x| {
                let key = x[1].as_str().and_then(|k| k.strip_prefix("sys:"));
                let Some((h, i)) = key.and_then(|k| k.split_once(':')) else {
                    return true;
                };
                match i.parse::<usize>().ok().and_then(|i| m.map.get(i)) {
                    Some(Some(j)) if heads.contains(&h) => {
                        x[1] = Value::from(format!("sys:{h}:{j}"));
                        true
                    }
                    Some(None) => !heads.contains(&h),
                    _ => true,
                }
            });
        }
        let (one, many) = list.keys();
        each_params(v, &mut |p| {
            for (k, x) in p.iter_mut() {
                if k == TERM_ARG {
                    in_term(x, &mut |t| mark_term(t, m));
                } else if one.contains(&k.as_str()) {
                    if number(x, &|n| m.number(n)) {
                        *x = mark(x);
                    }
                } else if many.contains(&k.as_str()) {
                    for y in x.as_array_mut().into_iter().flatten() {
                        if number(y, &|n| m.number(n)) {
                            *y = mark(y);
                        }
                    }
                }
            }
        });
        // 留めた条件の行が無くなったら、全部（0）に戻す（番号が並びの外のときと同じ）
        each_card(v, &mut |c| {
            if let Some(x) = c.get_mut("pin").and_then(|p| p.get_mut(one[0])) {
                if number(x, &|n| m.number(n)) {
                    *x = Value::from(0);
                }
            }
        });
    }
    Ok(())
}

/// 光束をつなぐ光源（プロジェクトと状態の `sources`）の、元の光束の視野の番号を直す。番号は、元の光束の状態の並びの行（省くと 1）。
/// after で光源を書き換えているなら、その値のまま
fn from_beams<'a>(
    v: &mut Value,
    after: &Value,
    of: &dyn Fn(Option<&str>) -> Option<&'a RowMove>,
) -> Result<(), String> {
    let beams = v["beams"].clone();
    let one = |s: &mut Value| -> Result<(), String> {
        let id = s["id"].as_str().unwrap_or_default().to_string();
        let Some(f) = s.get_mut("from_beam").filter(|f| f.is_object()) else {
            return Ok(());
        };
        let mut all = beams.as_array().into_iter().flatten();
        let beam = all.find(|b| b["name"] == f["beam"]);
        let Some(m) = beam.and_then(|b| of(b["state"].as_str())) else {
            return Ok(());
        };
        let mut n = f.get("field").cloned().unwrap_or_else(|| 1.into());
        if number(&mut n, &|n| m.number(n)) {
            return Err(format!(
                "source {id}: from_beam: field {n} of beam {} would be removed (choose another field for the source first)",
                f["beam"].as_str().unwrap_or_default()
            ));
        }
        f["field"] = n;
        Ok(())
    };
    let set = |a: &Value, b: &Value| a.get("sources") != b.get("sources");
    if !set(v, after) {
        arr_mut(v, "sources").try_for_each(&one)?;
    }
    for st in arr_mut(v, "states") {
        let mut sts = after["states"].as_array().into_iter().flatten();
        let same = sts.find(|x| x["name"] == st["name"]);
        if same.is_none_or(|x| set(&st["system"], &x["system"])) {
            continue;
        }
        if let Some(x) = st.get_mut("system") {
            arr_mut(x, "sources").try_for_each(&one)?;
        }
    }
    Ok(())
}

/// メリットファンクションの項を書く引数（項の JSON か、その字）
const TERM_ARG: &str = "term";

/// 項の引数 x の中の項に f を当てる（字なら、変わったときだけ書き直す）
fn in_term(x: &mut Value, f: &mut dyn FnMut(&mut Value)) {
    let Value::String(s) = x else {
        return f(x);
    };
    let Ok(old) = serde_json::from_str::<Value>(s) else {
        return;
    };
    let mut new = old.clone();
    f(&mut new);
    if new != old {
        *s = new.to_string();
    }
}

/// 項 t（中の項も）の行の番号を m で付け替える。無くなった行の番号には印を付ける
fn mark_term(t: &mut Value, m: &RowMove) {
    match t {
        Value::Array(a) => a.iter_mut().for_each(|x| mark_term(x, m)),
        Value::Object(o) => {
            let plugin = o.get("type").is_some_and(|t| t == "plugin");
            for (k, x) in o.iter_mut() {
                if m.list.keys().0.contains(&k.as_str()) {
                    if number(x, &|n| m.number(n)) {
                        *x = mark(x);
                    }
                } else if !plugin {
                    mark_term(x, m);
                }
            }
        }
        _ => {}
    }
}

/// 状態 s（None はプロジェクト）が使う並びの行
fn rows_of(v: &Value, list: RowList, s: Option<&str>) -> Vec<Value> {
    let mut sts = v["states"].as_array().into_iter().flatten();
    let own = s.and_then(|s| list.rows(&sts.find(|x| x["name"] == s)?["system"]));
    own.or_else(|| list.rows(v)).unwrap_or_default()
}

/// 主波長 x（1 始まり）を波長の行の動き m に合わせる。主波長の行が消えたら、その場所に来た行（len 行の並びの中）
fn primary(x: &mut Value, m: &RowMove, len: usize) {
    let Some(n) = x.as_u64().map(|n| n as usize) else {
        return;
    };
    let next = || {
        let before = m.map.iter().take(n.saturating_sub(1)).flatten().max();
        before.map_or(1, |j| j + 2).min(len.max(1))
    };
    *x = Value::from(m.number(n).unwrap_or_else(next));
}

/// 行の動き moves が、前の文書 a・後の文書 b の並びに合うか（前の全部の行を書き、後の行は 1 回ずつ）
pub(crate) fn check(moves: &[RowMove], a: &Value, b: &Value) -> Result<(), String> {
    for m in moves {
        let [x, y] = [a, b].map(|v| rows_of(v, m.list, m.state.as_deref()).len());
        let to: Vec<usize> = m.map.iter().flatten().copied().collect();
        let once: BTreeSet<&usize> = to.iter().collect();
        if m.map.len() != x || once.len() != to.len() || to.iter().any(|j| *j >= y) {
            return Err(format!(
                "rows: the map {:?} doesn't fit a list of {x} rows that becomes {y} rows",
                m.map
            ));
        }
    }
    Ok(())
}

/// 系の値の住所 s の行の番号を m で付け替える（None は消した行）
fn address(s: &str, m: &RowMove) -> Option<String> {
    match m.list.split(s) {
        Some((head, i, rest)) => match m.map.get(i) {
            Some(j) => j.map(|j| format!("{head}{j}{rest}")),
            None => Some(s.to_string()),
        },
        None => Some(s.to_string()),
    }
}

/// 状態の並びを before から after に変えた（renamed は名前を変えた状態の前と後）ように、設計の設定の構成の番号・状態の名前と、
/// 解析の引数の状態の名前を直す
pub(crate) fn follow_states(
    v: &mut Value,
    before: &[String],
    after: &[String],
    renamed: Option<(&str, &str)>,
) {
    let map = state_map(before, after, renamed);
    let gone = |n: &str| {
        before.iter().any(|x| x == n) && renamed.is_none() && !after.iter().any(|x| x == n)
    };
    if let Some(d) = v.get_mut("design") {
        for (key, x) in sections(d) {
            let list_of = x.get(key).cloned().unwrap_or_default();
            let nums: Vec<Option<usize>> = match Configs::of(&list_of) {
                Configs::One => continue,
                Configs::All => map.clone(),
                Configs::Named(names) => {
                    let names: Vec<String> = names.into_iter().map(str::to_string).collect();
                    named(x, key, &names, renamed, &gone)
                }
            };
            configs(x, &nums);
        }
        if let Some(m) = d.pointer_mut("/zoom/states").and_then(Value::as_object_mut) {
            m.retain(|k, _| !gone(k));
            if let Some((a, b)) = renamed {
                if let Some(x) = m.remove(a) {
                    m.insert(b.to_string(), x);
                }
            }
        }
    }
    let new = |s: &str| match renamed {
        Some((a, b)) if s == a => Some(b.to_string()),
        _ => gone(s).then(|| format!("{s}{GONE}")),
    };
    crate::motions::map_marks(v, &|s| match renamed {
        Some((a, b)) if s == a => Some(b.to_string()),
        _ => (!gone(s)).then(|| s.to_string()),
    });
    each_params(v, &mut |p| {
        for k in STATE_ARGS {
            let Some(Value::String(s)) = p.get_mut(k) else {
                continue;
            };
            let t: Vec<String> = (s.split(','))
                .map(|x| new(x.trim()).unwrap_or_else(|| x.to_string()))
                .collect();
            *s = t.join(",");
        }
    });
}

/// 状態の並びをまるごと書き換えた（a から b）ように直す。状態は名前でつなぎ、同じ場所で前に無い名前に変わった状態は、
/// 名前を変えたとみる
pub(crate) fn follow_state_list(v: &mut Value, a: &Value, b: &Value) {
    let (mut old, new) = (state_names(a), state_names(b));
    for i in 0..old.len().min(new.len()) {
        if !new.contains(&old[i]) && !old.contains(&new[i]) && old.len() == new.len() {
            let mut now = old.clone();
            now[i].clone_from(&new[i]);
            follow_states(v, &old, &now, Some((&old[i], &new[i])));
            old = now;
        }
    }
    if old != new {
        follow_states(v, &old, &new, None);
    }
}

/// 名前を並べた構成（節 x の key）の名前を直し、消した状態を外す。全部が消えるなら、名前を残す（空の並びは別の意味になる）。
/// 番号の動きを返す
fn named(
    x: &mut Value,
    key: &str,
    names: &[String],
    renamed: Option<(&str, &str)>,
    gone: &dyn Fn(&str) -> bool,
) -> Vec<Option<usize>> {
    let keep_all = names.iter().all(|n| gone(n));
    let mut out = Vec::new();
    let mut map = Vec::new();
    for n in names {
        if gone(n) && !keep_all {
            map.push(None);
            continue;
        }
        map.push(Some(out.len()));
        out.push(match renamed {
            Some((a, b)) if n == a => b.to_string(),
            _ => n.clone(),
        });
    }
    if out != names {
        x[key] = match &x[key] {
            Value::String(_) => Value::from(out.join(",")),
            _ => Value::from(out),
        };
    }
    map
}

/// 設計の設定の節 x の構成の番号（項の `config`、変数・補償子の `configs`）を map で付け替える。消した構成の項と、消した構成だけに
/// 効く変数は外す
fn configs(x: &mut Value, map: &[Option<usize>]) {
    let f = |n: usize| match n.checked_sub(1).and_then(|i| map.get(i)) {
        Some(x) => x.map(|j| j + 1),
        None => Some(n),
    };
    if let Some(ts) = x.get_mut("terms") {
        drop_terms(ts, |t| term_configs(t, &f));
    }
    for k in ["vars", "state_vars", "compensators"] {
        let Some(Value::Array(a)) = x.get_mut(k) else {
            continue;
        };
        a.retain_mut(|v| {
            let Some(Value::Array(c)) = v.get_mut("configs") else {
                return true;
            };
            let had = !c.is_empty();
            c.retain_mut(|n| !number(n, &f));
            !(had && c.is_empty())
        });
    }
}

/// 番号の付かない名前（`L1`）も面・要素を指すとみる引数。ほかの引数の、番号もパラメータも付かない字は、別の物の名前かもしれない
/// ので見ない（引数の型はこのクレートから分からない）
const FACE_ARGS: [&str; 7] = [
    "block", "surf", "surface", "surfaces", "param", "from", "to",
];

/// パラメータの名前（`L1.shift`・`L1:0.r`）を書く引数。番号の付かない字は別の物（光線の座標など）
const PARAM_ARGS: [&str; 2] = ["x", "y"];

/// 引数 key の値の字 s が、面・要素を指す名前か。ほかの引数では `L1:0` の形だけ（`.` を含む字や `C:` はファイルの名前でありうる）
fn names_face(key: &str, s: &str) -> bool {
    let face = |p: &str| {
        let rest = p.split_once(':').map(|x| x.1);
        rest.is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
    };
    FACE_ARGS.contains(&key)
        || PARAM_ARGS.contains(&key) && s.contains([':', '.'])
        || s.split(',').all(face)
}

/// 解析の引数（系のまとめ・実行のパネル・カード）の、面・要素を指す名前（`L1:0`・`L1:0.r`・`L1.shift`。カンマ区切りの並びも）に
/// f を当てる。f が Some(None) なら、gone の作る印つきの名前にする
pub(crate) fn each_face_name(
    v: &mut Value,
    f: &dyn Fn(&str) -> Option<Option<String>>,
    gone: &dyn Fn(&str) -> String,
) {
    fn walk(x: &mut Value, key: &str, one: &dyn Fn(&str) -> String) {
        match x {
            Value::String(s) if key == TERM_ARG && s.trim_start().starts_with('{') => {
                in_term(x, &mut |t| walk(t, "", one));
            }
            Value::String(s) if names_face(key, s) => {
                *s = s.split(',').map(one).collect::<Vec<_>>().join(",");
            }
            Value::Array(a) => a.iter_mut().for_each(|y| walk(y, key, one)),
            Value::Object(o) => {
                for (k, y) in o.iter_mut() {
                    walk(y, k, one);
                }
            }
            _ => {}
        }
    }
    let one = |s: &str| match f(s) {
        Some(Some(t)) => t,
        Some(None) => gone(s),
        None => s.to_string(),
    };
    each_params(v, &mut |p| {
        for (k, x) in p.iter_mut() {
            walk(x, k, &one);
        }
    });
}

/// 設計の設定の、変数の名前を持つ節（最適化・公差・差し替え・ズームなど。解析の引数を持つ節は [`each_face_name`]）
pub(crate) fn var_sections(v: &mut Value) -> impl Iterator<Item = &mut Value> {
    let d = v.get_mut("design").and_then(Value::as_object_mut);
    d.into_iter()
        .flatten()
        .filter(|(k, _)| !matches!(k.as_str(), "analyses" | "report"))
        .map(|(_, x)| x)
}
