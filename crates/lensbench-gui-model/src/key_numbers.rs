//! 画面にいつも出す系の数（下の状態の行と、図の上に並べる見張る数）。serve の `info` の答えから

use lensbench_core::projection::Projection;
use lensbench_core::text::{fmt_num, fmt_sig};
use lensbench_gui_base::i18n::{n_, tr, trf};
use serde::Deserialize;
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

/// 組んである系の射影方式（`info` の `projection`。無ければ f tan θ）
pub(crate) fn projection_of(info: &Value) -> Projection {
    Projection::deserialize(&info["projection"]).unwrap_or_default()
}

/// 物体から像まで（物体が有限のときだけの値）
const OBJECT_TO_IMAGE: &str = n_("Object to image");

/// 面 1 から像面まで
const TOTAL_TRACK: &str = n_("Total track");

/// 値に重ねたときの説明（無ければ空）
fn hint(name: &str) -> &'static str {
    match name {
        TOTAL_TRACK => tr("Extent along z from surface 1 to the image. In a folded system this differs from the length of the light path"),
        OBJECT_TO_IMAGE => tr("Length of the light path along the axis from the object to the image, also in a folded system"),
        _ => "",
    }
}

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
        (TOTAL_TRACK, of("total_track", 1e2, " mm")),
        (OBJECT_TO_IMAGE, of("object_to_image", 1e2, " mm")),
        (
            projection_of(info).image_height_name(),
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
    let d = fmt_sig(z.abs(), 3);
    Some(match z > 0.0 {
        true => trf("The paraxial focus is {} mm behind the image plane", &[&d]),
        false => trf(
            "The paraxial focus is {} mm in front of the image plane",
            &[&d],
        ),
    })
}

/// 下の状態の行の数（名前・値・重ねたときの説明）。値の無い物は「—」、出る光が平行で意味の無い物と、無限遠の物体から像までは出さない
pub fn status(info: &Value) -> Vec<(&'static str, String, &'static str)> {
    let flat = collimated(info);
    (all(info).into_iter())
        .filter(|(k, v)| v.is_some() || !flat && *k != OBJECT_TO_IMAGE)
        .map(|(k, v)| (tr(k), v.unwrap_or_else(|| "—".into()), hint(k)))
        .collect()
}

/// 面・視野・波長の数
pub fn counts(surfaces: usize, fields: usize, waves: usize) -> String {
    trf(
        "{} surfaces · {} fields · {} wavelengths",
        &[&surfaces, &fields, &waves],
    )
}

/// 図の上に並べる数（焦点距離と F 値）
fn watched(info: &Value) -> Vec<(&'static str, String)> {
    (all(info).into_iter().take(2))
        .filter_map(|(k, v)| Some((tr(k), v?)))
        .collect()
}

/// 図の上に出す視野の数の上限（低い画面で図を狭くしない）
const MAX_FIELDS: usize = 6;

/// 変更前との差の字と、良くなったか（小さいほど良い値）
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub text: String,
    pub better: bool,
}

/// `was` から `now` への変わり。同じ値なら None
pub fn change(now: f64, was: f64) -> Option<Change> {
    let d = now - was;
    if d.abs() < 1e-12 * now.abs().max(1e-300) {
        return None;
    }
    Some(Change {
        text: format!("{}{}", if d > 0.0 { "+" } else { "" }, fmt_sig(d, 3)),
        better: d < 0.0,
    })
}

/// 視野 1 つのスポットの RMS 半径（重心から）と、変更前の値
#[derive(Debug, Clone, PartialEq)]
pub struct FieldRms {
    field: u64,
    now: f64,
    was: Option<f64>,
    unit: String,
}

/// スポットの結果 `v` の視野ごとの RMS（mm は µm に）。`prev` は変更前の結果（単位の違う結果、アフォーカルに切り替えたときの
/// 長さと角度とは比べない）
pub fn field_rms(v: &Value, prev: Option<&Value>) -> Vec<FieldRms> {
    let (k, unit) = match v["unit"].as_str() {
        Some("mm") | None => (1e3, "µm"),
        Some(u) => (1.0, u),
    };
    let prev = prev.filter(|p| p["unit"] == v["unit"]);
    let of = |v: &Value, f: u64| {
        let s = v["spot"].as_array()?.iter().find(|s| s["field"] == f)?;
        Some(s["rms_centroid"].as_f64()? * k)
    };
    let spots = v["spot"].as_array().into_iter().flatten();
    spots
        .filter_map(|s| {
            let field = s["field"].as_u64()?;
            Some(FieldRms {
                field,
                now: of(v, field)?,
                was: prev.and_then(|p| of(p, field)),
                unit: unit.into(),
            })
        })
        .collect()
}

/// 図の上に並べる、最初のスポットのカードの様子
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpotNow<'a> {
    /// カードか結果が無い
    None,
    /// 計算し直すまで古い（今の焦点距離と並べて読み違えるので、値を出さない）
    Old,
    Fields(&'a [FieldRms]),
}

/// 図の上に並べる 1 組: 名前・値・変更前との差
#[derive(Debug, Clone, PartialEq)]
pub struct Watched {
    pub name: String,
    pub value: String,
    pub change: Option<Change>,
}

/// 結果の区画が見えていない間、図の上に並べる数: 焦点距離・F 値と、視野ごとの RMS
pub fn watch(info: Option<&Value>, spot: SpotNow<'_>) -> Vec<Watched> {
    let plain = |name: &str, value: String| Watched {
        name: name.into(),
        value,
        change: None,
    };
    let mut out: Vec<Watched> = (info.map(watched).into_iter().flatten())
        .map(|(k, v)| plain(k, v))
        .collect();
    match spot {
        SpotNow::None => {}
        SpotNow::Old => out.push(plain(tr("RMS"), tr("out of date (F5 computes it)").into())),
        SpotNow::Fields(l) => {
            out.extend(l.iter().take(MAX_FIELDS).map(|r| Watched {
                name: trf("RMS, field {}", &[&r.field]),
                value: format!("{} {}", fmt_sig(r.now, 3), r.unit),
                change: r.was.and_then(|w| change(r.now, w)),
            }));
            if l.len() > MAX_FIELDS {
                out.push(plain("…", String::new()));
            }
        }
    }
    out
}
