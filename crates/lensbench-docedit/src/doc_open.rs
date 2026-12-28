//! 開くプロジェクトの文書の形: ファイルのプロジェクトの JSON を、GUI が編集する文書（[`Project`]）にする。組合せを
//! 通さずに、組合せが開くときにしていたこと（前の絞り・要素の id・状態の値の書き方）を文書の上でする。組合せで
//! 書けなかった形（合流・分岐した BS の後のブロックなど）は前と同じく誤り
//!
//! 照合は GUI の `opened_doc_matches_the_combination_path`（例題と照合の .zmx の全部）

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use lensbench_project::{Block, Project};
use serde_json::{json, Value};

use crate::elem::ElemKind;
use crate::i18n::{each, n_, tr};

type R<T> = Result<T, String>;

/// 前の絞りのブロックの半径の既定 [mm]（[`crate::elem::STOP_SEMI`]）
const STOP_SEMI: f64 = crate::elem::STOP_SEMI;

/// プロジェクトの JSON v（`gui` は見ない）の文書。相対パスは base から絶対に。読めない・組合せで書けなかった形なら誤り
pub fn open(v: &Value, base: &Path) -> R<Project> {
    let v = prepare(v, base);
    let mut p = Project::from_json(&v.to_string()).map_err(|e| e.to_string())?;
    // 開いた文書の群は必ず id を持つ（文書の操作が id で指す）
    lensbench_project::name_groups(&mut p.blocks);
    // パネルの設定（`design`）は文書でなく GUI のパネルが持つ（空気をまとめるとき、その変数が指す空気かは見る）。
    // 形式の印と版は書くときいつも付ける
    let design = serde_json::to_value(std::mem::take(&mut p.design)).map_err(|e| e.to_string())?;
    p.format = Some(lensbench_project::PROJECT_FORMAT.into());
    p.format_version = Some(lensbench_project::PROJECT_FORMAT_VERSION);
    lead(&mut p, &design)?;
    fill_air(&mut p.blocks);
    check_list(top_elems(&p), false)?;
    check_states(&p)?;
    name_elems(&mut p);
    norm_surfaces(&mut p);
    norm_states(&mut p);
    Ok(p)
}

