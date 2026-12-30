//! 構造の木の行を引いて動かす: 要素・群を並べ替える、群・BS の口の先の並びへ出し入れする操作と、落とす所の決まり。
//! 間隔は前後の入れ替え（[`crate::doc_edit::swap_ops`]）と同じ決まりで決め直す（[`crate::gap_keep`]）。画面の側は [`Lift`] を持ち、
//! ポインタの下の行を [`Lift::over`] に渡して、返った印を描き、離したら操作を当てる

use std::collections::BTreeSet;

use lensbench_project::doc_ops::{self, DocOp};
use lensbench_project::{group_faces, Block, Project};

use crate::doc_edit::{find_block, path_to};
use crate::gui_view::GuiView;
use crate::i18n::{tr, trf};
use crate::row_list::{self, Item, Rows};
use crate::tree::{Node, Tree, TreeView, What};

/// 落とす所
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spot {
    /// この要素・群（id）の前（同じ群の中へ）
    Before(String),
    /// この要素・群の後ろ（同じ群の中へ）
    After(String),
    /// 群の最初
    Head(String),
    /// 群の最後
    Into(String),
    /// BS（id）の口（0 = B、1 = C、2 = D）の先の並びの最初
    Port(String, usize),
    /// 最上位の並びの最初
    Front,
    /// 最上位の並びの最後
    End,
}

/// 落とす所の印: 行の上の線・下の線・行の枠
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Above,
    Below,
    Frame,
}

/// 引いて動かせる行の要素・群の id（光の入口の絞り・検出器・状態など、並びに入らない行は None）
pub fn handle(n: &Node) -> Option<&str> {
    match &n.what {
        What::Element(id) | What::Group(id) if !id.is_empty() => Some(id),
        _ => None,
    }
}

/// 行 n の、上から frac（0〜1）の所に落としたときの落とす所と印。open は下の行を開いて見せているか。落とせない行は None
fn spot(n: &Node, frac: f32, open: bool) -> Option<(Spot, Mark)> {
    let half = if frac < 0.5 { Mark::Above } else { Mark::Below };
    Some(match &n.what {
        What::System => (Spot::End, Mark::Frame),
        What::Section(crate::tree::Section::Elements) | What::Lead => (Spot::Front, Mark::Below),
        What::Group(id) if !id.is_empty() => match frac {
            f if f < 0.25 => (Spot::Before(id.clone()), Mark::Above),
            f if f < 0.75 => (Spot::Into(id.clone()), Mark::Frame),
            _ if open => (Spot::Head(id.clone()), Mark::Below),
            _ => (Spot::After(id.clone()), Mark::Below),
        },
        What::Element(id) if !id.is_empty() => match half {
            Mark::Above => (Spot::Before(id.clone()), half),
            _ => (Spot::After(id.clone()), half),
        },
        What::Port(id, k) => (Spot::Port(id.clone(), *k), Mark::Below),
        What::Detector(id, _) if !id.is_empty() => (Spot::Before(id.clone()), Mark::Above),
        _ => return None,
    })
}

/// 引いている行
#[derive(Debug, Clone, PartialEq)]
pub struct Lift {
    /// 動かす要素・群の id（文書の順）
    pub ids: Vec<String>,
    aim: Option<Aim>,
}

/// 今指している落とす所
#[derive(Debug, Clone, PartialEq)]
struct Aim {
    row: Option<usize>,
    spot: Spot,
    mark: Mark,
    /// 並びが変わるか、落とせない理由
    can: Result<bool, String>,
}

/// 描く印
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    /// 木の行の番号（None は行の下の空いた所）
    pub row: Option<usize>,
    pub mark: Mark,
    /// 行の 1 段内側に入る（群・口の先・見出しの下の最初）
    pub deep: bool,
    /// 落とせない理由（落とせるなら None）
    pub no: Option<String>,
}

