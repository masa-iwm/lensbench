//! プロジェクトの .json（ブロックで書いた系）を組合せにする（文書モデルの 1 段目）。
//! 組合せから作り直したプロジェクトが元と同じ（[`canon`] で比べる）ときだけ組合せにする。違えば誤りを返し、
//! 呼ぶ側は今までどおり系として開く。.zmx は zmx ブロック 1 つのプロジェクトにして、作り直した系が元の系と
//! 同じときだけ組合せにする（文書モデルの 2 段目）

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::combo::Air;
use crate::combo::{
    Combo, ElemKind, GroupDef, MechPick, Pick, SurfEdit, SurfKind, SurfRow, ZGroup,
};
use crate::sysset::{Aiming, ApertureKind, FieldPt, FieldSolve, SolveCond, WavePt};
use lensbench_project::{FieldSolveSpec, FieldsSpec, Project};

type R<T> = Result<T, String>;

/// .zmx・システムファイルを組合せにできなかった理由。どの段で止まったかを持つ（1 回の読込で決める）
#[derive(Debug, Clone, PartialEq)]
pub enum OpenErr {
    /// 系として読めない。config は読めなかった構成（多重構成の 2 番目以降の構成だけ読めないとき）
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

/// 多重構成の .zmx の文の行（op は MCOM・LTTL）を、行ごとの 構成の番号 → 文 に（構成の番号が戻れば次の行）。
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

/// 多重構成の .zmx の文の行を組合せに: コメントの行（MCOM）は構成ごとの文のコメント行に、題名（LTTL）は構成（状態）の
/// 名前に（空・重なる題名は「Config k」のまま）。読めなければ何もしない
fn zmx_text_rows_into(c: &mut Combo, f: &Path, n: usize) {
    let Ok(txt) = lensbench_core::glass::read_text(f) else {
        return;
    };
    c.mc_comments = zmx_text_rows(&txt, "MCOM", n)
        .into_iter()
        .map(|m| crate::combo::McComment {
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
            if c.states.contains(&from) {
                let _ = c.rename_state(&from, &title);
            }
        }
    }
}

/// 多重構成の .zmx の構成ごとの系。読めない構成があれば、その番号を付けた誤り
fn load_each_config(
    f: &Path,
    lo: &lensbench_formats::zmx::LoadOptions,
) -> Result<Vec<lensbench_core::System>, OpenErr> {
    let txt = lensbench_core::glass::read_text(f)
        .map_err(|e| load_err(format!("{}: {e}", f.display())))?;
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
}

impl Combo {
    /// .zmx・システムファイルを、まるごと取り込む要素 1 つの組合せにする（書ければ要素に分ける）。多重構成の .zmx は
    /// 構成ごとの状態「Config k」を持つ組合せにする（書ければ構成 1 で要素に分け、構成ごとの違いを状態の値に）。プロジェクトで書けない設定があり、作り直した系が
    /// 元（多重構成なら構成ごと）と違えば誤り。誤りは読めなかったか（[`OpenErr::Load`]）、組合せで書けないか
    pub fn from_zmx(
        f: &Path,
        glass_dirs: &[PathBuf],
        lens_catalogs: &[PathBuf],
    ) -> Result<Combo, OpenErr> {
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
        // 多重構成の .zmx は構成ごとの系（表で書けない構成も、ファイルの構成ごとに読む）
        let is_zmx = f.extension().is_some_and(|x| x.eq_ignore_ascii_case("zmx"));
        let cfgs = if is_zmx {
            let lo = lensbench_formats::zmx::LoadOptions {
                cfg: 1,
                catalog_dirs: glass_dirs.to_vec(),
                ..Default::default()
            };
            load_each_config(f, &lo)?
        } else {
            match s.configs().map(|c| c.n) {
                Some(n) => (1..=n)
                    .map(|k| {
                        s.config(k).map_err(|e| OpenErr::Load {
                            text: format!("configuration {k} of {n}: {e}"),
                            config: Some(k),
                        })
                    })
                    .collect::<Result<_, _>>()?,
                None => vec![s.clone()],
            }
        };
        let mut c = Combo::written(f, &s, &cfgs, glass_dirs).map_err(OpenErr::Combo)?;
        if is_zmx && cfgs.len() > 1 {
            zmx_text_rows_into(&mut c, f, cfgs.len());
        }
        Ok(c)
    }

