//! 状態・経路ごとの系を 1 つのマルチコンフィグの .zmx にまとめて書く

use std::path::Path;
use std::sync::Arc;

use lensbench_core::error::{Error, Result};
use lensbench_core::param::{Kind, Param};
use lensbench_core::surface::{Aperture, Material, Surface};
use lensbench_core::system::{ApertureKind, FieldType, System};
use lensbench_core::{invalid, notimpl};

use super::{
    coat_file_for, config_op, gradium_file, save_coating, save_utf16, write_as, write_header,
    write_notes, DEFAULT_COAT_FILE, KEEP_ALL,
};

/// 系（BS の経路・プロジェクトの状態など）を、系ごとに 1 構成のマルチコンフィグの .zmx にまとめる。names は構成の題名
/// （LTTL の行。空なら書かない）。
///
/// 面の並びが同じで違いが構成の行（THIC・CRVT・CONN・PRAM・GLSS・SDIA など）で書ければ、面は 1 組のまま違う値を行にする。
/// 書けなければ、面を「全部の系で同じ先頭の面」＋「系ごとの残りの面」＋「像面」の順に並べ、構成 k では系 k 以外の残りの面を
/// 無視する（IGNR。無視した面は厚さ・座標ブレークも効かない）。先頭の面で厚さだけが違えば THIC、絞りが構成で違えば STPS、
/// 像面の半径が違えば SDIA の行を足す。系の値（開口・視野・波長・温度など）の違いも行（APER・YFIE・WAVE・TEMP など）にし、
/// 行で書けない違い（視野の数など）は、違う項目を挙げて誤りにする。書く前に、表の構成ごとの系が元の系と同じかを確かめる。
/// 面が 1 組で全部の系のピックアップ・ソルブが同じなら残し、違えば値にして書く。玉・群の動きは座標ブレークに、機構部品の穴と
/// 壁は系ごとに開口のダミー面にする
pub fn write_configs(systems: &[System], names: &[String]) -> Result<String> {
    Ok(write_configs_as(systems, names, DEFAULT_COAT_FILE)?.0)
}

/// [`write_configs`] を UTF-16LE で書く（膜の表は [`super::save`] と同じく隣の膜ファイルに）。書けなかったもの・変えたものの注意
/// （[`write_notes`]）を返す。全部の系に出る注意は 1 度だけ、ほかは構成の番号を付ける
pub fn save_configs(path: &Path, systems: &[System], names: &[String]) -> Result<Vec<String>> {
    let name = coat_file_for(path);
    let (txt, m, more) = write_configs_as(systems, names, &name)?;
    save_coating(path, &name, &m)?;
    save_utf16(path, &txt)?;
    Ok(configs_notes(systems, more))
}

/// マルチコンフィグの系 s を [`super::save`] と同じく書き、構成に題名 names（構成の数だけ）を付ける。読み戻すと状態の名前に
/// なる。表を書けない系（玉・群を動かした系）では題名も書かない
pub fn save_titled(path: &Path, s: &System, names: &[String]) -> Result<Vec<String>> {
    let coat = coat_file_for(path);
    let mut txt = write_as(s, &coat)?;
    let n = txt.lines().find_map(|l| l.strip_prefix("MNUM "));
    let n = n.and_then(|l| l.split(' ').next()?.parse().ok());
    // 構成のピックアップは表の行の番号で指すので、行を前に足せない
    let linked = (s.configs()).is_some_and(|c| c.rows.iter().any(|r| !r.picks.is_empty()));
    if n == Some(names.len()) && !linked {
        insert_rows(&mut txt, &titles(names));
    }
    save_coating(path, &coat, s)?;
    save_utf16(path, &txt)?;
    Ok(write_notes(s))
}

/// 構成の題名の行（LTTL）
fn titles(names: &[String]) -> String {
    let mut t = String::new();
    for (k, n) in names.iter().enumerate() {
        let n: String = n
            .chars()
            .map(|c| match c {
                '"' => '\'',
                c if c.is_control() => ' ',
                c => c,
            })
            .collect();
        t += &format!("LTTL 0 {} \"{n}\" 0 0 0 1 1 0 0.0 \"\" 0\r\n", k + 1);
    }
    t
}

/// .zmx の本文 o のマルチコンフィグの表の先頭に行 t を入れる
fn insert_rows(o: &mut String, t: &str) {
    if t.is_empty() {
        return;
    }
    let at = o.find("\r\nMNUM ").map(|i| i + 2);
    let at = at.and_then(|i| o[i..].find("\r\n").map(|j| i + j + 2));
    o.insert_str(at.unwrap_or(o.len()), t);
}

