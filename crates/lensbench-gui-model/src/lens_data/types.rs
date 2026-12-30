//! 面タイプの名前と、面タイプのパラメータ（Par 1〜8）の名前・値

use lensbench_docedit::names::xy_name;
use lensbench_gui_base::i18n::{n_, tr, trf};
use serde_json::{json, Map, Value};
use std::borrow::Cow;

use super::{Row, MAX_PAR};

/// 面タイプの名前と説明（種類の列の候補）
pub const TYPE_NAMES: &[(&str, &str)] = &[
    ("STANDARD", n_("Standard")),
    ("EVENASPH", n_("Even asphere")),
    ("COORDBRK", n_("Coordinate break")),
    ("PARAXIAL", n_("Paraxial lens")),
    ("TOROIDAL", n_("Toroidal")),
    ("JONESMAT", n_("Jones matrix")),
    ("SZERNSAG", n_("Zernike (Standard)")),
    ("FZERNSAG", n_("Zernike (Fringe)")),
    ("GRID_SAG", n_("Grid Sag")),
    ("ODDASPHE", n_("Odd asphere")),
    ("TILTSURF", n_("Tilted")),
    ("IRREGULA", n_("Irregular")),
    ("BICONICXY", n_("Biconic + XY polynomial")),
    ("FRESNELS", n_("Fresnel")),
    ("CFRESNEL", n_("Cylinder Fresnel")),
    ("BINARY_2", n_("Binary 2")),
    ("BINARY_1", n_("Binary 1")),
    ("DGRATING", n_("Diffraction grating")),
    ("GRINSUR8", n_("GRIN (Gradium)")),
    ("GRINSUR9", n_("GRIN (Gradient 9)")),
    ("GRINSUR5", n_("GRIN (Gradient 5)")),
    ("USER", n_("User defined")),
];

/// Odd Asphere のパラメータ 1〜8（β_1..β_8）
const ODD_LABELS: [&str; 8] = [
    n_("r¹ coeff"),
    n_("r² coeff"),
    n_("r³ coeff"),
    n_("r⁴ coeff"),
    n_("r⁵ coeff"),
    n_("r⁶ coeff"),
    n_("r⁷ coeff"),
    n_("r⁸ coeff"),
];
/// Tilted のパラメータ 1・2（tan α・tan β）
const TILT_LABELS: [&str; 2] = [n_("X tangent"), n_("Y tangent")];
/// Irregular のパラメータ 1〜8（傾きと角度は度）
const IRR_LABELS: [&str; 8] = [
    n_("Decenter X"),
    n_("Decenter Y"),
    n_("Tilt X"),
    n_("Tilt Y"),
    n_("Z spherical"),
    n_("Z astigmatism"),
    n_("Z coma"),
    n_("Angle"),
];

/// 種類の列で選べない面タイプ: 面の上書きに書けないか、形のデータをファイルから読むので、替えただけでは面にならない
const NO_MAKE: [&str; 9] = [
    "COORDBRK", "GRID_SAG", "FRESNELS", "CFRESNEL", "BINARY_2", "GRINSUR8", "GRINSUR9", "GRINSUR5",
    "USER",
];

/// 面の種類を typ に替えられない理由（替えられるなら None）
pub fn type_off(typ: &str) -> Option<String> {
    (NO_MAKE.contains(&typ)).then(|| {
        trf(
            "A surface cannot be changed to {} here: its shape data is read from a file (.zmx), or it is set in the element properties",
            &[&typ],
        )
    })
}

/// 種類の一覧の下に出す字（一覧に無い種類と理由）
pub fn type_footer() -> String {
    trf(
        "Not in the list: {}. Their shape data is read from a file (.zmx), or they are set in the element properties",
        &[&NO_MAKE.join(", ")],
    )
}

/// Zernike の面のパラメータの列: 1〜8 は偶数次の係数、9・10 は項の中心の偏心、11 は正規化半径、12 から Z1 …（9 と 10 は
/// OpticStudio の PARM 9・10 と同じ）
pub(super) const ZERN_NORM: u8 = 11;
const ZERN_DEC: [&str; 2] = [n_("Zernike decenter X"), n_("Zernike decenter Y")];

/// Zernike の面の種類か
pub fn is_zernike(typ: &str) -> bool {
    matches!(typ, "SZERNSAG" | "FZERNSAG")
}

/// Zernike の面のパラメータの列 i の、項の番号（0 から。項の列でなければ None）
pub(super) fn zern_term(i: u8) -> Option<usize> {
    Some(usize::from(i.checked_sub(ZERN_NORM + 1)?))
}

