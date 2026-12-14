//! 多重構成の表が読む値の口（[`McRead`]）。組合せ（[`Combo`]）と文書（[`McDoc`]、文書の正と状態を当てた写し）で
//! 同じ答えになる。表の行の読み方（[`Item::get`] など）はこの口だけを読む

use super::*;
use crate::combo::{McComment, McPick};
use crate::gui_view::GuiView;
use lensbench_combo::block_read::BlockRead;
use lensbench_combo::sys_doc::SysDoc;
use lensbench_project::{Block, ImportSource, Project};

/// 表が読む要素の値。要素はブロックの id で指し、st は状態（None は基本）。要素が無い・値を持たない要素は None
pub(crate) trait McRead {
    /// ON か
    fn on(&self, id: &str, st: Option<&str>) -> Option<bool>;
    /// 要素の後の空気の厚さ
    fn air(&self, id: &str, st: Option<&str>) -> Option<f64>;
    /// .zmx の取り込みの構成の番号（1 から）
    fn config(&self, id: &str, st: Option<&str>) -> Option<usize>;
    /// 偏心・傾き（k = 0〜4 は dx dy tx ty tz）
    fn place(&self, id: &str, st: Option<&str>, k: usize) -> Option<f64>;
    /// 取り込みの中の群 g の移動
    fn zshift(&self, id: &str, g: usize, st: Option<&str>) -> Option<f64>;
    /// 行 it の値を状態 n が変えているか
    fn own(&self, it: &Item, n: &str) -> bool;
    /// 要素があるか
    fn has(&self, id: &str) -> bool;
    /// 要素の表示の名前（種類・品名）
    fn label(&self, id: &str) -> Option<String>;
    /// 取り込みの中の群 g の id
    fn zgroup_key(&self, id: &str, g: usize) -> Option<String>;
    /// 要素の面 surf の値 field の基本の上書き
    fn face_base(&self, id: &str, surf: usize, field: &str) -> Option<Value>;
    /// 今の状態
    fn active(&self) -> Option<String>;
    /// 群の名前（[`Item::Shift`] の番号の順）
    fn groups(&self) -> Vec<String>;
    /// コメント行 k
    fn comment(&self, k: usize) -> Option<McComment>;
    /// 行の並び（保存の形、[`super::picks::order_json`]）
    fn order(&self) -> Vec<(Option<String>, String)>;
    /// 状態 n の行 it のピックアップ
    fn pick(&self, it: &Item, n: &str) -> Option<McPick>;
    /// 系の値（状態の値。状態が系の値を持たなければ基本の値）
    fn sys_at(&self, st: Option<&str>) -> SysSnap;
    /// 絞りの面（要素の id と要素の面の番号。None は先頭に自動で置く絞り）
    fn stop(&self, st: Option<&str>) -> Option<(Id, usize)>;
    /// BS の経路
    fn path_at(&self, st: Option<&str>) -> String;
    /// 名前 g の群の移動
    fn group_shift(&self, g: &str, st: Option<&str>) -> Option<f64>;
    /// 状態 n が変えた要素 id の面 surf の値 field（基本の上書きと違う値だけ）
    fn face(&self, id: &str, n: &str, surf: usize, field: &str) -> Option<Value>;
    /// 状態の名前（並びの順）
    fn states(&self) -> Vec<String>;
    /// 表の行になる要素（木の順）
    fn elems(&self) -> Vec<McElem>;
    /// どれかの状態が上書きした要素 id の面の値（面・欄・値。状態ごとに並べる）
    fn surf_edits(&self, id: &str) -> Vec<(usize, String, Value)>;
    /// ピックアップのある行
    fn pick_rows(&self) -> Vec<Item>;
    /// 群 g（[`McRead::groups`] の番号）が役目（zoom・focus・fixed）を持つか
    fn group_role(&self, g: usize) -> bool;
    /// コメント行の数
    fn comment_count(&self) -> usize;
    /// id の空気のブロックが後にある要素
    fn air_owner(&self, air: &str) -> Option<Id>;
    /// 要素 id の後の空気の id（id の無い空気・空気が無ければ None）
    fn air_id(&self, id: &str) -> Option<Id>;
    /// 要素 id の中身をロックしたか
    fn locked(&self, id: &str) -> bool;
    /// 要素 id の位置もロックしたか
    fn fixed(&self, id: &str) -> bool;
    /// 状態 n が、欄の無い系の値（温度・気圧、GLRS、像面など）を持つか
    fn has_more(&self, n: &str) -> bool;
}

/// 表の行になる要素の種類の違い
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct McElem {
    pub id: Id,
    /// ON/OFF の行がある
    pub on: bool,
    /// .zmx の面の範囲の取り込み（構成・群の移動の行がある）
    pub range: bool,
    /// 状態で変えられる置き方の欄（[`Item::Place`] の k）
    pub place: &'static [usize],
    /// 取り込みの中の群の数
    pub zgroups: usize,
    /// 「+ 行」の欄に出す（BS と開口・遮蔽の面は出さない）
    pub menu: bool,
}

/// 置き方の欄: 鏡は傾きだけ
fn place_ks(mirror: bool, placed: bool) -> &'static [usize] {
    match (placed, mirror) {
        (false, _) => &[],
        (true, true) => &[2, 3],
        (true, false) => &[0, 1, 2, 3, 4],
    }
}

/// 組合せの読み口。表は読まない（表は [`McDoc`]）。組合せの状態のピックアップを行に移す
/// [`super::picks::from_states`] と、文書の読み口との照合が使う（組合せと一緒に消す）
#[cfg(test)]
impl McRead for Combo {
    fn on(&self, id: &str, st: Option<&str>) -> Option<bool> {
        let l = self.loc_of(id)?;
        self.get(&l)?;
        Some(self.on_in(&l, st))
    }

    fn air(&self, id: &str, st: Option<&str>) -> Option<f64> {
        let l = self.loc_of(id)?;
        self.get(&l)?;
        Some(self.air_at(&l, st))
    }

    fn config(&self, id: &str, st: Option<&str>) -> Option<usize> {
        let l = self.loc_of(id)?;
        (self.get(&l)?.kind() == ElemKind::ZmxRange).then(|| self.config_in(&l, st))
    }

    fn place(&self, id: &str, st: Option<&str>, k: usize) -> Option<f64> {
        let l = self.loc_of(id)?;
        self.get(&l)?
            .has_state_place()
            .then(|| place_get(self, &l, st, k))
    }

