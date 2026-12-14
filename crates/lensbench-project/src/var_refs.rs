//! 設計の設定（`design` の最適化・公差・差し替え探索・ズーム）の中で、ブロックを名前で指す所を、id を変える・面の
//! 番号を付け替えるときに一緒に直す。
//!
//! 直すのは文字の値で、ブロックの住所の変数の名前（`L1:0.c`・`A3.t`・`L1.decenter/0`・`G1.shift`、範囲つきの
//! `L1:0.c=-0.1:0.1` も）と、id そのもの（差し替えの所の `block`・公差の玉の名前など）。見るのは名前を持つ欄だけ
//! （[`map_names`]）。面の番号を持つのは `ブロック:面.種類` の形だけ（面は座標ブレークを除いて 0 から。マニュアルの
//! 最適化の「光束をまたぐ最適化」）。

use serde_json::Value;

/// 文字 s を (頭の空白, 中身, 後の空白) に分ける
fn parts(s: &str) -> (&str, &str, &str) {
    let t = s.trim_start();
    let lead = &s[..s.len() - t.len()];
    let body = t.trim_end();
    (lead, body, &t[body.len()..])
}

/// 変数の名前・id の文字 s が id `from` のブロックを指すなら、`to` を指す文字。指さなければ None
pub fn rename_name(s: &str, from: &str, to: &str) -> Option<String> {
    let (lead, body, tail) = parts(s);
    let rest = body.strip_prefix(from)?;
    // 数字だけの id の `id.種類` は系の面の番号の名前（`7.t`）と同じ書き方で、面の番号のほうに読むので変えない
    let numeric = from.bytes().all(|b| b.is_ascii_digit());
    (rest.is_empty() || rest.starts_with(':') || rest.starts_with('.') && !numeric)
        .then(|| format!("{lead}{to}{rest}{tail}"))
}

/// 変数の名前 s が id のブロックの面（`id:面.種類`）を指すなら、面の番号を map で付け替えた名前（Some(None) は面が
/// 無くなった）。指さなければ None
pub fn renumber_name(
    s: &str,
    id: &str,
    map: &dyn Fn(usize) -> Option<usize>,
) -> Option<Option<String>> {
    let (lead, body, tail) = parts(s);
    let rest = body.strip_prefix(id)?.strip_prefix(':')?;
    let (i, kind) = rest.split_once('.')?;
    let i: usize = i.parse().ok()?;
    Some(map(i).map(|j| format!("{lead}{id}:{j}.{kind}{tail}")))
}

/// 名前を値に持つ欄（変数・パラメータの名前、差し替えの所のブロック）。`param` はカンマ区切りの並び
const NAME_KEYS: [&str; 3] = ["name", "block", "param"];
/// 名前の文字を並べる欄（変数の並び。項目がオブジェクトなら [`NAME_KEYS`] の欄を見る）。公差の補償子
/// `compensators` は 1 つだけの文字でも書ける
const LIST_KEYS: [&str; 4] = ["vars", "state_vars", "params", "compensators"];
/// 名前を鍵に持つ表（公差の玉・群、差し替え探索の出発点）
const MAP_KEYS: [&str; 3] = ["lenses", "groups", "starts"];

/// 名前の文字 s（`param` ならカンマ区切りの並び）に f を当てる。Some(None) は無くなった所を指す
fn map_text(
    s: &str,
    list: bool,
    f: &dyn Fn(&str) -> Option<Option<String>>,
) -> Option<Option<String>> {
    if !list {
        return f(s);
    }
    let mut hit = false;
    let mut parts = Vec::new();
    for p in s.split(',') {
        match f(p) {
            Some(Some(t)) => {
                hit = true;
                parts.push(t);
            }
            Some(None) => return Some(None),
            None => parts.push(p.to_string()),
        }
    }
    hit.then(|| Some(parts.join(",")))
}

/// x（設計の設定・パネルの設定の JSON）の中の名前（[`NAME_KEYS`] の欄の値、[`LIST_KEYS`] の並びの文字、
/// [`MAP_KEYS`] の表の鍵）に f を当てる。ほかの欄（評価関数の種類・状態の名前など）は見ない。f が Some(Some(t)) なら
/// t に、Some(None) ならその名前は無くなった所を指す: 並びの項目（文字か、その名前を欄に持つオブジェクト）を並びから、
/// 表の鍵を表から外す。外した名前を返す
pub fn map_names(x: &mut Value, f: &dyn Fn(&str) -> Option<Option<String>>) -> Vec<String> {
    /// key の下の x をたどる。無くなった所を指すか（並びから外す）
    fn walk(
        x: &mut Value,
        key: &str,
        f: &dyn Fn(&str) -> Option<Option<String>>,
        out: &mut Vec<String>,
    ) -> bool {
        match x {
            Value::String(s) if NAME_KEYS.contains(&key) || LIST_KEYS.contains(&key) => {
                match map_text(s, key == "param", f) {
                    Some(Some(t)) => {
                        *s = t;
                        false
                    }
                    Some(None) => {
                        out.push(s.trim().to_string());
                        true
                    }
                    None => false,
                }
            }
            Value::Array(a) => {
                // 表の鍵を名前とみるのは出発点の並びの項目だけ（パネルの玉・群の表は行の並びで、行は `name` の欄）
                let key = if key == "starts" || !MAP_KEYS.contains(&key) {
                    key
                } else {
                    ""
                };
                a.retain_mut(|y| !walk(y, key, f, out));
                false
            }
            Value::Object(o) => {
                if MAP_KEYS.contains(&key) {
                    let old = std::mem::take(o);
                    for (k, v) in old {
                        match f(&k) {
                            Some(Some(t)) => {
                                o.insert(t, v);
                            }
                            Some(None) => out.push(k),
                            None => {
                                o.insert(k, v);
                            }
                        }
                    }
                }
                let mut dead = false;
                let mut drop = Vec::new();
                for (k, y) in o.iter_mut() {
                    if walk(y, k, f, out) {
                        if NAME_KEYS.contains(&k.as_str()) {
                            dead = true;
                        } else {
                            // 並びの欄の 1 つだけの文字（`compensators`）は欄ごと外す
                            drop.push(k.clone());
                        }
                    }
                }
                for k in drop {
                    o.remove(&k);
                }
                dead
            }
            _ => false,
        }
    }
    let mut out = Vec::new();
    walk(x, "", f, &mut out);
    out
}

