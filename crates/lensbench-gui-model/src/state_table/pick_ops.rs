//! マルチコンフィグの表のピックアップ（[`McEdit::Pick`]）と行を足す・消す（[`McEdit::AddRow`]・[`McEdit::RemoveRows`]）を、
//! 組合せの写しを使わず文書の操作にする。ピックアップは文書の状態の `picks` に書き、求めた値も状態の値に書く（文書から
//! 作った組合せが同じ文書を書き戻すように）。やめるときは今の値を状態の値に残す（組合せと同じ）

use super::cells::CellOps;
use super::picks::{self, Src};
use super::{Cx, Face, FaceNow, Item, McDoc, McEdit, McRead, SysQ, Val, View};
use lensbench_docedit::doc_edit as de;
use lensbench_docedit::gui_view::GuiView;
use lensbench_project::doc_ops::{apply, find_block, DocOp};
use lensbench_project::state_picks::{FaceAt, ItemAt, StatePick, SystemAt, ValueAt};
use lensbench_project::{Block, Project};

/// 当てた後の文書を持ちながら操作を積む（見え方も一緒に）
struct Seq {
    doc: Project,
    ops: Vec<DocOp>,
    view: Option<GuiView>,
}

impl Seq {
    fn new(t: &Project) -> Seq {
        Seq {
            doc: t.clone(),
            ops: Vec::new(),
            view: None,
        }
    }

    fn push(&mut self, ops: Vec<DocOp>) -> Result<(), String> {
        if !ops.is_empty() {
            self.doc = apply(&self.doc, &ops)?;
            self.ops.extend(ops);
        }
        Ok(())
    }

    fn gv<'a>(&'a self, gv: &'a GuiView) -> &'a GuiView {
        self.view.as_ref().unwrap_or(gv)
    }

    fn done(self) -> CellOps {
        (self.ops, self.view)
    }
}

impl McEdit {
    /// ピックアップ・行を足す・消すの編集を文書 t の操作にする（gv は今の見え方、c は群の番号と要素の場所を引くため）。
    /// ほかの編集・文書に id の無い行は None（呼ぶ側はほかの道を試し、無ければ断る）
    pub(super) fn row_ops(
        &self,
        t: &Project,
        c: &dyn McRead,
        gv: &GuiView,
        view: &View,
        now: FaceNow,
    ) -> Option<Result<CellOps, String>> {
        let mut s = Seq::new(t);
        let r = match self {
            McEdit::Pick(it, n, Some(a)) => set_pick(&mut s, c, gv, view, now, it, n, a),
            McEdit::Pick(it, n, None) => drop_pick(&mut s, c, gv, view, now, it, n),
            McEdit::AddRow(it) => add_row(&mut s, gv, view, now, it),
            McEdit::WithPicks(n, rows) => with_picks(&mut s, c, gv, n, rows),
            McEdit::RemoveRows(its) => {
                let mut r = Some(Ok(()));
                for it in its {
                    r = remove_row(&mut s, c, gv, view, now, it);
                    if !matches!(r, Some(Ok(()))) {
                        break;
                    }
                }
                r
            }
            _ => return None,
        };
        match r? {
            Ok(()) => Some(Ok(s.done())),
            Err(e) => Some(Err(e)),
        }
    }
}