/// [`write_configs`] の本体。まとめた系（膜の表は全部の系の表を合わせる）と、まとめるときに変えたものの注意も返す
fn write_configs_as(
    systems: &[System],
    names: &[String],
    coat_file: &str,
) -> Result<(String, System, Vec<String>)> {
    if systems.is_empty() {
        invalid!("no system to write");
    }
    if systems.len() == 1 {
        return Ok((
            write_as(&systems[0], coat_file)?,
            systems[0].clone(),
            Vec::new(),
        ));
    }
    let ss = systems.iter().map(flat).collect::<Result<Vec<System>>>()?;
    let mut ss = super::composite::expand(ss)?;
    let stop_fixed = fix_float_stops(&mut ss)?;
    // 物体空間テレセントリックは表（Configs）に無いので、違えば外してまとめ、行（TELE）を足す
    let tele: Vec<bool> = ss.iter().map(|s| s.telecentric).collect();
    let tele_row = tele.iter().any(|t| *t != tele[0]);
    let with_tele = |s: &System, t: bool| {
        let mut p = s.clone().into_prescription();
        p.telecentric = t;
        p.build_raw()
    };
    if tele_row {
        ss = (ss.iter().map(|s| with_tele(s, false))).collect::<Result<_>>()?;
    }
    let mut m = merged(&ss, coat_file)?;
    let mut t = String::new();
    if tele_row {
        m = with_tele(&m, tele[0])?;
        for (k, v) in tele.iter().enumerate() {
            t += &format!(
                "TELE 0 {} {} 0 0 0 1 1 1 0 0 \"\" 0\r\n",
                k + 1,
                u8::from(*v)
            );
        }
    }
    let mut o = write_as(&m, coat_file)?;
    if names.len() == ss.len() {
        // 構成の題名（読み戻すと状態の名前になる）
        t += &titles(names);
    }
    // 表の行の番号を使う行（構成のピックアップ）は無いので、先頭に置ける
    insert_rows(&mut o, &t);
    let mut notes = Vec::new();
    if stop_fixed {
        notes.push(
            "the automatic semi-diameter of the stop was written as a fixed value (it sets the aperture of a state)"
                .into(),
        );
    }
    if ss.iter().any(|s| s.glrs != m.glrs) {
        notes.push(format!(
            "the global coordinate reference surface was changed to surface {} (it is a surface of only some states)",
            m.glrs
        ));
    }
    if !is_linked(&m) && ss.iter().any(is_linked) {
        notes.push(
            "the pickups and solves were written as values (they differ between the states, or the surfaces do)"
                .into(),
        );
    }
    Ok((o, m, notes))
}

/// 面を足す・変えるもの（機構部品の開口・玉や群の動き）を、構成の表の面の番号を決める前に済ませた系。表は外す
/// （系には今の構成の値が入っている）
fn flat(s: &System) -> Result<System> {
    if let FieldType::Solve(_) = s.field_type {
        notimpl!("a field set by a condition can't be written to .zmx");
    }
    let mut t = if s.mech_clip && !s.mechanics.is_empty() {
        lensbench_core::mech::as_apertures(s)?.0
    } else {
        s.clone()
    };
    if t.configs.is_some() {
        let mut p = t.into_prescription();
        p.configs = None;
        t = p.build_raw()?;
    }
    if t.units.iter().any(|u| u.moved()) {
        t = t.flatten_units()?;
    }
    // f tan θ でない射影の近軸像高の視野は、系ごとに角度へ直す（焦点距離が違えば角度も違い、視野の行になる）
    if let Some((a, _)) = t.projected_fields_as_angles()? {
        t = a;
    }
    let mut t = t.without_place_returns()?.into_prescription();
    t.mechanics.clear();
    t.units.clear();
    t.build_raw()
}

/// 絞り径で決まる開口（Float By Stop Size）の系があれば、その絞りの面の自動の半直径を、どの系でも固定にする（値が瞳を
/// 決めるので、光線から求め直す値でなく、違いを行にする値として扱う）。変えたら true
fn fix_float_stops(ss: &mut [System]) -> Result<bool> {
    let float = |s: &&System| s.aperture.0 == ApertureKind::Float;
    let stops: Vec<usize> = ss.iter().filter(float).map(|s| s.stop()).collect();
    let auto = |s: &System, j: &usize| s.surfaces.get(*j).is_some_and(|d| d.semi_auto);
    let mut done = false;
    for s in ss.iter_mut() {
        if stops.iter().any(|j| auto(s, j)) {
            let mut p = s.clone().into_prescription();
            for &j in &stops {
                if let Some(d) = p.surfaces.get_mut(j) {
                    d.semi_auto = false;
                }
            }
            *s = p.build_raw()?;
            done = true;
        }
    }
    Ok(done)
}

