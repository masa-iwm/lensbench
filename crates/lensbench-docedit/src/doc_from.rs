//! プロジェクトの .json（ブロックで書いた系）を組合せにする（文書モデルの 1 段目）。
//! 読めるプロジェクトは全部開く（組合せの欄で書けないブロックは、ブロックのまま持つ要素に）。往復で元と同じになるかは
//! 試験が確かめる（実行のたびに比べない）。.zmx は zmx ブロック 1 つのプロジェクトにして、作り直した系が元の系と
//! 同じときだけ組合せにする（文書モデルの 2 段目）

use crate::elem::prelude::*;
use crate::sys_parts::SysParts;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::elem::{Block, ElemKind, SurfKind, SurfRow};
use crate::sysset::ApertureKind;
use lensbench_project::{FieldsSpec, Project};

type R<T> = Result<T, String>;

/// .zmx・システムファイルを組合せにできなかった理由。どの段で止まったかを持つ（1 回の読込で決める）
#[derive(Debug, Clone, PartialEq)]
pub enum OpenErr {
    /// 系として読めない。config は読めなかった構成（マルチコンフィグの 2 番目以降の構成だけ読めないとき）
    Load { text: String, config: Option<usize> },
    /// 読めるが、組合せで同じ系を書けない
    Combo(String),
}

impl OpenErr {
    /// 段の名前（下書きの Worker の答えの `stage`）
    pub fn stage(&self) -> &'static str {
        match self {
            OpenErr::Load { .. } => "load",
            OpenErr::Combo(_) => "combo",
        }
    }
}

impl std::fmt::Display for OpenErr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenErr::Load { text, .. } | OpenErr::Combo(text) => f.write_str(text),
        }
    }
}

fn load_err(e: impl std::fmt::Display) -> OpenErr {
    OpenErr::Load {
        text: e.to_string(),
        config: None,
    }
}

/// マルチコンフィグの .zmx の文の行（op は MCOM・LTTL）を、行ごとの 構成の番号 → 文 に（構成の番号が戻れば次の行）。
/// 文は引用符の対の中（空白もそのまま）、引用符が無ければ最初の語。行は「op 0 構成 文 数の欄…」
fn zmx_text_rows(txt: &str, op: &str, n: usize) -> Vec<BTreeMap<usize, String>> {
    let mut out: Vec<BTreeMap<usize, String>> = Vec::new();
    let mut last = usize::MAX;
    for line in txt.lines() {
        let Some(r) = line.trim_start().strip_prefix(op) else {
            continue;
        };
        if !r.starts_with(char::is_whitespace) {
            continue;
        }
        let mut r = r.trim_start();
        let mut num = || -> Option<i64> {
            let e = r.find(char::is_whitespace).unwrap_or(r.len());
            let v = r[..e].parse().ok();
            r = r[e..].trim_start();
            v
        };
        let (Some(_), Some(cfg)) = (num(), num()) else {
            continue;
        };
        if cfg < 1 || cfg as usize > n {
            continue;
        }
        let k = cfg as usize;
        if out.is_empty() || k <= last {
            out.push(BTreeMap::new());
        }
        last = k;
        let text = match r.strip_prefix('"') {
            Some(q) => q.split('"').next().unwrap_or(""),
            None => r.split_whitespace().next().unwrap_or(""),
        };
        let text = text.trim();
        if let Some(m) = out.last_mut().filter(|_| !text.is_empty()) {
            m.insert(k, text.to_string());
        }
    }
    out
}