/// バイコーニック + XY 多項式の面のパラメータの列: 1 は x の向きの半径、2 は x の向きの円錐係数、3 は正規化半径、4 から項
pub(super) const XY_NORM: u8 = 3;
const BIC_LABELS: [&str; 3] = [n_("X radius"), n_("X conic"), n_("Normalization radius")];

/// 表の列に少なくとも出す項の次数
const XY_DEGREE: usize = 4;

/// バイコーニック + XY 多項式の面の種類か
pub fn is_biconic(typ: &str) -> bool {
    typ == "BICONICXY"
}

/// バイコーニック + XY 多項式の面のパラメータの列 i の、項の番号（0 から。項の列でなければ None）
pub(super) fn xy_term(i: u8) -> Option<usize> {
    Some(usize::from(i.checked_sub(XY_NORM + 1)?))
}

/// 係数の数 n の XY 多項式の欄に出す項の数: 使っている次数の終わりまで（少なくとも 4 次）
pub fn xy_shown(n: usize) -> usize {
    let whole = |d: usize| (d + 1) * (d + 2) / 2 - 1;
    (XY_DEGREE..)
        .map(whole)
        .find(|&m| m >= n)
        .unwrap_or(n)
        .min(lensbench_core::biconic::MAX_TERMS)
}

/// Binary 1・2 の面のパラメータの列: 1〜8 は偶数次の係数、9 は次数。Binary 1 は 10 が位相の正規化半径、11 から位相の項
pub(super) const BIN_ORDER: u8 = 9;
pub(super) const BIN_NORM: u8 = 10;
/// 回折格子の面のパラメータの列
const GRATING_LABELS: [&str; 2] = [n_("Lines per mm"), n_("Diffraction order")];

/// Binary 1 の面の種類か
pub fn is_binary1(typ: &str) -> bool {
    typ == "BINARY_1"
}

/// Binary 1 の面のパラメータの列 i の、位相の項の番号（0 から。項の列でなければ None）
pub(super) fn phase_term(i: u8) -> Option<usize> {
    Some(usize::from(i.checked_sub(BIN_NORM + 1)?))
}

/// 種類 typ の面のパラメータの列 i が回折の値なら、面の値の名前と、並びの何番目か
pub(super) fn phase_field(typ: &str, i: u8) -> Option<(&'static str, Option<usize>)> {
    Some(match (typ, i) {
        ("DGRATING", 1) => ("grating_lines", None),
        ("DGRATING", 2) => ("grating_order", None),
        ("BINARY_2", BIN_ORDER) => ("binary2_order", None),
        ("BINARY_1", BIN_ORDER) => ("binary1_order", None),
        ("BINARY_1", BIN_NORM) => ("binary1_norm", None),
        ("BINARY_1", _) if i <= MAX_PAR => ("binary1_coef", Some(phase_term(i)?)),
        _ => return None,
    })
}

/// 種類の列に打った文字に合う面タイプ（前方一致を先に、次に名前・説明の部分一致）
pub fn type_matches(s: &str) -> Vec<&'static str> {
    let q = s.trim().to_uppercase();
    let mut out: Vec<&'static str> = TYPE_NAMES
        .iter()
        .filter(|(n, _)| n.starts_with(&q))
        .map(|x| x.0)
        .collect();
    for (n, d) in TYPE_NAMES {
        if !out.contains(n)
            && (n.contains(&q)
                || d.to_uppercase().contains(&q)
                || tr(d).to_uppercase().contains(&q))
        {
            out.push(n);
        }
    }
    out
}

/// 非球面の係数の名前（r² … r¹⁶）
const ASPH_LABELS: [&str; 8] = [
    n_("r² coeff"),
    n_("r⁴ coeff"),
    n_("r⁶ coeff"),
    n_("r⁸ coeff"),
    n_("r¹⁰ coeff"),
    n_("r¹² coeff"),
    n_("r¹⁴ coeff"),
    n_("r¹⁶ coeff"),
];
const TOR_LABELS: [&str; 7] = [
    n_("y² coeff"),
    n_("y⁴ coeff"),
    n_("y⁶ coeff"),
    n_("y⁸ coeff"),
    n_("y¹⁰ coeff"),
    n_("y¹² coeff"),
    n_("y¹⁴ coeff"),
];
const CB_LABELS: [&str; 6] = [
    n_("Decenter X"),
    n_("Decenter Y"),
    n_("Tilt X"),
    n_("Tilt Y"),
    n_("Tilt Z"),
    n_("Sequence"),
];
const JONES_LABELS: [&str; 8] = [
    n_("A re"),
    n_("A im"),
    n_("B re"),
    n_("B im"),
    n_("C re"),
    n_("C im"),
    n_("D re"),
    n_("D im"),
];

