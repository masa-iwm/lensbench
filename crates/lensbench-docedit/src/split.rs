//! 開いた .zmx を組合せの要素（自作の玉・絞り・面の並びと空気）に分ける（11/16 決定: 開いた .zmx の変更は
//! 取り込みの上書きでなく中身へ）。ソルブ・ピックアップ・絞りは要素の操作にする。分けた組合せの系が元の系と
//! 同じときだけ使い、書けない面（ゴーストの反射など）があれば今までどおり .zmx を取り込む。ZPL マクロはプロジェクトの macros に。
//! 空気中の鏡は鏡の要素（半径・コーニックで書けない形は行で）。鏡の後の面は光の進む向きに裏返して書く。
//! SurfSpec の欄で書けない形（Zernike・Grid Sag など）はシステムファイルの行（SurfSpec の row）で書く
//! マルチコンフィグの .zmx は構成 1 で分け、構成ごとの違いを状態の値（面の上書き・絞りの面・空気・系の値）にする（書けなければ取り込み）

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use lensbench_core::solves::SolveKind;
use lensbench_core::surface::SurfType;
use lensbench_core::System;
use lensbench_project::Project;
use serde_json::{json, Map, Value};

#[doc(hidden)]
pub mod reversed;

/// 分けた要素のまとめ方
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Merge {
    /// 鏡で折り返して同じ面を戻る系（ダブルパス）を、往きの要素と「往路を戻る」鏡に
    Back,
    /// 前後を同じ傾きの座標ブレークで挟んだ鏡を、折り曲げの角（`fold`）を持つ鏡 1 つに
    Fold,
    /// まとめない（面のとおり）
    Plain,
}

impl Merge {
    /// 試す順。同じ系にならなければ次の形にする
    const ORDER: [Merge; 3] = [Merge::Back, Merge::Fold, Merge::Plain];
}

/// 系 s（.zmx を構成 1 で読んだもの）を、p（[`lensbench_project::zmx_project`] の設定）の blocks を要素に分けた
/// 文書（[`crate::doc_open::open`] の形）にする。同じ系にならなければ None
pub fn split(s: &System, p: &Value, base: &Path, glass_dirs: &[PathBuf]) -> Option<Project> {
    // 前の玉を裏返した処方の玉は、前の玉の処方の裏返しにしてみる（同じ系にならなければ別の処方のまま）
    Merge::ORDER.into_iter().find_map(|how| {
        let a = split_parts(s, p, how)?;
        let t = a.compared(s);
        let mut v = a.v.clone();
        let merged = v["blocks"]
            .as_array_mut()
            .is_some_and(|b| reversed::merge_reversed(b));
        merged
            .then(|| finish(v, &t, &[], &a.folded, base, glass_dirs))
            .flatten()
            .or_else(|| finish(a.v.clone(), &t, &[], &a.folded, base, glass_dirs))
    })
}

/// マルチコンフィグの .zmx（構成ごとの系 cfgs、p は [`lensbench_project::zmx_project`] の設定と状態「Config k」）を、
/// 構成 1 で要素に分け、構成 k の違いを状態の値（面の上書き・絞りの面・空気・系の値）にした文書にする。
/// 面の数・種類・ソルブ・ピックアップが構成で違うなど書けない違いがあるか、状態ごとに同じ系にならなければ None
pub fn split_configs(
    cfgs: &[System],
    p: &Value,
    base: &Path,
    glass_dirs: &[PathBuf],
) -> Option<Project> {
    (Merge::ORDER.into_iter()).find_map(|how| split_configs_with(cfgs, p, base, glass_dirs, how))
}

fn split_configs_with(
    cfgs: &[System],
    p: &Value,
    base: &Path,
    glass_dirs: &[PathBuf],
    how: Merge,
) -> Option<Project> {
    let s0 = cfgs.first()?;
    let a = split_parts(s0, p, how)?;
    let sts = p["states"].as_array()?;
    if sts.len() != cfgs.len() {
        return None;
    }
    let mut v = a.v.clone();
    let mut named = BTreeSet::new();
    let mut states = Vec::new();
    for (st, sk) in sts.iter().zip(cfgs) {
        let mut st = st.clone();
        st["set"] = Value::Object(config_set(s0, sk, &a, p, &mut named)?);
        states.push(st);
    }
    // 状態で変える空気には「前の要素の id_air」を付ける（組合せの空気の名前と同じ）
    for (ai, id, _) in &a.airs {
        if named.contains(id) {
            v["blocks"][*ai]["id"] = json!(format!("{id}_air"));
        }
    }
    v["states"] = json!(states);
    let cfgs: Vec<System> = cfgs.iter().map(|x| a.compared(x)).collect();
    finish(v, &cfgs[0], &cfgs, &a.folded, base, glass_dirs)
}