impl Lift {
    /// 木の行 k を引き始める（選び集めた行の 1 つなら、集めた行の全部）。動かせない行は None
    pub fn start(t: &TreeView, k: usize) -> Option<Lift> {
        let id = handle(t.tree().nodes.get(k)?)?.to_string();
        let all = t.marked();
        let ids = match all.contains(&id) {
            true => all,
            false => vec![id],
        };
        Some(Lift { ids, aim: None })
    }

    /// ポインタの下の行 row（木の番号と、行の中の高さ 0〜1。None は行の下の空いた所）を指す。指す所が変わったら true
    pub fn over(
        &mut self,
        (p, v): (&Project, &GuiView),
        t: &TreeView,
        row: Option<(usize, f32)>,
    ) -> bool {
        let to = match row {
            Some((k, frac)) => (t.tree().nodes.get(k))
                .and_then(|n| spot(n, frac, t.is_open(k) && n.kids))
                .map(|(s, m)| (Some(k), s, m)),
            None => Some((None, Spot::End, Mark::Frame)),
        };
        let same = match (&self.aim, &to) {
            (None, None) => true,
            (Some(a), Some((k, s, _))) => a.row == *k && a.spot == *s,
            _ => false,
        };
        if same {
            return false;
        }
        self.aim = to.map(|(row, spot, mark)| Aim {
            can: move_ops(p, v, &self.ids, &spot).map(|ops| !ops.is_empty()),
            row,
            spot,
            mark,
        });
        true
    }

    /// どこも指していない（木の外へ出た）
    pub fn leave(&mut self) {
        self.aim = None;
    }

    /// 描く印（何も変わらない所には出さない）
    pub fn shown(&self) -> Option<Shown> {
        let a = self.aim.as_ref()?;
        let no = match &a.can {
            Ok(false) => return None,
            Ok(true) => None,
            Err(e) => Some(e.clone()),
        };
        let deep = matches!(a.spot, Spot::Head(_) | Spot::Port(..) | Spot::Front);
        Some(Shown {
            row: a.row,
            deep,
            mark: a.mark,
            no,
        })
    }

    /// 離した: 今の文書に当てる操作（指している所が無い・何も変わらないなら空）か、落とせない理由
    pub fn drop(self, p: &Project, v: &GuiView) -> Result<Vec<DocOp>, String> {
        let to = self.aim.map(|a| a.spot);
        to.map_or(Ok(Vec::new()), |to| move_ops(p, v, &self.ids, &to))
    }

    /// 引いている物の名前
    pub fn label(&self) -> String {
        match self.ids.as_slice() {
            [one] => one.clone(),
            all => trf("{} elements", &[&all.len()]),
        }
    }
}

/// 分岐した BS
fn branched(b: &Block) -> bool {
    matches!(b, Block::Splitter { spec, .. } if !spec.ports.is_empty())
}

/// 組合せの並び 1 つ（鍵は [`row_list::home`]）の、行と群の道
struct Line {
    key: String,
    rows: Rows,
    items: Vec<(Item, Vec<String>)>,
}

fn line(p: &Project, key: &str) -> Option<Line> {
    let rows = row_list::rows_at(p, key)?;
    let items = rows.items.iter().cloned().zip(rows.paths()).collect();
    Some(Line {
        key: key.to_string(),
        rows,
        items,
    })
}

/// 要素 id がある並びの鍵
fn key_of(p: &Project, id: &str) -> Result<String, String> {
    row_list::home(p, id)
        .map(|x| x.0)
        .ok_or_else(|| trf("{} is not in the system", &[&id]))
}

/// 動かす要素・群を文書の順に、ほかの動かす群の中の物を除いて
fn tops(p: &Project, ids: &[String]) -> Vec<String> {
    let has = |id: &str| ids.iter().any(|x| x == id);
    let mut all: Vec<(usize, &String)> = Vec::new();
    let order = order(p);
    for id in ids.iter().collect::<BTreeSet<_>>() {
        let Some(path) = path_to(&p.blocks, id) else {
            continue;
        };
        if path[..path.len() - 1].iter().any(|x| has(&x.1)) {
            continue;
        }
        all.push((order.iter().position(|x| x == id).unwrap_or(0), id));
    }
    all.sort();
    all.into_iter().map(|x| x.1.clone()).collect()
}

