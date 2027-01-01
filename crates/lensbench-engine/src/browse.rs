//! カタログを探すための一覧（ガラス・カタログレンズ）。serve の `glasses`・`lenses` と GUI のカタログブラウザが使う。

use lensbench_core::LockExt;
use std::path::PathBuf;

use lensbench_core::catalog::{CatalogLens, LensCatalog};
use lensbench_core::elements::{self, Kind};
use lensbench_core::{glass, par, vfs};
use lensbench_formats::zmx;
use serde_json::{json, Value};

mod cache;
use cache::{Cache, Made};
pub use cache::{CACHE_FILE, READY_FILE};

/// d・F・C 線 [µm]
const WL_D: f64 = 0.5875618;
const WL_F: f64 = 0.4861327;
const WL_C: f64 = 0.6562725;

/// 有限でなければ null（JSON に NaN は書けない）
fn num(x: f64) -> Value {
    if x.is_finite() {
        json!(x)
    } else {
        Value::Null
    }
}

/// ガラスのカタログ（名前・パス（同梱は "(built-in)"）・ガラス）: フォルダ dirs と既定のフォルダ（1 階層）の AGF の全部、続けて
/// フォルダに無い同梱のカタログ。同じフォルダが重ねて与えられても 1 回だけ読む
pub(crate) fn glass_sets(dirs: &[PathBuf]) -> Vec<(String, String, glass::builtin::Glasses)> {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for d in glass::catalog_dirs(dirs) {
        let Ok(rd) = vfs::read_dir(&d) else {
            continue;
        };
        let mut v: Vec<PathBuf> = rd
            .into_iter()
            .filter(|p| {
                vfs::is_file(p) && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("agf"))
            })
            .collect();
        v.sort();
        for p in v {
            let real = vfs::canonicalize(&p).unwrap_or_else(|_| p.clone());
            if seen.insert(real) {
                files.push(p);
            }
        }
    }
    let mut sets: Vec<(String, String, glass::builtin::Glasses)> = Vec::new();
    for f in &files {
        let Ok(gs) = glass::load_agf(f) else {
            continue;
        };
        let stem = f.file_stem().map(|s| s.to_string_lossy().into_owned());
        sets.push((stem.unwrap_or_default(), f.display().to_string(), gs.into()));
    }
    for c in glass::builtin::catalogs() {
        if !sets.iter().any(|(n, _, _)| n.eq_ignore_ascii_case(c)) {
            if let Some(g) = glass::builtin::catalog(c) {
                sets.push((c.to_string(), "(built-in)".into(), g));
            }
        }
    }
    sets
}

/// ガラスの一覧（[`glass_sets`]）。nd・vd はカタログ温度の分散式から求める
pub fn glasses(dirs: &[PathBuf]) -> Value {
    let sets = glass_sets(dirs);
    let mut catalogs = Vec::new();
    let mut out = Vec::new();
    for (stem, path, gs) in &sets {
        let mut names: Vec<&String> = gs.keys().collect();
        names.sort();
        for n in &names {
            let g = &gs[*n];
            let nd = g.n_cat(WL_D);
            let vd = (nd - 1.0) / (g.n_cat(WL_F) - g.n_cat(WL_C));
            out.push(json!({
                "name": g.name,
                "catalog": g.catalog,
                "nd": num(nd),
                "vd": num(vd),
                "dpgf": g.props.map(|p| p.dpgf),
                "formula": g.formula,
                "range_um": g.ld.map(|x| vec![x[0], x[1]]),
            }));
        }
        catalogs.push(json!({
            "name": stem,
            "path": path,
            "count": names.len(),
        }));
    }
    json!({ "catalogs": catalogs, "glasses": out })
}

/// ガラスカタログの読み込みの使い回し（GCAT の並び → ガラス）。玉ごとに AGF を読み直すと、
/// 大きなカタログ（数 MB）では 1 本ごとに数十 ms かかる
/// （と、AGF・フォルダを読み損なわなかったか）
type GlassCache =
    std::collections::HashMap<Vec<String>, (std::collections::HashMap<String, glass::Glass>, bool)>;

/// .zmx の文が使うガラスカタログの並び（GCAT。無ければ SCHOTT）
fn glass_cats(raw: &zmx::Raw) -> Vec<String> {
    raw.sysl
        .get("GCAT")
        .and_then(|v| v.first())
        .cloned()
        .unwrap_or_else(|| vec!["SCHOTT".into()])
}

/// レンズカタログ 1 本の要約（焦点距離・径・厚さ・ガラス）。読めなければ error に理由。
/// all は [`glass_cats`] のカタログのガラス（[`GlassCache`] の値）
fn lens_summary(
    raw: &zmx::Raw,
    efl_cat: f64,
    dirs: &[PathBuf],
    all: &std::collections::HashMap<String, glass::Glass>,
) -> lensbench_core::Result<Value> {
    // 使うガラスだけを渡す（全部を写すと、それも玉ごとに重い）
    let mut names: Vec<String> = raw.surfs.iter().filter_map(|q| q.glas.clone()).collect();
    names.extend(
        raw.mce
            .iter()
            .filter(|m| m.0.eq_ignore_ascii_case("GLSS"))
            .map(|m| m.3.clone()),
    );
    let mut sub = std::collections::HashMap::new();
    for n in names {
        let n = n.trim();
        if n.is_empty() || n.eq_ignore_ascii_case("MIRROR") || sub.contains_key(n) {
            continue;
        }
        // モデルガラスなど見つからない名前は飛ばす（無いガラスは全部を渡しても無いので、読み込みが同じ誤りにする）
        let found = all.get(n).map(|g| (n.to_string(), g)).or_else(|| {
            all.iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(n))
                .map(|(k, g)| (k.clone(), g))
        });
        if let Some((k, g)) = found {
            sub.insert(k, g.clone());
        }
    }
    let s = lensbench_project::catalog_system(raw, dirs, Some(sub))?;
    system_summary(&s, efl_cat)
}