/// 分けたプロジェクト v を開く文書にする。組合せの欄で書けない要素（ブロックのまま持つ要素）があるか、系 s（状態があれば
/// 状態ごとの系 cfgs）と同じにならなければ None
fn finish(
    mut v: Value,
    s: &System,
    cfgs: &[System],
    loose: &BTreeSet<usize>,
    base: &Path,
    glass_dirs: &[PathBuf],
) -> Option<Project> {
    // .zmx の膜ファイル（フォルダの中なら相対パス。材料の検索フォルダで見つけたものはそこからの相対パスで、
    // 開くときも検索フォルダから引く。別の PC へ持っていっても絶対パスが残らないように）
    if let Some(f) = &s.coating_file {
        // 読み込みは見つけたパスを std::path::absolute で絶対にしているので、フォルダも同じ形にしてから比べる（相対の
        // 検索フォルダ・Windows の区切りと `..` の整え方で前が合わず、絶対パスが残っていた）。相対は / 区切りで書く
        let abs = |d: &Path| std::path::absolute(d).unwrap_or_else(|_| d.to_path_buf());
        let rel = std::iter::once(base)
            .chain(glass_dirs.iter().map(|d| d.as_path()))
            .find_map(|d| f.strip_prefix(abs(d)).ok().map(|r| r.to_path_buf()));
        v["coating_file"] = json!(match rel {
            Some(r) => r
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/"),
            None => f.to_string_lossy().into_owned(),
        });
    }
    let q = crate::doc_open::open(&v, base).ok()?;
    if crate::doc_open::has_raw(&q) {
        return None;
    }
    let env = lensbench_project::Env::in_dir(base, glass_dirs, None);
    // 構成ごとの展開で同じファイルを読み直さない（マルチコンフィグで構成の数の 2 乗になっていた）
    let cache = lensbench_project::SourceCache::default();
    let opts = lensbench_project::ExpandOpts {
        cache: Some(&cache),
        ..Default::default()
    };
    let same = |q: &lensbench_project::Project, s: &System| -> Option<()> {
        let x = lensbench_project::expand(q, &env, &opts).ok()?;
        // 戻る道の面を往路の面へつなぐピックアップは展開が付ける（元の系に無ければ比べない）
        let mut t = x.system;
        if x.linked.iter().any(|p| !s.pickups.contains(p)) {
            t.edit_raw(|rx| {
                rx.pickups
                    .retain(|p| !x.linked.contains(p) || s.pickups.contains(p));
                Ok(())
            })
            .ok()?;
        }
        // 往路を戻る鏡にまとめた戻りの面の名前（コメント）は展開が付ける（.zmx の名前は比べない）
        let mut s = s.clone();
        if !loose.is_empty() {
            s.edit_raw(|rx| {
                for &j in loose {
                    if let (Some(a), Some(b)) = (rx.surfaces.get_mut(j), t.surfaces.get(j)) {
                        a.comment.clone_from(&b.comment);
                    }
                }
                Ok(())
            })
            .ok()?;
        }
        lensbench_project::same_system(&s, &t).ok()
    };
    // 半径で書いた曲率は最後の桁が変わりうるので、元の系もそうしてから比べる
    if cfgs.is_empty() {
        same(&q, &as_written(s)?)?;
    } else {
        let names = q.state_names();
        if names.len() != cfgs.len() {
            return None;
        }
        for (n, sk) in names.iter().zip(cfgs) {
            same(&q.with_state(n).ok()?, &as_written(sk)?)?;
        }
    }
    Some(q)
}

/// 構成 sk の、構成 1（s0、a はそれを分けたもの）との違いを状態の set（ブロック id → 値）に。状態で変える
/// 空気の前の要素の id を named に足す。書けない違いがあれば None
fn config_set(
    s0: &System,
    sk: &System,
    a: &Parts,
    p: &Value,
    named: &mut BTreeSet<String>,
) -> Option<Map<String, Value>> {
    if sk.surfaces.len() != s0.surfaces.len()
        || sk.solves != s0.solves
        || sk.pickups != s0.pickups
        || sk.macro_parms != s0.macro_parms
        || sk.glrs != s0.glrs
    {
        return None;
    }
    // 構成 k も同じ要素に分かれ、絞りのほかの操作が同じこと
    let b = split_parts(sk, p, a.how)?;
    let (ba, bb) = (a.v["blocks"].as_array()?, b.v["blocks"].as_array()?);
    if ba.len() != bb.len()
        || ba.iter().zip(bb).any(|(x, y)| {
            x["type"] != y["type"]
                || x["id"] != y["id"]
                || x.get("medium") != y.get("medium")
                || x.get("surface_ops") != y.get("surface_ops")
        })
    {
        return None;
    }
    let mut set = Map::new();
    // 空気（要素の後の面の厚さ）
    let mut in_air = BTreeSet::new();
    for (ai, id, k) in &a.airs {
        in_air.insert(*k);
        if ba[*ai]["t"] != bb[*ai]["t"] {
            named.insert(id.clone());
            set.insert(format!("{id}_air"), json!({ "t": bb[*ai]["t"] }));
        }
    }
    // 面の値（系の面の値。曲率は半径で）
    // ブロック id → (座標ブレークか, ブロックの面の番号) → 値
    type Edits = BTreeMap<String, BTreeMap<(bool, usize, usize), Map<String, Value>>>;
    let mut edits: Edits = BTreeMap::new();
    for j in 1..s0.surfaces.len() - 1 {
        let x = lensbench_project::edit_ops::surf_fields_json(s0, j).ok()?;
        let y = lensbench_project::edit_ops::surf_fields_json(sk, j).ok()?;
        for (name, yv) in y.as_object()? {
            // モデルガラスどうしの違いは数ごと（材料としては書かない）
            let model = |v: &Value| v.get("nd").is_some();
            let nums = model(&x) && model(&y);
            let skip = x.get(name) == Some(yv)
                || (name == "material" && nums)
                || (matches!(name.as_str(), "nd" | "vd" | "dpgf") && !nums)
                || matches!(name.as_str(), "n" | "c" | "stop")
                || (name == "t" && in_air.contains(&j))
                || (name == "semi" && s0.surfaces[j].semi_auto && sk.surfaces[j].semi_auto)
                // 自動の機械半径（玉の半径）は半直径から決まる
                || (name == "mech"
                    && s0.surfaces[j].mech_semi.is_none()
                    && sk.surfaces[j].mech_semi.is_none())
                || derived(s0, j, name);
            // 往路を戻る鏡にまとめた戻りの面は往きの面から決まる（往きと違う値なら、状態ごとの系の確かめで落ちる）
            // 往路を戻る鏡の厚さも戻りの空気（往きの空気）が受け持つ
            if skip || a.folded.contains(&j) || (name == "t" && Some(j) == a.back_mirror) {
                continue;
            }
            let is_cb = s0.surfaces[j].typ() == SurfType::CoordBrk;
            let (id, i) = if is_cb { &a.cb[j] } else { &a.face[j] }.as_ref()?;
            let val = match name.as_str() {
                "mirror" => return None,
                "r" => json!(radius_of(sk.surfaces[j].c)),
                _ => yv.clone(),
            };
            let f = (edits.entry(id.clone()).or_default())
                .entry((is_cb, *i, j))
                .or_default();
            // x の向きの断面を別に持つ構成には、元の構成と同じ値の断面も書く
            if name == "bic_free" && val == true {
                for k in ["bic_cx", "bic_kx"] {
                    f.insert(k.into(), y.get(k)?.clone());
                }
            }
            f.insert(name.clone(), val);
        }
    }
    for (id, m) in edits {
        // 上書きの値はブロックを光が進む向きの符号（系の面 j の前の鏡の数で直す）
        let mut es: Vec<Value> = Vec::new();
        for ((cb, i, j), f) in m {
            let signs = lensbench_project::surface_edit::signs_at(s0, j);
            let set = lensbench_project::surface_edit::fields_to_set(&f, cb, signs).ok()?;
            es.push(match cb {
                true => json!({ "coordinate_break": i, "set": set }),
                false => json!({ "surface": i, "set": set }),
            });
        }
        set.entry(id).or_insert_with(|| json!({}))["surface_edits"] = json!(es);
    }
    // 絞りの面（移した先のブロックに stop。文書は状態の絞りがあると基本の絞りを外す）
    let stop = |s: &System| s.surfaces.iter().position(|d| d.stop);
    if stop(s0) != stop(sk) {
        let (nb, ni) = a.face.get(stop(sk)?)?.clone()?;
        set.entry(nb).or_insert_with(|| json!({}))["stop"] = json!(ni);
    }
    Some(set)
}

