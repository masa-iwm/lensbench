//! 構造の木: 文書の要素（群・BS の口の先も）・状態・光束・光源・機構部品を、上から並ぶ行にする。画面に依らない。
//!
//! 行の並びは文書と見え方から [`Tree::build`] が作り（画面は文書が変わったときだけ作り直す）、開閉・今の行・見える行は
//! [`TreeView`] が持つ。行を押したときにすることは [`Node::act`]、選んでいる行かは [`Node::selected`]（文書の選択
//! [`Selection`] を読むだけで、木は選択を持たない）。画面の側は見える行を描いて、返った [`Act`] を当てる

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use lensbench_project::{Block, Project};

use crate::doc_view::DocView;
use crate::elem::MechExt;
use crate::gui_view::GuiView;
use crate::i18n::tr;
use crate::selection::{FinishAt, Pick, Place, Selection};

/// 木の見出し
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Elements,
    States,
    Beams,
    Sources,
    Mechanics,
    Finishes,
}

/// 行の物
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// システム（何も選ばない）
    System,
    Section(Section),
    /// 先頭に自動で置く絞り
    Lead,
    /// 要素（id）
    Element(String),
    /// 群（id）
    Group(String),
    /// BS（id）の口（0 = B、1 = C、2 = D）の先の並び
    Port(String, usize),
    /// 検出器のブロック（id、系の検出器か。口の先の検出器は系の設定に出ない）
    Detector(String, bool),
    /// 状態（None は基本）
    State(Option<String>),
    Beam(String),
    Source(String),
    Mech(String),
    /// 表面の仕上げ
    Finish(FinishAt),
}

/// 行を押したときにすること
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// 選択を外してシステムの設定を出す
    System,
    /// 選んで右の設定に出す
    Pick(Pick),
    /// 機構部品を選ぶ
    Mech(String),
    /// 状態を選ぶ（見え方）
    State(Option<String>),
}

/// 木の 1 行
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub what: What,
    pub depth: usize,
    pub parent: Option<usize>,
    /// 下の行がある（開閉できる）
    pub kids: bool,
    /// 名前（id・状態の名前など）
    pub name: String,
    /// 名前の横に弱く出す説明（型番・種類）
    pub note: String,
    /// 要素が ON（今の状態・光束で。要素のほかはいつも true）
    pub on: bool,
    /// 今の経路の上にある（要素と検出器のほかはいつも true）。経路の外の物は、経路を替えないと選べない
    pub on_path: bool,
    /// 入っている群が OFF（自分は ON でも系に入らない）
    pub group_off: bool,
    /// 中身をロックした要素
    pub locked: bool,
    /// 位置と後ろの間隔もロックした
    pub placed: bool,
}

impl Node {
    fn new(what: What, name: impl Into<String>, note: impl Into<String>) -> Node {
        Node {
            what,
            depth: 0,
            parent: None,
            kids: false,
            name: name.into(),
            note: note.into(),
            on: true,
            on_path: true,
            group_off: false,
            locked: false,
            placed: false,
        }
    }

    /// 開閉と今の行を覚える鍵（文書が変わっても同じ物は同じ鍵）
    pub fn key(&self) -> String {
        match &self.what {
            What::System => "system".into(),
            What::Section(s) => format!("section:{s:?}"),
            What::Lead => "lead".into(),
            What::Element(id) | What::Group(id) => format!("block:{id}"),
            What::Port(id, i) => format!("port:{i}:{id}"),
            What::Detector(id, _) => format!("detector:{id}"),
            What::State(None) => "base".into(),
            What::State(Some(n)) => format!("state:{n}"),
            What::Beam(n) => format!("beam:{n}"),
            What::Source(n) => format!("source:{n}"),
            What::Mech(n) => format!("mech:{n}"),
            What::Finish(FinishAt::Face(id, k)) => format!("finish:face:{k}:{id}"),
            What::Finish(FinishAt::Edge(id)) => format!("finish:edge:{id}"),
            What::Finish(FinishAt::Mech(n)) => format!("finish:mech:{n}"),
        }
    }

