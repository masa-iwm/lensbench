//! 多重構成の表が読む値の口（[`McRead`]）。組合せ（[`Combo`]）と文書（[`McDoc`]、文書の正と状態を当てた写し）で
//! 同じ答えになる。表を文書に描くまでは組合せで描き、文書の側は照合の試験で確かめる

use super::*;
use lensbench_combo::block_read::BlockRead;
use lensbench_combo::sys_doc::SysDoc;
use lensbench_project::{Block, Project};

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
    /// 要素の行 it の値を状態 n が変えているか（要素の行でなければ None）
    fn own(&self, it: &Item, n: &str) -> Option<bool>;
    /// 系の値（状態の値。状態が系の値を持たなければ基本の値）
    fn snap(&self, st: Option<&str>) -> SysSnap;
    /// 絞りの面（要素の id と要素の面の番号。None は先頭に自動で置く絞り）
    fn stop(&self, st: Option<&str>) -> Option<(Id, usize)>;
    /// BS の経路
    fn path(&self, st: Option<&str>) -> String;
    /// 名前 g の群の移動
    fn group_shift(&self, g: &str, st: Option<&str>) -> Option<f64>;
    /// 状態 n が変えた要素 id の面 surf の値 field（基本の上書きと違う値だけ）
    fn face(&self, id: &str, n: &str, surf: usize, field: &str) -> Option<Value>;
}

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

    fn own(&self, it: &Item, n: &str) -> Option<bool> {
        matches!(
            it,
            Item::On(_) | Item::Air(_) | Item::Config(_) | Item::Place(..) | Item::ZShift(..)
        )
        .then(|| it.own(self, n))
    }

    fn snap(&self, st: Option<&str>) -> SysSnap {
        snap_in(self, st)
    }

    fn stop(&self, st: Option<&str>) -> Option<(Id, usize)> {
        let (l, i) = self.stop_in(st)?;
        Some((self.id_at(&l)?, i))
    }

    fn path(&self, st: Option<&str>) -> String {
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
}

/// 文書の読み口: 文書の正と、状態ごとにそれを当てた写し
pub(crate) struct McDoc {
    base: Project,
    states: Vec<(String, Project)>,
    /// 系の値（状態ごとの値の規則は組合せと同じ [`SysParts`]）
    sys: SysDoc,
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
    /// 文書 p と見え方（この状態だけの系の値を使う状態 sys_own）から作る（当てられない状態は読めない状態にする）
    pub(crate) fn of(p: &Project, sys_own: &std::collections::BTreeSet<String>) -> McDoc {
        let states = p
            .states
            .iter()
            .filter_map(|s| Some((s.name.clone(), p.with_state(&s.name).ok()?)))
            .collect();
        McDoc {
            base: p.clone(),
            states,
            sys: SysDoc::new(p, None, sys_own),
        }
    }

