//! ビームスプリッターの口 B・C・D の先の並び（分岐）

use lensbench_docedit::beam_doc::elem_types;
use lensbench_docedit::elem::MirrorData;
use lensbench_docedit::port_edit::ends;

use super::*;

/// 口の先の並びの名前（訳の鍵。口 B・C・D の順）
pub const PORT_NAMES: [&str; 3] = [
    n_("Beyond port B (transmitted)"),
    n_("Beyond port C (reflected)"),
    n_("Beyond port D (returning reflection)"),
];

/// 口の先に足せる要素
pub const ARM: [ElemKind; 7] = [
    ElemKind::Lens,
    ElemKind::Plate,
    ElemKind::Mirror,
    ElemKind::Stop,
    ElemKind::Aperture,
    ElemKind::Splitter,
    ElemKind::Prism,
];

/// 口の先の並び
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Port {
    /// 口から最初の要素まで（要素が無ければ像面まで）
    pub air: f64,
    /// 要素の札と id（id の無い要素は空で、消せない）
    pub items: Vec<(String, String)>,
    /// 往路を戻る鏡で終わる（後ろに足せない）
    pub back: bool,
    /// 合流か分岐した BS で終わる（合流を足せない）
    pub ends: bool,
}

/// 口の先の並び list
pub fn port_of(list: &[Block]) -> Port {
    let items = list.iter().filter(|b| !matches!(b, Block::Air { .. }));
    Port {
        air: match list.first() {
            Some(Block::Air { t, .. }) => *t,
            _ => 0.0,
        },
        items: items.map(|b| (label(b), b.id().to_string())).collect(),
        back: matches!(list.last(), Some(Block::Mirror { back: true, .. })),
        ends: ends(list),
    }
}

/// 口の先の要素の札（往路を戻る鏡は「戻る」を添える）
fn label(b: &Block) -> String {
    let v = serde_json::to_value(b).unwrap_or_default();
    let Ok(mut p) = lensbench_docedit::doc_from::block_of(&v) else {
        return b.id().to_string();
    };
    *p.id_mut() = b.id().to_string();
    let l = p.label();
    if matches!(b, Block::Mirror { back: true, .. }) {
        trf("{} (returns)", &[&l])
    } else {
        l
    }
}

/// 腕の端に足す要素（鏡は光軸に垂直で往路を戻る）
pub fn arm_end(kind: ElemKind) -> Block {
    let mut e = Block::new(kind);
    if kind == ElemKind::Mirror {
        e.set_mirror_tilt([0.0; 2]);
        e.set_mirror(MirrorData {
            back: true,
            ..e.mirror()
        });
    }
    e
}

/// 文書の BS の id（合流の先に選べる物）
pub fn splitters(p: &Project) -> Vec<String> {
    elem_types(p)
        .into_iter()
        .filter(|(_, t)| t == "splitter")
        .map(|(id, _)| id)
        .collect()
}