/// 文書のブロックの id（外の群は中のブロックの前、BS は口の先のブロックの前）
fn order(p: &Project) -> Vec<String> {
    fn walk(bs: &[Block], out: &mut Vec<String>) {
        for b in bs {
            out.push(b.id().to_string());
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
    let mut out = Vec::new();
    walk(&p.blocks, &mut out);
    out
}

/// 要素・群 id を動かせない理由（位置のロック・合流・分岐した BS。群は中の物も）
pub fn refusal(p: &Project, v: &GuiView, id: &str) -> Option<String> {
    fn why(v: &GuiView, b: &Block) -> Option<String> {
        let id = b.id();
        if v.is_locked(id) && v.place_locked(id) {
            return Some(trf("The position of {} is locked", &[&id]));
        }
        match b {
            Block::Join { .. } => Some(trf(
                "{} joins another arm, so it stays at the end of its list",
                &[&id],
            )),
            _ if branched(b) => Some(trf(
                "{} has elements beyond its ports, so it can't be moved",
                &[&id],
            )),
            Block::Group { blocks, .. } => blocks.iter().find_map(|x| why(v, x)),
            _ => None,
        }
    }
    why(v, find_block(&p.blocks, id)?)
}

/// 落とす所の並びの鍵と、今の並びの何番目の行の前か・その群の道。合流と分岐した BS のすぐ後ろは誤り
fn target(p: &Project, to: &Spot) -> Result<(String, usize, Vec<String>), String> {
    let (key, at, path) = place(p, to)?;
    let l = line(p, &key);
    let prev = (at.checked_sub(1)).and_then(|i| Some(&l.as_ref()?.items.get(i)?.0.block));
    match prev {
        Some(b @ Block::Join { .. }) => Err(trf(
            "Nothing can follow {}, where the light joins another arm",
            &[&b.id()],
        )),
        Some(b) if branched(b) => Err(trf(
            "The light leaves {} through its ports: drop on a port or on an element beyond it",
            &[&b.id()],
        )),
        _ => Ok((key, at, path)),
    }
}

/// [`target`] の、置けるかを見ない版
fn place(p: &Project, to: &Spot) -> Result<(String, usize, Vec<String>), String> {
    let whole = |key: &str| line(p, key).ok_or_else(|| tr("Can't be moved here").to_string());
    let join = |x: &(Item, Vec<String>)| matches!(x.0.block, Block::Join { .. });
    let last = |l: &Line| l.items.iter().position(join).unwrap_or(l.items.len());
    let (id, after, inside) = match to {
        Spot::Front => return Ok((String::new(), 0, Vec::new())),
        Spot::End => return Ok((String::new(), last(&whole("")?), Vec::new())),
        Spot::Port(bs, k) => {
            let port = ["b", "c", "d"][(*k).min(2)];
            return Ok((format!("{bs}/{port}"), 0, Vec::new()));
        }
        Spot::Before(id) => (id, false, false),
        Spot::After(id) => (id, true, false),
        Spot::Head(id) => (id, false, true),
        Spot::Into(id) => (id, true, true),
    };
    let key = key_of(p, id)?;
    let l = whole(&key)?;
    let b = find_block(&p.blocks, id).ok_or_else(|| tr("Can't be moved here").to_string())?;
    if matches!(b, Block::Detector(_)) {
        return Ok((key, last(&l), Vec::new()));
    }
    if let Some(i) = l.rows.find(id) {
        return Ok((key, i + usize::from(after), l.items[i].1.clone()));
    }
    // 群: 中の最初の行の前か、最後の行の後ろ
    let within = |x: &(Item, Vec<String>)| x.1.iter().position(|g| g == id);
    let empty = || trf("{} is empty", &[id]);
    let lo = l.items.iter().position(|x| within(x).is_some());
    let lo = lo.ok_or_else(empty)?;
    let hi = l.items.iter().rposition(|x| within(x).is_some());
    let depth = within(&l.items[lo]).ok_or_else(empty)?;
    let path = l.items[lo].1[..depth + usize::from(inside)].to_vec();
    let at = if after { hi.ok_or_else(empty)? + 1 } else { lo };
    Ok((key, at, path))
}

/// 要素・群 ids を to へ、文書の順に並べて動かす操作（何も変わらなければ空）。動かせなければ理由の誤り。
/// 中の物が無くなった群は解く
pub fn move_ops(p: &Project, v: &GuiView, ids: &[String], to: &Spot) -> Result<Vec<DocOp>, String> {
    if let Some(id) = ids.iter().find(|id| find_block(&p.blocks, id).is_none()) {
        return Err(trf("{} is not in the system", &[id]));
    }
    let ids = tops(p, ids);
    if let Some(e) = ids.iter().find_map(|id| refusal(p, v, id)) {
        return Err(e);
    }
    let (key, at, path) = target(p, to)?;
    if let Some(g) = ids.iter().find(|x| path.contains(x)) {
        return Err(trf("{} can't be moved into itself", &[g]));
    }
    // 動かす行のある並びと落とす並び。外の並びから書くと、中の BS の口の先が前の並びに戻らない
    let mut keys = BTreeSet::from([key.clone()]);
    for id in &ids {
        keys.insert(key_of(p, id)?);
    }
    let deep = |k: &String| {
        // 最上位の並びの鍵は空（id の無い空気と取り違えない）
        let bs = k.split_once('/').map(|x| x.0);
        bs.and_then(|bs| path_to(&p.blocks, bs))
            .map_or(0, |x| x.len())
    };
    let mut keys: Vec<String> = keys.into_iter().collect();
    keys.sort_by_key(deep);
    let mut lines = Vec::new();
    for k in &keys {
        lines.push(line(p, k).ok_or_else(|| tr("Can't be moved here").to_string())?);
    }
    let heads: Vec<Block> = lines.iter().flat_map(|l| l.rows.heads().cloned()).collect();
    // 抜く
    let mut before = 0;
    let mut moved: Vec<(usize, Item, Vec<String>)> = Vec::new();
    for l in &mut lines {
        let mut kept = Vec::new();
        for (i, (it, g)) in std::mem::take(&mut l.items).into_iter().enumerate() {
            let own = ids.iter().position(|x| x == it.block.id());
            let grp = ids.iter().enumerate().find_map(|(n, x)| {
                let d = g.iter().position(|y| y == x)?;
                Some((n, d))
            });
            let to = match (own, grp) {
                (Some(n), _) => (n, Vec::new()),
                (None, Some((n, d))) => (n, g[d..].to_vec()),
                (None, None) => {
                    kept.push((it, g));
                    continue;
                }
            };
            before += usize::from(l.key == key && i < at);
            moved.push((to.0, it, [path.clone(), to.1].concat()));
        }
        l.items = kept;
    }
    moved.sort_by_key(|x| x.0);
    // 差し込む
    for l in lines.iter_mut().filter(|l| l.key == key) {
        let at = (at - before).min(l.items.len());
        let new = moved.drain(..).map(|(_, it, g)| (it, g));
        l.items.splice(at..at, new);
    }
    let left: BTreeSet<&String> = lines
        .iter()
        .flat_map(|l| l.items.iter().flat_map(|x| &x.1))
        .collect();
    let gone: Vec<String> = (heads.iter())
        .map(|h| h.id().to_string())
        .filter(|g| !left.contains(g))
        .collect();
    // 空になった群は、先に解く（群の面を指す参照は、中の要素の同じ面を指すようになる）
    if let Some(g) = gone.iter().find(|g| !group_faces::can_leave(p, g)) {
        return Err(faces_stay(g));
    }
    let mut ops: Vec<DocOp> = (gone.into_iter())
        .map(|group| DocOp::Ungroup { group })
        .collect();
    let base = match ops.is_empty() {
        true => p.clone(),
        false => doc_ops::apply(p, &ops)?,
    };
    let mut q = base.clone();
    for l in lines {
        let mut rows = l.rows;
        rows.set_items(l.items, &heads);
        rows.refresh(&base);
        q = row_list::with_rows(&q, &l.key, &rows)
            .ok_or_else(|| tr("Can't be moved here").to_string())?;
    }
    // 1 つだけの要素を群のすぐ前か後ろへ出すと、並びは群を解いただけで同じになる
    if q == base {
        return Ok(ops);
    }
    check_order(p, &q)?;
    let q = crate::gap_keep::settle(&base, &q, &ids)?;
    let q = keep_faces(&base, &q)?;
    ops.extend(doc_ops::diff(&base, &q)?);
    Ok(ops)
}

/// 並びの変わった群の面を番号で指す所を、同じ面に付いて行かせる
pub(crate) fn keep_faces(a: &Project, b: &Project) -> Result<Project, String> {
    group_faces::follow_moved(a, b).map_err(|g| faces_stay(&g))
}

/// 群 g の面を番号で指す所の行き先を決められない
fn faces_stay(g: &str) -> String {
    trf(
        "Surfaces of group {} are named by number elsewhere, so its elements can't be moved in, out or around",
        &[&g],
    )
}

/// 並びの順の決まり: 光を戻すミラーの後ろには何も来ない（前からあった並びは除く）、プリズムをもう 1 度通る所はその
/// プリズムの後ろ
fn check_order(a: &Project, b: &Project) -> Result<(), String> {
    /// 光を戻すミラーで、同じ並びの後ろに物のあるもの
    fn behind(bs: &[Block], out: &mut BTreeSet<String>) {
        let mut back: Option<&str> = None;
        fn list<'b>(bs: &'b [Block], back: &mut Option<&'b str>, out: &mut BTreeSet<String>) {
            for b in bs {
                if let (Some(m), false) = (*back, matches!(b, Block::Air { .. })) {
                    out.insert(m.to_string());
                }
                match b {
                    Block::Mirror { id, back: true, .. } => *back = Some(id),
                    Block::Group { blocks, .. } => list(blocks, back, out),
                    Block::Splitter { spec, .. } => {
                        for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                            behind(l, out);
                        }
                    }
                    _ => {}
                }
            }
        }
        list(bs, &mut back, out);
    }
    let (mut was, mut now) = (BTreeSet::new(), BTreeSet::new());
    behind(&a.blocks, &mut was);
    behind(&b.blocks, &mut now);
    if let Some(m) = now.difference(&was).next() {
        return Err(trf(
            "Nothing can follow {}, which sends the light back",
            &[m],
        ));
    }
    let ids = order(b);
    let at = |id: &str| ids.iter().position(|x| x == id);
    for id in &ids {
        if let Some(Block::Pass { prism, .. }) = find_block(&b.blocks, id) {
            if at(prism) > at(id) {
                return Err(trf(
                    "{} passes {} again, so it stays after it",
                    &[id, prism],
                ));
            }
        }
    }
    Ok(())
}

