//! 文書の中で選んだ物（図・要素の札・面の表・機構部品の欄・光束と光源の札のどこで選んでも同じ物）。画面に依らない。
//!
//! 選んだ物は要素の id で持つ（経路の上の番号では持たない）。並べ替え・元に戻す・名前の付け替えの後も同じ物を指し、
//! 消えた物は [`Selection::resolve`] で外れる。画面の側は描く前に番号へ直して読み（[`Selection::elem_index`] ほか）、
//! 選び直したら番号から書き戻す（[`Selection::set_elem_index`] ほか）だけで、選択そのものは持たない

use lensbench_project::finish::FinishSpec;
use serde::{Deserialize, Serialize};

use crate::i18n::trf;

/// 選んだ物（要素・群・先頭の絞り・寸法・光束・光源のどれか 1 つ）
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pick {
    #[default]
    None,
    /// 組合せの要素（id）
    Element(String),
    /// 先頭に自動で置く絞り（要素ではない）
    Lead,
    /// 群（id）
    Group(String),
    /// 寸法（要素の間の空気）
    Gap(Gap),
    /// 光束（プロジェクトの `beams` の名前）
    Beam(String),
    /// 光源（プロジェクトの `sources` の id）
    Source(String),
    /// 表面の仕上げ（付けた所）
    Finish(FinishAt),
    /// 結果のボードのカード（画面のカードの番号。開いている間だけの番号）
    Card(u64),
    /// 今の種類の実行（右の設定に実行の設定を出す）
    Run,
}

/// 表面の仕上げを付けた所（1 つの所に仕上げは 1 つ）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinishAt {
    /// 要素（id）の面（座標ブレークを除いて 0 から）
    Face(String, usize),
    /// 玉（id）の縁
    Edge(String),
    /// 機構部品（名前）
    Mech(String),
}

impl FinishAt {
    /// 仕上げ f の付いた所（対象が無ければ None）
    pub fn of(f: &FinishSpec) -> Option<FinishAt> {
        let face = (f.face.as_ref()).map(|b| FinishAt::Face(b.block.clone(), b.surface));
        face.or_else(|| f.edge.as_ref().map(|b| FinishAt::Edge(b.block.clone())))
            .or_else(|| f.mech.clone().map(FinishAt::Mech))
    }

    /// 仕上げ f の対象をここにする
    pub fn put(&self, f: &mut FinishSpec) {
        let at = |block: &str, surface| lensbench_project::edit_ops::BlockFace {
            block: block.to_string(),
            surface,
            coordbrk: false,
            back: false,
            pass: 0,
        };
        (f.face, f.edge, f.mech) = (None, None, None);
        match self {
            FinishAt::Face(id, k) => f.face = Some(at(id, *k)),
            FinishAt::Edge(id) => f.edge = Some(at(id, 0)),
            FinishAt::Mech(n) => f.mech = Some(n.clone()),
        }
    }

    /// 画面に出す名前
    pub fn label(&self) -> String {
        match self {
            FinishAt::Face(id, k) => trf("{} surface {}", &[id, k]),
            FinishAt::Edge(id) => trf("{} edge", &[id]),
            FinishAt::Mech(n) => n.clone(),
        }
    }
}

/// 選べる物の名前の並び（[`Selection::resolve`]・[`Selection::follow`]）
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Names {
    /// 群のほかのブロックの id（空気は除く。経路に依らず、BS の口の先・群の中も文書の順に）
    pub elems: Vec<String>,
    /// 群の id（BS の口の先の群も）
    pub groups: Vec<String>,
    /// 機構部品の名前
    pub mechs: Vec<String>,
    /// 光束の名前
    pub beams: Vec<String>,
    /// 光源の id
    pub sources: Vec<String>,
    /// 表面の仕上げの付いた所
    pub finishes: Vec<FinishAt>,
}

