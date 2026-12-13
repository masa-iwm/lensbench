//! 多重構成の表の編集（[`McEdit`]）: 文書の操作にして当て、できなければ組合せに当てる

use super::{apply_picks, picks, Cx, FaceNow, Item, Val, View};
use crate::combo::Combo;
use crate::combo_tree::Loc;
use crate::gui_view::GuiView;
use lensbench_combo::sys_parts::SysParts;
use serde_json::Value;

/// 編集の文書の操作と、窓が同じ編集を当てた組合せ（あれば当てる側が合わせる代わりに使う）
pub(crate) type EditOps = (Vec<lensbench_project::doc_ops::DocOp>, Option<Combo>);

/// 表の編集のうち文書を変えるもの。窓を描いた後に当てる側が文書の操作にして当て（[`McEdit::ops`]）、操作に
/// できなければ組合せに当てる（[`McEdit::apply_combo`]）
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum McEdit {
    /// 行の、状態（None は基本）の値
    Set(Item, Option<String>, Val),
    /// 行の、状態の値をやめる
    Clear(Item, String),
    /// 状態を足す（from の値を写す・after のすぐ後に。省くと最後）
    AddState {
        name: String,
        from: Option<String>,
        after: Option<String>,
    },
    /// 状態を d だけ動かす（列の入れ替え）
    MoveState(String, isize),
    RemoveState(String),
    /// 状態の名前を変える（名前は確かめてある）
    RenameState(String, String),
    /// 行の、状態の値を元（[`picks::Src`]）× 倍率 ＋ オフセットにする（None はピックアップを外す）
    Pick(Item, String, Option<(picks::Src, f64, f64)>),
    /// 行を足す: どの状態も今の値を持つ（面の行。ほかの行は見え方の足した行だけ）
    AddRow(Item),
    /// 行を消す: どの状態の値も基本の値に戻し、行のピックアップも外す（コメント行は含まない）
    RemoveRows(Vec<Item>),
    /// 今の状態（None は基本）にする（見え方）
    Current(Option<String>),
    /// コメント行を足す（見え方。状態が無ければ構成を 2 つ足す）
    AddComment,
    /// コメント行（番号）を消す（見え方。後ろの行の番号が詰まる）
    RemoveComments(Vec<usize>),
    /// 表の行の並びをこの順にする（見え方）
    Order(Vec<Item>),
    /// 状態を写し、行 rows をどれもその状態のピックアップにした状態をその右に足す
    WithPicks(String, Vec<Item>),
}

impl McEdit {
    /// 編集する行
    fn item(&self) -> Option<&Item> {
        match self {
            McEdit::Set(it, ..)
            | McEdit::Clear(it, _)
            | McEdit::Pick(it, ..)
            | McEdit::AddRow(it) => Some(it),
            _ => None,
        }
    }

    /// 組合せに当てる（前の当て方）。値を変えたらピックアップの先にも当てる
    pub(crate) fn apply_combo(&self, c: &mut Combo, view: &View, now: FaceNow) {
        let cx = Cx {
            now,
            cache: &view.base_cache,
        };
        match self {
            McEdit::Set(it, st, v) => it.set(c, st.as_deref(), v.clone(), &cx),
            McEdit::Clear(it, n) => it.clear_cx(c, n, &cx),
            McEdit::AddState { name, from, after } => {
                c.add_state(name, from.as_deref());
                if let Some(a) = after.as_deref().filter(|a| Some(*a) != from.as_deref()) {
                    c.place_state_after(name, a);
                }
            }
            McEdit::MoveState(n, d) => {
                c.move_state(n, *d);
            }
            McEdit::RemoveState(n) => c.remove_state(n),
            McEdit::RenameState(a, b) => {
                let _ = c.rename_state(a, b);
            }
            McEdit::Pick(it, n, a) => pick_combo(c, it, n, a),
            McEdit::AddRow(it) => super::add_row_values(c, it, &view.base_cache, now),
            McEdit::RemoveRows(its) => {
                for it in its {
                    super::remove_row_values(c, it, &view.base_cache, now);
                }
            }
            McEdit::Current(s) => c.state.clone_from(s),
            McEdit::AddComment => super::add_comment(c),
            McEdit::RemoveComments(ks) => {
                let mut ks = ks.clone();
                ks.sort_unstable_by(|a, b| b.cmp(a));
                for k in ks {
                    super::remove_row_values(c, &Item::Comment(k), &view.base_cache, now);
                }
            }
            McEdit::Order(rows) => picks::set_order(c, rows),
            McEdit::WithPicks(n, rows) => {
                picks::add_state_with_picks(c, n, rows);
            }
        }
        apply_picks(c, &view.base_cache, now);
    }

