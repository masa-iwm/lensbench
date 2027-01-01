//! 位置ごとに分かれた複数のファイル（ズームの位置ごとの .zmx など）を、1 つの文書の状態にまとめる。基本の文書の要素と
//! 並びの順に突き合わせ、違う値だけを状態の値（`set`・`system`）にする。要素の数・種類・面の数が違うなど、状態で
//! 持てない違いは、どこが違うかを出して断る。まとめた後の状態ごとの系が、元のファイルの系と同じことを確かめてから返す

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use lensbench_project::doc_ops::{self, changed_fields, DocOp};
use lensbench_project::open::{OpenSpec, Source};
use lensbench_project::surface_edit::{biconic_set, figure_set};
use lensbench_project::{Block, Project, State, BLOCK_LISTS};
use serde_json::{json, Map, Value};

use crate::doc::Doc;

type R<T> = Result<T, String>;

/// 状態にする文書 1 つ（ファイルを開いたもの。[`crate::doc::Doc::open_file`]）
pub struct Part<'a> {
    /// 元のファイル（状態の名前・誤りの文・相対パスの基準）
    pub file: &'a Path,
    pub project: &'a Project,
}

/// ガラス・レンズのカタログのフォルダ
#[derive(Clone, Copy, Default)]
pub struct Dirs<'a> {
    pub glass: &'a [PathBuf],
    pub lenses: &'a [PathBuf],
}

/// まとめた文書と、足した状態の名前（並びの順）
#[derive(Debug, Clone)]
pub struct Merged {
    pub project: Project,
    pub states: Vec<String>,
}

/// 状態の `system` にする系の値。ほかの項目（膜・マクロ・光束・光源・機構部品）は同じでなければ断る
const SYSTEM: [&str; 22] = [
    "wavelengths",
    "primary",
    "aperture",
    "apodization",
    "fields",
    "object_distance",
    "telecentric",
    "aiming",
    "aim_pupil",
    "afocal",
    "afocal_unit",
    "floating_clip",
    "mech_clip",
    "ropd",
    "input_pol",
    "glass_template",
    "vig_interp",
    "environment",
    "object",
    "image",
    "glrs",
    "path",
];

/// 比べない項目: 系の値を変えない物（1 つ目のものを残す）と、別に扱う物
const KEPT: [&str; 12] = [
    "format",
    "format_version",
    "name",
    "design",
    "gui",
    "parts",
    "fitted",
    "glass_stand_ins",
    "ranges",
    "motions",
    "states",
    "glass_catalogs",
];

/// ファイルを開く。パスは絶対に
fn read(files: &[PathBuf], dirs: Dirs) -> R<Vec<(PathBuf, Doc, Value)>> {
    let one = |f: &PathBuf| {
        let f = crate::doc_from::absolute(f);
        let (d, design) = Doc::open_file(&f, dirs.glass, dirs.lenses)?;
        Ok((f, d, design))
    };
    files.iter().map(one).collect()
}

fn parts(read: &[(PathBuf, Doc, Value)]) -> Vec<Part<'_>> {
    read.iter()
        .map(|(file, d, _)| Part {
            file,
            project: &d.project,
        })
        .collect()
}

/// ファイル `files` を読んで、1 つ目を基本に 1 つの文書にまとめる。文書（パスは絶対）、1 つ目の設計の設定（`design`）、
/// 状態の名前を返す
pub fn merge_files(files: &[PathBuf], dirs: Dirs) -> R<(Doc, Value, Vec<String>)> {
    let mut read = read(files, dirs)?;
    let m = match parts(&read).as_slice() {
        [base, rest @ ..] => merge(base, rest, dirs)?,
        [] => return Err("no files".into()),
    };
    let (_, mut d, design) = read.swap_remove(0);
    d.project = std::sync::Arc::new(m.project);
    Ok((d, design, m.states))
}

