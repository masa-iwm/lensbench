//! 多重構成の表のセルの編集（[`McEdit::Set`]・[`McEdit::Clear`]）を、組合せの写しを使わず文書の操作にする: 系の値・
//! BS の経路は文書の系の値の写し（[`SysDoc`]）に当てて差を取り、要素の偏心・傾き・取り込みの構成は要素の下書き
//! （[`ElemDoc`]）の操作、群・取り込みの中の群の移動と基本の絞りはブロックの操作で書く。ピックアップは文書が状態を
//! 当てるときに当てるので、ピックアップの先へ値を書かない

use super::{face_json, Face, FaceNow, Item, McDoc, McEdit, McRead, SysQ, Val, View};
use crate::gui_view::GuiView;
use crate::sysset::{ApertureKind, Choice};
use lensbench_docedit::combo::prelude::*;
use lensbench_docedit::combo::state_sys::SNAP_KEYS;
use lensbench_docedit::elem_doc::{ElemDoc, ElemItem};
use lensbench_docedit::sys_doc::SysDoc;
use lensbench_docedit::sys_parts::{SysHead, SysParts};
use lensbench_project::doc_ops::{find_block, DocOp};
use lensbench_project::Project;
use serde_json::{Map, Value};

/// セルの編集の文書の操作と、変わった見え方（「状態だけの系の値を使う」の印が変わったとき）
pub(super) type CellOps = (Vec<DocOp>, Option<GuiView>);

impl McEdit {
    /// セルの編集を文書 t の操作にする（gv は今の見え方、c は群の番号を名前に引くため、view と now は面の値の
    /// 基本の値を読むため）。まだ直に書かない行・文書に id の無い要素は None（呼ぶ側は前の当て方へ）
    pub(super) fn cell_ops(
        &self,
        t: &Project,
        c: &dyn McRead,
        gv: &GuiView,
        view: &View,
        now: FaceNow,
    ) -> Option<Result<CellOps, String>> {
        let (it, st, v) = match self {
            McEdit::Set(it, st, v) => (it, st.as_deref(), Some(v)),
            McEdit::Clear(it, n) => (it, Some(n.as_str()), None),
            _ => return None,
        };
        match it {
            Item::Sys(q) => Some(sys_ops(t, gv, *q, st, v)),
            Item::Path => Some(path_ops(t, gv, st, v)),
            Item::Place(id, k) => elem_ops(t, st, id, v, ElemItem::Place, |e, v| {
                let Val::Num(x) = v else { return false };
                match *k {
                    0 | 1 => e.es.place.decenter[*k] = *x,
                    2..=4 => e.es.place.tilt[*k - 2] = *x,
                    _ => return false,
                }
                true
            }),
            Item::Config(id) => elem_ops(t, st, id, v, ElemItem::Config, |e, v| {
                let Val::Int(k) = v else { return false };
                e.es.config = (*k).max(1);
                true
            }),
            Item::Shift(g) => shift_ops(t, c, *g, st, v),
            Item::ZShift(id, g) => zshift_ops(t, id, *g, st, v),
            Item::Stop => match st {
                None => stop_ops(t, v?),
                Some(n) => state_stop_ops(t, n, v),
            },
            Item::Face(f) => face_ops(t, gv, f, st, v, view, now),
            _ => None,
        }
    }
}

/// 系の値の行: 文書の系の値の写しに当て、文書との差の操作と「状態だけの系の値を使う」の印
fn sys_ops(
    t: &Project,
    gv: &GuiView,
    q: SysQ,
    st: Option<&str>,
    v: Option<&Val>,
) -> Result<CellOps, String> {
    let mut sd = SysDoc::new(t, gv.state.as_deref(), &gv.sys_own);
    match (q, st, v) {
        // 基本の開口の種類は前の絞りの径も付いていく（EPD から替えても絞りの径は同じ。組合せの set_aperture_kind）
        (SysQ::ApType, None, Some(Val::Choice(i, _))) => {
            if let Some(&k) = ApertureKind::ALL.get(*i) {
                aperture_kind(&mut sd, k);
            }
        }
        (q, st, v) => q.write(&mut sd, st, v),
    }
    sys_doc_ops(t, gv, &mut sd)
}