/// 基本の面の上書きを外した状態のあるプロジェクト v に、外した項目の中身の値を書き足す（[`lensbench_project::spell_out`]。
/// 系は変わらない）。カタログの品・.zmx の値は、ガラスとレンズのカタログのフォルダから読む
pub fn spell_out(v: &mut Value, base: &Path, glass_dirs: &[PathBuf], lens_catalogs: &[PathBuf]) {
    if v["states"].as_array().is_none_or(Vec::is_empty) {
        return;
    }
    let Ok(p) = Project::from_json(&v.to_string()) else {
        return;
    };
    // カタログを読むのは要るときだけ
    if !lensbench_project::spell_out::drops_edits(&p) {
        return;
    }
    let Ok(look) = lensbench_project::Registered::load(lens_catalogs) else {
        return;
    };
    let env = lensbench_project::Env::in_dir(base, glass_dirs, Some(&look));
    let Some(q) = lensbench_project::spell_out::spell_out(&p, &env) else {
        return;
    };
    for (s, st) in v["states"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .zip(&q.states)
    {
        for (id, set) in &st.set {
            if let Some(x) = set.get("surface_edits") {
                s["set"][id]["surface_edits"] = x.clone();
            }
        }
    }
}

/// 空の文書の名前（保存する名前は、文書を作ったときの言語）
const NEW_NAME: &str = n_("Catalog lens system");

/// `p` が新しい文書（[`empty`]）のままか。名前は、作ったときの言語によらない
pub fn is_new(p: &Project) -> bool {
    let mut q = empty();
    if p.blocks.len() != q.blocks.len() {
        return false;
    }
    if each(NEW_NAME).contains(&p.name.as_str()) {
        q.name.clone_from(&p.name);
    }
    q == *p
}

/// 空の文書（要素の無い文書。前の絞りと空気だけ、波長は F・d・C、視野は 0・1・2°）
pub fn empty() -> Project {
    let v = json!({
        "format": lensbench_project::PROJECT_FORMAT,
        "format_version": lensbench_project::PROJECT_FORMAT_VERSION,
        "name": tr(NEW_NAME),
        "glass_catalogs": ["SCHOTT"],
        "wavelengths": [{ "um": 0.4861327 }, { "um": 0.5875618 }, { "um": 0.6562725 }],
        "primary": 2,
        "aperture": { "type": "epd", "value": 5.0 },
        "fields": { "type": "angle", "points": [[0.0, 0.0], [0.0, 1.0], [0.0, 2.0]] },
        "blocks": [{ "type": "stop", "semi": 2.5 }, { "type": "air", "t": 2.0 }],
    });
    serde_json::from_value(v).expect("the empty document reads")
}

/// 読む前の JSON: `gui` を外し、相対パスを base から絶対に、状態で同じ外し方の `off` をブロックへ
fn prepare(v: &Value, base: &Path) -> Value {
    let mut v = v.clone();
    if let Some(o) = v.as_object_mut() {
        o.remove("gui");
    }
    lensbench_project::doc_ops::absolutize(&mut v, base);
    crate::doc_from::move_state_off(&mut v);
    v
}

/// 前の絞り: 絞り（絞りのブロック・絞りにした面）が無ければ、前の絞り（半径の既定、EPD なら入射瞳径の半分）と空気 0 を
/// 最初の要素の頂点に置く（展開が絞りの無い系で仮の絞りにする最初の面と同じ所）。先頭の id の無い空気は、物体が有限の
/// 距離なら物体距離（状態の物体距離も）に足して外す（展開は先頭の空気を物体の面の厚さに足すので同じ系。無限遠なら効かない）。媒質のある先頭の
/// 空気は外さず、その後に絞りを置く。その前に、最初の要素の前に続く空気を 1 つにまとめる（[`join_head_airs`]）
fn lead(p: &mut Project, design: &Value) -> R<()> {
    join_head_airs(p, design)?;
    if has_stop(&p.blocks) {
        return Ok(());
    }
    let epd = p.aperture.kind == crate::sysset::ApertureKind::Epd;
    let mut at = 0;
    if let Some(Block::Air { id, t, medium }) = p.blocks.first() {
        if id.is_empty() && medium.is_none() {
            let t = *t;
            if let Some(d) = &mut p.object_distance {
                *d += t;
            }
            // 状態の物体距離も同じに
            for st in &mut p.states {
                if let Some(d) = st.system.get_mut("object_distance") {
                    if let Some(x) = d.as_f64() {
                        *d = json!(x + t);
                    }
                }
            }
            p.blocks.remove(0);
        } else {
            at = 1;
        }
    }
    let semi = if epd {
        p.aperture.value / 2.0
    } else {
        STOP_SEMI
    };
    let stop = json!({ "type": "stop", "semi": semi });
    let air = json!({ "type": "air", "t": 0.0 });
    p.blocks
        .insert(at, serde_json::from_value(stop).expect("stop"));
    p.blocks
        .insert(at + 1, serde_json::from_value(air).expect("air"));
    Ok(())
}

/// 最初の要素の前（頭の id の無い絞りがあればその後）に続く空気を 1 つにまとめる（行は最初の要素の前に空気を 1 つ
/// だけ持つ）。まとめるのは媒質の同じ空気で、id を持つのは 1 つまで。id のある空気はブロックの外（状態・視野の条件・
/// 光束・設計の変数など）から指されていないものだけ（指されなければ厚さを足しても同じ系。まとめた空気がその id を持つ）。
/// まとめられない並びはそのまま（文書は変えない）。ただし絞りが無いとき頭の並びは誤り（前の絞りを置くとき先頭の空気を
/// 外すので）
fn join_head_airs(p: &mut Project, design: &Value) -> R<()> {
    let bs = &p.blocks;
    let s = usize::from(matches!(bs.first(), Some(Block::Stop { id, .. }) if id.is_empty()));
    let n = bs[s.min(bs.len())..]
        .iter()
        .take_while(|b| matches!(b, Block::Air { .. }))
        .count();
    if n < 2 {
        return Ok(());
    }
    let mut sum = 0.0;
    let mut named = Vec::new();
    let mut media = Vec::new();
    for (k, b) in bs[s..s + n].iter().enumerate() {
        if let Block::Air { id, t, medium } = b {
            sum += t;
            media.push(medium.clone());
            if !id.is_empty() {
                named.push((k, id.clone()));
            }
        }
    }
    let keep = match &named[..] {
        _ if media.iter().any(|m| *m != media[0]) => None,
        [] => Some(0),
        [(k, id)] if !named_outside(p, design, id) => Some(*k),
        _ => None,
    };
    let Some(keep) = keep else {
        return if s == 1 || has_stop(&p.blocks) {
            Ok(())
        } else {
            Err(
                "airs that can't be joined (ids or different media) follow each other before \
                 the first element (join them into one block or put a stop before them)"
                    .into(),
            )
        };
    };
    let mut air = p.blocks.drain(s..s + n).nth(keep).expect("an air");
    if let Block::Air { t, .. } = &mut air {
        *t = sum;
    }
    p.blocks.insert(s, air);
    Ok(())
}

/// id がブロックの並びの外（状態・視野の条件・光束・機構部品など、設計の設定 design の変数の名前 `id.t`）から
/// 指されているか
fn named_outside(p: &Project, design: &Value, id: &str) -> bool {
    let mut v = serde_json::to_value(p).expect("a project");
    v["blocks"] = Value::Null;
    v.to_string().contains(&Value::from(id).to_string())
        || lensbench_project::var_refs::names_block(design, id)
}

/// 絞り（絞りのブロックか絞りにした面）の要素が並び bs（群の中・BS の口の先も。ブロックのまま持つ群の中は見ない）に
/// あるか
fn has_stop(bs: &[Block]) -> bool {
    bs.iter().any(|b| {
        matches!(b, Block::Stop { .. })
            || b.faces().is_some_and(|f| f.stop.is_some())
            || (!matches!(b, Block::Group { .. }) || group_holds(b))
                && sub_lists(b).into_iter().any(has_stop)
    })
}

/// ブロック b の中の並び（群の中、BS の口 B・C・D の先）
fn sub_lists(b: &Block) -> Vec<&[Block]> {
    match b {
        Block::Group { blocks, .. } => vec![&blocks[..]],
        Block::Splitter { spec, .. } => vec![&spec.ports.b, &spec.ports.c, &spec.ports.d],
        _ => Vec::new(),
    }
}

/// 最上位の要素の並び（前の絞りとその空気・先頭の空気・最後の検出器を除く）
fn top_elems(p: &Project) -> &[Block] {
    let mut bs = &p.blocks[..];
    if lead_at_head(p) {
        bs = &bs[2..];
    }
    if let Some((Block::Air { id, .. }, tail)) = bs.split_first() {
        if id.is_empty() {
            bs = tail;
        }
    }
    match bs.split_last() {
        Some((Block::Detector(_), head)) => head,
        _ => bs,
    }
}

/// 要素の並び bs（branch は BS の口の先）で組合せが書けなかった形: 分岐した BS・合流の後のブロック、口の先の往路を
/// 戻る鏡の後のブロック。分岐した BS の口の先も見る（群の中は群をブロックのまま持つので見ない）
fn check_list(bs: &[Block], branch: bool) -> R<()> {
    let n = bs.len();
    for (k, b) in bs.iter().enumerate() {
        let branched = matches!(b, Block::Splitter { spec, .. } if !spec.ports.is_empty());
        let join = matches!(b, Block::Join { .. });
        let back = branch && matches!(b, Block::Mirror { back: true, .. });
        if (branched || join || back) && k + 1 != n {
            return Err(if back {
                format!(
                    "mirror {} goes back in a BS branch, so it must be the last block of the branch",
                    b.id()
                )
            } else if join {
                "blocks after a join".to_string()
            } else {
                "blocks after a branched splitter".to_string()
            });
        }
        if let Block::Splitter { spec, .. } = b {
            for a in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                let lead = a
                    .iter()
                    .take_while(|x| matches!(x, Block::Air { .. }))
                    .count();
                check_list(&a[lead..], true)?;
            }
        }
    }
    Ok(())
}