/// 状態 n の行 it を、元 src の値 × k ＋ o にする。空気の行（先と元）は先に空気に id を付ける。求めた値も状態の値に
/// 書く（組合せはピックアップの値を状態の値に書いて持つので、文書から作った組合せと同じ文書になるように）
#[allow(clippy::too_many_arguments)]
fn set_pick(
    s: &mut Seq,
    c: &dyn McRead,
    gv: &GuiView,
    view: &View,
    now: FaceNow,
    it: &Item,
    n: &str,
    (src, k, o): &(Src, f64, f64),
) -> Option<Result<(), String>> {
    let (k, o) = (*k, *o);
    let from = (!src.row.is_empty())
        .then(|| picks::row_item(it.id(), &src.row))
        .flatten();
    let mut airs = [None, None];
    for (r, a) in std::iter::once(it).chain(from.as_ref()).zip(&mut airs) {
        if let Item::Air(id) = r {
            let (ops, air) = de::name_air_ops(&s.doc, id)?;
            if let Err(e) = s.push(ops) {
                return Some(Err(e));
            }
            *a = Some(air);
        }
    }
    let d = McDoc::of(&s.doc, gv.state.as_deref(), &gv.sys_own);
    let to = doc_row(&d, &s.doc, it, airs[0].as_deref())?;
    let src_row = match &from {
        Some(r) => Some(doc_row(&d, &s.doc, r, airs[1].as_deref())?),
        None => None,
    };
    let mut list = s.doc.states.iter().find(|x| x.name == n)?.picks.clone();
    let pk = StatePick {
        to,
        from: src.from.clone(),
        src: src_row,
        scale: k,
        offset: o,
    };
    match list.iter().position(|p| row_of(&d, p) == Some(it.clone())) {
        Some(i) => list[i] = pk,
        None => list.push(pk),
    }
    drop(d);
    if let Err(e) = s.push(vec![DocOp::SetPicks {
        state: n.to_string(),
        picks: list,
    }]) {
        return Some(Err(e));
    }
    let d = McDoc::of(&s.doc, gv.state.as_deref(), &gv.sys_own);
    let cx = Cx {
        now,
        cache: &view.base_cache,
    };
    match it.shown(&d, Some(n), &cx) {
        Some(v) => value_ops(s, c, gv, view, now, it, n, Some(v)),
        None => Some(Ok(())),
    }
}

/// 状態 n の行 it のピックアップをやめる: 今の値（ピックアップで求めた値）を状態の値に残す
fn drop_pick(
    s: &mut Seq,
    c: &dyn McRead,
    gv: &GuiView,
    view: &View,
    now: FaceNow,
    it: &Item,
    n: &str,
) -> Option<Result<(), String>> {
    let d = McDoc::of(&s.doc, gv.state.as_deref(), &gv.sys_own);
    let mut list = s.doc.states.iter().find(|x| x.name == n)?.picks.clone();
    let Some(i) = list.iter().position(|p| row_of(&d, p) == Some(it.clone())) else {
        return Some(Ok(()));
    };
    let cx = Cx {
        now,
        cache: &view.base_cache,
    };
    let v = it.shown(&d, Some(n), &cx);
    list.remove(i);
    if let Err(e) = s.push(vec![DocOp::SetPicks {
        state: n.to_string(),
        picks: list,
    }]) {
        return Some(Err(e));
    }
    match v {
        Some(v) => value_ops(s, c, gv, view, now, it, n, Some(v)),
        None => Some(Ok(())),
    }
}

/// 状態 n を写した状態を n の右に足し、行 rows をどれも n のピックアップにする（OpticStudio の Insert Config with
/// Pickups、足した状態の値は n と同じ）。ロックした行・ピックアップを持てない行・文書に書けない行（空気を置けない
/// 空気の行も）は除く。空気の行は先に空気に id を付ける
fn with_picks(
    s: &mut Seq,
    c: &dyn McRead,
    gv: &GuiView,
    n: &str,
    rows: &[Item],
) -> Option<Result<(), String>> {
    let name = super::free_state_name(c, n);
    let mut list = Vec::new();
    for it in rows {
        if it.locked(c) || !picks::pickable(c, it) {
            continue;
        }
        // 空気の行は空気に id を付けてから指す（ピックアップを書けない行には付けない）。空気を置けない・名前を付けられ
        // ない空気の行（往路を戻る鏡・口の先に要素を持つ BS など）は飛ばす
        let (named, air) = match it {
            Item::Air(id) => {
                let Some((ops, air)) = de::name_air_ops(&s.doc, id) else {
                    continue;
                };
                (ops, Some(air))
            }
            _ => (Vec::new(), None),
        };
        let q = match apply(&s.doc, &named) {
            Ok(q) => q,
            Err(e) => return Some(Err(e)),
        };
        let d = McDoc::of(&q, gv.state.as_deref(), &gv.sys_own);
        let Some(to) = doc_row(&d, &q, it, air.as_deref()) else {
            continue;
        };
        drop(d);
        if let Err(e) = s.push(named) {
            return Some(Err(e));
        }
        list.push((
            picks::key_of(it).0.is_some(),
            StatePick {
                to,
                from: n.to_string(),
                src: None,
                scale: 1.0,
                offset: 0.0,
            },
        ));
    }
    // 組合せの行（系の値・群の移動）のピックアップを先に、要素の行は後に（保存の並び。組合せの書き出しと同じ）
    list.sort_by_key(|(own, _)| *own);
    let list: Vec<StatePick> = list.into_iter().map(|(_, p)| p).collect();
    let mut ops = vec![DocOp::AddState {
        state: name.clone(),
        from: Some(n.to_string()),
        after: Some(n.to_string()),
    }];
    if !list.is_empty() {
        ops.push(DocOp::SetPicks {
            state: name,
            picks: list,
        });
    }
    Some(s.push(ops))
}