/// 開口の種類を k に（値は種類の初めの値、EPD は前の絞りの径。前の絞りの径は前の開口のまま）
fn aperture_kind(sd: &mut SysDoc, k: ApertureKind) {
    if k == sd.sys().aperture.kind {
        return;
    }
    let dia = 2.0 * sd.lead_semi();
    let a = &mut sd.sys_mut().aperture;
    a.kind = k;
    a.value = match k {
        ApertureKind::Epd => dia,
        ApertureKind::Float => 0.0,
        k => crate::sysset::ApertureField::initial(k),
    };
    sd.set_stop_semi(if k == ApertureKind::Epd {
        lensbench_docedit::combo::STOP_SEMI
    } else {
        dia / 2.0
    });
}

/// 系の値の写し sd と文書 t の差の操作（印が変われば見え方も）。基本と状態の系の値はファイルに書く形にそろえる
/// （物体が無限遠ならテレセントリックは書かない。組合せの書き出しと同じ）
fn sys_doc_ops(t: &Project, gv: &GuiView, sd: &mut SysDoc) -> Result<CellOps, String> {
    let s = sd.sys_mut();
    s.primary = s.primary.clamp(1, s.wavelengths.len().max(1));
    if s.object_distance.is_none() {
        s.telecentric = false;
    }
    let base = sd.snap().file_items();
    for n in sd.state_list() {
        let Some(s) = sd.state_snap(&n) else { continue };
        let items = s.file_items();
        let Some(st) = sd.state_mut(&n) else { continue };
        for k in SNAP_KEYS {
            if items[k] == base[k] {
                st.system.remove(k);
            } else {
                st.system.insert(k.into(), items[k].clone());
            }
        }
    }
    let ops = lensbench_project::doc_ops::diff(t, &sd.doc())?;
    let view = (sd.sys_own != gv.sys_own).then(|| {
        let mut v = gv.clone();
        v.sys_own.clone_from(&sd.sys_own);
        v
    });
    Ok((ops, view))
}

/// BS の経路の行: 経路は T と R だけを大文字で持ち（組合せの書き出しと同じ）、状態の経路が基本と同じ（か空）なら状態の値をやめる
fn path_ops(
    t: &Project,
    gv: &GuiView,
    st: Option<&str>,
    v: Option<&Val>,
) -> Result<CellOps, String> {
    let mut sd = SysDoc::new(t, gv.state.as_deref(), &gv.sys_own);
    let norm = |s: &str| -> String {
        s.chars()
            .map(|c| c.to_ascii_uppercase())
            .filter(|c| matches!(c, 'T' | 'R'))
            .collect()
    };
    match (st, v) {
        (None, Some(Val::Text(p))) => sd.set_path(&norm(p)),
        (Some(n), Some(Val::Text(p))) => {
            let p = norm(p);
            let base = norm(sd.path());
            sd.set_state_path(n, (!p.is_empty() && p != base).then_some(p));
        }
        (Some(n), None) => sd.set_state_path(n, None),
        _ => {}
    }
    sys_doc_ops(t, gv, &mut sd)
}

/// 要素の偏心・傾き・取り込みの構成の行: 要素の下書きに当てて（set が値を書けなければ None）操作にする。やめるのは
/// 状態の値の項目を外す
fn elem_ops(
    t: &Project,
    st: Option<&str>,
    id: &str,
    v: Option<&Val>,
    what: ElemItem,
    set: impl Fn(&mut ElemDoc, &Val) -> bool,
) -> Option<Result<CellOps, String>> {
    let before = ElemDoc::read(t, st, id)?;
    let Some(v) = v else {
        return Some(Ok((before.clear_item_ops(t, st?, what), None)));
    };
    let mut e = before.clone();
    if !set(&mut e, v) {
        return Some(Ok((Vec::new(), None)));
    }
    Some(e.ops(&before, t, st).map(|ops| (ops, None)))
}