/// 面 j の値 name が、ソルブ・ピックアップ・マクロで決まるか（構成で違っても状態の値にしない）
fn derived(s: &System, j: usize, name: &str) -> bool {
    let solve = |curv: bool| {
        s.solves
            .iter()
            .any(|q| q.surf == j && q.kind.is_curv() == curv)
    };
    let by_solve = match name {
        "t" => solve(false),
        "r" => solve(true),
        _ => false,
    };
    by_solve
        || s.pickups.iter().any(|q| q.dst == j)
        || (matches!(name, "k" | "semi" | "mech" | "asph")
            && s.macro_parms.iter().any(|q| q.surf == j))
}

/// 曲率 c の面の半径（平面は 0）。1/半径 が c に戻る値があればそれ。どの f64 の逆数にもならない曲率もあるので
/// （OpticStudio の CURV の 16 桁の値で 4 面に 1 つほど）、無ければ 1/半径 が c に最も近い値（曲率は最後の桁だけ違う）
#[doc(hidden)]
pub fn radius_of(c: f64) -> f64 {
    if c == 0.0 {
        return 0.0;
    }
    let mut r = 1.0 / c;
    let mut best = r;
    // 1/(1/c) が c に戻らなければ、隣の値を少し探す
    for _ in 0..8 {
        if 1.0 / r == c {
            return r;
        }
        if (1.0 / r - c).abs() < (1.0 / best - c).abs() {
            best = r;
        }
        r = if 1.0 / r > c {
            r.next_up()
        } else {
            r.next_down()
        };
    }
    best
}

/// 系 s の面の曲率を、半径で書いて読み直した値に（[`radius_of`] で最後の桁が変わる面だけ変わる）。座標ブレークと、
/// ソルブ・ピックアップで決まる曲率はそのまま
fn as_written(s: &System) -> Option<System> {
    let snap: Vec<(usize, f64)> = (1..s.surfaces.len().saturating_sub(1))
        .filter(|&j| s.surfaces[j].typ() != SurfType::CoordBrk && !derived(s, j, "r"))
        .map(|j| (j, 1.0 / radius_of(s.surfaces[j].c)))
        .filter(|&(j, c)| c != s.surfaces[j].c && s.surfaces[j].c != 0.0)
        .collect();
    let mut t = s.clone();
    if snap.is_empty() {
        return Some(t);
    }
    // ソルブ・ピックアップ・自動の半直径は直した曲率で求め直す（展開した系と同じ）
    t.edit(|rx| {
        for (j, c) in snap {
            rx.surfaces[j].c = c;
        }
        Ok(())
    })
    .ok()?;
    Some(t)
}

/// 鏡の面 a（光の進む向き）を鏡のブロックに。標準面で開口・膜・傾きが無ければ半径・コーニックで、ほかは行で
fn mirror_block(a: &lensbench_core::surface::Surface, id: &str) -> Option<Value> {
    use lensbench_core::surface::Aperture;
    let plain = a.typ() == SurfType::Standard
        && matches!(a.ap, Aperture::None)
        && a.coat.is_empty()
        && a.figure_error.is_none()
        && !a.ignore
        && !a.semi_auto
        && a.before.is_none()
        && a.after == lensbench_core::surface::After::None;
    if plain {
        let mut f = json!({ "radius": radius_of(a.c), "conic": a.k });
        if a.semi != 0.0 {
            f["semi"] = json!(a.semi);
        }
        return Some(json!({"type": "mirror", "id": id, "surface": f }));
    }
    let r = lensbench_project::mirror_surface(a).ok()?;
    Some(json!({"type": "mirror", "id": id, "surface": r }))
}

