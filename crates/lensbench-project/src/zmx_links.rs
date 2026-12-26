//! zmx ブロックの展開で、取り込んだ .zmx の ZPL マクロとマクロのソルブを展開した系へ持ち越す

use lensbench_core::coord_return::{CoordReturn, ReturnMode};
use lensbench_core::material::Material;
use lensbench_core::param::Kind;
use lensbench_core::pickup::Pickup;
use lensbench_core::solves::Solve;
use lensbench_core::solves::SolveKind;
use lensbench_core::surface::Surface;
use lensbench_core::System;
use std::collections::HashMap;

/// zmx ブロックで取り込んだ .zmx のピックアップと厚さのソルブ（面番号は取り込んだ .zmx の番号）
pub(crate) struct ZmxLinks {
    pub(crate) path: String,
    /// 注意の文で取り込みを指す名前（ブロックの id、無ければ path）
    pub(crate) label: String,
    /// 取り込んだ向き（1 か、鏡の後で −1。曲率・厚さ・x と y の傾きの符号を返した）
    pub(crate) sign: f64,
    pub(crate) pickups: Vec<Pickup>,
    pub(crate) solves: Vec<Solve>,
    /// 座標の戻りのある座標ブレークと、その戻し方・戻り先の面
    pub(crate) returns: Vec<(usize, CoordReturn)>,
    /// 取り込んだ .zmx の像面の番号
    pub(crate) image: usize,
    /// 取り込んだ .zmx の物体面のコメント（面 1 から系の面 1 に取り込んだとき、系の物体面のコメントにする）
    pub(crate) obj_comment: String,
    /// 取り込んだ .zmx の物体空間の媒質（面 1 から系の面 1 に取り込んだとき、系の物体空間の媒質と違えば注意を出す）
    pub(crate) obj_mat: Material,
    /// 取り込んだ .zmx のマクロのソルブの注意（展開した系の注意にする）
    pub(crate) macro_notes: Vec<String>,
    /// 取り込んだ .zmx の、途中で止まるマクロのソルブ（ソルブを持ち越せずに値で固定するときに言う）
    pub(crate) macro_stops: Vec<lensbench_core::zpl_solve::MacroStop>,
    /// 取り込んだ .zmx の ZPL マクロと、パラメータ・円錐係数・半直径のマクロのソルブ（ソルブの番号は macros の番号）
    pub(crate) macros: Vec<lensbench_core::zpl_solve::Macro>,
    pub(crate) macro_parms: Vec<lensbench_core::zpl_solve::MacroParm>,
    /// ブロックの面（座標ブレークを除いて 0 から）ごとの、取り込んだ .zmx の面番号（ブロックの `stop: i` を引く）
    pub(crate) faces: Vec<usize>,
}

impl ZmxLinks {
    /// 値で固定するソルブ（取り込んだ .zmx の面 surf の量 what）が止まるマクロなら、その注意
    pub(crate) fn stopped(&self, surf: usize, what: Kind) -> Option<String> {
        let mut l = self.macro_stops.iter();
        let q = l.find(|q| q.surf == surf && q.what == what)?;
        Some(placed_note(&self.label, &q.text))
    }

    /// [`Self::stopped`] の、曲率・厚みのソルブ `q`
    pub(crate) fn stopped_solve(&self, q: &lensbench_core::solves::Solve) -> Option<String> {
        let curv = q.kind.is_curv();
        self.stopped(q.surf, if curv { Kind::Curv } else { Kind::Thick })
    }
}

