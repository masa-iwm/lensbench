//! パラメータの名前（`3.t`・`G1.shift` など）の候補と説明。マルチコンフィグ・最適化・公差・差し替え・ズーム・システムの欄で
//! 共通に使う

use lensbench_core::surface::SurfType;
use lensbench_gui_base::i18n::{tr, trf};

/// 名前の候補を作るための系の面・玉・群
#[derive(Debug, Clone, Default)]
pub struct Sys {
    /// 面ごとの (面タイプ, コメント, 鏡か)
    pub surfs: Vec<(String, String, bool)>,
    /// 玉・群の名前
    pub units: Vec<String>,
    /// 波長の数（wave1〜）
    pub waves: usize,
    /// 組合せの系: 面ごとの要素の面（要素の id と、座標ブレークを除いた面の番号）。変数をブロックの住所で書く
    /// （[`crate::run_set::var_names`]）
    pub faces: Vec<Option<(String, usize)>>,
    /// 組合せの系: 面ごとの、その面の厚さが入る空気の id（固めていない空気は付ける名前）
    pub airs: Vec<Option<String>>,
    /// 組合せの系: 動かせる玉・群の id と、偏心・チルトを・群の移動を変数にできるか（構成で値が変われば外す）
    pub moves: Vec<(String, bool, bool)>,
}

/// どの名前を候補にするか
#[derive(Debug, Clone, Copy)]
pub enum Set<'a> {
    /// 最適化・ズームの変数（組合せの系なら面の t・r・k と形の係数だけ）
    Var { combo: bool },
    /// 公差・系のパネル（物体の位置・波長も）
    Any,
    /// 入れ替えの変数: 組合せの間隔 (id, 説明) の `id.t` と玉・群
    Swap { gaps: &'a [(String, String)] },
}

/// 面の前後の傾き偏心の値の名前（before0〜4・after0〜4）の (後か, 値の位置 dx dy tx ty tz)
fn tilt_slot(k: &str) -> Option<(bool, usize)> {
    let (after, n) = match k.strip_prefix("before") {
        Some(n) => (false, n),
        None => (true, k.strip_prefix("after")?),
    };
    let i = n.parse::<usize>().ok().filter(|&i| i < 5)?;
    Some((after, i))
}