    /// 状態の列を足す・消す・名前を変える編集の後の見え方（[`Combo::add_state`]・`remove_state`・`rename_state` と
    /// 同じく、足した状態を今の状態にし、写した状態のコメントと「状態だけの値を使う」の印を写す）。見え方が変わら
    /// ない編集は None
    pub(crate) fn view_after(&self, v: &GuiView, c: &Combo) -> Option<GuiView> {
        let mut v = v.clone();
        let add = |v: &mut GuiView, name: &str, from: Option<&str>| {
            if let Some(f) = from.filter(|f| c.has_state(f)) {
                for m in &mut v.mc_comments {
                    if let Some(t) = m.values.get(f).cloned() {
                        m.values.insert(name.to_string(), t);
                    }
                }
                if v.sys_own.contains(f) {
                    v.sys_own.insert(name.to_string());
                }
            }
            v.state = Some(name.to_string());
        };
        match self {
            McEdit::AddState { name, from, .. } => add(&mut v, name, from.as_deref()),
            McEdit::WithPicks(n, _) => add(&mut v, &c.free_state_name(n), Some(n)),
            McEdit::RemoveState(n) => {
                for m in &mut v.mc_comments {
                    m.values.remove(n);
                }
                v.sys_own.remove(n);
                if v.state.as_deref() == Some(n) {
                    v.state = None;
                }
            }
            McEdit::RenameState(a, b) => {
                for m in &mut v.mc_comments {
                    if let Some(t) = m.values.remove(a) {
                        m.values.insert(b.clone(), t);
                    }
                }
                if v.sys_own.remove(a) {
                    v.sys_own.insert(b.clone());
                }
                if v.state.as_deref() == Some(a) {
                    v.state = Some(b.clone());
                }
            }
            _ => return None,
        }
        Some(v)
    }

    /// 見え方の編集（今の状態・コメント行・行の並び）: 文書の操作（コメント行を足すときに足す状態）と、編集した
    /// 見え方 v。見え方の編集でなければ None
    pub(crate) fn view_edit(
        &self,
        v: &GuiView,
        c: &Combo,
    ) -> Option<(Vec<lensbench_project::doc_ops::DocOp>, GuiView)> {
        use lensbench_project::doc_ops::DocOp;
        let mut v = v.clone();
        let mut ops = Vec::new();
        match self {
            McEdit::Current(s) => v.state.clone_from(s),
            McEdit::AddComment => {
                // 状態が無ければ構成を 2 つ足す（組合せの add_comment と同じ）
                if c.state_count() == 0 {
                    ops.push(DocOp::AddState {
                        state: "Config 1".into(),
                        from: None,
                        after: None,
                    });
                    ops.push(DocOp::AddState {
                        state: "Config 2".into(),
                        from: Some("Config 1".into()),
                        after: None,
                    });
                    v.state = Some("Config 2".into());
                }
                v.mc_comments.push(Default::default());
            }
            McEdit::RemoveComments(ks) => {
                // 番号の大きい順に消す（消すと後ろの番号が詰まる）
                let mut ks = ks.clone();
                ks.sort_unstable_by(|a, b| b.cmp(a));
                ks.dedup();
                for k in ks {
                    if k >= v.mc_comments.len() {
                        continue;
                    }
                    v.mc_comments.remove(k);
                    v.mc_order = picks::comment_removed(&v.mc_order, k);
                }
            }
            McEdit::Order(rows) => v.mc_order = picks::order_of(c, rows),
            McEdit::Set(Item::Comment(k), st, Val::Text(t)) => {
                let m = v.mc_comments.get_mut(*k)?;
                match st {
                    // 基本と同じ文は状態の値にしない
                    Some(n) if *t == m.base => {
                        m.values.remove(n);
                    }
                    Some(n) => {
                        m.values.insert(n.clone(), t.clone());
                    }
                    None => m.base.clone_from(t),
                }
            }
            McEdit::Clear(Item::Comment(k), n) => {
                v.mc_comments.get_mut(*k)?.values.remove(n);
            }
            _ => return None,
        }
        Some((ops, v))
    }