/// 系の最初の玉（玉が無ければ鏡）の要約
fn system_summary(
    s: &lensbench_core::system::System,
    efl_cat: f64,
) -> lensbench_core::Result<Value> {
    let els = elements::split(s)?;
    let lenses: Vec<_> = els.iter().filter(|e| e.kind == Kind::Lens).collect();
    // 玉の無いカタログの鏡: 鏡の面の曲率半径・コーニック・径
    if lenses.is_empty() {
        if let Some(m) = els.iter().find(|e| e.kind == Kind::Mirror) {
            let q = m
                .surfaces
                .iter()
                .find(|q| q.is_mirror())
                .ok_or("no mirror surface")?;
            let r = if q.c == 0.0 { 0.0 } else { 1.0 / q.c };
            return Ok(json!({
                "efl": num(if efl_cat.is_finite() {
                    efl_cat
                } else if q.c == 0.0 {
                    f64::INFINITY
                } else {
                    -r / 2.0
                }),
                "diameter": num(2.0 * q.semi),
                "thickness": 0.0,
                "elements": 0,
                "pieces": 0,
                "surfaces": m.surfaces.len(),
                "glasses": [],
                "mirror": true,
                "kind": "mirror",
                "radius": num(r),
                "conic": num(q.k),
            }));
        }
    }
    let e = lenses.first().ok_or("no lenses")?;
    let efl = if efl_cat.is_finite() {
        efl_cat
    } else {
        e.efl(s.primary)
    };
    let semi = e.surfaces.iter().map(|q| q.semi).fold(0.0, f64::max);
    let mut mats: Vec<String> = Vec::new();
    for m in e.materials() {
        if !mats.contains(&m) {
            mats.push(m);
        }
    }
    Ok(json!({
        "efl": num(efl),
        "diameter": num(2.0 * semi),
        "thickness": num(e.length()),
        "elements": lenses.len(),
        // ガラスの枚数（貼り合わせは 1 つの玉に 2 枚以上）
        "pieces": lenses.iter().map(|l| l.surfaces.len().saturating_sub(1)).sum::<usize>(),
        "surfaces": e.surfaces.len(),
        "glasses": mats,
        "mirror": e.surfaces.iter().any(|q| q.is_mirror()),
        "kind": "lens",
        // 非球面の面がある（円錐係数だけの面も）
        "aspheric": lenses.iter().flat_map(|l| &l.surfaces).any(|q| q.has_asph() || q.k != 0.0),
        // 最初の玉の前・後ろの面の曲率 [1/mm]（GUI の断面で無限共役の側を見る）
        "curv": [
            num(e.surfaces.first().map_or(0.0, |q| q.c)),
            num(e.surfaces.last().map_or(0.0, |q| q.c)),
        ],
    }))
}

/// 前もって作った一覧（[`set_prepared`]）: レンズカタログ・ガラスのフォルダの並び → 一覧の JSON のファイル
type Prepared = Vec<(Vec<PathBuf>, Vec<PathBuf>, PathBuf)>;
static PREPARED: std::sync::Mutex<Prepared> = std::sync::Mutex::new(Vec::new());

/// [`lenses`]・[`lens_rows`] がこのフォルダの並び（レンズカタログ・ガラス、順も同じ）で呼ばれたら、読む代わりに
/// file の一覧を返す。レンズカタログの並びが paths で始まり後ろにフォルダを足したもの（Web 版で保存したユーザー
/// カタログなど）なら、足した分だけを読んで後ろに並べる。file は [`lens_rows`] の結果の JSON（[`lenses`] の結果でも
/// よい。分ける分だけ遅い）で、`.gz` も読める。Web 版で、同梱のメーカーのカタログの一覧をビルドのときに作っておく
/// （数万品を開くたびに読むと数秒かかる）。file が読めなければ、いつもどおり読む
pub fn set_prepared(paths: Vec<PathBuf>, glass_dirs: Vec<PathBuf>, file: PathBuf) {
    let mut p = PREPARED.lock_ok();
    p.retain(|x| x.0 != paths || x.1 != glass_dirs);
    p.push((paths, glass_dirs, file));
}

/// [`lens_rows`] の結果の JSON の文。前もって作った一覧（行を分けた形）が並びもそのまま使えるときだけで、中身の木を
/// 作らずに返す（数万品の一覧を別の wasm へ渡すとき、読んでまた文にする手間が要らない）。無ければ、覚えた一覧
/// （[`set_cache_dir`]）のうち元が何も変わっていないもの。どちらも使えなければ None
pub fn lens_rows_text(paths: &[PathBuf], glass_dirs: &[PathBuf]) -> Option<String> {
    prepared_text(paths, glass_dirs).or_else(|| {
        let dir = CACHE_DIR.lock_ok().clone()?;
        lens_rows_ready(paths, glass_dirs, &dir)
    })
}

/// [`lens_rows_cached`] が dir に覚えた一覧の文（元が何も変わっていないときだけ）
#[doc(hidden)]
pub fn lens_rows_ready(
    paths: &[PathBuf],
    glass_dirs: &[PathBuf],
    dir: &std::path::Path,
) -> Option<String> {
    cache::ready(dir, paths, glass_dirs)
}

fn prepared_text(paths: &[PathBuf], glass_dirs: &[PathBuf]) -> Option<String> {
    /// 形だけを確かめる（中身は読み飛ばす）。分けた形は `catalogs` を持つ
    #[derive(serde::Deserialize)]
    #[allow(dead_code)]
    struct Shape {
        lenses: Vec<serde::de::IgnoredAny>,
        catalogs: Vec<serde::de::IgnoredAny>,
    }
    let file = PREPARED
        .lock_ok()
        .iter()
        .find(|x| x.0 == paths && x.1 == glass_dirs)
        .map(|x| x.2.clone())?;
    let text = lensbench_project::read_text(&file).ok()?;
    serde_json::from_str::<Shape>(&text).ok()?;
    Some(text)
}

/// 前もって作った一覧のうち、並びが paths の頭（ガラスは同じ）で一番長いもの（行を分けた形）と、その並びの長さ
fn prepared(paths: &[PathBuf], glass_dirs: &[PathBuf]) -> Option<(Value, usize)> {
    let (file, n) = PREPARED
        .lock_ok()
        .iter()
        .filter(|x| paths.starts_with(&x.0) && x.1 == glass_dirs)
        .max_by_key(|x| x.0.len())
        .map(|x| (x.2.clone(), x.0.len()))?;
    let v: Value = serde_json::from_str(&lensbench_project::read_text(&file).ok()?).ok()?;
    if !v["lenses"].is_array() {
        return None;
    }
    // 分けた形は `catalogs` を持つ
    Some((
        if v["catalogs"].is_array() {
            v
        } else {
            split_rows(v)
        },
        n,
    ))
}