/// マルチコンフィグの .zmx の文の行を文書 q に: 題名（LTTL）は構成（状態）の名前に（空・重なる題名は「Config k」のまま）。
/// コメントの行（MCOM）は構成ごとの文のコメント行にして返す（マルチコンフィグの表の見え方）。読めなければ何もしない
fn zmx_text_rows_into(q: &mut Project, f: &Path, n: usize) -> Vec<crate::elem::McComment> {
    let Ok(txt) = lensbench_core::glass::read_text(f) else {
        return Vec::new();
    };
    let mut comments: Vec<crate::elem::McComment> = zmx_text_rows(&txt, "MCOM", n)
        .into_iter()
        .map(|m| crate::elem::McComment {
            base: String::new(),
            values: m
                .into_iter()
                .map(|(k, v)| (format!("Config {k}"), v))
                .collect(),
        })
        .collect();
    if let Some(titles) = zmx_text_rows(&txt, "LTTL", n).into_iter().next() {
        for (k, title) in titles {
            let from = format!("Config {k}");
            let to = title.trim();
            let taken = |n: &str| q.states.iter().any(|s| s.name == n);
            if to.is_empty() || to == from || taken(to) || !taken(&from) {
                continue;
            }
            let op = lensbench_project::doc_ops::DocOp::RenameState {
                state: from.clone(),
                to: to.to_string(),
            };
            let Ok(r) = lensbench_project::doc_ops::apply(q, &[op]) else {
                continue;
            };
            *q = r;
            for c in &mut comments {
                if let Some(x) = c.values.remove(&from) {
                    c.values.insert(to.to_string(), x);
                }
            }
        }
    }
    comments
}

/// マルチコンフィグの .zmx の構成ごとの系。読めない構成があれば、その番号を付けた誤り
fn load_each_config(
    f: &Path,
    lo: &lensbench_formats::zmx::LoadOptions,
) -> Result<
    (
        Vec<lensbench_core::System>,
        Vec<lensbench_core::vfs::PathStamp>,
    ),
    OpenErr,
> {
    let (res, stamps) = lensbench_core::vfs::recording_stamps(|| {
        let raw =
            lensbench_core::vfs::read(f).map_err(|e| load_err(format!("{}: {e}", f.display())))?;
        let txt = lensbench_core::glass::decode_text(&raw);
        let n = lensbench_formats::zmx::parse_text(&txt)
            .map_err(load_err)?
            .configurations();
        // 構成をまとめて 1 回で読む（構成ごとに読むと文の解析を構成の数だけ繰り返す）。読めない構成があれば、どれかを
        // 1 つずつ読んで確かめる
        let all: Vec<usize> = (1..=n).collect();
        if let Ok(v) = lensbench_formats::zmx::load_configs_text(&txt, f, lo, &all) {
            return Ok(v);
        }
        (1..=n)
            .map(|k| {
                lensbench_formats::zmx::load_configs_text(&txt, f, lo, &[k])
                    .map(|mut v| v.remove(0))
                    .map_err(|e| {
                        if n > 1 {
                            OpenErr::Load {
                                text: format!("configuration {k} of {n}: {e}"),
                                config: Some(k),
                            }
                        } else {
                            load_err(e)
                        }
                    })
            })
            .collect()
    });
    Ok((res?, stamps))
}

/// .zmx・システムファイルを、まるごと取り込む zmx ブロック 1 つの開く文書（[`crate::doc_open::open`] の形）にする
/// （書ければ要素に分ける）と、マルチコンフィグの .zmx のコメント行。マルチコンフィグの .zmx は構成ごとの状態「Config k」を持つ
/// （書ければ構成 1 で要素に分け、構成ごとの違いを状態の値に。題名は状態の名前に）。プロジェクトで書けない設定があり、
/// 作り直した系が元（マルチコンフィグなら構成ごと）と違えば誤り。誤りは読めなかったか（[`OpenErr::Load`]）、書けないか
pub fn zmx_doc(
    f: &Path,
    glass_dirs: &[PathBuf],
    lens_catalogs: &[PathBuf],
) -> Result<(Project, Vec<crate::elem::McComment>), OpenErr> {
    // 組合せの系は一時のフォルダに書いて読むので、パスは作業フォルダから絶対にしておく
    let f = &absolute(f);
    let o = lensbench_project::open::OpenSpec {
        glass_dirs,
        lens_catalogs,
        cfg: 1,
        ..Default::default()
    };
    let s = lensbench_project::open::open(f, &o)
        .map_err(load_err)?
        .system;
    // マルチコンフィグの .zmx は構成ごとの系（表で書けない構成も、ファイルの構成ごとに読む）
    let is_zmx = f.extension().is_some_and(|x| x.eq_ignore_ascii_case("zmx"));
    let (cfgs, cfg_stamps) = if is_zmx {
        let lo = lensbench_formats::zmx::LoadOptions {
            cfg: 1,
            catalog_dirs: glass_dirs.to_vec(),
            ..Default::default()
        };
        load_each_config(f, &lo)?
    } else {
        let v = match s.configs().map(|c| c.n) {
            Some(n) => (1..=n)
                .map(|k| {
                    s.config(k).map_err(|e| OpenErr::Load {
                        text: format!("configuration {k} of {n}: {e}"),
                        config: Some(k),
                    })
                })
                .collect::<Result<_, _>>()?,
            None => vec![s.clone()],
        };
        (v, Vec::new())
    };
    let mut q = written(f, &s, &cfgs, &cfg_stamps, glass_dirs).map_err(OpenErr::Combo)?;
    let mut comments = Vec::new();
    if is_zmx && cfgs.len() > 1 {
        comments = zmx_text_rows_into(&mut q, f, cfgs.len());
    }
    Ok((q, comments))
}