/// 選び集めた要素・群 ids（続いて並ぶ物）を 1 つの新しい群にする操作と、群の名前。できなければ理由の誤り
pub fn group_marked_ops(p: &Project, ids: &[String]) -> Result<(Vec<DocOp>, String), String> {
    let ids = tops(p, ids);
    let apart = || tr("Select elements next to each other to make a group").to_string();
    let (Some(a), Some(b)) = (ids.first(), ids.last()) else {
        return Err(apart());
    };
    let key = key_of(p, a)?;
    let l = line(p, &key).ok_or_else(apart)?;
    let on = |x: &(Item, Vec<String>)| {
        ids.iter().any(|id| id == x.0.block.id()) || x.1.iter().any(|g| ids.contains(g))
    };
    let rows: Vec<usize> = (0..l.items.len()).filter(|&i| on(&l.items[i])).collect();
    let together = rows.windows(2).all(|w| w[0] + 1 == w[1]);
    for id in &ids {
        if !together || key_of(p, id)? != key {
            return Err(apart());
        }
    }
    let taken: BTreeSet<String> = order(p).into_iter().collect();
    let name = (1..)
        .map(|k| format!("G{k}"))
        .find(|x| !taken.contains(x))
        .unwrap_or_default();
    Ok((crate::doc_edit::group_ops(p, a, b, &name)?, name))
}

