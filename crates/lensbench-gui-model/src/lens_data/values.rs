//! 面の値の変更を、文書の操作にする（要素で組んだ系）。順は [`route`] → `FaceMap::to_air` → [`write_ops`]。
//! 文書は借りて読むだけで、当てるのは呼ぶ側

use std::collections::BTreeSet;

use lensbench_docedit::block_read::BlockRead;
use lensbench_docedit::doc_edit::{face_doc, face_ops, find_block};
use lensbench_docedit::elem::ElemKind;
use lensbench_docedit::face_edit::{FaceEdit, FaceMap, FaceWrite};
use lensbench_docedit::gui_view::GuiView;
use lensbench_gui_base::i18n::tr;
use lensbench_project::doc_ops::{diff, DocOp};
use lensbench_project::Project;
use serde_json::{Map, Value};

use super::{solved_reason, Biconic, Row, Zern};

/// 経路に沿った要素 k の種類（文書 doc のブロックから）
pub fn kind_in<'a>(doc: &'a Project, map: &'a FaceMap) -> impl Fn(usize) -> Option<ElemKind> + 'a {
    move |k| find_block(&doc.blocks, map.ids.get(k)?).map(|b| b.elem_kind())
}

/// 面 j の値 fields（面の上書きの JSON の形）の当て先（ソルブ・ピックアップで決まる値は断る）
pub fn route(
    doc: &Project,
    map: &FaceMap,
    rows: &[Row],
    j: usize,
    mut fields: Map<String, Value>,
) -> Result<(Vec<FaceWrite>, FaceEdit), String> {
    with_shape(rows.get(j), &mut fields)?;
    with_x_section(rows.get(j), &mut fields);
    let solved = |row: usize, k: &str| solved_reason(rows.get(row)?, k);
    map.route(j, fields, &solved, &kind_in(doc, map))
}

/// 面 row の種類を Zernike・バイコーニック・回折の面に替える変更 fields に、形の値（[`Row::set_type`]）を足す
fn with_shape(row: Option<&Row>, fields: &mut Map<String, Value>) -> Result<(), String> {
    let (Some(r), Some(t)) = (row, fields.get("type").and_then(Value::as_str)) else {
        return Ok(());
    };
    if t == r.typ {
        return Ok(());
    }
    let mut r = r.clone();
    r.set_type(t)?;
    let zern = r.zern.iter().flat_map(Zern::fields);
    let phase = r.phase.iter().flat_map(|p| p.fields(&r.typ));
    for (k, v) in zern
        .chain(r.bic.iter().flat_map(Biconic::fields))
        .chain(phase)
    {
        fields.entry(k).or_insert(v);
    }
    Ok(())
}

/// x の向きの断面を別に持つ変更（`bic_free` が true）を、断面の値に直す（今の断面、無ければ y の向きの値から。文書に
/// 書けるのは値だけで、値が無いと組み直したときに y と同じ面に戻る）
fn with_x_section(row: Option<&Row>, fields: &mut Map<String, Value>) {
    let Some((r, b)) = row.and_then(|r| Some((r, r.bic.as_ref()?))) else {
        return;
    };
    if fields.get("bic_free") == Some(&Value::Bool(true)) {
        fields.remove("bic_free");
        let [c, k] = b.x_section(r);
        fields.entry("bic_cx").or_insert(c.into());
        fields.entry("bic_kx").or_insert(k.into());
    }
}

/// 面の値の変更を文書に当てる操作
#[derive(Debug, Clone, PartialEq)]
pub struct ValueOps {
    pub ops: Vec<DocOp>,
    /// 自分の系の値を使う状態の並び（`GuiView::sys_own`）も替えるなら、その後の並び
    pub sys_own: Option<BTreeSet<String>>,
    /// 当てた後も、行と要素の対応・ほかの行の値が今の行のままか
    pub same_rows: bool,
}

/// 当て先 writes を、文書 doc（見せ方 gui）の操作にする。ブロックの操作にならない当て先（物体距離・前の絞りの後の間隔・
/// 要素の分け直し）は、写しに当てた差で。どちらにもできない形は断る
pub fn write_ops(
    doc: &Project,
    gui: &GuiView,
    map: &FaceMap,
    rows: &[Row],
    writes: &[FaceWrite],
) -> Result<ValueOps, String> {
    let state = gui.state.as_deref();
    let same_rows = keeps_rows(map, rows, writes);
    if let Some(ops) = face_ops(&gui.on_path(doc), &map.ids, &map.counts(), state, writes) {
        return Ok(ValueOps {
            ops: ops?,
            sys_own: None,
            same_rows,
        });
    }
    let locked = |id: &str| gui.is_locked(id);
    if let Some(sd) = face_doc(doc, &map.ids, state, &gui.sys_own, &locked, writes) {
        let sd = sd?;
        return Ok(ValueOps {
            ops: diff(doc, &sd.doc())?,
            sys_own: Some(sd.sys_own),
            same_rows,
        });
    }
    Err(tr("This value cannot be changed here").into())
}

/// writes を当てた後も、行と要素の対応・間隔の向き・ほかの行の値が変わらないか。要素の分け直し・鏡にする（鏡をやめる）
/// 変更と、傾けた要素・群の中の長さの変更（後ろの間隔の空気のほかの分が変わる）では変わる。傾けた範囲の中にソルブで
/// 決まる厚みがあれば、どの変更でも（範囲の前の面の変更でも）その厚みが動きうる
fn keeps_rows(map: &FaceMap, rows: &[Row], writes: &[FaceWrite]) -> bool {
    let mirror = |k: usize| {
        let span = map.spans.get(k).copied().flatten();
        span.is_none_or(|[a, b]| (a..=b).any(|j| map.rows.get(j).is_some_and(|r| r.mirror)))
    };
    let solved = map.moved_ranges().any(|[a, b]| {
        let t = |j: usize| rows.get(j).and_then(|r| solved_reason(r, "t"));
        (a..=b).any(|j| t(j).is_some())
    });
    !solved
        && !writes.iter().any(|w| match w {
            FaceWrite::Reshape { .. } => true,
            w if map.inside_moved(w) => true,
            FaceWrite::Face { k, key, value, .. } => {
                let to_mirror =
                    |v: &Value| v.as_str().is_some_and(|g| g.eq_ignore_ascii_case("MIRROR"));
                key == "material" && (mirror(*k) || to_mirror(value))
            }
            _ => false,
        })
}