/// 状態の面の上書きが、基本の上書きを外していないか（[`spell_out`] が中身の値を書けなかった項目だけが残る）。外した項目の値は玉の中身（カタログ・.zmx なら展開しないと分からない）の
/// 値になるが、状態の表は「状態の並びに無い項目は基本の値」と読む（値を戻す操作・基本の変更の写しも同じ）ので、違う値を
/// 見せてしまう
fn check_states(p: &Project) -> R<()> {
    use crate::block_read::BlockRead;
    for st in &p.states {
        for (id, set) in &st.set {
            let Some(x) = set.get("surface_edits") else {
                continue;
            };
            let Some(b) = find(&p.blocks, id) else {
                continue;
            };
            let mut named = Vec::new();
            for e in x.as_array().ok_or("state surface_edits")? {
                for (surface, field, _) in crate::face_items::edit_items(e)? {
                    named.push((surface, field));
                }
            }
            // 状態の媒質は、基本のモデルガラスの数の上書きも替える
            let has = |e: &crate::elem::SurfEdit| {
                named.contains(&(e.surface, e.field.clone()))
                    || crate::elem::MODEL_NUMS.contains(&e.field.as_str())
                        && named.contains(&(e.surface, "material".to_string()))
            };
            let left = b.edits().into_iter().find(|e| !has(e));
            if let Some(e) = left {
                let (coordbrk, set) = crate::face_items::edit_set(&e)?;
                let key = set.keys().next().map_or(e.field.as_str(), String::as_str);
                let (state, i) = (&st.name, e.surface);
                // 座標ブレークの番号は、座標ブレークだけを数えたもの（面の番号とは別）
                return Err(if coordbrk {
                    format!("state {state}: surface_edits of block {id} leaves out {key} of coordinate_break {i}, which the base changes. The GUI can't show such a state (write the value this state should use, e.g. the block's own value without surface_edits)")
                } else {
                    format!("state {state}: surface_edits of block {id} leaves out {key} of surface {i}, which the base changes. The GUI can't show such a state (write the value this state should use, e.g. the block's own value without surface_edits)")
                });
            }
        }
    }
    Ok(())
}