/// 前もって作った一覧（足したフォルダがあればその分も並べる）を、行を分けた形で。使えなければ None
fn from_prepared(
    paths: &[PathBuf],
    glass_dirs: &[PathBuf],
) -> lensbench_core::Result<Option<Value>> {
    match prepared(paths, glass_dirs) {
        Some((v, n)) if n == paths.len() => Ok(Some(v)),
        Some((v, n)) => add_folders(v, paths, n, glass_dirs),
        None => Ok(None),
    }
}

/// レンズカタログ（.zmx のファイル・フォルダ）を読み、レンズの一覧を返す。
/// 焦点距離はカタログの値（無ければ主波長の近軸の値）、径は面の半径の最大の 2 倍、厚さは中心厚の合計。
/// 前もって作った一覧があればそれ（[`set_prepared`]）
pub fn lenses(paths: &[PathBuf], glass_dirs: &[PathBuf]) -> lensbench_core::Result<Value> {
    match from_prepared(paths, glass_dirs)? {
        Some(v) => Ok(join_rows(v)),
        None => read_or_cached(paths, glass_dirs),
    }
}

/// [`lenses`] の行を、一覧の表・絞り込みに要る欄と残りに分けた形（[`split_rows`]）で返す（GUI のカタログ）
pub fn lens_rows(paths: &[PathBuf], glass_dirs: &[PathBuf]) -> lensbench_core::Result<Value> {
    match from_prepared(paths, glass_dirs)? {
        Some(v) => Ok(v),
        None => {
            let dir = CACHE_DIR.lock_ok().clone();
            match dir {
                Some(d) => lens_rows_cached(paths, glass_dirs, &d),
                None => read_lenses(paths, glass_dirs).map(split_rows),
            }
        }
    }
}

/// [`split_rows`] の結果の文を読む（行は並列に）
#[doc(hidden)]
pub fn read_rows(text: &str) -> serde_json::Result<Value> {
    use serde_json::value::RawValue;
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Split<'a> {
        #[serde(borrow)]
        lenses: Vec<&'a RawValue>,
        catalogs: Vec<String>,
    }
    let Ok(s) = serde_json::from_str::<Split>(text) else {
        return serde_json::from_str(text);
    };
    let rows = par::try_map(&s.lenses, |r| serde_json::from_str(r.get()))?;
    Ok(list(Value::Array(rows), Some(s.catalogs)))
}