/// ピックアップ・ソルブを外した（値は残した）系
fn fixed(s: &System) -> Result<System> {
    let mut p = s.clone().into_prescription();
    p.pickups.clear();
    p.solves.clear();
    p.macro_parms.clear();
    p.build_raw()
}

/// ピックアップかソルブがあるか
fn is_linked(s: &System) -> bool {
    !s.pickups.is_empty() || !s.solves.is_empty() || !s.macro_parms.is_empty()
}

/// 系を、構成の表を持つ 1 つの系にまとめる
fn merged(ss: &[System], coat_file: &str) -> Result<System> {
    let same_links = ss.iter().all(|s| {
        s.pickups == ss[0].pickups && s.solves == ss[0].solves && s.macro_parms == ss[0].macro_parms
    });
    if is_linked(&ss[0]) && same_links {
        if let Ok(m) = one_set(ss, coat_file)? {
            return Ok(m);
        }
    }
    let ss = ss.iter().map(fixed).collect::<Result<Vec<System>>>()?;
    let why = match one_set(&ss, coat_file)? {
        Ok(m) => return Ok(m),
        Err(why) => why,
    };
    let refuse = |d: &str| -> Result<System> {
        notimpl!("the states can't be written to one .zmx, so write one state at a time: {d}")
    };
    // 系の値が行で書けない違いは、面を分けても書けない
    match why {
        Unlike::Values(d) => refuse(&d),
        Unlike::Surfaces(d) => match own_surfaces(&ss) {
            Err(Error::Cancelled) => Err(Error::Cancelled),
            Err(e) => refuse(d.as_deref().or(e.message()).unwrap_or_default()),
            Ok(m) => match differences(&m, &ss, coat_file)? {
                None => Ok(m),
                Some((_, d)) => refuse(&d),
            },
        },
    }
}

/// 面を 1 組のまま表にできない理由
enum Unlike {
    /// 系の値の、行で書けない違い
    Values(String),
    /// 面の並びか、面の値の行で書けない違い（同じ並びなら、違う所）
    Surfaces(Option<String>),
}

/// 系の値の行の候補（視野・波長の数は全部の系で同じ数まで）
fn system_params(ss: &[System]) -> Vec<Param> {
    let least = |f: fn(&System) -> usize| ss.iter().map(f).min().unwrap_or(0).min(255) as u8;
    let mut v = vec![
        Kind::ApertureType,
        Kind::Aper,
        Kind::FieldType,
        Kind::Primary,
        Kind::Temp,
        Kind::Pres,
        Kind::Afocal,
        Kind::ApodType,
        Kind::Apod,
        Kind::Aiming,
        Kind::Ropd,
    ];
    for i in 0..least(|s| s.wavelengths.len()) {
        v.extend([Kind::Wave(i), Kind::WaveW(i)]);
    }
    for i in 0..least(|s| s.fields.len()) {
        v.extend([Kind::FieldX(i), Kind::FieldY(i), Kind::FieldW(i)]);
        v.extend((0..5).map(|j| Kind::FieldVig(i, j)));
    }
    v.extend((0..5).flat_map(|i| [Kind::AimPupil(i), Kind::InputPol(i)]));
    v.into_iter().map(|k| Param::new(0, k)).collect()
}

/// 面 j の値の行の候補（材料・膜は名前の行なので別に）
fn surface_params(j: usize) -> Vec<Param> {
    let mut v = vec![
        Kind::Thick,
        Kind::Curv,
        Kind::Conic,
        Kind::RadiusX,
        Kind::ConicX,
        Kind::Lines,
        Kind::Order,
        Kind::Ignore,
        Kind::ApMax,
        Kind::ApMin,
        Kind::ApDx,
        Kind::ApDy,
        Kind::BeforeOrder,
        Kind::AfterOrder,
        Kind::ModelNd,
        Kind::ModelVd,
        Kind::ModelDpgf,
        Kind::Tce,
        Kind::ChipZone,
        Kind::Dx,
        Kind::Dy,
        Kind::Tx,
        Kind::Ty,
        Kind::Tz,
    ];
    v.extend((0..8).map(Kind::Asph));
    v.extend((0..lensbench_core::biconic::MAX_TERMS as u8).map(Kind::Phase));
    v.extend((0..5).flat_map(|i| [Kind::Before(i), Kind::After(i)]));
    v.into_iter().map(|k| Param::new(j, k)).collect()
}

