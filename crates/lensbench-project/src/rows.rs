//! 文書の見え方: ブロックの木から作る「行」（要素 1 つと後ろの空気）の並び。
//!
//! 行は、BS の経路（[`Project::path`]）に沿ってブロックの木をたどった順の、空気でないブロックの並び。群は開いて
//! 中のブロックを並べ（行は入っている群の id を持つ）、BS では経路の文字で選んだ口の先へ進む。往路を戻る鏡で
//! 戻ったら、BS で口 D へ出るときだけ D の先へ続く。合流（join）で終わる。
//!
//! 行は文書から毎回作る見え方で、保存しない（文書はブロックの木だけ）。状態ごとの値は、状態を当てた
//! プロジェクト（[`Project::with_state`]）から作る。
//!
//! OFF のブロックも行になるが、光は素通りする（展開と同じ）: OFF の BS は経路の文字を使わず口 B へ進み、OFF の戻る鏡では
//! 戻らず、OFF の群の中の BS・鏡・合流は経路を変えない。
//!
//! 経路の光が終わる並び（最後に検出器を置く所）は [`exit`]。
//!
//! 行にならないブロック: 空気（前の行の後ろの空気か、並びの頭の空気）、検出器、最上位の頭の id の無い絞り
//! （系の入射の絞り。その後の空気は最初の行の前の空気）

use crate::model::{Block, DetectorBlock, OffMode, Project};
use crate::{NodePath, NodeStep};

/// 空気のブロック 1 つ（行の後ろ・前の空気）
#[derive(Debug, Clone, PartialEq)]
pub struct Air {
    /// 空気のブロックの id（無ければ空）
    pub id: String,
    pub t: f64,
    /// 間隔を満たす媒質（空なら空気）
    pub medium: String,
    /// 木の中の場所
    pub node: NodePath,
}

/// 行: 経路に沿った要素のブロック 1 つ
#[derive(Debug, Clone)]
pub struct Row {
    /// ブロックの id
    pub id: String,
    /// 木の中の場所
    pub node: NodePath,
    pub block: Block,
    /// BS: 光が出る口（0 = B（透過）, 1 = C（反射））
    pub port: Option<usize>,
    /// 入っている群の id（外から内）
    pub groups: Vec<String>,
    /// 後ろの空気（往路を戻る鏡・合流には無い）。分岐のある BS は、出る口の先の頭の空気
    pub air: Option<Air>,
    /// 前の空気のうち、ほかの行の後ろの空気でないもの（最初の行の前の空気、BS の口 D の先の頭の空気）
    pub lead: Option<Air>,
    /// 分岐のある BS: 出る口の先で往路を戻り、BS を通って口 D へ出る（2 回目に通った後の間隔は D の先の頭の空気）
    pub back_to_d: bool,
    /// 前の行（最初の行は並びの頭）からと、次の行（最後の行は並びの終わり）までの間隔 [mm]: 空気、群の移動（入る群は足し、
    /// 出る群は引く）、面の並びの最後の面の厚みの和で、展開した系の面の間隔。`air`・`lead` は、そのうちの空気のブロック 1 つ
    pub before: f64,
    pub after: f64,
    /// `after` の内訳（並びの順）
    pub after_parts: Vec<GapPart>,
    /// 系から外れているなら外し方（自分か、入っている群が OFF）
    pub off: Option<OffMode>,
}

/// 行の間の間隔（[`Row::after`]）の内訳の 1 つ
#[derive(Debug, Clone, PartialEq)]
pub struct GapPart {
    pub what: PartOf,
    /// 長さ [mm]（光の進む向き）
    pub t: f64,
}

/// 間隔の内訳の種類
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartOf {
    /// 空気のブロック（木の中の場所）
    Air(NodePath),
    /// 群（id）の移動。群から出る所では引く
    Shift(String),
    /// 面の並び（id）の最後の面の厚み
    Tail(String),
}

impl Row {
    /// 系に入っているか（入っている群が OFF なら入らない）
    pub fn on(&self) -> bool {
        self.off.is_none()
    }

    /// 後ろの空気の厚さ（無ければ None）
    pub fn air_t(&self) -> Option<f64> {
        self.air.as_ref().map(|a| a.t)
    }
}

