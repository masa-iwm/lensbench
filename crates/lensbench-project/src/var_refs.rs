//! 設計の設定（`design` の最適化・公差・差し替え探索・ズーム）の中で、ブロックを名前で指す所を、id を変える・面の
//! 番号を付け替えるときに一緒に直す。
//!
//! 直すのは文字の値で、ブロックの住所の変数の名前（`L1:0.c`・`A3.t`・`L1.decenter/0`・`G1.shift`、範囲つきの
//! `L1:0.c=-0.1:0.1` も）と、id そのもの（差し替えの所の `block`・公差の玉の名前など）。見るのは名前を持つ欄だけ
//! （[`map_names`]）。面の番号を持つのは `ブロック:面.種類`・`ブロック:面` の形だけ（面は座標ブレークを除いて 0 から。マニュアルの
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

/// 変数・面の名前 s が id のブロックの面（`id:面.種類`・`id:面`・`id:面:back`）を指すなら、面の番号を map で付け替えた名前（Some(None) は面が
/// 無くなった）。指さなければ None
pub fn renumber_name(
    s: &str,
    id: &str,
    map: &dyn Fn(usize) -> Option<usize>,
) -> Option<Option<String>> {
    let (lead, body, tail) = parts(s);
    let rest = body.strip_prefix(id)?.strip_prefix(':')?;
    let (i, kind) = rest.split_at(rest.find([':', '.']).unwrap_or(rest.len()));
    let i: usize = i.parse().ok()?;
    Some(map(i).map(|j| format!("{lead}{id}:{j}{kind}{tail}")))
}

/// 変数・面の名前 s が id のブロックの面を指すなら、面の番号を to の (ブロックの id, 面の番号) に替えた名前（Some(None) は to が
/// 決められない）。指さなければ None
pub(crate) fn move_name(
    s: &str,
    id: &str,
    to: &dyn Fn(usize) -> Option<(String, usize)>,
) -> Option<Option<String>> {
    let (lead, body, tail) = parts(s);
    let rest = body.strip_prefix(id)?.strip_prefix(':')?;
    let (i, kind) = rest.split_at(rest.find([':', '.']).unwrap_or(rest.len()));
    let i: usize = i.parse().ok()?;
    Some(to(i).map(|(b, j)| format!("{lead}{b}:{j}{kind}{tail}")))
}

/// 名前を値に持つ欄（変数・パラメータの名前、差し替えの所のブロック、メリットファンクションの項の面）。`param` は
/// カンマ区切りの並び
const NAME_KEYS: [&str; 6] = ["name", "block", "param", "surf", "to", "from"];
/// 名前の文字を並べる欄（変数の並び。項目がオブジェクトなら [`NAME_KEYS`] の欄を見る）。公差の補償子
/// `compensators` は 1 つだけの文字でも書ける。`surfaces` はガラスの置き換え・非球面の探索の面
const LIST_KEYS: [&str; 5] = ["vars", "state_vars", "params", "compensators", "surfaces"];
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

/// 設計の設定 x の中の取り込み id の群の変数（`id.groups/i/…`）の番号を map（前の番号 → 後の番号、None は消した群）で
/// 付け替える。消した群の変数は外し、その名前を返す
pub fn renumber_group_vars(x: &mut Value, id: &str, map: &[Option<usize>]) -> Vec<String> {
    map_names(x, &|s| {
        let (lead, body, tail) = parts(s);
        let item = body.strip_prefix(id)?.strip_prefix('.')?;
        crate::refs::regroup_item(item, map)
            .map(|x| x.map(|item| format!("{lead}{id}.{item}{tail}")))
    })
}