/// 系ごとの値が違うパラメータの行。どれかの系で読めない・.zmx に行の無いパラメータと、ピックアップ・ソルブで決まるものは除く
fn differing(ss: &[System], ps: Vec<Param>) -> Vec<(Param, Vec<f64>)> {
    ps.into_iter()
        .filter(|p| !driven(&ss[0], *p) && ss.iter().all(|s| config_op(s, *p).is_some()))
        .filter_map(|p| {
            let v = ss
                .iter()
                .map(|s| s.get_param(p))
                .collect::<Result<Vec<f64>>>()
                .ok()?;
            if v.iter().all(|x| *x == v[0]) {
                return None;
            }
            // 絞り径で決まる開口（FLOA）は値を使わない。ほかの構成の値で埋める（0 は開口の値にできない）
            let v = if p.kind == Kind::Aper {
                let used = |i: usize| ss[i].aperture.0 != ApertureKind::Float;
                let fill = (0..v.len()).find(|&i| used(i)).map(|i| v[i])?;
                (v.iter().enumerate())
                    .map(|(i, x)| if used(i) { *x } else { fill })
                    .collect()
            } else {
                v
            };
            Some((p, v))
        })
        .collect()
}

/// 開口の種類（なし・円形の開口・円形の遮蔽）が系で違う面の行。開口の無い系の半径・偏心は 0（使わない）。have は済んだ行
fn aperture_rows(ss: &[System], have: &[(Param, Vec<f64>)]) -> Vec<(Param, Vec<f64>)> {
    let mut out = Vec::new();
    for j in 0..ss[0].surfaces.len() {
        let v: Option<Vec<[f64; 5]>> = ss
            .iter()
            .map(|s| match s.surfaces[j].ap {
                Aperture::None => Some([0.0; 5]),
                Aperture::Circular {
                    min, max, dx, dy, ..
                } => Some([1.0, min, max, dx, dy]),
                Aperture::Obsc { min, max, dx, dy } => Some([2.0, min, max, dx, dy]),
                _ => None,
            })
            .collect();
        let Some(v) = v.filter(|v| v.iter().any(|x| x[0] != v[0][0])) else {
            continue;
        };
        let kinds = [
            Kind::ApType,
            Kind::ApMin,
            Kind::ApMax,
            Kind::ApDx,
            Kind::ApDy,
        ];
        for (i, k) in kinds.into_iter().enumerate() {
            let p = Param::new(j, k);
            if !have.iter().any(|(q, _)| *q == p) {
                out.push((p, v.iter().map(|x| x[i]).collect()));
            }
        }
    }
    out
}

/// p の値がピックアップ・ソルブで決まるか
fn driven(s: &System, p: Param) -> bool {
    s.pickups
        .iter()
        .any(|q| q.dst == p.index() && q.what == p.kind)
        || s.solves
            .iter()
            .any(|q| q.surf == p.index() && q.kind.param_kind() == p.kind)
        || s.macro_parms
            .iter()
            .any(|q| q.surf == p.index() && q.what == p.kind)
        || (p
            .surface()
            .is_some_and(|j| s.surfaces[j].coord_return.is_some())
            && (p.kind == Kind::Thick || p.kind.tilt_index().is_some()))
}

/// 全部の系のガラス・膜の表と膜ファイルを合わせた m
fn with_tables(m: &System, ss: &[System]) -> Result<System> {
    let mut p = m.clone().into_prescription();
    p.coating_file = ss.iter().find_map(|s| s.coating_file.clone());
    for s in ss {
        if !std::sync::Arc::ptr_eq(&p.glasses, &s.glasses) {
            let mg = std::sync::Arc::make_mut(&mut p.glasses);
            for (k, g) in s.glasses.iter() {
                mg.entry(k.clone()).or_insert_with(|| g.clone());
            }
        }
        for (k, t) in &s.coat_tables {
            if p.coat_tables.get(k).is_some_and(|u| u != t) {
                notimpl!("coating table {k} differs between configurations");
            }
            p.coat_tables.entry(k.clone()).or_insert_with(|| t.clone());
        }
    }
    p.build_raw()
}

