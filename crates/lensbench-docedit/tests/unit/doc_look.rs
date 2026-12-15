//! 試験の補助: 開いた文書（[`lensbench_project::Project`]）を要素の並び・状態の値として読む（組合せの読み口の
//! `elems`・`state_air`・`state_edit` などに当たるもの。組合せを使わずに文書を確かめる）

use lensbench_docedit::combo::prelude::*;
use lensbench_docedit::combo::{Block, ElemKind};
use lensbench_project::Project;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub(super) fn root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// 試験の材料のフォルダ
pub(super) fn glass() -> Vec<PathBuf> {
    vec![root().join("tests/glass")]
}

/// .zmx を開いた文書（[`lensbench_docedit::combo_from::zmx_doc`]）
pub(super) fn zmx(f: &Path, glass: &[PathBuf]) -> Project {
    lensbench_docedit::combo_from::zmx_doc(f, glass, &[])
        .unwrap_or_else(|e| panic!("{}: {e:?}", f.display()))
        .0
}

/// 要素: ブロックの id、後の空気の id（無ければ空）と要素
pub(super) struct Elem {
    pub(super) id: String,
    pub(super) air: String,
    /// 後の空気の厚さ（無ければ 0）
    pub(super) air_t: f64,
    pub(super) pick: Block,
    /// 下書きの種類（欄で書けなければ Raw）
    pub(super) kind: ElemKind,
}

/// 要素の並び（最上位の並びと群の中を文書の順に。群の最後の要素の後の空気は群の後の空気。BS の口の先は入らない。
/// 前の絞り＝id の無い絞りと検出器は要素でない）。組合せの要素の並びと同じ
pub(super) fn elems(p: &Project) -> Vec<Elem> {
    fn flat<'a>(bs: &'a [Block], out: &mut Vec<&'a Block>) {
        for b in bs {
            match b {
                Block::Group { blocks, .. } => flat(blocks, out),
                _ => out.push(b),
            }
        }
    }
    let mut seq = Vec::new();
    flat(&p.blocks, &mut seq);
    let mut out = Vec::new();
    for (i, b) in seq.iter().enumerate() {
        let lead = matches!(b, Block::Stop { .. }) && b.id().is_empty();
        if matches!(b, Block::Air { .. } | Block::Detector { .. }) || lead {
            continue;
        }
        let (air, air_t) = match seq.get(i + 1) {
            Some(Block::Air { id, t, .. }) => (id.clone(), *t),
            _ => (String::new(), 0.0),
        };
        let (pick, raw) =
            lensbench_docedit::combo_from::draft_of(&serde_json::to_value(b).unwrap()).unwrap();
        out.push(Elem {
            id: b.id().to_string(),
            air,
            air_t,
            kind: if raw { ElemKind::Raw } else { pick.kind() },
            pick,
        });
    }
    out
}

/// 要素の種類の並び
pub(super) fn kinds(p: &Project) -> Vec<ElemKind> {
    elems(p).iter().map(|e| e.kind).collect()
}

/// 要素の並びに、まるごとの取り込み・ブロックのままの要素が無い（要素に分かれた）
pub(super) fn split_up(p: &Project) -> bool {
    !kinds(p)
        .iter()
        .any(|k| matches!(k, ElemKind::ZmxRange | ElemKind::Raw))
}

/// 状態 n の、id の項目 key
pub(super) fn state_item<'a>(p: &'a Project, n: &str, id: &str, key: &str) -> Option<&'a Value> {
    p.states.iter().find(|s| s.name == n)?.set.get(id)?.get(key)
}

/// 要素 e の後の空気の、状態 n の厚さ（状態に値が無ければ None）
pub(super) fn state_air(p: &Project, e: &Elem, n: &str) -> Option<f64> {
    if e.air.is_empty() {
        return None;
    }
    state_item(p, n, &e.air, "t")?.as_f64()
}

/// 要素 e の、状態 n で変えた面 surface の値 field（基本の上書きと違う値だけ）
pub(super) fn state_edit(
    p: &Project,
    e: &Elem,
    n: &str,
    surface: usize,
    field: &str,
) -> Option<Value> {
    let list = state_item(p, n, &e.id, "surface_edits")?;
    let own = list
        .as_array()?
        .iter()
        .flat_map(|x| lensbench_docedit::combo_tree::edit_items(x).unwrap_or_default())
        .find(|(s, f, _)| *s == surface && f == field)?
        .2;
    let num = |v: &Value| v.as_f64();
    let base = e.pick.base_edit(surface, field);
    let same = match (&base, &own) {
        (Some(a), b) if num(a).is_some() => num(a) == num(b),
        (b, a) => b.as_ref() == Some(a),
    };
    (!same).then_some(own)
}

/// 状態 n が系の値を変えるか
pub(super) fn has_state_sys(p: &Project, n: &str) -> bool {
    p.states.iter().any(|s| s.name == n && !s.system.is_empty())
}

/// 文書を展開した系（相対パスは dir から）
pub(super) fn system(p: &Project, dir: &Path, glass: &[PathBuf]) -> lensbench_core::system::System {
    let env = lensbench_project::Env::in_dir(dir, glass, None);
    lensbench_project::expand(p, &env, &Default::default())
        .unwrap()
        .system
}

/// 要素だけの並び
pub(super) fn picks(p: &Project) -> Vec<Block> {
    elems(p).into_iter().map(|e| e.pick).collect()
}

/// 文書 p のブロック id を要素 k のブロックに置き換えた文書
pub(super) fn put(p: &Project, id: &str, k: &Block) -> Project {
    let with: Block = serde_json::from_value(k.block(id)).unwrap();
    lensbench_project::doc_ops::apply(
        p,
        &[lensbench_project::doc_ops::DocOp::ReplaceBlock {
            block: id.to_string(),
            with: Box::new(with),
        }],
    )
    .unwrap()
}

/// 要素（id と要素）の後に空気（id と厚さ）を置いたブロックの並びと、状態 states の、開いた文書（EPD 10 mm）
pub(super) fn doc_of(elems: &[(&str, &Block, &str, f64)], states: Value) -> Project {
    let mut blocks = Vec::new();
    for (id, k, air, t) in elems {
        blocks.push(k.block(id));
        let mut a = serde_json::json!({ "type": "air", "t": t });
        if !air.is_empty() {
            a["id"] = serde_json::json!(air);
        }
        blocks.push(a);
    }
    let v = serde_json::json!({
        "wavelengths": [{ "um": 0.5876 }],
        "aperture": { "type": "epd", "value": 10 },
        "blocks": blocks,
        "states": states,
    });
    lensbench_docedit::doc_open::open(&v, &root()).unwrap()
}
