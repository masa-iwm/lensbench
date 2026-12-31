//! 編集の口（DocEdit）: 面の表の値の変更を、文書（型つきのプロジェクト）の操作にする。組合せを書き換えずに、
//! 文書のブロックの写しに書いて、変わった項目を [`DocOp`] で返す（当てるのは `doc_ops::apply` の 1 か所）。
//!
//! 操作にできない変更（物体面・像面、要素の分け直し、状態を選んでいるときの間隔など）は `None` で、呼ぶ側が
//! 前の当て方（組合せの写しに当てて差を取る）に回す

use crate::elem::prelude::*;
use crate::elem::Block;
use crate::face_edit::FaceWrite;
use crate::face_items::{is_figure, FIGURE};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::Project;
use serde_json::{Map, Value};

mod figure;
use figure::figure_ops;

/// 並び blocks の中の id のブロック（群・BS の口の先も）
pub fn find_block<'x>(blocks: &'x [Block], id: &str) -> Option<&'x Block> {
    if id.is_empty() {
        return None;
    }
    for b in blocks {
        if b.id() == id {
            return Some(b);
        }
        let kids: Vec<&Vec<Block>> = match b {
            Block::Group { blocks, .. } => vec![blocks],
            Block::Splitter { spec, .. } => vec![&spec.ports.b, &spec.ports.c, &spec.ports.d],
            _ => Vec::new(),
        };
        if let Some(x) = kids.into_iter().find_map(|k| find_block(k, id)) {
            return Some(x);
        }
    }
    None
}

/// 中に並びを持つブロック（群・分岐した BS）
pub(crate) fn nested(b: &Block) -> bool {
    match b {
        Block::Group { .. } => true,
        Block::Splitter { spec, .. } => !spec.ports.is_empty(),
        _ => false,
    }
}

/// 文書 p の要素 id の基本のブロック（状態は当てない）の要素。無い・要素にできなければ None
pub fn pick_in(p: &Project, id: &str) -> Option<Block> {
    let b = find_block(&p.blocks, id)?;
    crate::doc_from::block_of(&serde_json::to_value(b).ok()?).ok()
}

/// id のブロックの後の空気: 空気（無ければ None）と、空気を置く・指す前のブロックの id
pub(crate) type AirAfter<'x> = (Option<&'x Block>, &'x str);

/// 並び blocks の中で id のブロックのすぐ後の空気（群・BS の口の先も）。群の最後のブロックの後の空気は群の後の
/// 空気（入れ子の群ではいちばん外の群まで。マルチコンフィグの表と組合せの読み方）。ブロックが無ければ None
pub(crate) fn air_after<'x>(blocks: &'x [Block], id: &str) -> Option<AirAfter<'x>> {
    let next = |i: usize| blocks.get(i + 1).filter(|a| matches!(a, Block::Air { .. }));
    for (i, b) in blocks.iter().enumerate() {
        if b.id() == id {
            return Some((next(i), b.id()));
        }
        match b {
            Block::Group { blocks: kids, .. } => {
                if let Some((air, at)) = air_after(kids, id) {
                    // 並びの最後が id のブロックか、id を最後に持つ中の群（入れ子の群は外の群の後の空気まで上がる）
                    let last = kids.last().is_some_and(|k| k.id() == at);
                    return Some(if air.is_none() && last && !b.id().is_empty() {
                        (next(i), b.id())
                    } else {
                        (air, at)
                    });
                }
            }
            Block::Splitter { spec, .. } => {
                let ports = [&spec.ports.b, &spec.ports.c, &spec.ports.d];
                if let Some(x) = ports.into_iter().find_map(|k| air_after(k, id)) {
                    return Some(x);
                }
            }
            _ => {}
        }
    }
    None
}

/// 文書のブロック 1 つの写しを要素として書き換え、変わった項目を集める（同じブロックへの書き換えは 1 つの操作に）
struct Edited {
    order: Vec<String>,
    /// 前のブロック・写し・欄で書けないブロックか（[`crate::doc_from::draft_of`]。書けなければ書き出すときに欄の形に
    /// 直さない）
    picks: Vec<(Block, Block, bool)>,
}

impl Edited {
    fn new() -> Edited {
        Edited {
            order: Vec::new(),
            picks: Vec::new(),
        }
    }

    /// id のブロックの写し（群は中の並びを持つので扱わない。分岐した BS の口の先の並びは写しが持ったまま書き戻す）
    fn pick(&mut self, p: &Project, id: &str) -> Option<&mut Block> {
        if let Some(i) = self.order.iter().position(|x| x == id) {
            return Some(&mut self.picks[i].1);
        }
        let b = find_block(&p.blocks, id)?;
        if matches!(b, Block::Group { .. }) {
            return None;
        }
        let (pk, raw) = crate::doc_from::draft_of(&serde_json::to_value(b).ok()?).ok()?;
        self.order.push(id.to_string());
        self.picks.push((b.clone(), pk, raw));
        self.picks.last_mut().map(|x| &mut x.1)
    }

    /// 状態 state で見ている要素 id の面 rel の値を書く（[`WriteFace::write_face`]）。レンズの向きを基本と変える状態なら、
    /// 見ている面の中身に書く
    fn write_face(
        &mut self,
        p: &Project,
        state: Option<&str>,
        (id, rel): (&str, usize),
        key: &str,
        value: Value,
    ) -> Option<Result<(), String>> {
        let (turned, turns) = (turned_in(p, state, id), turns(p, id));
        let pk = self.pick(p, id)?;
        let same = |e: &crate::elem::SurfEdit| {
            let kin =
                |f: &str| (key == "semi" && f == "semi_auto") || is_figure(key) && is_figure(f);
            e.surface == rel && (e.field == key || kin(&e.field))
        };
        // 上書きの番号は光が当たる順で、どの向きでも効く。中身に書いて外すと、向きの違う状態で同じ番号の別の面が
        // 中身の値に戻るので、向きを変える状態があれば（どの状態で見ていても）上書きのまま替える
        if turns && pk.edits().iter().any(same) {
            // 面の誤差は、ほかの値を残して変える（要らなくなる値は set_edit が外す）
            if !is_figure(key) {
                pk.with_edits(|v| v.retain(|e| !same(e)));
            }
            pk.set_edit(rel, key, value);
            return Some(Ok(()));
        }
        Some(pk.seen(turned, |b| b.write_face(rel, key, value)))
    }

    /// 変わったブロックの `set_block`
    fn ops(self) -> Option<Vec<DocOp>> {
        let mut out = Vec::new();
        for (id, (before, pk, raw)) in self.order.into_iter().zip(self.picks) {
            let a = serde_json::to_value(&before).ok()?;
            let written = if raw {
                let mut b = pk;
                *b.id_mut() = id.clone();
                b
            } else {
                pk.out_block(&id)
            };
            let b = serde_json::to_value(written).ok()?;
            let fields = changed(&a, &b)?;
            if !fields.is_empty() {
                out.push(DocOp::SetBlock { block: id, fields });
            }
        }
        Some(out)
    }
}

