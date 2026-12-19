//! 合流（[`Block::Join`]）の先の BS の置き方を、経路をたどって集める（展開の [`Mode::Collect`]）

use super::*;

/// BS の置き方（[`splitter_places`]）を cache に覚えて使い回す（合流のある系は展開のたびに置き方が要るので、
/// 経路を全部展開する呼び手（[`paths`]・場面の展開）では経路の数の 2 乗の展開になっていた）。覚える鍵は
/// プロジェクトの中身・環境（基準のフォルダ・ガラスのフォルダ）・外側の展開。集める間に読んだファイルの更新の印が
/// 変わっていれば集め直す。cache が無ければ毎回集める。当てた光束の `turn`（ファイルに書かない）・経路は外して集める
pub(crate) fn splitter_places_cached(
    p: &crate::Project,
    env: &crate::Env,
    cache: Option<&crate::SourceCache>,
    within: &[crate::Loading],
) -> lensbench_core::Result<Arc<std::collections::HashMap<String, SplitInfo>>> {
    // BS の置き方はブロックの木で決まる（光束の `turn` で戻る経路では BS を通らないことがある）ので、turn を外して
    // 集める。経路は集めるときに 1 本ずつ渡すので、プロジェクトの経路も外す（光束ごとの展開で置き方を使い回せる）
    let plain;
    let p = if !p.turn.is_empty() || p.path.is_some() {
        plain = crate::Project {
            turn: Vec::new(),
            path: None,
            ..p.clone()
        };
        &plain
    } else {
        p
    };
    let Some(c) = cache else {
        return Ok(Arc::new(splitter_places(p, env, None, within, false)?));
    };
    let key = places_key(p, env, within);
    if let Some(got) = c.places_get(&key) {
        return Ok(got);
    }
    let (got, read) =
        lensbench_core::vfs::recording_stamps(|| splitter_places(p, env, Some(c), within, false));
    let got = Arc::new(got?);
    c.places_put(key, read, got.clone());
    Ok(got)
}

/// [`splitter_places_cached`] の鍵
fn places_key(p: &crate::Project, env: &crate::Env, within: &[crate::Loading]) -> String {
    let mut k = serde_json::to_string(p).unwrap_or_default();
    k.push_str(&format!("\n{:?}\n{:?}\n", env.base, env.glass_dirs));
    for l in within {
        k.push_str(&format!("{l}\n"));
    }
    k
}

/// 合流（[`Block::Join`]）の先の BS の置き方: 合流で経路を終えて経路を全部たどり、BS ごとに最初に置いた置き方を集める。
/// 合流の先の BS（木の中の合流の `splitter`）が全部集まれば、残りの経路はたどらない（深さ優先の順は同じなので、
/// 集まる置き方は全部たどったときと同じ。合流の先でない BS の置き方は使わない）。all なら全部の経路をたどる
pub(crate) fn splitter_places(
    p: &crate::Project,
    env: &crate::Env,
    cache: Option<&crate::SourceCache>,
    within: &[crate::Loading],
    all: bool,
) -> lensbench_core::Result<std::collections::HashMap<String, SplitInfo>> {
    let mut want = Vec::new();
    if !all {
        let mut t = Targets {
            nodes: crate::expand::node_paths(&p.blocks),
            ..Default::default()
        };
        // 品の中の合流の先が引けなければ（品が無い・循環。その誤りは展開で出る）、全部の経路をたどる
        if join_targets(&p.blocks, env, &env.base, "", &mut t) {
            want = t.keys;
        }
        if let Some(item) = t.twice {
            return Err(format!(
                "item {item}: an item with a join can be placed only once in another item"
            )
            .into());
        }
    }
    let col = Rc::new(std::cell::RefCell::new(std::collections::HashMap::new()));
    let mut todo = vec![String::new()];
    let mut n = 0;
    while let Some(q) = todo.pop() {
        n += 1;
        if n > 1024 {
            return Err("more than 1024 paths".into());
        }
        let mode = Mode::Collect(col.clone());
        if let Ok(crate::expand::Walk::Need) =
            expand_mode(p, env, Some(&q), true, cache, within, mode)
        {
            todo.push(format!("{q}R"));
            todo.push(format!("{q}T"));
        }
        if !want.is_empty() && want.iter().all(|w| col.borrow().contains_key(w)) {
            break;
        }
    }
    let out = col.borrow().clone();
    Ok(out)
}

/// [`splitter_places`] で集めた BS の鍵（並べたもの）。試験で、合流の先がそろったら打ち切ることを確かめる
#[doc(hidden)]
pub fn splitter_place_keys(
    p: &crate::Project,
    env: &crate::Env,
    all: bool,
) -> lensbench_core::Result<Vec<String>> {
    let mut k: Vec<String> = splitter_places(p, env, None, &[], all)?
        .into_keys()
        .collect();
    k.sort();
    Ok(k)
}