    /// 押したときにすること（見出し・口・経路の外の要素・id の無いブロックは None）
    pub fn act(&self) -> Option<Act> {
        Some(match &self.what {
            What::System | What::Detector(_, true) => Act::System,
            What::Lead => Act::Pick(Pick::Lead),
            What::Element(id) if self.on_path && !id.is_empty() => {
                Act::Pick(Pick::Element(id.clone()))
            }
            What::Group(id) if !id.is_empty() => Act::Pick(Pick::Group(id.clone())),
            What::State(s) => Act::State(s.clone()),
            What::Beam(n) => Act::Pick(Pick::Beam(n.clone())),
            What::Source(n) => Act::Pick(Pick::Source(n.clone())),
            What::Mech(n) => Act::Mech(n.clone()),
            What::Finish(at) => Act::Pick(Pick::Finish(at.clone())),
            _ => return None,
        })
    }

    /// カタログの品をこの行に落としたときに足す所（v・p は今の経路の並びと文書）。要素・群はその後ろ、先頭の絞りと
    /// 要素の見出しは最初の要素の前、システムは並びの最後。落とせない行（経路の外の要素、経路の上に要素の無い群
    /// など）は None
    pub fn drop_place(&self, v: &DocView, p: &Project) -> Option<Place> {
        match (&self.what, self.act()) {
            (What::System, _) => Some(Place::End),
            (What::Section(Section::Elements), _) => Some(Place::Front),
            (What::Element(_) | What::Group(_) | What::Lead, Some(Act::Pick(pick)))
                if self.on_path =>
            {
                let mut s = Selection::default();
                s.set_pick(pick);
                // 最後になるのは、その物が経路の上に見つからないとき（別の腕の最後に入れない）
                Some(s.place(v, p)).filter(|&at| at != Place::End)
            }
            _ => None,
        }
    }

    /// 文書の選択 s がこの行の物を指しているか
    pub fn selected(&self, s: &Selection) -> bool {
        match (&self.what, s.pick()) {
            (What::System, _) => s.is_empty() && s.mech().is_none(),
            (What::Lead, Pick::Lead) => true,
            (What::Element(a), Pick::Element(b))
            | (What::Group(a), Pick::Group(b))
            | (What::Beam(a), Pick::Beam(b))
            | (What::Source(a), Pick::Source(b)) => a == b,
            (What::Finish(a), Pick::Finish(b)) => a == b,
            (What::Mech(n), _) => s.mech() == Some(n),
            _ => false,
        }
    }

    /// 今計算している状態・光束の行か（光束を選んでいれば光束の行だけ）
    pub fn current(&self, v: &GuiView) -> bool {
        match &self.what {
            What::State(s) => v.beam.is_none() && v.state == *s,
            What::Beam(n) => v.beam.as_ref() == Some(n),
            _ => false,
        }
    }
}

/// 木の行の並び（親の行は子の行より前）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tree {
    pub nodes: Vec<Node>,
}

/// 並びを行にする
struct Walk<'a> {
    out: Vec<Node>,
    view: &'a GuiView,
    /// 今の経路の上の要素の id
    path: BTreeSet<&'a str>,
    /// 今の経路の光が終わる並び（その最後の検出器が系の検出器）
    end: Option<&'a [Block]>,
}