/// パラメータの名前の説明（3.t → 面 3 の厚さ、G1.shift → G1 の移動）
pub fn param_desc(name: &str) -> String {
    let Some((who, k)) = name.trim().rsplit_once('.') else {
        let n = name.trim();
        return match n {
            "objx" => tr("Object position X").into(),
            "objy" => tr("Object position Y").into(),
            "primary" => tr("Primary wavelength").into(),
            "aper" => tr("Aperture value").into(),
            "atype" => tr("Aperture type").into(),
            "stop" => tr("Stop surface").into(),
            "ftype" => tr("Field type").into(),
            "temp" => tr("Temperature").into(),
            "pres" => tr("Pressure").into(),
            "afocal" => tr("Afocal").into(),
            "apodtype" => tr("Apodization type").into(),
            "apod" => tr("Apodization factor").into(),
            "aiming" => tr("Ray aiming").into(),
            "ropd" => tr("OPD reference").into(),
            "pshx" => tr("Pupil shift X").into(),
            "pshy" => tr("Pupil shift Y").into(),
            "pshz" => tr("Pupil shift Z").into(),
            "pscx" => tr("Pupil compress X").into(),
            "pscy" => tr("Pupil compress Y").into(),
            "polun" => tr("Unpolarized").into(),
            "poljx" => tr("Input polarization Jx").into(),
            "poljy" => tr("Input polarization Jy").into(),
            "polpx" => tr("Input polarization X phase").into(),
            "polpy" => tr("Input polarization Y phase").into(),
            _ if n.starts_with("wave") => trf("Wave {}", &[&&n[4..]]),
            _ if n.starts_with("wwt") => trf("Wave {} weight", &[&&n[3..]]),
            _ if n.starts_with("fwt") => trf("Field {} weight", &[&&n[3..]]),
            _ if n.starts_with("fx") => trf("Field {} X", &[&&n[2..]]),
            _ if n.starts_with("fy") => trf("Field {} Y", &[&&n[2..]]),
            _ if n.len() > 3 && ["vdx", "vdy", "vcx", "vcy", "van"].contains(&&n[..3]) => trf(
                "Field {} vignetting {}",
                &[&&n[3..], &n[..3].to_ascii_uppercase()],
            ),
            _ => String::new(),
        };
    };
    let what = match k.to_ascii_lowercase().as_str() {
        "decenter/0" => tr("Decenter X").to_string(),
        "decenter/1" => tr("Decenter Y").into(),
        "tilt/0" => tr("Tilt X").into(),
        "tilt/1" => tr("Tilt Y").into(),
        "tilt/2" => tr("Tilt Z").into(),
        "c" => tr("Curvature").to_string(),
        "r" => tr("Radius").into(),
        "k" => tr("Conic").into(),
        "t" => tr("Thickness").into(),
        "dx" => tr("Decenter X").into(),
        "dy" => tr("Decenter Y").into(),
        "tx" => tr("Tilt X").into(),
        "ty" => tr("Tilt Y").into(),
        "tz" => tr("Tilt Z").into(),
        "dn" => tr("index offset").into(),
        "disp" => tr("dispersion change").into(),
        "semi" => tr("Semi-diameter").into(),
        "ignore" => tr("Ignore this surface").into(),
        "apmax" => tr("Aperture maximum radius").into(),
        "apmin" => tr("Aperture minimum radius").into(),
        "apdx" => tr("Aperture decenter X").into(),
        "apdy" => tr("Aperture decenter Y").into(),
        "aptype" => tr("Aperture type").into(),
        "beforeorder" => tr("Order before the surface").into(),
        "afterorder" => tr("Order after the surface").into(),
        "nd" => tr("Model glass nd").into(),
        "vd" => tr("Model glass vd").into(),
        "dpgf" => tr("Model glass dPgF").into(),
        "tce" => tr("Thermal expansion coefficient").into(),
        "mech" => tr("Mechanical semi-diameter").into(),
        "chip" => tr("Chip zone").into(),
        "cror" => tr("Coordinate return").into(),
        "crsr" => tr("Coordinate return surface").into(),
        "coating" => tr("Coating").into(),
        "csp1" | "csp2" => trf("Curvature solve value {}", &[&&k[3..]]),
        "tsp1" | "tsp2" | "tsp3" => trf("Thickness solve value {}", &[&&k[3..]]),
        p if p.starts_with("psp") && p.contains('_') => {
            let (i, n) = p[3..].split_once('_').unwrap_or_default();
            trf("Parameter {} pickup value {}", &[&n, &i])
        }
        b if tilt_slot(b).is_some() => {
            let (after, i) = tilt_slot(b).unwrap_or_default();
            let what = [
                tr("Decenter X"),
                tr("Decenter Y"),
                tr("Tilt X"),
                tr("Tilt Y"),
                tr("Tilt Z"),
            ][i];
            if after {
                trf("{} after the surface", &[&what])
            } else {
                trf("{} before the surface", &[&what])
            }
        }
        "material" => tr("Material").into(),
        "shift" => tr("Shift").into(),
        a if a.starts_with('a') && a[1..].parse::<u8>().is_ok() => {
            trf("r^{} coefficient", &[&&a[1..]])
        }
        z if z.starts_with('z') && z[1..].parse::<u16>().is_ok() => trf("Zernike {}", &[&&z[1..]]),
        _ => return String::new(),
    };
    if who.trim().parse::<usize>().is_ok() {
        trf("Surface {} {}", &[&who.trim(), &what])
    } else {
        trf("{} {}", &[&who.trim(), &what])
    }
}

/// 面タイプの係数（偶数次非球面・自由曲面 a2〜a16、Zernike z1〜z37）
fn coef_kinds(typ: &str) -> Vec<String> {
    let t = lensbench_core::edit::surf_type_parse(typ).ok();
    let mut v = Vec::new();
    if t.is_some_and(|t| t == SurfType::EvenAsph || lensbench_core::freeform::is_freeform(t)) {
        v.extend((1..=8).map(|i| format!("a{}", 2 * i)));
    }
    if matches!(t, Some(SurfType::ZernikeStd | SurfType::ZernikeFringe)) {
        v.extend((1..=37).map(|i| format!("z{i}")));
    }
    v
}

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// 面 j の種類 k を core が受け付けるか（core の `System::check_param` と同じ条件）
fn surf_ok(sys: &Sys, j: usize, k: &str) -> bool {
    let (typ, _, mirror) = &sys.surfs[j];
    let t = lensbench_core::edit::surf_type_parse(typ).ok();
    let curved = t.is_some_and(|t| {
        matches!(t, SurfType::Standard | SurfType::EvenAsph)
            || lensbench_core::freeform::is_freeform(t)
    });
    let cb = t == Some(SurfType::CoordBrk);
    match k {
        "r" | "c" | "k" => j > 0 && curved,
        "dx" | "dy" | "tx" | "ty" | "tz" => j > 0,
        "t" => j + 1 < sys.surfs.len(),
        "dn" | "disp" => !mirror && !cb,
        _ => true,
    }
}