/// 名前の違う所が全部、数で始まる（`6.81mm`・`13.6mm`）ファイルを、数の順に並べる。選ぶ窓と落としたファイルは文字の順で
/// 来る（13.6 が 6.81 の前）。数で始まらない名前があれば変えない
pub fn sort_by_number(files: &mut Vec<PathBuf>) {
    let number = |s: &String| -> Option<f64> {
        let end = s.find(|c: char| !c.is_ascii_digit() && c != '.');
        s[..end.unwrap_or(s.len())].parse().ok()
    };
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    let numbers: Option<Vec<f64>> = state_names(&paths).iter().map(number).collect();
    let Some(numbers) = numbers else { return };
    let mut l: Vec<(f64, PathBuf)> = numbers.into_iter().zip(std::mem::take(files)).collect();
    l.sort_by(|a, b| a.0.total_cmp(&b.0));
    files.extend(l.into_iter().map(|x| x.1));
}

/// 開いている文書 `d`（ファイル `at`。まだファイルに無ければ、状態の名前に使う名前）に、ファイル `files` を状態として
/// 足す操作と、足した状態の名前
pub fn add_files(
    d: &Doc,
    at: &Path,
    files: &[PathBuf],
    dirs: Dirs,
) -> R<(Vec<DocOp>, Vec<String>)> {
    let read = read(files, dirs)?;
    let base = Part {
        file: at,
        project: &d.project,
    };
    let m = merge(&base, &parts(&read), dirs)?;
    Ok((doc_ops::diff(&d.project, &m.project)?, m.states))
}

/// 基本の文書 `base` に、`parts` を状態として足す。`base` に状態が無ければ、`base` 自身の状態（値は変えない）も先頭に
/// 足す。`parts` が状態を持てば、その状態ごとに 1 つ
pub fn merge(base: &Part, parts: &[Part], dirs: Dirs) -> R<Merged> {
    let mut p = base.project.clone();
    let mut taken: BTreeSet<String> = p
        .states
        .iter()
        .map(|s| s.name.clone())
        .chain(p.beams.iter().map(|b| b.name.clone()))
        .collect();
    let files: Vec<&Path> = std::iter::once(base.file)
        .chain(parts.iter().map(|x| x.file))
        .collect();
    let names = state_names(&files);
    let mut added = Vec::new();
    if p.states.is_empty() {
        let name = free_name(&mut taken, &names[0]);
        p.states.push(State {
            name: name.clone(),
            ..Default::default()
        });
        added.push(name);
    }
    // 状態ごとに: 足した名前、元の文書、元の文書の状態
    let mut made: Vec<(String, &Part, Option<String>)> = Vec::new();
    for (part, name) in parts.iter().zip(&names[1..]) {
        let own = part.project.state_names();
        if part.project.beams.iter().any(|b| b.state.is_some()) {
            return Err(format!(
                "{}: it has beams with their own states, which can't be merged",
                file_name(part.file)
            ));
        }
        let from: Vec<Option<String>> = match own.is_empty() {
            true => vec![None],
            false => own.iter().map(|n| Some(n.to_string())).collect(),
        };
        for st in from {
            let q = match &st {
                Some(n) => part.project.with_state(n).map_err(|e| e.to_string())?,
                None => part.project.clone(),
            };
            let want = match &st {
                Some(n) => format!("{name} {n}"),
                None => name.clone(),
            };
            let name = free_name(&mut taken, &want);
            add_state(&mut p, &q, &name, base.file, part.file)?;
            made.push((name.clone(), part, st));
            added.push(name);
        }
    }
    // まとめた文書は開き直せること（GUI で開けない状態を作らない）
    let v = serde_json::to_value(&p).map_err(|e| e.to_string())?;
    crate::doc_open::open(&v, folder(base.file))?;
    check(&p, base, &made, dirs)?;
    Ok(Merged {
        project: p,
        states: added,
    })
}