    fn doc(&self, st: Option<&str>) -> Option<&Project> {
        match st {
            None => Some(&self.base),
            Some(n) => self.states.iter().find(|(x, _)| x == n).map(|(_, p)| p),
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

    fn own(&self, it: &Item, n: &str) -> Option<bool> {
        Some(match it {
            Item::On(id) => self.sets(n, id, "on"),
            Item::Air(id) => match self.block(id, None)?.1 {
                Some(a) => self.sets(n, a.id(), "t"),
                None => false,
            },
            Item::Config(id) => self.sets(n, id, "source"),
            Item::Place(id, k) => match self.block(id, None)?.0 {
                Block::Mirror { back: false, .. } => self.sets(n, id, "fold"),
                _ => self.sets(n, id, if *k < 2 { "decenter" } else { "tilt" }),
            },
            Item::ZShift(id, g) => {
                let b = self.json(id, None)?;
                let key = b["groups"].get(*g)?["id"].as_str()?.to_string();
                self.sets(n, &key, "shift")
            }
            _ => return None,
        })
    }

    fn snap(&self, st: Option<&str>) -> SysSnap {
        snap_in(&self.sys, st)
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

    fn path(&self, st: Option<&str>) -> String {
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

    /// 表の読み口は組合せと文書で同じ答え: 例題の全部（状態が無い例題は 2 つ足す）で、最後の状態の要素の値
    /// （ON/OFF・後の空気・構成・偏心と傾き・取り込みの群の移動）を変えてから、基本と各状態の全部の要素の値を比べる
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
        let (mut files, mut vals, mut faces, mut stops) = (0, 0, 0, 0);
        for f in names {
            let v: Value = serde_json::from_str(
                &std::fs::read_to_string(dir.join(format!("{f}.json"))).unwrap(),
            )
            .unwrap();
            let Ok(mut c) = Combo::from_project(&v, &dir) else {
                continue;
            };
            c.freeze_ids();
            if c.state_count() == 0 {
                c.add_state("Config 1", None);
                c.add_state("Config 2", Some("Config 1"));
            }
            let states = c.state_list();
            let last = states.last().cloned();
            for it in items(&c, true, &[]) {
                // 空気のブロックが無い要素（往路を戻る鏡・分岐のある BS など）の後の空気は、組合せは無い id に書き、
                // 文書は読めない（表を文書に描くときは空気を作る操作にする）
                let bs = it.at(&c).is_some_and(|l| {
                    !c.has_air_at(&l) || c.get(&l).is_some_and(|p| p.is_branched())
                });
                let v = match &it {
                    Item::On(_) => Val::Bool(false),
                    Item::Air(_) if bs => continue,
                    Item::Air(_) => Val::Num(6.25),
                    Item::Config(_) => Val::Int(2),
                    Item::Place(_, k) => Val::Num(0.1 * (*k + 1) as f64),
                    Item::ZShift(_, _) => Val::Num(0.3),
                    Item::Shift(_) => Val::Num(0.3),
                    Item::Sys(SysQ::ObjDist) => Val::Num(777.0),
                    _ => continue,
                };
                it.set(&mut c, last.as_deref(), v, &cx);
            }
            // 面の値: 面の並びを持つ最初の要素の面 0 の曲率半径
            let face = c.ids_all().into_iter().find_map(|(l, id)| {
                let p = c.get(&l)?;
                (!p.locked() && p.kind() == ElemKind::Lens).then_some(id)
            });
            if let Some(id) = &face {
                let it = Item::Face(Face {
                    id: id.clone(),
                    surf: 0,
                    field: "r".into(),
                    idx: None,
                });
                it.set(&mut c, last.as_deref(), Val::Num(55.0), &cx);
                // 絞りもその要素の面 1 に
                let stop = Val::Stop(Some((id.clone(), 1)));
                Item::Stop.set(&mut c, last.as_deref(), stop, &cx);
            }
            let Ok(p) = c.to_project() else { continue };
            let d = McDoc::of(&p, c.sys_own());
            let sts: Vec<Option<&str>> = std::iter::once(None)
                .chain(states.iter().map(|s| Some(s.as_str())))
                .collect();
            for (l, id) in c.ids_all() {
                let Some(e) = c.get(&l) else { continue };
                for st in &sts {
                    let at = format!("{f} {id} {st:?}");
                    assert_eq!(McRead::on(&c, &id, *st), d.on(&id, *st), "on {at}");
                    if e.kind() != ElemKind::Splitter {
                        assert_eq!(McRead::air(&c, &id, *st), d.air(&id, *st), "air {at}");
                    }
                    assert_eq!(
                        McRead::config(&c, &id, *st),
                        d.config(&id, *st),
                        "config {at}"
                    );
                    for k in 0..5 {
                        if let Some(x) = McRead::place(&c, &id, *st, k) {
                            assert_eq!(Some(x), d.place(&id, *st, k), "place {k} {at}");
                        }
                    }
                    for g in 0..e.zgroups().len() {
                        assert_eq!(
                            McRead::zshift(&c, &id, g, *st),
                            d.zshift(&id, g, *st),
                            "zshift {g} {at}"
                        );
                    }
                    vals += 1;
                }
            }
            for st in &sts {
                let at = format!("{f} {st:?}");
                assert_eq!(McRead::snap(&c, *st), d.snap(*st), "snap {at}");
                assert_eq!(McRead::stop(&c, *st), d.stop(*st), "stop {at}");
                stops += McRead::stop(&c, *st).is_some() as usize;
                assert_eq!(McRead::path(&c, *st), d.path(*st), "path {at}");
                for g in c.groups() {
                    let x = McRead::group_shift(&c, &g.name, *st);
                    assert_eq!(x, d.group_shift(&g.name, *st), "group {} {at}", g.name);
                }
            }
            for it in items(&c, true, &[]) {
                if let Item::Face(fc) = &it {
                    for n in &states {
                        let at = format!("{f} {fc:?} {n}");
                        let x = McRead::face(&c, &fc.id, n, fc.surf, &fc.field);
                        assert_eq!(x, d.face(&fc.id, n, fc.surf, &fc.field), "face {at}");
                        faces += x.is_some() as usize;
                    }
                }
                for n in &states {
                    let at = format!("{f} {it:?} {n}");
                    assert_eq!(McRead::own(&c, &it, n), d.own(&it, n), "own {at}");
                }
            }
            files += 1;
        }
        assert!(
            files >= 25 && vals >= 230 && faces >= 5 && stops >= 20,
            "{files} {vals} {faces} {stops}"
        );
    }
}