impl Names {
    /// 文書 p の名前
    pub fn of(p: &lensbench_project::Project) -> Names {
        fn walk(bs: &[lensbench_project::Block], elems: &mut Vec<String>, gs: &mut Vec<String>) {
            use lensbench_project::Block;
            for b in bs {
                match b {
                    Block::Group { id, blocks, .. } => {
                        gs.push(id.clone());
                        walk(blocks, elems, gs);
                    }
                    Block::Splitter { spec, .. } => {
                        elems.push(b.id().to_string());
                        for l in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                            walk(l, elems, gs);
                        }
                    }
                    Block::Air { .. } => {}
                    _ => elems.push(b.id().to_string()),
                }
            }
        }
        let (mut elems, mut groups) = (Vec::new(), Vec::new());
        walk(&p.blocks, &mut elems, &mut groups);
        Names {
            elems,
            groups,
            mechs: p.mechanics.iter().map(|m| m.name.clone()).collect(),
            beams: p.beams.iter().map(|b| b.name.clone()).collect(),
            sources: p.sources.iter().map(|s| s.id.clone()).collect(),
            finishes: finishes_at(p),
        }
    }
}

/// 文書 p の仕上げの付いた所（読めない値があれば空）
fn finishes_at(p: &lensbench_project::Project) -> Vec<FinishAt> {
    let list = crate::beam_doc::finishes(p).unwrap_or_default();
    list.iter().filter_map(FinishAt::of).collect()
}

/// 寸法の場所
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gap {
    /// 有限の物体面から最初の要素（先頭に絞りがあれば絞り）まで
    Object,
    /// 先頭の絞りから最初の要素まで
    Front,
    /// 要素（id）の後ろの空気
    After(String),
}

impl Gap {
    /// 図の寸法の番号 g の場所（ids は経路の上の要素の id の並び）
    pub fn at(g: usize, ids: &[String]) -> Option<Gap> {
        match g {
            OBJECT_GAP => Some(Gap::Object),
            FRONT_GAP => Some(Gap::Front),
            _ => ids.get(g).cloned().map(Gap::After),
        }
    }

    /// 図の寸法の番号（要素 k の後ろは k、ほかは [`OBJECT_GAP`]・[`FRONT_GAP`]。要素が ids に無ければ None）
    pub fn index(&self, ids: &[String]) -> Option<usize> {
        match self {
            Gap::Object => Some(OBJECT_GAP),
            Gap::Front => Some(FRONT_GAP),
            Gap::After(id) => ids.iter().position(|i| i == id),
        }
    }
}

/// 選んだ面。要素の中の何枚目か（要素の面の範囲の頭から 0 始まり）で持つ。要素の外の面（物体・像面・要素の無い系）は
/// 系の面の番号（elem が None）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Face {
    pub elem: Option<String>,
    pub k: usize,
}

/// 文書ごとに 1 つの選択
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    pick: Pick,
    face: Option<Face>,
    /// 選んだ機構部品（プロジェクトの部品の名前）。要素の選択と並べて持つ（カタログから足す部品は選んだ要素に置く）
    mech: Option<String>,
    /// 最後に選んだのが面か（右の設定が面の詳細と要素の欄のどちらを出すか。面を選ぶと true、選んだ物を変えると false）
    face_last: bool,
    /// 最後に選んだのが機構部品か（右の設定が部品の欄を出すか。要素・面を選び直すと false）
    mech_last: bool,
    /// 選んだまま脇に置いた（[`Selection::put_aside`]）。選び直すと false
    aside: bool,
    /// 選び直した回数（画面の側が前に読んだ選択から変わったかを見る）
    rev: u64,
}

/// 部品を足す所（経路の上の並びでの場所）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Place {
    /// 並びの最後
    #[default]
    End,
    /// 最初の要素の前
    Front,
    /// 経路の上の番号 k の要素の後ろ
    After(usize),
}

/// [`Gap::Front`] を番号で書くときの値（画面の寸法の番号と同じ）
pub const FRONT_GAP: usize = usize::MAX;

/// [`Gap::Object`] を番号で書くときの値
pub const OBJECT_GAP: usize = usize::MAX - 1;

/// 番号 g の寸法が要素の後ろの空気なら、その要素の番号
pub fn after_elem(g: usize) -> Option<usize> {
    (!matches!(g, FRONT_GAP | OBJECT_GAP)).then_some(g)
}