    /// 文書 t の操作（組合せ c は行の場所を id に引くため）。操作にできなければ None
    pub(crate) fn ops(
        &self,
        t: &lensbench_project::Project,
        c: &Combo,
        view: &View,
        now: FaceNow,
    ) -> Option<Result<EditOps, String>> {
        use lensbench_combo::doc_edit as de;
        use lensbench_project::doc_ops::DocOp;
        if let McEdit::WithPicks(n, rows) = self {
            return Some(Ok(with_picks_ops(t, c, n, rows)?));
        }
        // ピックアップのある表は、状態の列の編集だけを組合せの写しに当てて（ピックアップの先も当てて）差を操作に
        // する（基本の列の編集はピックアップの先の状態も変わる）
        if picks::any(c) || t.states.iter().any(|s| !s.picks.is_empty()) {
            return match self {
                McEdit::Set(_, Some(n), _) | McEdit::Clear(_, n) | McEdit::Pick(_, n, _) => {
                    self.named_cell_ops(t, c, n, view, now)
                }
                McEdit::AddRow(_) | McEdit::RemoveRows(_) => self.rows_ops(t, c, view, now),
                _ => None,
            };
        }
        // 文書のブロックの id（要素が持つ id。組合せが付けた id は文書に無い）
        let id = |l: &str| {
            c.loc_of(l)
                .and_then(|x| c.get(&x))
                .filter(|p| p.id() == l)
                .map(|_| l.to_string())
        };
        let ops = match self {
            McEdit::Set(Item::On(l), st, Val::Bool(b)) => {
                de::on_ops(t, &id(l)?, st.as_deref(), Some(*b))?
            }
            McEdit::Clear(Item::On(l), n) => de::on_ops(t, &id(l)?, Some(n), None)?,
            McEdit::Set(Item::Air(l), st, Val::Num(x)) => {
                de::air_ops(t, &id(l)?, st.as_deref(), Some(x.max(0.0)))?
            }
            McEdit::Clear(Item::Air(l), n) => de::air_ops(t, &id(l)?, Some(n), None)?,
            McEdit::Set(Item::Shift(g), Some(n), Val::Num(x)) => shift_ops(t, c, *g, n, Some(*x))?,
            McEdit::Clear(Item::Shift(g), n) => shift_ops(t, c, *g, n, None)?,
            McEdit::AddState { name, from, after } => vec![DocOp::AddState {
                state: name.clone(),
                from: from.clone(),
                after: after.clone(),
            }],
            McEdit::MoveState(n, d) => {
                let mut names = c.state_list();
                let Some(i) = names.iter().position(|x| x == n) else {
                    return Some(Ok((Vec::new(), None)));
                };
                let j = i as isize + d;
                if j < 0 || j as usize >= names.len() {
                    return Some(Ok((Vec::new(), None)));
                }
                names.remove(i);
                let j = j as usize;
                vec![DocOp::MoveState {
                    state: n.clone(),
                    after: j.checked_sub(1).map(|k| names[k].clone()),
                }]
            }
            McEdit::RemoveState(n) => vec![DocOp::RemoveState { state: n.clone() }],
            McEdit::RenameState(a, b) => vec![DocOp::RenameState {
                state: a.clone(),
                to: b.clone(),
            }],
            McEdit::Set(_, Some(n), _) | McEdit::Clear(_, n) | McEdit::Pick(_, n, _) => {
                return self.named_cell_ops(t, c, n, view, now);
            }
            McEdit::AddRow(_) | McEdit::RemoveRows(_) => return self.rows_ops(t, c, view, now),
            _ => return None,
        };
        Some(Ok((ops, None)))
    }

