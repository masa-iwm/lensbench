//! zmx ブロックの展開で、取り込んだ .zmx の ZPL マクロとマクロのソルブを展開した系へ持ち越す

use lensbench_core::material::Material;
use lensbench_core::pickup::Pickup;
use lensbench_core::solves::Solve;
use lensbench_core::solves::SolveKind;
use lensbench_core::surface::Surface;
use lensbench_core::System;
use std::collections::HashMap;

/// zmx ブロックで取り込んだ .zmx のピックアップと厚さのソルブ（面番号は取り込んだ .zmx の番号）
pub(crate) struct ZmxLinks {
    pub(crate) path: String,
    /// 取り込んだ向き（1 か、鏡の後で −1。曲率・厚さの符号を返した）
    pub(crate) sign: f64,
    pub(crate) pickups: Vec<Pickup>,
    pub(crate) solves: Vec<Solve>,
    /// 取り込んだ .zmx の像面の番号
    pub(crate) image: usize,
    /// 取り込んだ .zmx の物体面のコメント（面 1 から系の面 1 に取り込んだとき、系の物体面のコメントにする）
    pub(crate) obj_comment: String,
    /// 取り込んだ .zmx の物体空間の媒質（面 1 から系の面 1 に取り込んだとき、系の物体空間の媒質と違えば注意を出す）
    pub(crate) obj_mat: Material,
    /// 取り込んだ .zmx のマクロのソルブの注意（展開した系の注意にする）
    pub(crate) macro_notes: Vec<String>,
    /// 取り込んだ .zmx の ZPL マクロと、パラメータ・円錐係数・半直径のマクロのソルブ（ソルブの番号は macros の番号）
    pub(crate) macros: Vec<lensbench_core::zpl_solve::Macro>,
    pub(crate) macro_parms: Vec<lensbench_core::zpl_solve::MacroParm>,
    /// ブロックの面（座標ブレークを除いて 0 から）ごとの、取り込んだ .zmx の面番号（ブロックの `stop: i` を引く）
    pub(crate) faces: Vec<usize>,
}

/// ZPL マクロを取り込みごとに系のマクロの後ろに足し、パラメータ・円錐係数・半直径のマクロのソルブを、取り込んだ面に
/// 移して足す（at は（取り込み, 元の面）→ 展開した系の面）。取り込みごとのマクロの番号のずれを返す
pub(crate) fn carry_macros(
    s: &mut System,
    zpicks: &[ZmxLinks],
    at: &HashMap<(usize, usize), usize>,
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

/// 取り込んだ .zmx のマクロのソルブの注意（解けずに保存された値で固定したもの）を持ち越す
pub(crate) fn carry_notes(rx: &mut lensbench_core::Prescription, zpicks: &[ZmxLinks]) {
    for z in zpicks {
        for n in &z.macro_notes {
            if !rx.macro_notes.contains(n) {
                rx.macro_notes.push(n.clone());
            }
        }
    }
}

/// プロジェクトの `object` の行から物体面を作る（厚さは呼ぶ側が `object_distance` で入れる）。`medium` は物体空間の
/// 媒質（液浸など。省略は空気）
pub(crate) fn object_surface(r: Option<&crate::sysfile_v2::Row>) -> Result<Surface, String> {
    let Some(r) = r else {
        return Ok(Surface::default());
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
/// 2 つ以上なら最初のもの）。違えば注意
pub(crate) fn coating_file(
    rx: &mut lensbench_core::Prescription,
    zenv: &[(String, f64, f64, bool, Option<std::path::PathBuf>)],
    project: Option<&str>,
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
    // 絶対パスにする（作業フォルダによらない。系ファイルには書く先からの相対パスで書く）
    if let Some(f) = rx.coating_file.as_mut().filter(|f| f.is_relative()) {
        if let Ok(a) = std::path::absolute(&*f) {
            *f = a;
        }
    }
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