impl Walk<'_> {
    fn push(&mut self, mut n: Node, parent: Option<usize>) -> usize {
        n.parent = parent;
        n.depth = parent.map_or(0, |p| self.out[p].depth + 1);
        if let Some(p) = parent {
            self.out[p].kids = true;
            let p = &self.out[p];
            n.group_off = p.group_off || (matches!(p.what, What::Group(_)) && !p.on);
        }
        self.out.push(n);
        self.out.len() - 1
    }

    /// 並び bs の要素を親 parent の下に（top は最上位の並び）
    fn list(&mut self, bs: &[Block], parent: usize, top: bool) {
        for (i, b) in bs.iter().enumerate() {
            let id = b.id().to_string();
            match b {
                Block::Air { .. } => {}
                // 頭の id の無い絞りは系の入射の絞り（要素でない）
                Block::Stop { .. } if top && i == 0 && id.is_empty() => {
                    let n = Node::new(What::Lead, tr("Aperture stop"), "");
                    self.push(n, Some(parent));
                }
                Block::Detector(d) => {
                    let name = if id.is_empty() { &d.kind } else { &id }.clone();
                    let main = i + 1 == bs.len() && self.end.is_some_and(|e| std::ptr::eq(e, bs));
                    let mut n = Node::new(What::Detector(id, main), name, tr("Detector"));
                    n.on_path = main;
                    self.push(n, Some(parent));
                }
                Block::Group { blocks, .. } => {
                    let mut n = Node::new(What::Group(id.clone()), id, tr("Group"));
                    n.on = lensbench_project::rows::is_on(b);
                    let k = self.push(n, Some(parent));
                    self.list(blocks, k, false);
                }
                _ => {
                    let on = lensbench_project::rows::is_on(b);
                    let mut n = Node::new(
                        What::Element(id.clone()),
                        id.as_str(),
                        crate::row_view::block_label(b),
                    );
                    n.on = on;
                    n.on_path = self.path.contains(id.as_str());
                    n.locked = self.view.is_locked(&id);
                    n.placed = n.locked && self.view.place_locked(&id);
                    let k = self.push(n, Some(parent));
                    if let Block::Splitter { spec, .. } = b {
                        self.ports(&id, &spec.ports, k);
                    }
                }
            }
        }
    }

    fn ports(&mut self, id: &str, ports: &lensbench_project::splitter::Ports, parent: usize) {
        let notes = [
            tr("Beyond port B (transmitted)"),
            tr("Beyond port C (reflected)"),
            tr("Beyond port D (returning reflection)"),
        ];
        for (i, l) in [&ports.b, &ports.c, &ports.d].into_iter().enumerate() {
            if l.iter().all(|b| matches!(b, Block::Air { .. })) {
                continue;
            }
            let name = format!("{id}:{}", crate::face_items::PORTS[i]);
            let k = self.push(
                Node::new(What::Port(id.to_string(), i), name, notes[i]),
                Some(parent),
            );
            self.list(l, k, false);
        }
    }

    /// 見出し s と下の行（行が無ければ見出しも出さない）
    fn section(&mut self, s: Section, name: &str, rows: impl IntoIterator<Item = Node>) {
        let mut head = None;
        for n in rows {
            let h = match head {
                Some(h) => h,
                None => self.push(Node::new(What::Section(s), name, ""), None),
            };
            head = Some(h);
            self.push(n, Some(h));
        }
    }
}

impl Tree {
    /// 文書 p（文書の正）と見え方 v から作る。rows は同じ文書と見え方の行（[`DocView::build`]）
    pub fn build(p: &Project, v: &GuiView, rows: &DocView) -> Tree {
        let q = v.shown().and_then(|n| p.with_state(n).ok());
        let shown = q.as_ref().unwrap_or(p);
        let end = lensbench_project::rows::exit(shown);
        let mut w = Walk {
            out: vec![Node::new(What::System, tr("System"), p.name.as_str())],
            view: v,
            path: rows.rows.iter().map(|r| r.id.as_str()).collect(),
            end: shown.exit_list(&end).map(Vec::as_slice),
        };
        let blocks = &shown.blocks;
        if blocks.iter().any(|b| !matches!(b, Block::Air { .. })) {
            let h = w.push(
                Node::new(What::Section(Section::Elements), tr("Elements"), ""),
                None,
            );
            w.list(blocks, h, true);
        }
        if !p.states.is_empty() {
            let base = Node::new(What::State(None), tr("Base"), "");
            let st = (p.states.iter())
                .map(|s| Node::new(What::State(Some(s.name.clone())), s.name.as_str(), ""));
            w.section(
                Section::States,
                tr("States"),
                std::iter::once(base).chain(st),
            );
        }
        let beams =
            (p.beams.iter()).map(|b| Node::new(What::Beam(b.name.clone()), b.name.as_str(), ""));
        w.section(Section::Beams, tr("Beams"), beams);
        let sources =
            (p.sources.iter()).map(|s| Node::new(What::Source(s.id.clone()), s.id.as_str(), ""));
        w.section(Section::Sources, tr("Light sources"), sources);
        let mechs = (p.mechanics.iter())
            .map(|m| Node::new(What::Mech(m.name.clone()), m.name.as_str(), m.item()));
        w.section(Section::Mechanics, tr("Mechanical parts"), mechs);
        let finishes = crate::beam_doc::finishes(p).unwrap_or_default();
        let finishes = (finishes.iter())
            .filter_map(|f| Some((FinishAt::of(f)?, crate::beam_doc::finish_note(f))))
            .map(|(at, note)| Node::new(What::Finish(at.clone()), at.label(), note));
        w.section(Section::Finishes, tr("Surface finishes"), finishes);
        Tree { nodes: w.out }
    }