/// ZPL マクロを取り込みごとに系のマクロの後ろに足し、パラメータ・円錐係数・半直径のマクロのソルブを、取り込んだ面に
/// 移して足す（at は（取り込み, 元の面）→ 展開した系の面）。鏡の後で符号の変わる量は、マクロの値をそのまま入れると
/// 向きが逆になるので、値で固定して warn に足す。取り込みごとのマクロの番号のずれを返す
pub(crate) fn carry_macros(
    s: &mut System,
    zpicks: &[ZmxLinks],
    at: &HashMap<(usize, usize), usize>,
    warn: &mut Vec<String>,
) -> lensbench_core::Result<Vec<usize>> {
    let mut moff = Vec::with_capacity(zpicks.len());
    for z in zpicks {
        moff.push(s.macros.len());
        if !z.macros.is_empty() {
            s.edit_raw(|rx| {
                rx.macros.extend(z.macros.iter().cloned());
                Ok(())
            })?;
        }
    }
    for (inst, z) in zpicks.iter().enumerate() {
        for q in &z.macro_parms {
            let Some(&k) = at.get(&(inst, q.surf)) else {
                continue;
            };
            if z.sign < 0.0 && turns(&s.surfaces[k], q.what) {
                warn.push(format!(
                    "import {}: the macro solve of surface {} {:?} is after a mirror, where the sign of the value is reversed (fixed to the value)",
                    z.label, q.surf, q.what
                ));
                warn.extend(z.stopped(q.surf, q.what));
                continue;
            }
            let q = lensbench_core::zpl_solve::MacroParm {
                surf: k,
                id: (q.id as usize + moff[inst]) as u16,
                ..*q
            };
            s.edit_raw(|rx| {
                rx.macro_parms.push(q);
                Ok(())
            })?;
        }
    }
    Ok(moff)
}

/// 取り込んだ座標の戻りを、展開した系の面に付け替えて足す（at は（取り込み, 元の面）→ 展開した系の面）。戻り先が範囲の
/// 外のもの、付けると値が変わるもの（厚さに後ろのブロックの空気が足されたなど）は、値で固定して warn に足す
pub(crate) fn carry_coord_returns(
    s: &mut System,
    zpicks: &[ZmxLinks],
    at: &HashMap<(usize, usize), usize>,
    warn: &mut Vec<String>,
) -> lensbench_core::Result<()> {
    for (inst, z) in zpicks.iter().enumerate() {
        for &(j, r) in &z.returns {
            let Some(&k) = at.get(&(inst, j)) else {
                continue;
            };
            let label = &z.label;
            let Some(&surf) = at.get(&(inst, r.surf)) else {
                if r.mode != ReturnMode::Off {
                    warn.push(format!(
                        "import {label}: surface {j} is a coordinate return to surface {} outside the range (fixed to the value)",
                        r.surf
                    ));
                }
                continue;
            };
            let mut n = s.clone();
            let kept = n.edit_raw(|rx| {
                rx.surfaces[k].coord_return = Some(CoordReturn { surf, ..r });
                Ok(())
            });
            let (a, b) = (&s.surfaces[k], &n.surfaces[k]);
            let near = |x: f64, y: f64| (x - y).abs() <= 1e-9 * (1.0 + x.abs());
            let same = near(a.t, b.t) && a.cb().iter().zip(b.cb()).all(|(x, y)| near(*x, y));
            if kept.is_ok() && same {
                *s = n;
            } else {
                warn.push(format!(
                    "import {label}: the coordinate return of surface {j} (to surface {}) changed in the expansion (fixed to the value)",
                    r.surf
                ));
            }
        }
    }
    Ok(())
}

/// 鏡の後に取り込むと符号の変わる量か（曲率・厚さと、座標ブレーク・面の前後の x・y の傾き、向きのある形の係数）
pub(crate) fn turns(d: &Surface, what: Kind) -> bool {
    match what {
        Kind::Curv | Kind::Thick | Kind::Radius => true,
        Kind::Before(i) | Kind::After(i) => matches!(i, 2 | 3),
        Kind::Parm(i) if d.is_coord_break() => matches!(i, 3 | 4),
        Kind::Parm(i) => {
            let mut m = d.clone();
            m.flip_z().is_ok() && m.parm(i) != d.parm(i)
        }
        _ => false,
    }
}