    fn zshift(&self, id: &str, g: usize, st: Option<&str>) -> Option<f64> {
        let l = self.loc_of(id)?;
        let base = self.get(&l)?.zgroup_shift(g)?;
        Some(
            st.and_then(|n| self.zgroup_state_shift(&l, g, n))
                .unwrap_or(base),
        )
    }

    fn own(&self, it: &Item, n: &str) -> bool {
        let at = it.at(self).unwrap_or_default();
        let l = &at;
        match it {
            Item::Sys(q) => self
                .state_snap(n)
                .is_some_and(|s| q.get(&s) != q.get(&SysParts::snap(self))),
            Item::Stop => self
                .all()
                .iter()
                .any(|l| self.state_stops(l).contains_key(n)),
            Item::Face(f) => self.state_edit(l, n, f.surf, &f.field).is_some(),
            Item::On(_) => self.state_on(l, n).is_some(),
            Item::Air(_) => self.state_air(l, n).is_some(),
            Item::Config(_) => self.state_config(l, n).is_some(),
            Item::Place(_, _) => self.state_place(l, n).is_some(),
            Item::Shift(g) => self.group_state_shift(*g, n).is_some(),
            Item::ZShift(_, g) => self.zgroup_state_shift(l, *g, n).is_some(),
            // 基本と同じ経路は文書に書かない（書き出すと落ちる）ので、変えていないとする
            Item::Path => self
                .state_path(n)
                .is_some_and(|p| p != SysParts::path(self)),
            Item::Comment(k) => self
                .mc_comments
                .get(*k)
                .is_some_and(|m| m.values.contains_key(n)),
        }
    }

    fn has(&self, id: &str) -> bool {
        self.loc_of(id).is_some_and(|l| self.get(&l).is_some())
    }

    fn label(&self, id: &str) -> Option<String> {
        Some(self.get(&self.loc_of(id)?)?.label())
    }

    fn zgroup_key(&self, id: &str, g: usize) -> Option<String> {
        let p = self.get(&self.loc_of(id)?)?;
        Some(p.zgroups().get(g)?.key().to_string())
    }

    fn face_base(&self, id: &str, surf: usize, field: &str) -> Option<Value> {
        self.get(&self.loc_of(id)?)?.base_edit(surf, field)
    }

    fn active(&self) -> Option<String> {
        self.active_state().map(str::to_string)
    }

    fn groups(&self) -> Vec<String> {
        Combo::groups(self)
            .into_iter()
            .map(|g| g.name.clone())
            .collect()
    }

    fn comment(&self, k: usize) -> Option<McComment> {
        self.mc_comments.get(k).cloned()
    }

    fn order(&self) -> Vec<(Option<String>, String)> {
        super::picks::order_json(self)
    }

    fn pick(&self, it: &Item, n: &str) -> Option<McPick> {
        super::picks::pick_of(self, it, n).cloned()
    }

    fn sys_at(&self, st: Option<&str>) -> SysSnap {
        snap_in(self, st)
    }

    fn stop(&self, st: Option<&str>) -> Option<(Id, usize)> {
        let (l, i) = self.stop_in(st)?;
        Some((self.id_at(&l)?, i))
    }

    fn path_at(&self, st: Option<&str>) -> String {
        st.and_then(|n| self.state_path(n))
            .unwrap_or_else(|| SysParts::path(self).to_string())
    }

    fn group_shift(&self, g: &str, st: Option<&str>) -> Option<f64> {
        let k = self.groups().iter().position(|d| d.name == g)?;
        let base = self.groups()[k].shift;
        Some(
            st.and_then(|n| self.group_state_shift(k, n))
                .unwrap_or(base),
        )
    }

    fn face(&self, id: &str, n: &str, surf: usize, field: &str) -> Option<Value> {
        self.state_edit(&self.loc_of(id)?, n, surf, field)
    }

    fn states(&self) -> Vec<String> {
        self.state_list()
    }

    fn elems(&self) -> Vec<McElem> {
        self.ids_all()
            .into_iter()
            .filter_map(|(l, id)| {
                let p = self.get(&l)?;
                let k = p.kind();
                Some(McElem {
                    id,
                    on: k.has_on(),
                    range: k == ElemKind::ZmxRange,
                    place: place_ks(k == ElemKind::Mirror, p.has_state_place()),
                    zgroups: p.zgroups().len(),
                    menu: !matches!(k, ElemKind::Splitter | ElemKind::Aperture),
                })
            })
            .collect()
    }

    fn surf_edits(&self, id: &str) -> Vec<(usize, String, Value)> {
        let Some(l) = self.loc_of(id) else {
            return Vec::new();
        };
        self.state_edits(&l)
            .values()
            .flatten()
            .map(|e| (e.surface, e.field.clone(), e.value.clone()))
            .collect()
    }

    fn pick_rows(&self) -> Vec<Item> {
        picks::rows(self)
    }

    fn group_role(&self, g: usize) -> bool {
        Combo::groups(self)
            .get(g)
            .is_some_and(|d| !d.role.is_empty())
    }

    fn comment_count(&self) -> usize {
        self.mc_comments.len()
    }

    fn air_owner(&self, air: &str) -> Option<Id> {
        let l = self.all().into_iter().find(|l| self.air_id_at(l) == air)?;
        self.id_at(&l)
    }

    fn air_id(&self, id: &str) -> Option<Id> {
        self.air_key(&self.loc_of(id)?, 0).map(str::to_string)
    }

    fn locked(&self, id: &str) -> bool {
        self.loc_of(id)
            .and_then(|l| self.get(&l))
            .is_some_and(|p| p.locked())
    }

    fn fixed(&self, id: &str) -> bool {
        self.loc_of(id)
            .and_then(|l| self.get(&l))
            .is_some_and(Pick::fixed)
    }

    fn has_more(&self, n: &str) -> bool {
        self.has_state_more(n)
    }
}

/// 要素の一覧と、要素ごとの後の空気の id・折り返しの角度で置く鏡か
type ElemIndex = (Vec<McElem>, HashMap<Id, (Option<Id>, bool)>);