/// 要素 id の向き（`reversed`）を、状態 state が基本と変えているか
fn turned_in(p: &Project, state: Option<&str>, id: &str) -> bool {
    let own = |s: &&lensbench_project::State| Some(s.name.as_str()) == state;
    let Some(st) = p.states.iter().find(own) else {
        return false;
    };
    turned_by(p, st, id)
}

/// 要素 id の向き（`reversed`）を基本と変える状態があるか
fn turns(p: &Project, id: &str) -> bool {
    p.states.iter().any(|s| turned_by(p, s, id))
}

/// 要素 id の向き（`reversed`）を、状態 st が基本と変えているか
fn turned_by(p: &Project, st: &lensbench_project::State, id: &str) -> bool {
    let rev = |b: &Block| {
        matches!(
            b,
            Block::Lens { reversed: true, .. } | Block::Import { reversed: true, .. }
        )
    };
    (st.set.get(id).and_then(|m| m.get("reversed")))
        .and_then(Value::as_bool)
        .is_some_and(|r| find_block(&p.blocks, id).is_some_and(|b| rev(b) != r))
}

/// ブロックの JSON a から b への項目の差（id・中の並びを除く。消えた項目は null）
pub(crate) fn changed(a: &Value, b: &Value) -> Option<Map<String, Value>> {
    const SKIP: [&str; 3] = ["id", "blocks", "ports"];
    let (x, y) = (a.as_object()?, b.as_object()?);
    if SKIP[1..].iter().any(|k| x.get(*k) != y.get(*k)) {
        return None;
    }
    let mut f = Map::new();
    for (k, v) in y {
        if !SKIP.contains(&k.as_str()) && x.get(k) != Some(v) {
            f.insert(k.clone(), v.clone());
        }
    }
    for k in x.keys() {
        if !SKIP.contains(&k.as_str()) && !y.contains_key(k) {
            f.insert(k.clone(), Value::Null);
        }
    }
    Some(f)
}

/// 要素 id が、後に空気の無い、往路を戻る鏡か（鏡の後の間隔は、鏡の前の空気をもう一度通る）
pub fn returns_in_place(p: &Project, id: &str) -> bool {
    matches!(
        find_block(&p.blocks, id),
        Some(Block::Mirror { back: true, .. })
    ) && matches!(air_after(&p.blocks, id), Some((None, _)))
}

/// 状態 n で見ている要素 id の面 rel の値 key を value にする操作。状態が自分の値を持つ欄（面の上書き、状態が丸ごと
/// 替える中身）だけで、基本の値を見ている欄なら None（基本に書く）
fn state_value_ops(
    p: &Project,
    n: &str,
    (id, rel): (&str, usize),
    key: &str,
    value: &Value,
) -> Option<Result<Vec<DocOp>, String>> {
    let set = p.states.iter().find(|s| s.name == n)?.set.get(id)?;
    // 上書きの欄の名前と形に（面のデータの開口はプロジェクトの形、曲率は曲率半径）
    let (field, over_value) = match key {
        "ap" => match lensbench_project::surface_edit::ap_to_aperture(value) {
            Ok(v) => ("aperture", v),
            Err(e) => return Some(Err(e)),
        },
        "c" => match value.as_f64() {
            Some(c) if c != 0.0 => ("r", Value::from(1.0 / c)),
            _ => ("r", serde_json::json!({"$f": "inf"})),
        },
        _ => (key, value.clone()),
    };
    let write = || {
        let e = crate::elem::SurfEdit {
            surface: rel,
            field: field.to_string(),
            value: over_value.clone(),
        };
        if let Err(why) = crate::face_items::edit_set(&e) {
            return Some(Err(why));
        }
        crate::elem::state_face_ops(p, n, id, rel, field, Some(over_value.clone())).map(Ok)
    };
    let owns = |f: &str| crate::elem::owns_face(p, n, id, rel, f);
    if owns(field) {
        return write();
    }
    // 状態が自分の誤差を持つ面では、効くか・大きさなども状態の誤差の値
    if is_figure(field) && owns(FIGURE) {
        return write();
    }
    // モデルガラスの数だけを状態が持つ面の材料は、基本の材料に混ぜず、状態の材料にする
    if field == "material" && crate::elem::MODEL_NUMS.iter().any(|f| owns(f)) {
        return write();
    }
    // 材料を状態が持つ面のモデルガラスの数は、その材料の数
    if crate::elem::MODEL_NUMS.contains(&field) && owns("material") {
        let own = crate::elem::state_face(p, n, id, rel, "material");
        if let Some(g) = (own.as_ref().and_then(Value::as_str))
            .and_then(|g| crate::elem::glass_with(g, field, &over_value))
        {
            return crate::elem::state_face_ops(p, n, id, rel, "material", Some(g.into())).map(Ok);
        }
    }
    // 状態が替える項目（置き方・向き・上書きは面の中身でない）
    const APART: [&str; 9] = [
        "on",
        "off",
        "decenter",
        "tilt",
        "at",
        "shift",
        "reversed",
        "stop",
        "surface_edits",
    ];
    let mut over = set.clone();
    over.retain(|k, _| !APART.contains(&k.as_str()));
    if over.is_empty() {
        return None;
    }
    let shown = DocOp::SetBlock {
        block: id.to_string(),
        fields: over.clone(),
    };
    let shown = lensbench_project::doc_ops::apply(p, &[shown]).ok()?;
    let mut ed = Edited::new();
    if let Err(e) = ed.write_face(&shown, Some(n), (id, rel), key, value.clone())? {
        return Some(Err(e));
    }
    let fields = match ed.ops()?.pop() {
        Some(DocOp::SetBlock { fields, .. }) => fields,
        _ => return Some(Ok(Vec::new())),
    };
    let own = fields.keys().filter(|k| over.contains_key(*k)).count();
    let part = ["source", "surface", "surfaces"];
    if own == fields.len() {
        Some(Ok(vec![DocOp::SetState {
            state: n.to_string(),
            block: Some(id.to_string()),
            fields,
            rows: None,
        }]))
    } else if own > 0 || part.iter().any(|k| over.contains_key(*k)) {
        // 状態が替えた中身に書けない値は、状態の上書きに
        write()
    } else {
        None
    }
}

/// 文書に続けて当てる操作と、当てた後の文書（まだ何も当てていなければ None）
type Put = (Vec<DocOp>, Option<Project>);

/// 状態 n の操作 o を、続きの操作 own に足す（p は元の文書）
fn put_ops(p: &Project, own: &mut Put, o: Vec<DocOp>) -> Result<(), String> {
    let q = lensbench_project::doc_ops::apply(own.1.as_ref().unwrap_or(p), &o)?;
    own.0.extend(o);
    own.1 = Some(q);
    Ok(())
}

/// 見ている向き seen の要素 id の面 rel の、状態 s での番号。上書きに書いた値は、どの向きの状態でも同じ番号の面に効く。中身に
/// 書いた値はその面のものなので、反対向きの状態では、反対の端から数えた番号になる
fn face_in(
    p: &Project,
    s: &lensbench_project::State,
    (id, rel): (&str, usize),
    (by_edit, n, seen): (bool, usize, bool),
) -> usize {
    if !by_edit && turned_by(p, s, id) != seen {
        n.saturating_sub(rel + 1)
    } else {
        rel
    }
}