/// id のブロック（群の中・BS の口の先も）
fn find<'a>(bs: &'a [Block], id: &str) -> Option<&'a Block> {
    bs.iter().find_map(|b| {
        if b.id() == id {
            Some(b)
        } else {
            sub_lists(b).into_iter().find_map(|l| find(l, id))
        }
    })
}

/// 要素のブロックの id: 持つ id は先に取り（重なれば前の要素だけ）、無い要素はカタログの玉なら型番（重なれば `#k`）、
/// ほかは種類の頭と番号（組合せの `ids_all` と同じ決め方）。前の絞り・空気・最後の検出器は要素でない
fn name_elems(p: &mut Project) {
    let ats = elem_ats(p);
    let mut taken = BTreeSet::new();
    let fixed: Vec<bool> = ats
        .iter()
        .map(|at| {
            let id = get(&mut p.blocks, at)
                .map(|b| b.id().to_string())
                .unwrap_or_default();
            !id.is_empty() && taken.insert(id)
        })
        .collect();
    for (at, fixed) in ats.iter().zip(fixed) {
        if fixed {
            continue;
        }
        let Some(b) = get(&mut p.blocks, at) else {
            continue;
        };
        let (base, numbered) = id_base(b);
        let at_k = |k: usize| match (numbered, k) {
            (true, _) => format!("{base}{k}"),
            (false, 1) => base.clone(),
            (false, _) => format!("{base}#{k}"),
        };
        let id = (1..).map(at_k).find(|id| !taken.contains(id)).expect("id");
        taken.insert(id.clone());
        *b.id_mut() = id;
    }
}