/// プロジェクトの木の BS ごとの大域の置き方（[`At`]、BS の id → 置き方）。BS を大域に置く（`at`）ときに、今の
/// 置き方から始めるため（この値を `at` に書き、BS の偏心・傾きを外すと、BS は同じ所に置かれる）。どの経路でも
/// 通らない BS は無い
pub fn splitter_frames(
    p: &crate::Project,
    env: &crate::Env,
    cache: Option<&crate::SourceCache>,
) -> lensbench_core::Result<std::collections::BTreeMap<String, At>> {
    let got = splitter_places(p, env, cache, &[], true)?;
    Ok(got
        .into_iter()
        .map(|(k, v)| {
            let tilt =
                lensbench_core::math::xyz_angles(&v.s.1)
                    .map(|a| if a.abs() < 1e-12 { 0.0 } else { a });
            (k, At { o: v.s.0, tilt })
        })
        .collect())
}

/// ブロックの木の合流の先の BS の鍵（[`join_targets`] が集める）
#[derive(Default)]
pub(super) struct Targets {
    /// 合流の先の BS の鍵（展開の `split_key` と同じ綴り。並びの中の順、重なりなし）
    pub(super) keys: Vec<String>,
    /// たどっている品
    open: Vec<crate::Loading>,
    /// 合流を持つ品の鍵の前置き（置いた所ごと）
    joined: Vec<String>,
    /// 合流を持つ品を、品の中の同じ所の 2 か所以上に置いた（品の名前）
    pub(super) twice: Option<String>,
    /// 木のブロック（アドレス）ごとの位置（品を置いた所。品の中のブロックは無い）
    nodes: std::collections::HashMap<usize, crate::expand::NodePath>,
}

/// ブロックの木の合流の先の BS の鍵を t に集める。取り込んだ品（ユーザーカタログ・登録カタログの項目）の中の合流も、
/// 品のファイルと項目の名前を前に付けて集める（品の中の合流の先は同じ品の中の BS）。base は相対パスの基準、pre は
/// 外側の品の鍵の前置き。品が引けない・循環するなら false（取り込んだプロジェクトのファイルは自分の展開で置き方を
/// 集めるので見ない）
pub(super) fn join_targets(
    blocks: &[Block],
    env: &crate::Env,
    base: &std::path::Path,
    pre: &str,
    t: &mut Targets,
) -> bool {
    for b in blocks {
        let ok = match b {
            Block::Join { splitter, .. } => {
                let k = format!("{pre}{splitter}");
                if !t.keys.contains(&k) {
                    t.keys.push(k);
                }
                true
            }
            Block::Group { blocks, .. } => join_targets(blocks, env, base, pre, t),
            Block::Splitter { spec, .. } => [&spec.ports.b, &spec.ports.c, &spec.ports.d]
                .into_iter()
                .all(|l| join_targets(l, env, base, pre, t)),
            Block::Import { set, .. } => match b.item_source() {
                Some(src) => item_join_targets(b, &src, set, env, base, pre, t),
                None => true,
            },
            _ => true,
        };
        if !ok {
            return false;
        }
    }
    true
}

/// [`join_targets`] の、ブロック b が取り込む品 src の中（品の `set` を当てたブロック）。BS の鍵は品を置いた所
/// （木の道）で分けるが、品の中の品は置いた所を分けないので、合流を持つ品を品の中の 2 か所に置くと、片方の合流が
/// もう片方の BS の置き方を使ってしまう。それは t.twice に書く
fn item_join_targets(
    b: &Block,
    src: &crate::PartSource,
    set: &std::collections::BTreeMap<String, serde_json::Map<String, serde_json::Value>>,
    env: &crate::Env,
    base: &std::path::Path,
    pre: &str,
    t: &mut Targets,
) -> bool {
    let Ok(Some((path, item, it))) = crate::part_source::user_item(base, env, src) else {
        return false;
    };
    let mut blocks = it.blocks().to_vec();
    if crate::state_picks::set_blocks(&mut blocks, set).is_err() {
        return false;
    }
    let key = crate::Loading {
        file: lensbench_core::vfs::canonicalize(&path).unwrap_or_else(|_| path.clone()),
        item: Some(item.clone()),
    };
    let at = t
        .nodes
        .get(&(b as *const Block as usize))
        .map(|n| format!("{n:?}"))
        .unwrap_or_default();
    let pre = format!("{pre}{}", item_key(&key, &item, &at));
    if t.open.contains(&key) {
        return false;
    }
    let dir = path
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_default();
    t.open.push(key);
    let mut inner = Targets {
        open: std::mem::take(&mut t.open),
        ..Default::default()
    };
    let ok = join_targets(&blocks, env, &dir, &pre, &mut inner);
    t.open = inner.open;
    t.open.pop();
    if !inner.keys.is_empty() {
        if t.joined.contains(&pre) {
            t.twice.get_or_insert(item);
        }
        t.joined.push(pre);
    }
    for k in inner.keys {
        if !t.keys.contains(&k) {
            t.keys.push(k);
        }
    }
    t.joined.extend(inner.joined);
    if t.twice.is_none() {
        t.twice = inner.twice;
    }
    ok
}