/// ブロックが ON か（ON/OFF を持たないブロックはいつも ON）
pub fn is_on(b: &Block) -> bool {
    match b {
        Block::Lens { place, .. }
        | Block::Surfaces { place, .. }
        | Block::Import { place, .. }
        | Block::Splitter { place, .. }
        | Block::Prism { place, .. }
        | Block::Group { place, .. }
        | Block::Mirror { place, .. } => place.on,
        _ => true,
    }
}

/// 最上位の頭の id の無い絞り（系の入射の絞り）があるか
pub fn lead_stop(p: &Project) -> bool {
    matches!(p.blocks.first(), Some(Block::Stop { id, .. }) if id.is_empty())
}

/// 最初の面の前の長さ [mm]: 有限の物体では、物体面の厚さは [`Project::object_distance`] とこれの和になる（先頭の空気と、
/// 最初の要素が入った群の移動）。同じ長さの空気で残す OFF の要素・移動のある .zmx の群が先頭にあると、展開しないと
/// 決まらないので None。状態は当てない
pub fn front(p: &Project) -> Option<f64> {
    match walk_front(&p.blocks, 0.0) {
        Front::Face(t) | Front::Open(t) => Some(t),
        Front::Unknown => None,
    }
}

/// 並びをたどった結果: 最初の面に着いた・面が無いまま並びが終わった・展開しないと決まらない（値はそこまでの長さ）
enum Front {
    Face(f64),
    Open(f64),
    Unknown,
}

fn walk_front(blocks: &[Block], mut sum: f64) -> Front {
    for b in blocks {
        let place = match b {
            Block::Air { t, .. } => {
                sum += t;
                continue;
            }
            Block::Detector(_) => continue,
            _ => b.place(),
        };
        let Some(place) = place else {
            return Front::Face(sum);
        };
        if !place.on {
            if place.off == OffMode::Air {
                return Front::Unknown;
            }
            continue;
        }
        match b {
            // 偏心・傾きのある群は、移動の後の座標ブレークが最初の面
            Block::Group { shift, .. } if place.moved() => return Front::Face(sum + shift),
            Block::Group { shift, blocks, .. } => match walk_front(blocks, sum + shift) {
                Front::Open(t) => sum = t - shift,
                f => return f,
            },
            Block::Import { groups, .. }
                if !place.moved() && groups.iter().any(|g| g.shift != 0.0) =>
            {
                return Front::Unknown;
            }
            _ => return Front::Face(sum),
        }
    }
    Front::Open(sum)
}

/// プロジェクトの行（状態は当てない。状態ごとの値は [`Project::with_state`] を当ててから）
pub fn rows(p: &Project) -> Vec<Row> {
    walk(p, p.path.as_deref().unwrap_or("")).0.out
}

/// プロジェクトの経路の光が通る行の全部（[`rows`] と同じで、合流の先も。光束の折り返し（`turn`）があれば、最初に折り返す
/// ブロックまで）。同じ行を 2 度通れば 2 度並ぶ
pub fn light_rows(p: &Project) -> Vec<Row> {
    let mut out = follow(p, p.path.as_deref().unwrap_or("")).0.out;
    if let Some(t) = p.turn.first() {
        // 取り込みの中の面は `取り込み/ブロック` で指す
        let id = t.block.split('/').next().unwrap_or_default();
        let mut hits = (0..out.len()).filter(|&k| out[k].id == id && out[k].on());
        if let Some(k) = hits.nth(t.pass) {
            out.truncate(k + 1);
        }
    }
    out
}

/// [`light_paths`] が返す経路の数の上限
const MAX_PATHS: usize = 1024;

/// ブロックの並びでとれる経路（BS を通る順の T・R）の全部。分岐の無い BS だけの系・BS の無い系も含み、BS が無ければ空の
/// 文字列 1 つ。輪（合流で同じ口へ戻る）は 1 周まで。面は作らない（[`crate::paths`] と違い、ファイル・カタログは要らない）
pub fn light_paths(p: &Project) -> Vec<String> {
    let mut out = Vec::new();
    let mut todo = vec![String::new()];
    while let Some(q) = todo.pop() {
        let w = follow(p, &q).0;
        if w.ring {
            continue;
        }
        if !w.short {
            out.push(q);
        } else if out.len() + todo.len() < MAX_PATHS {
            todo.push(format!("{q}R"));
            todo.push(format!("{q}T"));
        }
    }
    out
}