/// 群 g（組合せの群の番号）の移動の行: 基本は群のブロックの `shift`、状態は状態の値（名前の無い群・文書に無い群は None）
fn shift_ops(
    t: &Project,
    c: &dyn McRead,
    g: usize,
    st: Option<&str>,
    v: Option<&Val>,
) -> Option<Result<CellOps, String>> {
    let name = c.groups().into_iter().nth(g)?;
    find_block(&t.blocks, &name)?;
    let x = match v {
        Some(Val::Num(x)) => Some(*x),
        Some(_) => return Some(Ok((Vec::new(), None))),
        None => None,
    };
    Some(Ok((one_value(st, &name, "shift", x), None)))
}

/// ブロック（群）id の項目 k を x にする操作: 状態 st の値か（None はやめる）、基本の値（st が None）
fn one_value(st: Option<&str>, id: &str, k: &str, x: Option<f64>) -> Vec<DocOp> {
    let mut f = Map::new();
    f.insert(k.into(), x.map_or(Value::Null, Value::from));
    match st {
        Some(n) => vec![DocOp::SetState {
            state: n.to_string(),
            block: Some(id.to_string()),
            fields: f,
        }],
        None if x.is_some() => vec![DocOp::SetBlock {
            block: id.to_string(),
            fields: f,
        }],
        None => Vec::new(),
    }
}

/// 取り込み id の中の群 g の移動の行: 基本は取り込みの `groups` の `shift`、状態は群の id の値。id の無い群は None
fn zshift_ops(
    t: &Project,
    id: &str,
    g: usize,
    st: Option<&str>,
    v: Option<&Val>,
) -> Option<Result<CellOps, String>> {
    let b = serde_json::to_value(find_block(&t.blocks, id)?).ok()?;
    let gs = b["groups"].as_array()?;
    let key = gs.get(g)?["id"].as_str().filter(|k| !k.is_empty())?;
    let x = match v {
        Some(Val::Num(x)) => Some(*x),
        Some(_) => return Some(Ok((Vec::new(), None))),
        None => None,
    };
    let ops = match (st, x) {
        (Some(n), x) => one_value(Some(n), key, "shift", x),
        (None, Some(x)) => {
            let mut gs = gs.clone();
            gs[g]["shift"] = Value::from(x);
            let mut f = Map::new();
            f.insert("groups".into(), Value::Array(gs));
            vec![DocOp::SetBlock {
                block: id.to_string(),
                fields: f,
            }]
        }
        (None, None) => Vec::new(),
    };
    Some(Ok((ops, None)))
}

/// 基本の絞りの面の行（id の無いブロックの面が絞りなら None）
fn stop_ops(t: &Project, v: &Val) -> Option<Result<CellOps, String>> {
    let Val::Stop(at) = v else {
        return Some(Ok((Vec::new(), None)));
    };
    let at = at.as_ref().map(|(id, i)| (id.as_str(), *i));
    if let Some((id, _)) = at {
        find_block(&t.blocks, id)?;
    }
    let ops = lensbench_docedit::doc_edit::stop_ops(t, at)?;
    Some(Ok((ops, None)))
}

/// 状態 n の絞りの面の行: 状態のどのブロックの `stop` もやめ、移す先に `stop: i` を書く（基本の絞りと同じ面なら
/// やめるだけ。文書は状態の絞りがあると基本の絞りを外す）。文書に無い id の面・状態は None
fn state_stop_ops(t: &Project, n: &str, v: Option<&Val>) -> Option<Result<CellOps, String>> {
    let at = match v {
        Some(Val::Stop(at)) => at.as_ref(),
        Some(_) => return Some(Ok((Vec::new(), None))),
        None => None,
    };
    if let Some((id, _)) = at {
        find_block(&t.blocks, id)?;
    }
    let st = t.states.iter().find(|s| s.name == n)?;
    let at = at.filter(|(id, i)| base_stop(&t.blocks) != Some((id.as_str(), *i)));
    let one = |id: &str, v: Value| DocOp::SetState {
        state: n.to_string(),
        block: Some(id.to_string()),
        fields: Map::from_iter([("stop".to_string(), v)]),
    };
    let mut ops: Vec<DocOp> = (st.set.iter())
        .filter(|(id, f)| f.contains_key("stop") && at.is_none_or(|(a, _)| a != *id))
        .map(|(id, _)| one(id, Value::Null))
        .collect();
    if let Some((id, i)) = at {
        ops.push(one(id, Value::from(*i)));
    }
    Some(Ok((ops, None)))
}