/// 選び集めた要素 ids（同じ並びで続く物）を 1 つの面の並びにまとめる操作と、まとめた後の id。できなければ理由の誤り
pub fn merge_marked_ops(
    p: &Project,
    v: &GuiView,
    ids: &[String],
) -> Result<(Vec<DocOp>, String), String> {
    let ids = tops(p, ids);
    let apart = || tr("Select two or more elements next to each other to merge them").to_string();
    let [first, .., last] = &ids[..] else {
        return Err(apart());
    };
    let key = key_of(p, first)?;
    let l = line(p, &key).ok_or_else(apart)?;
    let group = |id: &&String| matches!(find_block(&p.blocks, id), Some(Block::Group { .. }));
    if let Some(id) = ids.iter().find(group) {
        return Err(trf(
            "{} is a group (ungroup it to merge its elements)",
            &[id],
        ));
    }
    let at = |id: &String| l.items.iter().position(|x| x.0.block.id() == id);
    let rows: Vec<Option<usize>> = ids.iter().map(at).collect();
    // 続いた行で、入っている群も同じ
    let next = |w: &[Option<usize>]| match w {
        [Some(i), Some(j)] => i + 1 == *j && l.items[*i].1 == l.items[*j].1,
        _ => false,
    };
    if !rows.windows(2).all(next) {
        return Err(apart());
    }
    if let Some(id) = ids.iter().find(|x| v.is_locked(x) || v.place_locked(x)) {
        return Err(trf("{} is locked", &[id]));
    }
    let ops = vec![DocOp::MergeBlocks {
        first: first.clone(),
        last: last.clone(),
    }];
    doc_ops::apply(p, &ops).map_err(|e| lensbench_core::i18n::tr(&e).to_string())?;
    Ok((ops, first.clone()))
}