/// 曲率・厚さのマクロのソルブのマクロの番号を off だけずらす
pub(crate) fn shift_macro(kind: &mut SolveKind, off: usize) {
    if let SolveKind::MacroCurv { index } | SolveKind::MacroThick { index } = kind {
        *index = (*index as usize + off) as u16;
    }
}

/// 面 1 から系の面 1 に取り込んだ .zmx の物体面は、系の物体面（元の面 0 を指すピックアップを残す。値が合うかは
/// ピックアップを足すときに確かめる）。物体面のコメントも持ち越す。像面も同じ。物体空間の媒質が .zmx と系
/// （プロジェクトの `object` の `medium`）で違えば、その注意を返す
pub(crate) fn carry_object(
    s: &mut System,
    zpicks: &[ZmxLinks],
    at: &mut HashMap<(usize, usize), usize>,
) -> lensbench_core::Result<Vec<String>> {
    let mut warn = Vec::new();
    let img = s.image();
    for (inst, z) in zpicks.iter().enumerate() {
        // 系の最後の取り込みの .zmx の像面は、系の像面（像面の半直径のピックアップなど。値が合うかは
        // ピックアップを足すときに確かめる）
        let last = at
            .iter()
            .filter(|(k, _)| k.0 == inst)
            .map(|(_, &j)| j)
            .max();
        if let Some(l) = last {
            if l < img && !at.iter().any(|(k, &j)| k.0 != inst && j > l) {
                at.insert((inst, z.image), img);
            }
        }
        if at.get(&(inst, 1)) == Some(&1) {
            at.insert((inst, 0), 0);
            let m = &s.surfaces[0].mat;
            let air = crate::blocks::is_air;
            if !(air(m) && air(&z.obj_mat)) && *m != z.obj_mat {
                let (path, zm) = (&z.path, &z.obj_mat);
                warn.push(format!(
                    "{path}: the object-space medium of the .zmx ({zm}) differs from the project ({m}); the project one is used (change it with object medium)"
                ));
            }
            if !z.obj_comment.is_empty() && s.surfaces[0].comment.is_empty() {
                let c = z.obj_comment.clone();
                s.edit_raw(|rx| {
                    rx.surfaces[0].comment = c;
                    Ok(())
                })?;
            }
        }
    }
    Ok(warn)
}

/// 取り込んだファイルの注意 n を、展開した系の注意に。ファイルの面・マルチコンフィグの行の番号を言うものは、系の番号と
/// 取り違えないように取り込みの名前 label を頭に付ける。ほか（ガラスなど）はそのまま（取り込みごとに同じ文を並べない）
fn placed_note(label: &str, n: &str) -> String {
    match crate::notices::names_place(n) {
        true => format!("import {label}: {n}"),
        false => n.to_string(),
    }
}

/// 取り込み label の注意 from を、同じ文が無ければ to に足す（[`placed_note`] の形で）
pub(crate) fn add_notes(to: &mut Vec<String>, label: &str, from: &[String]) {
    for n in from {
        let n = placed_note(label, n);
        if !to.contains(&n) {
            to.push(n);
        }
    }
}

/// 取り込んだ .zmx のマクロのソルブの注意（解けずに保存された値で固定したもの）を持ち越す
pub(crate) fn carry_notes(rx: &mut lensbench_core::Prescription, zpicks: &[ZmxLinks]) {
    for z in zpicks {
        add_notes(&mut rx.macro_notes, &z.label, &z.macro_notes);
    }
}

