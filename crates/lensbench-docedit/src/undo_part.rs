//! 文書の途中の変更だけを戻す: 変更の前 before・後 after と今の文書 now から、その変更の分を戻して後の変更を残した
//! 文書を作る。同じ値を後から変えていれば（どちらを採るか決められないので）作らない。
//! 逆に、前の変更を戻した文書へ後の編集を当て直す（[`redo_part`]）のも同じ見方で、こちらは同じ値なら編集を採る
//!
//! プロジェクトの JSON を項目ごとに見る。並びはブロックを id で、状態などを名前で合わせる（後から足した・消した・
//! 動かした物があっても、触っていない物は番号でずれない）

use std::collections::BTreeMap;

use lensbench_project::Project;
use serde_json::{Map, Value};

/// after から before への変更を now に当てた文書。後の変更と重なれば None
pub(crate) fn undo_part(before: &Project, after: &Project, now: &Project) -> Option<Project> {
    part(before, after, now, false)
}

/// before から after への編集を、別の文書 onto に当てた文書。編集が変えた値だけを替え、同じ項目の触っていない所
/// （偏心の y、ほかの波長の重みなど）は onto のまま。編集した物が onto に無いなど、当てられなければ None
pub fn redo_part(before: &Project, after: &Project, onto: &Project) -> Option<Project> {
    part(after, before, onto, true)
}

/// a から b への変更を n に当てる。win なら、重なった 1 つの値は b を採る
fn part(before: &Project, after: &Project, now: &Project, win: bool) -> Option<Project> {
    if after == now {
        return Some(before.clone());
    }
    let v = |p: &Project| serde_json::to_value(p).ok();
    let (b, a, n) = (v(before)?, v(after)?, v(now)?);
    let out = item(Some(&b), Some(&a), Some(&n), win).ok()??;
    Project::from_json(&out.to_string()).ok()
}

/// 後の変更と重なった
struct Clash;

/// 1 つの項目（無いことも値として見る）
fn item(
    b: Option<&Value>,
    a: Option<&Value>,
    n: Option<&Value>,
    win: bool,
) -> Result<Option<Value>, Clash> {
    if b == a || b == n {
        return Ok(n.cloned());
    }
    if a == n {
        return Ok(b.cloned());
    }
    match (b, a, n) {
        // 種類の違うブロックなど、別の物になっていれば項目ごとに混ぜない
        (Some(Value::Object(b)), Some(Value::Object(a)), Some(Value::Object(n)))
            if b.get("type") == a.get("type") && a.get("type") == n.get("type") =>
        {
            let mut out = Map::new();
            let mut keys: Vec<&String> = n.keys().collect();
            keys.extend(b.keys().filter(|k| !n.contains_key(*k)));
            for k in keys {
                let v = [b.get(k), a.get(k), n.get(k)];
                let full = fill(k, v);
                let [b, a, n] = [0, 1, 2].map(|i| full[i].as_ref().or(v[i]));
                if let Some(x) = item(b, a, n, win)? {
                    out.insert(k.clone(), x);
                }
            }
            Ok(Some(Value::Object(out)))
        }
        (Some(Value::Array(b)), Some(Value::Array(a)), Some(Value::Array(n))) => {
            list(b, a, n, win).map(|x| Some(Value::Array(x)))
        }
        _ if win && [b, a, n].into_iter().flatten().all(single) => Ok(b.cloned()),
        _ => Err(Clash),
    }
}

/// 1 つの値（並び・物でない）
fn single(v: &Value) -> bool {
    !v.is_array() && !v.is_object()
}

/// 既定なので書いていない数の並び（全部 0 の偏心・傾きなど、全部 1 の重み）を、書いてある方と同じ長さで書いた形。
/// 書いてあるもの・項目 k の既定が分からないものは None
fn fill(k: &str, v: [Option<&Value>; 3]) -> [Option<Value>; 3] {
    let d = match k {
        "decenter" | "tilt" | "offset" | "rotate" | "wedge" => 0.0,
        "weights" => 1.0,
        _ => return [None, None, None],
    };
    let len = v.iter().flatten().find_map(|x| x.as_array()).map(Vec::len);
    v.map(|x| match (x, len) {
        (None, Some(n)) => Some(Value::from(vec![d; n])),
        _ => None,
    })
}