    /// 行を足す・消す: 組合せの写しに当て、状態ごとの差を操作にする（状態が無ければ足す編集は組合せの道）
    fn rows_ops(
        &self,
        t: &lensbench_project::Project,
        c: &Combo,
        view: &View,
        now: FaceNow,
    ) -> Option<Result<EditOps, String>> {
        let names = c.state_list();
        if names.is_empty() {
            return None;
        }
        let c = &fresh(c, view, now);
        let mut a = c.clone();
        self.apply_combo(&mut a, view, now);
        if a.state_list() != names {
            return None;
        }
        let (pc, pa) = (all_picks(c), all_picks(&a));
        let mut ops = Vec::new();
        for n in &names {
            ops.extend(self.diff_ops(t, c, &a, n, (pc.get(n), pa.get(n)))?);
        }
        Some(Ok((ops, Some(a))))
    }

    /// [`McEdit::state_cell_ops`] の前に、ピックアップの先と元の空気の行で id の無い空気に id を付ける（組合せは
    /// ピックアップを置くときに空気の id を固める）
    fn named_cell_ops(
        &self,
        t: &lensbench_project::Project,
        c: &Combo,
        n: &str,
        view: &View,
        now: FaceNow,
    ) -> Option<Result<EditOps, String>> {
        let mut names = Vec::new();
        let mut q = std::borrow::Cow::Borrowed(t);
        if let McEdit::Pick(it, _, Some((src, ..))) = self {
            let owner = it.id();
            let from = (!src.row.is_empty())
                .then(|| picks::row_item(owner, &src.row))
                .flatten();
            for r in std::iter::once(it).chain(from.as_ref()) {
                if let Item::Air(id) = r {
                    let (o, _) = lensbench_combo::doc_edit::name_air_ops(&q, id)?;
                    if !o.is_empty() {
                        q = std::borrow::Cow::Owned(
                            lensbench_project::doc_ops::apply(&q, &o).ok()?,
                        );
                        names.extend(o);
                    }
                }
            }
        }
        let (ops, a) = self.state_cell_ops(&q, c, n, view, now)?;
        names.extend(ops);
        Some(Ok((names, Some(a))))
    }

    /// 状態 n の列のほかの行: 組合せの写しに当て（当てた写しも返す）、状態 n の値（組合せは書いたまま持つ）の差を `set_state` にする。
    /// 要素・空気の id が付く（文書に無い id を指す）・ほかの状態が変わる・値の無い「状態の系の値を使う」の印だけが
    /// 変わる編集は None
    fn state_cell_ops(
        &self,
        t: &lensbench_project::Project,
        c: &Combo,
        n: &str,
        view: &View,
        now: FaceNow,
    ) -> Option<(Vec<lensbench_project::doc_ops::DocOp>, Combo)> {
        let cx = Cx {
            now,
            cache: &view.base_cache,
        };
        let c = &fresh(c, view, now);
        let mut a = c.clone();
        match self {
            McEdit::Set(it, _, v) => it.set(&mut a, Some(n), v.clone(), &cx),
            McEdit::Clear(it, _) => it.clear_cx(&mut a, n, &cx),
            McEdit::Pick(it, _, p) => pick_combo(&mut a, it, n, p),
            _ => return None,
        }
        // 変えた値をピックアップの先にも（組合せはピックアップの値を状態の値に書いて持つ）
        apply_picks(&mut a, &view.base_cache, now);
        let names = c.state_list();
        if a.state_list() != names
            || names
                .iter()
                .filter(|x| *x != n)
                .any(|x| a.state_ref(x) != c.state_ref(x))
        {
            return None;
        }
        let (pc, pa) = (all_picks(c), all_picks(&a));
        // ほかの状態のピックアップは変わらない
        if names.iter().any(|x| x != n && pc.get(x) != pa.get(x)) {
            return None;
        }
        let ops = self.diff_ops(t, c, &a, n, (pc.get(n), pa.get(n)))?;
        Some((ops, a))
    }