/// 最上位の並びを、経路 path の文字でたどる
fn walk(p: &Project, path: &str) -> (Walker, Flow) {
    let letters: Vec<char> = path
        .chars()
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| matches!(c, 'T' | 'R'))
        .collect();
    let mut w = Walker {
        letters: letters.into_iter(),
        out: Vec::new(),
        open: None,
        lead: None,
        end: None,
        off: None,
        run: Vec::new(),
        short: false,
        ring: false,
    };
    let skip = usize::from(lead_stop(p));
    let mut passed = Vec::new();
    let mut pre = Vec::new();
    let flow = w.list(&p.blocks, skip, &mut pre, None, &[], &mut passed);
    if let Some(r) = w.out.last_mut() {
        r.after = total(&w.run);
        r.after_parts = std::mem::take(&mut w.run);
    }
    (w, flow)
}

/// 経路の光が終わる並び（最後に検出器を置く所）
#[derive(Debug, Clone, PartialEq)]
pub enum Exit {
    /// 最上位の並び
    Top,
    /// 分岐のある BS（木の中の場所 `node`）の口（0 = B、1 = C、2 = D）の先の並び
    Port { node: NodePath, port: u8 },
    /// BS の口 A から戻って出る（並びが無い）
    Back,
    /// 口の先の並びが OFF の戻る鏡で終わる（光は素通りするが、戻る鏡は並びの最後でなければならず、後ろに置けない）
    Mirror,
    /// 並びからは決まらない（光束の `turn` の折り返し・合流の後や口 D の先で往路を戻る・戻りに分岐の無い BS で別の口へ
    /// 抜ける）
    Unknown,
}

/// 合流でたどる BS の上限（輪の回りすぎを止める）
const MAX_JOINS: usize = 16;

/// 並びの最後（空気と検出器を除く）が分岐のある BS か合流（光は並びの先へは進まない）
fn leaves(list: &[Block]) -> bool {
    // OFF の群は中の BS・合流ごと素通りする
    let last = (list.iter().rev()).find(|b| !matches!(b, Block::Air { .. } | Block::Detector(_)));
    match last {
        Some(Block::Splitter { spec, .. }) => !spec.ports.is_empty(),
        Some(Block::Group { blocks, place, .. }) => place.on && leaves(blocks),
        Some(Block::Join { .. }) => true,
        _ => false,
    }
}

/// 並びの最後が往路を戻る鏡（群の中も。ON/OFF によらない。[`crate::model::check_branches`] と同じ見方）
fn ends_back(list: &[Block]) -> bool {
    match list.last() {
        Some(Block::Mirror { back, .. }) => *back,
        Some(Block::Group { blocks, .. }) => ends_back(blocks),
        _ => false,
    }
}

/// プロジェクトの経路の光が終わる並び（状態・光束は当てない。[`rows`] と同じ）。合流は合流先の BS の先へ続ける
pub fn exit(p: &Project) -> Exit {
    if !leaves(&p.blocks) {
        return Exit::Top;
    }
    if !p.turn.is_empty() {
        return Exit::Unknown;
    }
    follow(p, p.path.as_deref().unwrap_or("")).1
}

/// 最上位の並びから、合流の先も続けて、経路 path の光が終わるまでたどる。終わりは、光が並びの先へ進まない系のとき
/// （[`exit`]）だけ意味がある
fn follow(p: &Project, path: &str) -> (Walker, Exit) {
    let (mut w, flow) = walk(p, path);
    let e = follow_joins(p, &mut w, flow);
    (w, e)
}

/// [`follow`] の、最上位の並びをたどった後
fn follow_joins(p: &Project, w: &mut Walker, mut flow: Flow) -> Exit {
    let mut joined = std::collections::BTreeSet::new();
    for _ in 0..MAX_JOINS {
        let (id, from) = match (w.end.take(), flow) {
            (Some(End::Port(node, port)), Flow::On) => {
                let e = Exit::Port { node, port };
                return if p.exit_list(&e).is_some_and(|l| ends_back(l)) {
                    Exit::Mirror
                } else {
                    e
                };
            }
            (Some(End::Join(id, from)), Flow::On) => (id, from),
            (None, Flow::Back) => return Exit::Back,
            _ => return Exit::Unknown,
        };
        w.ring |= !joined.insert((id.clone(), from));
        let Some((mut node, Block::Splitter { spec, place, .. })) = find(&p.blocks, &id) else {
            return Exit::Unknown;
        };
        // OFF の BS へは合流できない
        if !place.on {
            return Exit::Unknown;
        }
        // 透過は向かいの口（A↔B、C↔D）、反射は A↔C、B↔D
        let through = w.letter(spec.arm == crate::splitter::Arm::R) == 'T';
        let out = match (from, through) {
            (0, true) | (3, false) => 1,
            (0, false) | (3, true) => 2,
            (1, false) | (2, true) => 3,
            _ => return Exit::Back,
        };
        let port = (out - 1) as u8;
        let list = [&spec.ports.b, &spec.ports.c, &spec.ports.d][usize::from(port)];
        flow = w.list(list, 0, &mut node, Some(port), &[], &mut Vec::new());
        if matches!(flow, Flow::Back) {
            return Exit::Unknown;
        }
        w.land(&node, port);
    }
    Exit::Unknown
}