/// プロジェクトの `object` の行から物体面を作る（厚さは呼ぶ側が `object_distance` で入れる）。`medium` は物体空間の
/// 媒質（液浸など。省略は空気）
pub(crate) fn object_surface(r: Option<&crate::sysfile_v2::Row>) -> Result<Surface, String> {
    // 書いていない物体面は平面で、半直径は自動（面の行の半直径の省略と同じ）
    let Some(r) = r else {
        return Ok(Surface {
            semi_auto: true,
            ..Surface::default()
        });
    };
    if r.stop
        || r.image
        || r.t != 0.0
        || r.coordinate_break.is_some()
        || r.before.is_some()
        || r.after.is_some()
    {
        return Err(
            "object: stop, image, t, coordinate_break, before and after can't be written".into(),
        );
    }
    let mut r = r.clone();
    r.object = false;
    crate::sysfile_v2::read::surface(r).map_err(|e| format!("object: {e}"))
}

/// 系の膜ファイル: プロジェクトの `coating_file`（base から。そこに無い相対パスは .zmx の膜ファイルと同じく
/// 材料の検索フォルダ dirs からも探す）、無ければ取り込んだ .zmx の膜ファイル（違うファイルの .zmx が
/// 2 つ以上なら最初のもの）、無ければ置いた品のカタログの膜ファイル（items の最初の、あるもの）。違えば注意。
/// 品の膜が系の膜ファイルに無い（ファイルが無い・読めないを含む）ときも注意（偏光・透過の計算がその面で止まる）
#[allow(clippy::too_many_arguments)]
pub(crate) fn coating_file(
    rx: &mut lensbench_core::Prescription,
    zenv: &[(String, f64, f64, bool, Option<std::path::PathBuf>)],
    project: Option<&str>,
    items: &[crate::part_source::PlacedItem],
    base: &std::path::Path,
    dirs: &[std::path::PathBuf],
    warn: &mut Vec<crate::Note>,
) {
    use crate::{Note, NoteKind};
    let mut cofs = zenv.iter().filter_map(|z| Some((&z.0, z.4.as_ref()?)));
    if let Some((_, f)) = cofs.next() {
        rx.coating_file = Some(f.clone());
        if let Some((path, g)) = cofs.find(|(_, g)| *g != f) {
            warn.push(Note::new(NoteKind::Coating, None, format!(
                "{path}: the coating file {} differs from {} of an earlier .zmx; coatings are looked up in {}",
                g.display(),
                f.display(),
                f.display()
            )));
        }
    }
    if let Some(f) = project {
        let f = std::iter::once(base)
            .chain(dirs.iter().map(|d| d.as_path()))
            .map(|d| d.join(f))
            .find(|p| lensbench_core::vfs::exists(p))
            .unwrap_or_else(|| base.join(f));
        if let Some(g) = rx.coating_file.as_ref().filter(|g| **g != f) {
            warn.push(Note::new(NoteKind::Coating, None, format!(
                "the coating file {} of a .zmx differs from coating_file {}; coatings are looked up in {}",
                g.display(),
                f.display(),
                f.display()
            )));
        }
        rx.coating_file = Some(f);
    }
    item_coating_file(rx, items, warn);
}

