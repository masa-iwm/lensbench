//! 組合せの分岐: BS の口 B・C・D の先の要素の並び（分岐の木）、BS を通る順の経路、
//! 今の経路に沿った要素の並び。
//!
//! 組合せの要素は木になる。最上位の並びの BS が分岐を持つと、
//! その BS は並びの最後に置き、口 B（透過）・C（反射）・D（B から戻る光の反射）の先にそれぞれの並び
//! [`Branch`] を持つ。図・キー・面の表は「今の経路に沿った要素の並び」を番号で扱う（分岐が無ければ
//! 最上位の並びそのもの）。

use serde_json::{json, Value};

use crate::combo::{Air, ElemKind, Elems, Pick};

/// BS の口の先の並び
#[derive(Debug, Clone, PartialEq)]
pub struct Branch {
    /// BS の口から最初の要素までの空気のブロックの並び（要素が無ければ像面まで）
    pub(crate) lead: Vec<Air>,
    pub(crate) picks: Elems,
}

impl Default for Branch {
    fn default() -> Self {
        Branch {
            lead: vec![Air::new(20.0)],
            picks: Elems::default(),
        }
    }
}

/// 口の名前（[`Pick::ports`] の番号の順）
pub const PORTS: [&str; 3] = ["B", "C", "D"];

/// 要素の場所: 並びの中の番号と口の番号（0 = B, 1 = C, 2 = D）を交互に並べる。
/// `[i]` は最上位の i 番目、`[i, p, j]` は最上位の i 番目の BS の口 p の先の j 番目
pub type Loc = Vec<usize>;

/// 間隔（空気）の場所
#[derive(Debug, Clone, PartialEq)]
pub enum Gap {
    /// 前の絞りから最初の要素まで
    Stop,
    /// 要素の後の空気
    Air(Loc),
    /// BS（場所）の口の先の最初の空気
    Lead(Loc, usize),
}

/// 今の経路に沿った要素の 1 つ
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub loc: Loc,
    /// BS: 光が出る口（0 = B, 1 = C）
    pub port: Option<usize>,
    /// 前の間隔（無ければ動かしても前は変えない）
    pub before: Option<Gap>,
    /// 後の間隔（往路を戻る鏡は無し）
    pub after: Option<Gap>,
}

impl Pick {
    /// 分岐を持つ BS
    pub fn is_branched(&self) -> bool {
        self.kind == ElemKind::Splitter && !self.ports.is_empty()
    }
}

/// 座標ブレークの面の上書きの項目の名前の頭（surface は要素の座標ブレークだけを数えた番号。プロジェクトの
/// surface_edits の coordbrk）
pub const CB_FIELD: &str = "cb:";

/// プロジェクトの surface_edits の 1 つ e を、要素の上書き（面、名前、値）に。名前は系の面の値の名前で、座標ブレークなら
/// 頭に [`CB_FIELD`]。半径（`semi`・`mech`）は数か "auto" のまま 1 つの名前
pub fn edit_items(e: &Value) -> Result<Vec<(usize, String, Value)>, String> {
    let (i, cb) = match (e["surface"].as_u64(), e["coordinate_break"].as_u64()) {
        (Some(i), None) => (i as usize, false),
        (None, Some(i)) => (i as usize, true),
        _ => return Err("surface_edits: surface or coordinate_break".into()),
    };
    let name = |k: &str| {
        if cb {
            format!("{CB_FIELD}{k}")
        } else {
            k.to_string()
        }
    };
    let set = e["set"].as_object().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for (k, v) in &set {
        if matches!(k.as_str(), "semi" | "mech") {
            out.push((
                i,
                name(k),
                if v.is_null() {
                    json!("auto")
                } else {
                    v.clone()
                },
            ));
            continue;
        }
        let one: serde_json::Map<String, Value> = [(k.clone(), v.clone())].into_iter().collect();
        for (f, x) in lensbench_project::surface_edit::set_to_fields(&one, cb, 1.0, 1.0)? {
            out.push((i, name(&f), x));
        }
    }
    Ok(out)
}

/// 面の上書き 1 つの `set`（面の鍵で書けない値は誤り）と、座標ブレークのか
pub(crate) fn edit_set(
    e: &crate::combo::SurfEdit,
) -> Result<(bool, serde_json::Map<String, Value>), String> {
    let (cb, k) = match e.field.strip_prefix(CB_FIELD) {
        Some(k) => (true, k),
        None => (false, e.field.as_str()),
    };
    let one: serde_json::Map<String, Value> =
        [(k.to_string(), e.value.clone())].into_iter().collect();
    lensbench_project::surface_edit::fields_to_set(&one, cb, 1.0, 1.0).map(|set| (cb, set))
}

/// 面の上書きをブロックの surface_edits の JSON に（1 項目ずつ。面の鍵で書けない値は書かない。書けない値は
/// [`Pick::write_face`] が編集のときに断る）
pub fn edits_json(edits: &[crate::combo::SurfEdit]) -> Value {
    Value::Array(
        edits
            .iter()
            .filter_map(|e| {
                let (cb, set) = edit_set(e).ok()?;
                if set.is_empty() {
                    return None;
                }
                Some(if cb {
                    json!({ "coordinate_break": e.surface, "set": set })
                } else {
                    json!({ "surface": e.surface, "set": set })
                })
            })
            .collect(),
    )
}
