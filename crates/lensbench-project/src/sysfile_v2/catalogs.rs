//! 使ったガラスのカタログ（`catalogs`）: 保存ではカタログの名前とファイルの hash を残し（ガラスの式は書かない）、
//! 読むときにファイルを探してガラスを名前で引く。
//!
//! 保存では、このプロセスで読んだ AGF（[`glass::loaded_files`]）・既定のフォルダ（LENSBENCH_GLASSCAT）の順に、
//! 系のガラスと値が同じファイルを探して hash を書く。見つからなければ hash は空にし、注意を返す（[`unverified`]）。
//!
//! 読むときは渡したフォルダ（`glass_dirs`）・系ファイルのフォルダ・既定のフォルダ（LENSBENCH_GLASSCAT）・このプロセスで
//! 読んだ AGF の順に探し、最初に見つかったファイル（今のカタログ）を使う。hash が合うものを選ぶのではない。hash が
//! 書いたときと違えば注意を返し、hash が空なら値を確かめられないと注意を返す。見つからなければ誤り。
//!
//! 拡張の表に足した材料のカタログ（[`lensbench_core::usermaterial`]）はファイルより先に引き、hash は空にする（値は
//! モデルが決める。足していないプロセスでは見つからない誤り）。同じ名前のファイルもあれば、読むときに注意を返す
//! （ガラスの表を作る [`glass::load_catalogs_shared`] と同じ順）。
//!
//! 同梱のカタログ（[`glass::builtin`]、SCHOTT・OHARA）は、ファイルが見つからないときの最後の候補。保存では
//! 同梱のデータ（AGF の本文）の hash を書き、読むときはフォルダに無ければ同梱のものを使って注意を返す。

use super::CatalogRef;
use lensbench_core::glass::{self, Glass};
use lensbench_core::surface::Bire;
use lensbench_core::{vfs, LockExt, System};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

type Catalog = Arc<HashMap<String, Glass>>;

/// 系が使うガラス（名前 → 系のガラス）: 面の媒質、複屈折材の異常光、波長板の板、ゴーストの反射の媒質、コンフィグの表の
/// 材料の行（今のコンフィグで使わないガラスも、読んだ後にほかのコンフィグにするのに要る）
fn used(s: &System) -> BTreeMap<String, &Glass> {
    let mut out = BTreeMap::new();
    let mut add = |name: &str| {
        let n = name.trim();
        if let Some(g) = s.glasses.get(n) {
            out.insert(n.to_string(), g);
        }
    };
    for d in &s.surfaces {
        if d.is_coord_break() {
            continue;
        }
        if !d.is_mirror() && d.grin().is_none() {
            add(&d.mat.name());
            if matches!(d.bire, Some(Bire::In { .. })) {
                add(&Bire::e_name(&d.mat.name()));
            }
        }
        if let Some(r) = &d.retarder {
            for p in &r.plates {
                add(&p.material);
                add(&Bire::e_name(&p.material));
            }
        }
        if let Some(g) = &d.reflect {
            add(&g.mat);
        }
    }
    for r in s.configs().iter().flat_map(|c| &c.rows) {
        if r.is_material() {
            let bire = (s.surfaces.get(r.param.index()))
                .is_some_and(|d| matches!(d.bire, Some(Bire::In { .. })));
            for n in &r.names {
                add(n);
                if bire {
                    add(&Bire::e_name(n));
                }
            }
        }
    }
    out
}

/// ファイル名（拡張子を除く）が name の AGF か
fn is_catalog(p: &Path, name: &str) -> bool {
    p.extension().is_some_and(|x| x.eq_ignore_ascii_case("agf"))
        && p.file_stem()
            .is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(name))
}

/// カタログ name のファイルの候補（フォルダの順、各フォルダで最初のもの。その後にこのプロセスで読んだ AGF）
fn candidates(name: &str, dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for d in dirs {
        if let Ok(rd) = vfs::read_dir(d) {
            if let Some(p) = rd.into_iter().find(|p| is_catalog(p, name)) {
                out.push(p);
            }
        }
    }
    out.extend(
        glass::loaded_files()
            .into_iter()
            .filter(|p| is_catalog(p, name)),
    );
    let mut seen = Vec::new();
    out.retain(|p| {
        let k = vfs::canonicalize(p).unwrap_or_else(|_| p.clone());
        let new = !seen.contains(&k);
        seen.push(k);
        new
    });
    out
}