/// 行を足す: 状態が無ければ構成を 2 つ足し（今の状態は 2 つ目）、面の行はどの状態にも今の値を状態の値として書く
/// （状態がもう基本と違う値を持てばそのまま）。ほかの行は見え方の足した行だけ（呼ぶ側）
fn add_row(
    s: &mut Seq,
    gv: &GuiView,
    view: &View,
    now: FaceNow,
    it: &Item,
) -> Option<Result<(), String>> {
    if s.doc.states.is_empty() {
        let add = |name: &str, from: Option<&str>| DocOp::AddState {
            state: name.into(),
            from: from.map(str::to_string),
            after: None,
        };
        let ops = vec![add("State 1", None), add("State 2", Some("State 1"))];
        if let Err(e) = s.push(ops) {
            return Some(Err(e));
        }
        let mut v = gv.clone();
        v.state = Some("State 2".into());
        s.view = Some(v);
    }
    let Item::Face(f) = it else {
        return Some(Ok(()));
    };
    find_block(&s.doc.blocks, &f.id)?.faces()?;
    let gv = s.gv(gv).clone();
    let d = McDoc::of(&s.doc, gv.state.as_deref(), &gv.sys_own);
    let key = Face {
        idx: None,
        ..f.clone()
    };
    let mut ops = Vec::new();
    for n in d.states() {
        if d.face(&f.id, &n, f.surf, &f.field).is_some() {
            continue;
        }
        let Some(v) = key.raw(&d, Some(&n), now, &view.base_cache) else {
            continue;
        };
        let q = apply(&s.doc, &ops).ok()?;
        ops.extend(lensbench_docedit::elem::state_face_ops(
            &q,
            &n,
            &f.id,
            f.surf,
            &f.field,
            Some(v),
        )?);
    }
    Some(s.push(ops))
}

/// 行を消す: 行のピックアップを全部やめ、どの状態の値も基本の値に戻す（コメント行は見え方の編集）
fn remove_row(
    s: &mut Seq,
    c: &dyn McRead,
    gv: &GuiView,
    view: &View,
    now: FaceNow,
    it: &Item,
) -> Option<Result<(), String>> {
    if matches!(it, Item::Comment(_)) {
        return None;
    }
    let d = McDoc::of(&s.doc, gv.state.as_deref(), &gv.sys_own);
    let ops: Vec<DocOp> = (s.doc.states.iter())
        .filter(|x| x.picks.iter().any(|p| row_of(&d, p) == Some(it.clone())))
        .map(|x| DocOp::SetPicks {
            state: x.name.clone(),
            picks: (x.picks.iter())
                .filter(|p| row_of(&d, p) != Some(it.clone()))
                .cloned()
                .collect(),
        })
        .collect();
    drop(d);
    if let Err(e) = s.push(ops) {
        return Some(Err(e));
    }
    let names: Vec<String> = s.doc.states.iter().map(|x| x.name.clone()).collect();
    for n in names {
        match value_ops(s, c, gv, view, now, it, &n, None)? {
            Ok(()) => {}
            Err(e) => return Some(Err(e)),
        }
    }
    Some(Ok(()))
}