impl Selection {
    pub fn pick(&self) -> &Pick {
        &self.pick
    }

    pub fn face(&self) -> Option<&Face> {
        self.face.as_ref()
    }

    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// 選んだ物を変える（面の選択はそのまま）。変われば true
    pub fn set_pick(&mut self, p: Pick) -> bool {
        if self.pick == p {
            return false;
        }
        self.pick = p;
        self.face_last = false;
        self.mech_last = false;
        self.aside &= self.pick == Pick::None;
        self.rev += 1;
        true
    }

    /// 物 p を選んで右の設定に出す（同じ物の選び直しでも、面の詳細から戻る）。変われば true
    pub fn choose(&mut self, p: Pick) -> bool {
        self.set_pick(p) | self.show_pick()
    }

    /// 選んでいる物を右の設定に出す（後から面・機構部品を選んでいても）。変われば true
    pub fn show_pick(&mut self) -> bool {
        if !self.face_last && !self.mech_last && !self.aside {
            return false;
        }
        self.face_last = false;
        self.mech_last = false;
        self.aside = false;
        self.rev += 1;
        true
    }

    /// 選んだ面を変える。変われば true
    pub fn set_face(&mut self, f: Option<Face>) -> bool {
        if self.face == f {
            return false;
        }
        self.face_last = f.is_some();
        self.aside &= f.is_none();
        self.mech_last &= f.is_none();
        self.face = f;
        self.rev += 1;
        true
    }

    /// 右の設定に出す面（面を選んでいて、その後に別の物を選んでいなければ）
    pub fn shown_face(&self) -> Option<&Face> {
        (self.face.as_ref()).filter(|_| self.face_last && !self.mech_last)
    }

    /// 右の設定に出す機構部品（部品を選んでいて、その後に別の物を選んでいなければ）
    pub fn shown_mech(&self) -> Option<&str> {
        self.mech().filter(|_| self.mech_last)
    }

    /// 選んでいる面を右の設定に出す（後から要素を選んでいても）。変われば true
    pub fn show_face(&mut self) -> bool {
        if self.face.is_none() || (self.face_last && !self.mech_last && !self.aside) {
            return false;
        }
        self.face_last = true;
        self.mech_last = false;
        self.aside = false;
        self.rev += 1;
        true
    }

    /// 選んだ物はそのまま、選び直すまで右の設定にはほかの物を出す（ワークスペースの既定の設定）。選び直すのは同じ物でもよい。
    /// 選んだ物が無くなって外れただけなら、脇に置いたまま
    pub fn put_aside(&mut self) {
        self.aside = true;
    }

    pub fn aside(&self) -> bool {
        self.aside
    }

    /// 何も選んでいない（右の設定はシステムの設定）
    pub fn is_empty(&self) -> bool {
        self.pick == Pick::None && self.face.is_none() && self.mech.is_none()
    }

    pub fn mech(&self) -> Option<&str> {
        self.mech.as_deref()
    }

    /// 選んだ機構部品を変える。変われば true
    pub fn set_mech(&mut self, name: Option<&str>) -> bool {
        if self.mech.as_deref() == name {
            return false;
        }
        self.aside &= name.is_none();
        self.mech = name.map(str::to_string);
        self.mech_last = name.is_some();
        self.rev += 1;
        true
    }