    /// 読めた系 s（多重構成なら構成ごとの系 cfgs）を組合せにする。組合せで同じ系を書けなければ誤り
    fn written(
        f: &Path,
        s: &lensbench_core::System,
        cfgs: &[lensbench_core::System],
        glass_dirs: &[PathBuf],
    ) -> R<Combo> {
        // ブロックのパスはファイルの名前だけ（プロジェクトの相対パスはフォルダ base から）
        let name = f.file_name().ok_or("no file name")?.to_string_lossy();
        let p = lensbench_project::zmx_project(cfgs, &name)?;
        let base = f.parent().unwrap_or(Path::new(""));
        // 書ける .zmx は要素に分ける（変更は中身へ）。書けなければ .zmx をまるごと取り込む
        // 多重構成は構成 1 で分け、構成ごとの違いを状態の値に（書けなければ構成の番号を状態で変える取り込み）
        let c = if cfgs.len() == 1 {
            crate::combo_split::split(s, &p, base, glass_dirs)
        } else {
            crate::combo_split::split_configs(cfgs, &p, base, glass_dirs)
        };
        if let Some(c) = c {
            return Ok(c);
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
        // 構成ごとの展開で同じ .zmx の同じ構成を読み直さない（多重構成の .zmx は構成の数の 2 乗の読み直しになっていた）
        let cache = lensbench_project::SourceCache::default();
        if cfgs.len() > 1 {
            // 構成ごとの系はもう読んである（[`load_each_config`]）。展開のガラスのフォルダが読んだときと違えば
            // 展開は読み直すので、下の検査はガラスの解決の違いも拾う
            for (k, sk) in cfgs.iter().enumerate() {
                cache.put_file(f, k + 1, glass_dirs, sk);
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
        Combo::from_project(&p, base)
    }

    /// プロジェクトの JSON（`gui` は見ない）を組合せにする。相対パスは base から。組合せで同じ系を書けなければ誤り
    pub fn from_project(v: &Value, base: &Path) -> R<Combo> {
        let mut v = v.clone();
        if let Some(o) = v.as_object_mut() {
            o.remove("gui");
        }
        // 組合せは作業用のフォルダで系を作るので、相対パスは絶対パスに
        lensbench_project::doc_ops::absolutize(&mut v, base);
        fill_air(&mut v["blocks"]);
        move_state_off(&mut v);
        // ふつうの読込と同じ検査（知らないキー・検出器）。黙って落とさない
        let p = Project::from_json(&v.to_string())?;
        // 仕上げは組合せの系の設定に一覧で持つ（面の行・玉の縁などから集めて、要素からは外す）
        let orig = v.clone();
        let fin = lensbench_project::finish_json::gather(&mut v);
        if !fin.is_empty() {
            v["finishes"] = Value::Array(fin);
        }
        let mut c = Combo {
            name: p.name.clone(),
            glass_catalogs: p.glass_catalogs.clone(),
            coatings: p.coatings.clone(),
            coating_file: p.coating_file.clone(),
            macros: v["macros"].as_array().cloned().unwrap_or_default(),
            path: p.path.clone().unwrap_or_default(),
            ..Combo::default()
        };
        settings(&mut c, &v)?;
        let blocks = v["blocks"].as_array().cloned().unwrap_or_default();
        let mut rest = &blocks[..];
        // 前の絞り（id の無い絞りと空気。EPD なら径が開口の値と同じとき）
        if let [s, a, tail @ ..] = rest {
            let semi = s["semi"].as_f64().unwrap_or(0.0);
            let lead = s["type"] == "stop"
                && a["type"] == "air"
                && no_id(s)
                && no_id(a)
                && (c.aperture != ApertureKind::Epd || c.epd == 2.0 * semi);
            if lead {
                c.epd = 2.0 * semi;
                c.stop_gap = a["t"].as_f64().unwrap_or(0.0);
                rest = tail;
            }
        }
        // 先頭の空気（前の絞りが無い系。往路を戻る鏡は復路でも通るので、物体距離には移さない）
        if let Some((a, tail)) = rest
            .split_first()
            .filter(|(a, _)| a["type"] == "air" && no_id(a))
        {
            c.lead_air = Some(f(&a["t"], 0.0));
            rest = tail;
        }
        c.picks = list(rest, false, &mut c.groups)?;
        refs_unique(&c, &v)?;
        states(&mut c, &p)?;
        c.state_picks = p
            .states
            .iter()
            .filter(|s| !s.picks.is_empty())
            .map(|s| (s.name.clone(), s.picks.clone()))
            .collect();
        mechanics(&mut c, &v)?;
        // 作り直したプロジェクトが元と同じか
        let a = canon(&orig)?;
        let b = canon(&c.project())?;
        if a != b {
            return Err(first_diff(&a, &b, ""));
        }
        Ok(c)
    }
}

fn no_id(b: &Value) -> bool {
    b["id"].as_str().is_none_or(str::is_empty)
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
fn move_state_off(v: &mut Value) {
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
            if let Some(x) = st["set"].get_mut(&id).and_then(Value::as_object_mut) {
                x.remove("off");
            }
        }
    }
}

/// 間に空気の無い要素の間（最上位と群の中）に空気 0 を入れる（間の空気 0 は書かないのと同じ、[`canon`]）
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
fn settings(c: &mut Combo, v: &Value) -> R<()> {
    let e = |x: serde_json::Error| x.to_string();
    let waves: Vec<lensbench_project::Wave> =
        serde_json::from_value(v["wavelengths"].clone()).map_err(e)?;
    c.waves = waves
        .iter()
        .map(|w| WavePt {
            um: w.um,
            w: w.weight,
        })
        .collect();
    c.primary = v["primary"].as_u64().unwrap_or(1) as usize;
    let ap: lensbench_project::ApertureSpec =
        serde_json::from_value(v["aperture"].clone()).map_err(e)?;
    c.aperture = ap.kind;
    match c.aperture {
        ApertureKind::Epd => c.epd = ap.value,
        ApertureKind::Float => {}
        _ => c.ap_value = ap.value,
    }
    let fs: FieldsSpec = match v.get("fields") {
        Some(x) => serde_json::from_value(x.clone()).map_err(e)?,
        None => FieldsSpec::default(),
    };
    c.field_kind = fs.kind;
    c.fields = fs
        .points
        .iter()
        .enumerate()
        .map(|(i, p)| FieldPt {
            vig: fs.vignetting.get(i).copied().unwrap_or_default(),
            ..FieldPt::xyw(p[0], p[1], fs.weights.get(i).copied().unwrap_or(1.0))
        })
        .collect();
    c.field_solve = match fs.solve {
        Some(FieldSolveSpec::Position { surface }) => FieldSolve {
            cond: SolveCond::Position,
            s1: surface.text(),
            s2: String::new(),
        },
        Some(FieldSolveSpec::DirSum { s1, s2 }) => FieldSolve {
            cond: SolveCond::DirSum,
            s1: s1.text(),
            s2: s2.text(),
        },
        Some(FieldSolveSpec::DirDiff { s1, s2 }) => FieldSolve {
            cond: SolveCond::DirDiff,
            s1: s1.text(),
            s2: s2.text(),
        },
        None => FieldSolve::default(),
    };
    c.object_distance = v["object_distance"].as_f64();
    c.telecentric = v["telecentric"].as_bool().unwrap_or(false);
    c.aiming = match v.get("aiming").filter(|a| !a.is_null()) {
        Some(a) => serde_json::from_value(a.clone()).map_err(|_| format!("aiming {a}"))?,
        None => Aiming::Off,
    };
    c.afocal = crate::sysset::afocal_code(v)?;
    c.floating_clip = v["floating_clip"].as_bool().unwrap_or(true);
    c.mech_clip = v["mech_clip"].as_bool().unwrap_or(true);
    c.extra = crate::combo::SysExtra::read(v)?;
    Ok(())
}

/// 並びの要素と、その後の空気のブロックの並び
type Item = (Pick, Vec<Air>);

/// 空気のブロック 1 つ
fn air_of(b: &Value) -> Air {
    Air {
        t: f(&b["t"], 0.0),
        id: s(&b["id"]),
        medium: lensbench_project::medium_text(&b["medium"]),
        state: Default::default(),
    }
}

/// ブロックの並びを要素の並びにする（群は要素の group、分岐のある BS は口の先）。branch は BS の口の先の並び
fn list(bs: &[Value], branch: bool, groups: &mut Vec<GroupDef>) -> R<Vec<Pick>> {
    let items = items(bs, groups, &[], &[])?;
    let n = items.len();
    let mut out = Vec::new();
    for (k, (mut p, airs)) in items.into_iter().enumerate() {
        // 空気を持たない要素: 分岐のある BS（並びの最後）、合流（並びの最後）と、口の先の往路を戻る鏡
        let bare =
            p.branched || p.is_join() || (branch && p.kind == ElemKind::Mirror && p.mirror().back);
        match (bare, airs.is_empty()) {
            (true, true) => {
                if p.branched && k + 1 != n {
                    return Err("blocks after a branched splitter".into());
                }
                if p.is_join() && k + 1 != n {
                    return Err("blocks after a join".into());
                }
            }
            // 空気が無い・続く形もそのまま
            (false, _) => p.after = airs,
            // 空気を持たない要素の後の空気（往路を戻る鏡の後など）: 最初の空気のブロックをそのまま持つ要素
            (true, false) if !p.branched && !p.is_join() => {
                let mut airs = airs.into_iter();
                let a = airs.next().expect("空気");
                let mut b = json!({ "type": "air", "t": a.t });
                if !a.id.is_empty() {
                    b["id"] = json!(a.id);
                }
                if let Some(m) = lensbench_project::medium_json(&a.medium) {
                    b["medium"] = m;
                }
                let group = p.group.clone();
                out.push(p);
                let mut q = held_raw(&b, &group)?;
                q.after = airs.collect();
                p = q;
            }
            _ => return Err(format!("air after {}", p.id)),
        }
        out.push(p);
    }
    Ok(out)
}

/// ブロックをそのまま持つ要素（群の道 group の中）
fn held_raw(b: &Value, group: &[String]) -> R<Pick> {
    let mut p = Pick::raw(b)?;
    p.id = s(&b["id"]);
    p.group = group.to_vec();
    Ok(p)
}

/// ブロックの並びを（要素, 後の空気）の並びに。群の中は群の道（外から内）を付けて平らにする（入れ子の群も）
/// outer は外の段で読んだ群の名前（id の無い群の仮の名前をそれと違うものにする）
fn items(
    bs: &[Value],
    groups: &mut Vec<GroupDef>,
    group: &[String],
    outer: &[String],
) -> R<Vec<Item>> {
    let mut out: Vec<Item> = Vec::new();
    for b in bs {
        match b["type"].as_str() {
            Some("air") => {
                let last = out.last_mut().ok_or("air before the first element")?;
                last.1.push(air_of(b));
            }
            Some("group") => {
                // id の無い群は仮の名前（書き出しで id を書かない）
                let anon = s(&b["id"]).is_empty();
                let id = if anon {
                    (1..)
                        .map(|k| format!("(group{k})"))
                        // 外の段で読んだ群・群の道とも違う名前（内の群は外の群の定義を見ないので）
                        .find(|n| {
                            !groups.iter().any(|g| g.name == *n)
                                && !outer.contains(n)
                                && !group.contains(n)
                        })
                        .expect("名前")
                } else {
                    s(&b["id"])
                };
                // 群の欄で書けない群（同じ名前、群自身の面の上書き・操作・絞り）は、群のブロックをそのまま持つ要素
                let mut path = group.to_vec();
                path.push(id.clone());
                let mut inner_groups = Vec::new();
                let seen: Vec<String> = outer
                    .iter()
                    .cloned()
                    .chain(groups.iter().map(|g| g.name.clone()))
                    .collect();
                let faces = ["surface_edits", "surface_ops", "stop"]
                    .iter()
                    .any(|k| b.get(*k).is_some_and(|x| !x.is_null()));
                let place: Option<lensbench_project::Place> = {
                    let mut m = serde_json::Map::new();
                    for k in ["on", "off", "decenter", "tilt"] {
                        if let Some(x) = b.get(k).filter(|x| !x.is_null()) {
                            m.insert(k.into(), x.clone());
                        }
                    }
                    serde_json::from_value(Value::Object(m)).ok()
                };
                let inner = (!(faces || groups.iter().any(|g| g.name == id)))
                    .then_some(place.clone())
                    .flatten()
                    .and_then(|_| {
                        items(
                            b["blocks"].as_array().map_or(&[][..], |a| &a[..]),
                            &mut inner_groups,
                            &path,
                            &seen,
                        )
                        .ok()
                    })
                    .filter(|inner| !inner.is_empty());
                let (Some(inner), Some(place)) = (inner, place) else {
                    out.push((held_raw(b, group)?, Vec::new()));
                    continue;
                };
                groups.extend(inner_groups);
                groups.push(GroupDef {
                    name: id,
                    role: s(&b["role"]),
                    shift: f(&b["shift"], 0.0),
                    place,
                    // この群のブロックの並びの終わりの空気（内の群の中の空気は内の群が数える）
                    tail_air: b["blocks"].as_array().map_or(0, |a| {
                        a.iter().rev().take_while(|x| x["type"] == "air").count()
                    }),
                    anon,
                    ..GroupDef::default()
                });
                out.extend(inner);
            }
            Some(t) if !lensbench_project::BUILTIN_BLOCKS.contains(&t) => {
                return Err(format!("block {t:?}"));
            }
            _ => {
                let mut p = elem_or_raw(b, groups)?;
                p.group = group.to_vec();
                out.push((p, Vec::new()));
            }
        }
    }
    Ok(out)
}

/// 分岐のある BS のブロック（口の先 ports を持つ）
pub fn is_branched_bs(b: &Value) -> bool {
    b["type"] == "splitter" && b.get("ports").is_some()
}

/// 要素のブロック 1 つ。組合せの欄で同じブロックを書けなければ、ブロックをそのまま持つ要素に
fn elem_or_raw(b: &Value, groups: &mut Vec<GroupDef>) -> R<Pick> {
    // 面の上書き・操作は要素の edits・ops に（ブロックの中身と分けて持つ）
    let mut b = b.clone();
    let (es, os, stop) = match b.as_object_mut() {
        Some(o) => (
            o.remove("surface_edits"),
            o.remove("surface_ops"),
            o.remove("stop"),
        ),
        None => (None, None, None),
    };
    let mut p = elem_or_raw_inner(&b, groups)?;
    for e in es.as_ref().and_then(Value::as_array).into_iter().flatten() {
        for (surface, field, value) in crate::combo_tree::edit_items(e)? {
            p.edits.push(SurfEdit {
                surface,
                field,
                value,
            });
        }
    }
    if let Some(x) = os {
        p.ops = serde_json::from_value(x).map_err(|e| e.to_string())?;
    }
    p.stop = stop.and_then(|x| x.as_u64()).map(|i| i as usize);
    Ok(p)
}

fn elem_or_raw_inner(b: &Value, groups: &mut Vec<GroupDef>) -> R<Pick> {
    let same = |p: &Pick| -> bool {
        let one = |v: Value| -> Option<Value> {
            let mut v = v;
            v.as_object_mut()?.remove("id");
            let x: lensbench_project::Block = serde_json::from_value(v).ok()?;
            let mut x = serde_json::to_value(x).ok()?;
            norm(&mut x);
            Some(x)
        };
        let a = one(b.clone());
        a.is_some() && a == one(p.block(""))
    };
    match elem(b, groups) {
        // 分岐した BS は口の先を並びで持つので、ブロック 1 つでは比べない（全体で比べる）
        Ok(p) if p.kind == ElemKind::Splitter || same(&p) => Ok(p),
        // 分岐のある BS はそのまま持てない（後に要素を置けない。口の先は並びで持つ）
        r if is_branched_bs(b) => r,
        _ => {
            let mut p = Pick::raw(b)?;
            p.id = s(&b["id"]);
            Ok(p)
        }
    }
}

/// 要素のブロック 1 つ
fn elem(b: &Value, groups: &mut Vec<GroupDef>) -> R<Pick> {
    let src = &b["source"];
    let mut p = match b["type"].as_str() {
        Some("lens") if src.get("catalog").is_some() => Pick::held(ElemKind::Catalog, b)?,
        Some("lens") if src.get("file").is_some() => Pick::held(ElemKind::Zmx, b)?,
        Some("lens") => {
            let ss = src["surfaces"].as_array().map_or(&[][..], |a| &a[..]);
            if ss.len() < 2 {
                return Err("lens with less than 2 surfaces".into());
            }
            // 玉の中の面は欄の面か座標ブレーク（Jones などの面は面の表に書き戻せないので、ブロックのまま）
            if ss.iter().map(row).any(|r| {
                !matches!(
                    r.kind,
                    crate::combo::SurfKind::Standard | crate::combo::SurfKind::Coordbrk
                )
            }) {
                let mut p = Pick::raw(b)?;
                p.id = s(&b["id"]);
                return Ok(p);
            }
            let kind = if crate::combo::custom_lens::is_plate(ss) {
                ElemKind::Plate
            } else {
                ElemKind::Lens
            };
            Pick::held(kind, b)?
        }
        Some("import") if b["source"].get("user").is_some() => Pick::held(ElemKind::Catalog, b)?,
        Some("mirror") => {
            let mut p = Pick::held(ElemKind::Mirror, b)?;
            p.id = s(&b["id"]);
            return Ok(p);
        }
        Some("stop") => {
            let mut p = Pick::held(ElemKind::Stop, b)?;
            p.id = s(&b["id"]);
            return Ok(p);
        }
        Some("surfaces") if crate::combo::aperture::is_aperture_block(b) => {
            Pick::held(ElemKind::Aperture, b)?
        }
        Some("surfaces") => {
            // 面は既定の値を書かない形に（型で読み直したプロジェクトは既定の値も書く）
            let mut p = Pick::held(ElemKind::Surfaces, b)?;
            let rows = p.surf_rows();
            p.set_surf_rows(&rows);
            p
        }
        Some("import") => {
            let mut p = Pick::held(ElemKind::ZmxRange, b)?;
            for g in b["groups"].as_array().into_iter().flatten() {
                // 基本の移動・置き方は組合せの欄に無い（比べると違うので組合せにしない）
                let (id, name) = (s(&g["id"]), s(&g["name"]));
                p.zmx_mut().zgroups.push(ZGroup {
                    from: g["from"].as_u64().unwrap_or(0) as usize,
                    to: g["to"].as_u64().unwrap_or(0) as usize,
                    id: if id == name.trim() { String::new() } else { id },
                    name,
                    role: s(&g["role"]),
                    ..ZGroup::default()
                });
            }
            p
        }
        Some("splitter") => {
            // 口の先は並びで持つ（ON/OFF・置き方は held が要素の値へ）
            let mut p = Pick::held(ElemKind::Splitter, b)?;
            if let lensbench_project::Block::Splitter { spec, .. } = &mut p.block {
                spec.ports.b.clear();
                spec.ports.c.clear();
                spec.ports.d.clear();
            }
            for (k, key) in ["b", "c", "d"].into_iter().enumerate() {
                let Some(a) = b["ports"][key].as_array() else {
                    continue;
                };
                p.branched = true;
                // 口の先の頭の空気（無い・続く形もそのまま）
                let n = a.iter().take_while(|x| x["type"] == "air").count();
                p.ports[k].lead = a[..n].iter().map(air_of).collect();
                p.ports[k].picks = list(&a[n..], true, groups)?;
            }
            p
        }
        t => return Err(format!("block {t:?}")),
    };
    p.id = s(&b["id"]);
    Ok(p)
}

/// 面 1 つ（欄の無い SurfSpec の値は more に持つ。書き戻すと同じ面になる）
pub(crate) fn row(x: &Value) -> SurfRow {
    let mut r = SurfRow {
        radius: match (x.get("radius"), x.get("c")) {
            (Some(v), _) => f(v, 0.0),
            (None, Some(c)) => crate::combo_split::radius_of(f(c, 0.0)),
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

/// 状態・面の上書き・面の操作・機構部品が指す id は、要素 1 つだけのもの（重なった id は組合せが付け直すので、
/// 指す先が 1 つ目だけになる。元の読込は誤り）
fn refs_unique(c: &Combo, v: &Value) -> R<()> {
    let mut seen = BTreeSet::new();
    let dup: BTreeSet<String> = c
        .all()
        .iter()
        .filter_map(|l| c.get(l))
        .filter(|p| !p.id.is_empty() && !seen.insert(p.id.clone()))
        .map(|p| p.id.clone())
        .collect();
    if dup.is_empty() {
        return Ok(());
    }
    let mut used: Vec<String> = Vec::new();
    for st in v["states"].as_array().into_iter().flatten() {
        used.extend(
            st["set"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, _)| k.clone()),
        );
    }
    fn blocks_in(x: &Value, out: &mut Vec<String>) {
        match x {
            Value::Object(o) => {
                if let Some(b) = o.get("block").and_then(Value::as_str) {
                    out.push(b.to_string());
                }
                o.values().for_each(|y| blocks_in(y, out));
            }
            Value::Array(a) => a.iter().for_each(|y| blocks_in(y, out)),
            _ => {}
        }
    }
    // ブロックの surface_ops のほかのブロックの面
    blocks_in(&v["blocks"], &mut used);
    for m in v["mechanics"].as_array().into_iter().flatten() {
        blocks_in(&m["at"], &mut used);
        used.extend(m["holds"].as_array().into_iter().flatten().map(s));
    }
    match used.into_iter().find(|u| dup.contains(u)) {
        Some(id) => Err(format!("two or more blocks with id {id}")),
        None => Ok(()),
    }
}

/// 要素（分岐の先も）を id で
fn find<'a>(ps: &'a mut [Pick], id: &str) -> Option<&'a mut Pick> {
    for p in ps {
        if p.id == id {
            return Some(p);
        }
        for b in p.ports.iter_mut() {
            if let Some(x) = find(&mut b.picks, id) {
                return Some(x);
            }
        }
    }
    None
}

/// .zmx の取り込みの中の群を id で
fn find_zgroup<'a>(ps: &'a mut [Pick], id: &str) -> Option<&'a mut ZGroup> {
    for p in ps {
        if let Some(i) = p.zmx().zgroups.iter().position(|g| g.key() == id) {
            return p.zmx_mut().zgroups.get_mut(i);
        }
        for b in p.ports.iter_mut() {
            if let Some(x) = find_zgroup(&mut b.picks, id) {
                return Some(x);
            }
        }
    }
    None
}

/// id の空気（要素の後・BS の口の先）
fn find_air<'a>(ps: &'a mut [Pick], id: &str) -> Option<&'a mut Air> {
    for p in ps {
        if let Some(a) = p.after.iter_mut().find(|a| a.id == id) {
            return Some(a);
        }
        for b in p.ports.iter_mut() {
            if let Some(a) = b.lead.iter_mut().find(|a| a.id == id) {
                return Some(a);
            }
            if let Some(x) = find_air(&mut b.picks, id) {
                return Some(x);
            }
        }
    }
    None
}