/// 面タイプ typ のパラメータ i（1〜）の名前。そのタイプに無ければ None（番号は計算側の surf_parm と同じ）
pub fn par_label(typ: &str, i: u8) -> Option<Cow<'static, str>> {
    if let (true, Some(n)) = (is_zernike(typ) && i <= MAX_PAR, zern_term(i)) {
        return Some(format!("Z{}", n + 1).into());
    }
    if let (true, Some(n)) = (is_biconic(typ) && i <= MAX_PAR, xy_term(i)) {
        return Some(xy_name(n).into());
    }
    match phase_field(typ, i) {
        Some((_, Some(n))) => return Some(trf("Phase {}", &[&xy_name(n)]).into()),
        Some(("binary1_norm", _)) => return Some(tr("Phase normalization radius").into()),
        Some((_, None)) if typ != "DGRATING" => return Some(tr(GRATING_LABELS[1]).into()),
        _ => {}
    }
    let i = i as usize;
    let l = match typ {
        "EVENASPH" | "FRESNELS" | "CFRESNEL" | "BINARY_1" | "BINARY_2" => {
            ASPH_LABELS.get(i.checked_sub(1)?)?
        }
        "SZERNSAG" | "FZERNSAG" if i == usize::from(ZERN_NORM) => n_("Normalization radius"),
        "SZERNSAG" | "FZERNSAG" if i > 8 => ZERN_DEC.get(i - 9)?,
        "SZERNSAG" | "FZERNSAG" => ASPH_LABELS.get(i.checked_sub(1)?)?,
        "DGRATING" => GRATING_LABELS.get(i.checked_sub(1)?)?,
        "BICONICXY" => BIC_LABELS.get(i.checked_sub(1)?)?,
        "TOROIDAL" if i == 1 => n_("Radius of rotation"),
        "TOROIDAL" => TOR_LABELS.get(i.checked_sub(2)?)?,
        "COORDBRK" => CB_LABELS.get(i.checked_sub(1)?)?,
        "PARAXIAL" if i == 1 => n_("Focal length"),
        "JONESMAT" => JONES_LABELS.get(i.checked_sub(1)?)?,
        "ODDASPHE" => ODD_LABELS.get(i.checked_sub(1)?)?,
        "TILTSURF" => TILT_LABELS.get(i.checked_sub(1)?)?,
        "IRREGULA" => IRR_LABELS.get(i.checked_sub(1)?)?,
        _ => return None,
    };
    Some(tr(l).into())
}

/// 面 r のパラメータの数（Zernike の項は、面の持つ項だけ。XY 多項式と Binary 1 の位相は [`xy_shown`]。表の列に入りきらない項は右の設定で）
pub fn par_count(r: &Row) -> u8 {
    if is_zernike(&r.typ) {
        let n = r.zern.as_ref().map_or(0, |z| z.coef.len());
        return ZERN_NORM + n.min(usize::from(MAX_PAR - ZERN_NORM)) as u8;
    }
    if is_biconic(&r.typ) {
        let n = xy_shown(r.bic.as_ref().map_or(0, |b| b.coef.len()));
        return XY_NORM + n.min(usize::from(MAX_PAR - XY_NORM)) as u8;
    }
    if is_binary1(&r.typ) {
        let n = xy_shown(r.phase.as_ref().map_or(0, |p| p.coef.len()));
        return BIN_NORM + n.min(usize::from(MAX_PAR - BIN_NORM)) as u8;
    }
    (1..=MAX_PAR)
        .take_while(|&i| par_label(&r.typ, i).is_some())
        .count() as u8
}

/// 面 r のパラメータ i の値
pub fn par_value(r: &Row, i: u8) -> Option<f64> {
    par_label(&r.typ, i)?;
    if let Some((key, n)) = phase_field(&r.typ, i) {
        let p = r.phase.clone().unwrap_or_default();
        return Some(match n {
            Some(n) => p.coef.get(n).copied().unwrap_or(0.0),
            None => p.num(key),
        });
    }
    if is_zernike(&r.typ) && i > 8 {
        let z = r.zern.clone().unwrap_or_default();
        return Some(match (i, zern_term(i)) {
            (_, Some(n)) => z.coef.get(n).copied().unwrap_or(0.0),
            (9, _) => z.dx,
            (10, _) => z.dy,
            _ => z.norm,
        });
    }
    if is_biconic(&r.typ) {
        let b = r.bic.clone().unwrap_or_default();
        let x = b.x_section(r);
        return Some(match (i, xy_term(i)) {
            (1, _) if x[0] == 0.0 => f64::INFINITY,
            (1, _) => 1.0 / x[0],
            (2, _) => x[1],
            (_, Some(n)) => b.coef.get(n).copied().unwrap_or(0.0),
            _ => b.norm(r),
        });
    }
    let i = i as usize;
    let at = |v: &[f64], j: usize| v.get(j).copied().unwrap_or(0.0);
    Some(match r.typ.as_str() {
        "TOROIDAL" if i == 1 => {
            if r.cx == 0.0 {
                f64::INFINITY
            } else {
                1.0 / r.cx
            }
        }
        "TOROIDAL" => at(&r.asph, i - 2),
        "COORDBRK" if i == 6 => r.cb_order,
        "COORDBRK" => at(&r.cb, i - 1),
        "PARAXIAL" => r.focal,
        "JONESMAT" => at(&r.jones, i - 1),
        _ => at(&r.asph, i - 1),
    })
}