    /// 組合せ c と、編集を当てた写し a の状態 n の差の操作（状態の値・系の値・ピックアップ。p は n のピックアップの
    /// 前と後）。文書に書けない差なら None
    fn diff_ops(
        &self,
        t: &lensbench_project::Project,
        c: &Combo,
        a: &Combo,
        n: &str,
        p: (Option<&Value>, Option<&Value>),
    ) -> Option<Vec<lensbench_project::doc_ops::DocOp>> {
        use lensbench_project::doc_ops::DocOp;
        let (x, y) = (c.state_ref(n)?, a.state_ref(n)?);
        if a.sys_own() != c.sys_own() {
            // 印が付いても、状態が系の値を持てば文書から同じに読める
            let keys = crate::combo::state_sys::SNAP_KEYS;
            let gone = c.sys_own().difference(a.sys_own()).next().is_some();
            if gone || !keys.iter().any(|k| y.system.contains_key(*k)) {
                return None;
            }
        }
        let diff = |p: &serde_json::Map<String, Value>, q: &serde_json::Map<String, Value>| {
            let mut f = serde_json::Map::new();
            for (k, v) in q {
                if p.get(k) != Some(v) {
                    f.insert(k.clone(), v.clone());
                }
            }
            for k in p.keys().filter(|k| !q.contains_key(*k)) {
                f.insert(k.clone(), Value::Null);
            }
            f
        };
        let empty = serde_json::Map::new();
        let obj = |v: Option<&Value>| v.and_then(Value::as_object).cloned().unwrap_or_default();
        let mut ops = Vec::new();
        let mut push = |k: &String, f: serde_json::Map<String, Value>| -> Option<()> {
            if !f.is_empty() {
                lensbench_project::doc_ops::find_block(&t.blocks, k)?;
                ops.push(DocOp::SetState {
                    state: n.to_string(),
                    block: Some(k.clone()),
                    fields: f,
                });
            }
            Some(())
        };
        // 組合せが書いたまま持つ値のうち変わった id。要素とその空気の値は文書に書く形で比べる
        let mut raw: std::collections::BTreeSet<&String> = x
            .set
            .keys()
            .chain(y.set.keys())
            .filter(|k| x.set.get(*k) != y.set.get(*k))
            .collect();
        if !raw.is_empty() {
            let locs: Vec<Loc> = match self.item().and_then(Item::id) {
                Some(id) => c.loc_of(id).into_iter().collect(),
                None => c.all(),
            };
            let airs = c.air_ids();
            for l in locs {
                let (p, q) = (c.elem_state_doc(&l, n), a.elem_state_doc(&l, n));
                let keys: std::collections::BTreeSet<String> =
                    p.keys().chain(q.keys()).cloned().collect();
                for k in &keys {
                    push(k, diff(&obj(p.get(k)), &obj(q.get(k))))?;
                }
                if let Some(e) = c.get(&l) {
                    raw.retain(|k| {
                        !keys.contains(*k)
                            && *k != e.id()
                            && !airs.iter().any(|(m, x)| *m == l && x == *k)
                    });
                }
            }
            // 残り: 名前のある群の値（書いたまま）。ほかは操作にしない
            for k in raw {
                if !c.groups().iter().any(|g| &g.name == k) {
                    return None;
                }
                push(
                    k,
                    diff(
                        x.set.get(k).unwrap_or(&empty),
                        y.set.get(k).unwrap_or(&empty),
                    ),
                )?;
            }
        }
        let f = diff(&c.state_project(n), &a.state_project(n));
        if !f.is_empty() {
            ops.push(DocOp::SetState {
                state: n.to_string(),
                block: None,
                fields: f,
            });
        }
        // 状態 n のピックアップ（文書に書く形で比べる）
        if p.0 != p.1 {
            let q = p.1.cloned().unwrap_or_else(|| Value::Array(Vec::new()));
            ops.push(DocOp::SetPicks {
                state: n.to_string(),
                picks: serde_json::from_value(q).ok()?,
            });
        }
        Some(ops)
    }
}