/// 状態（要素の ON/OFF・置き方、空気、群の移動、系の値、BS の経路）
fn states(c: &mut Combo, p: &Project) -> R<()> {
    let base = c.clone();
    let base_v = c.project();
    for st in &p.states {
        let n = st.name.clone();
        c.states.push(n.clone());
        let mut merged = base_v.clone();
        for (k, x) in &st.system {
            match k.as_str() {
                "path" => {
                    c.state_path.insert(n.clone(), s(x));
                }
                "wavelengths" | "primary" | "aperture" | "fields" | "object_distance"
                | "telecentric" | "aiming" | "afocal" | "afocal_unit" => {
                    if x.is_null() {
                        merged.as_object_mut().map(|o| o.remove(k));
                    } else {
                        merged[k] = x.clone();
                    }
                }
                // 欄の無い系の値は、そのまま持って書き戻す
                _ => {
                    c.state_more
                        .entry(n.clone())
                        .or_default()
                        .insert(k.clone(), x.clone());
                }
            }
        }
        let mut t = base.clone();
        settings(&mut t, &merged)?;
        if t.snap() != base.snap() {
            c.state_sys.insert(
                n.clone(),
                crate::sysset::SysDiff::of(&base.snap(), &t.snap()),
            );
        }
        for (id, set) in &st.set {
            if let Some(g) = c.groups.iter_mut().find(|g| g.name == *id && !g.anon) {
                for (k, x) in set {
                    match k.as_str() {
                        "shift" => {
                            g.state_shift.insert(n.clone(), f(x, 0.0));
                        }
                        "on" => {
                            g.state_on.insert(n.clone(), x == true);
                        }
                        "decenter" | "tilt" => {
                            let base = crate::combo::StatePlace {
                                decenter: g.place.decenter,
                                tilt: g.place.tilt,
                            };
                            let e = g.state_place.entry(n.clone()).or_insert(base);
                            if k == "decenter" {
                                e.decenter = arr(x);
                            } else {
                                e.tilt = arr(x);
                            }
                        }
                        _ => return Err(format!("state {n} {id} {k}")),
                    }
                }
                continue;
            }
            if let Some(g) = find_zgroup(&mut c.picks, id) {
                for (k, x) in set {
                    match k.as_str() {
                        "shift" => {
                            g.state_shift.insert(n.clone(), f(x, 0.0));
                        }
                        "decenter" | "tilt" => {
                            let e = g.state_place.entry(n.clone()).or_default();
                            if k == "decenter" {
                                e.decenter = arr(x);
                            } else {
                                e.tilt = arr(x);
                            }
                        }
                        _ => return Err(format!("state {n} {id} {k}")),
                    }
                }
                continue;
            }
            if let Some(a) = find_air(&mut c.picks, id) {
                for (k, x) in set {
                    match k.as_str() {
                        "t" => {
                            a.state.insert(n.clone(), f(x, 0.0));
                        }
                        _ => return Err(format!("state {n} {id} {k}")),
                    }
                }
                continue;
            }
            let q = find(&mut c.picks, id).ok_or_else(|| format!("state {n}: no {id}"))?;
            for (k, x) in set {
                match k.as_str() {
                    "on" => {
                        q.state_on.insert(n.clone(), x == true);
                    }
                    // 取り込みの出どころ: 構成の番号だけが違えば状態の構成の欄に、ほか（範囲・取り込むプロジェクトの
                    // 状態など）も違えば出どころをまるごとそのまま持つ
                    "source" if q.kind == ElemKind::ZmxRange => {
                        let mut f: lensbench_project::ImportFile =
                            serde_json::from_value(x["file"].clone())
                                .map_err(|e| format!("state {n} {id} source: {e}"))?;
                        let k = f.config;
                        let base = q.block.import_file().ok_or("state source")?;
                        f.config = base.config;
                        if &f == base {
                            q.zmx_mut().state_config.insert(n.clone(), k);
                        } else {
                            q.state_raw
                                .entry(n.clone())
                                .or_default()
                                .insert("source".into(), x.clone());
                        }
                    }
                    // 状態の絞りの面（null は基本の絞りをやめる。移す先の要素が持つ）
                    "stop" => {
                        if let Some(i) = x.as_u64() {
                            q.state_stop.insert(n.clone(), i as usize);
                        }
                    }
                    "surface_edits" => {
                        // 状態の面の上書き: 基本の上書きと同じものを除いた分を状態の値に
                        let mut named: Vec<(usize, String)> = Vec::new();
                        for e in x.as_array().ok_or("state surface_edits")? {
                            for (surface, field, v) in crate::combo_tree::edit_items(e)? {
                                if q.base_edit(surface, &field) != Some(&v) {
                                    q.set_state_edit(&n, surface, &field, v.clone());
                                }
                                named.push((surface, field));
                            }
                        }
                        // 基本の上書きのうち状態で書いていないものは、状態で外したもの（組合せでは書けない）
                        if q.edits
                            .iter()
                            .any(|b| !named.contains(&(b.surface, b.field.clone())))
                        {
                            return Err(format!("state {n} {id} drops surface edits"));
                        }
                    }
                    // 鏡の傾きの欄は、折り曲げる鏡は fold、往路を戻る鏡は置き方の tilt（ほかの置き方はブロックの値のまま）
                    "fold" | "tilt"
                        if q.kind == ElemKind::Mirror && (k == "fold") != q.mirror().back =>
                    {
                        let t: [f64; 3] = arr(x);
                        q.state_place.insert(
                            n.clone(),
                            crate::combo::StatePlace {
                                decenter: [0.0; 2],
                                tilt: [t[0], t[1], 0.0],
                            },
                        );
                    }
                    "decenter" | "tilt" if q.kind != ElemKind::Mirror => {
                        let (dc, tl) = (q.decenter(), q.tilt());
                        let e =
                            q.state_place
                                .entry(n.clone())
                                .or_insert(crate::combo::StatePlace {
                                    decenter: dc,
                                    tilt: tl,
                                });
                        if k == "decenter" {
                            e.decenter = arr(x);
                        } else {
                            e.tilt = arr(x);
                        }
                    }
                    // ブロックをそのまま持つ要素は、ほかの状態の値もそのまま持つ
                    _ if crate::combo::raw::holds_block(q.kind) => {
                        q.state_raw
                            .entry(n.clone())
                            .or_default()
                            .insert(k.clone(), x.clone());
                    }
                    _ => return Err(format!("state {n} {id} {k}")),
                }
            }
        }
    }
    Ok(())
}

