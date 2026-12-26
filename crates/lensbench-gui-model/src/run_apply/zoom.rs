//! ズームカーブの結果を文書の状態に入れる: 解いた状態ごとに、変数の値をその状態の値（`states[].set`）にする

use std::collections::BTreeMap;

use lensbench_design::views::{ZoomPoint, ZoomView};
use lensbench_gui_base::i18n::trf;
use lensbench_project::doc_ops::{find_block, DocOp};
use lensbench_project::value_at::ValueAt;
use lensbench_project::{Block, Project};
use serde_json::{json, Map, Value};

use crate::run_set::names::Sys;

/// 文書の値の置き場: ブロックの id と項目の名前
type Item = (String, &'static str);

/// 結果 r を文書 t の状態に書く操作。書けない所が 1 つでもあれば理由（一部の状態・変数だけが入ることは無い）。
/// 変数はブロックの名前だけで引く: 面の番号は見ている状態で指す先が変わる（要素を外した状態など）ので使わない
/// （変数の名前は、使う側が解く前にブロックの名前に直しておく）
pub fn apply_ops(t: &Project, sys: &Sys, r: &ZoomView) -> Result<Vec<DocOp>, String> {
    let mut ops = Vec::new();
    let items = (r.vars.iter())
        .map(|v| Ok((v.as_str(), item_of(t, sys, v)?)))
        .collect::<Result<Vec<(&str, Item)>, String>>()?;
    let moves = items.iter().any(|(_, i)| i.1 == "shift");
    for (state, pt) in solved(r)? {
        let Some(s) = t.states.iter().find(|s| s.name == state) else {
            return Err(trf("The document has no state {}", &[&state]));
        };
        let mut sets: BTreeMap<&str, Map<String, Value>> = BTreeMap::new();
        for (var, (id, field)) in &items {
            let x = (pt.extra.get(*var).and_then(Value::as_f64))
                .ok_or_else(|| trf("{} has no value in state {}", &[var, &state]))?;
            // 系の厚さは、群の移動の分を含み、鏡の後では符号が逆になる。どちらも無いときだけ空気の値と同じ
            if *field == "t" && (moves || x < 0.0 || shifted(t, &s.set)) {
                return Err(trf(
                    "{} cannot be put into the states: with moved groups or after a mirror, solve for the group shifts instead",
                    &[var],
                ));
            }
            let picked = s
                .picks
                .iter()
                .any(|p| matches!(&p.to, ValueAt::Item(i) if i.block == *id && i.item == *field));
            if picked {
                return Err(trf(
                    "{} is picked up from another state in {}",
                    &[var, &state],
                ));
            }
            (sets.entry(id).or_default()).insert(field.to_string(), json!(x));
        }
        ops.extend(sets.into_iter().map(|(id, fields)| DocOp::SetState {
            state: state.to_string(),
            block: Some(id.to_string()),
            fields,
            rows: None,
        }));
    }
    Ok(ops)
}

/// 状態の点（間の点を除く）。解けなかった状態があれば理由
fn solved(r: &ZoomView) -> Result<Vec<(&str, &ZoomPoint)>, String> {
    (r.path.iter())
        .filter_map(|p| Some((p.state.as_deref()?, p)))
        .map(|(n, p)| match &p.error {
            Some(e) => Err(trf("State {} was not solved: {}", &[&n, e])),
            None => Ok((n, p)),
        })
        .collect()
}

/// 変数 name の値の置き場: 群の移動か、id のある空気の厚さ（今の経路が 2 度通る空気は断る）
fn item_of(t: &Project, sys: &Sys, name: &str) -> Result<Item, String> {
    let no = || {
        trf(
            "{} cannot be put into the states (only group shifts and gaps)",
            &[&name],
        )
    };
    let (id, k) = name.trim().rsplit_once('.').ok_or_else(no)?;
    match (k, find_block(&t.blocks, id)) {
        ("shift", Some(Block::Group { .. })) => Ok((id.to_string(), "shift")),
        ("t", Some(Block::Air { .. }))
            if sys.airs.iter().flatten().filter(|a| *a == id).count() <= 1 =>
        {
            Ok((id.to_string(), "t"))
        }
        _ => Err(no()),
    }
}

/// 状態の値 set を当てた文書に、動いている群があるか
fn shifted(t: &Project, set: &BTreeMap<String, Map<String, Value>>) -> bool {
    fn any(v: &Value) -> bool {
        match v {
            Value::Object(o) => o
                .iter()
                .any(|(k, v)| (k == "shift" && v.as_f64().is_some_and(|x| x != 0.0)) || any(v)),
            Value::Array(a) => a.iter().any(any),
            _ => false,
        }
    }
    any(&json!(t.blocks)) || any(&json!(set))
}