/// 読めた系 s（マルチコンフィグなら構成ごとの系 cfgs）を開く文書にする。同じ系を書けなければ誤り
fn written(
    f: &Path,
    s: &lensbench_core::System,
    cfgs: &[lensbench_core::System],
    cfg_stamps: &[lensbench_core::vfs::PathStamp],
    glass_dirs: &[PathBuf],
) -> R<Project> {
    // ブロックのパスはファイルの名前だけ（プロジェクトの相対パスはフォルダ base から）
    let name = f.file_name().ok_or("no file name")?.to_string_lossy();
    let p = lensbench_project::zmx_project(cfgs, &name)?;
    let base = f.parent().unwrap_or(Path::new(""));
    // 書ける .zmx は要素に分ける（変更は中身へ）。書けなければ .zmx をまるごと取り込む
    // マルチコンフィグは構成 1 で分け、構成ごとの違いを状態の値に（書けなければ構成の番号を状態で変える取り込み）
    let c = if cfgs.len() == 1 {
        crate::split::split(s, &p, base, glass_dirs)
    } else {
        crate::split::split_configs(cfgs, &p, base, glass_dirs)
    };
    if let Some(q) = c {
        return Ok(q);
    }
    let q = lensbench_project::Project::from_json(&p.to_string())?;
    let env = lensbench_project::Env::in_dir(base, glass_dirs, None);
    let names: Vec<Option<String>> = if cfgs.len() == 1 {
        vec![None]
    } else {
        q.state_names()
            .into_iter()
            .map(|n| Some(n.to_string()))
            .collect()
    };
    // 構成ごとの展開で同じ .zmx の同じ構成を読み直さない（マルチコンフィグの .zmx は構成の数の 2 乗の読み直しになっていた）
    let cache = lensbench_project::SourceCache::default();
    if cfgs.len() > 1 {
        // 構成ごとの系はもう読んである（[`load_each_config`]）。展開のガラスのフォルダが読んだときと違えば
        // 展開は読み直すので、下の検査はガラスの解決の違いも拾う
        for (k, sk) in cfgs.iter().enumerate() {
            cache.put_file(f, k + 1, glass_dirs, sk, cfg_stamps);
        }
    }
    let opts = lensbench_project::ExpandOpts {
        cache: Some(&cache),
        ..Default::default()
    };
    for (sk, n) in cfgs.iter().zip(&names) {
        let qk = match n {
            Some(n) => q.with_state(n)?,
            None => q.clone(),
        };
        let t = lensbench_project::expand(&qk, &env, &opts)
            .map_err(|e| e.to_string())?
            .system;
        lensbench_project::same_system(sk, &t).map_err(|e| match n {
            Some(n) => format!("{n}: {e}"),
            None => e.to_string(),
        })?;
    }
    crate::doc_open::open(&p, base)
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn f(v: &Value, d: f64) -> f64 {
    v.as_f64().unwrap_or(d)
}

fn arr<const N: usize>(v: &Value) -> [f64; N] {
    std::array::from_fn(|i| f(&v[i], 0.0))
}

/// 状態で OFF にするときの残し方（`off`）を、ブロックの `off` へ移す。基本で ON のブロックで、OFF にする状態が
/// 全部同じ残し方を書いているときだけ（系は変わらない。組合せは残し方を要素に持つ）
/// 読む前の整え（gui を外す・相対パスを絶対に・空気を補う・状態の off をブロックへ）。
/// 往復で比べる試験も同じ形から比べる
pub fn prepare(v: &Value, base: &Path) -> Value {
    let mut v = v.clone();
    if let Some(o) = v.as_object_mut() {
        o.remove("gui");
    }
    // 組合せは作業用のフォルダで系を作るので、相対パスは絶対パスに
    lensbench_project::doc_ops::absolutize(&mut v, base);
    fill_air(&mut v["blocks"]);
    move_state_off(&mut v);
    v
}

pub(crate) fn move_state_off(v: &mut Value) {
    let Some(sts) = v["states"].as_array().cloned() else {
        return;
    };
    let ids: BTreeSet<String> = sts
        .iter()
        .filter_map(|s| s["set"].as_object())
        .flat_map(|m| {
            m.iter()
                .filter(|(_, x)| x.get("off").is_some())
                .map(|(k, _)| k.clone())
        })
        .collect();
    for id in ids {
        let offs: Vec<Option<&Value>> = sts
            .iter()
            .filter_map(|s| s["set"].get(&id))
            .filter(|x| x["on"] == false)
            .map(|x| x.get("off"))
            .collect();
        let Some(Some(mode)) = offs.first().cloned() else {
            continue;
        };
        let mode = mode.clone();
        if offs.iter().any(|o| *o != Some(&mode)) {
            continue;
        }
        let Some(b) = find_block(&mut v["blocks"], &id) else {
            continue;
        };
        if b["on"] == false || b.get("off").is_some_and(|o| *o != mode) {
            continue;
        }
        b["off"] = mode;
        for st in v["states"].as_array_mut().into_iter().flatten() {
            if let Some(x) = st
                .get_mut("set")
                .and_then(|s| s.get_mut(&id))
                .and_then(Value::as_object_mut)
            {
                x.remove("off");
            }
        }
    }
}

/// 間に空気の無い要素の間（最上位と群の中）に空気 0 を入れる（間の空気 0 は書かないのと同じ）
fn fill_air(bs: &mut Value) {
    let Some(a) = bs.as_array_mut() else { return };
    let solid = |b: &Value| b["type"] != "air";
    let mut k = 1;
    while k < a.len() {
        if solid(&a[k - 1]) && solid(&a[k]) {
            a.insert(k, json!({ "type": "air", "t": 0.0 }));
        }
        k += 1;
    }
    for b in a.iter_mut().filter(|b| b["type"] == "group") {
        fill_air(&mut b["blocks"]);
    }
}

fn find_block<'a>(bs: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    fn has(b: &Value, id: &str) -> bool {
        b["id"] == id
            || lensbench_project::BLOCK_LISTS.iter().any(|k| {
                b.pointer(k)
                    .and_then(Value::as_array)
                    .is_some_and(|a| a.iter().any(|x| has(x, id)))
            })
    }
    let b = bs.as_array_mut()?.iter_mut().find(|b| has(b, id))?;
    if b["id"] == id {
        return Some(b);
    }
    let k = lensbench_project::BLOCK_LISTS.into_iter().find(|k| {
        b.pointer(k)
            .and_then(Value::as_array)
            .is_some_and(|a| a.iter().any(|x| has(x, id)))
    })?;
    find_block(b.pointer_mut(k)?, id)
}