    /// 選択 s の物の行（機構部品は見ない）
    pub fn picked(&self, s: &Selection) -> Option<usize> {
        (self.nodes.iter()).position(|n| !matches!(n.what, What::Mech(_)) && n.selected(s))
    }
}

/// id が今の経路の終わりの検出器（システムの設定で見る物）か
pub fn is_end_detector(p: &Project, v: &GuiView, id: &str) -> bool {
    let q = v.shown().and_then(|n| p.with_state(n).ok());
    q.as_ref()
        .unwrap_or(p)
        .detector()
        .is_some_and(|d| d.id == id)
}

/// 今の経路の外の要素（経路の終わりの検出器も）id を通る見え方（光束・状態を選び直したもの）。状態を選んでいれば状態から、ほかは光束から探す。
/// 通る光束も状態も無ければ None（基本の経路を変えないと選べない）
pub fn reach(p: &Project, v: &GuiView, id: &str) -> Option<GuiView> {
    let beams = p.beams.iter().map(|b| {
        let mut x = v.clone();
        x.set_beam(p, &b.name);
        x
    });
    let states = std::iter::once(None)
        .chain(p.states.iter().map(|s| Some(s.name.clone())))
        .map(|s| {
            let mut x = v.clone();
            x.set_state(s);
            x
        });
    let passes = |x: &GuiView| {
        let q = x.shown().and_then(|n| p.with_state(n).ok());
        if x.shown().is_some() && q.is_none() {
            return false;
        }
        let q = q.as_ref().unwrap_or(p);
        lensbench_project::rows::rows(q).iter().any(|r| r.id == id)
            || q.detector().is_some_and(|d| d.id == id)
    };
    if v.beam.is_none() && v.state.is_some() {
        states.chain(beams).find(passes)
    } else {
        beams.chain(states).find(passes)
    }
}

/// 木の見え方: 閉じた行・見える行・キーで動く今の行（文書ごとに 1 つ。保存しない）
#[derive(Default)]
pub struct TreeView {
    tree: Rc<Tree>,
    /// 閉じた行の鍵
    closed: BTreeSet<String>,
    /// 見える行（木の番号）
    rows: Vec<usize>,
    /// 今の行の鍵
    cur: Option<String>,
    /// 今の行の番号（見えていなければ None。毎フレーム鍵で探さないよう、行を並べ直したときに引いておく）
    at: Option<usize>,
    /// 前に見た選択（変わったら今の行を合わせる）
    seen: Option<Selection>,
    /// 選び集めた要素・群の行（鍵。まとめて動かす・群にする・外す）と、範囲を選び始めた行
    marks: BTreeSet<String>,
    from: Option<String>,
    /// 引いている行
    pub lift: Option<crate::tree_move::Lift>,
}

impl TreeView {
    pub fn tree(&self) -> &Rc<Tree> {
        &self.tree
    }

    /// 見える行（木の番号）
    pub fn rows(&self) -> &[usize] {
        &self.rows
    }

    pub fn is_open(&self, k: usize) -> bool {
        (self.tree.nodes.get(k)).is_some_and(|n| !self.closed.contains(&n.key()))
    }

    /// 今の行（木の番号。見えていなければ None）
    pub fn cursor(&self) -> Option<usize> {
        self.at
    }

    pub fn set_cursor(&mut self, k: usize) {
        self.cur = self.tree.nodes.get(k).map(Node::key);
        self.find_cursor();
    }