/// 面を 1 組のまま、違う値を全部表の行にした系。面の並びが違う・行で書けない違いがあればその理由
fn one_set(ss: &[System], coat_file: &str) -> Result<std::result::Result<System, Unlike>> {
    let a = &ss[0];
    let alike = |x: &Surface, y: &Surface| {
        x.typ() == y.typ()
            && x.semi_auto == y.semi_auto
            // 鏡と屈折面の違い（BS の経路など）は、経路ごとの面にする
            && matches!(x.mat, Material::Mirror) == matches!(y.mat, Material::Mirror)
    };
    if ss.iter().any(|s| {
        s.surfaces.len() != a.surfaces.len()
            || s.glrs != a.glrs
            || !s.surfaces.iter().zip(&a.surfaces).all(|(x, y)| alike(x, y))
    }) {
        return Ok(Err(Unlike::Surfaces(None)));
    }
    let mut m = with_tables(a, ss)?;
    let mut rows = system_params(ss);
    rows.push(Param::new(0, Kind::Stop));
    for (j, d) in a.surfaces.iter().enumerate() {
        rows.extend(surface_params(j));
        // Zernike の項（項の少ない系の値は 0）
        let top = ss.iter().filter_map(|s| s.surfaces[j].zern());
        let top = top.map(|z| z.coef.len()).max().unwrap_or(0) as u16;
        rows.extend((1..=top).map(|n| Param::new(j, Kind::Zern(n))));
        // 自動の半直径は構成ごとに光線から求め直すので書かない
        if !d.semi_auto {
            rows.push(Param::new(j, Kind::Semi));
        }
    }
    let mut rows = differing(ss, rows);
    for j in 0..a.surfaces.len() {
        // 機械半径は面の欄の値で（パラメータの値は玉の半径）
        let v: Option<Vec<f64>> = ss.iter().map(|s| s.surfaces[j].mech_semi).collect();
        if let Some(v) = v.filter(|v| v.iter().any(|x| *x != v[0])) {
            rows.push((Param::new(j, Kind::MechSemi), v));
        }
    }
    rows.extend(aperture_rows(ss, &rows));
    m.set_config_count(ss.len())?;
    let put = || -> Result<()> {
        // 膜・材料が先: 値の行は材料の種類（モデルガラスなど）が決まってから
        for j in 0..a.surfaces.len() {
            let names = |f: fn(&Surface) -> String| -> Option<Vec<String>> {
                let v: Vec<String> = ss.iter().map(|s| f(&s.surfaces[j])).collect();
                v.iter().any(|x| *x != v[0]).then_some(v)
            };
            let model = ss
                .iter()
                .any(|s| matches!(s.surfaces[j].mat, Material::Model { .. }));
            if let Some(v) = names(|d| d.mat.name()).filter(|_| !model) {
                m.set_config_materials(j, &v)?;
            }
            if let Some(v) = names(|d| d.coat.clone()) {
                m.set_config_coatings(j, &v)?;
            }
        }
        if !rows.is_empty() {
            m.set_config_rows(rows)?;
        }
        Ok(())
    };
    match put() {
        Ok(()) => {}
        // 表にできない値の組（表の形の都合）は、系ごとの面で書く
        Err(e @ Error::Cancelled) => return Err(e),
        Err(e) => {
            let e = e.message().unwrap_or_default().to_string();
            return Ok(Err(Unlike::Surfaces(Some(e))));
        }
    }
    Ok(match differences(&m, ss, coat_file)? {
        None => Ok(m),
        Some((true, d)) => Err(Unlike::Values(d)),
        Some((false, d)) => Err(Unlike::Surfaces(Some(d))),
    })
}