/// 並び
fn list(b: &[Value], a: &[Value], n: &[Value], win: bool) -> Result<Vec<Value>, Clash> {
    let (Some(kb), Some(ka), Some(kn)) = (names(b), names(a), names(n)) else {
        // 名前で合わせられない並びは、長さが同じときだけ番号で
        if b.len() != a.len() || a.len() != n.len() {
            return Err(Clash);
        }
        let mut out = Vec::new();
        for ((b, a), n) in b.iter().zip(a).zip(n) {
            out.extend(item(Some(b), Some(a), Some(n), win)?);
        }
        return Ok(out);
    };
    // 並びの順を後から変えていれば今の順、変更が順を変えていれば前の順（両方なら、足した・消しただけのときに合わせる）
    let order = if kb == ka {
        kn.clone()
    } else if ka == kn {
        kb.clone()
    } else {
        both(&kb, &ka, &kn).ok_or(Clash)?
    };
    let by = |k: &[String], v: &[Value]| -> BTreeMap<String, Value> {
        k.iter().cloned().zip(v.iter().cloned()).collect()
    };
    let (b0, n0) = (b, n);
    let (b, a, n) = (by(&kb, b), by(&ka, a), by(&kn, n));
    let mut out = Vec::new();
    for k in &order {
        out.extend(item(b.get(k), a.get(k), n.get(k), win)?);
    }
    // 順に無い物（変更が足した・後から消した）も、重なりが無いことを確かめる
    for k in ka.iter().filter(|k| !order.contains(k)) {
        if item(b.get(k), a.get(k), n.get(k), win)?.is_some() {
            return Err(Clash);
        }
    }
    // 片方が足し、片方が前の物を消したなどで空気が続いたら、間隔をどちらにするか決められない
    if air_pairs(&out) > air_pairs(n0).max(air_pairs(b0)) {
        return Err(Clash);
    }
    Ok(out)
}

/// 並びの中で空気が 2 つ続く所の数
fn air_pairs(v: &[Value]) -> usize {
    let air = |x: &Value| x["type"] == "air";
    v.windows(2).filter(|w| w.iter().all(air)).count()
}

/// 両方が物を足した・消した並びの順: 今の順 n から a → b で消えた物を除き、足された物を b で前にある物の後ろに入れる。
/// 残った物の順が変わっている・前にある物がもう無い・同じ所にどちらも足しているなら None
fn both(b: &[String], a: &[String], n: &[String]) -> Option<Vec<String>> {
    let common = |x: &[String], y: &[String]| -> Vec<String> {
        x.iter().filter(|k| y.contains(k)).cloned().collect()
    };
    if common(b, a) != common(a, b) || common(n, a) != common(a, n) {
        return None;
    }
    let gone = |k: &String| a.contains(k) && !b.contains(k);
    let mut out: Vec<String> = n.iter().filter(|k| !gone(k)).cloned().collect();
    for (i, k) in b.iter().enumerate().filter(|(_, k)| !a.contains(k)) {
        let at = match i.checked_sub(1) {
            Some(j) => out.iter().position(|x| *x == b[j])? + 1,
            None => 0,
        };
        let next = out.get(at);
        if out.contains(k) || next.is_some_and(|x| !a.contains(x)) {
            return None;
        }
        out.insert(at, k.clone());
    }
    Some(out)
}