/// 一覧の JSON の文（行は並列に書く。中身は `v.to_string()` と同じ）
fn rows_text(v: &Value) -> Option<String> {
    let rows = v["lenses"].as_array()?;
    let parts: Vec<&[Value]> = rows.chunks(256).collect();
    let parts = par::map(&parts, |p| {
        let p: Vec<String> = p.iter().map(Value::to_string).collect();
        p.join(",")
    });
    let (rows, cats) = (parts.join(","), &v["catalogs"]);
    Some(format!(r#"{{"lenses":[{rows}],"catalogs":{cats}}}"#))
}

/// [`split_rows`] した一覧を、dir の控えを使って作り、でき上がったものも覚える（次に何も変わっていなければ
/// [`lens_rows_text`] がそのまま返す）
#[doc(hidden)]
pub fn lens_rows_cached(
    paths: &[PathBuf],
    glass_dirs: &[PathBuf],
    dir: &std::path::Path,
) -> lensbench_core::Result<Value> {
    let (v, origin) = build_cached(paths, glass_dirs, dir)?;
    let v = split_rows(v);
    if let Some((o, t)) = origin.zip(rows_text(&v)) {
        cache::put_ready(dir, &o, &t);
    }
    Ok(v)
}

fn read_or_cached(paths: &[PathBuf], glass_dirs: &[PathBuf]) -> lensbench_core::Result<Value> {
    let dir = CACHE_DIR.lock_ok().clone();
    match dir {
        Some(d) => lenses_cached(paths, glass_dirs, &d),
        None => read_lenses(paths, glass_dirs),
    }
}

/// 並びの頭 paths[..n] の前もって作った一覧 v（行を分けた形）に、足したフォルダ paths[n..] の品を並べる（足した分だけを
/// 読む）。中身は全部を読んだとき（[`read_lenses`]）と同じ。ただし、頭のカタログの品が足したフォルダの玉を参照する
/// ことは考えない（一覧を作ったときに引けなかった品は誤りの行のまま、引けた品は元の玉の値のまま）。足したカタログの overlay が種類を決めるときは
/// None（前もって作った行は種類を埋めた後なので、カタログが決めた種類かどうかを見分けられない。全部を読む）
fn add_folders(
    mut v: Value,
    paths: &[PathBuf],
    n: usize,
    glass_dirs: &[PathBuf],
) -> lensbench_core::Result<Option<Value>> {
    use lensbench_catalog::spec::{apply_overlays, VendorKey};
    use lensbench_project::UserCatalog;
    let (head, rest) = paths.split_at(n);
    let user = |p: &[PathBuf]| -> Vec<_> {
        lensbench_project::catalog_json_files(p)
            .iter()
            .filter_map(|f| UserCatalog::load_shared(f).ok())
            .collect()
    };
    if (user(rest).iter()).any(|c| c.overlay.values().any(|o| o.kind.is_some())) {
        return Ok(None);
    }
    // 足した品が参照する玉は全部の並びから探す
    let all = lensbench_project::load_lens_catalog(paths)?;
    let add = lensbench_project::load_lens_catalog(rest)?;
    let (mut more, cats) = rows_of(&add, rest, glass_dirs, &all, None);
    let mut split = Splitter::new(&v);
    let Value::Array(mut out) = v["lenses"].take() else {
        return Ok(None);
    };
    // 同じメーカー・型番の玉は後のもので置き換わる（[`LensCatalog::add`]）。ユーザーカタログの品の行（`catalog` を
    // 持つ）は、全部を読むときも重なったまま並ぶ
    out.retain(|r| {
        let t = |k: &str| r[k].as_str().unwrap_or("");
        r.get("catalog").is_some() || add.get(t("vendor"), t("part")).is_none()
    });
    // 前もって作った行には、足したカタログの overlay・url_template を同じメーカーの行にだけ当てる
    let over: Vec<&UserCatalog> = cats.iter().collect();
    let vendors: Vec<VendorKey> = over.iter().map(|c| VendorKey::new(&c.vendor)).collect();
    if !over.is_empty() {
        for row in &mut out {
            if vendors.contains(&VendorKey::new(row["vendor"].as_str().unwrap_or(""))) {
                join_row(row);
                apply_overlays(row, &over);
                split.row(row);
            }
        }
    }
    // 足した行には、頭のカタログの分を先に当てる（全部を読んだときと同じ順）
    if !more.is_empty() {
        let head = user(head);
        let mut refs: Vec<&UserCatalog> = head.iter().map(|c| &**c).collect();
        refs.extend(&cats);
        for row in &mut more {
            dress(row, &refs);
            split.row(row);
        }
    }
    out.extend(more);
    drop_filled(&mut out);
    Ok(Some(list(Value::Array(out), Some(split.files))))
}

static CACHE_DIR: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// [`lenses`] の一覧の行をこのフォルダに覚えておき（[`CACHE_FILE`]）、次からは変わった分だけを読む（GUI の設定の
/// フォルダ。数万品のカタログを全部読むと数秒かかる）
pub fn set_cache_dir(dir: Option<PathBuf>) {
    *CACHE_DIR.lock_ok() = dir;
}

/// [`read_lenses`] と同じ一覧を、dir の控え（[`Cache`]）を使って作る
#[doc(hidden)]
pub fn lenses_cached(
    paths: &[PathBuf],
    glass_dirs: &[PathBuf],
    dir: &std::path::Path,
) -> lensbench_core::Result<Value> {
    build_cached(paths, glass_dirs, dir).map(|(v, _)| v)
}

fn build_cached(
    paths: &[PathBuf],
    glass_dirs: &[PathBuf],
    dir: &std::path::Path,
) -> lensbench_core::Result<(Value, Option<cache::Origin>)> {
    let listed = cache::listed(paths);
    let mut cache = Cache::open(dir, glass_dirs);
    let (v, read) = vfs::recording_stamps(|| build(paths, glass_dirs, Some(&mut cache)));
    Ok((v?, cache.save(listed, &read)))
}

#[doc(hidden)]
pub fn read_lenses(paths: &[PathBuf], glass_dirs: &[PathBuf]) -> lensbench_core::Result<Value> {
    build(paths, glass_dirs, None)
}

fn build(
    paths: &[PathBuf],
    glass_dirs: &[PathBuf],
    cache: Option<&mut Cache>,
) -> lensbench_core::Result<Value> {
    use lensbench_catalog::spec::VendorKey;
    use lensbench_project::UserCatalog;
    use std::collections::HashMap;
    let cat = lensbench_project::load_lens_catalog(paths)?;
    let (mut out, cats) = rows_of(&cat, paths, glass_dirs, &cat, cache);
    drop_filled(&mut out);
    // 当てるのは同じメーカーのカタログだけなので、先に分けておく（行ごとに全部のカタログと比べない）
    let mut by_vendor: HashMap<VendorKey, Vec<&UserCatalog>> = HashMap::new();
    for c in &cats {
        let of = by_vendor.entry(VendorKey::new(&c.vendor)).or_default();
        of.push(c);
    }
    par::for_each_chunk_mut(&mut out, 256, |_, rows| {
        for row in rows {
            let v = VendorKey::new(row["vendor"].as_str().unwrap_or(""));
            dress(row, by_vendor.get(&v).map_or(&[], Vec::as_slice));
        }
    });
    Ok(list(Value::Array(out), None))
}

/// 一覧の JSON（`lenses` と、行を分けた形なら `catalogs`）。json! は渡した値を写す（数万行で 0.5 秒）ので使わない
fn list(lenses: Value, catalogs: Option<Vec<String>>) -> Value {
    let mut m = serde_json::Map::new();
    m.insert("lenses".into(), lenses);
    if let Some(c) = catalogs {
        m.insert("catalogs".into(), json!(c));
    }
    Value::Object(m)
}

/// cat の玉と、paths の中のユーザーカタログの品の行（並べる前）と、行に当てるもの（overlay・url_template）のある
/// ユーザーカタログ。品が参照する玉は refs から。cache があれば、変わっていない行は控えのものを使う
fn rows_of(
    cat: &LensCatalog,
    paths: &[PathBuf],
    glass_dirs: &[PathBuf],
    refs: &LensCatalog,
    mut cache: Option<&mut Cache>,
) -> (Vec<Value>, Vec<lensbench_project::UserCatalog>) {
    let mut glasses = GlassCache::new();
    // 行を作る間は、同じカタログのファイル・ガラスのフォルダを品ごとに調べ直さない（控えの判定は今の口で行う）
    let snap = (cache.as_ref()).map_or_else(vfs::Snapshot::of_current, |c| c.fs());
    let mut out: Vec<Value> = Vec::with_capacity(cat.lenses().len());
    // 読んだ文を全部は持たないよう、まとまりごとに回す
    for part in cat.lenses().chunks(1024) {
        let mut rows = match &mut cache {
            Some(c) => c.lenses(part),
            None => vec![None; part.len()],
        };
        let todo: Vec<&CatalogLens> = (part.iter().zip(&rows))
            .filter(|(_, r)| r.is_none())
            .map(|(l, _)| l)
            .collect();
        let made = vfs::with(snap.clone(), || {
            lens_rows_of(&todo, glass_dirs, &mut glasses)
        });
        for ((l, m), row) in (todo.iter().zip(made)).zip(rows.iter_mut().filter(|r| r.is_none())) {
            if let Some(c) = &mut cache {
                c.put_lens(l, &m);
            }
            *row = Some(m.value);
        }
        out.extend(rows.into_iter().flatten());
    }
    let lens = |v: &str, p: &str| refs.get(v, p).map(|l| l.zmx.clone());
    let files = lensbench_project::catalog_json_files(paths);
    let mut kept: Vec<Option<(Vec<Value>, bool)>> = (files.iter())
        .map(|f| cache.as_mut()?.catalog(f, lens))
        .collect();
    // 控えの無いファイルの品の行と、行に当てるもの（overlay・url_template）のあるカタログ、参照した玉。
    // 控えの行を使ったファイルは、当てるものがあればカタログだけを読む
    let jobs: Vec<(&PathBuf, Option<bool>)> = (files.iter())
        .zip(kept.iter().map(|k| k.as_ref().map(|k| k.1)))
        .collect();
    let row = |&(f, kept): &(&PathBuf, Option<bool>)| {
        if let Some(overlay) = kept {
            let c =
                (overlay.then(|| lensbench_project::UserCatalog::load_shared(f).ok())).flatten();
            return (None, c.map(|c| (*c).clone()));
        }
        let refs = Refs {
            cat: refs,
            used: Default::default(),
        };
        let mut cat = None;
        let made = Made::new(|| {
            let (rows, c) = user_items(f, glass_dirs, &refs);
            cat = c.filter(|c| !c.overlay.is_empty() || !c.url_template.is_empty());
            rows
        });
        let used = std::mem::take(&mut *refs.used.lock_ok());
        (Some((made, used)), cat)
    };
    let read = vfs::with(snap, || par::map(&jobs, row));
    let mut cats = Vec::new();
    for ((f, kept), (made, cat)) in files.iter().zip(&mut kept).zip(read) {
        if let Some((rows, _)) = kept.take() {
            out.extend(rows);
        }
        if let Some((made, used)) = made {
            if let Some(c) = &mut cache {
                let used = used.into_iter().map(|(v, p)| {
                    let text = lens(&v, &p);
                    ((v, p), text)
                });
                c.put_catalog(f, &made, cat.is_some(), used.collect());
            }
            out.extend(made.value);
        }
        cats.extend(cat);
    }
    (out, cats)
}

/// 玉の行。玉ごとの要約は独立（1 本ごとに系を組むので重い）なので並列に作り、行は渡した順のまま。
/// 文を読む（並列）、使うガラスカタログを玉の順に 1 度ずつ読む（逐次）、系を組んで要約する（並列）の順に進む
fn lens_rows_of(
    lenses: &[&CatalogLens],
    glass_dirs: &[PathBuf],
    glasses: &mut GlassCache,
) -> Vec<Made<Value>> {
    let raws = par::map(lenses, |l| zmx::parse_text(&l.zmx));
    for raw in raws.iter().flatten() {
        glasses.entry(glass_cats(raw)).or_insert_with_key(|c| {
            let dirs = glass::catalog_dirs(glass_dirs);
            let (g, read) = vfs::recording_stamps(|| glass::load_catalogs(c, &dirs).0);
            (g, read.iter().all(vfs::PathStamp::is_valid))
        });
    }
    let jobs: Vec<_> = lenses.iter().zip(raws).collect();
    par::map(&jobs, |(l, raw)| {
        let mut made = Made::new(|| {
            let mut v = json!({ "vendor": l.vendor, "part": l.part });
            let sum = match raw {
                Ok(raw) => {
                    let cats = glass_cats(raw);
                    glass::note_names(&cats);
                    lens_summary(raw, l.efl, glass_dirs, &glasses[&cats].0)
                }
                Err(e) => Err(e.clone()),
            };
            match sum {
                Ok(Value::Object(m)) => v.as_object_mut().expect("rows are JSON objects").extend(m),
                Ok(_) => {}
                Err(e) => v["error"] = json!(String::from(e)),
            }
            v
        });
        made.glass_read = raw.as_ref().map_or(true, |r| glasses[&glass_cats(r)].1);
        made
    })
}

/// ユーザーカタログの品が参照する玉を引くカタログと、引いた玉（メーカー・型番）の記録
struct Refs<'a> {
    cat: &'a LensCatalog,
    used: std::sync::Mutex<std::collections::BTreeSet<(String, String)>>,
}

impl Refs<'_> {
    fn zmx(&self, vendor: &str, part: &str) -> lensbench_core::Result<String> {
        let key = (vendor.to_string(), part.to_string());
        self.used.lock_ok().insert(key);
        self.cat.zmx(vendor, part)
    }
}