/// id のブロックと、木の中の場所の段
fn find<'p>(blocks: &'p [Block], id: &str) -> Option<(Vec<NodeStep>, &'p Block)> {
    fn go<'p>(
        list: &'p [Block],
        arm: Option<u8>,
        id: &str,
        pre: &mut Vec<NodeStep>,
    ) -> Option<&'p Block> {
        for (i, b) in list.iter().enumerate() {
            pre.push(match arm {
                Some(a) => NodeStep::Arm(a, i),
                None => NodeStep::Block(i),
            });
            let hit = match b {
                _ if crate::model::block_id(b) == id => Some(b),
                Block::Group { blocks, .. } => go(blocks, None, id, pre),
                Block::Splitter { spec, .. } => (0u8..)
                    .zip([&spec.ports.b, &spec.ports.c, &spec.ports.d])
                    .find_map(|(a, l)| go(l, Some(a), id, pre)),
                _ => None,
            };
            if hit.is_some() {
                return hit;
            }
            pre.pop();
        }
        None
    }
    let mut pre = Vec::new();
    let b = go(blocks, None, id, &mut pre)?;
    Some((pre, b))
}

impl Project {
    /// 終わり `e` の並び（無ければ None）
    pub fn exit_list(&self, e: &Exit) -> Option<&Vec<Block>> {
        match e {
            Exit::Top => Some(&self.blocks),
            Exit::Port { node, port } => match crate::writeback::node(&self.blocks, node)? {
                Block::Splitter { spec, .. } => [&spec.ports.b, &spec.ports.c, &spec.ports.d]
                    .get(usize::from(*port))
                    .copied(),
                _ => None,
            },
            Exit::Back | Exit::Mirror | Exit::Unknown => None,
        }
    }

    /// 終わり `e` の並び（書き換える口）
    pub fn exit_list_mut(&mut self, e: &Exit) -> Option<&mut Vec<Block>> {
        match e {
            Exit::Top => Some(&mut self.blocks),
            Exit::Port { node, port } => {
                match crate::writeback::node_mut(&mut self.blocks, node)? {
                    Block::Splitter { spec, .. } => match port {
                        0 => Some(&mut spec.ports.b),
                        1 => Some(&mut spec.ports.c),
                        2 => Some(&mut spec.ports.d),
                        _ => None,
                    },
                    _ => None,
                }
            }
            Exit::Back | Exit::Mirror | Exit::Unknown => None,
        }
    }

    /// プロジェクトの経路の光が終わる並びの最後の検出器（状態・光束は当てない。無ければ None）
    pub fn detector(&self) -> Option<&DetectorBlock> {
        self.detector_at(&exit(self))
    }

    /// 終わり `e` の並びの最後の検出器
    pub fn detector_at(&self, e: &Exit) -> Option<&DetectorBlock> {
        match self.exit_list(e)?.last() {
            Some(Block::Detector(d)) => Some(d),
            _ => None,
        }
    }
}

enum Flow {
    On,
    /// 往路を戻る鏡で戻り始めた
    Back,
}

struct Walker {
    letters: std::vec::IntoIter<char>,
    out: Vec<Row>,
    /// 後ろの空気を受け取れる行（直前に並べた行）
    open: Option<usize>,
    /// 次の行の前の空気（並びの頭の空気）
    lead: Option<Air>,
    /// 経路の終わり（分岐のある BS の口の先か合流で終わったとき）
    end: Option<End>,
    /// OFF の群の中なら、群の外し方（行は並べるが、経路は変えない）
    off: Option<OffMode>,
    /// 直前の行（まだ無ければ並びの頭）からここまでの間隔の内訳
    run: Vec<GapPart>,
    /// 経路の文字が足りず、既定の口へ進んだ
    short: bool,
    /// 合流で、前に入った口へまた入った（輪を 1 周した）
    ring: bool,
}