/// 系の値（波長・開口・視野・物体距離など）を v から c へ
/// 基本の系の値 base の上に、プロジェクトの系の値の JSON v（`put_settings` の形）を読んだもの
pub(crate) fn snap_from(base: &crate::sysset::SysSnap, v: &Value) -> R<crate::sysset::SysSnap> {
    let mut t = crate::sys_doc::SysDoc::blank();
    t.apply_snap(base);
    // 系の値の項目だけのプロジェクトとして型で読む（項目ごとに読み分けない）
    let mut v = v.clone();
    v["blocks"] = json!([]);
    let p: Project = serde_json::from_value(v).map_err(|e| e.to_string())?;
    let sys = t.sys_mut();
    sys.wavelengths = p.wavelengths;
    sys.primary = p.primary;
    sys.aperture = p.aperture;
    if sys.aperture.kind == ApertureKind::Float {
        sys.aperture.value = 0.0;
    }
    sys.apodization = p.apodization;
    sys.object_distance = p.object_distance;
    sys.telecentric = p.telecentric;
    sys.aiming = p.aiming;
    // 視野の条件の面は下書きの文字で持つ（系の値には持たない）
    sys.fields = FieldsSpec {
        solve: None,
        ..p.fields.clone()
    };
    t.field_solve = crate::sys_doc::draft_of(p.fields.solve);
    t.set_afocal(p.afocal.then_some(p.afocal_unit));
    t.sys_mut().environment = p.environment;
    Ok(t.snap())
}

