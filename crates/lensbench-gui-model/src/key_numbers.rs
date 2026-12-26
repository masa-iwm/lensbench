//! 画面にいつも出す系の数（下の状態の行と、図の上に並べる見張る数）。serve の `info` の答えから

use lensbench_core::text::fmt_num;
use lensbench_gui_base::i18n::{n_, tr, trf};
use serde_json::Value;

/// これより暗い F 値は、光が平行とみなす（丸めと調整の残りで決まる大きな数になり、意味を持たない）
const COLLIMATED: f64 = 5000.0;

/// 出る光が平行か（像の側に焦点を持たない）。像の側の光の傾き（像の NA）で決める: 焦点距離は、物体が有限の系では出る光と
/// 結び付かない（4f のリレーは焦点を持たないが像を結び、コリメーターは焦点距離が有限でも平行な光を出す）
fn collimated(info: &Value) -> bool {
    let na = info["image_na"].as_f64();
    na.is_some_and(|x| x.abs() <= 1.0 / (2.0 * COLLIMATED))
}

/// 焦点距離が、入射瞳径に比べて意味を持たないほど長いか
fn afocal(info: &Value) -> bool {
    let of = |k: &str| info[k].as_f64().filter(|x| x.is_finite());
    match (of("effl"), of("epd")) {
        (Some(f), Some(d)) if d > 0.0 => f.abs() >= COLLIMATED * d,
        _ => false,
    }
}

/// 物体から像まで（物体が有限のときだけの値）
const OBJECT_TO_IMAGE: &str = n_("Object to image");

/// 系の数の名前と値（単位つき。大事な順）。焦点を持たない系の焦点距離は ∞ と書き、出る光が平行なら像の側の値は出さない
fn all(info: &Value) -> [(&'static str, Option<String>); 6] {
    let of = |k: &str, d: f64, unit: &str| {
        let x = info[k].as_f64()?;
        Some(format!("{}{unit}", fmt_num((x * d).round() / d)))
    };
    let flat = collimated(info);
    let image = |v: Option<String>| v.filter(|_| !flat);
    [
        (
            n_("Focal length"),
            match (afocal(info), flat) {
                (true, true) => Some(tr("∞ (collimated output)").into()),
                (true, false) => Some("∞".into()),
                (false, _) => of("effl", 1e3, " mm"),
            },
        ),
        (n_("Working F/#"), image(of("wfno", 1e2, ""))),
        (n_("Image space NA"), image(of("image_na", 1e4, ""))),
        (n_("Total track"), of("total_track", 1e2, " mm")),
        (OBJECT_TO_IMAGE, of("object_to_image", 1e2, " mm")),
        (
            n_("Paraxial image height"),
            image(of("paraxial_image_height", 1e3, " mm")),
        ),
    ]
}

/// 像面が近軸の焦点から焦点深度（±λ/(2NA²)）を超えて離れているときの文（波長・物体の距離・曲率を変えて像面を動かして
/// いないと離れる。収差の釣り合いでわざとずらす設計もあるので、誤りではない）
pub fn defocus(info: &Value) -> Option<String> {
    let of = |k: &str| info[k].as_f64().filter(|x| x.is_finite());
    let z = of("paraxial_defocus").filter(|_| !collimated(info))?;
    let na = of("image_na").filter(|x| *x > 0.0)?;
    let i = info["primary"].as_u64()?.checked_sub(1)?;
    let um = info["wavelengths_um"][i as usize].as_f64()?;
    if z.abs() <= um * 1e-3 / (2.0 * na * na) {
        return None;
    }
    let d = lensbench_core::text::fmt_sig(z.abs(), 3);
    Some(match z > 0.0 {
        true => trf("The paraxial focus is {} mm behind the image plane", &[&d]),
        false => trf(
            "The paraxial focus is {} mm in front of the image plane",
            &[&d],
        ),
    })
}

/// 下の状態の行の数。値の無い物は「—」、出る光が平行で意味の無い物と、無限遠の物体から像までは出さない
pub fn status(info: &Value) -> Vec<(&'static str, String)> {
    let flat = collimated(info);
    (all(info).into_iter())
        .filter(|(k, v)| v.is_some() || !flat && *k != OBJECT_TO_IMAGE)
        .map(|(k, v)| (tr(k), v.unwrap_or_else(|| "—".into())))
        .collect()
}

/// 図の上に並べる数（焦点距離と F 値）
pub fn watched(info: &Value) -> Vec<(&'static str, String)> {
    (all(info).into_iter().take(2))
        .filter_map(|(k, v)| Some((tr(k), v?)))
        .collect()
}