/// 未完の品は、同じメーカー・型番の普通の品（補足のカタログで補ったもの）があれば並べない
fn drop_filled(out: &mut Vec<Value>) {
    let done: std::collections::HashSet<(String, String)> = out
        .iter()
        .filter(|r| r["incomplete"] != json!(true))
        .map(|r| {
            (
                r["vendor"].as_str().unwrap_or_default().to_string(),
                r["part"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    out.retain(|r| {
        r["incomplete"] != json!(true)
            || !done.contains(&(
                r["vendor"].as_str().unwrap_or_default().to_string(),
                r["part"].as_str().unwrap_or_default().to_string(),
            ))
    });
}

/// 行に、同じメーカーのカタログの url_template・overlay を当て（ZMF・.zmx の玉にも）、種類が無ければ埋める
fn dress(row: &mut Value, cats: &[&lensbench_project::UserCatalog]) {
    use lensbench_catalog::spec::{apply_overlays, row_category, ItemKind};
    apply_overlays(row, cats);
    if row.get("category").is_none_or(Value::is_null) {
        let k = ItemKind::parse(row_category(row)).unwrap_or(ItemKind::Other);
        row["category"] = json!(k.as_str());
    }
}

/// 一覧（[`lenses`]）の行を、一覧の表・絞り込みに要る欄と、残り（[`lensbench_catalog::spec::REST_KEYS`]）に分ける。残りは JSON の文にして
/// 行の `rest` に入れるので、数万品を受け取る側は、残りを要る品だけ読めばよい（欄の木を作る手間が半分で済む）。
/// ユーザーカタログの品のファイル（`source.catalog`）は、行の `catalog`（`catalogs` の中の番号）でも引ける
pub fn split_rows(mut v: Value) -> Value {
    let mut split = Splitter::new(&v);
    for row in v["lenses"].as_array_mut().into_iter().flatten() {
        split.row(row);
    }
    v["catalogs"] = json!(split.files);
    v
}

/// [`split_rows`] の逆
fn join_rows(mut v: Value) -> Value {
    for row in v["lenses"].as_array_mut().into_iter().flatten() {
        join_row(row);
    }
    list(v["lenses"].take(), None)
}

fn join_row(row: &mut Value) {
    let Some(m) = row.as_object_mut() else {
        return;
    };
    m.remove("catalog");
    if let Some(Value::Object(rest)) = m
        .remove("rest")
        .and_then(|t| serde_json::from_str(t.as_str()?).ok())
    {
        m.extend(rest);
    }
}

/// 行を分ける（[`split_rows`]）ときの、ユーザーカタログのファイルの一覧（`catalogs`）
struct Splitter {
    files: Vec<String>,
    at: std::collections::HashMap<String, usize>,
}

impl Splitter {
    /// 分けた一覧 v の続きから（まだ分けていなければ空から）
    fn new(v: &Value) -> Splitter {
        let files: Vec<String> = v["catalogs"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| f.as_str().unwrap_or_default().to_string())
            .collect();
        let at = files.iter().cloned().zip(0..).collect();
        Splitter { files, at }
    }

    fn row(&mut self, row: &mut Value) {
        let Some(m) = row.as_object_mut() else {
            return;
        };
        let (rest, mut keep): (serde_json::Map<_, _>, serde_json::Map<_, _>) = std::mem::take(m)
            .into_iter()
            .partition(|(k, _)| lensbench_catalog::spec::REST_KEYS.contains(&k.as_str()));
        if let Some(f) = rest.get("source").and_then(|s| s["catalog"].as_str()) {
            let i = match self.at.get(f) {
                Some(i) => *i,
                None => {
                    self.files.push(f.to_string());
                    self.at.insert(f.to_string(), self.files.len() - 1);
                    self.files.len() - 1
                }
            };
            keep.insert("catalog".into(), json!(i));
        }
        keep.insert("rest".into(), json!(Value::Object(rest).to_string()));
        *m = keep;
    }
}

/// 一覧（[`lenses`]）を絞り込む（CLI catalog-search・serve の catalog_search）
pub fn search(
    paths: &[PathBuf],
    glass_dirs: &[PathBuf],
    q: &lensbench_catalog::spec::CatalogQuery,
) -> lensbench_core::Result<Value> {
    let mut v = lenses(paths, glass_dirs)?;
    if let Some(a) = v["lenses"].as_array_mut() {
        a.retain(|r| q.matches(&lensbench_catalog::spec::CatalogRow::new(r)));
    }
    Ok(v)
}

/// lensbench 形式のカタログの品の一覧。メーカーはカタログの `vendor`（無ければフォルダの名前）、型番は項目の名前。
/// 鏡・BS のブロック 1 つだけの項目は鏡・BS の品、ほかは玉（最初の玉の要約）。
/// `source` に組合せから参照するカタログのファイル（絶対パス）と項目
/// 読めたカタログも返す（overlay を当てるため）
fn user_items(
    path: &PathBuf,
    glass_dirs: &[PathBuf],
    lens_cat: &Refs,
) -> (Vec<Value>, Option<lensbench_project::UserCatalog>) {
    use lensbench_project::UserCatalog;
    let abs = vfs::canonicalize(path).unwrap_or_else(|_| path.clone());
    let Ok(txt) = lensbench_project::read_text(&abs) else {
        return (Vec::new(), None);
    };
    // ユーザーカタログでない .json（系のファイルなど）は飛ばす。品が無く overlay だけのカタログも読む
    let v: Value = match serde_json::from_str(&txt) {
        Ok(v) => v,
        Err(_) => return (Vec::new(), None),
    };
    if !v.get("items").is_some_and(Value::is_object)
        && !v.get("overlay").is_some_and(Value::is_object)
    {
        return (Vec::new(), None);
    }
    let folder = abs
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let cat = match UserCatalog::from_json(&txt) {
        Ok(c) => c,
        Err(e) => {
            return (
                vec![json!({
                    "vendor": folder, "part": abs.file_name().map(|s| s.to_string_lossy().into_owned()),
                    "error": e.to_string(),
                })],
                None,
            )
        }
    };
    let vendor = if cat.vendor.trim().is_empty() {
        folder
    } else {
        cat.vendor.clone()
    };
    // 品ごとの要約は独立（玉は 1 つ置いた系を作って見るので重い）。並列に作り、行は品の順のまま。
    // 読んだファイルの記録（一覧のキャッシュの読み直しの判定）はスレッドごとなので、品ごとに取って戻す
    let items: Vec<_> = cat.items.iter().collect();
    let rows = par::map(&items, |&(name, it)| {
        vfs::recording(|| user_item_row(&abs, &vendor, name, it, &cat, glass_dirs, lens_cat))
    });
    let rows = rows
        .into_iter()
        .map(|(row, read)| {
            vfs::record(&read);
            row
        })
        .collect();
    (rows, Some(cat))
}

/// カメラ・光源・ステージの品の行（[`user_item_row`]）: 種類・品の中身（`camera`・`light`・`stage`、カメラは引いた
/// センサ `sensor` と量子効率 `qe`）・品の中身から作った仕様
fn device_row(
    row: &mut Value,
    it: &lensbench_project::UserItem,
    cat: &lensbench_project::UserCatalog,
) {
    use lensbench_catalog::device;
    let (kind, mut specs) = match (it.camera(), it.light(), it.stage()) {
        (_, _, Some(st)) => {
            row["stage"] = json!(st);
            ("stage", device::stage_specs(st))
        }
        (Some(c), _, _) => {
            row["camera"] = json!(c);
            if let Ok(s) = c.sensor_spec(&cat.sensors) {
                row["sensor"] = json!(s);
            }
            if let Some(q) = device::qe_row(c, &cat.sensors) {
                row["qe"] = q;
            }
            ("camera", device::camera_specs(c, &cat.sensors))
        }
        (None, Some(l), _) => {
            row["light"] = json!(l);
            ("source", device::light_specs(l))
        }
        (None, None, None) => return,
    };
    for (k, v) in &it.specs {
        specs.insert(k.clone(), v.clone());
    }
    let m = row.as_object_mut().expect("rows are JSON objects");
    m.extend(
        json!({
            "kind": kind, "category": kind, "mirror": false, "efl": Value::Null,
            "diameter": Value::Null, "thickness": Value::Null,
            "elements": 0, "pieces": 0, "glasses": [], "placeable": false,
            "specs": specs,
        })
        .as_object()
        .expect("an object literal")
        .clone(),
    );
    if !it.title.is_empty() {
        row["title"] = json!(it.title);
    }
    if !it.notes.is_empty() {
        row["notes"] = json!(it.notes);
    }
}

/// lensbench 形式のカタログの品 1 つの行
fn user_item_row(
    abs: &std::path::Path,
    vendor: &str,
    name: &str,
    it: &lensbench_project::UserItem,
    cat: &lensbench_project::UserCatalog,
    glass_dirs: &[PathBuf],
    lens_cat: &Refs,
) -> Value {
    use lensbench_project::Block;
    let mut row = json!({
        "vendor": vendor,
        "part": name,
        "description": it.description,
        "source": { "catalog": abs.display().to_string(), "item": name },
    });
    if let Some(k) = it.kind {
        row["category"] = json!(k.as_str());
    }
    if !it.url.is_empty() {
        row["url"] = json!(it.url);
    }
    // CAD データ（STEP・図面）の公式 URL
    if !it.cad.is_empty() {
        row["cad"] = json!(it.cad);
    }
    if !it.specs.is_empty() {
        row["specs"] = json!(it.specs);
    }
    if !it.tags.is_empty() {
        row["tags"] = json!(it.tags);
    }
    if !it.source.is_empty() {
        row["spec_source"] = json!(it.source);
    }
    if !it.checked.is_empty() {
        row["checked"] = json!(it.checked);
    }
    // 枠付きの品の枠（置くと機構部品として付く）
    if let Some(f) = it.frame() {
        row["frame"] = json!(f.spec);
    }
    // 未完の品: 面が無く、足りない値（missing）を補うまで配置できない。分かっている径・厚さだけ並べる
    if it.is_incomplete() {
        let size = |k: &str| match it.specs.get(k) {
            Some(Value::Array(a)) => num(a.iter().filter_map(Value::as_f64).fold(0.0, f64::max)),
            Some(x) => x.as_f64().map_or(Value::Null, num),
            None => Value::Null,
        };
        let m = row.as_object_mut().expect("rows are JSON objects");
        m.extend(
            json!({
                "kind": "incomplete", "mirror": false, "efl": Value::Null,
                "diameter": size("diameter"), "thickness": size("thickness"),
                "elements": 0, "pieces": 0, "glasses": [],
                "incomplete": true, "missing": it.missing(),
            })
            .as_object()
            .expect("an object literal")
            .clone(),
        );
        if !it.title.is_empty() {
            row["title"] = json!(it.title);
        }
        if !it.notes.is_empty() {
            row["notes"] = json!(it.notes);
        }
        return row;
    }
    // カメラ・光源・ステージ: 面が無く、ブロックとしては置かない。品の中身から仕様を作る（specs に書いた値が先）
    if it.camera().is_some() || it.light().is_some() || it.stage().is_some() {
        device_row(&mut row, it, cat);
        return row;
    }
    let summary = match (it.mech(), it.blocks()) {
        // 機構部品: 面が無く寸法だけ
        (Some(m), []) => {
            let id = m
                .bores
                .iter()
                .map(|b| b.diameter)
                .fold(f64::INFINITY, f64::min);
            let len = if m.length > 0.0 {
                m.length
            } else {
                m.bores.iter().map(|b| b.z1).fold(0.0, f64::max)
                    - m.bores
                        .iter()
                        .map(|b| b.z0)
                        .fold(f64::INFINITY, f64::min)
                        .min(0.0)
            };
            Ok(json!({
                "kind": "mech", "mirror": false, "efl": Value::Null,
                "diameter": num(if m.outer_diameter > 0.0 { m.outer_diameter } else { id }),
                "thickness": num(len),
                "elements": 0, "pieces": 0, "glasses": [],
                "mech": m,
                "inner_diameter": num(id),
            }))
        }
        (
            _,
            [Block::Mirror {
                surface, off_axis, ..
            }],
        ) => {
            let r = surface.radius.unwrap_or_else(|| match surface.c {
                Some(c) if c != 0.0 => 1.0 / c,
                _ => 0.0,
            });
            let semi = match surface.semi {
                Some(lensbench_project::Semi::Value(v)) => v,
                _ => 0.0,
            };
            let (conic, coat) = (surface.conic, &surface.coating);
            let mut row = json!({
                "kind": "mirror", "mirror": true,
                "efl": num(if r == 0.0 { f64::INFINITY } else { -r / 2.0 }),
                "diameter": num(2.0 * semi), "thickness": 0.0,
                "elements": 0, "pieces": 0, "glasses": [],
                "radius": r, "conic": conic, "coat": coat,
            });
            // 軸外放物面鏡: 焦点距離は反射焦点距離 RFL（切り出しの中心から焦点まで）、軸外角は主光線の曲がる角
            let d = off_axis[0].hypot(off_axis[1]);
            if d > 0.0 {
                row["off_axis"] = json!(off_axis);
                let p = -r / 2.0;
                if conic == -1.0 && p != 0.0 {
                    row["efl"] = num(p + d * d / (4.0 * p));
                    row["off_axis_deg"] = num(2.0 * (d / (2.0 * p)).atan().to_degrees());
                }
            }
            Ok(row)
        }
        (_, [Block::Splitter { spec, .. }]) => {
            use lensbench_project::SplitForm;
            let (d, t, pieces) = match spec.form {
                SplitForm::Cube => (spec.size, spec.size, 2),
                // 六角柱: 径は入出力の面の一辺、厚さは口 A から B まで
                SplitForm::Hex => (spec.size, spec.length(), 2),
                SplitForm::Plate => (2.0 * spec.semi, spec.thickness, 1),
                SplitForm::Ideal => (2.0 * spec.semi, 0.0, 0),
            };
            let mut sp = serde_json::to_value(spec).unwrap_or_default();
            // 使い方の項目を除く（六角柱の分ける面の傾きは形なので残す）
            for k in ["ports", "arm", "angle"] {
                if k == "angle" && spec.form == SplitForm::Hex {
                    continue;
                }
                sp.as_object_mut().map(|m| m.remove(k));
            }
            Ok(json!({
                "kind": "splitter", "mirror": false,
                "efl": Value::Null, "diameter": num(d), "thickness": num(t),
                "elements": 0, "pieces": pieces,
                "glasses": if spec.glass.is_empty() { vec![] } else { vec![spec.glass.clone()] },
                "coat": spec.coat.as_deref().unwrap_or_default(), "splitter": sp,
            }))
        }
        (_, [Block::Prism { spec, .. }]) => {
            use lensbench_project::prism::PrismKind;
            let length = if spec.length > 0.0 {
                spec.length
            } else {
                spec.size
            };
            // 外形: 入口の幅（コーナーキューブは円の直径）と、光軸の向きの奥行き
            let (d, t) = match spec.kind {
                PrismKind::CornerCube => (
                    spec.size,
                    if spec.depth > 0.0 {
                        spec.depth
                    } else {
                        spec.size / std::f64::consts::SQRT_2
                    },
                ),
                _ => (spec.size.max(length), spec.size),
            };
            let mut pr = serde_json::to_value(spec).unwrap_or_default();
            // 品の使い方（mode）は残す（斜面から入る品の既定の retro を一覧に見せる）
            for k in ["roll", "offset", "order", "clip"] {
                pr.as_object_mut().map(|m| m.remove(k));
            }
            Ok(json!({
                "kind": "prism", "mirror": false,
                "efl": Value::Null, "diameter": num(d), "thickness": num(t),
                "elements": 0, "pieces": if spec.glass.is_empty() { 0 } else { 1 },
                "glasses": if spec.glass.is_empty() { vec![] } else { vec![spec.glass.clone()] },
                "coat": spec.coat, "prism": pr,
            }))
        }
        // 空気中の面の並びだけ（Jones 面の偏光子・波長板など）: 玉が無いので面から。ガラスのある面の
        // 並びは玉の要約へ回し、そこで「面の並びは空気中の面だけ」のエラーにする
        (_, [Block::Surfaces { surfaces, .. }])
            if surfaces.iter().all(|q| {
                q.medium
                    .as_ref()
                    .is_none_or(lensbench_project::MediumSpec::is_air)
            }) =>
        {
            let semi = surfaces
                .iter()
                .map(|q| q.semi.map_or(0.0, |x| x.value()))
                .fold(0.0, f64::max);
            Ok(json!({
                "kind": "surfaces", "mirror": false, "efl": Value::Null,
                "diameter": num(2.0 * semi),
                "thickness": surfaces.iter().map(|q| q.t).sum::<f64>(),
                "elements": 0, "pieces": 0, "surfaces": surfaces.len(), "glasses": [],
                "jones": surfaces.iter().any(|q| matches!(q.action, Some(lensbench_project::SurfAction::Jones { .. } | lensbench_project::SurfAction::Polarizer(_) | lensbench_project::SurfAction::Waveplate(_)))),
            }))
        }
        _ => user_lens_summary(abs, name, &it.glass_catalogs, glass_dirs, lens_cat),
    };
    match summary {
        Ok(Value::Object(m)) => row
            .as_object_mut()
            .expect("rows are JSON objects")
            .extend(m),
        Ok(_) => {}
        Err(e) => row["error"] = json!(String::from(e)),
    }
    row
}

/// lensbench 形式のカタログの玉の要約（項目を 1 つ置いた系を作って見る）。品がレンズカタログの玉
/// （`source: {vendor, part}`）を参照していれば、一覧のレンズカタログ（ZMF・.zmx）から引く
fn user_lens_summary(
    catalog: &std::path::Path,
    item: &str,
    glass_catalogs: &[String],
    glass_dirs: &[PathBuf],
    lens_cat: &Refs,
) -> lensbench_core::Result<Value> {
    let p = lensbench_project::Project::from_json(
        &json!({
            "glass_catalogs": glass_catalogs,
            "wavelengths": [{ "um": WL_D }],
            "aperture": { "type": "epd", "value": 1.0 },
            "fields": { "points": [[0.0, 0.0]] },
            "blocks": [
                { "type": "stop" },
                { "type": "air", "t": 1.0 },
                { "type": "import", "source": {"user": {"path": catalog.display().to_string(), "item": item}} },
                { "type": "air", "t": 10.0 },
            ],
        })
        .to_string(),
    )?;
    let env = lensbench_project::Env {
        step_files: None,
        base: catalog
            .parent()
            .map(|x| x.to_path_buf())
            .unwrap_or_default(),
        glass_dirs: glass_dirs.to_vec(),
        catalog: Some(&|v: &str, q: &str| lens_cat.zmx(v, q)),
    };
    let s = lensbench_project::expand(&p, &env, &lensbench_project::ExpandOpts::default())
        .map(|x| x.system)?;
    system_summary(&s, f64::NAN)
}

/// STEP のファイルを測る（CLI の `catalog-step`、serve の `catalog_step`）。`hold` は保つ素子の径の目安 [mm]、
/// `fold` は光軸を折る部品として測る（`hold` が要る）。測った値（[`lensbench_catalog::step::StepSize`]）に `file` を
/// 足したもの。読めなければ `file` と `error`
pub fn step_size(file: &std::path::Path, hold: Option<f64>, fold: bool) -> Value {
    let r = vfs::read(file)
        .map_err(lensbench_core::Error::io_at(file.display()))
        .and_then(|b| {
            // STEP の文字は ASCII（見出しのファイル名などに Latin-1 の文字が混じることがある）
            let text = String::from_utf8_lossy(&b);
            match (fold, hold) {
                (true, Some(h)) => lensbench_catalog::step::read_step_fold(&text, h),
                _ => lensbench_catalog::step::read_step(&text, hold),
            }
        });
    match r {
        Ok(s) => {
            let mut v = serde_json::to_value(&s).unwrap_or(Value::Null);
            v["file"] = json!(file.display().to_string());
            v
        }
        Err(e) => json!({ "file": file.display().to_string(), "error": String::from(e) }),
    }
}