/// 面の表の値の変更の当て先 writes（[`crate::face_edit::FaceMap::route`]）を文書 p の操作にする。ids は経路に
/// 沿った要素の id（`FaceMap::ids`）、state は今の状態。操作にできない当て先があれば None（呼ぶ側は組合せの写しに
/// 当てて差を取る）。要素に書けない値は誤り
pub fn face_ops(
    p: &Project,
    ids: &[String],
    state: Option<&str>,
    writes: &[FaceWrite],
) -> Option<Result<Vec<DocOp>, String>> {
    let mut ed = Edited::new();
    let mut airs = Vec::new();
    let mut ends: Option<Project> = None;
    // 状態が自分の値を持つ面の値は、その状態へ（続けて書く値は、前の値を当てた文書から）
    let mut own: Put = Default::default();
    let mut kept = Vec::new();
    for w in writes {
        match w {
            FaceWrite::Face { k, rel, key, value } => {
                let at = (ids.get(*k)?.as_str(), *rel);
                if key == FIGURE {
                    let to = (&mut ed, &mut own);
                    if let Err(e) = figure_ops(p, state, at, value, to, &mut kept)? {
                        return Some(Err(e));
                    }
                    continue;
                }
                let now = own.1.as_ref().unwrap_or(p);
                let to_state = state.and_then(|n| state_value_ops(now, n, at, key, value));
                if let Some(r) = to_state {
                    if let Err(e) = r.and_then(|o| put_ops(p, &mut own, o)) {
                        return Some(Err(e));
                    }
                    continue;
                }
                if let Err(e) = ed.write_face(p, state, at, key, value.clone())? {
                    return Some(Err(e));
                }
                // 種類を替えたら、前の種類だけの値はどの状態からも外す（一部だけ残ると、種類を戻したときに状態の形が変わる）
                if key == "type" {
                    let now = own.1.as_ref().unwrap_or(p);
                    let pk = ed.pick(p, at.0)?;
                    let by_edit = pk.base_edit(at.1, key).is_some();
                    let seen = (by_edit, pk.lens_rows().len(), turned_in(p, state, at.0));
                    let surface = |s: &lensbench_project::State| face_in(p, s, at, seen);
                    let o = crate::elem::drop_kind_ops(now, at.0, surface, value);
                    if let Err(e) = put_ops(p, &mut own, o) {
                        return Some(Err(e));
                    }
                }
            }
            // 要素の後の空気。状態を選んでいれば状態の値（名前の無い空気には「要素の id_air」の名前を付ける）。
            // 分岐した BS は経路が出る口の先の頭の空気
            FaceWrite::Gap { k, t } => {
                let id = ids.get(*k)?;
                let b = find_block(&p.blocks, id)?;
                if returns_in_place(p, id) {
                    return Some(Err(crate::i18n::tr("On the return pass, the medium and spacing after the first surface of an element are those in front of it (change them there)").into()));
                }
                if nested_bs(b) {
                    match port_head_ops(p, id, state, false, *t)? {
                        Ok(o) => airs.extend(o),
                        Err(e) => return Some(Err(e)),
                    }
                } else {
                    airs.extend(air_ops(p, id, state, Some(*t))?);
                }
            }
            FaceWrite::BackGap { k, t } => match port_head_ops(p, ids.get(*k)?, state, true, *t)? {
                Ok(o) => airs.extend(o),
                Err(e) => return Some(Err(e)),
            },
            // 物体面・像面の面の値（物体面の厚さ＝物体距離は状態の系の値と絡むので前の当て方に回す）
            FaceWrite::End {
                image, j, fields, ..
            } if !fields.contains_key("t") => {
                let mut q = ends.take().unwrap_or_else(|| p.clone());
                let end = if *image {
                    lensbench_project::edit_spec::EndSurf::Image
                } else {
                    lensbench_project::edit_spec::EndSurf::Object
                };
                if let Err(e) = q.set_end_fields(end, *j, fields) {
                    return Some(Err(e));
                }
                ends = Some(q);
            }
            // 図の寸法と同じ空気に書く
            FaceWrite::StopGap(x) => {
                airs.push(crate::fig_edit::front_gap(p, state)?.set_air(p, state, *x));
            }
            _ => return None,
        }
    }
    // 状態の並びは基本から受け継いだ項目も持つので、基本を変える操作（受け継いだ項目も合わせる）より先に
    let mut ops = own.0;
    ops.extend(ed.ops()?);
    if let Some(q) = ends {
        let mut f = Map::new();
        for (k, a, b) in [
            ("object", &p.object, &q.object),
            ("image", &p.image, &q.image),
        ] {
            if serde_json::to_value(a).ok()? != serde_json::to_value(b).ok()? {
                f.insert(k.into(), serde_json::to_value(b).ok()?);
            }
        }
        if !f.is_empty() {
            ops.push(DocOp::SetProject {
                fields: f,
                rows: None,
            });
        }
    }
    ops.extend(airs);
    figure::keep_sizes(p, ops, &kept)
}