/// 分岐のある BS のブロック（口の先 ports を持つ）
pub fn is_branched_bs(b: &Value) -> bool {
    b["type"] == "splitter" && b.get("ports").is_some()
}

/// 要素の下書き: ブロック 1 つ（[`crate::elem::ElemEdit::out_block`] の JSON）を欄の形にしたものと、欄で書けない
/// か（書けなければブロックをそのまま持ち、種類は [`ElemKind::Raw`]）
pub fn draft_of(b: &Value) -> R<(Block, bool)> {
    let b: Block = serde_json::from_value(b.clone()).map_err(|e| e.to_string())?;
    elem_or_raw(&b)
}

/// 欄で書けるブロックか（[`draft_of`] の 2 つ目が偽。ブロックを JSON にして比べるので重い。中身に書く・書き出すとき
/// だけ）
pub fn fits_fields(b: &Block) -> bool {
    serde_json::to_value(b)
        .ok()
        .and_then(|v| draft_of(&v).ok())
        .is_some_and(|d| !d.1)
}

/// 要素の下書きのブロック（[`draft_of`] のブロック）
pub fn block_of(b: &Value) -> R<Block> {
    draft_of(b).map(|d| d.0)
}

/// [`block_of`] を型のブロックから。欄の形に書き直すのは .zmx の範囲の取り込みと面の並びだけで、ほかの種類は下書きが
/// 元のブロックと同じなので、JSON にして比べずにそのまま返す（系を組むたびに経路の全部のブロックを見る所で、
/// 面の多い系では JSON の比べが重い）
pub fn draft_block(b: Block) -> R<Block> {
    use lensbench_project::ImportSource;
    let rewrites = matches!(
        b,
        Block::Import {
            source: ImportSource::File(_),
            ..
        } | Block::Surfaces { .. }
    );
    if rewrites {
        let v = serde_json::to_value(&b).map_err(|e| e.to_string())?;
        return block_of(&v);
    }
    // 欄の名前に開けない面の上書きは、block_of と同じく誤り
    for e in b.faces().map_or(&[][..], |f| &f.surface_edits) {
        let v = serde_json::to_value(e).map_err(|e| e.to_string())?;
        crate::face_items::edit_items(&v)?;
    }
    Ok(b)
}

/// 要素のブロック 1 つ。組合せの欄で同じブロックを書けなければ、ブロックをそのまま持つ要素に
fn elem_or_raw(b: &Block) -> R<(Block, bool)> {
    // 面の上書きはブロックの中身と比べずに、要素のブロックへ戻す
    let mut b = b.clone();
    let es = b
        .faces_mut()
        .map(|f| std::mem::take(&mut f.surface_edits))
        .unwrap_or_default();
    // 欄の名前に開けるか（開けない上書きは組合せで書けない）
    for e in &es {
        let v = serde_json::to_value(e).map_err(|e| e.to_string())?;
        crate::face_items::edit_items(&v)?;
    }
    let (mut p, raw) = to_fields(&b);
    if !es.is_empty() {
        match p.faces_mut() {
            Some(f) => f.surface_edits = es,
            None => return Err("surface_edits on a block without faces".into()),
        }
    }
    Ok((p, raw))
}