/// ファイルの中身の SHA-256（"sha256:…"）。更新時刻と大きさが同じなら覚えた値
pub(crate) fn file_hash(p: &Path) -> std::io::Result<String> {
    type Cache = HashMap<PathBuf, (vfs::PathStamp, String)>;
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
    if let Some((s, h)) = CACHE.lock_ok().as_ref().and_then(|c| c.get(p)) {
        if s.matches() {
            vfs::record_stamps(std::slice::from_ref(s));
            return Ok(h.clone());
        }
    }
    let (b, ps) = vfs::read_stamped(p)?;
    let hex: String = Sha256::digest(&b)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let h = format!("sha256:{hex}");
    if ps.is_valid() {
        let mut c = CACHE.lock_ok();
        let c = c.get_or_insert_with(HashMap::new);
        if c.len() > 256 {
            c.clear();
        }
        c.insert(p.to_path_buf(), (ps, h.clone()));
    }
    Ok(h)
}

/// 同梱のカタログ name の AGF の本文の hash（同じ中身の AGF ファイルの [`file_hash`] と同じ値）
fn builtin_hash(name: &str) -> Option<String> {
    glass::builtin::sha256(name).map(str::to_string)
}

/// 系のガラスと値が同じカタログ: ファイルか同梱のもの（None）
type Origin = (Option<PathBuf>, Catalog);

/// カタログの名前、系のガラスと値が同じカタログ（見つからなければ None）、そのカタログから使うガラスの名前
type Source = (String, Option<Origin>, Vec<String>);

/// 使ったカタログごとの [`Source`]
fn sources(s: &System) -> Vec<Source> {
    let mut by_cat: BTreeMap<String, Vec<(String, &Glass)>> = BTreeMap::new();
    for (n, g) in used(s) {
        by_cat.entry(g.catalog.clone()).or_default().push((n, g));
    }
    let dirs = glass::default_dirs();
    by_cat
        .into_iter()
        .map(|(cat, gs)| {
            let names: Vec<String> = gs.iter().map(|(n, _)| n.clone()).collect();
            let mut cands = glass::loaded_files()
                .into_iter()
                .filter(|p| is_catalog(p, &cat))
                .collect::<Vec<_>>();
            cands.extend(candidates(&cat, &dirs));
            // 名前@カタログ（同じ名前の別のガラスと分けた名前）はカタログの中の名前で比べる
            let same = |m: &Catalog| {
                gs.iter()
                    .all(|(n, g)| m.get(glass::base_name(n)) == Some(*g))
            };
            // 拡張の表に足した材料のカタログ（ファイルは無い。同梱のものと同じく None で、hash は空）
            if let Some(m) = lensbench_core::usermaterial::catalog(&cat) {
                let m: Catalog = Arc::new(m);
                let found = same(&m).then_some((None, m));
                return (cat, found, names);
            }
            let found = cands
                .into_iter()
                .find_map(|p| {
                    let m = glass::load_agf_shared(&p).ok()?;
                    same(&m).then_some((Some(p), m))
                })
                .or_else(|| {
                    let m = glass::builtin::catalog(&cat)?;
                    same(&m).then_some((None, m))
                });
            (cat, found, names)
        })
        .collect()
}

/// カタログの名前と、系のガラスと値が同じカタログ（`Some(None)` は同梱のもの）
type Ordered = (String, Option<Option<PathBuf>>);

/// 名前で引くと同じガラスになる並び: カタログ A のガラスを、前にあるカタログ B も持っていれば A を B の前へ
fn order(mut v: Vec<Source>) -> Vec<Ordered> {
    for _ in 0..v.len() * v.len() {
        let mut moved = false;
        'find: for a in 0..v.len() {
            for b in 0..a {
                let Some((_, mb)) = &v[b].1 else { continue };
                if v[a].2.iter().any(|n| mb.contains_key(n)) {
                    let x = v.remove(a);
                    v.insert(b, x);
                    moved = true;
                    break 'find;
                }
            }
        }
        if !moved {
            break;
        }
    }
    v.into_iter().map(|(n, f, _)| (n, f.map(|x| x.0))).collect()
}

/// 系のガラスを名前で引いて同じガラスになるカタログの名前の並び（プロジェクトの `glass_catalogs`）
pub(crate) fn names(s: &System) -> Vec<String> {
    order(sources(s)).into_iter().map(|x| x.0).collect()
}

