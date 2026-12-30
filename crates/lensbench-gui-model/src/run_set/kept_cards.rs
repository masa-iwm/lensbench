//! 結果のボードのうち、保存していない変更に数える物: 場ごとの解析のカード（解析・設定・留めた条件）と、比べる相手。
//! 並び・大きさ・見せ方は見て回っただけで変わるので持たない

use std::collections::BTreeMap;

use lensbench_docedit::board::{Card, Compare, Space};
use lensbench_docedit::conditions::Conds;
use lensbench_gui_base::argform::{value_text, ArgSpec};
use lensbench_project::Project;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// カード 1 枚の数える所
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct One {
    name: String,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    params: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pin: Option<Conds>,
}

impl One {
    fn of(c: &Card, args: &dyn Fn(&str) -> Specs) -> One {
        let mut params = c.analysis.params.clone();
        if !params.is_empty() {
            drop_defaults(&mut params, &args(&c.analysis.name));
        }
        One {
            name: c.analysis.name.clone(),
            params,
            pin: c.pin.clone(),
        }
    }

    /// 並べ替えの鍵（並びの違いを数えないため）
    fn key(&self) -> (String, String) {
        let rest = serde_json::to_string(&(&self.params, &self.pin));
        (self.name.clone(), rest.unwrap_or_default())
    }
}

fn list<'a>(cards: impl IntoIterator<Item = &'a Card>, args: &dyn Fn(&str) -> Specs) -> Vec<One> {
    let mut v: Vec<One> = cards.into_iter().map(|c| One::of(c, args)).collect();
    v.sort_by_cached_key(One::key);
    v
}

/// 数える所だけのボード
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeptCards {
    /// 最初のカード（[`Space::first_cards`]）のままの場は入れない（開いて見ただけの場と、まだ開いていない場を同じにする）
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    spaces: BTreeMap<Space, Vec<One>>,
    /// 比べる相手（保存する形: 控えの名前か、重ねないなら false。変更前と比べるなら null）
    #[serde(skip_serializing_if = "Value::is_null")]
    compare: Value,
}

impl KeptCards {
    /// 文書 `p` の、開いた場ごとの解析のカード `spaces`（別の窓に出した物も）と、比べる相手から。
    /// ほかの文書と比べる選びは保存しないので、変更前と比べるのと同じにする。`args`（解析の引数の一覧）の既定と同じ値の
    /// 設定は入れない
    pub fn new<'a>(
        p: &Project,
        spaces: BTreeMap<Space, Vec<&'a Card>>,
        compare: &Compare,
        args: &dyn Fn(&str) -> Specs,
    ) -> KeptCards {
        let own = |(s, v): (Space, Vec<&'a Card>)| {
            let v = list(v, args);
            (v != list(&s.first_cards(p), args)).then_some((s, v))
        };
        KeptCards {
            spaces: spaces.into_iter().filter_map(own).collect(),
            compare: match compare {
                Compare::Before | Compare::Doc(_) => Value::Null,
                Compare::Off => Value::Bool(false),
                Compare::Keep(n) => Value::from(n.clone()),
            },
        }
    }
}

/// 解析の引数の一覧
pub type Specs = std::sync::Arc<[ArgSpec]>;

/// 既定と同じ値の設定を除く（手で既定の値を打つのと、書かないのは同じ結果になる）
pub(super) fn drop_defaults(params: &mut Map<String, Value>, specs: &[ArgSpec]) {
    let is_default = |k: &str, v: &Value| {
        let Some(s) = specs.iter().find(|s| s.name == k) else {
            return false;
        };
        let num = s.default.as_f64().is_some() && s.default.as_f64() == v.as_f64();
        !s.default.is_null() && (num || value_text(&s.default) == value_text(v))
    };
    params.retain(|k, v| !is_default(k, v));
}
