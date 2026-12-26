//! 文書が変わったときに、設定の中の名前を同じ物に付いて行かせる。id の変更・面の追加と削除は番号・名前を付け替え、指していた
//! 要素・面が無くなった名前には印 [`GONE`] を付ける（`L2?:0.r`・`L1:1?`）。印の付いた名前は計算の側に無い名前なので、回すと
//! 断られる。同じ id の要素を後から足しても、面の番号が詰まっても、別の物を指さない。
//!
//! 設定は文書に入らず、元に戻す・やり直すの段も別なので、文書がどの変更まで進んだ所にあるかを覚えて（[`NameTrack`]）、
//! 戻した文書には逆に当てる

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use lensbench_project::doc_ops::DocOp;
use lensbench_project::group_faces::MovedFaces;
use lensbench_project::row_refs::{row_count, RowList};
use lensbench_project::{reversed_names, Block, Project, ReversedNames};

use super::flip::Flip;
use super::refs::{At, Refs};
use super::rows::{self, RowEvent};

/// 無くなった要素・面を指す名前の印
pub const GONE: char = '?';

/// 覚えておく文書の数（元に戻すの段の数と同じくらい）
const SEEN: usize = 200;

/// 名前を付け替える変更
#[derive(Debug, Clone, PartialEq)]
enum Event {
    /// 要素・群・空気の id
    Rename { from: String, to: String },
    /// 要素 block の面（cb なら座標ブレーク）at の前に 1 つ足した（remove なら at を消した）
    Shift {
        block: String,
        at: usize,
        remove: bool,
        cb: bool,
    },
    /// 群を反転した（中の面の番号・間隔・値の符号が変わった）
    Turn(Box<ReversedNames>),
    /// 要素・群・空気が無くなった
    Gone(String),
    /// 群の中の並びが変わったか群を解いて、群の面の番号が別の面を指すようになった
    Moved(Box<MovedFaces>),
    /// 視野・波長・状態の行が動いた
    Rows(Box<RowEvent>),
}

/// 変更に付いて行った結果
#[derive(Debug, Default, PartialEq)]
pub struct Followed {
    /// 設定が変わったか
    pub changed: bool,
    /// この変更で、指していた物が無くなった名前
    pub lost: Vec<String>,
}

/// 見た文書
#[derive(Clone)]
struct Seen {
    doc: Arc<Project>,
    /// 段の位置
    at: usize,
}

/// 文書の変更と、設定の名前の付け替えの段
#[derive(Default)]
pub struct NameTrack {
    /// 今までに見た文書（新しい方が後ろ）
    seen: VecDeque<Seen>,
    steps: Vec<Vec<Event>>,
    /// 今の設定の名前に当たっている段の数
    at: usize,
}

impl NameTrack {
    /// 今の文書が truth になった。ops は当てた操作のうち名前を付け替える物、undone は元に戻す・やり直すで変わった。設定 sets の
    /// 名前を付いて行かせる
    pub fn follow(
        &mut self,
        ops: &[DocOp],
        undone: bool,
        truth: &Arc<Project>,
        sets: &mut dyn Refs,
    ) -> Followed {
        let Some(Seen { doc: prev, at }) = self.seen.back().cloned() else {
            self.see(truth, 0);
            return Followed::default();
        };
        if Arc::ptr_eq(&prev, truth) {
            return Followed::default();
        }
        let was = all_names(sets);
        // 新しい変更で前に見た文書と同じ物に着いても、戻したのではない（足した要素を消しただけなど）
        let hit = undone.then(|| self.find(truth, at)).flatten();
        let mut changed = self.go(hit.unwrap_or(at), sets);
        if hit.is_none() {
            changed |= self.record(events(ops, &prev, truth), sets);
        }
        self.see(truth, self.at);
        // 印がこの変更で付いた名前だけ（前から付いていた名前は、印の数が変わっても知らせない）
        let mut lost: Vec<String> = Vec::new();
        for (old, new) in was.iter().zip(all_names(sets)) {
            if new.contains(GONE) && !old.contains(GONE) && !lost.contains(&new) {
                lost.push(new);
            }
        }
        Followed { changed, lost }
    }