    /// 行 k を集めに入れる・外す（Ctrl+クリック）。集めが空なら、今の行から始める。集められない行なら何もしない。選ぶ行を返す
    pub fn mark(&mut self, k: usize) -> Option<usize> {
        let tree = self.tree.clone();
        let key = |k: usize| {
            let n = tree.nodes.get(k)?;
            crate::tree_move::handle(n).map(|_| n.key())
        };
        let new = key(k)?;
        if self.marks.is_empty() {
            self.marks.extend(self.at.and_then(key));
        }
        self.set_cursor(k);
        self.from = Some(new.clone());
        if self.marks.contains(&new) && self.marks.len() > 1 {
            self.marks.remove(&new);
            // 選んだ物も集めの中に残す
            return (0..tree.nodes.len())
                .find(|&i| key(i).is_some_and(|x| self.marks.contains(&x)));
        }
        self.marks.insert(new);
        Some(k)
    }

    /// 選び始めた行から行 k までの見える要素・群を集める（Shift+クリック・Shift+↑↓）。選ぶ行を返す
    pub fn mark_to(&mut self, k: usize) -> Option<usize> {
        let tree = self.tree.clone();
        let row = |key: &str| self.rows.iter().position(|&r| tree.nodes[r].key() == key);
        let from = (self.from.as_deref().and_then(row))
            .or_else(|| self.rows.iter().position(|&r| Some(r) == self.at))?;
        let to = self.rows.iter().position(|&r| r == k)?;
        let span = &self.rows[from.min(to)..=from.max(to)];
        let rows: Vec<usize> = (span.iter().copied())
            .filter(|&r| crate::tree_move::handle(&tree.nodes[r]).is_some())
            .collect();
        self.from = Some(tree.nodes[self.rows[from]].key());
        self.marks = rows.iter().map(|&r| tree.nodes[r].key()).collect();
        self.set_cursor(k);
        match rows.contains(&k) {
            true => Some(k),
            false => rows.first().copied(),
        }
    }

    /// 集めるのをやめる（1 行だけを選ぶ）
    pub fn unmark(&mut self) {
        self.marks.clear();
        self.from = None;
    }

    /// 行 k が選び集めた行か
    pub fn is_marked(&self, k: usize) -> bool {
        !self.marks.is_empty()
            && (self.tree.nodes.get(k)).is_some_and(|n| self.marks.contains(&n.key()))
    }

    /// 選び集めた要素・群の id（木の順。2 つ以上のときだけ）
    pub fn marked(&self) -> Vec<String> {
        if self.marks.len() < 2 {
            return Vec::new();
        }
        (self.tree.nodes.iter())
            .filter(|n| self.marks.contains(&n.key()))
            .filter_map(|n| crate::tree_move::handle(n).map(str::to_string))
            .collect()
    }

    /// 今の行の物が文書から消えたら、近くの行に移す（次の ↓ が頭へ飛ばない）: 同じ親の次の行、無ければ前の行。
    /// at・rows は前の木 old での今の行と見える行
    fn keep_place(&mut self, old: &Tree, (at, rows): (Option<usize>, Vec<usize>)) {
        let Some(k) = at.filter(|_| self.at.is_none()) else {
            return;
        };
        let key = old.nodes[k].key();
        if self.tree.nodes.iter().any(|n| n.key() == key) {
            return;
        }
        let Some(i) = rows.iter().position(|&r| r == k) else {
            return;
        };
        let now: BTreeMap<String, usize> = (self.rows.iter())
            .map(|&r| (self.tree.nodes[r].key(), r))
            .collect();
        let find = |r: &usize| Some((*r, *now.get(&old.nodes[*r].key())?));
        let next = rows[i + 1..].iter().find_map(find);
        let near = next
            .filter(|(r, _)| old.nodes[*r].parent == old.nodes[k].parent)
            .or_else(|| rows[..i].iter().rev().find_map(find))
            .or(next);
        if let Some((_, to)) = near {
            self.set_cursor(to);
        }
    }

    fn find_cursor(&mut self) {
        let nodes = &self.tree.nodes;
        self.at = (self.cur.as_deref())
            .and_then(|c| (self.rows.iter().copied()).find(|&k| nodes[k].key() == c));
    }