/// 分けたプロジェクトと、系の面とブロックの対応
#[doc(hidden)]
pub struct Parts {
    pub v: Value,
    /// 系の面 → (ブロック id, ブロックの面)（座標ブレーク・物体・像は None）
    face: Vec<Option<(String, usize)>>,
    /// 座標ブレークの系の面 → (ブロック id, ブロックの座標ブレークだけを数えた番号)
    cb: Vec<Option<(String, usize)>>,
    /// 空気のブロックの blocks の位置・その前のブロックの id・厚さを持つ系の面
    airs: Vec<(usize, String, usize)>,
    /// まとめ方
    how: Merge,
    /// 鏡にまとめて、要素に書かなくなった系の面（往路を戻る鏡の戻りの面と、鏡の傾きの座標ブレーク）
    folded: BTreeSet<usize>,
    /// 往路を戻る鏡の面
    back_mirror: Option<usize>,
    /// 玉の置き方にした座標ブレークの面（[`collapse_placed`]）
    placed: Vec<usize>,
    /// 折り曲げの角にした座標ブレークのうち 1 つの軸だけの傾きの面と、展開が書く順（鏡の前は 0、後は 1）
    one_axis: Vec<(usize, u8)>,
}

impl Parts {
    /// 往路を戻る鏡が受け持つピックアップ（戻りの面へのもの、鏡の厚さへのもの）か
    fn drops(&self, q: &lensbench_core::pickup::Pickup) -> bool {
        self.folded.contains(&q.dst)
            || (Some(q.dst) == self.back_mirror && q.what == lensbench_core::param::Kind::Thick)
    }

    /// 組合せの系と比べる元の系: 往路を戻る鏡が受け持つピックアップを除いたもの（値はそのまま）
    fn compared(&self, s: &System) -> System {
        let mut t = s.clone();
        let cbs: Vec<usize> = self
            .folded
            .iter()
            .chain(&self.placed)
            .copied()
            .filter(|&j| s.surfaces[j].typ() == SurfType::CoordBrk)
            .collect();
        if s.pickups.iter().any(|q| self.drops(q)) || !cbs.is_empty() {
            // 値はピックアップを解いたまま。鏡の傾きにした座標ブレークの半直径は追跡に効かない（鏡の傾きの座標ブレークは 0）。
            // 除く・半直径を変えるだけなので失敗しない（失敗したら元のまま比べ、違うと出る）
            let _ = t.edit(|rx| {
                rx.pickups.retain(|q| !self.drops(q));
                for &j in &cbs {
                    rx.surfaces[j].semi = 0.0;
                    rx.surfaces[j].semi_auto = false;
                }
                // 1 つの軸だけの傾きは、当てる順によらない（展開が書く順にそろえて比べる）
                for &(j, order) in &self.one_axis {
                    if let Some((_, o)) = rx.surfaces[j].cb_mut() {
                        *o = order;
                    }
                }
                Ok(())
            });
        }
        t
    }
}