/// 文書の読み口: 文書の正と、状態ごとにそれを当てた写し
pub(crate) struct McDoc {
    base: Project,
    /// 状態ごとにそれを当てた写し（読むときに作る。当てられない状態は None）
    states: Vec<(String, std::cell::OnceCell<Option<Project>>)>,
    /// 系の値（状態ごとの値の規則は組合せと同じ [`SysParts`]）
    sys: SysDoc,
    /// 読んだ系の値（基本と状態ごと。表は行ごと・状態ごとに読むので覚える）
    snaps: std::cell::RefCell<HashMap<Option<String>, SysSnap>>,
    /// 要素（[`McRead::elems`]）と、要素ごとの後の空気の id・折り返しの角度で置く鏡か（読むときに作る）
    elems: std::cell::OnceCell<ElemIndex>,
    /// 群の名前と役目を持つか（[`McRead::groups`]）
    groups: Vec<(String, bool)>,
    /// コメント行（見え方の `gui.view.mc_comments`）
    comments: Vec<McComment>,
    /// 行の並び（見え方の `gui.view.mc_order`）
    order: Vec<(Option<String>, String)>,
    /// 中身・位置をロックした要素（見え方の `gui.view.locked`・`lock_place`）
    locked: std::collections::BTreeSet<Id>,
    lock_place: std::collections::BTreeSet<Id>,
}

/// 文書の見え方（`gui.view`）の欄 key（無い・読めなければ既定）
fn view_of<T: serde::de::DeserializeOwned + Default>(p: &Project, key: &str) -> T {
    p.gui
        .as_ref()
        .and_then(|g| g.get("view"))
        .and_then(|v| v.get(key))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

/// 並び blocks の中の id の要素と、同じ並びの次の空気（要素の後の空気）
fn find<'a>(blocks: &'a [Block], id: &str) -> Option<(&'a Block, Option<&'a Block>)> {
    for (i, b) in blocks.iter().enumerate() {
        if !id.is_empty() && b.id() == id {
            let air = blocks.get(i + 1).filter(|a| matches!(a, Block::Air { .. }));
            return Some((b, air));
        }
        let here = || blocks.get(i + 1).filter(|a| matches!(a, Block::Air { .. }));
        match b {
            // 群の最後の要素の後の空気は群の後の空気
            Block::Group { blocks: kids, .. } => {
                if let Some((x, air)) = find(kids, id) {
                    let last = kids.last().is_some_and(|k| std::ptr::eq(k, x));
                    return Some((x, air.or_else(|| here().filter(|_| last))));
                }
            }
            Block::Splitter { spec, .. } => {
                let ports = [&spec.ports.b, &spec.ports.c, &spec.ports.d];
                if let Some(x) = ports.into_iter().find_map(|k| find(k, id)) {
                    return Some(x);
                }
            }
            _ => {}
        }
    }
    None
}

impl McDoc {
    /// 文書 p と見え方（今の状態 state・この状態だけの系の値を使う状態 sys_own）から作る（当てられない状態は
    /// 読めない状態にする）
    pub(crate) fn of(
        p: &Project,
        state: Option<&str>,
        sys_own: &std::collections::BTreeSet<String>,
    ) -> McDoc {
        let states = p
            .states
            .iter()
            .map(|s| (s.name.clone(), std::cell::OnceCell::new()))
            .collect();
        McDoc {
            base: p.clone(),
            states,
            sys: SysDoc::new(p, state, sys_own),
            snaps: Default::default(),
            elems: Default::default(),
            groups: group_names(&p.blocks),
            comments: view_of(p, "mc_comments"),
            order: view_of(p, "mc_order"),
            locked: view_of(p, "locked"),
            lock_place: view_of(p, "lock_place"),
        }
    }

    /// 要素の一覧と、要素ごとの後の空気の id・折り返しの角度で置く鏡か
    fn index(&self) -> &ElemIndex {
        self.elems.get_or_init(|| {
            let es = self.make_elems();
            let at = es
                .iter()
                .filter_map(|e| {
                    let (b, air) = self.block(&e.id, None)?;
                    let fold = matches!(b, Block::Mirror { back: false, .. });
                    Some((e.id.clone(), (air.map(|a| a.id().to_string()), fold)))
                })
                .collect();
            (es, at)
        })
    }

    fn make_elems(&self) -> Vec<McElem> {
        let mut out = Vec::new();
        walk_elems(&self.base.blocks, &mut |b| {
            // id の無いブロック（先頭の絞り）は表から指せない
            if b.id().is_empty() {
                return;
            }
            let file = matches!(
                b,
                Block::Import {
                    source: ImportSource::File(_),
                    ..
                }
            );
            let mirror = matches!(b, Block::Mirror { .. });
            // つなぎ・通過は組合せで編めない要素（ON/OFF・置き方の行が無い）
            let stop = matches!(
                b,
                Block::Stop { .. } | Block::Join { .. } | Block::Pass { .. }
            );
            out.push(McElem {
                id: b.id().to_string(),
                on: !stop,
                range: file,
                place: place_ks(mirror, !stop && !aperture(b)),
                zgroups: match b {
                    Block::Import { groups, .. } => groups.len(),
                    _ => 0,
                },
                menu: !matches!(b, Block::Splitter { .. }) && !aperture(b),
            });
        });
        out
    }

    /// 系の値（文書の正と今の状態）
    pub(crate) fn sys(&self) -> &SysDoc {
        &self.sys
    }

    /// id のある空気の、要素の並びの順の一覧（要素ごとに後ろの 1 つ。組合せの読み口との照合用）
    #[cfg(test)]
    pub(crate) fn air_ids(&self) -> Vec<Id> {
        let (es, at) = self.index();
        es.iter()
            .filter_map(|e| at.get(&e.id)?.0.clone())
            .filter(|a| !a.is_empty())
            .collect()
    }