/// 名前が id のブロックを指すか（id そのもの、`id:面.種類`・`id.種類` の形）
pub fn names_block(x: &Value, id: &str) -> bool {
    let mut y = x.clone();
    let hit = std::cell::Cell::new(false);
    map_names(&mut y, &|s| {
        if rename_name(s, id, id).is_some() {
            hit.set(true);
        }
        None
    });
    hit.get()
}

/// 設計の設定 x の中で id `from` を指す名前を `to` に
pub fn rename_vars(x: &mut Value, from: &str, to: &str) {
    map_names(x, &|s| rename_name(s, from, to).map(Some));
}

/// 設計の設定 x の中の id のブロックの面の変数の番号を map で付け替える。無くなった面の変数は外し、その名前を返す
pub fn renumber_vars(x: &mut Value, id: &str, map: &dyn Fn(usize) -> Option<usize>) -> Vec<String> {
    map_names(x, &|s| renumber_name(s, id, map))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn names_follow_a_renamed_block() {
        let mut x = json!({
            "optimize": {"vars": [{"name": "L1:0.c"}, {"name": " L1.decenter/0 "}, {"name": "L10:0.c"},
                {"name": "A1.t"}, {"name": "7.t"}], "merit": "spot"},
            "swap": {"slots": [{"block": "L1"}], "vars": ["L1:1.t=1:20", "L1x.t"], "reference": "L1",
                "starts": [{"L1:1.t": 3.0}]},
            "tolerance": {"lenses": {"L1": "precision"}, "tols": [{"param": "L1:0.c,3.t"}],
                "compensators": ["L1:1.t", {"param": "L1:0.c"}]},
            "t2": {"compensators": "L1.shift=-1:1"},
        });
        rename_vars(&mut x, "L1", "M");
        assert_eq!(
            x,
            json!({
                "optimize": {"vars": [{"name": "M:0.c"}, {"name": " M.decenter/0 "}, {"name": "L10:0.c"},
                    {"name": "A1.t"}, {"name": "7.t"}], "merit": "spot"},
                "swap": {"slots": [{"block": "M"}], "vars": ["M:1.t=1:20", "L1x.t"], "reference": "L1",
                    "starts": [{"M:1.t": 3.0}]},
                "tolerance": {"lenses": {"M": "precision"}, "tols": [{"param": "M:0.c,3.t"}],
                    "compensators": ["M:1.t", {"param": "M:0.c"}]},
                "t2": {"compensators": "M.shift=-1:1"},
            })
        );
        // 名前でない欄（評価関数の種類・範囲など）は id と同じ文字でも変えない
        // 数字だけの id の `7.t` は面の番号の名前なので変えない
        let mut y = json!({"optimize": {"merit": "7", "vars": [{"name": "7.t", "lo": "7.5"}, {"name": "7:0.c"}]},
            "swap": {"slots": [{"block": "7"}]}});
        rename_vars(&mut y, "7", "M");
        assert_eq!(
            y,
            json!({"optimize": {"merit": "7", "vars": [{"name": "7.t", "lo": "7.5"}, {"name": "M:0.c"}]},
            "swap": {"slots": [{"block": "M"}]}})
        );
        // パネルの玉の表（行の並び）
        let mut z = json!({"lenses": [{"name": "L1", "preset": "L1"}]});
        rename_vars(&mut z, "L1", "M");
        assert_eq!(z, json!({"lenses": [{"name": "M", "preset": "L1"}]}));
        assert!(names_block(&json!({"swap": {"vars": ["A.t=1:3"]}}), "A"));
        assert!(!names_block(&json!({"swap": {"vars": ["AB.t"]}}), "A"));
    }

    #[test]
    fn face_numbers_follow_and_removed_faces_drop() {
        let mut x = json!({
            "optimize": {"vars": [{"name": "L1:0.c"}, {"name": "L1:1.c", "lo": 0}, {"name": "L1:2.k"},
                {"name": "L2:1.c"}, {"name": "L1.tilt/0"}]},
            "swap": {"vars": ["L1:1.t=1:2", "L1:2.t"]},
            "tolerance": {"compensators": ["L1:2.t", {"param": "L1:1.c"}]},
            "t2": {"compensators": "L1:1.t"},
            "t3": {"compensators": "L1:2.t=-1:1"},
        });
        // 面 1 を消す
        let map = |i: usize| match i {
            0 => Some(0),
            1 => None,
            i => Some(i - 1),
        };
        let gone = renumber_vars(&mut x, "L1", &map);
        assert_eq!(gone, ["L1:1.c", "L1:1.t=1:2", "L1:1.c", "L1:1.t"]);
        assert_eq!(
            x,
            json!({
                "optimize": {"vars": [{"name": "L1:0.c"}, {"name": "L1:1.k"}, {"name": "L2:1.c"},
                    {"name": "L1.tilt/0"}]},
                "swap": {"vars": ["L1:1.t"]},
                "tolerance": {"compensators": ["L1:1.t"]},
                "t2": {},
                "t3": {"compensators": "L1:1.t=-1:1"},
            })
        );
    }
}