/// 面を要素に分け、`how` の形にまとめる。まとめる所が無ければ None（[`Merge::Plain`] は面のとおり）
#[doc(hidden)]
pub fn split_parts(s: &System, p: &Value, how: Merge) -> Option<Parts> {
    if s.surfaces.len() < 3 {
        return None;
    }
    let img = s.surfaces.len() - 1;
    let mut blocks = Vec::new();
    // ブロックの系の面の範囲（空気は None）
    let mut ranges: Vec<Option<(usize, usize)>> = Vec::new();
    // 系の面 → (ブロック id, ブロックの面)
    let mut face: Vec<Option<(String, usize)>> = vec![None; img + 1];
    let mut cb: Vec<Option<(String, usize)>> = vec![None; img + 1];
    let mut stop: Option<(String, usize)> = None;
    let mut airs = Vec::new();
    // 面を光の進む向きで（ブロックは向きで書き、鏡の後は展開が裏返す）。鏡の後の面は裏返し、厚さの符号を返す
    let mut dirs = Vec::with_capacity(img + 1);
    let mut par = 1.0;
    for a in &s.surfaces {
        let mut a = a.clone();
        if par < 0.0 {
            a.flip_z().ok()?;
            a.t = -a.t;
        }
        if a.is_mirror() {
            par = -par;
        }
        dirs.push(a);
    }
    // 面 j を SurfSpec の JSON に（書けない面は None）。玉の中の面は Jones にしない
    let surf = |j: usize, last: bool, in_lens: bool| -> Option<Value> {
        let a = &dirs[j];
        if in_lens && a.is_mirror() {
            // 玉の中の鏡: 面の行で、厚さは鏡の後の向き（光の進む向きで正）
            let mut m = a.clone();
            m.t = -m.t;
            return serde_json::to_value(lensbench_project::lens_mirror_spec(&m).ok()?).ok();
        }
        if (in_lens && a.typ() == SurfType::Jones)
            || (!a.mat.is_medium() && a.typ() != SurfType::CoordBrk)
        {
            return None;
        }
        let mut x = serde_json::to_value(lensbench_project::surface_spec(a, last).ok()?).ok()?;
        // 曲率は半径で書く（1/半径 が曲率に戻る値。系と同じ値にする）
        if let Some(o) = x.as_object_mut() {
            if o.remove("c").is_some() {
                o.insert("radius".into(), json!(radius_of(a.c)));
            }
            if last {
                o.remove("t");
                o.remove("medium");
            }
        }
        Some(x)
    };
    // 面 j の後が空気か（座標ブレーク・鏡は前の媒質のまま）
    let mut air = Vec::with_capacity(img + 1);
    for a in &s.surfaces {
        let prev = air.last().copied().unwrap_or(true);
        air.push(if a.mat.is_medium() {
            a.mat.is_air()
        } else {
            prev
        });
    }
    let (mut nl, mut ns, mut nm) = (0, 0, 0);
    // 最後の間隔を満たす媒質（液浸）
    let mut fill: Option<String> = None;
    let mut j = 1;
    while j < img {
        let id;
        let k;
        if s.surfaces[j].is_mirror() {
            // 空気中の鏡: 鏡のブロック（半径・コーニックで書けなければ行で）
            k = j;
            nm += 1;
            id = format!("M{nm}");
            blocks.push(mirror_block(&dirs[j], &id)?);
        } else if air[j] {
            // 空気中の面 1 つ: 面の並び（絞りならブロックの stop で。座標ブレークもここ）
            k = j;
            ns += 1;
            id = format!("S{ns}");
            blocks
                .push(json!({ "type": "surfaces", "id": id, "surfaces": [surf(j, true, false)?] }));
        } else {
            // ガラスに入る面から、空気に出る面までが 1 つの玉
            let mut e = j;
            while e < img && !air[e] {
                e += 1;
            }
            if e >= img {
                // 像空間が空気でない（液浸）: 最後の面までが玉（1 面なら面の並び）で、後ろの間隔をその媒質で満たす
                if img - 1 < j || !s.surfaces[img - 1].mat.is_medium() {
                    return None;
                }
                fill = Some(match &s.surfaces[img - 1].mat {
                    lensbench_core::material::Material::Index(nd) => format!("{nd}"),
                    m => m.name(),
                });
                e = img - 1;
            }
            k = e;
            if k == j {
                ns += 1;
                id = format!("S{ns}");
                blocks.push(
                    json!({ "type": "surfaces", "id": id, "surfaces": [surf(j, true, false)?] }),
                );
            } else {
                nl += 1;
                id = format!("L{nl}");
                let ss = (j..=k)
                    .map(|x| surf(x, x == k, true))
                    .collect::<Option<Vec<_>>>()?;
                blocks.push(json!({ "type": "lens", "id": id, "source": { "surfaces": ss } }));
            }
        }
        // ブロックの面の番号は座標ブレークを除いて数える（座標ブレークは面の上書き・操作で指せない）
        let (mut i, mut ci) = (0, 0);
        for x in j..=k {
            if s.surfaces[x].typ() == SurfType::CoordBrk {
                if s.surfaces[x].stop {
                    return None;
                }
                cb[x] = Some((id.clone(), ci));
                ci += 1;
                continue;
            }
            face[x] = Some((id.clone(), i));
            if s.surfaces[x].stop {
                stop = Some((id.clone(), i));
            }
            i += 1;
        }
        // 鏡の後の空気は鏡の後の向きで（dirs の鏡の面は鏡の前の向きのまま）
        let t = if s.surfaces[k].is_mirror() {
            -dirs[k].t
        } else {
            dirs[k].t
        };
        ranges.push(Some((j, k)));
        ranges.push(None);
        airs.push((blocks.len(), id.clone(), k));
        match fill.take() {
            Some(m) => blocks.push(
                json!({ "type": "air", "t": t, "medium": lensbench_project::medium_json(&m) }),
            ),
            None => blocks.push(json!({ "type": "air", "t": t })),
        }
        j = k + 1;
    }
    let mut folded = BTreeSet::new();
    // 往路を戻る鏡の面（その厚さは戻りの空気が受け持つ）
    let mut back_mirror = None;
    let mut placed = Vec::new();
    // 往路を戻る鏡にまとめた戻りの面 → 同じ往きの面（戻りの面のソルブはブロックの面の back で書く）
    let mut back_of = BTreeMap::new();
    let mut one_axis = Vec::new();
    if how == Merge::Fold {
        let cbs = collapse_folds(s, &mut blocks, &mut ranges, &mut airs)?;
        if cbs.iter().any(|&x| s.surfaces[x].stop) || cbs.contains(&s.glrs) {
            return None;
        }
        // 後の座標ブレークの傾きが前のピックアップなら、鏡の角 1 つで足りる。ほかのピックアップは書く所が無くなる
        let same = |q: &lensbench_core::pickup::Pickup| {
            (cbs.chunks(2)).any(|c| c == [q.src, q.dst])
                && (q.scale, q.offset) == (1.0, 0.0)
                && q.from.is_none_or(|w| w == q.what)
        };
        if (s.pickups.iter()).any(|q| cbs.contains(&q.dst) && !same(q)) {
            return None;
        }
        for &x in &cbs {
            cb[x] = None;
        }
        let single = |x: usize| s.surfaces[x].cb().iter().filter(|v| **v != 0.0).count() == 1;
        one_axis = (cbs.iter().zip([0, 1].into_iter().cycle()))
            .filter(|(&x, _)| single(x))
            .map(|(&x, order)| (x, order))
            .collect();
        folded = cbs.into_iter().collect();
    }
    if how == Merge::Back {
        // 座標ブレークで挟んだ玉は玉の置き方に（往路を戻る鏡は置き方ごと戻る）
        placed = collapse_placed(s, &mut blocks, &mut ranges, &mut airs)?;
        for &x in &placed {
            cb[x] = None;
        }
        let (f, m, b) = fold_double_pass(s, &mut blocks, &ranges, &mut airs)?;
        back_of = b;
        back_mirror = Some(m);
        for &x in &f {
            face[x] = None;
            cb[x] = None;
        }
        if f.iter().any(|&x| s.surfaces[x].stop) || f.contains(&s.glrs) {
            return None;
        }
        folded = f;
    }
    let at = |j: usize| -> Option<Value> {
        if let Some(&y) = back_of.get(&j) {
            let (b, i) = face.get(y)?.as_ref()?;
            return Some(json!({ "block": b, "surface": i, "back": true }));
        }
        let (b, i) = face.get(j)?.as_ref()?;
        Some(json!({ "block": b, "surface": i }))
    };
    if let Some((b, i)) = &stop {
        blocks.iter_mut().find(|x| x["id"] == b.as_str())?["stop"] = json!(i);
    }
    let mut ops = Vec::new();
    // マクロはプロジェクトの macros（系と同じ並び）を名前で指す。同じ名前のマクロが 2 つあれば分けない
    let mname = |i: u16| -> Option<String> {
        let n = &s.macros.get(i as usize)?.name;
        (s.macros
            .iter()
            .filter(|m| m.name.eq_ignore_ascii_case(n))
            .count()
            == 1)
            .then(|| n.clone())
    };
    // 戻りの面のソルブは往きの面の back で書く。戻りの面のマクロは書けない（まとめない）。戻りの面と折り曲げの角にした
    // 座標ブレークへのピックアップは要らなくなる
    if s.macro_parms.iter().any(|q| folded.contains(&q.surf)) {
        return None;
    }
    for q in &s.solves {
        let (kind, value, param, other) = lensbench_core::solves::solve_kind_info(q.kind);
        let mut o = json!({ "op": "add_solve", "surface": at(q.surf)?, "kind": kind,
            "value": value });
        match q.kind {
            SolveKind::MacroCurv { index } | SolveKind::MacroThick { index } => {
                o["macro"] = json!(mname(index)?)
            }
            _ => o["param"] = json!(param),
        }
        if let Some(x) = other {
            o["other"] = at(x)?;
        }
        ops.push(o);
    }
    // 円錐・半直径・面タイプのパラメータのマクロのソルブ
    for q in &s.macro_parms {
        ops.push(
            json!({ "op": "add_macro_solve", "surface": at(q.surf)?, "macro": mname(q.id)?,
            "what": q.what.name() }),
        );
    }
    let drop = |q: &lensbench_core::pickup::Pickup| {
        folded.contains(&q.dst)
            || (Some(q.dst) == back_mirror && q.what == lensbench_core::param::Kind::Thick)
    };
    for q in &s.pickups {
        if drop(q) {
            continue;
        }
        let name = lensbench_core::pickup::pick_kind_name;
        // 座標ブレークの値のピックアップは座標ブレークの番号で指す
        let any = |j: usize| -> Option<Value> {
            at(j).or_else(|| {
                let (b, i) = cb.get(j)?.as_ref()?;
                Some(json!({ "block": b, "surface": i, "coordbrk": true }))
            })
        };
        let mut o = json!({ "op": "add_pickup", "dst": any(q.dst)?, "src": any(q.src)?,
            "what": name(q.what), "scale": q.scale, "offset": q.offset });
        if let Some(w) = q.from {
            o["from"] = json!(name(w));
        }
        ops.push(o);
    }
    // 操作は当てる面（surface・dst）のブロックに、面はそのブロックの面の番号で
    for mut o in ops {
        let key = if o.get("dst").is_some() {
            "dst"
        } else {
            "surface"
        };
        let b = o[key]["block"].as_str()?.to_string();
        // 座標ブレーク・戻りの面はブロックの面の形のまま（ブロックの面の番号は座標ブレークを数えない）
        if o[key]["coordbrk"] != true && o[key]["back"] != true {
            o[key] = o[key]["surface"].clone();
        }
        let blk = blocks.iter_mut().find(|x| x["id"] == b.as_str())?;
        match blk["surface_ops"].as_array_mut() {
            Some(a) => a.push(o),
            None => blk["surface_ops"] = json!([o]),
        }
    }
    // 固定の機械半径（.zmx の MEMA の固定・マルチコンフィグの MCSD）とチップゾーン（CHZN）は面の欄に無いので、ブロックの面の
    // 上書きに（GUI の表の機械半径・チップゾーンの列と同じ）
    for (j, d) in s.surfaces.iter().enumerate().take(img).skip(1) {
        let mut f = Map::new();
        if let Some(m) = d.mech_semi {
            f.insert("mech".into(), json!(m));
        }
        if d.chip_zone != 0.0 {
            f.insert("chip".into(), json!(d.chip_zone));
        }
        if f.is_empty() {
            continue;
        }
        let (b, i) = face.get(j)?.as_ref()?;
        let blk = blocks.iter_mut().find(|x| x["id"] == b.as_str())?;
        use lensbench_project::surface_edit::{fields_to_set, Signs};
        let set = fields_to_set(&f, false, Signs::SAME).ok()?;
        let e = json!({ "surface": i, "set": set });
        match blk["surface_edits"].as_array_mut() {
            Some(a) => a.push(e),
            None => blk["surface_edits"] = json!([e]),
        }
    }
    let mut v = p.clone();
    v["blocks"] = json!(blocks);
    if let Some(o) = v.as_object_mut() {
        o.remove("glrs");
    }
    // 系の面を分けたブロックの面に（物体面・像面はそのまま）
    let surf = |j: usize| -> Option<Value> {
        match j {
            0 => Some(json!("object")),
            j if j >= img => Some(json!("image")),
            j => at(j),
        }
    };
    if s.glrs != 1 {
        v["glrs"] = surf(s.glrs)?;
    }
    if let lensbench_core::system::FieldType::Solve(cond) = &s.field_type {
        use lensbench_core::system::FieldCond as C;
        let sv = &mut v["fields"]["solve"];
        match *cond {
            C::Position { surf: j } => sv["surface"] = surf(j)?,
            C::DirSum { s1, s2 } | C::DirDiff { s1, s2 } => {
                sv["s1"] = surf(s1)?;
                sv["s2"] = surf(s2)?;
            }
        }
    }
    if !s.macros.is_empty() {
        v["macros"] = serde_json::to_value(&s.macros).ok()?;
    }
    Some(Parts {
        v,
        face,
        cb,
        airs,
        how,
        folded,
        back_mirror,
        placed,
        one_axis,
    })
}