    /// 間隔環を置ける、id のある空気のブロック（並びの順、群・BS の口の中も。要素の後ろに空気が 2 つ以上続けば全部）
    pub(crate) fn spacer_airs(&self) -> Vec<Id> {
        fn walk(blocks: &[Block], out: &mut Vec<Id>) {
            for b in blocks {
                match b {
                    Block::Air { id, .. } if !id.is_empty() => out.push(id.clone()),
                    Block::Group { blocks, .. } => walk(blocks, out),
                    Block::Splitter { spec, .. } => {
                        for k in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                            walk(k, out);
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.base.blocks, &mut out);
        out
    }

    /// 見え方のコメント行・行の並び・ロックを持たせる（正は `gui.view` を持たない）
    pub(crate) fn with_view(mut self, v: &GuiView) -> McDoc {
        self.comments.clone_from(&v.mc_comments);
        self.order.clone_from(&v.mc_order);
        self.locked = v.locked.iter().cloned().collect();
        self.lock_place = v.lock_place.iter().cloned().collect();
        self
    }

    fn doc(&self, st: Option<&str>) -> Option<&Project> {
        match st {
            None => Some(&self.base),
            Some(n) => {
                let (_, q) = self.states.iter().find(|(x, _)| x == n)?;
                q.get_or_init(|| self.base.with_state(n).ok()).as_ref()
            }
        }
    }

    /// 状態 st の id のブロックと後の空気
    fn block(&self, id: &str, st: Option<&str>) -> Option<(&Block, Option<&Block>)> {
        find(&self.doc(st)?.blocks, id)
    }

    /// 状態 n が id のブロックに書く値の名前 k があるか
    fn sets(&self, n: &str, id: &str, k: &str) -> bool {
        self.base
            .states
            .iter()
            .find(|s| s.name == n)
            .and_then(|s| s.set.get(id))
            .is_some_and(|m| m.contains_key(k))
    }

    /// 状態 n が id のブロックに書く値
    fn set_of(&self, n: &str, id: &str) -> Option<&serde_json::Map<String, Value>> {
        self.base.states.iter().find(|s| s.name == n)?.set.get(id)
    }

    /// 状態 st の id のブロックの JSON
    fn json(&self, id: &str, st: Option<&str>) -> Option<Value> {
        serde_json::to_value(self.block(id, st)?.0).ok()
    }
}

impl McRead for McDoc {
    fn on(&self, id: &str, st: Option<&str>) -> Option<bool> {
        let (b, _) = self.block(id, st)?;
        Some(b.place().is_none_or(|p| p.on))
    }

    fn air(&self, id: &str, st: Option<&str>) -> Option<f64> {
        let (_, air) = self.block(id, st)?;
        Some(match air {
            Some(Block::Air { t, .. }) => *t,
            _ => 0.0,
        })
    }

    fn config(&self, id: &str, st: Option<&str>) -> Option<usize> {
        let b = self.json(id, st)?;
        let f = &b["source"]["file"];
        (b["type"] == "import" && f.is_object()).then(|| f["config"].as_u64().unwrap_or(1) as usize)
    }

    fn place(&self, id: &str, st: Option<&str>, k: usize) -> Option<f64> {
        let (b, _) = self.block(id, st)?;
        // 鏡は傾きだけ（往路を戻る鏡は置き方の傾き、ほかは折り返しの角度）
        if let Block::Mirror {
            fold, back, place, ..
        } = b
        {
            let t = if *back {
                [place.tilt[0], place.tilt[1]]
            } else {
                *fold
            };
            return Some(match k {
                2 | 3 => t[k - 2],
                _ => 0.0,
            });
        }
        let p = b.place()?;
        Some(if k < 2 { p.decenter[k] } else { p.tilt[k - 2] })
    }

    fn zshift(&self, id: &str, g: usize, st: Option<&str>) -> Option<f64> {
        let b = self.json(id, st)?;
        b["groups"]
            .get(g)
            .map(|x| x["shift"].as_f64().unwrap_or(0.0))
    }

    fn own(&self, it: &Item, n: &str) -> bool {
        self.own_of(it, n).unwrap_or(false)
    }

    fn has(&self, id: &str) -> bool {
        self.block(id, None).is_some()
    }

    fn label(&self, id: &str) -> Option<String> {
        let (b, _) = self.block(id, None)?;
        let r = lensbench_project::rows::Row {
            id: id.to_string(),
            node: Default::default(),
            block: b.clone(),
            port: None,
            groups: Vec::new(),
            air: None,
            lead: None,
            back_to_d: false,
        };
        Some(lensbench_combo::row_view::label(&r))
    }

    fn zgroup_key(&self, id: &str, g: usize) -> Option<String> {
        let b = self.json(id, None)?;
        Some(b["groups"].get(g)?["id"].as_str()?.to_string())
    }

    fn face_base(&self, id: &str, surf: usize, field: &str) -> Option<Value> {
        let (b, _) = self.block(id, None)?;
        b.edits()
            .into_iter()
            .find(|e| e.surface == surf && e.field == field)
            .map(|e| e.value)
    }

    fn active(&self) -> Option<String> {
        self.sys.state.clone()
    }

    fn groups(&self) -> Vec<String> {
        self.groups.iter().map(|g| g.0.clone()).collect()
    }

    fn comment(&self, k: usize) -> Option<McComment> {
        self.comments.get(k).cloned()
    }

    fn order(&self) -> Vec<(Option<String>, String)> {
        self.order.clone()
    }

    fn pick(&self, it: &Item, n: &str) -> Option<McPick> {
        let s = self.base.states.iter().find(|s| s.name == n)?;
        s.picks.iter().find_map(|pk| {
            let (_, to, row) = super::picks::pick_row(self, pk)?;
            (to == *it).then(|| McPick {
                key: super::picks::key_of(it).1,
                to: n.to_string(),
                from: pk.from.clone(),
                row,
                scale: pk.scale,
                offset: pk.offset,
            })
        })
    }

    fn sys_at(&self, st: Option<&str>) -> SysSnap {
        let k = st.map(str::to_string);
        if let Some(x) = self.snaps.borrow().get(&k) {
            return x.clone();
        }
        let x = snap_in(&self.sys, st);
        self.snaps.borrow_mut().insert(k, x.clone());
        x
    }

    fn stop(&self, st: Option<&str>) -> Option<(Id, usize)> {
        // 状態の絞りは状態がブロックに書いた `stop`
        let own = st.and_then(|n| {
            let s = self.base.states.iter().find(|s| s.name == n)?;
            s.set
                .iter()
                .find_map(|(id, m)| Some((id.clone(), m.get("stop")?.as_u64()? as usize)))
        });
        own.or_else(|| first_stop(&self.base.blocks))
    }

    fn path_at(&self, st: Option<&str>) -> String {
        self.doc(st)
            .or(Some(&self.base))
            .and_then(|p| p.path.clone())
            .unwrap_or_default()
    }

    fn group_shift(&self, g: &str, st: Option<&str>) -> Option<f64> {
        let b = self.json(g, st)?;
        (b["type"] == "group").then(|| b["shift"].as_f64().unwrap_or(0.0))
    }

    fn face(&self, id: &str, n: &str, surf: usize, field: &str) -> Option<Value> {
        let list = self.set_of(n, id)?.get("surface_edits")?;
        let own = list
            .as_array()?
            .iter()
            .flat_map(|e| lensbench_combo::combo_tree::edit_items(e).unwrap_or_default())
            .find(|(s, f, _)| *s == surf && f == field)?
            .2;
        let (b, _) = self.block(id, None)?;
        let base = b
            .edits()
            .into_iter()
            .find(|e| e.surface == surf && e.field == field)
            .map(|e| e.value);
        let same = match (&own, &base) {
            (Value::Number(x), Some(Value::Number(y))) => x.as_f64() == y.as_f64(),
            _ => Some(&own) == base.as_ref(),
        };
        (!same).then_some(own)
    }

    fn states(&self) -> Vec<String> {
        self.base.states.iter().map(|s| s.name.clone()).collect()
    }

    fn elems(&self) -> Vec<McElem> {
        self.index().0.clone()
    }

    fn surf_edits(&self, id: &str) -> Vec<(usize, String, Value)> {
        // 状態の並びは基本の並びから始めるので、基本と同じ値は状態が変えた値でない（[`McRead::face`] と同じ）
        let mut out = Vec::new();
        for s in &self.base.states {
            let Some(list) = s
                .set
                .get(id)
                .and_then(|m| m.get("surface_edits")?.as_array())
            else {
                continue;
            };
            let items = list
                .iter()
                .flat_map(|e| lensbench_combo::combo_tree::edit_items(e).unwrap_or_default());
            out.extend(items.filter(|(k, f, _)| self.face(id, &s.name, *k, f).is_some()));
        }
        out
    }

    fn pick_rows(&self) -> Vec<Item> {
        let mut out: Vec<Item> = Vec::new();
        for s in &self.base.states {
            for pk in &s.picks {
                if let Some((_, it, _)) = picks::pick_row(self, pk) {
                    out.push(it);
                }
            }
        }
        out.dedup();
        out
    }

    fn group_role(&self, g: usize) -> bool {
        self.groups.get(g).is_some_and(|x| x.1)
    }

    fn comment_count(&self) -> usize {
        self.comments.len()
    }

    fn air_owner(&self, air: &str) -> Option<Id> {
        self.index()
            .1
            .iter()
            .find(|(_, (a, _))| a.as_deref() == Some(air))
            .map(|(id, _)| id.clone())
    }

    fn air_id(&self, id: &str) -> Option<Id> {
        self.index().1.get(id)?.0.clone().filter(|a| !a.is_empty())
    }

    fn locked(&self, id: &str) -> bool {
        self.locked.contains(id)
    }

    fn fixed(&self, id: &str) -> bool {
        self.locked.contains(id) && self.lock_place.contains(id)
    }

    fn has_more(&self, n: &str) -> bool {
        self.sys.has_state_more(n)
    }
}

/// 開口・遮蔽の面のブロック（置き方の行が無い）
fn aperture(b: &Block) -> bool {
    lensbench_combo::combo::aperture::is_aperture_block(
        &serde_json::to_value(b).unwrap_or_default(),
    )
}

/// 要素のブロックを木の順に（群の中・分岐のある BS の口の先も。空気・検出器・群は要素でない）
fn walk_elems(blocks: &[Block], f: &mut dyn FnMut(&Block)) {
    for b in blocks {
        match b {
            Block::Group { blocks, .. } => walk_elems(blocks, f),
            Block::Air { .. } | Block::Detector(_) => {}
            Block::Splitter { spec, .. } => {
                f(b);
                for k in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    walk_elems(k, f);
                }
            }
            _ => f(b),
        }
    }
}

impl McDoc {
    /// [`McRead::own`]（読めない行は None）
    fn own_of(&self, it: &Item, n: &str) -> Option<bool> {
        let st = self.base.states.iter().find(|s| s.name == n);
        Some(match it {
            Item::On(id) => self.sets(n, id, "on"),
            Item::Air(id) => match &self.index().1.get(id)?.0 {
                Some(a) => self.sets(n, a, "t"),
                None => false,
            },
            Item::Config(id) => self.sets(n, id, "source"),
            Item::Place(id, k) => match self.index().1.get(id)?.1 {
                true => self.sets(n, id, "fold"),
                false => self.sets(n, id, if *k < 2 { "decenter" } else { "tilt" }),
            },
            Item::ZShift(id, g) => {
                let b = self.json(id, None)?;
                let key = b["groups"].get(*g)?["id"].as_str()?.to_string();
                self.sets(n, &key, "shift")
            }
            Item::Sys(q) => q.get(&self.sys_at(Some(n))) != q.get(&self.sys_at(None)),
            Item::Stop => st?.set.values().any(|m| m.contains_key("stop")),
            Item::Face(f) => self.face(&f.id, n, f.surf, &f.field).is_some(),
            Item::Shift(g) => self.sets(n, &self.groups.get(*g)?.0, "shift"),
            Item::Path => {
                st?.system.contains_key("path") && self.path_at(Some(n)) != self.path_at(None)
            }
            Item::Comment(k) => self.comments.get(*k)?.values.contains_key(n),
        })
    }
}

/// 群の名前と役目を持つか: 並びごとに、並びの中の群（入れ子は外から）を先に、それから並びの BS の口 B・C・D の先
fn group_names(blocks: &[Block]) -> Vec<(String, bool)> {
    type Out = Vec<(String, bool)>;
    fn local<'a>(blocks: &'a [Block], out: &mut Out, bss: &mut Vec<&'a Block>) {
        for b in blocks {
            match b {
                Block::Group { blocks, role, .. } => {
                    out.push((b.id().to_string(), role.is_some()));
                    local(blocks, out, bss);
                }
                Block::Splitter { .. } => bss.push(b),
                _ => {}
            }
        }
    }
    fn go(blocks: &[Block], out: &mut Out) {
        let mut bss = Vec::new();
        local(blocks, out, &mut bss);
        for b in bss {
            if let Block::Splitter { spec, .. } = b {
                for k in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    go(k, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    go(blocks, &mut out);
    out
}

/// 基本の絞り: 木の順で最初に `stop` を書いたブロックの面、無ければ最初の id のある絞りのブロック
fn first_stop(blocks: &[Block]) -> Option<(Id, usize)> {
    fn walk(blocks: &[Block], f: &mut dyn FnMut(&Block)) {
        for b in blocks {
            f(b);
            match b {
                Block::Group { blocks, .. } => walk(blocks, f),
                Block::Splitter { spec, .. } => {
                    for k in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                        walk(k, f);
                    }
                }
                _ => {}
            }
        }
    }
    let (mut face, mut stop) = (None, None);
    walk(blocks, &mut |b| {
        let v = serde_json::to_value(b).unwrap_or_default();
        if face.is_none() && !b.id().is_empty() {
            if let Some(k) = v["stop"].as_u64() {
                face = Some((b.id().to_string(), k as usize));
            }
        }
        if stop.is_none() && matches!(b, Block::Stop { .. }) && !b.id().is_empty() {
            stop = Some((b.id().to_string(), 0));
        }
    });
    face.or(stop)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 並び bs（群・BS の口の先も）で要素 id のすぐ後が空気のブロック（群の最後の要素は群の後）
    pub(super) fn air_follows(bs: &[Block], id: &str) -> bool {
        fn walk(bs: &[Block], id: &str, after: Option<&Block>) -> Option<bool> {
            for (i, b) in bs.iter().enumerate() {
                let next = bs.get(i + 1).or(after.filter(|_| i + 1 == bs.len()));
                if b.id() == id {
                    return Some(matches!(next, Some(Block::Air { .. })));
                }
                let found = match b {
                    Block::Group { blocks, .. } => walk(blocks, id, next),
                    Block::Splitter { spec, .. } => [&spec.ports.b, &spec.ports.c, &spec.ports.d]
                        .into_iter()
                        .find_map(|l| walk(l, id, None)),
                    _ => None,
                };
                if found.is_some() {
                    return found;
                }
            }
            None
        }
        walk(bs, id, None).unwrap_or(false)
    }

    /// 表の読み口の答えが期待値（[`crate::expect`]、前の読み方＝組合せと同じだった答えから作った）と同じ: 例題の
    /// 全部（状態が無い例題は 2 つ足す）で、最後の状態の要素の値（ON/OFF・後の空気・構成・偏心と傾き・取り込みの群の
    /// 移動）・面の値・絞り・ピックアップを表の編集で書き、ロックを見え方に置いてから、基本と各状態の全部の要素の値を読む
    #[test]
    fn table_reads_match_the_document() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
            .collect();
        names.sort();
        let none = |_: &Face| None;
        let cache = HashMap::new();
        let cx = Cx {
            now: &none,
            cache: &cache,
        };
        let (mut files, mut vals, mut faces, mut stops, mut rows, mut lists, mut picks) =
            (0, 0, 0, 0, 0, 0, 0);
        let mut ex = crate::expect::Expect::new("table_reads");
        for f in names {
            let v: Value = serde_json::from_str(
                &std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap(),
            )
            .unwrap();
            let Ok(mut p) = lensbench_combo::doc_open::open(&v, &dir) else {
                continue;
            };
            let added = p.states.is_empty();
            if added {
                use lensbench_project::doc_ops::{apply, DocOp};
                let add = |state: &str, from: Option<&str>| DocOp::AddState {
                    state: state.into(),
                    from: from.map(str::to_string),
                    after: None,
                };
                p = apply(
                    &p,
                    &[add("Config 1", None), add("Config 2", Some("Config 1"))],
                )
                .unwrap();
            }
            let mut gv = GuiView::default();
            // 表の編集を文書の操作で当てる（当てられなければそのまま）
            let edit = |p: &mut Project, gv: &mut GuiView, e: McEdit| {
                let d = McDoc::of(p, gv.state.as_deref(), &gv.sys_own);
                let view = crate::state_table::View::default();
                if let Some(Ok((ops, v))) = e.ops(p, &d, gv, &view, &none) {
                    if let Ok(q) = lensbench_project::doc_ops::apply(p, &ops) {
                        *p = q;
                        if let Some(v) = v {
                            *gv = v;
                        }
                    }
                }
            };
            let states: Vec<String> = p.states.iter().map(|s| s.name.clone()).collect();
            let last = states.last().cloned();
            // 空気のブロックが無い要素（往路を戻る鏡など）と分岐のある BS の後の空気は書かない
            let no_air = |p: &Project, _: &McDoc, id: &str| {
                !air_follows(&p.blocks, id)
                    || matches!(
                        lensbench_project::doc_ops::find_block(&p.blocks, id),
                        Some(Block::Splitter { spec, .. }) if !spec.ports.is_empty()
                    )
            };
            let d0 = McDoc::of(&p, None, &gv.sys_own);
            for it in items(&d0, true, &[]) {
                let v = match &it {
                    Item::On(_) => Val::Bool(false),
                    Item::Air(id) if no_air(&p, &d0, id) => continue,
                    Item::Air(_) => Val::Num(6.25),
                    Item::Config(_) => Val::Int(2),
                    Item::Place(_, k) => Val::Num(0.1 * (*k + 1) as f64),
                    Item::ZShift(_, _) => Val::Num(0.3),
                    Item::Shift(_) => Val::Num(0.3),
                    Item::Sys(SysQ::ObjDist) => Val::Num(777.0),
                    _ => continue,
                };
                edit(&mut p, &mut gv, McEdit::Set(it, last.clone(), v));
            }
            // 面の値: 面の並びを持つ最初の要素の面 0 の曲率半径
            let face = d0.elems().into_iter().map(|e| e.id).find(|id| {
                lensbench_project::doc_ops::find_block(&p.blocks, id)
                    .is_some_and(|b| b.elem_kind() == ElemKind::Lens)
            });
            if let Some(id) = &face {
                let it = Item::Face(Face {
                    id: id.clone(),
                    surf: 0,
                    field: "r".into(),
                    idx: None,
                });
                edit(
                    &mut p,
                    &mut gv,
                    McEdit::Set(it, last.clone(), Val::Num(55.0)),
                );
                // 絞りもその要素の面 1 に
                let stop = Val::Stop(Some((id.clone(), 1)));
                edit(&mut p, &mut gv, McEdit::Set(Item::Stop, last.clone(), stop));
            }
            // ピックアップ（行が出る）: 系の値と、空気のある最後の要素の後の空気
            let d1 = McDoc::of(&p, None, &gv.sys_own);
            let picked: Vec<Item> = std::iter::once(Item::Sys(SysQ::Wave(0)))
                .chain(
                    d1.elems()
                        .into_iter()
                        .rev()
                        .find(|e| !no_air(&p, &d1, &e.id))
                        .map(|e| Item::Air(e.id)),
                )
                .collect();
            if let Some(n) = &last {
                // 表の行の順に（整数の欄＝主の波長も整数のまま写る）
                let src = picks::Src::conf("");
                let mut all: Vec<(Item, f64)> = picked.iter().map(|it| (it.clone(), 0.5)).collect();
                all.insert(1, (Item::Sys(SysQ::Primary), 0.0));
                for (it, o) in all {
                    let e = McEdit::Pick(it, n.clone(), Some((src.clone(), 1.0, o)));
                    edit(&mut p, &mut gv, e);
                    picks += 1;
                }
            }
            // 見え方: 足した状態は最後の状態を今の状態に。ロックは最初の要素の中身と位置、2 つ目の要素の中身だけ
            if added {
                gv.state.clone_from(&last);
            }
            for (k, e) in d1.elems().into_iter().take(2).enumerate() {
                gv.set_lock(&e.id, true, k == 0);
            }
            let d = McDoc::of(&p, gv.state.as_deref(), &gv.sys_own).with_view(&gv);
            ex.line(
                format_args!("{f} doc"),
                format_args!(
                    "{} {}",
                    crate::expect::digest_sorted(&p),
                    crate::expect::digest(&gv)
                ),
            );
            let mut got = format!("{:?}", d.elems());
            let sts: Vec<Option<&str>> = std::iter::once(None)
                .chain(states.iter().map(|s| Some(s.as_str())))
                .collect();
            for e in d.elems() {
                let id = e.id;
                for st in &sts {
                    got.push_str(&format!(
                        "|{id} {st:?} {:?} {:?} {} {} {:?} {:?} {:?} {:?}",
                        d.on(&id, *st),
                        d.air(&id, *st),
                        d.locked(&id),
                        d.fixed(&id),
                        d.air_id(&id),
                        d.config(&id, *st),
                        (0..5).map(|k| d.place(&id, *st, k)).collect::<Vec<_>>(),
                        (0..4).map(|g| d.zshift(&id, g, *st)).collect::<Vec<_>>(),
                    ));
                    vals += 1;
                }
            }
            for st in &sts {
                stops += d.stop(*st).is_some() as usize;
                got.push_str(&format!(
                    "|{st:?} {:?} {:?} {:?} {:?} {:?}",
                    d.sys_at(*st),
                    d.stop(*st),
                    d.path_at(*st),
                    st.map(|n| d.has_more(n)),
                    d.groups()
                        .iter()
                        .map(|g| d.group_shift(g, *st))
                        .collect::<Vec<_>>(),
                ));
            }
            // 表の行の並び（状態が変えた行だけと全部）
            for all in [false, true] {
                let rows = items(&d, all, &[]);
                got.push_str(&format!("|{all} {rows:?}"));
                assert!(picked.iter().all(|it| rows.contains(it)), "picked {f}");
                lists += 1;
            }
            // 表の行の値・名前・状態が変えているか（表が読む口）
            for it in items(&d, true, &[]) {
                got.push_str(&format!(
                    "|{it:?} {:?} {} {:?}",
                    it.label(&d),
                    it.locked(&d),
                    it.range_key(&d)
                ));
                for st in &sts {
                    got.push_str(&format!(" {:?}", it.get(&d, *st, &cx)));
                }
                for n in &states {
                    got.push_str(&format!(" {}", d.own(&it, n)));
                    rows += 1;
                }
            }
            for it in items(&d, true, &[]) {
                if let Item::Face(fc) = &it {
                    for n in &states {
                        let x = d.face(&fc.id, n, fc.surf, &fc.field);
                        got.push_str(&format!(" {x:?}"));
                        faces += x.is_some() as usize;
                    }
                }
            }
            ex.line(format_args!("{f} reads"), crate::expect::digest(&got));
            files += 1;
        }
        ex.check();
        assert!(
            files >= 25
                && vals >= 230
                && faces >= 5
                && stops >= 20
                && rows >= 1000
                && lists >= 50
                && picks >= 45,
            "{files} {vals} {faces} {stops} {rows} {lists} {picks}"
        );
    }
}

#[cfg(test)]
mod doc_tests {
    use super::*;
    use crate::combo_doc::{ComboDoc, DocMark};

    /// 例題 f（`examples/projects`、拡張子なし）を開いた GUI の文書
    fn opened(v: &Value, dir: &std::path::Path) -> Option<ComboDoc> {
        let p = lensbench_combo::doc_open::open(v, dir).ok()?;
        Some(ComboDoc::of_mark(DocMark {
            truth: Some(p),
            view: GuiView::default(),
            raw: None,
        }))
    }

    /// GUI の表は文書の正から読む: 版が同じ間は同じ読み口を使い、編集で版が進むと作り直す
    #[test]
    fn the_table_reads_the_document_of_the_gui() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
        let v: Value = serde_json::from_str(
            &std::fs::read_to_string(dir.join("P6_states_focus_group.json")).unwrap(),
        )
        .unwrap();
        let mut doc = opened(&v, &dir).unwrap();
        let a = doc.mc_doc().expect("the document");
        assert!(std::rc::Rc::ptr_eq(&a, &doc.mc_doc().unwrap()));
        assert!(!items(&*a, false, &[]).is_empty());
        // 状態を変える編集で版が進むと読み直す
        let n = a.states()[0].clone();
        let id = a.elems()[0].id.clone();
        let e = McEdit::Set(Item::Air(id.clone()), Some(n.clone()), Val::Num(12.5));
        let t = doc.truth().unwrap();
        let none = |_: &Face| None;
        let view = crate::state_table::View::default();
        let Some(Ok((ops, _))) = e.ops(&t, &*a, doc.gui_view(), &view, &none) else {
            panic!("no ops");
        };
        doc.apply_ops(&ops, None, std::path::Path::new("")).unwrap();
        let b = doc.mc_doc().unwrap();
        assert!(!std::rc::Rc::ptr_eq(&a, &b));
        assert_eq!(b.air(&id, Some(&n)), Some(12.5));
        assert!(items(&*b, false, &[]).contains(&Item::Air(id)));
    }

    /// 組合せの欄が文書から読む値（設定の要約・作れない設定の説明・間隔環を置ける空気・保持する要素の径）が、
    /// 例題の全部で期待値（前の読み方＝組合せから読んだものと同じだった値から作った）と同じ
    #[test]
    fn combination_list_reads_match_the_expected_values() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
            .collect();
        names.sort();
        let (mut files, mut airs, mut held) = (0, 0, 0);
        let mut ex = crate::expect::Expect::new("combination_list_reads");
        for f in names {
            let v: Value = serde_json::from_str(
                &std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap(),
            )
            .unwrap();
            let Some(doc) = opened(&v, &dir) else {
                continue;
            };
            let (Some(md), Some(t)) = (doc.mc_doc(), doc.truth_ref()) else {
                continue;
            };
            let ds = crate::catalog::held_diameters_for_tests(t);
            // 要素を保持する機構部品（カタログの品は径の一覧が無いので None）
            held += (t.mechanics.iter())
                .filter(|m| {
                    m.holds.first().is_some_and(|id| {
                        lensbench_project::doc_ops::find_block(&t.blocks, id).is_some()
                    })
                })
                .count();
            let sp = md.spacer_airs();
            // 間隔環を置ける空気は、要素の後の最初の空気を全部含む
            assert!(md.air_ids().iter().all(|a| sp.contains(a)), "{f}");
            airs += md.air_ids().len();
            let got = format!(
                "{:?} {:?} {:?} {:?} {:?}",
                md.sys().settings_summary(),
                md.sys().settings_problems(),
                md.air_ids(),
                ds,
                sp
            );
            ex.line(&f, crate::expect::digest(&got));
            files += 1;
        }
        ex.check();
        assert!(
            files >= 20 && airs >= 10 && held >= 3,
            "{files} {airs} {held}"
        );
    }

    /// 要素の後ろに空気を 2 つ並べた所は、2 つ目も間隔環の置き先に出る（要素の後の空気の口は最初の空気だけを読む）
    #[test]
    fn second_air_after_an_element_takes_a_spacer() {
        let v = serde_json::json!({
            "wavelengths": [{"um": 0.55}],
            "aperture": {"type": "epd", "value": 10},
            "fields": {"type": "angle", "points": [[0, 0]]},
            "blocks": [
                {"type": "stop", "semi": 5},
                {"type": "air", "t": 2},
                {"type": "lens", "id": "L1", "source": {"surfaces": [{"radius": 50, "t": 4, "medium": "N-BK7"}, {"radius": -50}]}},
                {"type": "air", "id": "a1", "t": 2},
                {"type": "air", "id": "a2", "t": 3},
                {"type": "lens", "id": "L2", "source": {"surfaces": [{"radius": 50, "t": 4, "medium": "N-BK7"}, {"radius": -50}]}},
                {"type": "air", "t": 40}
            ]
        });
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/glass");
        let doc = opened(&v, &dir).expect("the document");
        let md = doc.mc_doc().expect("document");
        assert_eq!(md.spacer_airs(), ["a1", "a2"]);
        assert!(!md.air_ids().iter().any(|a| a == "a2"));
    }

    /// 状態の面の上書きの並びは基本の並びから始まるので、基本と同じ値（ここでは半径の上書きと一緒に写った基本の
    /// 有効半径）は状態が変えた値でなく、表の行に出ない（前は出ていた）
    #[test]
    fn state_faces_equal_to_the_base_are_not_rows() {
        let p: Project = serde_json::from_value(serde_json::json!({
            "wavelengths": [{"um": 0.55}],
            "aperture": {"type": "epd", "value": 10},
            "fields": {"type": "angle", "points": [[0, 0]]},
            "blocks": [
                {"type": "lens", "id": "L1", "source": {"surfaces": [{"radius": 50, "t": 4, "medium": "N-BK7"}, {"radius": -50}]},
                 "surface_edits": [{"surface": 0, "set": {"semi": 5.2}}]},
                {"type": "air", "t": 40}
            ],
            "states": [
                {"name": "A"},
                {"name": "B", "set": {"L1": {"surface_edits": [
                    {"surface": 0, "set": {"semi": 5.2}},
                    {"surface": 0, "set": {"radius": 60}}
                ]}}}
            ]
        }))
        .unwrap();
        let md = McDoc::of(&p, None, &Default::default());
        assert_eq!(md.surf_edits("L1"), [(0, "r".to_string(), json!(60.0))]);
        let faces: Vec<String> = super::super::faces::face_items(&md, "L1")
            .into_iter()
            .map(|f| f.field)
            .collect();
        assert_eq!(faces, ["r"]);
    }
}

#[cfg(test)]
mod air_tests {
    use super::*;

