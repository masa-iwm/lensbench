//! 膜のモデル（`.lbcb` など）を共有の置き場から取る（配る版がリリースの大きさを抑えるため、膜のモデルを外したとき）。
//!
//! 膜ファイルのフォルダに目録 `lbcb-remote.json`（`{"version": 1, "files": {"<膜の名前>": "<中身の FNV-1a 64 の 16 進>"}}`）
//! を置くと、フォルダに無い膜のモデルを置き場（[`crate::store`]、品の STEP と同じ口）の鍵
//! `coat/<膜の名前>-<ハッシュ>.lbcb` から取り、キャッシュ（品の STEP のキャッシュの隣の `coat`）に置いて読む。
//! 中身のハッシュを確かめるので、作り直した膜は別の鍵になり、古いキャッシュを使わない。
//! 目録と置き場への上げは [`upload_dir`]、まとめて取ってフォルダに置くのは [`fetch_dir`]
//! （Python など、置き場を見ない使い方のため）。どちらも CLI のサブコマンドは置き場を持つ配る版の exe が足す。
use crate as cad;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use web_time::Instant;

/// 目録のファイル名
pub const INDEX: &str = "lbcb-remote.json";

/// 中身のハッシュ（FNV-1a 64 の 16 進）
pub fn hash_hex(b: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for x in b {
        h ^= *x as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// 置き場の鍵
pub fn key_of(name: &str, hash: &str) -> String {
    format!("coat/{name}-{hash}.lbcb")
}

/// 目録（膜の名前、ハッシュ）。無ければ空
pub fn read_index(dir: &Path) -> lensbench_core::Result<Vec<(String, String)>> {
    read_index_file(&dir.join(INDEX))
}

/// 目録のファイルを読む（膜の名前、ハッシュ）。無ければ空
pub fn read_index_file(p: &Path) -> lensbench_core::Result<Vec<(String, String)>> {
    if !p.is_file() {
        return Ok(Vec::new());
    }
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?)
            .map_err(|e| format!("{}: {e}", p.display()))?;
    let mut out = Vec::new();
    for (k, h) in v["files"].as_object().into_iter().flatten() {
        let h = h.as_str().unwrap_or("");
        if h.len() == 16
            && h.bytes().all(|c| c.is_ascii_hexdigit())
            && !k.contains(['/', '\\', ':'])
        {
            out.push((k.clone(), h.to_ascii_lowercase()));
        }
    }
    Ok(out)
}

/// キャッシュのフォルダ
pub fn cache_dir() -> PathBuf {
    crate::cache::cad_cache_dir().join("coat")
}

/// 1 つ取る（キャッシュにあればそれ）。ハッシュが合わなければ誤り
pub fn fetch(
    store: Option<&cad::Store>,
    name: &str,
    hash: &str,
) -> lensbench_core::Result<PathBuf> {
    let dir = cache_dir();
    let path = dir.join(format!("{name}-{hash}.lbcb"));
    if path.is_file() {
        return Ok(path);
    }
    let s = store.ok_or("the store of coating models is not set up")?;
    let key = key_of(name, hash);
    let b = s
        .get_raw(&key)?
        .ok_or_else(|| format!("no model of coating {name} in the store ({key})"))?;
    if hash_hex(&b) != hash {
        return Err(format!("the store's coating {name} doesn't match the index ({key})").into());
    }
    cad::write_cache(&dir, &path, &b)?;
    Ok(path)
}

/// [`lensbench_core::coating::set_remote_loader`] に渡す口。目録に無い膜は None、取れなければその理由（初回だけ stderr
/// にも出す）。取れなかった膜は [`RETRY`] の間は取り直さない
pub fn remote_loader(dir: &Path, coat: &str) -> Result<Option<PathBuf>, String> {
    static MISSES: Mutex<BTreeMap<String, (Instant, String)>> = Mutex::new(BTreeMap::new());
    let misses = || MISSES.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(idx) = read_index(dir) else {
        return Ok(None);
    };
    let Some((name, hash)) = idx.iter().find(|(n, _)| n.eq_ignore_ascii_case(coat)) else {
        return Ok(None);
    };
    let k = key_of(name, hash);
    let missed = misses().get(&k).cloned();
    if let Some((at, why)) = &missed {
        if at.elapsed() < RETRY {
            return Err(why.clone());
        }
    }
    fetch(cad::store().as_ref(), name, hash)
        .map(Some)
        .map_err(|e| {
            let e = e.to_string();
            if missed.is_none() {
                eprintln!("the model of coating {name} can't be fetched: {e}");
            }
            misses().insert(k, (Instant::now(), e.clone()));
            e
        })
}

/// 取れなかった膜を取り直すまでの時間（つながらない間、系を読むたびに待たせない）
const RETRY: Duration = Duration::from_secs(60);

/// [`lensbench_core::coating::set_remote_lister`] に渡す口: フォルダの目録の膜の名前（読めなければ空）
pub fn remote_names(dir: &Path) -> Vec<String> {
    read_index(dir)
        .unwrap_or_default()
        .into_iter()
        .map(|(n, _)| n)
        .collect()
}

/// 膜のモデルを置き場から取れるようにし、膜の欄の候補に置き場の膜を出す（CLI・serve・GUI の起動時）
pub fn install() {
    lensbench_core::coating::set_remote_loader(remote_loader);
    lensbench_core::coating::set_remote_lister(remote_names);
}

/// フォルダの `.lbcb` の目録を作り（`out`、省略でフォルダの `lbcb-remote.json`）、置き場に無いものを上げる
/// （dry_run なら上げない）。今の目録にあってフォルダに `.lbcb` が無い膜は、目録にそのまま残す（"kept"。
/// 全部を手元に取らずに 1 膜だけ足す・作り直すため）。返すのは（膜、鍵、"uploaded"・"exists"・"dry_run"・"kept"・"error"、誤り）
pub fn upload_dir(
    dir: &Path,
    out: Option<&Path>,
    store: Option<&cad::Store>,
    dry_run: bool,
) -> lensbench_core::Result<Vec<(String, String, &'static str, String)>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(lensbench_core::Error::io_at(dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("lbcb"))
        })
        .collect();
    files.sort();
    let out = out
        .map(Path::to_path_buf)
        .unwrap_or_else(|| dir.join(INDEX));
    let mut index = serde_json::Map::new();
    let mut rows = Vec::new();
    let present: std::collections::HashSet<String> = files
        .iter()
        .map(|f| {
            f.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string()
        })
        .collect();
    for (name, h) in read_index_file(&out)? {
        if !present.contains(&name) {
            rows.push((name.clone(), key_of(&name, &h), "kept", String::new()));
            index.insert(name, serde_json::Value::String(h));
        }
    }
    for f in files {
        let name = f
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let b = std::fs::read(&f).map_err(lensbench_core::Error::io_at(f.display()))?;
        let h = hash_hex(&b);
        let key = key_of(&name, &h);
        index.insert(name.clone(), serde_json::Value::String(h));
        let r = if dry_run {
            Ok("dry_run")
        } else {
            match store {
                None => Err("no store (LENSBENCH_CAD_STORE)".into()),
                Some(s) => s.has(&key).and_then(|has| {
                    if has {
                        Ok("exists")
                    } else {
                        s.put(&key, &b).map(|_| "uploaded")
                    }
                }),
            }
        };
        rows.push(match r {
            Ok(st) => (name, key, st, String::new()),
            Err(e) => (name, key, "error", String::from(e)),
        });
    }
    let text = serde_json::to_string_pretty(&serde_json::json!({ "version": 1, "files": index }))
        .map_err(|e| e.to_string())?;
    std::fs::write(&out, text + "\n").map_err(lensbench_core::Error::io_at(out.display()))?;
    Ok(rows)
}

/// 目録の膜のモデルをすべて取り、フォルダに `<膜>.lbcb` として置く（あるものは飛ばす）。
/// 返すのは（膜、"fetched"・"exists"・"error"、誤り）
pub fn fetch_dir(
    dir: &Path,
    store: Option<&cad::Store>,
) -> lensbench_core::Result<Vec<(String, &'static str, String)>> {
    let idx = read_index(dir)?;
    if idx.is_empty() {
        return Err(format!("no index {INDEX} in {}", dir.display()).into());
    }
    let mut rows = Vec::new();
    for (name, hash) in idx {
        let dst = dir.join(format!("{name}.lbcb"));
        if dst.is_file() {
            rows.push((name, "exists", String::new()));
            continue;
        }
        let r = fetch(store, &name, &hash).and_then(|p| {
            std::fs::copy(&p, &dst)
                .map(|_| ())
                .map_err(lensbench_core::Error::io_at(dst.display()))
        });
        rows.push(match r {
            Ok(()) => (name, "fetched", String::new()),
            Err(e) => (name, "error", String::from(e)),
        });
    }
    Ok(rows)
}
