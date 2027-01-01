//! 状態で外した面の上書きを、中身の値で書き足す。
//!
//! 状態の `set` の `surface_edits` は基本の並びを丸ごと置き換えるので、基本の上書きを書かなければ、その状態の面は中身
//! （面の並び・カタログの品・.zmx）の値に戻る。値が文書に無いので、状態の値を並べて見せる側（GUI）はそのままでは扱えない。
//! ここで、その値を状態の並びの頭に書く。系は変わらない（元から状態に書いてある値は後に当たるので、そちらが効く）。

use crate::model::{Block, LensSource};
use crate::value_at::FaceAt;
use crate::{Env, ExpandOpts, Expansion, Project, SurfaceEdit};
use serde_json::{json, Map, Value};

/// 上書き 1 項目の住所: 座標ブレークか、面の番号、鍵
type At = (bool, usize, String);

/// 上書きの並びの項目。半径と曲率は同じ値
fn keys(edits: &[SurfaceEdit]) -> Vec<(At, &Value)> {
    let one = |k: &str| if k == "c" { "radius" } else { k }.to_string();
    (edits.iter())
        .flat_map(|e| e.set.iter().map(move |(k, v)| (e, k, v)))
        .map(|(e, k, v)| ((e.coordbrk, e.surface, one(k)), v))
        .collect()
}

/// 面の並びを直接書いたブロックの、面の行（JSON）
fn rows(b: &Block) -> Option<Vec<Value>> {
    // 反転して置いた玉は面の順と符号が変わるので、展開した系から読む
    if matches!(b, Block::Lens { reversed: true, .. }) {
        return None;
    }
    let list = match b {
        Block::Surfaces { surfaces, .. } => surfaces,
        Block::Lens {
            source: LensSource::Surfaces { surfaces },
            ..
        } => surfaces,
        _ => return None,
    };
    list.iter().map(|s| serde_json::to_value(s).ok()).collect()
}

fn is_empty(v: &Value) -> bool {
    v.as_array().is_some_and(Vec::is_empty)
}

/// 面の行 row の鍵 key の値を、上書きの `set` の形で。base は基本の上書きの値、last はブロックの最後の行か。上書きで
/// 書けない値は None
fn row_value(row: &Value, key: &str, base: &Value, last: bool) -> Option<Map<String, Value>> {
    let has = |k: &str| row.get(k).filter(|v| !v.is_null()).cloned();
    // 最後の行の後ろの間隔は、行の値と次のブロックの空気の和。上書きは和を丸ごと替えるので、行の値は書けない
    if key == "t" && last {
        return None;
    }
    // 理想レンズなど（`action`）の面の種類は `shape` で書けない（書くと標準面になる）
    if (key == "shape" || key == "asph" && is_empty(base)) && has("action").is_some() {
        return None;
    }
    let (k, v) = match key {
        "radius" => match has("c") {
            Some(c) => ("c", c),
            None => ("radius", has("radius").unwrap_or_default()),
        },
        "t" => ("t", has("t").unwrap_or(json!(0.0))),
        "nd" | "vd" | "dpgf" => {
            let of = ["n", "v", "dpgf"][["nd", "vd", "dpgf"]
                .iter()
                .position(|n| *n == key)
                .unwrap_or(0)];
            (key, row["medium"].get(of).cloned().unwrap_or(json!(0.0)))
        }
        // 空の asph は面の種類を変える上書き
        "asph" if is_empty(base) => match has("asph") {
            Some(_) => ("asph", json!([])),
            None => ("shape", has("shape").unwrap_or_default()),
        },
        "toroid" => {
            let x = |k: &str| Some(json!({ k: row["toroid"].get(k)? }));
            let v = x("cx").or_else(|| x("radius_x"));
            ("toroid", v.unwrap_or_default())
        }
        "biconic" => (
            "biconic",
            crate::surface_edit::biconic_set(has("biconic").unwrap_or_default()),
        ),
        "zernike" => (
            "zernike",
            crate::surface_edit::zernike_set(has("zernike").unwrap_or_default()),
        ),
        "action" => (
            "action",
            crate::surface_edit::action_set(has("action").unwrap_or_default()),
        ),
        "figure_error" => (
            "figure_error",
            crate::surface_edit::figure_set(has("figure_error").unwrap_or_default()),
        ),
        "coordinate_break" => {
            let mut v = json!({ "decenter": [0.0, 0.0], "tilt": [0.0, 0.0, 0.0], "order": 0 });
            for (k, x) in row["coordinate_break"].as_object().into_iter().flatten() {
                v[k] = x.clone();
            }
            ("coordinate_break", v)
        }
        k => (k, has(k).unwrap_or_default()),
    };
    Some(Map::from_iter([(k.to_string(), v)]))
}