/// 面 j で候補にする種類
pub fn surf_kinds(sys: &Sys, j: usize, set: Set) -> Vec<String> {
    let typ = sys.surfs[j].0.as_str();
    let cb = typ == "COORDBRK";
    let mut v = match set {
        Set::Var { combo: true } => strs(&["t", "r", "k"]),
        Set::Var { .. } if cb => strs(&["t", "dx", "dy", "tx", "ty", "tz"]),
        Set::Var { .. } => strs(&["r", "c", "t", "k", "dx", "dy", "tx", "ty", "tz"]),
        Set::Any if cb => strs(&["t", "dx", "dy", "tx", "ty", "tz"]),
        Set::Any => strs(&[
            "r", "c", "t", "k", "dx", "dy", "tx", "ty", "tz", "dn", "disp",
        ]),
        Set::Swap { .. } => return Vec::new(),
    };
    if !cb {
        v.extend(coef_kinds(typ));
    }
    v.retain(|k| surf_ok(sys, j, k));
    v
}

/// 玉・群で候補にする種類
pub fn unit_kinds(set: Set) -> &'static [&'static str] {
    match set {
        Set::Any => &["shift", "dx", "dy", "tx", "ty", "tz", "dn", "disp"],
        Set::Var { combo: true } => &[],
        Set::Var { .. } | Set::Swap { .. } => &["shift", "dx", "dy", "tx", "ty", "tz"],
    }
}

/// 候補の (名前, 説明) の全部
pub fn names(sys: &Sys, set: Set) -> Vec<(String, String)> {
    let mut v: Vec<String> = Vec::new();
    if let Set::Swap { gaps } = set {
        let mut out: Vec<(String, String)> = gaps
            .iter()
            .map(|(id, d)| (format!("{id}.t"), d.clone()))
            .collect();
        for u in &sys.units {
            for k in unit_kinds(set) {
                let n = format!("{u}.{k}");
                let d = param_desc(&n);
                out.push((n, d));
            }
        }
        return out;
    }
    // 組合せの変数は要素の面・空気・玉・群の住所で（面の番号のままは要素に属さない面だけ）
    let block = matches!(set, Set::Var { combo: true }) && !sys.faces.is_empty();
    for j in 0..sys.surfs.len() {
        for k in surf_kinds(sys, j, set) {
            let n = format!("{j}.{k}");
            v.push(match block {
                true => crate::run_set::var_names::to_block(sys, &n).unwrap_or(n),
                false => n,
            });
        }
    }
    if block {
        for (id, place, shift) in &sys.moves {
            v.extend(crate::run_set::var_names::motion_names(id, *place, *shift));
        }
    }
    for u in &sys.units {
        for k in unit_kinds(set) {
            v.push(format!("{u}.{k}"));
        }
    }
    if matches!(set, Set::Any) {
        v.push("objx".into());
        v.push("objy".into());
        v.extend((1..=sys.waves).map(|i| format!("wave{i}")));
    }
    v.into_iter()
        .map(|n| {
            let d = param_desc(&n);
            (n, d)
        })
        .collect()
}

/// 打った文字に合う候補（前方一致を先に、次に名前・説明の部分一致）。多すぎるときは先頭だけ。候補は (名前, 説明) と、
/// 打つたびに作らないように前もって作ったその小文字
pub fn complete_lower(
    all: &[(String, String, String, String)],
    text: &str,
) -> Vec<(String, String)> {
    let q = text.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let (mut head, mut rest) = (Vec::new(), Vec::new());
    for (n, d, ln, ld) in all {
        match lensbench_gui_base::choices::match_rank(ln, ld, &q) {
            Some(true) => head.push((n.clone(), d.clone())),
            Some(false) if rest.len() < 200 => rest.push((n.clone(), d.clone())),
            _ => {}
        }
    }
    head.extend(rest);
    head.truncate(200);
    head
}