/// 系ファイルの `catalogs`
pub(crate) fn refs(s: &System) -> lensbench_core::Result<Vec<CatalogRef>> {
    order(sources(s))
        .into_iter()
        .map(|(name, f)| {
            let hash = match f {
                Some(Some(p)) => {
                    file_hash(&p).map_err(lensbench_core::Error::io_at(p.display()))?
                }
                Some(None) => builtin_hash(&name).unwrap_or_default(),
                None => String::new(),
            };
            Ok(CatalogRef { name, hash })
        })
        .collect()
}

/// 系のガラスと値が同じファイルが見つからなかったカタログへの注意（`catalogs` の hash が空になり、読むときに値を
/// 確かめられない。.zmx の系を、元のカタログが無いところや違うところで系ファイルにしたとき）
pub(crate) fn unverified(s: &System) -> Vec<String> {
    sources(s)
        .into_iter()
        .filter(|x| x.1.is_none())
        .map(|(name, _, gs)| {
            format!(
                "no file of glass catalog {} has the same values as the system's glasses ({}); the system file records no hash for it, so the values can't be checked when it is read",
                name,
                gs.join(", ")
            )
        })
        .collect()
}

/// 系のガラスの元のカタログのファイル（見つかったものだけ。pickle で別のプロセスに渡す）
pub(crate) fn files(s: &System) -> Vec<PathBuf> {
    order(sources(s))
        .into_iter()
        .filter_map(|x| x.1.flatten())
        .collect()
}

/// `catalogs` のカタログをフォルダ dirs（とこのプロセスで読んだ AGF）から読み、名前 → ガラスの表にする（前の
/// カタログが先）。返すのは (ガラス, 注意)
pub(crate) fn load(
    refs: &[CatalogRef],
    dirs: &[PathBuf],
) -> lensbench_core::Result<(HashMap<String, Glass>, Vec<String>)> {
    let mut out: HashMap<String, Glass> = HashMap::new();
    let mut notes = Vec::new();
    for r in refs {
        let cands = candidates(&r.name, dirs);
        // 探す順で最初に見つかったもの（今のカタログ）を使う。無ければ同梱のもの
        let pick = cands.first().cloned();
        // 拡張の表に足した材料のカタログが先（値はモデルが決めるので hash は見ない）。同じ名前のファイルは使わない
        if let Some(g) = lensbench_core::usermaterial::catalog(&r.name) {
            if let Some(p) = &pick {
                notes.push(format!(
                    "glass catalog {} is a material catalog registered by an extension; the file of the same name ({}) is not used",
                    r.name,
                    p.display()
                ));
            }
            glass::merge_catalog(&mut out, &g, &r.name);
            continue;
        }
        if let (None, Some(g)) = (&pick, glass::builtin::catalog(&r.name)) {
            notes.push(format!(
                "glass catalog {} was not found in the folders; the built-in catalog is used (dispersion, thermal expansion and density only; no internal transmittance). Pass catalog folders with --glass-dir (CLI), glass_dirs (serve, Python) or LENSBENCH_GLASSCAT",
                r.name
            ));
            if !r.hash.is_empty() && builtin_hash(&r.name).as_deref() != Some(r.hash.as_str()) {
                notes.push(format!(
                    "glass catalog {} differs from when the file was saved (built-in catalog); the values are computed from the built-in catalog",
                    r.name
                ));
            }
            glass::merge_catalog(&mut out, &g, &r.name);
            continue;
        }
        let Some(p) = pick else {
            return Err(lensbench_core::Error::Invalid(format!(
                "glass catalog {} was not found{}",
                r.name,
                glass::DIRS_HINT
            ))
            .with_code(lensbench_core::error::code::GLASS_NOT_FOUND));
        };
        if r.hash.is_empty() {
            notes.push(format!(
                "glass catalog {} has no hash in the system file, so its values can't be checked; the values are computed from the current catalog ({})",
                r.name,
                p.display()
            ));
        } else if file_hash(&p).ok().as_deref() != Some(r.hash.as_str()) {
            notes.push(format!(
                "glass catalog {} differs from when the file was saved ({}); the values are computed from the current catalog",
                r.name,
                p.display()
            ));
        }
        let g = glass::load_agf_shared(&p).map_err(lensbench_core::Error::io_at(p.display()))?;
        glass::merge_catalog(&mut out, &g, &r.name);
    }
    Ok((out, notes))
}