/// 選び集めた要素・群 ids を外す操作（間隔は残す。[`crate::gap_keep`]）。位置をロックした物があれば理由の誤り
pub fn remove_marked_ops(p: &Project, v: &GuiView, ids: &[String]) -> Result<Vec<DocOp>, String> {
    let (mut q, mut ops) = (p.clone(), Vec::new());
    let mut leaves = Vec::new();
    for id in tops(p, ids) {
        let of = crate::doc_edit::group_ids(p, &id);
        match find_block(&p.blocks, &id) {
            Some(Block::Group { .. }) => {
                let air = |x: &String| {
                    matches!(
                        find_block(&p.blocks, x),
                        Some(Block::Air { .. } | Block::Group { .. })
                    )
                };
                let inner = order(p);
                leaves.extend(inner.into_iter().filter(|x| of.contains(x) && !air(x)));
            }
            _ => leaves.push(id),
        }
    }
    for id in &leaves {
        if v.is_locked(id) && v.place_locked(id) {
            return Err(trf("{} is locked", &[id]));
        }
        // 口の先ごと外れた BS の中の物は、もう無い
        if find_block(&q.blocks, id).is_none() {
            continue;
        }
        let one = crate::doc_edit::remove_elem_ops(&q, id)
            .ok_or_else(|| trf("{} can't be removed", &[id]))??;
        q = doc_ops::apply(&q, &one)?;
        ops.extend(one);
    }
    Ok(ops)
}

impl Tree {
    /// 要素・群 id の行
    pub fn row_of(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|n| handle(n) == Some(id))
    }
}