/// 面の表の値の変更の当て先 writes のうち、ブロックの操作にならないもの（物体面の厚さ＝物体距離、前の絞りの後の
/// 間隔、ガラスの変更での要素の分け直し）を文書 p の写しに当てる（規則は組合せと同じ）。state は今の状態、sys_own は
/// 自分の系の値を使う状態、locked は要素がロックされているか。ほかの当て先なら None（[`face_ops`] で操作に）
pub fn face_doc(
    p: &Project,
    ids: &[String],
    state: Option<&str>,
    sys_own: &std::collections::BTreeSet<String>,
    locked: &dyn Fn(&str) -> bool,
    writes: &[FaceWrite],
) -> Option<Result<crate::sys_doc::SysDoc, String>> {
    use crate::sys_doc::SysDoc;
    let mut sd = SysDoc::new(p, state, sys_own);
    let r = match writes {
        [FaceWrite::End {
            image,
            j,
            row_t,
            fields,
        }] if fields.contains_key("t") => {
            crate::elem::end_face::end_fields(&mut sd, *image, *j, *row_t, fields.clone())
        }
        [FaceWrite::Reshape { k, rel, glass }] => {
            let id = ids.get(*k).filter(|x| !x.is_empty())?;
            match crate::reshape::reshape_doc(p, id, *rel, glass, locked(id))? {
                Ok(q) => {
                    sd = SysDoc::new(&q, state, sys_own);
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        _ => return None,
    };
    Some(r.map(|()| sd))
}

/// 要素 id の面 surface の値 fields の面の上書きを外す操作（変わらなければ空）。操作にできなければ None
pub fn drop_override(p: &Project, id: &str, surface: usize, fields: &[&str]) -> Option<Vec<DocOp>> {
    let mut ed = Edited::new();
    ed.pick(p, id)?.with_edits(|v| {
        v.retain(|e| !(e.surface == surface && fields.contains(&e.field.as_str())))
    });
    ed.ops()
}

/// 要素 id の後の空気（無ければ None）とその前のブロック。空気に id を付けられない要素（取り込みの中・往路を戻る鏡の後）なら
/// None
fn nameable_air<'x>(p: &'x Project, id: &str) -> Option<AirAfter<'x>> {
    let b = find_block(&p.blocks, id).filter(|b| !nested(b))?;
    let (air, at) = air_after(&p.blocks, id)?;
    let end = matches!(b, Block::Mirror { back: true, .. } | Block::Join { .. });
    (air.is_some() || !end).then_some((air, at))
}

/// 要素 id の後の空気に id を付けられるか（[`name_air_ops`] が操作を返すか）
pub fn can_name_air(p: &Project, id: &str) -> bool {
    nameable_air(p, id).is_some()
}

/// 要素 id の後の空気に id を付ける操作（付いていれば無し）と空気の id。名前は「要素の id_air」で、ほかの id と
/// 重なれば `#2`… を付ける。空気が無ければ置く。操作にできなければ None
pub fn name_air_ops(p: &Project, id: &str) -> Option<(Vec<DocOp>, String)> {
    let (air, at) = nameable_air(p, id)?;
    if let Some(a) = air.filter(|a| !a.id().is_empty()) {
        return Some((Vec::new(), a.id().to_string()));
    }
    let v = serde_json::to_value(p).ok()?;
    let taken = lensbench_project::refs::ids(&v);
    let name = lensbench_project::air_name(&taken, id);
    let mut f = Map::new();
    f.insert("id".into(), Value::from(name.clone()));
    let op = DocOp::SetAir {
        after: Some(at.to_string()),
        fields: f,
    };
    Some((vec![op], name))
}

/// 要素 id の後の空気の厚さを t にする操作（None は状態 state の値をやめる）。state を選んでいれば状態の値に
/// （id の無い空気には「要素の id_air」の名前を付ける）。基本の値はやめられない。操作にできなければ None
pub fn air_ops(p: &Project, id: &str, state: Option<&str>, t: Option<f64>) -> Option<Vec<DocOp>> {
    let b = find_block(&p.blocks, id)?;
    if nested(b) {
        return None;
    }
    // id のある空気はそのブロックの項目、無い空気は前のブロックで指す（空気が無ければ置く）
    let (air, at) = air_after(&p.blocks, id)?;
    // 往路を戻る鏡・口へのつなぎの後には空気を置けない（並びの最後）
    if air.is_none() && matches!(b, Block::Mirror { back: true, .. } | Block::Join { .. }) {
        return None;
    }
    let air_id = air.map_or("", Block::id);
    let Some(n) = state else {
        let t = t?;
        return Some(vec![if air_id.is_empty() {
            DocOp::SetAir {
                after: Some(at.to_string()),
                fields: one("t", t),
            }
        } else {
            DocOp::SetBlock {
                block: air_id.to_string(),
                fields: one("t", t),
            }
        }]);
    };
    // 名前の無い空気は状態の値を持たない
    if air_id.is_empty() && t.is_none() {
        return Some(Vec::new());
    }
    let (mut ops, name) = name_air_ops(p, id)?;
    let mut f = Map::new();
    f.insert("t".into(), t.map_or(Value::Null, Value::from));
    ops.push(DocOp::SetState {
        state: n.to_string(),
        block: Some(name),
        fields: f,
        rows: None,
    });
    Some(ops)
}

/// 分岐した BS id の後の間隔を持つ口（back は戻りに通った後。口 A へ戻るなら Some(None)）
fn head_port(p: &Project, id: &str, state: Option<&str>, back: bool) -> Option<Option<usize>> {
    let q;
    let at = match state {
        Some(n) => {
            q = p.with_state(n).ok()?;
            &q
        }
        None => p,
    };
    let r = lensbench_project::rows::rows(at)
        .into_iter()
        .find(|r| r.id == id)?;
    match (back, r.back_to_d) {
        (false, _) => r.port.map(Some),
        (true, true) => Some(Some(2)),
        (true, false) => Some(None),
    }
}

/// 間隔の当て先 w の空気の今の値（文書 p、状態 state。空気が無ければ 0）。間隔でない・当てる所が無ければ None
pub(crate) fn air_now(
    p: &Project,
    ids: &[String],
    state: Option<&str>,
    w: &FaceWrite,
) -> Option<f64> {
    let head =
        |id: &str, back: bool| crate::port_edit::lead_air(p, id, head_port(p, id, state, back)??);
    match w {
        FaceWrite::Gap { k, .. } => {
            let id = ids.get(*k)?;
            if nested_bs(find_block(&p.blocks, id)?) {
                head(id, false)
            } else {
                crate::elem_doc::ElemDoc::read(p, state, id).map(|d| d.air)
            }
        }
        FaceWrite::BackGap { k, .. } => head(ids.get(*k)?, true),
        FaceWrite::StopGap(_) => crate::fig_edit::front_gap(p, state).map(|g| g.air),
        _ => None,
    }
}

/// 分岐した BS id の後の間隔を t にする操作: 経路（状態 state を選んでいればその状態の経路）が出る口の先の頭の空気。
/// back は戻りに BS を通った後の間隔（口 D の先の頭の空気）。口の先の頭の空気は状態ごとの値を持たない
fn port_head_ops(
    p: &Project,
    id: &str,
    state: Option<&str>,
    back: bool,
    t: f64,
) -> Option<Result<Vec<DocOp>, String>> {
    let Some(port) = head_port(p, id, state, back)? else {
        // 口 A へ戻る: 後の間隔は BS の前の空気
        return Some(Err(crate::i18n::tr(
            "Change the spacing after an element on its first pass",
        )
        .into()));
    };
    let e = crate::port_edit::PortEdit::Air {
        bs: id.to_string(),
        port,
        t,
    };
    crate::port_edit::port_ops(p, &e)
}

fn one(k: &str, v: f64) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert(k.into(), Value::from(v));
    m
}

/// 並び blocks の中で id のブロックのある並び（群・BS の口の先も）
fn list_of<'x>(blocks: &'x [Block], id: &str) -> Option<&'x [Block]> {
    if blocks.iter().any(|b| b.id() == id) {
        return Some(blocks);
    }
    blocks.iter().find_map(|b| {
        let kids: Vec<&Vec<Block>> = match b {
            Block::Group { blocks, .. } => vec![blocks],
            Block::Splitter { spec, .. } => vec![&spec.ports.b, &spec.ports.c, &spec.ports.d],
            _ => Vec::new(),
        };
        kids.into_iter().find_map(|k| list_of(k, id))
    })
}