/// 並びの物の名前（ブロックの id、状態などの name）。空気は後から id が付くことがあるので、前の物の名前で呼ぶ。
/// 名前の無い物・同じ名前があれば None
fn names(v: &[Value]) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for x in v {
        let s = |k: &str| {
            x.get(k)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        let k = if s("type").as_deref() == Some("air") {
            format!("{}\n", out.last().map_or("", String::as_str))
        } else {
            s("id").or_else(|| s("name"))?
        };
        if out.contains(&k) {
            return None;
        }
        out.push(k);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn merge(b: Value, a: Value, n: Value, win: bool) -> Option<Value> {
        item(Some(&b), Some(&a), Some(&n), win).ok().flatten()
    }

    /// 編集の当て直し: 同じ項目の触っていない所は戻した値のまま。同じ値なら編集を採る（反映を戻すときは断る）
    #[test]
    fn redo_changes_only_the_edited_values() {
        // 偏心の x を戻した文書（既定なので書いていない）に y の編集を
        let (b, a, n) = (
            json!({"decenter": [0.1, 0.2]}),
            json!({"decenter": [0.1, 0.0]}),
            json!({}),
        );
        let y = json!({"decenter": [0.0, 0.2]});
        assert_eq!(merge(b.clone(), a.clone(), n, true), Some(y));
        // 重みの既定は 1
        let w = |x: [f64; 3]| json!({ "weights": x });
        assert_eq!(
            merge(w([1.0, 3.0, 5.0]), w([1.0, 3.0, 1.0]), json!({}), true),
            Some(w([1.0, 1.0, 5.0]))
        );
        // 同じ値
        let k = |x: f64| json!({ "conic": x });
        assert_eq!(merge(k(3.0), k(2.0), k(1.0), true), Some(k(3.0)));
        assert_eq!(merge(k(3.0), k(2.0), k(1.0), false), None);
        assert_eq!(merge(k(3.0), k(2.0), json!({}), true), Some(k(3.0)));
        // 既定の分からない並び・編集した物が無い
        let c = |x: [f64; 2]| json!({ "asph": x });
        assert_eq!(merge(c([1.0, 2.0]), c([1.0, 0.0]), json!({}), true), None);
        let e = |x: f64| json!([{"id": "A", "x": x}]);
        assert_eq!(merge(e(2.0), e(1.0), json!([]), true), None);
    }

    /// 要素を足したのを戻す間に、その前の要素を空気ごと消しても、空気が 2 つ続く並びにはしない
    #[test]
    fn airs_never_end_up_side_by_side() {
        // 大文字は要素、小文字は空気
        let l = |s: &str| -> Value {
            s.chars()
                .map(|c| match c.is_uppercase() {
                    true => json!({ "type": "stop", "id": c.to_string() }),
                    false => json!({ "type": "air", "t": c.to_string() }),
                })
                .collect()
        };
        for win in [false, true] {
            // U は足したもの。待つ間に T を消し、残った空気 b が U の後ろになった
            for (b, a, n) in [("SaTb", "SaUTb", "SaUb"), ("SaTbVc", "SaTbUVc", "SaTbUc")] {
                assert_eq!(merge(l(b), l(a), l(n), win), None, "{b} {a} {n}");
            }
            // もともと続いていた空気はそのまま
            assert_eq!(
                merge(l("SabT"), l("SabTU"), l("VSabTU"), win),
                Some(l("VSabT"))
            );
        }
    }

    /// どちらも物を足した・消した並び
    #[test]
    fn lists_changed_on_both_sides() {
        let l = |s: &str| -> Value { s.chars().map(|c| json!({"id": c.to_string()})).collect() };
        for (b, a, n, want) in [
            ("ABxC", "ABC", "AyBC", Some("AyBxC")),
            ("ABxzC", "ABC", "BC", Some("BxzC")),
            ("AC", "ABC", "AByC", Some("AyC")),
            ("xABC", "ABC", "AB", Some("xAB")),
            // 前にある物が無い・同じ所に足した・順を変えた
            ("ABxC", "ABC", "AC", None),
            ("ABxC", "ABC", "AByC", None),
            ("CBA", "ABC", "AByC", None),
        ] {
            assert_eq!(merge(l(b), l(a), l(n), true), want.map(l), "{b} {a} {n}");
        }
    }
}