    /// 今の設定の名前の位置（設定の段と一緒に覚え、戻すときに [`Self::go`] で合わせる）
    pub fn at(&self) -> usize {
        self.at
    }

    /// 設定の段だけを動かした後、設定の名前を今の文書の物にする
    pub fn settle(&mut self, sets: &mut dyn Refs) {
        if let Some(at) = self.seen.back().map(|x| x.at) {
            self.go(at, sets);
        }
    }

    /// 段を捨てる（指す所が無く、設定の段も無いとき）
    pub fn reset(&mut self, truth: &Arc<Project>) {
        *self = NameTrack::default();
        self.see(truth, 0);
    }

    fn see(&mut self, doc: &Arc<Project>, at: usize) {
        let doc = doc.clone();
        self.seen.retain(|x| !Arc::ptr_eq(&x.doc, &doc));
        self.seen.push_back(Seen { doc, at });
        if self.seen.len() > SEEN {
            self.seen.pop_front();
        }
    }

    /// 戻した文書 truth の段の位置: 前に見た文書と同じか、要素と面の数が同じ物（続けて何段も戻すと、間の文書は見ていない
    /// ことがある）
    fn find(&self, truth: &Arc<Project>, now: usize) -> Option<usize> {
        let near = |x: &&Seen| now.abs_diff(x.at);
        let all = || self.seen.iter().rev();
        let same = all().find(|x| Arc::ptr_eq(&x.doc, truth) || *x.doc == **truth);
        let alike = || {
            let new = shape(truth);
            all().filter(|x| shape(&x.doc) == new).min_by_key(near)
        };
        let hit = same.or_else(alike);
        hit.map(|x| x.at)
    }

    /// 設定 sets の名前を、段の位置 to の文書の物にする。変わったか
    pub fn go(&mut self, to: usize, sets: &mut dyn Refs) -> bool {
        let to = to.min(self.steps.len());
        let mut done = false;
        while self.at > to {
            self.at -= 1;
            for e in self.steps[self.at].iter().rev() {
                done |= match e {
                    Event::Turn(n) => sets.flip(&Flip {
                        names: &n.inverse(),
                        undo: true,
                    }),
                    Event::Rows(e) => apply_rows(sets, e, true),
                    e => apply(sets, &|at, s| e.undo(at, s)),
                };
            }
        }
        while self.at < to {
            for e in &self.steps[self.at] {
                done |= match e {
                    Event::Turn(names) => sets.flip(&Flip { names, undo: false }),
                    Event::Rows(e) => apply_rows(sets, e, false),
                    e => apply(sets, &|at, s| e.redo(at, s)),
                };
            }
            self.at += 1;
        }
        done
    }

    /// 新しい変更
    fn record(&mut self, events: Vec<Event>, sets: &mut dyn Refs) -> bool {
        if events.is_empty() {
            return false;
        }
        self.steps.truncate(self.at);
        self.seen.retain(|x| x.at <= self.at);
        self.steps.push(events);
        self.go(self.at + 1, sets)
    }
}