/// 要素 first から last まで（同じ並びの、間の空気も）を群 name にまとめる操作。まとめられなければ理由の誤り
pub fn group_ops(p: &Project, first: &str, last: &str, name: &str) -> Result<Vec<DocOp>, String> {
    use crate::i18n::{tr, trf};
    let name = name.trim();
    crate::group_edit::name_ok(name)?;
    match find_block(&p.blocks, name) {
        Some(Block::Group { .. }) => return Err(trf("A group named {} already exists", &[&name])),
        Some(_) => return Err(trf("{} is the same as an element name", &[&name])),
        None => {}
    }
    let across = || {
        tr("A group must be consecutive elements in one path (not across a beam splitter)")
            .to_string()
    };
    // 範囲の端の要素が群の端なら群ごと（群をまるごと含む範囲）。両端が同じ並びに来るまで外の群へ上がる
    let (pa, pb) = (
        path_to(&p.blocks, first).ok_or_else(across)?,
        path_to(&p.blocks, last).ok_or_else(across)?,
    );
    // 同じブロックを通る段の次の段が、両端が同じ並びにある段（同じ要素なら最後の段）
    let k = pa.iter().zip(&pb).take_while(|(x, y)| x.1 == y.1).count();
    let k = k.min(pa.len().min(pb.len()).saturating_sub(1));
    let (Some(a), Some(b)) = (pa.get(k), pb.get(k)) else {
        return Err(across());
    };
    let partial = || {
        tr("The range covers only part of a group (select the whole group, or only inside it)")
            .to_string()
    };
    if pa[k + 1..].iter().any(|x| !x.2) || pb[k + 1..].iter().any(|x| !x.3) {
        return Err(partial());
    }
    let (first, last) = (a.1.as_str(), b.1.as_str());
    let list = list_of(&p.blocks, first).ok_or_else(across)?;
    let i = list
        .iter()
        .position(|b| b.id() == first)
        .ok_or_else(across)?;
    let j = list
        .iter()
        .position(|b| b.id() == last)
        .filter(|&j| j >= i)
        .ok_or_else(across)?;
    if list[i..=j].iter().any(nested_bs) {
        return Err(tr("A beam splitter with arms cannot be put in a group").into());
    }
    Ok(vec![DocOp::Group {
        first: first.to_string(),
        last: last.to_string(),
        group: name.to_string(),
    }])
}

/// 並び blocks の中の id のブロックへの道: 段ごとに（入っている並びの印、その段のブロックの id、その段のブロックが
/// 並びの最初の要素か、最後の要素か）。並びの印は外の群・BS の id と口（最上位は空）
pub(crate) fn path_to(blocks: &[Block], id: &str) -> Option<Vec<(String, String, bool, bool)>> {
    fn walk(
        blocks: &[Block],
        id: &str,
        at: &str,
        out: &mut Vec<(String, String, bool, bool)>,
    ) -> bool {
        let elems: Vec<usize> = (0..blocks.len())
            .filter(|&i| !matches!(blocks[i], Block::Air { .. } | Block::Detector(_)))
            .collect();
        for (i, b) in blocks.iter().enumerate() {
            let edge = (elems.first() == Some(&i), elems.last() == Some(&i));
            out.push((at.to_string(), b.id().to_string(), edge.0, edge.1));
            if b.id() == id {
                return true;
            }
            let kids: Vec<(String, &Vec<Block>)> = match b {
                Block::Group { blocks, .. } => vec![(b.id().to_string(), blocks)],
                Block::Splitter { spec, .. } => vec![
                    (format!("{}/b", b.id()), &spec.ports.b),
                    (format!("{}/c", b.id()), &spec.ports.c),
                    (format!("{}/d", b.id()), &spec.ports.d),
                ],
                _ => Vec::new(),
            };
            for (k, list) in kids {
                if walk(list, id, &k, out) {
                    return true;
                }
            }
            out.pop();
        }
        false
    }
    let mut out = Vec::new();
    walk(blocks, id, "", &mut out).then_some(out)
}

/// 分岐した BS
fn nested_bs(b: &Block) -> bool {
    matches!(b, Block::Splitter { spec, .. } if !spec.ports.is_empty())
}

/// 群 name の中のブロックの id（入れ子も）
pub fn group_ids(p: &Project, name: &str) -> std::collections::BTreeSet<String> {
    find_block(&p.blocks, name)
        .and_then(|b| serde_json::to_value(b).ok())
        .map(|b| lensbench_project::refs::ids_in(&b))
        .unwrap_or_default()
}

/// 群 name を解く操作（文書に id が name の群が無ければ None）
pub fn ungroup_ops(p: &Project, name: &str) -> Option<Vec<DocOp>> {
    match find_block(&p.blocks, name)? {
        Block::Group { .. } => Some(vec![DocOp::Ungroup {
            group: name.to_string(),
        }]),
        _ => None,
    }
}

/// 要素 id（自作の玉・面の並び）の面 pos（座標ブレークを除く、状態 state で見た系の並びの向き）の前に面を足す
/// （remove なら面 pos を消す）操作: ほかの所の面の番号を付け替え（`renumber_surfaces`）、要素の中身を書く（`set_block`）。足せなければ
/// 理由の誤り
pub fn face_count_ops(
    p: &Project,
    state: Option<&str>,
    id: &str,
    pos: usize,
    remove: bool,
) -> Result<Vec<DocOp>, String> {
    recount(p, state, id, (pos, remove), |b| match remove {
        true => b.delete_face(pos),
        false => b.insert_face(pos),
    })
}

/// 状態 state で見ている要素 id の面の数を f で変える操作。at は足す面の位置か消す面の番号と、消すか（どちらも見ている並びで）
fn recount(
    p: &Project,
    state: Option<&str>,
    id: &str,
    (pos, remove): (usize, bool),
    f: impl FnOnce(&mut Block) -> Result<(), String>,
) -> Result<Vec<DocOp>, String> {
    let outside = || crate::i18n::tr("Surface outside the elements").to_string();
    let turned = turned_in(p, state, id);
    let at = match turned {
        true => (pick_in(p, id).ok_or_else(outside)?.lens_rows().len())
            .checked_sub(pos + usize::from(remove))
            .ok_or_else(outside)?,
        false => pos,
    };
    let renum = DocOp::RenumberSurfaces {
        block: id.to_string(),
        at,
        remove,
        coordbrk: false,
    };
    let q = lensbench_project::doc_ops::apply(p, std::slice::from_ref(&renum))?;
    let mut ed = Edited::new();
    let pk = ed.pick(&q, id).ok_or_else(outside)?;
    let was = pk.clone();
    pk.seen_faces(turned, f)?;
    // 自分の上書き・絞り・操作の番号は 1 組しか無いので、向きの違う状態で別の面へ移るなら断る
    if let Some(s) = p.states.iter().find(|s| turned_by(p, s, id)) {
        let n = was.lens_rows().len();
        let new = pk.lens_rows().len();
        let map = lensbench_project::doc_ops::surface_map(at, remove);
        let (mut a, mut b) = (was.clone(), was);
        a.shift_faces(&map);
        b.shift_faces(&|i| Some(new - 1 - map(n.checked_sub(i + 1)?)?));
        if a != b {
            return Err(crate::i18n::trf(
                "State {} reverses this lens, so its stop, overrides or solves would move to another surface there. Remove them or the reversal in the state first",
                &[&s.name],
            ));
        }
    }
    face_count_done(renum, ed)
}

/// 要素 id（自作の玉・面の並び）の、状態 state で見た面 pos の写しをすぐ後ろに足す操作。写すのは面の値と上書きで、絞り・ソルブ・
/// ピックアップは写さない。足せなければ理由の誤り
pub fn face_copy_ops(
    p: &Project,
    state: Option<&str>,
    id: &str,
    pos: usize,
) -> Result<Vec<DocOp>, String> {
    recount(p, state, id, (pos + 1, false), |b| b.copy_face(pos))
}

/// 番号の付け替え renum と、中身を書き換えた要素 ed の操作
fn face_count_done(renum: DocOp, ed: Edited) -> Result<Vec<DocOp>, String> {
    let mut ops = vec![renum];
    ops.extend(
        ed.ops()
            .ok_or_else(|| crate::i18n::tr("The element can't be written back").to_string())?,
    );
    Ok(ops)
}