    /// 要素の後の空気（空気のブロックが後に無い要素・群の最後の要素は群の後の空気も。往路を戻る鏡・つなぎは除く）の
    /// 表の編集が文書の操作で当たる: 例題の全部の要素で、基本と最後の状態の値を変えると、文書の読み口がその値を読み、状態が当たる
    #[test]
    fn air_edits_go_through_document_ops() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/projects");
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(str::to_string))
            .collect();
        names.sort();
        let view = View::default();
        let none = |_: &Face| None;
        let (mut n, mut bare) = (0, 0);
        for f in names {
            let v: Value = serde_json::from_str(
                &std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap(),
            )
            .unwrap();
            let Ok(mut t) = lensbench_combo::doc_open::open(&v, &dir) else {
                continue;
            };
            if t.states.is_empty() {
                let op = lensbench_project::doc_ops::DocOp::AddState {
                    state: "Config 1".into(),
                    from: None,
                    after: None,
                };
                t = lensbench_project::doc_ops::apply(&t, &[op]).unwrap();
            }
            let st = t.states.last().unwrap().name.clone();
            let gv = crate::gui_view::GuiView::default();
            let c = McDoc::of(&t, None, &gv.sys_own);
            for el in c.elems() {
                let id = el.id;
                // 往路を戻る鏡・口へのつなぎ・分岐した BS の後には空気を置けない
                let b = lensbench_project::doc_ops::find_block(&t.blocks, &id).unwrap();
                let skip = match b {
                    Block::Mirror { back, .. } => *back,
                    Block::Join { .. } => true,
                    Block::Splitter { spec, .. } => !spec.ports.is_empty(),
                    _ => false,
                };
                if skip {
                    continue;
                }
                for (s, x) in [(None, 3.5), (Some(st.clone()), 6.25)] {
                    let e = McEdit::Set(Item::Air(id.clone()), s.clone(), Val::Num(x));
                    let at = format!("{f} {id} {s:?}");
                    let Some(Ok((ops, ..))) = e.ops(&t, &c, &gv, &view, &none) else {
                        panic!("no ops {at}");
                    };
                    let q = lensbench_project::doc_ops::apply(&t, &ops).unwrap();
                    q.with_state(&st).unwrap_or_else(|e| panic!("{at}: {e:?}"));
                    let d = McDoc::of(&q, None, &gv.sys_own);
                    assert_eq!(d.air(&id, s.as_deref()), Some(x), "{at}");
                    n += 1;
                    bare += !super::tests::air_follows(&t.blocks, &id) as usize;
                }
            }
        }
        assert!(n >= 100 && bare >= 2, "{n} {bare}");
    }
}