    /// カタログから部品を足す所: 選んだ要素・寸法・面のある要素の後ろ、群はその最後の要素の後ろ、先頭の絞りとその後の
    /// 寸法は最初の要素の前、機構部品だけを選んでいればそれを置いた（か保持する）要素の後ろ。どれでもなければ並びの最後。
    /// v は文書 p の今の経路の並び
    pub fn place(&self, v: &crate::doc_view::DocView, p: &lensbench_project::Project) -> Place {
        use crate::elem::MechExt;
        let ids = v.ids();
        let after = |id: &str| {
            let k = ids.iter().position(|i| !id.is_empty() && i == id);
            k.map_or(Place::End, Place::After)
        };
        match &self.pick {
            Pick::Element(id) | Pick::Gap(Gap::After(id)) => after(id),
            Pick::Lead | Pick::Gap(Gap::Object | Gap::Front) => Place::Front,
            Pick::Group(id) => {
                let last = v.rows.iter().rposition(|r| r.groups.contains(id));
                last.map_or(Place::End, Place::After)
            }
            Pick::None => {
                let face = self.face.as_ref().and_then(|f| f.elem.as_deref());
                let mech = (self.mech.as_deref())
                    .and_then(|n| p.mechanics.iter().find(|m| m.name == n))
                    .and_then(|m| {
                        [m.at()]
                            .into_iter()
                            .chain(m.holds.first().map(String::as_str))
                            .find(|x| !x.is_empty())
                    });
                face.or(mech).map_or(Place::End, after)
            }
            Pick::Beam(_) | Pick::Source(_) | Pick::Finish(_) | Pick::Card(_) | Pick::Run => {
                Place::End
            }
        }
    }

    /// 何も選ばない
    pub fn clear(&mut self) {
        self.set_pick(Pick::None);
        self.set_face(None);
        self.set_mech(None);
        self.aside = false;
    }

    /// 選んだ要素の id（要素を選んでいなければ None）
    pub fn elem(&self) -> Option<&str> {
        match &self.pick {
            Pick::Element(id) => Some(id),
            _ => None,
        }
    }

    /// 選んだ群の id（群を選んでいなければ None）
    pub fn group(&self) -> Option<&str> {
        match &self.pick {
            Pick::Group(id) => Some(id),
            _ => None,
        }
    }

    /// 選んだカードの番号
    pub fn card(&self) -> Option<u64> {
        match self.pick {
            Pick::Card(id) => Some(id),
            _ => None,
        }
    }

    pub fn lead(&self) -> bool {
        self.pick == Pick::Lead
    }

    /// 選んだ要素の経路の上の番号（ids は経路の上の要素の id の並び）
    pub fn elem_index(&self, ids: &[String]) -> Option<usize> {
        self.elem().and_then(|id| ids.iter().position(|i| i == id))
    }

    /// 選んだ寸法の番号（[`Gap::index`]）
    pub fn gap_index(&self, ids: &[String]) -> Option<usize> {
        match &self.pick {
            Pick::Gap(g) => g.index(ids),
            _ => None,
        }
    }

    /// 経路の上の番号 k の要素を選ぶ（None は要素を選ばない。寸法・先頭の絞りの選びも外す）
    pub fn set_elem_index(&mut self, k: Option<usize>, ids: &[String]) -> bool {
        let p = match k.and_then(|k| ids.get(k)) {
            Some(id) => Pick::Element(id.clone()),
            None => Pick::None,
        };
        self.set_pick(p)
    }

    /// 番号 g の寸法を選ぶ（[`Selection::gap_index`] と同じ番号）
    pub fn set_gap_index(&mut self, g: usize, ids: &[String]) -> bool {
        self.set_pick(Gap::at(g, ids).map_or(Pick::None, Pick::Gap))
    }

    /// 選んだ面の系の面の番号。spans は経路の上の要素ごとの面の範囲（ids と同じ順、要素の面が系に無ければ None）
    pub fn face_row(&self, ids: &[String], spans: &[Option<[usize; 2]>]) -> Option<usize> {
        let f = self.face.as_ref()?;
        match &f.elem {
            None => Some(f.k),
            Some(id) => {
                let k = ids.iter().position(|i| i == id)?;
                let s = spans.get(k).copied().flatten()?;
                let j = s[0] + f.k;
                (j <= s[1]).then_some(j)
            }
        }
    }

    /// 系の面の番号 row を選ぶ（範囲が row を含む最初の要素の中の何枚目かにする）。None は面を選ばない
    pub fn set_face_row(
        &mut self,
        row: Option<usize>,
        ids: &[String],
        spans: &[Option<[usize; 2]>],
    ) -> bool {
        let f = row.map(|j| face_at(j, ids, spans));
        self.set_face(f)
    }

