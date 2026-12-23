//! 差し替える所（玉か理想レンズ）の行と、設定の JSON の slots との行き来

use lensbench_gui_base::i18n::trf;
use serde_json::{json, Value};

use super::num_text;

/// 差し替える所の行
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SlotRow {
    /// 玉のブロックの id
    pub block: String,
    pub vendor: String,
    pub efl: [String; 2],
    pub dia: [String; 2],
    pub flip: bool,
    /// 候補の型番（「メーカー:型番」をカンマ区切り。空なら絞り込みで選ぶ）
    pub parts: String,
    /// 2 枚組を置く（spec の `pair`）
    pub pair: bool,
    /// 2 枚組で別の品も組む（spec の `pair.same` の逆。既定は同じ品 2 枚）
    pub mixed: bool,
    /// 2 枚組の間の空気の初期値と範囲（空は既定の 1 と 0〜10）
    pub gap: String,
    pub gap_range: [String; 2],
}

/// 所の行を spec の slots に（所の空の行は飛ばす）
pub fn slots_json(rows: &[SlotRow]) -> Result<Vec<Value>, String> {
    let mut slots = Vec::new();
    for s in rows {
        if s.block.trim().is_empty() {
            continue;
        }
        let b = s.block.trim();
        let num = |t: &str| lensbench_gui_base::num::parse_num(t, b);
        let mut f = json!({
            "efl": [num(&s.efl[0])?, num(&s.efl[1])?],
            "diameter": [num(&s.dia[0])?, num(&s.dia[1])?],
        });
        if !s.vendor.trim().is_empty() {
            f["vendor"] = json!(s.vendor.trim());
        }
        let mut o = json!({ "block": b, "filter": f, "flip": s.flip });
        let parts = parts_json(&s.parts, b)?;
        if !parts.is_empty() {
            o["parts"] = json!(parts);
        }
        if s.pair {
            let mut pr = json!({ "same": !s.mixed });
            if let Some(g) = num(&s.gap)? {
                pr["gap"] = json!(g);
            }
            let (lo, hi) = (num(&s.gap_range[0])?, num(&s.gap_range[1])?);
            if lo.is_some() || hi.is_some() {
                pr["gap_range"] = json!([lo.unwrap_or(0.0), hi.unwrap_or(10.0)]);
            }
            o["pair"] = pr;
        }
        slots.push(o);
    }
    Ok(slots)
}

/// spec の slots を行に
pub fn slot_rows(v: &Value) -> Vec<SlotRow> {
    let mut out = Vec::new();
    for s in v.as_array().into_iter().flatten() {
        let f = &s["filter"];
        let two = |a: &Value| [num_text(&a[0]), num_text(&a[1])];
        let pr = &s["pair"];
        out.push(SlotRow {
            block: s["block"].as_str().unwrap_or_default().into(),
            vendor: f["vendor"].as_str().unwrap_or_default().into(),
            efl: two(&f["efl"]),
            dia: two(&f["diameter"]),
            flip: s["flip"].as_bool().unwrap_or(false),
            parts: parts_text(&s["parts"]),
            pair: pr.is_object(),
            mixed: pr["same"].as_bool() == Some(false),
            gap: num_text(&pr["gap"]),
            gap_range: if pr["gap_range"].is_array() {
                two(&pr["gap_range"])
            } else {
                Default::default()
            },
        });
    }
    out
}

/// 候補の型番の欄（「メーカー:型番, …」）を spec の parts に
pub(super) fn parts_json(t: &str, block: &str) -> Result<Vec<Value>, String> {
    t.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| match x.split_once(':') {
            Some((v, q)) if !v.trim().is_empty() && !q.trim().is_empty() => {
                Ok(json!({ "vendor": v.trim(), "part": q.trim() }))
            }
            _ => Err(trf(
                "{}: write candidate parts as Vendor:Part separated by commas: {}",
                &[&block, &x],
            )),
        })
        .collect()
}

/// spec の parts を欄の文字に
fn parts_text(v: &Value) -> String {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|x| {
            format!(
                "{}:{}",
                x["vendor"].as_str().unwrap_or_default(),
                x["part"].as_str().unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}