/// 要素の id と面の数、視野・波長・状態の行
fn shape(p: &Project) -> BTreeMap<String, usize> {
    fn walk(bs: &[Block], out: &mut BTreeMap<String, usize>) {
        for b in bs {
            let v = serde_json::to_value(b).unwrap_or_default();
            let n = v["source"]["surfaces"].as_array();
            let n = n.or_else(|| v["surfaces"].as_array()).map_or(0, Vec::len);
            out.insert(b.id().to_string(), n);
            match b {
                Block::Group { blocks, .. } => walk(blocks, out),
                Block::Splitter { spec, .. } => {
                    for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(l, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(&p.blocks, &mut out);
    // 視野・波長の行の数と、状態の並び（要素の id と重ならない鍵で）
    for l in RowList::ALL {
        for s in std::iter::once(None).chain(p.states.iter().map(|s| Some(s.name.as_str()))) {
            out.insert(format!("\0{l:?} {s:?}"), row_count(p, l, s));
        }
    }
    for (i, s) in p.states.iter().enumerate() {
        out.insert(format!("\0{}", s.name), i);
    }
    out
}

/// 設定に、面・要素を指す所があるか
pub fn has_refs(sets: &mut dyn Refs) -> bool {
    let mut any = false;
    sets.each(&mut |_, _| {
        any = true;
        None
    });
    sets.rows(&[], &mut |_, _| {
        any = true;
        None
    });
    any
}

/// 設定の名前の全部（同じ設定なら、いつも同じ並び）
fn all_names(sets: &mut dyn Refs) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    sets.each(&mut |_, s| {
        out.push(s.to_string());
        None
    });
    sets.rows(&[], &mut |at, s| {
        if at != rows::RowAt::StateRow {
            out.push(rows::label(at, s));
        }
        None
    });
    out
}

fn apply_rows(sets: &mut dyn Refs, e: &RowEvent, undo: bool) -> bool {
    let mut done = false;
    sets.rows(e.states(undo), &mut |at, s| {
        let n = e.apply(at, s, undo).filter(|n| n != s);
        done |= n.is_some();
        n
    });
    done
}

fn apply(sets: &mut dyn Refs, f: &dyn Fn(At, &str) -> Option<String>) -> bool {
    let mut done = false;
    sets.each(&mut |at, s| {
        let n = f(at, s).filter(|n| n != s);
        done |= n.is_some();
        n
    });
    done
}

/// 文書 p に書いてある要素・群・空気の id
fn written_ids(p: &Project) -> BTreeSet<String> {
    lensbench_project::refs::ids(&serde_json::json!({ "blocks": p.blocks }))
}

/// 文書 p の要素・群・空気の id と、id の無い空気に付く名前（`L1_air`）
pub fn known(p: &Project) -> BTreeSet<String> {
    let ids = written_ids(p);
    let airs: Vec<String> = (ids.iter())
        .map(|id| lensbench_project::air_name(&ids, id))
        .collect();
    ids.into_iter().chain(airs).collect()
}

/// prev から truth への変更（当てた操作のうち名前を付け替える物が ops）で、名前に起きたこと
fn events(ops: &[DocOp], prev: &Project, truth: &Project) -> Vec<Event> {
    if ops.is_empty() && prev.blocks == truth.blocks {
        return Vec::new();
    }
    let (mut old, new) = (known(prev), known(truth));
    // 文書に書いてある id（書いた空気の名前は、前の要素の id に付いて行かない）
    let mut written = written_ids(prev);
    let renamed: BTreeSet<&String> = (ops.iter())
        .filter_map(|o| match o {
            DocOp::RenameBlock { to, .. } => Some(to),
            _ => None,
        })
        .collect();
    // 前には無かった id: 設定がもうその名前を指していれば、前に消した別の物のこと（今足した物ではない）
    let mut out: Vec<Event> = (new.iter())
        .filter(|x| !old.contains(*x) && !renamed.contains(x))
        .map(|x| Event::Gone(x.clone()))
        .collect();
    let mut states: Vec<String> = prev.states.iter().map(|s| s.name.clone()).collect();
    for (k, o) in ops.iter().enumerate() {
        if let Some(e) = row_event(o, prev, &mut states) {
            out.push(Event::Rows(Box::new(e)));
        }
        match o {
            DocOp::RenameBlock { block, to } => {
                let air = (format!("{block}_air"), format!("{to}_air"));
                let own = [(block.clone(), to.clone()), air];
                // id の無い空気の名前も、前の要素の id に付いて行く
                for (from, to) in own {
                    if old.remove(&from) && (from == *block || !written.contains(&from)) {
                        old.insert(to.clone());
                        if written.remove(&from) {
                            written.insert(to.clone());
                        }
                        out.push(Event::Rename { from, to });
                    }
                }
            }
            DocOp::RenumberSurfaces {
                block,
                at,
                remove,
                coordbrk,
            } => out.push(Event::Shift {
                block: block.clone(),
                at: *at,
                remove: *remove,
                cb: *coordbrk,
            }),
            // 操作は続けて当てるので、前の操作の後の文書で見る
            DocOp::ReverseGroup { group, sizes } => {
                let now = lensbench_project::doc_ops::apply(prev, &ops[..k]);
                let names = now.ok().and_then(|p| reversed_names(&p, group, sizes));
                out.extend(names.map(|n| Event::Turn(Box::new(n))));
            }
            _ => {}
        }
    }
    // 反転は群の面の番号も付け替えるので、並びの変わりとは見ない
    let turned = ops.iter().any(|o| matches!(o, DocOp::ReverseGroup { .. }));
    let moved = MovedFaces::between(prev, truth);
    if !turned && !moved.is_empty() {
        out.push(Event::Moved(Box::new(moved)));
    }
    // 解いた群の面は、群が無くなったと見る前に中の要素の面にする
    out.extend(old.difference(&new).cloned().map(Event::Gone));
    out
}

/// 視野・波長・状態の行を動かす操作 o の変更。states は状態の名前の並び（操作の後の並びにする）
fn row_event(o: &DocOp, prev: &Project, states: &mut Vec<String>) -> Option<RowEvent> {
    if let DocOp::SetProject { rows: Some(r), .. } = o {
        return rows::rows_event(prev, r, states);
    }
    let before = states.clone();
    // after の状態のすぐ後（無ければ no の場所）
    let place = |v: &[String], after: &Option<String>, no: usize| {
        let at = |a: &String| v.iter().position(|x| x == a).map(|i| i + 1);
        after.as_ref().and_then(at).unwrap_or(no)
    };
    let mut renamed = None;
    match o {
        DocOp::AddState { state, after, .. } => {
            let at = place(states, after, states.len());
            states.insert(at, state.clone());
        }
        DocOp::MoveState { state, after } if after.as_ref() != Some(state) => {
            states.retain(|x| x != state);
            let at = place(states, after, 0);
            states.insert(at, state.clone());
        }
        DocOp::RenameState { state, to } => {
            states
                .iter_mut()
                .filter(|x| *x == state)
                .for_each(|x| x.clone_from(to));
            renamed = Some((state.clone(), to.clone()));
        }
        DocOp::RemoveState { state } => states.retain(|x| x != state),
        _ => return None,
    }
    (before != *states).then(|| RowEvent::States {
        before,
        after: states.clone(),
        renamed,
    })
}

/// 名前 s が id を指すなら、その後の残り（`:0.r`・`.shift`・`/L2:1` など。id だけなら空）
fn after<'a>(at: At, s: &'a str, id: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(id)?;
    // 数字だけの id の `7.t` は面の番号の名前と同じ書き方で、面の番号のほうに読む
    let number = at == At::Param && id.bytes().all(|b| b.is_ascii_digit());
    match rest.bytes().next() {
        None => Some(rest),
        Some(b':' | b'/') => Some(rest),
        Some(b'.') if at == At::Param && !number => Some(rest),
        _ => None,
    }
}

/// 要素 block の面を指す名前 s の、面の番号・付いている印の数・残り
fn face<'a>(at: At, s: &'a str, block: &str, cb: bool) -> Option<(usize, usize, &'a str)> {
    let rest = after(at, s, block)?.strip_prefix(':')?;
    let rest = match (rest.strip_prefix("cb"), cb) {
        (Some(r), true) => r,
        (None, false) => rest,
        _ => return None,
    };
    let n = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (i, rest) = rest.split_at(n);
    let marks = rest.chars().take_while(|c| *c == GONE).count();
    Some((i.parse().ok()?, marks, &rest[marks..]))
}

fn marks(n: usize) -> String {
    std::iter::repeat_n(GONE, n).collect()
}

impl Event {
    /// この変更の後の名前（変わらなければ None か同じ字）
    fn redo(&self, at: At, s: &str) -> Option<String> {
        match self {
            Event::Rename { from, to } => Some(format!("{to}{}", after(at, s, from)?)),
            // 前に無くなった同じ名前の物は、印を 1 つ増やして分ける
            Event::Gone(id) => {
                let old = s.strip_prefix(id.as_str())?;
                let n = old.chars().take_while(|c| *c == GONE).count();
                let rest = after(at, s, &format!("{id}{}", marks(n)))?;
                Some(format!("{id}{}{rest}", marks(n + 1)))
            }
            // 群の番号で指していた面を持つ要素の名前に。文書から決められなければ印を付ける
            Event::Moved(m) => m.groups().find_map(|g| {
                let (i, gone, rest) = face(at, s, g, false)?;
                Some(match m.to(g, i).filter(|_| gone == 0) {
                    Some((id, j)) => format!("{id}:{j}{rest}"),
                    None => format!("{g}:{i}{}{rest}", marks(gone + 1)),
                })
            }),
            // 名前だけでは直らない（[`Refs::flip`]）
            Event::Turn(_) | Event::Rows(_) => None,
            Event::Shift {
                block,
                at: k,
                remove,
                cb,
            } => {
                let (i, gone, rest) = face(at, s, block, *cb)?;
                let (i, gone) = match (*remove, gone) {
                    (true, n) if i == *k => (i, n + 1),
                    (_, 1..) => (i, gone),
                    (true, _) if i > *k => (i - 1, 0),
                    (false, _) if i >= *k => (i + 1, 0),
                    _ => (i, 0),
                };
                let cb = if *cb { "cb" } else { "" };
                Some(format!("{block}:{cb}{i}{}{rest}", marks(gone)))
            }
        }
    }

    /// この変更を戻した後の名前
    fn undo(&self, at: At, s: &str) -> Option<String> {
        match self {
            Event::Rename { from, to } => Event::Rename {
                from: to.clone(),
                to: from.clone(),
            }
            .redo(at, s),
            Event::Gone(id) => {
                let n = (s.strip_prefix(id.as_str())?.chars())
                    .take_while(|c| *c == GONE)
                    .count();
                let rest = after(at, s, &format!("{id}{}", marks(n)))?;
                Some(format!("{id}{}{rest}", marks(n.checked_sub(1)?)))
            }
            // 要素の名前にした物は、戻した文書でも同じ面を指す
            Event::Moved(m) => m.groups().find_map(|g| {
                let (i, gone, rest) = face(at, s, g, false)?;
                Some(format!("{g}:{i}{}{rest}", marks(gone.checked_sub(1)?)))
            }),
            Event::Turn(_) | Event::Rows(_) => None,
            Event::Shift {
                block,
                at: k,
                remove: true,
                cb,
            } => {
                let (i, gone, rest) = face(at, s, block, *cb)?;
                let (i, gone) = match gone {
                    0 if i >= *k => (i + 1, 0),
                    n if n > 0 && i == *k => (i, n - 1),
                    n => (i, n),
                };
                let cb = if *cb { "cb" } else { "" };
                Some(format!("{block}:{cb}{i}{}{rest}", marks(gone)))
            }
            // 足した面を戻すと、その面は無くなる
            Event::Shift {
                block,
                at: k,
                remove: false,
                cb,
            } => Event::Shift {
                block: block.clone(),
                at: *k,
                remove: true,
                cb: *cb,
            }
            .redo(at, s),
        }
    }
}