/// 要素の場所（並びの選び＝0 は群の中か最上位、1〜3 は BS の口 B・C・D の先、と番号の列）
type At = Vec<(usize, usize)>;

/// 並び bs（top は最上位、頭の skip 個は前の絞り）の要素の場所を out に（場所の頭は at）
fn elems(bs: &[Block], top: bool, skip: usize, at: &At, out: &mut Vec<At>) {
    let n = bs.len();
    for (k, b) in bs.iter().enumerate().skip(skip) {
        if matches!(b, Block::Air { .. }) || (top && k + 1 == n && matches!(b, Block::Detector(_)))
        {
            continue;
        }
        let mut here = at.clone();
        here.push((0, k));
        match b {
            Block::Group { blocks, .. } if group_holds(b) => elems(blocks, false, 0, &here, out),
            Block::Splitter { spec, .. } if !spec.ports.is_empty() => {
                out.push(here.clone());
                for (j, l) in [&spec.ports.b, &spec.ports.c, &spec.ports.d]
                    .into_iter()
                    .enumerate()
                {
                    let mut sub = here.clone();
                    sub.push((j + 1, usize::MAX));
                    elems(l, false, 0, &sub, out);
                }
            }
            _ => out.push(here),
        }
    }
}

/// 場所 at のブロック
fn get<'a>(bs: &'a mut [Block], at: &[(usize, usize)]) -> Option<&'a mut Block> {
    let ((_, k), rest) = at.split_first()?;
    let b = bs.get_mut(*k)?;
    let Some(((sel, _), rest2)) = rest.split_first() else {
        return Some(b);
    };
    let list = match (b, sel) {
        (Block::Group { blocks, .. }, 0) => blocks,
        (Block::Splitter { spec, .. }, 1) => &mut spec.ports.b,
        (Block::Splitter { spec, .. }, 2) => &mut spec.ports.c,
        (Block::Splitter { spec, .. }, 3) => &mut spec.ports.d,
        _ => return None,
    };
    // 口の先の印（番号 MAX）は選びだけ。群の中は次の項目がそのまま中の番号
    if *sel == 0 {
        get(list, rest)
    } else {
        get(list, rest2)
    }
}

/// 文書 p の要素の場所（文書の順。前の絞り・空気・最後の検出器と、群の欄で持つ群のブロックを除く）
fn elem_ats(p: &Project) -> Vec<At> {
    let mut ats = Vec::new();
    let skip = if lead_at_head(p) { 2 } else { 0 };
    elems(&p.blocks, true, skip, &Vec::new(), &mut ats);
    ats
}

/// 面の並びの要素（開口でない `surfaces`）の面は、組合せの欄の行で書き戻した形（既定の値を書かない）
fn norm_surfaces(p: &mut Project) {
    for at in elem_ats(p) {
        let Some(b) = get(&mut p.blocks, &at) else {
            continue;
        };
        if crate::row_view::kind(b) != ElemKind::Surfaces {
            continue;
        }
        if let Block::Surfaces { surfaces, .. } = b {
            if let Some(ss) = crate::elem::surf_list::rows_written(surfaces) {
                *surfaces = ss;
            }
        }
    }
}

/// 文書 p の頭が前の絞り（id の無い絞りと空気で、後に空気が続かない。EPD なら径が入射瞳径と同じ）
fn lead_at_head(p: &Project) -> bool {
    let epd = p.aperture.kind == crate::sysset::ApertureKind::Epd;
    matches!(&p.blocks[..], [Block::Stop { id, semi, .. }, Block::Air { id: aid, .. }, tail @ ..]
        if id.is_empty() && aid.is_empty() && !matches!(tail.first(), Some(Block::Air { .. }))
            && (!epd || p.aperture.value == 2.0 * semi))
}