/// 行 it の状態 n の値を v にする（None はやめる）操作を積む
#[allow(clippy::too_many_arguments)]
fn value_ops(
    s: &mut Seq,
    c: &dyn McRead,
    gv: &GuiView,
    view: &View,
    now: FaceNow,
    it: &Item,
    n: &str,
    v: Option<Val>,
) -> Option<Result<(), String>> {
    let ops = match (it, v) {
        (Item::On(id), Some(Val::Bool(b))) => {
            find_block(&s.doc.blocks, id)?;
            de::on_ops(&s.doc, id, Some(n), Some(b))?
        }
        (Item::On(id), None) => {
            find_block(&s.doc.blocks, id)?;
            de::on_ops(&s.doc, id, Some(n), None)?
        }
        (Item::Air(id), Some(Val::Num(x))) => {
            find_block(&s.doc.blocks, id)?;
            de::air_ops(&s.doc, id, Some(n), Some(x))?
        }
        // 操作にできない空気（後に空気を置けない鏡・入れ子の群や BS の後）は、状態が値を持たなければやめるものも
        // 無い。値を持てば断る
        (Item::Air(id), None) => {
            find_block(&s.doc.blocks, id)?;
            match de::air_ops(&s.doc, id, Some(n), None) {
                Some(ops) => ops,
                None => {
                    let d = McDoc::of(&s.doc, None, &Default::default());
                    if d.own(it, n) {
                        return None;
                    }
                    Vec::new()
                }
            }
        }
        (Item::On(_) | Item::Air(_), Some(_)) => return Some(Ok(())),
        (it, v) => {
            let e = match v {
                Some(v) => McEdit::Set(it.clone(), Some(n.to_string()), v),
                None => McEdit::Clear(it.clone(), n.to_string()),
            };
            let gv = s.gv(gv).clone();
            match e.cell_ops(&s.doc, c, &gv, view, now)? {
                Ok((ops, nv)) => {
                    // 系の値の行は「状態だけの系の値を使う」の印も変わりうる
                    if nv.is_some() {
                        s.view = nv;
                    }
                    ops
                }
                Err(e) => return Some(Err(e)),
            }
        }
    };
    Some(s.push(ops))
}

/// 文書のピックアップ p の先の行（表の行にできなければ None）
fn row_of(d: &McDoc, p: &StatePick) -> Option<Item> {
    picks::pick_row(d, p).map(|(_, it, _)| it)
}

/// 表の行 it の、文書の状態のピックアップの行（[`picks::pick_row`] の逆。air は空気の行の空気の id）。書けなければ None。
/// 組合せの版（picks.rs の `item_row`）と同じ写し方で、写しの差の道を消すときに組合せの版を消す
fn doc_row(d: &McDoc, t: &Project, it: &Item, air: Option<&str>) -> Option<ValueAt> {
    let id = |id: &str| {
        find_block(&t.blocks, id)?;
        Some(id.to_string())
    };
    let item = |l: &str, item: String| -> Option<ValueAt> {
        Some(ValueAt::Item(ItemAt {
            block: id(l)?,
            item,
        }))
    };
    let sys = |s: String| Some(ValueAt::System(SystemAt { system: s }));
    match it {
        Item::Sys(q) => sys(match q {
            SysQ::Wave(i) => format!("wavelengths/{i}/um"),
            SysQ::WaveW(i) => format!("wavelengths/{i}/weight"),
            SysQ::Primary => "primary".into(),
            SysQ::ApType => "aperture/type".into(),
            SysQ::ApValue => "aperture/value".into(),
            SysQ::FieldType => "fields/type".into(),
            SysQ::FieldX(i) => format!("fields/points/{i}/0"),
            SysQ::FieldY(i) => format!("fields/points/{i}/1"),
            SysQ::FieldW(i) => format!("fields/weights/{i}"),
            SysQ::ObjDist => "object_distance".into(),
            SysQ::Telecentric => "telecentric".into(),
            SysQ::Temperature => "environment/temperature_c".into(),
            SysQ::Pressure => "environment/pressure_atm".into(),
            SysQ::AdjustIndex => "environment/adjust_index".into(),
        }),
        Item::Path => sys("path".into()),
        Item::Face(f) if !f.field.starts_with(lensbench_docedit::face_items::CB_FIELD) => {
            Some(ValueAt::Face(FaceAt {
                block: id(&f.id)?,
                surface: f.surf,
                field: picks::face_key(&f.field)?.to_string(),
                index: f.idx,
            }))
        }
        Item::On(l) => item(l, "on".into()),
        Item::Air(_) => Some(ValueAt::Item(ItemAt {
            block: air?.to_string(),
            item: "t".into(),
        })),
        Item::Config(l) => {
            let zmx = matches!(find_block(&t.blocks, l)?, Block::Import { .. })
                && !d.elems().iter().any(|e| e.id == *l && e.range);
            item(l, if zmx { "source/config" } else { "config" }.into())
        }
        Item::Place(l, k) if *k < 2 => item(l, format!("decenter/{k}")),
        Item::Place(l, k) => item(l, format!("tilt/{}", k - 2)),
        Item::ZShift(l, g) => item(l, format!("groups/{g}/shift")),
        Item::Shift(g) => item(d.groups().get(*g)?, "shift".into()),
        Item::Face(_) | Item::Stop | Item::Comment(_) | Item::Sensor(_) | Item::Source(_) => None,
    }
}
