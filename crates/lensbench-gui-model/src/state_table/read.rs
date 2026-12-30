//! マルチコンフィグの表が読む値の口（[`McRead`]）。文書（[`McDoc`]、文書の正と状態を当てた写し）が答える。表の行の読み方（[`Item::get`] など）はこの口だけを読む

use super::*;
use lensbench_docedit::block_read::BlockRead;
use lensbench_docedit::elem::{McComment, McPick};
use lensbench_docedit::gui_view::GuiView;
use lensbench_docedit::sys_doc::SysDoc;
use lensbench_project::{Block, ImportSource, Project};

/// 表が読む要素の値。要素はブロックの id で指し、st は状態（None は基本）。要素が無い・値を持たない要素は None
pub trait McRead {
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
    /// 状態 st が、自分のソルブ・ピックアップ（ブロックの `surface_ops`）を持つか
    fn own_solves(&self, st: Option<&str>) -> bool;
    /// 群の名前（[`Item::Shift`] の番号の順）
    fn groups(&self) -> Vec<String>;
    /// コメント行 k
    fn comment(&self, k: usize) -> Option<McComment>;
    /// 行の並び（保存の形、見え方の `mc_order`）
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
    /// 要素 id があり、面の値を書けるか（BS・プリズムなど、種類から面を作る要素には書けない）
    fn faced(&self, id: &str) -> bool;
    /// 要素 id の後の空気の厚さを書けるか（往路を戻る鏡・口の先に要素を持つ BS などの後には書けない）
    fn airy(&self, id: &str) -> bool;
    /// 要素 id の中身をロックしたか
    fn locked(&self, id: &str) -> bool;
    /// 要素 id の位置もロックしたか
    fn fixed(&self, id: &str) -> bool;
    /// 状態 n が、欄の無い系の値（温度・気圧、GLRS、像面など）を持つか
    fn has_more(&self, n: &str) -> bool;
    /// 要素 id（センサを持つ検出器）の状態 st のセンサのカタログのカメラ（Some(None) はセンサに値を書いた）
    fn sensor_part(&self, id: &str, st: Option<&str>) -> Option<Option<Part>>;
    /// 光源 id の状態 st のカタログの光源（Some(None) は値を書いた光源）
    fn source_part(&self, id: &str, st: Option<&str>) -> Option<Option<Part>>;
    /// 基本の光源の id と、カタログの光源を参照するか
    fn sources(&self) -> Vec<(String, bool)>;
    /// センサを持つ id のある検出器の id と、基本のセンサがカタログのカメラを参照するか
    fn detectors(&self) -> Vec<(Id, bool)>;
}

/// 表の行になる要素の種類の違い
#[derive(Debug, Clone, PartialEq)]
pub struct McElem {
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

/// 要素の一覧と、要素ごとの後の空気の id・折り返しの角度で置く鏡か
type ElemIndex = (Vec<McElem>, HashMap<Id, (Option<Id>, bool)>);

/// 文書の読み口: 文書の正と、状態ごとにそれを当てた写し
pub struct McDoc {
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
    pub fn of(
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
                    // 軸外の鏡は往路を戻る鏡と同じく置き方の傾き（fold は無い）
                    let fold = matches!(b, Block::Mirror { back: false, off_axis, .. } if *off_axis == [0.0; 2]);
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
    pub fn sys(&self) -> &SysDoc {
        &self.sys
    }

    /// id のある空気の、要素の並びの順の一覧（要素ごとに後ろの 1 つ。組合せの読み口との照合用）
    pub fn air_ids(&self) -> Vec<Id> {
        let (es, at) = self.index();
        es.iter()
            .filter_map(|e| at.get(&e.id)?.0.clone())
            .filter(|a| !a.is_empty())
            .collect()
    }

    /// 間隔環を置ける、id のある空気のブロック（並びの順、群・BS の口の中も。要素の後ろに空気が 2 つ以上続けば全部）
    pub fn spacer_airs(&self) -> Vec<Id> {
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
    pub fn with_view(mut self, v: &GuiView) -> McDoc {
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
        // 鏡は傾きだけ（往路を戻る鏡・軸外の鏡は置き方の傾き、ほかは折り返しの角度）
        if let Block::Mirror {
            fold,
            back,
            off_axis,
            place,
            ..
        } = b
        {
            let t = if *back || *off_axis != [0.0; 2] {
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
            before: 0.0,
            after: 0.0,
            after_parts: Vec::new(),
            off: None,
        };
        Some(lensbench_docedit::row_view::label(&r))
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

    fn own_solves(&self, st: Option<&str>) -> bool {
        let mut own = self
            .base
            .states
            .iter()
            .filter(|s| Some(s.name.as_str()) == st);
        own.any(|s| s.set.values().any(|m| m.contains_key("surface_ops")))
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
            .flat_map(|e| lensbench_docedit::face_items::edit_items(e).unwrap_or_default())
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
                .flat_map(|e| lensbench_docedit::face_items::edit_items(e).unwrap_or_default());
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

    fn faced(&self, id: &str) -> bool {
        self.block(id, None)
            .is_some_and(|(b, _)| b.faces().is_some())
    }

    fn airy(&self, id: &str) -> bool {
        // 値は何でもよい（書く先があるかだけを見る）
        lensbench_docedit::doc_edit::air_ops(&self.base, id, None, Some(0.0)).is_some()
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

    fn sensor_part(&self, id: &str, st: Option<&str>) -> Option<Option<Part>> {
        let b = self.json(id, st)?;
        let s = b.get("sensor").filter(|x| x.is_object())?;
        Some(s.get("catalog").and_then(Part::of))
    }

    fn source_part(&self, id: &str, st: Option<&str>) -> Option<Option<Part>> {
        let l = self.doc(st)?.sources.iter().find(|l| l.id == id)?;
        Some(l.catalog.as_ref().map(|r| Part {
            vendor: r.vendor.clone(),
            part: r.part.clone(),
            color: false,
        }))
    }

    fn detectors(&self) -> Vec<(Id, bool)> {
        fn walk(blocks: &[Block], out: &mut Vec<(Id, bool)>) {
            for b in blocks {
                match b {
                    Block::Group { blocks, .. } => walk(blocks, out),
                    Block::Splitter { spec, .. } => {
                        for k in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                            walk(k, out);
                        }
                    }
                    Block::Detector(_) if !b.id().is_empty() => {
                        let v = serde_json::to_value(b).unwrap_or_default();
                        if let Some(s) = v.get("sensor").filter(|x| x.is_object()) {
                            out.push((b.id().to_string(), s.get("catalog").is_some()));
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

    fn sources(&self) -> Vec<(String, bool)> {
        (self.base.sources.iter())
            .map(|l| (l.id.clone(), l.catalog.is_some()))
            .collect()
    }
}

/// 開口・遮蔽の面のブロック（置き方の行が無い）
fn aperture(b: &Block) -> bool {
    lensbench_docedit::row_view::ap_shape(b).is_some()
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
            Item::Sensor(id) => self.sets(n, id, "sensor"),
            // 状態の光源は並びをまるごと持つので、この光源の品が基本と違うときだけ
            Item::Source(id) => {
                st?.system.contains_key("sources")
                    && self.source_part(id, Some(n)) != self.source_part(id, None)
            }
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