/// 往路で通った分岐の無い BS（戻りにもう 1 度文字を使う）
struct Pass {
    /// 反射したか
    r: bool,
    /// 文字を省いたときに反射するか
    default_r: bool,
}

/// 経路の終わり
enum End {
    /// 分岐のある BS の口の先の並びの最後
    Port(NodePath, u8),
    /// 合流先の BS の id と、入る口（0 = A 〜 3 = D）
    Join(String, usize),
    /// 並びからは決まらない（戻りに分岐の無い BS で別の口へ抜ける、口 D の先でも戻る）
    Lost,
}

/// 内訳の和
fn total(v: &[GapPart]) -> f64 {
    v.iter().fold(0.0, |s, p| s + p.t)
}

fn air_of(b: &Block, node: &[NodeStep]) -> Option<Air> {
    match b {
        Block::Air { id, t, medium } => Some(Air {
            id: id.clone(),
            t: *t,
            medium: medium
                .as_ref()
                .map(crate::MediumSpec::text)
                .unwrap_or_default(),
            node: NodePath(node.to_vec()),
        }),
        _ => None,
    }
}

impl Walker {
    /// BS（場所 node）の口 port の先の並びを最後まで進んだ（中の BS・合流で先に終わっていればそのまま）
    fn land(&mut self, node: &[NodeStep], port: u8) {
        self.end
            .get_or_insert_with(|| End::Port(NodePath(node.to_vec()), port));
    }

    fn letter(&mut self, default_r: bool) -> char {
        let l = self.letters.next();
        self.short |= l.is_none();
        l.unwrap_or(if default_r { 'R' } else { 'T' })
    }

    fn push(&mut self, b: &Block, node: &[NodeStep], groups: &[String], port: Option<usize>) {
        let parts = std::mem::take(&mut self.run);
        let before = total(&parts);
        if let Some(r) = self.out.last_mut() {
            r.after = before;
            r.after_parts = parts;
        }
        // 詰める群の中は長さごと無い。空気で残す群の中は、自分の外し方によらず長さは空気で残るか、自分で詰める
        let own = b.place().filter(|p| !p.on).map(|p| p.off);
        let off = match self.off {
            Some(OffMode::Collapse) => self.off,
            outer => own.or(outer),
        };
        self.out.push(Row {
            id: crate::model::block_id(b).to_string(),
            node: NodePath(node.to_vec()),
            block: b.clone(),
            port,
            groups: groups.to_vec(),
            air: None,
            lead: self.lead.take(),
            back_to_d: false,
            before,
            after: 0.0,
            after_parts: Vec::new(),
            off,
        });
        // 面の並びは、最後の面の厚みも後ろの間隔に入る（詰める OFF では無い）
        if let Block::Surfaces { surfaces, .. } = b {
            let t = surfaces.last().map_or(0.0, |s| s.t);
            if off != Some(OffMode::Collapse) && t != 0.0 {
                self.add(PartOf::Tail(crate::model::block_id(b).to_string()), t);
            }
        }
    }

    /// 間隔に足す（詰める OFF の群の中の長さは無い）
    fn add(&mut self, what: PartOf, t: f64) {
        if self.off != Some(OffMode::Collapse) {
            self.run.push(GapPart { what, t });
        }
    }

    /// 並び v（skip 番目から）をたどる。arm は BS の腕の中なら腕の番号。passed は並びの中で通った分岐の無い BS（通った順）
    fn list(
        &mut self,
        v: &[Block],
        skip: usize,
        pre: &mut Vec<NodeStep>,
        arm: Option<u8>,
        groups: &[String],
        passed: &mut Vec<Pass>,
    ) -> Flow {
        for (i, b) in v.iter().enumerate().skip(skip) {
            pre.push(match arm {
                Some(a) => NodeStep::Arm(a, i),
                None => NodeStep::Block(i),
            });
            let flow = self.block(b, pre, groups, passed);
            pre.pop();
            match flow {
                Some(f) => return f,
                None => continue,
            }
        }
        Flow::On
    }