/// 群 g（組合せの群の番号）の状態 n の移動を x にする操作（None はやめる）。名前の無い群・文書に無い群は None
fn shift_ops(
    t: &lensbench_project::Project,
    c: &Combo,
    g: usize,
    n: &str,
    x: Option<f64>,
) -> Option<Vec<lensbench_project::doc_ops::DocOp>> {
    let d = c.groups().into_iter().nth(g)?;
    lensbench_project::doc_ops::find_block(&t.blocks, &d.name)?;
    let mut f = serde_json::Map::new();
    f.insert("shift".into(), x.map_or(Value::Null, Value::from));
    Some(vec![lensbench_project::doc_ops::DocOp::SetState {
        state: n.to_string(),
        block: Some(d.name.clone()),
        fields: f,
    }])
}

/// ピックアップの先の値を今の元の値にした組合せ（組合せはピックアップの値を書いて持つが、基本の値が変わっても
/// 書き直さない。文書は状態を当てるときにピックアップを当てるので、差を取る前にそろえる）
fn fresh(c: &Combo, view: &View, now: FaceNow) -> Combo {
    let mut c = c.clone();
    apply_picks(&mut c, &view.base_cache, now);
    c
}

/// ピックアップを組合せに置く・外す
fn pick_combo(c: &mut Combo, it: &Item, n: &str, a: &Option<(picks::Src, f64, f64)>) {
    match a {
        Some((src, k, o)) => picks::set_pick(c, it, n, src, *k, *o),
        None => picks::remove_pick(c, it, n),
    }
}

/// 組合せの状態ごとのピックアップを文書に書く形で（無い状態は入れない。書き出しは 1 回）
fn all_picks(c: &Combo) -> std::collections::BTreeMap<String, Value> {
    let mut v = c.project();
    picks::to_states(c, &mut v);
    v["states"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| Some((s["name"].as_str()?.to_string(), s.get("picks")?.clone())))
        .collect()
}

/// 状態 n を写し、行 rows をどれも n のピックアップにした状態を n の右に足す操作（足した状態の値は n と同じ）。
/// ピックアップは組合せの写しに置いて文書に書く形にする。id の無い空気の行は先に空気に id を付ける
fn with_picks_ops(
    t: &lensbench_project::Project,
    c: &Combo,
    n: &str,
    rows: &[Item],
) -> Option<EditOps> {
    use lensbench_project::doc_ops::DocOp;
    let mut a = c.clone();
    let name = picks::add_state_with_picks(&mut a, n, rows)?;
    let mut ops = Vec::new();
    let mut q = std::borrow::Cow::Borrowed(t);
    for it in rows {
        let Item::Air(id) = it else { continue };
        if picks::pick_of(&a, it, &name).is_none() {
            continue;
        }
        let (o, _) = lensbench_combo::doc_edit::name_air_ops(&q, id)?;
        if !o.is_empty() {
            q = std::borrow::Cow::Owned(lensbench_project::doc_ops::apply(&q, &o).ok()?);
            ops.extend(o);
        }
    }
    ops.extend([DocOp::AddState {
        state: name.clone(),
        from: Some(n.to_string()),
        after: Some(n.to_string()),
    }]);
    if let Some(q) = all_picks(&a).remove(&name) {
        ops.push(DocOp::SetPicks {
            state: name,
            picks: serde_json::from_value(q).ok()?,
        });
    }
    Some((ops, None))
}