/// 傾きだけの座標ブレーク（厚さ 0）・空気 0・鏡・空気 0・同じ傾きの座標ブレーク・空気の並びを、折り曲げの角（`fold`）を持つ
/// 鏡と空気にする（展開の `fold` と同じ形）。そのままだと、鏡の傾きは 0 で、本当の傾きが前後の座標ブレークにある。2 軸の
/// 傾きは、前が偏心から・後が傾きからの順のものだけ。鏡にした座標ブレークの面を（前, 後）の順に返す（無ければ None）
fn collapse_folds(
    s: &System,
    blocks: &mut Vec<Value>,
    ranges: &mut Vec<Option<(usize, usize)>>,
    airs: &mut Vec<(usize, String, usize)>,
) -> Option<Vec<usize>> {
    let mut done = Vec::new();
    let mut i = 0;
    while i + 5 < blocks.len() {
        let fold = || {
            let cb_at = |i: usize| -> Option<usize> {
                let (j, k) = ranges[i]?;
                (j == k && s.surfaces[j].typ() == SurfType::CoordBrk).then_some(j)
            };
            let zero = |i: usize| blocks[i]["type"] == "air" && blocks[i]["t"] == json!(0.0);
            let (c1, c2) = (cb_at(i)?, cb_at(i + 4)?);
            let a = s.surfaces[c1].cb();
            let [dx, dy, tx, ty, tz] = a;
            let tilt_only = [dx, dy, tz] == [0.0; 3] && (tx != 0.0 || ty != 0.0);
            let orders = (s.surfaces[c1].cb_order(), s.surfaces[c2].cb_order());
            (blocks[i + 2]["type"] == "mirror"
                && zero(i + 1)
                && zero(i + 3)
                && tilt_only
                && a == s.surfaces[c2].cb()
                && (tx == 0.0 || ty == 0.0 || orders == (0, 1)))
                .then_some((c1, c2, [tx, ty]))
        };
        let Some((c1, c2, angles)) = fold() else {
            i += 1;
            continue;
        };
        let mut m = blocks[i + 2].clone();
        m["fold"] = json!(angles);
        let id = m["id"].as_str()?.to_string();
        let air = blocks[i + 5].clone();
        blocks.splice(i..i + 6, [m, air]);
        let mirror = ranges[i + 2];
        ranges.splice(i..i + 6, [mirror, None]);
        // 座標ブレークの後・鏡の後の空気（0）は消え、後の座標ブレークの後の空気が鏡の後の空気になる
        airs.retain(|(ai, ..)| *ai < i || *ai >= i + 5);
        for (ai, aid, _) in airs.iter_mut().filter(|(ai, ..)| *ai >= i + 5) {
            if *ai == i + 5 {
                aid.clone_from(&id);
            }
            *ai -= 4;
        }
        done.extend([c1, c2]);
        i += 2;
    }
    (!done.is_empty()).then_some(done)
}