/// 面を、同じ先頭の面・系ごとの残りの面・像面の順に並べた系（面の並びの違う系）
fn own_surfaces(ss: &[System]) -> Result<System> {
    // 同じ先頭の面（物体面から、どの系でも像面の手前まで）。厚さだけの違いは THIC にする
    let key_t = |d: &Surface| {
        let mut d = d.clone();
        d.t = 0.0;
        // 自動の半直径は構成ごとに光線から求め直すので、値の違いは同じ面とみる
        if d.semi_auto {
            d.semi = 0.0;
            if let Aperture::Floating { semi } = &mut d.ap {
                *semi = 0.0;
            }
        }
        d
    };
    let min_img = ss
        .iter()
        .map(|s| s.image())
        .min()
        .expect("a system has at least one configuration");
    let mut np = 0;
    while np < min_img
        && ss
            .iter()
            .all(|s| key_t(&s.surfaces[np]) == key_t(&ss[0].surfaces[np]))
    {
        np += 1;
    }
    if np == 0 {
        notimpl!("the object surface differs between configurations");
    }
    // グローバル座標の基準面が系ごとの面なら、同じ先頭の面の最後に替える（追跡には効かない。注意に出す）
    let glrs = ss[0].glrs;
    let glrs = if ss.iter().any(|s| s.glrs != glrs) || glrs >= np {
        np - 1
    } else {
        glrs
    };
    // 像面: 半径のほかは同じ
    let img_key = |s: &System| {
        let mut d = s.surfaces[s.image()].clone();
        d.semi = 0.0;
        d
    };
    if ss.iter().any(|s| img_key(s) != img_key(&ss[0])) {
        notimpl!("the image surface (other than its radius) differs between configurations");
    }
    let mut surfs: Vec<Surface> = ss[0].surfaces[..np].to_vec();
    // 系ごとの残りの面（まとめた系の番号、その系で無視するか）と、絞りの面
    let mut tails: Vec<(usize, usize, bool)> = Vec::new();
    let mut stops: Vec<usize> = Vec::new();
    for (i, s) in ss.iter().enumerate() {
        let st = s.stop();
        let mut stop_m = if st < np { st } else { 0 };
        for j in np..s.image() {
            let mut d = s.surfaces[j].clone();
            if j == st {
                stop_m = surfs.len();
            }
            tails.push((i, surfs.len(), d.ignore));
            // 戻り先の面の番号が変わる（戻した値は入っている）
            d.coord_return = None;
            d.ignore |= i > 0;
            surfs.push(d);
        }
        stops.push(stop_m);
    }
    for d in surfs.iter_mut() {
        d.stop = false;
    }
    surfs[stops[0]].stop = stops[0] > 0;
    let mut im = ss[0].surfaces[ss[0].image()].clone();
    im.stop = false;
    surfs.push(im);
    let nimg = surfs.len() - 1;
    let mut m = ss[0].prescription().clone();
    m.surfaces = surfs;
    m.glrs = glrs;
    let mut m = with_tables(&m.build_raw()?, ss)?;
    m.set_config_count(ss.len())?;
    let mut rows = differing(ss, system_params(ss));
    rows.extend(differing(
        ss,
        (0..np).map(|j| Param::new(j, Kind::Thick)).collect(),
    ));
    for &(i, j, own) in &tails {
        let v = (0..ss.len()).map(|c| f64::from(u8::from(c != i || own)));
        rows.push((Param::new(j, Kind::Ignore), v.collect()));
    }
    if stops.iter().any(|&k| k != stops[0]) {
        let v = stops.iter().map(|&k| k as f64).collect();
        rows.push((Param::new(0, Kind::Stop), v));
    }
    // 自動の像面の半径は構成ごとに光線から求め直すので書かない
    let auto = ss.iter().all(|s| s.surfaces[s.image()].semi_auto);
    let semis: Vec<f64> = ss.iter().map(|s| s.surfaces[s.image()].semi).collect();
    if !auto && semis.iter().any(|&v| v != semis[0]) {
        rows.push((Param::new(nimg, Kind::Semi), semis));
    }
    if !rows.is_empty() {
        m.set_config_rows(rows)?;
    }
    Ok(m)
}

/// 表の構成ごとの系が元の系と違えば、系の値の違いか（面の違いなら false）と、最初の違いの説明
fn differences(m: &System, ss: &[System], coat_file: &str) -> Result<Option<(bool, String)>> {
    let cs = (1..=ss.len())
        .map(|k| m.config(k))
        .collect::<Result<Vec<System>>>()?;
    let say = |k: usize, at: &str, what: &str| {
        format!("configuration {k}: {at}the {what} can't be written as a row of the multi-configuration table")
    };
    for (i, (c, s)) in cs.iter().zip(ss).enumerate() {
        if let Some(what) = header_difference(c, s, coat_file)? {
            return Ok(Some((true, say(i + 1, "", what))));
        }
        if !coatings_kept(m, s) {
            return Ok(Some((true, say(i + 1, "", "coating file"))));
        }
        if gradium_file(s).is_some_and(|g| gradium_file(m) != Some(g)) {
            return Ok(Some((true, say(i + 1, "", "gradient index profile file"))));
        }
    }
    // 面が 1 組なら全部の面、系ごとの面があれば無視していない面どうしを比べる（戻り先の面は値にしてある）
    let one = ss.iter().all(|s| s.image() == m.image());
    let used = |s: &System| -> Vec<(usize, Surface)> {
        let it = s.surfaces.iter().enumerate();
        it.filter(|(_, d)| one || !d.ignore)
            .map(|(j, d)| {
                let mut d = d.clone();
                if !one {
                    d.coord_return = None;
                }
                (j, d)
            })
            .collect()
    };
    for (i, (c, s)) in cs.iter().zip(ss).enumerate() {
        let (c, s) = (used(c), used(s));
        if c.len() != s.len() {
            return Ok(Some((false, say(i + 1, "", "number of surfaces"))));
        }
        for ((_, x), (j, y)) in c.iter().zip(&s) {
            if let Some(what) = surface_difference(x, y) {
                return Ok(Some((false, say(i + 1, &format!("surface {j}: "), what))));
            }
        }
    }
    Ok(None)
}