/// 要素 before（id）の前に、平面 1 枚の面の並び（後の空気 0）を置く操作と、置いた要素の id（`S1` から空いている
/// 番号。組合せが付ける名前と同じ）。before が群の先頭なら群の前に置く（組合せの群は行の範囲で、先頭の前に足した
/// 要素は群に入らない）。BS の口の先頭なら口の中
pub fn plane_ops(p: &Project, before: &str) -> Option<(Vec<DocOp>, String)> {
    let path = path_to(&p.blocks, before)?;
    let mut i = path.len() - 1;
    while i > 0 && path[i].2 && !path[i].0.contains('/') {
        i -= 1;
    }
    let before = path[i].1.as_str();
    let (block, id) = new_plane(p)?;
    let air = crate::elem::Air::new(0.0).block();
    let at = |b: Block| DocOp::InsertBlock {
        block: Box::new(b),
        after: None,
        before: Some(before.to_string()),
        into: None,
    };
    Some((vec![at(block), at(air)], id))
}

/// 平面 1 枚の面の並びのブロックと id（`S1` から空いている番号。組合せが付ける名前と同じ）
fn new_plane(p: &Project) -> Option<(Block, String)> {
    let v = serde_json::to_value(p).ok()?;
    let taken = lensbench_project::refs::ids(&v);
    let base = crate::elem::ElemKind::Surfaces.prefix();
    let id = (1..)
        .map(|k| format!("{base}{k}"))
        .find(|id| !taken.contains(id))?;
    Some((
        Block::new(crate::elem::ElemKind::Surfaces).out_block(&id),
        id,
    ))
}

/// 経路の最後の要素の後（像面の前）に、平面 1 枚の面の並び（後の空気 0）を置く操作と id（組合せの
/// `insert_plane(経路の数)`）。最後の要素の後の空気はそのままで、置いた面が像面の前の最後の面になる。最後が往路を
/// 戻る鏡・合流なら、その前に置く。最後が分岐した BS なら今の経路の口の先に置く。要素が無ければ None
pub fn plane_end_ops(p: &Project) -> Option<(Vec<DocOp>, String)> {
    let last = lensbench_project::rows::rows(p).pop()?;
    if matches!(
        last.block,
        Block::Mirror { back: true, .. } | Block::Join { .. }
    ) {
        return plane_ops(p, &last.id);
    }
    let key = match (&last.block, last.port) {
        (Block::Splitter { spec, .. }, Some(port)) if !spec.ports.is_empty() => {
            format!("{}/{}", last.id, ["b", "c"][port.min(1)])
        }
        _ => crate::row_list::home(p, &last.id)?.0,
    };
    let (block, id) = new_plane(p)?;
    let mut rows = crate::row_list::rows_at(p, &key)?;
    rows.items.push(crate::row_list::Item {
        block,
        airs: vec![crate::elem::Air::new(0.0).block()],
    });
    let q = crate::row_list::with_rows(p, &key, &rows)?;
    Some((lensbench_project::doc_ops::diff(p, &q).ok()?, id))
}

/// 面の並び id（1 面）を外す操作（組合せの `remove_plane`）: 面の厚さと後の空気を、組合せの並びの前の行の後の空気
/// （状態ごとの値にも）か、最初の行なら並びの頭の空気（前の絞りの後・BS の口の先の頭・最初の空気）に足し、要素を後の
/// 空気ごと外す（群の端なら行の並びで、[`crate::row_list::remove_ops`]）。外せなければ理由の誤り。面の並びでなければ None
pub fn remove_plane_ops(p: &Project, id: &str) -> Option<Result<Vec<DocOp>, String>> {
    use crate::i18n::tr;
    let v = serde_json::to_value(p).ok()?;
    let list = list_of(&p.blocks, id)?;
    let i = list.iter().position(|b| b.id() == id)?;
    let Block::Surfaces {
        surfaces,
        place,
        faces,
        ..
    } = &list[i]
    else {
        return None;
    };
    // ほかの要素の面の操作・大域座標の基準が指している、自分に面の操作がある
    let names = |o: &Value| {
        let mut hit = false;
        let mut stack = vec![o];
        while let Some(x) = stack.pop() {
            match x {
                Value::Object(m) => {
                    hit |= m.get("block").and_then(Value::as_str) == Some(id);
                    stack.extend(m.values());
                }
                Value::Array(a) => stack.extend(a),
                _ => {}
            }
        }
        hit
    };
    let mut referred = v.get("glrs").is_some_and(names);
    let mut stack: Vec<&Value> = vec![&v["blocks"]];
    while let Some(x) = stack.pop() {
        match x {
            Value::Object(m) => {
                referred |= m.get("surface_ops").is_some_and(names);
                stack.extend(
                    m.iter()
                        .filter(|(k, _)| *k != "surface_ops")
                        .map(|(_, y)| y),
                );
            }
            Value::Array(a) => stack.extend(a),
            _ => {}
        }
    }
    if referred || !faces.surface_ops.is_empty() {
        return Some(Err(tr(
            "This surface has a stop, solve or pickup; remove them first",
        )
        .into()));
    }
    let in_state = |k: &str| {
        p.states
            .iter()
            .any(|s| s.set.get(id).is_some_and(|m| m.get(k).is_some()))
    };
    if !place.on || in_state("on") || in_state("surface_edits") || in_state("stop") {
        return Some(Err(tr(
            "This surface list is turned off in some states, so it cannot be removed",
        )
        .into()));
    }
    use crate::row_list::{home, rows_at};
    let (key, _) = home(p, id)?;
    let rows = rows_at(p, &key)?;
    let k = rows.find(id)?;
    let air_t = |b: &Block| match b {
        Block::Air { t, .. } => *t,
        _ => 0.0,
    };
    // 面の厚さは面の上書き（`surface_edits` の `t`、最後のもの。読み込みが数だけを通す）があればそれ。並びの最後の面の
    // 厚さは中身に書けず上書きのまま残る（`bake_edits`）
    let (mut n_face, mut n_cb) = (0, 0);
    let rows_t = surfaces
        .iter()
        .map(|s| {
            let cb = s.coordinate_break.is_some();
            let n = if cb { &mut n_cb } else { &mut n_face };
            let at = *n;
            *n += 1;
            faces
                .surface_edits
                .iter()
                .rev()
                .filter(|e| e.surface == at && e.coordbrk == cb)
                .find_map(|e| e.set.get("t"))
                .map_or(s.t, |t| t.as_f64().unwrap_or(s.t))
        })
        .sum::<f64>();
    let airs = &rows.items[k].airs;
    let gap = rows_t + airs.iter().map(air_t).sum::<f64>();
    // 足す先の空気: 前の行の後の空気、最初の行なら並びの頭の空気（どちらも無ければ足す）
    let before: Option<&Block> = match k.checked_sub(1) {
        Some(j) => rows.items[j].airs.first(),
        None => rows.lead.iter().find(|b| matches!(b, Block::Air { .. })),
    };
    let mut to = before.map(|b| b.id().to_string()).unwrap_or_default();
    // 前の行の後の空気に id が無ければ、状態の値を持てるよう「前の要素の id_air」を付ける（組合せの freeze_air と同じ）
    let mut named: Option<String> = None;
    let state_t = |s: &lensbench_project::State, a: &Block| {
        s.set
            .get(a.id())
            .filter(|_| !a.id().is_empty())
            .and_then(|m| m.get("t"))
            .and_then(Value::as_f64)
    };
    let mut sets = Vec::new();
    for s in &p.states {
        let own = airs.iter().any(|a| state_t(s, a).is_some());
        let at = before.and_then(|b| state_t(s, b));
        if !own && at.is_none() {
            continue;
        }
        if to.is_empty() && k > 0 {
            let taken = lensbench_project::refs::ids(&v);
            let base = format!("{}_air", rows.items[k - 1].block.id());
            let name = std::iter::once(base.clone())
                .chain((2..).map(|j| format!("{base}#{j}")))
                .find(|x| !taken.contains(x))?;
            to.clone_from(&name);
            named = Some(name);
        }
        if to.is_empty() {
            return Some(Err(tr(
                "This surface list has spacings for states, and the spacing before it cannot hold them, so it cannot be removed",
            )
            .into()));
        }
        let base = before.map_or(0.0, air_t);
        let mine: f64 = airs.iter().map(|a| state_t(s, a).unwrap_or(air_t(a))).sum();
        sets.push(DocOp::SetState {
            state: s.name.clone(),
            block: Some(to.clone()),
            fields: Map::from_iter([(
                "t".to_string(),
                Value::from(at.unwrap_or(base) + rows_t + mine),
            )]),
            rows: None,
        });
    }
    let mut ops = crate::row_list::remove_ops(p, id, |r, k| {
        let add = |b: &mut Block| {
            if let Block::Air { t, .. } = b {
                *t += gap;
            }
        };
        match k.checked_sub(1) {
            Some(j) => {
                if r.items[j].airs.is_empty() {
                    r.items[j].airs.push(crate::elem::Air::new(0.0).block());
                }
                let a = &mut r.items[j].airs[0];
                add(a);
                if let (Some(n), Block::Air { id, .. }) = (named, a) {
                    *id = n;
                }
            }
            None => match r.lead.iter_mut().find(|b| matches!(b, Block::Air { .. })) {
                Some(a) => add(a),
                None => r.lead.push(crate::elem::Air::new(gap).block()),
            },
        }
    })?;
    ops.extend(sets);
    Some(Ok(ops))
}