    /// ブロック 1 つ。Some なら並びをそこで終える
    fn block(
        &mut self,
        b: &Block,
        node: &mut Vec<NodeStep>,
        groups: &[String],
        passed: &mut Vec<Pass>,
    ) -> Option<Flow> {
        match b {
            Block::Air { t, .. } => {
                self.add(PartOf::Air(NodePath(node.clone())), *t);
                let a = air_of(b, node);
                match self.open.take() {
                    Some(k) => self.out[k].air = a,
                    None => self.lead = a,
                }
                None
            }
            Block::Detector(_) => None,
            Block::Group {
                id,
                blocks,
                place,
                shift,
                ..
            } => {
                let mut g = groups.to_vec();
                g.push(id.clone());
                let off = self.off;
                if off != Some(OffMode::Collapse) && !place.on {
                    self.off = Some(place.off);
                }
                if *shift != 0.0 {
                    self.add(PartOf::Shift(id.clone()), *shift);
                }
                let flow = self.list(blocks, 0, node, None, &g, passed);
                if *shift != 0.0 && matches!(flow, Flow::On) {
                    // 群に行が無ければ、入る所で足した移動を消す
                    match self
                        .run
                        .iter()
                        .rposition(|p| p.what == PartOf::Shift(id.clone()))
                    {
                        Some(k) => drop(self.run.remove(k)),
                        None => self.add(PartOf::Shift(id.clone()), -shift),
                    }
                }
                self.off = off;
                match flow {
                    Flow::On => None,
                    Flow::Back => Some(Flow::Back),
                }
            }
            Block::Splitter { spec, place, .. } => {
                let on = place.on && self.off.is_none();
                let r = on && self.letter(spec.arm == crate::splitter::Arm::R) == 'R';
                let port = usize::from(r);
                self.open = None;
                self.push(b, node, groups, Some(port));
                let k = self.out.len() - 1;
                let arms = [&spec.ports.b, &spec.ports.c, &spec.ports.d];
                if arms.iter().all(|a| a.is_empty()) {
                    if on {
                        passed.push(Pass {
                            r,
                            default_r: spec.arm == crate::splitter::Arm::R,
                        });
                    }
                    self.open = Some(k);
                    return None;
                }
                // 分岐のある BS: 出る口の先へ（頭の空気は BS の後ろの空気）
                self.open = Some(k);
                let mut sub = Vec::new();
                let flow = self.list(arms[port], 0, node, Some(port as u8), groups, &mut sub);
                if self.off.is_some() {
                    return None;
                }
                match flow {
                    Flow::On => {
                        self.land(node, port as u8);
                        Some(Flow::On)
                    }
                    // OFF の BS は戻りも素通りして A へ
                    Flow::Back if !on => {
                        passed.append(&mut sub);
                        Some(Flow::Back)
                    }
                    Flow::Back => {
                        // 戻る途中で通る分岐の無い BS: 行きと同じ文字なら A へ、違えば別の口から出て終わる
                        for p in sub.iter().rev() {
                            if (self.letter(p.default_r) == 'R') != p.r {
                                self.end = Some(End::Lost);
                                return Some(Flow::On);
                            }
                        }
                        // B から戻る: 透過で A・反射で D。C から戻る: 透過で D・反射で A
                        let l = self.letter(spec.arm == crate::splitter::Arm::R);
                        if (port == 0) == (l == 'R') {
                            self.out[k].back_to_d = true;
                            self.open = None;
                            self.lead = None;
                            self.run.clear();
                            let mut d = Vec::new();
                            match self.list(arms[2], 0, node, Some(2), groups, &mut d) {
                                Flow::On => self.land(node, 2),
                                // もう 1 度戻る（続きはたどらない）
                                Flow::Back => self.end = Some(End::Lost),
                            }
                            Some(Flow::On)
                        } else {
                            Some(Flow::Back)
                        }
                    }
                }
            }
            Block::Mirror {
                back: true, place, ..
            } if place.on && self.off.is_none() => {
                self.open = None;
                self.push(b, node, groups, None);
                Some(Flow::Back)
            }
            Block::Join { splitter, port, .. } if self.off.is_none() => {
                self.end = Some(End::Join(splitter.clone(), port.index()));
                self.open = None;
                self.push(b, node, groups, None);
                Some(Flow::On)
            }
            _ => {
                self.open = None;
                self.push(b, node, groups, None);
                self.open = Some(self.out.len() - 1);
                None
            }
        }
    }
}