/// まとめた系 m の膜ファイルと膜の表で、系 s の面の膜が同じものになるか（s に膜が無ければ、m に足してあるだけで同じ）
fn coatings_kept(m: &System, s: &System) -> bool {
    let used = || s.surfaces.iter().map(|d| &d.coat).filter(|c| !c.is_empty());
    let from_file = |c: &&String| !s.coat_tables.contains_key(*c);
    // 膜ファイルから引く膜は、ファイルが同じで、ほかの系の表に同じ名前が無いとき
    !used().any(|c| {
        from_file(&c) && (s.coating_file != m.coating_file || m.coat_tables.contains_key(c))
    })
}

/// 系の値（面の前の行）の最初の違いの名前。名前・使うガラスのカタログ・グローバル座標の基準面
/// （まとめるときに決める）と、膜・分布のファイル（別に比べる）は見ない
fn header_difference(a: &System, b: &System, coat_file: &str) -> Result<Option<&'static str>> {
    let head = |s: &System| -> Result<Vec<String>> {
        let mut t = s.prescription().clone();
        t.name = String::new();
        t.configs = None;
        Ok(write_header(&t.build_raw()?, coat_file)?
            .lines()
            .filter(|l| {
                !["GCAT", "NAME", "GLRS", "COFN"]
                    .iter()
                    .any(|x| l.starts_with(x))
            })
            .map(str::to_string)
            .collect())
    };
    // 数の違いは行の数の違いになるので先に見る
    if a.fields.len() != b.fields.len() {
        return Ok(Some("number of fields"));
    }
    if a.wavelengths.len() != b.wavelengths.len() {
        return Ok(Some("number of wavelengths"));
    }
    let (x, y) = (head(a)?, head(b)?);
    let missing = |p: &[String], q: &[String]| -> Option<String> {
        p.iter()
            .find(|l| !q.iter().any(|k| same_line(k, l)))
            .cloned()
    };
    Ok(missing(&y, &x).or_else(|| missing(&x, &y)).map(|l| {
        match l.split_whitespace().next().unwrap_or("") {
            "ENPD" | "FNUM" | "OBNA" | "FLOA" => "system aperture",
            "FTYP" => "field type, field normalization or afocal image space",
            "WAVM" | "PWAV" => "wavelengths",
            "ENVD" => "temperature, pressure or index adjustment",
            "GSTD" => "glass substitution template",
            "UNIT" => "afocal unit",
            "POLS" => "input polarization",
            "RAIM" | "PUSH" => "ray aiming",
            "ROPD" => "OPD reference",
            "GFAC" => "apodization",
            _ => "field points",
        }
    }))
}

/// 行が同じか（数は丸めの違いを許す）
fn same_line(a: &str, b: &str) -> bool {
    let (mut x, mut y) = (a.split_whitespace(), b.split_whitespace());
    loop {
        match (x.next(), y.next()) {
            (None, None) => return true,
            (Some(p), Some(q)) if p == q => {}
            (Some(p), Some(q)) => match (p.parse(), q.parse()) {
                (Ok(p), Ok(q)) if close(p, q) => {}
                _ => return false,
            },
            _ => return false,
        }
    }
}

/// 解き直したソルブの丸めの違いを許して同じ値か
fn close(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= 1e-10 * (1.0 + a.abs().min(b.abs()))
}

/// 非球面の係数が、値に対する丸めの違いを除いて同じか。r のべきに掛ける値は、高次ほど小さくても効くので、[`close`] の
/// 絶対値の許しは使えない
fn same_coefs(a: &Surface, b: &Surface) -> bool {
    use lensbench_core::surface::SurfType;
    // 傾きと寸法は [`close`] で足りる
    if matches!(a.typ(), SurfType::TiltSurf | SurfType::Irregular) {
        return true;
    }
    let same = |a: &[f64], b: &[f64]| {
        let at = |v: &[f64], i: usize| v.get(i).copied().unwrap_or(0.0);
        (0..a.len().max(b.len())).all(|i| {
            let (x, y) = (at(a, i), at(b, i));
            (x - y).abs() <= 1e-10 * x.abs().max(y.abs())
        })
    };
    let xy = |d: &Surface| d.xy().map_or(Vec::new(), |p| p.coef().to_vec());
    let zern = |d: &Surface| d.zern().map_or(Vec::new(), |z| z.coef.clone());
    same(a.asph(), b.asph()) && same(&xy(a), &xy(b)) && same(&zern(a), &zern(b))
}