/// 系の絞りを要素 id の面 i にする（None なら面の絞りをやめる）操作: 絞りの面を持つブロックの `stop` を消し、id に
/// `stop` を書く。前の絞り（先頭の id の無い絞り）が出入りするとき（前の絞りがあるのに面を絞りにする、面の絞りを
/// やめると絞りが無くなる）は `set_lead` で外す・置く（後の空気は先頭の空気と入れ替わるので、物体から最初の要素までの
/// 長さは変わらない。置く絞りの半径は開口が EPD なら入射瞳の半径、ほかは既定）。id の無いブロックの面が絞りなら None
pub fn stop_ops(p: &Project, at: Option<(&str, usize)>) -> Option<Vec<DocOp>> {
    fn walk(bs: &[Block], f: &mut dyn FnMut(&Block)) {
        for b in bs {
            f(b);
            match b {
                Block::Group { blocks, .. } => walk(blocks, f),
                Block::Splitter { spec, .. } => {
                    for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(l, f);
                    }
                }
                _ => {}
            }
        }
    }
    let lead = matches!(p.blocks.first(), Some(Block::Stop { id, .. }) if id.is_empty());
    let mut stops = Vec::new();
    let mut elem_stop = false;
    walk(&p.blocks, &mut |b| {
        if b.faces().and_then(|f| f.stop).is_some() {
            stops.push(b.id().to_string());
        }
        elem_stop |= matches!(b, Block::Stop { id, .. } if !id.is_empty());
    });
    if stops.iter().any(String::is_empty) {
        return None;
    }
    let set = |v: Value| Map::from_iter([("stop".to_string(), v)]);
    let mut ops: Vec<DocOp> = stops
        .into_iter()
        .filter(|id| at.is_none_or(|(a, _)| a != id))
        .map(|id| DocOp::SetBlock {
            block: id,
            fields: set(Value::Null),
        })
        .collect();
    if let Some((id, i)) = at {
        find_block(&p.blocks, id)?.faces()?;
        ops.push(DocOp::SetBlock {
            block: id.to_string(),
            fields: set(Value::from(i)),
        });
        if lead {
            ops.push(DocOp::SetLead { stop: None });
        }
    } else if !elem_stop && !lead {
        let semi = match p.aperture.kind {
            crate::sysset::ApertureKind::Epd => p.aperture.value / 2.0,
            _ => crate::elem::STOP_SEMI,
        };
        let stop =
            serde_json::from_value(serde_json::json!({ "type": "stop", "semi": semi })).ok()?;
        ops.push(DocOp::SetLead {
            stop: Some(Box::new(stop)),
        });
    }
    Some(ops)
}

/// serve の write_back の返事（`blocks` の各ブロックの `faces` の `surface_edits`・`surface_ops`）を、同じ id の
/// 要素の面の上書き・操作にする操作（中身に書ける値は、見え方 view の状態で見ている面の中身へ）。ロックは中身だけで
/// 後ろの間隔は変えられるので、ロックした要素は最後の面（`last_surface`）の厚さのソルブ・ピックアップだけを変える。
/// ロックした要素の中身に 1 つでも及べば、一部だけにせず断る
pub fn write_back_ops(
    p: &Project,
    view: &crate::gui_view::GuiView,
    v: &Value,
) -> Result<Vec<DocOp>, String> {
    let state = view.state.as_deref();
    let mut ed = Edited::new();
    for b in v["blocks"].as_array().into_iter().flatten() {
        let Some(id) = b["id"].as_str().filter(|id| !id.is_empty()) else {
            continue;
        };
        let Some(pk) = ed.pick(p, id) else { continue };
        let f = &b["faces"];
        let ops: Vec<lensbench_project::SurfaceOp> = match f.get("surface_ops") {
            Some(x) => serde_json::from_value(x.clone()).map_err(|e| e.to_string())?,
            None => Vec::new(),
        };
        let mut edits = Vec::new();
        for e in f["surface_edits"].as_array().into_iter().flatten() {
            for (surface, field, value) in crate::face_items::edit_items(e)? {
                edits.push(crate::elem::SurfEdit {
                    surface,
                    field,
                    value,
                });
            }
        }
        // 上書きは面ごとにまとめて返るので、並びだけ違うなら今のままに
        let key = |e: &crate::elem::SurfEdit| (e.surface, e.field.clone(), e.value.to_string());
        let mut a: Vec<_> = pk.edits().iter().map(key).collect();
        let mut bb: Vec<_> = edits.iter().map(key).collect();
        a.sort();
        bb.sort();
        let mut moved = false;
        let locked = view.is_locked(id);
        if locked {
            let last = b["last_surface"].as_u64().map(|i| i as usize);
            let gap = |o: &lensbench_project::SurfaceOp| last.is_some_and(|i| o.is_thickness_of(i));
            let had = pk.ops_mut().map(|o| o.clone()).unwrap_or_default();
            let new = ops.iter().filter(|o| !had.contains(o));
            let mut changed = had.iter().filter(|o| !ops.contains(o)).chain(new);
            if a != bb || !changed.all(gap) {
                return Err(crate::i18n::tr("A locked element cannot be changed").into());
            }
        }
        // 前からの上書きは光が当たる順の番号でどの向きでも効くので、向きを変える状態があるレンズでは中身に移さない
        let old = match turns(p, id) {
            true => pk.edits(),
            false => Vec::new(),
        };
        if a != bb {
            pk.set_edits(&edits);
            moved = true;
        }
        if let Some(o) = pk.ops_mut().filter(|o| **o != ops) {
            *o = ops;
            moved = true;
        }
        // ロックした要素の中身は書き換えない
        if moved && !locked {
            let keep = |e: &crate::elem::SurfEdit| {
                (old.iter()).any(|o| o.surface == e.surface && o.field == e.field)
            };
            pk.seen(turned_in(p, state, id), |b| b.bake_edits(&keep));
        }
    }
    ed.ops()
        .ok_or_else(|| crate::i18n::tr("The element can't be written back").to_string())
}