/// 要素の下書き: 欄の値を書き戻すと元と同じブロック（id は比べない）になるなら欄の要素、ならなければブロックを
/// そのまま持つ要素（2 つ目が真）。ブロックを JSON にして比べるので重い（下書きを作るときだけ）
fn to_fields(b: &Block) -> (Block, bool) {
    let same = |p: &Block| -> bool {
        let one = |v: Value| -> Option<Value> {
            let mut v = v;
            v.as_object_mut()?.remove("id");
            let x: Block = serde_json::from_value(v).ok()?;
            let mut x = serde_json::to_value(x).ok()?;
            norm(&mut x);
            Some(x)
        };
        let a = one(serde_json::to_value(b).unwrap_or_default());
        a.is_some()
            && a == one(serde_json::to_value(crate::elem::fields_out(p)).unwrap_or_default())
    };
    match elem(b) {
        // BS は欄で書けない項目もブロックに残して持つ（口の先の並びもブロックの `ports` のまま）
        Some(p) if p.kind() == ElemKind::Splitter || same(&p) => (p, false),
        _ => (b.clone(), true),
    }
}

/// 要素のブロック 1 つを欄の要素に（欄の形に書き直す所だけ書き直す）。欄で持てない形なら None
fn elem(b: &Block) -> Option<Block> {
    use lensbench_project::{ImportSource, LensSource};
    match b {
        Block::Lens {
            source: LensSource::Surfaces { surfaces },
            ..
        } => {
            // 玉の中の面は欄の面か座標ブレーク（Jones などの面は面の表に書き戻せないので、ブロックのまま）
            let fits = surfaces.len() >= 2
                && surfaces.iter().all(|s| {
                    let r = row(&serde_json::to_value(s).unwrap_or_default());
                    matches!(
                        r.kind,
                        crate::elem::SurfKind::Standard | crate::elem::SurfKind::Coordbrk
                    )
                });
            fits.then(|| b.clone())
        }
        Block::Import {
            source: ImportSource::File(_),
            ..
        } => {
            let mut p = b.clone();
            // 名前と同じ id は持たない（書き出すときに名前を id にする）
            p.with_zgroups(|gs| {
                for g in gs.iter_mut().filter(|g| g.id == g.name.trim()) {
                    g.id.clear();
                }
            });
            Some(p)
        }
        Block::Surfaces { .. } if crate::row_view::ap_shape(b).is_none() => {
            // 面は既定の値を書かない形に（型で読み直したプロジェクトは既定の値も書く）
            let mut p = b.clone();
            let rows = p.surf_rows();
            p.set_surf_rows(&rows);
            Some(p)
        }
        Block::Group { .. }
        | Block::Join { .. }
        | Block::Air { .. }
        | Block::Detector(_)
        | Block::Pass { .. } => None,
        _ => Some(b.clone()),
    }
}