/// 2 つの面の最初の違う項目の名前。自動の半直径（光線から求め直す）とコメントは見ない
fn surface_difference(a: &Surface, b: &Surface) -> Option<&'static str> {
    let key = |d: &Surface| {
        let mut d = d.clone();
        d.comment = String::new();
        if d.semi_auto {
            d.semi = 0.0;
            if let Aperture::Floating { semi } = &mut d.ap {
                *semi = 0.0;
            }
        }
        // 項の少ない系の後ろの項は 0 で埋めてある
        if let Some(Some(z)) = d.zern_mut() {
            let n = z.coef.iter().rposition(|a| *a != 0.0).map_or(0, |i| i + 1);
            *z = Arc::new(z.as_ref().clone().with_coef(z.coef[..n].to_vec()));
        }
        d
    };
    let (a, b) = (key(a), key(b));
    if a == b {
        return None;
    }
    fn same<T: std::fmt::Debug>(x: &T, y: &T) -> bool {
        // 数は丸めの違いを許す
        let v = |d: &T| format!("{d:?}").replace(['{', '}', '(', ')', '[', ']', ',', ':'], " ");
        same_line(&v(x), &v(y))
    }
    [
        ("thickness", same(&a.t, &b.t)),
        ("radius of curvature", same(&a.c, &b.c)),
        ("conic constant", same(&a.k, &b.k)),
        (
            "surface type or its parameters",
            same(&a.form, &b.form) && same_coefs(&a, &b),
        ),
        (
            "material",
            same(
                &(&a.mat, a.dn, a.disp, a.dnd, a.dvd),
                &(&b.mat, b.dn, b.disp, b.dnd, b.dvd),
            ),
        ),
        ("coating", a.coat == b.coat),
        (
            "semi-diameter",
            same(&(a.semi, a.semi_auto), &(b.semi, b.semi_auto)),
        ),
        ("surface aperture", same(&a.ap, &b.ap)),
        (
            "tilt and decenter",
            same(&(a.before, a.after), &(b.before, b.after)),
        ),
        ("stop setting", a.stop == b.stop),
        ("ignore setting", a.ignore == b.ignore),
        ("thermal expansion coefficient", same(&a.tce, &b.tce)),
        ("mechanical semi-diameter", same(&a.mech_semi, &b.mech_semi)),
        ("chip zone", same(&a.chip_zone, &b.chip_zone)),
        ("coordinate return", same(&a.coord_return, &b.coord_return)),
        (
            "polarization or density",
            same(
                &(&a.reflect, &a.retarder, &a.bire, &a.density),
                &(&b.reflect, &b.retarder, &b.bire, &b.density),
            ),
        ),
    ]
    .into_iter()
    .find_map(|(n, ok)| (!ok).then_some(n))
}

/// 系ごとの注意（[`write_notes`]）を 1 つにまとめる。more はまとめるときに変えたものの注意
fn configs_notes(systems: &[System], more: Vec<String>) -> Vec<String> {
    if let [s] = systems {
        return write_notes(s);
    }
    let all: Vec<Vec<String>> = systems
        .iter()
        .map(|s| {
            // 元の表は書かない（系ごとの構成を新しい表にする）ので、その注意は要らない
            if s.configs.is_none() {
                return write_notes(s);
            }
            let mut p = s.clone().into_prescription();
            p.configs = None;
            p.build_raw().map(|s| write_notes(&s)).unwrap_or_default()
        })
        .collect();
    let mut out: Vec<String> = Vec::new();
    for (i, notes) in all.iter().enumerate() {
        for n in notes.iter().filter(|n| *n != KEEP_ALL) {
            let n = if all.iter().all(|v| v.contains(n)) {
                n.clone()
            } else {
                format!("configuration {}: {e}", i + 1, e = n)
            };
            if !out.contains(&n) {
                out.push(n);
            }
        }
    }
    out.extend(more);
    if !out.is_empty() {
        out.push(KEEP_ALL.to_string());
    }
    out
}