/// 要素 id を外す操作（分岐した BS は分岐ごと）。後ろの間隔は前の間隔に足す（[`crate::gap_keep`]）。id が無いときは None。
/// 外すと系の絞りが無くなるときは前の絞りを置く（[`stop_ops`] と同じ既定の値）
pub fn remove_elem_ops(p: &Project, id: &str) -> Option<Result<Vec<DocOp>, String>> {
    let b = find_block(&p.blocks, id)?;
    // 群の端の要素: 組合せでは群は行の範囲で、群の後の空気は群の最後の要素の後の空気なので、組合せに当てる
    let path = path_to(&p.blocks, id)?;
    let (at, _, first, last) = path.last()?;
    let edge = !at.is_empty() && !at.contains('/') && (*first || *last);
    let ops = match edge {
        true => crate::row_list::remove_ops(p, id, |_, _| {})?,
        false => vec![DocOp::RemoveBlock {
            block: id.to_string(),
            air: true,
        }],
    };
    let mut ops = match crate::gap_keep::keep(p, ops, &[id.to_string()]) {
        Ok(ops) => ops,
        Err(e) => return Some(Err(e)),
    };
    let holds_stop =
        |x: &Block| matches!(x, Block::Stop { .. }) || x.faces().and_then(|f| f.stop).is_some();
    if holds_stop(b) {
        let mut others = false;
        let mut stack: Vec<&Block> = p.blocks.iter().collect();
        while let Some(x) = stack.pop() {
            if x.id() == id {
                continue;
            }
            others |= holds_stop(x);
            match x {
                Block::Group { blocks, .. } => stack.extend(blocks),
                Block::Splitter { spec, .. } => stack.extend(
                    spec.ports
                        .b
                        .iter()
                        .chain(&spec.ports.c)
                        .chain(&spec.ports.d),
                ),
                _ => {}
            }
        }
        if !others {
            let q = lensbench_project::doc_ops::apply(p, &ops).ok()?;
            ops.extend(stop_ops(&q, None)?);
        }
    }
    Some(Ok(ops))
}

/// 要素 id を同じ並びの前（dir < 0）・後の要素の向こうへ動かす操作。間隔の合計は変わらない（[`crate::gap_keep`]）。
/// 群は組合せでは行の範囲なので、群の中の要素・群と隣り合う要素は行の並びで入れ替える（群の端の要素は隣の行と群を
/// 入れ替わる、[`crate::row_list`]）。入れ替えられなければ（並びの端、分岐した BS）None
pub fn swap_ops(p: &Project, id: &str, dir: i32) -> Option<Result<Vec<DocOp>, String>> {
    let ops = pass_ops(p, id, dir)?;
    Some(crate::gap_keep::keep(p, ops, &[id.to_string()]))
}

/// [`swap_ops`] の並びの入れ替え（空気は要素と一緒に動く）
fn pass_ops(p: &Project, id: &str, dir: i32) -> Option<Vec<DocOp>> {
    let in_group = path_to(&p.blocks, id)
        .and_then(|q| q.last().cloned())
        .is_some_and(|(at, ..)| !at.is_empty() && !at.contains('/'));
    let list = list_of(&p.blocks, id)?;
    let elems: Vec<&Block> = list
        .iter()
        .filter(|b| !matches!(b, Block::Air { .. }))
        .collect();
    let i = elems.iter().position(|b| b.id() == id)?;
    let j = if dir < 0 {
        i.checked_sub(1)
    } else {
        Some(i + 1)
    };
    let next = j.and_then(|j| elems.get(j));
    let group = |x: &Block| matches!(x, Block::Group { .. });
    if in_group || next.is_some_and(|b| group(b)) {
        return crate::row_list::swap_rows_ops(p, id, dir);
    }
    let j = j?;
    let (a, b) = (elems[i.min(j)], *elems.get(i.max(j))?);
    // id の無いブロック（前の絞り）とは入れ替えない
    if nested_bs(a) || nested_bs(b) || a.id().is_empty() || b.id().is_empty() {
        return None;
    }
    // 後ろの要素を前の要素の前へ
    Some(vec![DocOp::MoveBlock {
        block: b.id().to_string(),
        after: None,
        before: Some(a.id().to_string()),
        into: None,
        air: true,
    }])
}

/// 要素 id の基本の向きを反対にする操作。操作にできなければ None
pub(crate) fn turn_ops(p: &Project, id: &str) -> Option<Vec<DocOp>> {
    let mut ed = Edited::new();
    let b = ed.pick(p, id)?;
    b.set_reversed(!b.reversed());
    ed.ops()
}

/// 要素・群 id の ON/OFF を on にする操作。state を選んでいれば状態の値（None はやめる）、でなければ基本の値（None は
/// 何もしない）。ON/OFF の無い種類・操作にできなければ None
pub fn on_ops(p: &Project, id: &str, state: Option<&str>, on: Option<bool>) -> Option<Vec<DocOp>> {
    let b = find_block(&p.blocks, id)?;
    let group = matches!(b, Block::Group { .. });
    if !group && !crate::row_view::kind(b).has_on() {
        return None;
    }
    // 状態の値はブロックの id に書く（口の先に要素を持つ BS も）。基本の値は要素の写しに書く
    let Some(n) = state else {
        if group {
            let mut fields = Map::new();
            // ON は書かない（既定）
            fields.insert("on".into(), if on? { Value::Null } else { false.into() });
            return Some(vec![DocOp::SetBlock {
                block: id.to_string(),
                fields,
            }]);
        }
        if nested(b) {
            return None;
        }
        let mut ed = Edited::new();
        ed.pick(p, id)?.set_on(on?);
        return ed.ops();
    };
    let mut f = Map::new();
    f.insert("on".into(), on.map_or(Value::Null, Value::from));
    Some(vec![DocOp::SetState {
        state: n.to_string(),
        block: Some(id.to_string()),
        fields: f,
        rows: None,
    }])
}