/// 基本 p に、q（状態は当てた後）との違いを持つ状態 name を足す。違いのある id の無い空気・前の絞りには id を付ける
fn add_state(p: &mut Project, q: &Project, name: &str, base: &Path, file: &Path) -> R<()> {
    // 理由は最初の 1 つと、ほかの数
    let refuse = |all: &[String]| {
        let (file, base, why) = (file_name(file), file_name(base), &all[0]);
        match all.len() - 1 {
            0 => format!("{file} can't be a state of {base}: {why}"),
            n => format!("{file} can't be a state of {base} ({n} more differences): {why}"),
        }
    };
    let mut why = Vec::new();
    let mut names = Vec::new();
    let (va, vb) = (to_value(p)?, to_value(q)?);
    shape(&va["blocks"], &vb["blocks"], &mut names, &mut why);
    if !why.is_empty() {
        return Err(refuse(&why));
    }
    let q = renamed(q, &names)?;
    let mut st = State {
        name: name.into(),
        ..Default::default()
    };
    st.system = system(p, &q, &mut why)?;
    let mut found = Vec::new();
    let (va, vb) = (to_value(p)?, to_value(&q)?);
    let full = lensbench_project::value_with_defaults(&q)?;
    let lists = (&va["blocks"], &vb["blocks"], &full["blocks"]);
    block_sets(lists, &mut Vec::new(), &mut found, &mut why);
    if !why.is_empty() {
        return Err(refuse(&why));
    }
    for (at, set) in found {
        st.set.insert(name_block(p, &at)?, set);
    }
    // ガラスのカタログは状態で変えられないので、無い名前を後ろに足す（基本のガラスの引き方は変わらない）
    for c in &q.glass_catalogs {
        if !p.glass_catalogs.contains(c) {
            p.glass_catalogs.push(c.clone());
        }
    }
    // 代わりのガラスの注意（`notices`）は、2 つ目以降のファイルの分も出す
    for g in &q.glass_stand_ins {
        if !p.glass_stand_ins.contains(g) {
            p.glass_stand_ins.push(g.clone());
        }
    }
    p.states.push(st);
    Ok(())
}