fn mechanics(c: &mut Combo, v: &Value) -> R<()> {
    for m in v["mechanics"].as_array().into_iter().flatten() {
        if m.get("mech").is_some() {
            return Err("inline mech".into());
        }
        let at = &m["at"];
        if at.get("block").is_none() && at.get("surface").is_some_and(|x| x != 1) {
            return Err("mechanics at a system surface".into());
        }
        c.mechanics.push(MechPick {
            name: s(&m["name"]),
            catalog: s(&m["catalog"]),
            item: s(&m["item"]),
            at: s(&at["block"]),
            face: at["surface"].as_u64().unwrap_or(0) as usize,
            offset: arr(&m["offset"]),
            tilt: arr(&m["tilt"]),
            holds: m["holds"].as_array().into_iter().flatten().map(s).collect(),
            seat: m["seat"] == true,
            after: s(&m["after"]),
            reversed: m["reversed"] == true,
        });
    }
    Ok(())
}

/// 比べる形: 型（[`Project`]）を通して既定を埋め、意味の同じ書き方をそろえる。要素のブロックの id は比べない（元の id を
/// 要素に残すので同じになる。元で重なった id は組合せが付け直す）。状態・面の上書きなどが指す id は残る
fn canon(v: &Value) -> R<Value> {
    let mut v = v.clone();
    // ブロックの基本の面の上書き（id を外す前に集める）
    fn base_edits(bs: &Value, out: &mut BTreeMap<String, Vec<Value>>) {
        for b in bs.as_array().into_iter().flatten() {
            if let (Some(id), Some(es)) = (b["id"].as_str(), b["surface_edits"].as_array()) {
                out.insert(id.to_string(), es.clone());
            }
            for k in lensbench_project::BLOCK_LISTS {
                if let Some(x) = b.pointer(k) {
                    base_edits(x, out);
                }
            }
        }
    }
    let mut base = BTreeMap::new();
    base_edits(&v["blocks"], &mut base);
    // 形式の印と版は読むときに確かめ済みで、書くときはいつも付ける
    if let Some(o) = v.as_object_mut() {
        for k in ["gui", "format", "format_version"] {
            o.remove(k);
        }
    }
    fn strip_ids(bs: &mut Value) {
        for b in bs.as_array_mut().into_iter().flatten() {
            // 空気・群の id は空なら書かないのと同じ（型で読み直したプロジェクトは空の id も書く）
            if !matches!(b["type"].as_str(), Some("air" | "group")) || no_id(b) {
                b.as_object_mut().map(|o| o.remove("id"));
            }
            for k in lensbench_project::BLOCK_LISTS {
                if let Some(x) = b.pointer_mut(k).filter(|x| x.is_array()) {
                    strip_ids(x);
                }
            }
        }
    }
    if let Some(bs) = v.get_mut("blocks") {
        strip_ids(bs);
    }
    // 空気 0（id 無し・置き方なし）は書かないのと同じ（前の面の厚さに 0 を足す）
    fn drop_zero_air(bs: &mut Value) {
        let Some(a) = bs.as_array_mut() else { return };
        a.retain(|b| {
            !(b["type"] == "air"
                && no_id(b)
                && f(&b["t"], 1.0) == 0.0
                && b.as_object().is_some_and(|o| o.len() == 2))
        });
        for b in a.iter_mut() {
            for k in lensbench_project::BLOCK_LISTS {
                if let Some(x) = b.pointer_mut(k).filter(|x| x.is_array()) {
                    drop_zero_air(x);
                }
            }
        }
    }
    if let Some(bs) = v.get_mut("blocks") {
        drop_zero_air(bs);
    }
    let p: Project = serde_json::from_value(v).map_err(|e| e.to_string())?;
    let mut v = serde_json::to_value(&p).map_err(|e| e.to_string())?;
    // 状態の波長の重みは省くと 1（系の波長と同じ）。状態の視野の重みが全部 1 なら書かないのと同じ
    if let Some(sts) = v["states"].as_array_mut() {
        for st in sts {
            if let Some(f) = st["system"]["fields"].as_object_mut() {
                if f.get("weights").is_some_and(|w| {
                    w.is_null()
                        || w.as_array()
                            .is_some_and(|w| w.iter().all(|x| x.as_f64() == Some(1.0)))
                }) {
                    f.remove("weights");
                }
            }
            if let Some(ws) = st["system"]["wavelengths"].as_array_mut() {
                for w in ws {
                    if w.is_object() && w.get("weight").is_none_or(Value::is_null) {
                        w["weight"] = json!(1.0);
                    }
                }
            }
        }
    }
    // 視野の重みが全部 1 なら書かないのと同じ
    if v["fields"]["weights"]
        .as_array()
        .is_some_and(|w| w.iter().all(|x| x.as_f64() == Some(1.0)))
    {
        v["fields"].as_object_mut().map(|o| o.remove("weights"));
    }
    // ケラレ係数は書かない視野が 0、全部 0 なら書かないのと同じ
    let n = v["fields"]["points"].as_array().map_or(0, Vec::len);
    if let Some(vg) = v["fields"]["vignetting"].as_array_mut() {
        vg.resize(n.max(vg.len()), json!([0.0, 0.0, 0.0, 0.0, 0.0]));
        if vg
            .iter()
            .flat_map(|r| r.as_array().into_iter().flatten())
            .all(|x| x.as_f64() == Some(0.0))
        {
            vg.clear();
        }
    }
    // ブロックの面の上書きは 1 項目ずつ、面・項目の順に（同じ項目の順は残す）
    fn one_by_one(bs: &mut Value) {
        for b in bs.as_array_mut().into_iter().flatten() {
            if let Some(es) = b["surface_edits"].as_array() {
                // 座標ブレークの値は偏心・傾きと順序に分ける（組合せは別の項目で持つ）
                let mut one: Vec<Value> = es
                    .iter()
                    .flat_map(|e| {
                        let at = match e.get("coordinate_break") {
                            Some(i) => ("coordinate_break", i.clone()),
                            None => ("surface", e["surface"].clone()),
                        };
                        let mut items = Vec::new();
                        for (k, x) in e["set"].as_object().into_iter().flatten() {
                            if k == "coordinate_break" {
                                if x.get("decenter").is_some() || x.get("tilt").is_some() {
                                    let d = x.get("decenter").cloned().unwrap_or(json!([0.0, 0.0]));
                                    let t =
                                        x.get("tilt").cloned().unwrap_or(json!([0.0, 0.0, 0.0]));
                                    items.push((k.clone(), json!({ "decenter": d, "tilt": t })));
                                }
                                if let Some(o) = x.get("order") {
                                    items.push((k.clone(), json!({ "order": o })));
                                }
                            } else {
                                items.push((k.clone(), x.clone()));
                            }
                        }
                        items.into_iter().map(move |(k, x)| {
                            let mut o = json!({ "set": { k: x } });
                            o[at.0] = at.1.clone();
                            o
                        })
                    })
                    .collect();
                one.sort_by_key(|e| {
                    (
                        e.get("coordinate_break").is_some(),
                        e["surface"].as_u64().or(e["coordinate_break"].as_u64()),
                        e["set"].to_string(),
                    )
                });
                b["surface_edits"] = Value::Array(one);
            }
            for k in lensbench_project::BLOCK_LISTS {
                if let Some(x) = b.pointer_mut(k).filter(|x| x.is_array()) {
                    one_by_one(x);
                }
            }
        }
    }
    if let Some(bs) = v.get_mut("blocks") {
        one_by_one(bs);
    }
    // 状態の面の上書きも（状態の set のブロックの項目）
    for st in v["states"].as_array_mut().into_iter().flatten() {
        for x in st["set"]
            .as_object_mut()
            .into_iter()
            .flatten()
            .map(|(_, x)| x)
        {
            let mut one = Value::Array(vec![x.take()]);
            one_by_one(&mut one);
            *x = one[0].take();
        }
    }
    norm(&mut v);
    // 状態の面の上書きで、ブロックの基本の上書きと同じものは書かないのと同じ
    // 同じ形（1 項目ずつ・数は f64）にしてから比べる
    let base: BTreeMap<String, Vec<Value>> = base
        .into_iter()
        .map(|(id, es)| {
            let mut one = json!([{ "surface_edits": es }]);
            one_by_one(&mut one);
            norm(&mut one);
            let es = one[0]["surface_edits"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            (id, es)
        })
        .collect();
    for st in v["states"].as_array_mut().into_iter().flatten() {
        if let Some(set) = st.get_mut("set").and_then(Value::as_object_mut) {
            for (id, x) in set.iter_mut() {
                let Some(es) = x.get_mut("surface_edits").and_then(Value::as_array_mut) else {
                    continue;
                };
                es.retain(|e| !base.get(id).is_some_and(|b| b.contains(e)));
                if es.is_empty() {
                    x.as_object_mut().map(|o| o.remove("surface_edits"));
                }
            }
            set.retain(|_, x| x.as_object().is_none_or(|o| !o.is_empty()));
        }
    }
    // 状態の系の値で基本と同じものは書かないのと同じ
    let top = v.clone();
    for st in v["states"].as_array_mut().into_iter().flatten() {
        if let Some(m) = st.get_mut("system").and_then(Value::as_object_mut) {
            m.retain(|k, x| top.get(k).unwrap_or(&Value::Null) != x);
        }
    }
    Ok(v)
}

/// 数は全部 f64、曲率半径 0 は平面（null）、群の名前（展開に使わない）は外す
fn norm(v: &mut Value) {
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