/// 品の膜ファイル（[`coating_file`] の最後の段）。系の膜ファイルを絶対パスにするのもここ
fn item_coating_file(
    rx: &mut lensbench_core::Prescription,
    items: &[crate::part_source::PlacedItem],
    warn: &mut Vec<crate::Note>,
) {
    use crate::{Note, NoteKind};
    if rx.coating_file.is_none() {
        rx.coating_file = items
            .iter()
            .find(|it| lensbench_core::vfs::exists(&it.file))
            .map(|it| it.file.clone());
    }
    // 絶対パスにする（作業フォルダによらない。系ファイルには書く先からの相対パスで書く）。絶対パスも通す: .zmx の
    // 読み込みと同じ形にそろえる（Windows の std::path::absolute は `..` と区切りを整えるので、整っていない検索
    // フォルダから引いたパスは .zmx から読んだ系と違って見えた）
    if let Some(f) = rx.coating_file.as_mut() {
        if let Ok(a) = std::path::absolute(&*f) {
            *f = a;
        }
    }
    // 系の膜ファイルの膜の名前（大文字・小文字は区別しない。読めなければ空）。品のカタログと同じファイルなら見ない
    // （品の膜はそのファイルにある約束。展開のたびにファイルを読まないため）。違うファイルのときだけ 1 回読む
    let mut known: Option<Vec<String>> = None;
    for it in items {
        for (name, v) in &it.assumed {
            let label = &it.label;
            let value = v.as_f64().map_or_else(|| v.to_string(), |x| x.to_string());
            warn.push(Note::new(
                NoteKind::Catalog,
                None,
                format!("{label}: {name} {value} mm is an estimate, not a vendor value"),
            ));
        }
        if !it.unmodeled.is_empty() {
            warn.push(Note::new(NoteKind::Coating, None, format!(
                "{}: the coating {} has no model and is left out; light, polarization and ghost results treat those faces as uncoated (a mirror face becomes an ideal mirror, reflectance 1)",
                it.label, it.unmodeled
            )));
        }
        let file = std::path::absolute(&it.file).unwrap_or_else(|_| it.file.clone());
        if it.names.is_empty() || rx.coating_file.as_ref() == Some(&file) {
            continue;
        }
        let known = known.get_or_insert_with(|| {
            rx.coating_file
                .as_deref()
                .map(coat_names_near)
                .unwrap_or_default()
        });
        let miss: Vec<&str> = it
            .names
            .iter()
            .filter(|n| {
                let u = n.to_uppercase();
                !known.contains(&u)
                    && !rx.coat_tables.contains_key(n.as_str())
                    && !rx
                        .coating_file
                        .as_deref()
                        .is_some_and(|f| model_beside(f, n))
            })
            .map(|n| n.as_str())
            .collect();
        if miss.is_empty() {
            continue;
        }
        let place = match &rx.coating_file {
            Some(f) => format!("not in the coating file {}", f.display()),
            None => "not found (no coating file)".to_string(),
        };
        warn.push(Note::new(NoteKind::Coating, None, format!(
            "{}: coating {} {place}; the catalog's coating file is {}. Polarization and transmission stop at those faces (set coating_file)",
            it.label,
            miss.join(", "),
            it.file.display()
        )));
    }
}

/// 膜ファイル f の膜の名前と、隣の目録 `lbcb-remote.json`（共有の置き場から取る膜）の名前（大文字。読めなければ空）
fn coat_names_near(f: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = lensbench_core::coating::CoatingFile::load(f)
        .map(|f| {
            f.coat
                .keys()
                .chain(f.table.keys())
                .map(|k| k.to_uppercase())
                .collect()
        })
        .unwrap_or_default();
    let index = f
        .parent()
        .unwrap_or(std::path::Path::new(""))
        .join("lbcb-remote.json");
    if let Some(files) = lensbench_core::vfs::read(&index)
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|j| j.get("files")?.as_object().cloned())
    {
        v.extend(files.keys().map(|k| k.to_uppercase()));
    }
    v
}

/// 膜ファイル f の隣に膜 name のモデル・表（`<name>.lbcb`・`.lbcm`・`.lbct`・`.lbcs`）があるか
fn model_beside(f: &std::path::Path, name: &str) -> bool {
    let d = f.parent().unwrap_or(std::path::Path::new(""));
    ["lbcb", "lbcm", "lbct", "lbcs"]
        .iter()
        .any(|e| lensbench_core::vfs::exists(d.join(format!("{name}.{e}"))))
}

/// プロジェクトの `macros`。名前で指すので、同じ名前（大文字・小文字を区別しない）のマクロは 2 つ置かない
pub(crate) fn project_macros(
    v: &[lensbench_core::zpl_solve::Macro],
) -> lensbench_core::Result<Vec<lensbench_core::zpl_solve::Macro>> {
    for (i, m) in v.iter().enumerate() {
        if v[..i].iter().any(|x| x.name.eq_ignore_ascii_case(&m.name)) {
            return Err(format!("macros: the name {} is used twice", m.name).into());
        }
    }
    Ok(v.to_vec())
}