/// 面 1 つ（欄の無い SurfSpec の値は more に持つ。書き戻すと同じ面になる）
pub(crate) fn row(x: &Value) -> SurfRow {
    let mut r = SurfRow {
        radius: match (x.get("radius"), x.get("c")) {
            (Some(v), _) => f(v, 0.0),
            (None, Some(c)) => crate::split::radius_of(f(c, 0.0)),
            _ => 0.0,
        },
        conic: f(&x["conic"], 0.0),
        t: f(&x["t"], 0.0),
        ..SurfRow::default()
    };
    // 半直径が無いのは自動
    (r.semi, r.semi_auto) = match &x["semi"] {
        Value::Null => (0.0, true),
        v => (f(v, 0.0), v == "auto"),
    };
    // 欄で持つ項目（媒質は名前か数だけ、働きは Jones・偏光子・波長板だけ）
    let mut used = vec!["radius", "c", "conic", "t", "semi"];
    match &x["medium"] {
        Value::String(g) => {
            r.glass = g.clone();
            used.push("medium");
        }
        Value::Number(n) => {
            r.glass = n.to_string();
            used.push("medium");
        }
        // モデルガラス {n, v}
        Value::Object(o) if o.contains_key("n") => {
            r.glass = lensbench_project::medium_text(&x["medium"]);
            used.push("medium");
        }
        _ => {}
    }
    let a = &x["action"];
    if let Some(j) = a
        .get("jones")
        .filter(|j| j.get("retarder").is_none() && j.get("mirror").is_none())
    {
        r.kind = SurfKind::Jones;
        r.jones = match j.get("matrix") {
            Some(m) => arr(m),
            None => SurfRow::default().jones,
        };
    } else if let Some(pol) = a.get("polarizer") {
        r.kind = SurfKind::Polarizer;
        r.axis_deg = f(&pol["axis_deg"], 0.0);
        r.transmittance = f(&pol["transmittance"], 1.0);
        r.extinction_ratio = f(&pol["extinction_ratio"], 0.0);
    } else if let Some(wp) = a.get("waveplate") {
        r.kind = SurfKind::Waveplate;
        r.retardance = f(&wp["retardance"], 0.0);
        r.wavelength_um = f(&wp["wavelength_um"], 0.6328);
        r.axis_deg = f(&wp["axis_deg"], 0.0);
        r.wp_order = wp["order"].as_u64().unwrap_or(0) as u32;
        r.transmittance = f(&wp["transmittance"], 1.0);
        if let Some(pl) = wp["plates"].as_array() {
            r.wp_material = s(&pl[0]["material"]);
            r.wp_thickness = f(&pl[0]["thickness_mm"], 0.0);
            if let Some(b) = pl.get(1) {
                r.wp_material2 = s(&b["material"]);
                r.wp_thickness2 = f(&b["thickness_mm"], 0.0);
            }
        } else {
            r.wp_material = s(&wp["material"]);
            r.wp_thickness = f(&wp["thickness_mm"], 0.0);
        }
    }
    if r.kind != SurfKind::Standard {
        used.push("action");
    }
    if let Some(c) = x.get("coordinate_break") {
        r.kind = SurfKind::Coordbrk;
        let (d, tl): ([f64; 2], [f64; 3]) = (arr(&c["decenter"]), arr(&c["tilt"]));
        r.cb = [d[0], d[1], tl[0], tl[1], tl[2]];
        r.order = c["order"].as_u64().unwrap_or(0) as u8;
        used.push("coordinate_break");
    }
    // 欄の無い項目はそのまま持つ（ブロックをそのまま持つ玉の面を失わない）
    for (k, v) in x.as_object().into_iter().flatten() {
        let empty = match v {
            Value::Null => true,
            Value::String(t) => t.is_empty(),
            Value::Array(a) => a.is_empty(),
            _ => false,
        };
        if !used.contains(&k.as_str()) && !empty {
            r.more.insert(k.clone(), v.clone());
        }
    }
    r
}

/// 数は全部 f64、曲率半径 0 は平面（null）、群の名前（展開に使わない）は外す
pub fn norm(v: &mut Value) {
    match v {
        Value::Number(n) => {
            if let Some(x) = n.as_f64().and_then(serde_json::Number::from_f64) {
                *n = x;
            }
        }
        Value::Array(a) => a.iter_mut().for_each(norm),
        Value::Object(o) => {
            // 平面は半径を書かない（0・null・無しを同じに）
            if o.get("radius")
                .is_some_and(|r| r.is_null() || r.as_f64() == Some(0.0))
            {
                o.remove("radius");
            }
            if o.get("type").and_then(Value::as_str) == Some("group") {
                o.remove("name");
            }
            o.values_mut().for_each(norm);
        }
        _ => {}
    }
}

/// 最初に違う所（誤りの文）
pub fn first_diff(a: &Value, b: &Value, at: &str) -> String {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys: BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            for k in keys {
                let (p, q) = (
                    x.get(k).unwrap_or(&Value::Null),
                    y.get(k).unwrap_or(&Value::Null),
                );
                if p != q {
                    return first_diff(p, q, &format!("{at}.{k}"));
                }
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                if p != q {
                    return first_diff(p, q, &format!("{at}[{i}]"));
                }
            }
        }
        _ => {}
    }
    format!("not the same at {at}: {a} / {b}")
}

/// 作業フォルダからの相対パスを絶対パスにする（Web 版などで作業フォルダが無ければそのまま）
pub fn absolute(p: &Path) -> PathBuf {
    if p.is_absolute() {
        return p.to_path_buf();
    }
    std::env::current_dir().map_or_else(|_| p.to_path_buf(), |d| d.join(p))
}
