//! ズームカーブの結果を文書の状態に入れる: 解いた状態ごとに、変数の値をその状態の値（`states[].set`）にする

use std::collections::BTreeMap;

use lensbench_engine::session::views::{ZoomPoint, ZoomView};
use lensbench_gui_base::i18n::trf;
use lensbench_project::doc_ops::{find_block, DocOp};
use lensbench_project::value_at::ValueAt;
use lensbench_project::{Block, Project};
use serde_json::{json, Map, Value};

use lensbench_gui_model::run_set::names::Sys;

/// 文書の値の置き場: ブロックの id と項目の名前
type Item = (String, &'static str);

/// 結果 r を文書 t の状態に書く操作。書けない所が 1 つでもあれば理由（一部の状態・変数だけが入ることは無い）。
/// 変数はブロックの名前だけで引く: 面の番号は見ている状態で指す先が変わる（要素を外した状態など）ので使わない
/// （変数の名前は解く前に [`crate::app`] の `sync_var_names` がブロックの名前に直す）
pub(crate) fn apply_ops(t: &Project, sys: &Sys, r: &ZoomView) -> Result<Vec<DocOp>, String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn view(vars: &[&str], path: Value) -> ZoomView {
        serde_json::from_value(json!({
            "quantity": "efl", "merit_kind": "spot", "vars": vars, "path": path,
            "warnings": [], "notes": [],
        }))
        .unwrap()
    }

    fn point(state: Option<&str>, x: &[(&str, f64)]) -> Value {
        let mut p = json!({
            "pos": 0.0, "state": state, "target": null, "merit": 0.0, "stop": "converged",
            "error": null, "iterations": 1,
        });
        for (k, v) in x {
            p[*k] = json!(v);
        }
        p
    }

    /// 玉 2 枚と、その後ろの空気。状態 a・b
    fn doc() -> (Project, Sys) {
        let lens = |id: &str| {
            json!({"type": "lens", "id": id, "source": {"surfaces": [
                {"radius": 50.0, "t": 3.0, "medium": "N-BK7"}, {"radius": -50.0}]}})
        };
        let t = Project::from_json(
            &json!({
                "format": "lensbench-project", "format_version": 2,
                "wavelengths": [{"um": 0.55}], "aperture": {"type": "epd", "value": 4},
                "fields": {"type": "angle", "points": [[0, 0]]},
                "blocks": [lens("L1"), {"type": "air", "id": "d1", "t": 5.0}, lens("L2"), {"type": "air", "id": "back", "t": 40.0}],
                "states": [{"name": "a"}, {"name": "b"}],
            })
            .to_string(),
        )
        .unwrap();
        let mut airs = vec![None; 6];
        airs[2] = Some("d1".to_string());
        airs[4] = Some("back".to_string());
        (
            t,
            Sys {
                airs,
                ..Default::default()
            },
        )
    }

    fn run(t: &Project, sys: &Sys, r: &ZoomView) -> Result<Project, String> {
        let ops = apply_ops(t, sys, r)?;
        lensbench_project::doc_ops::apply(t, &ops)
    }

    /// 間隔は状態ごとの空気の値になる（間の点は入れない、基本の値は変わらない）
    #[test]
    fn gaps_go_into_the_states() {
        let (t, sys) = doc();
        let r = view(
            &["d1.t", "back.t"],
            json!([
                point(Some("a"), &[("d1.t", 6.0), ("back.t", 41.0)]),
                point(None, &[("d1.t", 6.5), ("back.t", 41.5)]),
                point(Some("b"), &[("d1.t", 7.0), ("back.t", 42.0)]),
            ]),
        );
        let p = run(&t, &sys, &r).unwrap();
        let set = |k: usize| json!(p.states[k].set);
        assert_eq!(set(0), json!({"d1": {"t": 6.0}, "back": {"t": 41.0}}));
        assert_eq!(set(1), json!({"d1": {"t": 7.0}, "back": {"t": 42.0}}));
        assert!(matches!(&p.blocks[1], Block::Air { id, t, .. } if id == "d1" && *t == 5.0));
    }

    /// 書けない結果は理由を返す: 面の半径、面の番号の名前（指す先が状態で変わる）、鏡の後の間隔、2 度通る空気、無い状態、解けなかった状態、ピックアップの値
    #[test]
    fn values_a_state_cannot_hold_are_refused() {
        let (t, sys) = doc();
        let one = |state: &str, name: &str, x: f64| {
            view(&[name], json!([point(Some(state), &[(name, x)])]))
        };
        assert!(run(&t, &sys, &one("a", "back.t", 41.0)).is_ok());
        assert!(run(&t, &sys, &one("a", "1.r", 60.0)).is_err());
        assert!(run(&t, &sys, &one("a", "4.t", 41.0)).is_err());
        assert!(run(&t, &sys, &one("a", "back.t", -41.0)).is_err());
        assert!(run(&t, &sys, &one("c", "back.t", 41.0)).is_err());
        let mut twice = sys.clone();
        twice.airs[5] = Some("back".into());
        assert!(run(&t, &twice, &one("a", "back.t", 41.0)).is_err());
        let mut failed = one("a", "back.t", 41.0);
        failed.path[0].error = Some("no ray".into());
        assert!(run(&t, &sys, &failed).unwrap_err().contains("no ray"));
        let mut v = json!(t);
        v["states"][1]["picks"] = json!([{"to": {"block": "back", "item": "t"}, "scale": 2.0}]);
        let picked = Project::from_json(&v.to_string()).unwrap();
        assert!(run(&picked, &sys, &one("a", "back.t", 41.0)).is_ok());
        assert!(run(&picked, &sys, &one("b", "back.t", 41.0)).is_err());
    }
}