    /// 描く前に、木と文書の選択を合わせる。選択が外（図・表など）で変わっていれば、その物の行までの親を開いて今の行に
    /// し、true を返す（見える所へ送る）
    pub fn sync(&mut self, tree: &Rc<Tree>, sel: &Selection) -> bool {
        if !Rc::ptr_eq(&self.tree, tree) {
            let old = std::mem::replace(&mut self.tree, tree.clone());
            let was = (self.at, std::mem::take(&mut self.rows));
            self.lay();
            self.keep_place(&old, was);
            if !self.marks.is_empty() {
                let now: BTreeSet<String> = self.tree.nodes.iter().map(Node::key).collect();
                self.marks.retain(|k| now.contains(k));
            }
        }
        if self.seen.as_ref() == Some(sel) {
            return false;
        }
        let old = self.seen.replace(sel.clone());
        let mech = sel
            .mech()
            .filter(|m| old.as_ref().and_then(|o| o.mech()) != Some(*m));
        let at = match mech {
            Some(m) => (tree.nodes.iter()).position(|n| n.what == What::Mech(m.to_string())),
            // 選択を外しただけなら、今の行も送りもそのまま（図の空いた所を押すたびに木が頭へ戻らない）
            None if sel.is_empty() => None,
            None => tree.picked(sel),
        };
        // 集めた物の外を選び直したら、集めるのをやめる
        if !at.is_some_and(|k| self.is_marked(k)) {
            self.unmark();
        }
        let Some(k) = at else {
            return false;
        };
        let mut up = tree.nodes[k].parent;
        let mut opened = false;
        while let Some(i) = up {
            opened |= self.closed.remove(&tree.nodes[i].key());
            up = tree.nodes[i].parent;
        }
        if opened {
            self.lay();
        }
        self.set_cursor(k);
        true
    }

    /// 行 k を開く・閉じる。閉じて隠れる今の行は k に移す
    pub fn set_open(&mut self, k: usize, open: bool) {
        let tree = self.tree.clone();
        let Some(n) = tree.nodes.get(k).filter(|n| n.kids) else {
            return;
        };
        let changed = if open {
            self.closed.remove(&n.key())
        } else {
            self.closed.insert(n.key())
        };
        if !changed {
            return;
        }
        let had = self.cursor().is_some();
        self.lay();
        if had && self.cursor().is_none() {
            self.set_cursor(k);
        }
    }

    /// 今の行から d 行だけ動かす（端で止まる。今の行が無ければ、下へは最初・上へは最後の行）。動いた先
    pub fn step(&mut self, d: isize) -> Option<usize> {
        let last = self.rows.len().checked_sub(1)?;
        let at = (self.cursor()).and_then(|c| self.rows.iter().position(|&k| k == c));
        let to = match at {
            Some(i) => i.saturating_add_signed(d).min(last),
            None if d == isize::MAX || (d < 0 && d > isize::MIN) => last,
            None => 0,
        };
        self.set_cursor(self.rows[to]);
        Some(self.rows[to])
    }

    /// ←: 開いていれば閉じる、でなければ親へ移る。移った先（閉じただけなら None）
    pub fn left(&mut self) -> Option<usize> {
        let k = self.cursor()?;
        let n = &self.tree.nodes[k];
        if n.kids && self.is_open(k) {
            self.set_open(k, false);
            return None;
        }
        let up = n.parent?;
        self.set_cursor(up);
        Some(up)
    }

    /// →: 閉じていれば開く、でなければ最初の子へ移る。移った先（開いただけなら None）
    pub fn right(&mut self) -> Option<usize> {
        let k = self.cursor()?;
        if !self.tree.nodes[k].kids {
            return None;
        }
        if !self.is_open(k) {
            self.set_open(k, true);
            return None;
        }
        self.step(1)
    }

    /// 見える行を並べ直す（閉じた行の下を除く）
    fn lay(&mut self) {
        self.rows.clear();
        let mut hide: Option<usize> = None;
        for (k, n) in self.tree.nodes.iter().enumerate() {
            if hide.is_some_and(|d| n.depth > d) {
                continue;
            }
            hide = (n.kids && self.closed.contains(&n.key())).then_some(n.depth);
            self.rows.push(k);
        }
        self.find_cursor();
    }
}