/// 座標ブレークで挟んだ玉（偏心・傾きの座標ブレーク（順序 0、厚さ 0）・空気 0・玉・空気 0・戻しの座標ブレーク（順序 1）・空気）を、
/// 置き方（`decenter`・`tilt`）つきの玉と空気にする（展開の置き方と同じ形）。鏡の前の玉は置き方を座標ブレークから読み、
/// 戻しの座標ブレークの厚さから戻りの分を引いた空気にする。鏡の後の玉（戻り）は形だけ玉にする（往路を戻る鏡にまとめれば
/// 消え、まとめられなければ None）。値まで同じかは、呼び手が組合せの系と元の系を比べて確かめる。玉にした座標ブレークの面を返す
fn collapse_placed(
    s: &System,
    blocks: &mut Vec<Value>,
    ranges: &mut Vec<Option<(usize, usize)>>,
    airs: &mut Vec<(usize, String, usize)>,
) -> Option<Vec<usize>> {
    let air_t = |b: &[Value], i: usize| b.get(i).filter(|x| x["type"] == "air")?["t"].as_f64();
    let mut done = Vec::new();
    let mut i = 0;
    while i + 5 < blocks.len() {
        let cb_at = |i: usize| -> Option<usize> {
            let (j, k) = ranges.get(i).copied().flatten()?;
            (j == k && blocks[i]["type"] == "surfaces" && s.surfaces[j].typ() == SurfType::CoordBrk)
                .then_some(j)
        };
        let (Some(c1), Some(c2)) = (cb_at(i), cb_at(i + 4)) else {
            i += 1;
            continue;
        };
        let (a, b) = (&s.surfaces[c1], &s.surfaces[c2]);
        if blocks[i + 2]["type"] != "lens"
            || a.cb_order() != 0
            || b.cb_order() != 1
            || air_t(blocks, i + 1) != Some(0.0)
            || air_t(blocks, i + 3) != Some(0.0)
        {
            i += 1;
            continue;
        }
        let (lj, lk) = ranges[i + 2]?;
        let mut t = air_t(blocks, i + 5)?;
        let mut lens = blocks[i + 2].clone();
        if blocks
            .iter()
            .position(|b| b["type"] == "mirror")
            .is_none_or(|m| i < m)
        {
            // 往き: 置き方を読む。戻しの座標ブレークは傾きを戻し、偏心は玉の長さ l の分（置き方の展開と同じ）
            let [dx, dy, tx, ty, tz] = a.cb();
            let [dx2, dy2, ux, uy, uz] = b.cb();
            if [ux, uy, uz] != [-tx, -ty, -tz] {
                return None;
            }
            let l: f64 = (lj..lk).map(|x| s.surfaces[x].t).sum();
            let (rx, ry) = (-dx - dx2, -dy - dy2);
            let rz = (l * l - rx * rx - ry * ry).max(0.0).sqrt() * l.signum();
            t -= l - rz;
            lens["decenter"] = json!([dx, dy]);
            lens["tilt"] = json!([tx, ty, tz]);
        }
        let id = lens["id"].clone();
        blocks.splice(i..i + 6, [lens, json!({ "type": "air", "t": t })]);
        ranges.splice(i..i + 6, [Some((c1, c2)), None]);
        // 空気の位置: 座標ブレークの後・玉の後の空気は消え、戻しの後の空気が玉の後の空気になる
        let mut na = Vec::new();
        for (ai, aid, k) in airs.drain(..) {
            match ai {
                x if x < i => na.push((x, aid, k)),
                x if x == i + 5 => na.push((i + 1, id.as_str()?.to_string(), k)),
                x if x > i + 5 => na.push((x - 4, aid, k)),
                _ => {}
            }
        }
        *airs = na;
        done.extend([c1, c2]);
        i += 2;
    }
    Some(done)
}