/// 面 r のパラメータ i を v にする面の値（serve の edit の set_surface の fields）
pub fn par_fields(r: &Row, i: u8, v: f64) -> Result<Map<String, Value>, String> {
    let mut f = Map::new();
    if let Some((key, n)) = phase_field(&r.typ, i) {
        let v = match n {
            Some(n) => {
                let mut a = r.phase.as_ref().map_or(Vec::new(), |p| p.coef.clone());
                a.resize(a.len().max(n + 1), 0.0);
                a[n] = v;
                json!(a)
            }
            None if key == "binary1_norm" && v <= 0.0 => {
                return Err(tr("The normalization radius must be larger than 0").into())
            }
            None => json!(v),
        };
        f.insert(key.into(), v);
        return Ok(f);
    }
    if is_zernike(&r.typ) && i > 8 {
        let (key, v) = match (i, zern_term(i)) {
            (_, Some(n)) => {
                let mut a = r.zern.as_ref().map_or(Vec::new(), |z| z.coef.clone());
                a.resize(a.len().max(n + 1), 0.0);
                a[n] = v;
                ("zern_coef", json!(a))
            }
            (9, _) => ("zern_dx", json!(v)),
            (10, _) => ("zern_dy", json!(v)),
            _ if v > 0.0 => ("zern_norm", json!(v)),
            _ => return Err(tr("The normalization radius must be larger than 0").into()),
        };
        f.insert(key.into(), v);
        return Ok(f);
    }
    if is_biconic(&r.typ) {
        let b = r.bic.clone().unwrap_or_default();
        match (i, xy_term(i)) {
            (1, _) if v == 0.0 || v.is_infinite() => _ = f.insert("bic_cx".into(), json!(0.0)),
            (1, _) => _ = f.insert("bic_cx".into(), json!(1.0 / v)),
            (2, _) => _ = f.insert("bic_kx".into(), json!(v)),
            (_, Some(n)) => {
                let mut a = b.coef.clone();
                a.resize(a.len().max(n + 1), 0.0);
                a[n] = v;
                f.insert("xy_coef".into(), json!(a));
                // 正規化半径の無い面には、見せている値を書く
                if b.norm.is_none() {
                    f.insert("xy_norm".into(), json!(b.norm(r)));
                }
            }
            _ if v > 0.0 => _ = f.insert("xy_norm".into(), json!(v)),
            _ => return Err(tr("The normalization radius must be larger than 0").into()),
        }
        return Ok(f);
    }
    let i = i as usize;
    let put = |a: &[f64], j: usize, n: usize| -> Value {
        let mut a = a.to_vec();
        if a.len() < n.max(j + 1) {
            a.resize(n.max(j + 1), 0.0);
        }
        a[j] = v;
        json!(a)
    };
    match r.typ.as_str() {
        "TOROIDAL" if i == 1 => {
            let cx = if v == 0.0 || v.is_infinite() {
                0.0
            } else {
                1.0 / v
            };
            f.insert("cx".into(), json!(cx));
        }
        "TOROIDAL" => {
            f.insert("asph".into(), put(&r.asph, i - 2, 0));
        }
        "COORDBRK" if i == 6 => {
            if v != 0.0 && v != 1.0 {
                return Err(tr("Order is 0 (decenter then tilt) or 1 (tilt then decenter)").into());
            }
            f.insert("cb_order".into(), json!(v));
        }
        "COORDBRK" => {
            f.insert("cb".into(), put(&r.cb, i - 1, 5));
        }
        "PARAXIAL" => {
            f.insert("focal".into(), json!(v));
        }
        "JONESMAT" => {
            f.insert("jones".into(), put(&r.jones, i - 1, 8));
        }
        _ => {
            f.insert("asph".into(), put(&r.asph, i - 1, 0));
        }
    }
    Ok(f)
}