/// 文書の基本の絞り（ブロックの id と面）: 面を絞りにしたブロック（`stop`）か、id のある絞りのブロックの面 0
fn base_stop(bs: &[lensbench_project::Block]) -> Option<(&str, usize)> {
    use lensbench_project::Block;
    let mut stop = None;
    let mut elem = None;
    fn walk<'a>(bs: &'a [Block], f: &mut dyn FnMut(&'a Block)) {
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
    walk(bs, &mut |b| {
        if let Some(i) = b.faces().and_then(|f| f.stop) {
            stop.get_or_insert((b.id(), i));
        }
        if matches!(b, Block::Stop { id, .. } if !id.is_empty()) {
            elem.get_or_insert((b.id(), 0));
        }
    });
    stop.or(elem)
}

/// 要素の面の値の行: 基本は要素のブロックの写しに書き（[`ElemDoc::ops`]）、状態は状態の面の上書きの並び
/// （[`lensbench_docedit::combo::state_face_ops`]）。ロックした要素は変えない。並びの値（非球面係数など）の 1 つの番号を
/// やめるのは、その番号だけ基本の値に戻す（状態の上書きは並びごと）
fn face_ops(
    t: &Project,
    gv: &GuiView,
    f: &Face,
    st: Option<&str>,
    v: Option<&Val>,
    view: &View,
    now: FaceNow,
) -> Option<Result<CellOps, String>> {
    use lensbench_docedit::combo::state_face_ops;
    let none = || Some(Ok((Vec::new(), None)));
    // 面を文書に持たない要素（BS・プリズム・つなぎ・通過。面は種類から作る）の面の値は書かない（組合せも書かなかった）
    if find_block(&t.blocks, &f.id)?.faces().is_none() {
        return none();
    }
    let d = McDoc::of(t, gv.state.as_deref(), &gv.sys_own);
    let raw = |st: Option<&str>| f.raw(&d, st, now, &view.base_cache);
    let Some(v) = v else {
        let n = st?;
        let one = match f.idx {
            Some(i) => match (d.face(&f.id, n, f.surf, &f.field), raw(None)) {
                (Some(Value::Array(mut a)), Some(Value::Array(b))) => {
                    if i < a.len() {
                        a[i] = b.get(i).cloned().unwrap_or(Value::from(0.0));
                    }
                    (a != b).then_some(Value::Array(a))
                }
                _ => None,
            },
            None => None,
        };
        let ops = state_face_ops(t, n, &f.id, f.surf, &f.field, one)?;
        return Some(Ok((ops, None)));
    };
    if gv.is_locked(&f.id) {
        return none();
    }
    let Some(x) = face_json(&f.field, v, f.idx, raw(st).as_ref()) else {
        return none();
    };
    match st {
        Some(n) => Some(Ok((
            state_face_ops(t, n, &f.id, f.surf, &f.field, Some(x))?,
            None,
        ))),
        None => {
            let before = ElemDoc::read(t, None, &f.id)?;
            let mut e = before.clone();
            // 表の欄は数の値で、面の種類を変えない（上書きで書けない値にならない）
            if e.pick.write_face(f.surf, &f.field, x).is_err() {
                return none();
            }
            Some(e.ops(&before, t, None).map(|ops| (ops, None)))
        }
    }
}