fn to_value(x: &impl serde::Serialize) -> R<Value> {
    serde_json::to_value(x).map_err(|e| e.to_string())
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn id(b: &Value) -> &str {
    b["id"].as_str().unwrap_or_default()
}

/// 誤りの文での要素の呼び方
fn label(b: &Value) -> String {
    match id(b) {
        // 種類の無いのは、インポートの中の群
        "" => format!("the {}", b["type"].as_str().unwrap_or("group")),
        id => id.to_string(),
    }
}

/// 要素の並び a・b が同じ形（数・種類・面の数）か。違いは why に、b の id を a の id に直す組を names に
fn shape(a: &Value, b: &Value, names: &mut Vec<(String, String)>, why: &mut Vec<String>) {
    let (a, b) = (list(a), list(b));
    let kinds = |v: &[Value]| -> Vec<String> {
        v.iter()
            .filter(|x| x["type"] != "air")
            .map(|x| x["type"].as_str().unwrap_or_default().to_string())
            .collect()
    };
    let (ka, kb) = (kinds(a), kinds(b));
    if ka.len() != kb.len() {
        why.push(format!("{} elements instead of {}", kb.len(), ka.len()));
        return;
    }
    if a.len() != b.len() {
        why.push("the spaces between the elements are written differently".into());
        return;
    }
    for (x, y) in a.iter().zip(b) {
        if x["type"] != y["type"] {
            let kind = |v: &Value| v["type"].as_str().unwrap_or_default().to_string();
            why.push(format!(
                "{} is {} instead of {}",
                label(x),
                kind(y),
                kind(x)
            ));
            continue;
        }
        let mut pair = |x: &Value, y: &Value| {
            if !id(x).is_empty() && !id(y).is_empty() && id(x) != id(y) {
                names.push((id(y).to_string(), id(x).to_string()));
            }
        };
        pair(x, y);
        // インポートの中の群
        let (gx, gy) = (list(&x["groups"]), list(&y["groups"]));
        gx.iter().zip(gy).for_each(|(g, h)| pair(g, h));
        if gx.len() != gy.len() {
            why.push(format!(
                "{} has {} groups instead of {}",
                label(x),
                gy.len(),
                gx.len()
            ));
        }
        if let (Some(s), Some(t)) = (rows(x), rows(y)) {
            let cb = |v: &[Value]| -> Vec<bool> { v.iter().map(is_break).collect() };
            if s.len() != t.len() {
                why.push(format!(
                    "{} has {} surfaces instead of {}",
                    label(x),
                    t.len(),
                    s.len()
                ));
            } else if cb(s) != cb(t) {
                why.push(format!(
                    "the coordinate breaks of {} are at different surfaces",
                    label(x)
                ));
            }
        }
        for k in BLOCK_LISTS {
            let of = |v: &Value| v.pointer(k).cloned().unwrap_or(json!([]));
            shape(&of(x), &of(y), names, why);
        }
    }
}

/// ブロックの面の行（自作の玉・面の並び・ミラー）
fn rows(b: &Value) -> Option<&[Value]> {
    if let Some(m) = b.get("surface").filter(|_| b["type"] == "mirror") {
        return Some(std::slice::from_ref(m));
    }
    b.pointer("/source/surfaces")
        .or_else(|| b.get("surfaces"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
}

fn is_break(row: &Value) -> bool {
    row.get("coordinate_break").is_some()
}

/// q の id を直したもの（参照も付いて来る）。入れ替わる id があるので、いったん別の名前にしてから。直す先の id を、組の
/// 無い（基本では id の無い）ブロックが使っていれば、そちらは別の名前のままにする
fn renamed(q: &Project, names: &[(String, String)]) -> R<Project> {
    let temp = |i: usize| format!("merge#{i}");
    let one = |block: String, to: String| DocOp::RenameBlock { block, to };
    let used = lensbench_project::refs::ids(&to_value(q)?);
    let in_way = (names.iter().map(|x| &x.1))
        .filter(|to| used.contains(*to) && !names.iter().any(|(from, _)| from == *to));
    let out = names.iter().enumerate();
    let ops: Vec<DocOp> = (names.iter().map(|x| &x.0).chain(in_way).enumerate())
        .map(|(i, from)| one(from.clone(), temp(i)))
        .chain(out.map(|(i, (_, to))| one(temp(i), to.clone())))
        .collect();
    doc_ops::apply(q, &ops)
}

/// 系の値の違い。状態で持てない項目が違えば why に
fn system(p: &Project, q: &Project, why: &mut Vec<String>) -> R<Map<String, Value>> {
    let bare = |x: &Project| {
        let mut x = x.clone();
        x.blocks.clear();
        x
    };
    let (p, q) = (bare(p), bare(q));
    let full = lensbench_project::value_with_defaults(&q)?;
    let mut out = Map::new();
    for (k, v) in changed_fields(&to_value(&p)?, &to_value(&q)?) {
        if SYSTEM.contains(&k.as_str()) {
            let v = if v.is_null() { full[&k].clone() } else { v };
            out.insert(k, v);
        } else if !KEPT.contains(&k.as_str()) {
            why.push(format!("{k} is different"));
        }
    }
    Ok(out)
}

/// ブロックの場所: 並びの鍵（[`BLOCK_LISTS`] の番号か [`GROUPS`]。最上位は使わない）と番号の列
type At = Vec<(usize, usize)>;

/// インポートの中の群の並びの鍵（場所の最後だけ）
const GROUPS: usize = BLOCK_LISTS.len();

/// 並び（基本、相手、相手の既定も書いた形）のブロックごとの違いを、場所と状態の値に
fn block_sets(
    (a, b, full): (&Value, &Value, &Value),
    at: &mut At,
    out: &mut Vec<(At, Map<String, Value>)>,
    why: &mut Vec<String>,
) {
    let key = at.last().map_or(0, |x| x.0);
    for (i, ((x, y), f)) in list(a).iter().zip(list(b)).zip(list(full)).enumerate() {
        // 場所の最後の番号はこのブロック
        match at.last_mut() {
            Some(l) => *l = (key, i),
            None => at.push((0, i)),
        }
        let set = block_set(x, y, f, why);
        if !set.is_empty() {
            out.push((at.clone(), set));
        }
        for (k, ptr) in BLOCK_LISTS.iter().chain(&["/groups"]).enumerate() {
            if let (Some(p), Some(q), Some(r)) = (x.pointer(ptr), y.pointer(ptr), f.pointer(ptr)) {
                at.push((k, 0));
                block_sets((p, q, r), at, out, why);
                at.pop();
            }
        }
    }
}

/// 同じ種類のブロック a・b の違いを状態の値に（full は b の既定も書いた形）。状態で持てない違いは why に
fn block_set(a: &Value, b: &Value, full: &Value, why: &mut Vec<String>) -> Map<String, Value> {
    let mut set = Map::new();
    let mut edits = None;
    // 状態の上書きは、向きを変えても基本の向きで書く
    let way = |x: &Value| x["reversed"] == true;
    let flipped;
    let b = match way(a) != way(b) && !list(&b["surface_edits"]).is_empty() {
        true => match in_way_of_base(b) {
            Ok(x) => {
                flipped = x;
                &flipped
            }
            Err(e) => {
                why.push(format!("{}: {e}", label(a)));
                b
            }
        },
        false => b,
    };
    let turned = [a, b].iter().any(|x| x["reversed"] == true);
    for (k, v) in changed_fields(a, b) {
        match k.as_str() {
            // 中の並びは中のブロック・群ごとに。名前は表示だけ
            "id" | "name" | "blocks" | "groups" | "ports" => {}
            "surface_ops" => why.push(format!("{} has different solves or pickups", label(a))),
            // 絞りを移す状態は、移す先の `stop` だけを書く
            "stop" if v.is_null() => {}
            // 面の並びの玉は面の上書きに。裏返した玉（上書きは番号と符号が行と逆）と、上書きで書けない値の違う玉は
            // 中身をまるごと
            "source" => {
                if turned || no_edit(a, b).is_some() {
                    set.insert(k, v);
                }
                edits = Some(());
            }
            "surfaces" | "surface" => match no_edit(a, b) {
                Some(k) => why.push(format!(
                    "{} has different surface values ({}), which a state can't hold",
                    label(a),
                    k
                )),
                None => edits = Some(()),
            },
            "surface_edits" => edits = Some(()),
            _ => {
                let v = if v.is_null() { full[&k].clone() } else { v };
                set.insert(k, v);
            }
        }
    }
    if edits.is_some() {
        let by_row = !set.contains_key("source");
        if let Some(e) = surface_edits(a, b, by_row, why) {
            set.insert("surface_edits".into(), e);
        }
    }
    set
}

/// 裏返して置いたブロック b の面の上書きを、裏返さない向きの番号と値にしたもの
fn in_way_of_base(b: &Value) -> Result<Value, String> {
    let mut x: lensbench_project::Block =
        serde_json::from_value(b.clone()).map_err(|e| e.to_string())?;
    let n = x
        .written_faces()
        .ok_or("the surface edits of a reversed catalog or file lens can't be read here")?;
    x.keep_numbers();
    x.turn_edits(n)?;
    let mut out = b.clone();
    out["surface_edits"] =
        serde_json::to_value(x.faces().map(|f| &f.surface_edits)).map_err(|e| e.to_string())?;
    Ok(out)
}

/// 面の行の違いのうち、面の上書きで書けない項目（Zernike の係数など）の名前。行の無いブロック（カタログの品など）は
/// `source`
fn no_edit(a: &Value, b: &Value) -> Option<String> {
    use lensbench_project::surface_edit::{CB_SET_KEYS, SET_KEYS};
    let (Some(ra), Some(rb)) = (rows(a), rows(b)) else {
        return Some("source".into());
    };
    ra.iter().zip(rb).find_map(|(x, y)| {
        let keys = if is_break(x) { CB_SET_KEYS } else { SET_KEYS };
        changed_fields(x, y)
            .into_iter()
            .map(|(k, _)| k)
            .find(|k| !keys.contains(&k.as_str()))
    })
}

/// 面の上書き（座標ブレークか、番号 → 値）
type Edits = BTreeMap<(bool, usize), Map<String, Value>>;

/// 曲率は `radius` か `c` のどちらか一方で書く
fn put(m: &mut Map<String, Value>, k: &str, v: Value) {
    match k {
        "radius" => m.remove("c"),
        "c" => m.remove("radius"),
        _ => None,
    };
    m.insert(k.into(), v);
}

fn has(m: &Map<String, Value>, k: &str) -> bool {
    m.contains_key(k)
        || matches!(k, "radius" | "c") && ["radius", "c"].iter().any(|k| m.contains_key(*k))
}

fn edits_of(b: &Value) -> Edits {
    let mut out = Edits::new();
    for e in list(&b["surface_edits"]) {
        let (cb, i) = match e["coordinate_break"].as_u64() {
            Some(i) => (true, i),
            None => (false, e["surface"].as_u64().unwrap_or_default()),
        };
        let m = out.entry((cb, i as usize)).or_default();
        for (k, v) in e["set"].as_object().into_iter().flatten() {
            put(m, k, v.clone());
        }
    }
    out
}

/// 面の行（座標ブレークか、番号 → 行）
fn numbered(rows: &[Value]) -> BTreeMap<(bool, usize), &Value> {
    let mut n = [0, 0];
    rows.iter()
        .map(|r| {
            let cb = is_break(r);
            let i = n[usize::from(cb)];
            n[usize::from(cb)] += 1;
            ((cb, i), r)
        })
        .collect()
}

/// 面の行 a を b にする `zernike` の上書き（種類が同じなら、違う項目だけ）
fn zernike_diff(a: &Value, b: &Value) -> Value {
    let mut v = lensbench_project::surface_edit::zernike_set(b["zernike"].clone());
    if let (true, Some(o)) = (a["shape"] == b["shape"], v.as_object_mut()) {
        o.retain(|k, x| a["zernike"].get(k) != Some(x));
    }
    v
}

/// b の面の値を持つ状態の `surface_edits`。状態の並びは基本の並びと置き換わるので、基本の上書きが変えている値も
/// 全部書く。by_row なら行の違いも（そうでなければ中身は `source` で替える）
fn surface_edits(a: &Value, b: &Value, by_row: bool, why: &mut Vec<String>) -> Option<Value> {
    let (ra, rb) = (rows(a).unwrap_or_default(), rows(b).unwrap_or_default());
    let mut out = Edits::new();
    let after = numbered(rb);
    if by_row {
        for ((at, x), y) in numbered(ra).into_iter().zip(after.values()) {
            for (k, v) in changed_fields(x, y) {
                let m = out.entry(at).or_default();
                match (k.as_str(), v.is_null()) {
                    // 半径と曲率を書き分けたときの、書いていない方
                    ("radius" | "c", true) if has(m, &k) => {}
                    ("t", true) => put(m, &k, json!(0.0)),
                    ("zernike", _) => put(m, &k, zernike_diff(x, y)),
                    ("biconic", _) => put(m, &k, biconic_set(v)),
                    ("action", _) => put(m, &k, lensbench_project::surface_edit::action_set(v)),
                    ("figure_error", _) => put(m, &k, figure_set(v)),
                    _ => put(m, &k, v),
                }
            }
        }
        out.retain(|_, m| !m.is_empty());
    }
    for (at, m) in edits_of(b) {
        let to = out.entry(at).or_default();
        for (k, v) in m {
            put(to, &k, v);
        }
    }
    for (at, m) in edits_of(a) {
        for k in m.keys() {
            let to = out.entry(at).or_default();
            if has(to, k) {
                continue;
            }
            match after.get(&at) {
                Some(r) => {
                    let alias = ["radius", "c"].into_iter().find(|k| r.get(*k).is_some());
                    let k = match k.as_str() {
                        "radius" | "c" => alias.unwrap_or("radius"),
                        k => k,
                    };
                    let v = r.get(k).cloned().unwrap_or(match k {
                        "t" => json!(0.0),
                        _ => Value::Null,
                    });
                    let v = match k {
                        "zernike" => lensbench_project::surface_edit::zernike_set(v),
                        "biconic" => biconic_set(v),
                        "action" => lensbench_project::surface_edit::action_set(v),
                        "figure_error" => figure_set(v),
                        _ => v,
                    };
                    put(to, k, v);
                }
                // カタログの品などの中身の値は、ここでは分からない
                None => why.push(format!(
                    "{k} of surface {} of {} is changed only in the first file",
                    at.1,
                    label(a)
                )),
            }
        }
    }
    if by_row && out == edits_of(a) {
        return None;
    }
    let es: Vec<Value> = out
        .into_iter()
        .map(|((cb, i), m)| match cb {
            true => json!({ "coordinate_break": i, "set": m }),
            false => json!({ "surface": i, "set": m }),
        })
        .collect();
    Some(json!(es))
}

/// 場所 at のブロック・群の id。無ければ付ける: 空気は「前の要素の id_air」、前の絞りは要素にする（続く空気にも付ける）
fn name_block(p: &mut Project, at: &[(usize, usize)]) -> R<String> {
    let v = to_value(p)?;
    let mut taken = lensbench_project::refs::ids(&v);
    let ((key, i), head) = at.split_last().expect("a place");
    if *key == GROUPS {
        let ((key, k), head) = head.split_last().expect("the import of a group");
        let bs = list_at(&mut p.blocks, head, *key).ok_or("no such block")?;
        let Some(Block::Import { groups, .. }) = bs.get_mut(*k) else {
            return Err("no such block".into());
        };
        let id = &mut groups[*i].id;
        if id.is_empty() {
            *id = free_id(&taken, "G");
        }
        return Ok(id.clone());
    }
    let bs = list_at(&mut p.blocks, head, *key).ok_or("no such block")?;
    let have = bs[*i].id().to_string();
    if !have.is_empty() {
        return Ok(have);
    }
    let stop = |taken: &mut BTreeSet<String>, b: &mut Block| {
        let id = free_id(taken, "STO");
        taken.insert(id.clone());
        *b.id_mut() = id;
    };
    let air = |taken: &BTreeSet<String>, bs: &mut [Block], i: usize| {
        let owner = i.checked_sub(1).map_or("front", |k| owner(&bs[k]));
        let id = lensbench_project::air_name(taken, owner);
        *bs[i].id_mut() = id;
    };
    match &bs[*i] {
        Block::Air { .. } => {
            if *i > 0 && matches!(&bs[*i - 1], Block::Stop { id, .. } if id.is_empty()) {
                stop(&mut taken, &mut bs[*i - 1]);
            }
            air(&taken, bs, *i);
        }
        Block::Stop { .. } => {
            stop(&mut taken, &mut bs[*i]);
            if matches!(bs.get(*i + 1), Some(Block::Air { id, .. }) if id.is_empty()) {
                air(&taken, bs, *i + 1);
            }
        }
        b => {
            return Err(format!(
                "a {} without an id",
                crate::row_view::kind(b).prefix()
            ))
        }
    }
    Ok(bs[*i].id().to_string())
}

/// taken に無い「頭と番号」の id
fn free_id(taken: &BTreeSet<String>, head: &str) -> String {
    (1..)
        .map(|k| format!("{head}{k}"))
        .find(|x| !taken.contains(x))
        .expect("a free id")
}

/// 空気の名前の元の要素（群なら中の最後の要素）
fn owner(b: &Block) -> &str {
    match b {
        Block::Group { blocks, .. } if !blocks.is_empty() => owner(&blocks[blocks.len() - 1]),
        _ => b.id(),
    }
}

/// 場所の途中 head をたどった先の並び（key は最後の並びの鍵）
fn list_at<'a>(
    bs: &'a mut Vec<Block>,
    head: &[(usize, usize)],
    key: usize,
) -> Option<&'a mut Vec<Block>> {
    let mut list = bs;
    for (k, (_, i)) in head.iter().enumerate() {
        let next = head.get(k + 1).map_or(key, |x| x.0);
        list = match (list.get_mut(*i)?, next) {
            (Block::Group { blocks, .. }, 0) => blocks,
            (Block::Splitter { spec, .. }, 1) => &mut spec.ports.b,
            (Block::Splitter { spec, .. }, 2) => &mut spec.ports.c,
            (Block::Splitter { spec, .. }, 3) => &mut spec.ports.d,
            _ => return None,
        };
    }
    Some(list)
}

/// まとめた文書 p の状態ごとの系が、元の文書の系と同じか（光束があれば光束ごとにも）
fn check(p: &Project, base: &Part, made: &[(String, &Part, Option<String>)], dirs: Dirs) -> R<()> {
    let merged = source(&stops_named(p)?, base.file)?;
    let beams: Vec<Option<&str>> = std::iter::once(None)
        .chain(p.beams.iter().map(|b| Some(b.name.as_str())))
        .collect();
    let join = |st: Option<&str>, beam: Option<&str>| match (st, beam) {
        (Some(s), Some(b)) => Some(format!("{s}+{b}")),
        (s, b) => s.or(b).map(str::to_string),
    };
    for (name, part, st) in made {
        let own = source(&stops_named(part.project)?, part.file)?;
        for beam in &beams {
            // 自分の状態を持つ光束は、足した状態に当てられない
            if p.beams
                .iter()
                .any(|b| Some(b.name.as_str()) == *beam && b.state.is_some())
            {
                continue;
            }
            let file = file_name(part.file);
            let open = |s: &Source, state: Option<String>| {
                let o = OpenSpec {
                    glass_dirs: dirs.glass,
                    lens_catalogs: dirs.lenses,
                    cfg: 1,
                    state: state.as_deref(),
                    ..Default::default()
                };
                s.open(&o)
                    .map(|x| x.system)
                    .map_err(|e| format!("{file}: {e}"))
            };
            let want = open(&own, join(st.as_deref(), *beam))?;
            let got = open(&merged, join(Some(name), *beam))?;
            lensbench_project::same_system(&want, &got).map_err(|e| {
                format!("{file} can't be merged: the state would not give the same system ({e})")
            })?;
        }
    }
    Ok(())
}

/// id の無い絞りに id を付けた文書。往復する系では、id のある絞りだけが戻りの面の半径を行きの面に合わせる（値は同じ）。
/// 絞りの id の有無だけの違いを、違う系と見ないため
fn stops_named(p: &Project) -> R<Project> {
    fn walk(bs: &mut [Block], taken: &mut BTreeSet<String>) {
        for b in bs {
            match b {
                Block::Stop { id, .. } if id.is_empty() => {
                    *id = free_id(taken, "STO");
                    taken.insert(id.clone());
                }
                Block::Group { blocks, .. } => walk(blocks, taken),
                Block::Splitter { spec, .. } => {
                    walk(&mut spec.ports.b, taken);
                    walk(&mut spec.ports.c, taken);
                    walk(&mut spec.ports.d, taken);
                }
                _ => {}
            }
        }
    }
    let mut taken = lensbench_project::refs::ids(&to_value(p)?);
    let mut p = p.clone();
    walk(&mut p.blocks, &mut taken);
    Ok(p)
}

/// 文書を系に開く口（相対パスは file のフォルダから）
fn source(p: &Project, file: &Path) -> R<Source> {
    Ok(Source::Project {
        path: folder(file).join("merged.json"),
        text: to_value(p)?.to_string(),
        project: Box::new(p.clone()),
        cache: Default::default(),
    })
}

fn folder(f: &Path) -> &Path {
    f.parent().unwrap_or(Path::new(""))
}

fn file_name(f: &Path) -> String {
    f.file_name().unwrap_or_default().to_string_lossy().into()
}

/// taken に無い名前（重なれば ` (2)` …）。taken に足す
fn free_name(taken: &mut BTreeSet<String>, want: &str) -> String {
    let name = std::iter::once(want.to_string())
        .chain((2..).map(|k| format!("{want} ({k})")))
        .find(|x| !taken.contains(x))
        .expect("a free name");
    taken.insert(name.clone());
    name
}

/// ファイルの名前から状態の名前: 区切り（`-`・`_`・空白）で分けて、前と後ろの共通の部分を除いた所。残らないファイルが
/// あれば、名前をそのまま
pub fn state_names(files: &[&Path]) -> Vec<String> {
    let stems: Vec<String> = files
        .iter()
        .map(|f| f.file_stem().unwrap_or_default().to_string_lossy().into())
        .collect();
    let split = |s: &'_ str| -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut from = 0;
        for (i, c) in s.char_indices() {
            if matches!(c, '-' | '_' | ' ') {
                out.push((from, i));
                from = i + c.len_utf8();
            }
        }
        out.push((from, s.len()));
        out
    };
    let words: Vec<Vec<(usize, usize)>> = stems.iter().map(|s| split(s)).collect();
    let word = |f: usize, k: usize| words[f].get(k).map(|w| &stems[f][w.0..w.1]);
    let shortest = words.iter().map(Vec::len).min().unwrap_or(0);
    let same = |at: &dyn Fn(usize) -> Option<usize>| {
        (1..stems.len()).all(|f| {
            let get = |f: usize| at(f).and_then(|k| word(f, k));
            get(f).is_some() && get(f) == get(0)
        })
    };
    let head = (0..shortest).take_while(|&k| same(&|_| Some(k))).count();
    let tail = (0..shortest - head.min(shortest))
        .take_while(|&k| same(&|f| words[f].len().checked_sub(k + 1)))
        .count();
    if stems.len() < 2 || words.iter().any(|w| w.len() <= head + tail) {
        return stems;
    }
    let names: Vec<String> = words
        .iter()
        .zip(&stems)
        .map(|(w, s)| s[w[head].0..w[w.len() - 1 - tail].1].to_string())
        .collect();
    // 区切りで終わる名前（`p-.zmx`）は、除くと空になることがある
    match names.iter().any(|n| n.trim().is_empty()) {
        true => stems,
        false => names,
    }
}