/// 間に空気の無い要素の間（最上位と群の中）に空気 0 を置く（組合せは要素ごとに後の空気を持つ）
fn fill_air(bs: &mut Vec<Block>) {
    let solid = |b: &Block| !matches!(b, Block::Air { .. });
    let mut k = 1;
    while k < bs.len() {
        if solid(&bs[k - 1]) && solid(&bs[k]) {
            let air = serde_json::from_value(json!({ "type": "air", "t": 0.0 })).expect("air");
            bs.insert(k, air);
        }
        k += 1;
    }
    for b in bs.iter_mut() {
        if let Block::Group { blocks, .. } = b {
            fill_air(blocks);
        }
    }
}

/// 組合せが群として持つ群（群の面の上書き・操作・絞りが無く、中に要素がある）。持てない群はブロックのまま 1 つの要素
fn group_holds(b: &Block) -> bool {
    match b {
        Block::Group { faces, blocks, .. } => {
            *faces == Default::default()
                && !matches!(blocks.first(), Some(Block::Air { .. }))
                && blocks.iter().any(|x| !matches!(x, Block::Air { .. }))
        }
        _ => false,
    }
}

/// 要素の id の頭（カタログの玉は型番）
fn id_base(b: &Block) -> (String, bool) {
    let kind = crate::row_view::kind(b);
    if kind == ElemKind::Catalog {
        let part = match b {
            Block::Lens {
                source: lensbench_project::LensSource::Catalog { part, .. },
                ..
            } => part.clone(),
            Block::Import {
                source: lensbench_project::ImportSource::Catalog(r),
                ..
            } => r.part.clone(),
            _ => b.user_item().map(|u| u.item.clone()).unwrap_or_default(),
        };
        if !part.is_empty() {
            return (part, false);
        }
    }
    (kind.prefix().to_string(), true)
}

/// 状態の値の数の書き方（組合せが書き直していた項目: 群の移動・空気の間隔・偏心・傾き・折り曲げは小数）
/// 状態の系の値は、波長・開口などの項目の数を小数に、基本と同じ経路を外す
fn norm_states(p: &mut Project) {
    fn float(v: &mut Value) {
        match v {
            Value::Number(n) => {
                if let Some(x) = n.as_f64().and_then(serde_json::Number::from_f64) {
                    *n = x;
                }
            }
            Value::Array(a) => a.iter_mut().for_each(float),
            _ => {}
        }
    }
    let path = p.path.clone();
    for st in &mut p.states {
        for set in st.set.values_mut() {
            for (k, x) in set.iter_mut() {
                if matches!(k.as_str(), "shift" | "t" | "decenter" | "tilt" | "fold") {
                    float(x);
                }
            }
        }
        // 主波長は番号なので小数にしない（型で読めなくなる）
        for k in (crate::elem::state_sys::SNAP_KEYS.into_iter()).filter(|k| *k != "primary") {
            if let Some(Value::Number(_)) = st.system.get(k) {
                float(st.system.get_mut(k).expect("項目"));
            }
        }
        let base = path.as_deref().unwrap_or_default();
        if st.system.get("path").and_then(Value::as_str) == Some(base) {
            st.system.remove("path");
        }
    }
}

/// 組合せの欄で書けない要素（ブロックのまま持つ要素）が最上位・群の中にあるか: 群の欄で書けない群、合流・通り抜け・
/// 途中の検出器、面が 2 つより少ないか欄に無い面（座標ブレークのほかの働きの面）を持つ玉
pub fn has_raw(p: &Project) -> bool {
    fn raw(bs: &[Block]) -> bool {
        bs.iter().any(|b| match b {
            Block::Air { .. } => false,
            Block::Group { blocks, .. } => !group_holds(b) || raw(blocks),
            Block::Lens {
                source: lensbench_project::LensSource::Surfaces { surfaces },
                ..
            } => {
                surfaces.len() < 2
                    || surfaces.iter().any(|s| {
                        let v = serde_json::to_value(s).unwrap_or_default();
                        !matches!(
                            crate::doc_from::row(&v).kind,
                            crate::elem::SurfKind::Standard | crate::elem::SurfKind::Coordbrk
                        )
                    })
            }
            b => crate::row_view::kind(b) == ElemKind::Raw,
        })
    }
    raw(top_elems(p))
}