    /// 文書の名前が old から new に変わった: 名前だけを変えた要素（カタログの品で差し替えると id が新しい品の名前になる）・
    /// 群・光束・光源・機構部品を新しい名前で指す（元に戻すの後も）
    pub fn follow(&mut self, old: &Names, new: &Names) {
        use crate::beam_doc::follow_name;
        if let Some(to) = (self.mech.as_deref())
            .and_then(|n| follow_name(&old.mechs, &new.mechs, n))
            .filter(|to| Some(to.as_str()) != self.mech.as_deref())
        {
            self.mech = Some(to);
            self.rev += 1;
        }
        let elem = |id: &str| follow_name(&old.elems, &new.elems, id);
        if let Some(f) = &mut self.face {
            if let Some(to) =
                (f.elem.as_deref().and_then(elem)).filter(|t| f.elem.as_ref() != Some(t))
            {
                f.elem = Some(to);
                self.rev += 1;
            }
        }
        let to = match &self.pick {
            Pick::Element(id) => elem(id).map(Pick::Element),
            Pick::Gap(Gap::After(id)) => elem(id).map(|id| Pick::Gap(Gap::After(id))),
            Pick::Group(id) => follow_name(&old.groups, &new.groups, id).map(Pick::Group),
            Pick::Beam(n) => follow_name(&old.beams, &new.beams, n).map(Pick::Beam),
            Pick::Source(n) => follow_name(&old.sources, &new.sources, n).map(Pick::Source),
            Pick::Finish(at) => follow_finish(&old.finishes, &new.finishes, at).map(Pick::Finish),
            _ => return,
        };
        if let Some(p) = to.filter(|p| *p != self.pick) {
            self.pick = p;
            self.rev += 1;
        }
    }

    /// ids（GUI は今の経路の上の要素の id を渡す）と文書の名前 names に無い物を外す。外したら true。
    /// 経路を替えて外れた要素の選択は、経路を戻しても戻らない
    pub fn resolve(&mut self, ids: &[String], names: &Names) -> bool {
        let has = |id: &str| ids.iter().any(|i| i == id);
        let mut gone = false;
        let pick_gone = match &self.pick {
            Pick::Element(id) | Pick::Gap(Gap::After(id)) => !has(id),
            Pick::Group(id) => !names.groups.contains(id),
            Pick::Beam(n) => !names.beams.contains(n),
            Pick::Source(n) => !names.sources.contains(n),
            Pick::Finish(at) => !names.finishes.contains(at),
            _ => false,
        };
        if pick_gone {
            gone |= self.set_pick(Pick::None);
        }
        let face_gone = self
            .face
            .as_ref()
            .and_then(|f| f.elem.as_deref())
            .is_some_and(|id| !has(id));
        if face_gone {
            gone |= self.set_face(None);
        }
        if self.mech.as_ref().is_some_and(|m| !names.mechs.contains(m)) {
            gone |= self.set_mech(None);
        }
        gone
    }
}

/// 仕上げの付いた所が old から new に変わった後の、at の仕上げの所。残っていれば同じ所、数が同じで前に無かった所が
/// 1 つだけならそこ（対象を選び直した・付いている物の名前を変えた）、どちらでもなければ None。並びは文書の順なので、
/// 対象を選び直すと場所も変わる（[`crate::beam_doc::follow_name`] のように場所では探せない）
fn follow_finish(old: &[FinishAt], new: &[FinishAt], at: &FinishAt) -> Option<FinishAt> {
    if new.contains(at) {
        return Some(at.clone());
    }
    let mut fresh = new.iter().filter(|x| !old.contains(x));
    let to = fresh.next().filter(|_| old.len() == new.len())?;
    fresh.next().is_none().then(|| to.clone())
}

/// 系の面の番号 j の面（要素の中なら要素の id と何枚目か）
fn face_at(j: usize, ids: &[String], spans: &[Option<[usize; 2]>]) -> Face {
    for (id, s) in ids.iter().zip(spans) {
        if let Some(s) = s {
            if s[0] <= j && j <= s[1] && !id.is_empty() {
                return Face {
                    elem: Some(id.clone()),
                    k: j - s[0],
                };
            }
        }
    }
    Face { elem: None, k: j }
}