/// ダブルパスの blocks（`ranges` はブロックの系の面の範囲、空気は None）を、往きの要素と往路を戻る鏡（`back`）に書き換える。
/// 形: 往きの要素と空気 E₀ A₀ … Eₙ₋₁ Aₙ₋₁、鏡の核（鏡 M、または傾きの座標ブレーク C₁ 空気(0) M 空気(0) C₂）、
/// 鏡の後の空気、戻りの要素 Eₙ₋₁′ … E₀′（往きと同じ種類・面の数で逆の順、間に空気）、その後ろ。
/// 戻りの要素と鏡の後の空気を除き、E₀′ の後の空気からを鏡の後に続ける。要素に書かなくなった系の面と、鏡の面を返す。
/// 値まで同じかは、呼び手が組合せの系と元の系を比べて確かめる
fn fold_double_pass(
    s: &System,
    blocks: &mut Vec<Value>,
    ranges: &[Option<(usize, usize)>],
    airs: &mut Vec<(usize, String, usize)>,
) -> Option<(BTreeSet<usize>, usize, BTreeMap<usize, usize>)> {
    let bm = blocks.iter().position(|b| b["type"] == "mirror")?;
    let is_air = |i: usize| blocks.get(i).is_some_and(|b| b["type"] == "air");
    let air_t = |i: usize| blocks.get(i).and_then(|b| b["t"].as_f64());
    // 鏡の傾き: 鏡の前後の、傾きだけの座標ブレーク（前は順序 0 で (tx, ty)、後は順序 1 で (−tx, −ty)）
    let cb_of = |i: usize| -> Option<([f64; 5], u8, f64)> {
        let (j, k) = ranges.get(i).copied().flatten()?;
        let d = &s.surfaces[j];
        (j == k && blocks[i]["type"] == "surfaces" && d.typ() == SurfType::CoordBrk)
            .then(|| (d.cb(), d.cb_order(), d.t))
    };
    let (bf, bc, tilt) = match (bm.checked_sub(2).and_then(cb_of), cb_of(bm + 2)) {
        (Some((c1, 0, _)), Some((c2, 1, _)))
            if c1[0] == 0.0
                && c1[1] == 0.0
                && c1[4] == 0.0
                && c2[0] == 0.0
                && c2[1] == 0.0
                && c2[4] == 0.0
                && c2[2] == -c1[2]
                && c2[3] == -c1[3]
                && air_t(bm - 1) == Some(0.0)
                && air_t(bm + 1) == Some(0.0) =>
        {
            (bm - 2, bm + 2, Some([c1[2], c1[3]]))
        }
        _ => (bm, bm, None),
    };
    // 往きの要素（空気でないブロック）。間は空気が 1 つずつ
    let fwd: Vec<usize> = (0..bf).filter(|&i| !is_air(i)).collect();
    let n = fwd.len();
    if n == 0
        || bf != 2 * n
        || fwd
            .iter()
            .any(|&i| !is_air(i + 1) || blocks[i]["type"] == "mirror")
        || !is_air(bc + 1)
    {
        return None;
    }
    // 戻りの要素: 往きと逆の順で、同じ種類・同じ面の数。戻りの面 → 同じ往きの面（逆の順にたどる）
    let nsurf = |i: usize| ranges[i].map(|(j, k)| k - j);
    let mut back_of = BTreeMap::new();
    for (q, &e) in fwd.iter().rev().enumerate() {
        let r = bc + 2 + 2 * q;
        if !is_air(r + 1) || blocks[r]["type"] != blocks[e]["type"] || nsurf(r) != nsurf(e) {
            return None;
        }
        if let (Some((jr, kr)), Some((_, ke))) = (ranges[r], ranges[e]) {
            back_of.extend((jr..=kr).map(|x| (x, ke - (x - jr))));
        }
    }
    let tail = bc + 2 * n + 1;
    // 要素に書かなくなる系の面: 戻りの要素の面と、鏡の傾きの座標ブレーク
    let mut folded = BTreeSet::new();
    for i in (bf..=bc).chain(bc + 2..tail) {
        if i == bm {
            continue;
        }
        if let Some((j, k)) = ranges[i] {
            folded.extend(j..=k);
        }
    }
    let mut m = blocks[bm].clone();
    m["back"] = json!(true);
    // 往路を戻る鏡の傾きは鏡だけの傾き（置き方の tilt）
    if let Some([tx, ty]) = tilt {
        m["tilt"] = json!([tx, ty, 0.0]);
    }
    let mid = m["id"].as_str()?.to_string();
    let mut out: Vec<Value> = blocks[..bf].to_vec();
    out.push(m);
    out.extend(blocks[tail..].iter().cloned());
    // 空気の位置: 往きの空気はそのまま、E₀′ の後の空気からは鏡の後へ詰める（E₀′ の後の空気の前の要素は鏡）
    let shift = tail - bf - 1;
    let mut na = Vec::new();
    for (ai, id, k) in airs.drain(..) {
        if ai < bf {
            na.push((ai, id, k));
        } else if ai == tail {
            na.push((ai - shift, mid.clone(), k));
        } else if ai > tail {
            na.push((ai - shift, id, k));
        }
    }
    *airs = na;
    *blocks = out;
    Some((folded, ranges[bm]?.0, back_of))
}