/// 基本の上書き base の項目のうち、状態の並び own に無いもの
fn missing<'a>(base: &'a [SurfaceEdit], own: &[SurfaceEdit]) -> Vec<(At, &'a Value)> {
    let own = keys(own);
    let has = |at: &At| own.iter().any(|(k, _)| k == at);
    let mut out = keys(base);
    // 空の asph（面の種類を変える上書き）の中身の値は shape で書く
    // モデルガラスの数は、状態の媒質が替える
    let by = |at: &At, v: &Value| match at.2.as_str() {
        "asph" if is_empty(v) => Some("shape"),
        "nd" | "vd" | "dpgf" => Some("medium"),
        _ => None,
    };
    out.retain(|(at, v)| !has(at) && !by(at, v).is_some_and(|k| has(&(at.0, at.1, k.to_string()))));
    // 媒質も外れていれば、数は中身の媒質に含まれる
    let media: Vec<_> = (out.iter())
        .filter(|(at, _)| at.2 == "medium")
        .map(|(at, _)| (at.0, at.1))
        .collect();
    out.retain(|(at, _)| {
        !matches!(at.2.as_str(), "nd" | "vd" | "dpgf") || !media.contains(&(at.0, at.1))
    });
    out
}

/// ブロック id の基本の上書き
fn base_edits<'a>(p: &'a Project, id: &str) -> Option<&'a [SurfaceEdit]> {
    let b = crate::doc_ops::find_block(&p.blocks, id)?;
    b.faces().map(|f| f.surface_edits.as_slice())
}

/// 基本の上書きを外した状態があるか（[`spell_out`] が要るか）
pub fn drops_edits(p: &Project) -> bool {
    p.states.iter().flat_map(|s| &s.set).any(|(id, set)| {
        let own = set.get("surface_edits").cloned();
        let own = own.and_then(|v| serde_json::from_value::<Vec<SurfaceEdit>>(v).ok());
        match (base_edits(p, id), own) {
            (Some(base), Some(own)) => !missing(base, &own).is_empty(),
            _ => false,
        }
    })
}

/// 基本の上書きを外している状態に、外した項目の中身の値を書き足した文書。外した状態が無ければ None。値の分からない項目
/// （組めない系・状態の経路が通らない面など）は書かずに残す
pub fn spell_out(p: &Project, env: &Env) -> Option<Project> {
    let mut out = p.clone();
    let mut wrote = false;
    for (n, st) in p.states.iter().enumerate() {
        // その状態の系（ピックアップは当てない）。面の並びを直接書いたブロックだけなら組まない
        let bare = {
            let mut q = p.clone();
            q.states[n].picks.clear();
            // 上書きは基本の向きの番号と値なので、向きを変えずに読む
            for set in q.states[n].set.values_mut() {
                set.remove("reversed");
            }
            q.with_state(&st.name)
        };
        let Ok(bare) = bare else { continue };
        let mut built: Option<Option<Expansion>> = None;
        for (id, set) in &st.set {
            let Some(own) = set.get("surface_edits") else {
                continue;
            };
            let Ok(own) = serde_json::from_value::<Vec<SurfaceEdit>>(own.clone()) else {
                continue;
            };
            let b = crate::doc_ops::find_block(&bare.blocks, id);
            let (Some(base), Some(b)) = (base_edits(p, id), b) else {
                continue;
            };
            let rows = rows(b);
            let mut add = Vec::new();
            for ((cb, surface, key), v) in missing(base, &own) {
                let set = match &rows {
                    Some(rows) => (rows.iter().enumerate())
                        .filter(|(_, r)| {
                            r.get("coordinate_break").is_some_and(|c| !c.is_null()) == cb
                        })
                        .nth(surface)
                        .and_then(|(i, r)| row_value(r, &key, v, i + 1 == rows.len())),
                    None if cb => None,
                    None => {
                        let x = built.get_or_insert_with(|| {
                            crate::expand(&bare, env, &ExpandOpts::default()).ok()
                        });
                        let read = |surface: usize, field: &str| {
                            let at = FaceAt {
                                block: id.clone(),
                                surface,
                                field: field.into(),
                                index: None,
                            };
                            let x = x.as_ref()?;
                            crate::state_picks::face_value(x, &at).ok().flatten()
                        };
                        // 最後の面の間隔は次のブロックの空気との和なので書かない（[`row_value`] と同じ）
                        let v = (key != "t" || read(surface + 1, "t").is_some())
                            .then(|| read(surface, &key))
                            .flatten();
                        v.map(|v| Map::from_iter([(key, v)]))
                    }
                };
                // 上書きで書けない値は書かない
                let ok = |s: &Map<String, Value>| {
                    crate::surface_edit::set_to_fields(s, cb, crate::surface_edit::Signs::SAME)
                        .is_ok()
                };
                if let Some(set) = set.filter(ok) {
                    add.push(SurfaceEdit {
                        surface,
                        coordbrk: cb,
                        set,
                    });
                }
            }
            if add.is_empty() {
                continue;
            }
            add.extend(own);
            let to = out.states[n].set.get_mut(id);
            if let (Some(to), Ok(v)) = (to, serde_json::to_value(add)) {
                to.insert("surface_edits".into(), v);
                wrote = true;
            }
        }
    }
    wrote.then_some(out)
}
