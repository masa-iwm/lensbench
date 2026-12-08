//! 版 1 のプロジェクト・ユーザーカタログと版 2 のシステムファイルを、今の版に書き直す（一度きりの変換、
//! `lensbench project upgrade`）。読むときは古い版を読まず、この変換を案内する

use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::surface::CurvWord;
use crate::sysfile_v2::{self as sf, Row};
use crate::SurfSpec;

/// 古い版のファイルを読んだときの案内
pub const HINT: &str = "convert it once with `lensbench project upgrade <file>`";
/// 版を書いていないファイルが読めないときの案内
pub const HINT_MAYBE: &str =
    "if it is a file of format version 1, convert it once with `lensbench project upgrade <file>`";

/// ファイルの JSON を今の版に。書き直したら true（もう今の版なら false）
pub fn upgrade(v: &mut Value) -> Result<bool, String> {
    let format = v
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let ver = v.get("format_version").and_then(Value::as_u64);
    if format == crate::sysfile::FORMAT {
        if ver != Some(2) {
            return Ok(false);
        }
        let rows = v
            .pointer_mut("/system/surfaces")
            .and_then(Value::as_array_mut)
            .ok_or("system file: no system.surfaces")?;
        for r in rows.iter_mut() {
            *r = old_row(r)?;
        }
        v["format_version"] = json!(crate::sysfile::FORMAT_VERSION);
        // hash は system の書き方から作るので、書き換えた中身で作り直す（残すと読むたびに合わない注意が出る）
        if v.get("hash").is_some() {
            v["hash"] = json!(crate::sysfile::hash_value(&v["system"]));
        }
        return Ok(true);
    }
    if !format.is_empty() && format != crate::model::PROJECT_FORMAT {
        return Err(format!("format {format} is not a project or system file"));
    }
    if ver.is_some_and(|n| n >= 2) {
        return Ok(false);
    }
    walk(v)?;
    // ユーザーカタログ（items のある JSON）には形式の印を付けない
    if let Value::Object(o) = v {
        if !o.contains_key("items") {
            let mut out = Map::new();
            for (k, x) in std::mem::take(o) {
                if k == "$schema" {
                    out.insert(k, x);
                    out.insert("format".into(), json!(crate::model::PROJECT_FORMAT));
                    out.insert(
                        "format_version".into(),
                        json!(crate::model::PROJECT_FORMAT_VERSION),
                    );
                } else if k != "format" && k != "format_version" {
                    out.insert(k, x);
                }
            }
            if !out.contains_key("format") {
                out.insert("format".into(), json!(crate::model::PROJECT_FORMAT));
                out.insert(
                    "format_version".into(),
                    json!(crate::model::PROJECT_FORMAT_VERSION),
                );
            }
            *o = out;
        }
    }
    Ok(true)
}

/// 版 1 の面の上書き `{"surface", "coordbrk", "fields"}`（系の面の値の名前）を `{"surface" か "coordinate_break",
/// "set"}`（面の鍵）に。版 1 の値は系の符号なので、鏡の後のブロックの曲率・厚さ・非球面の上書きは符号が逆になる
/// （変換では展開しないので直さない。CHANGELOG に書く）
fn edit_v1(e: &Value) -> Result<Value, String> {
    let i = e["surface"].as_u64().ok_or("surface_edits: no surface")?;
    let cb = e["coordbrk"] == true;
    let fields = e["fields"].as_object().cloned().unwrap_or_default();
    let set = crate::surface_edit::fields_to_set(&fields, cb, 1.0, 1.0)
        .map_err(|x| format!("surface_edits: {x}"))?;
    Ok(if cb {
        json!({ "coordinate_break": i, "set": set })
    } else {
        json!({ "surface": i, "set": set })
    })
}

/// 木をたどって、面の並び（`surfaces`）の面と鏡の行、面の上書きを書き直す
fn walk(v: &mut Value) -> Result<(), String> {
    match v {
        Value::Object(o) => {
            if let Some(Value::Array(ss)) = o.get_mut("surfaces") {
                for q in ss.iter_mut() {
                    surface_v1(q)?;
                }
            }
            if let Some(Value::Array(es)) = o.get_mut("surface_edits") {
                for e in es.iter_mut() {
                    *e = edit_v1(e)?;
                }
            }
            if o.get("type").and_then(Value::as_str) == Some("mirror") {
                if let Some(r) = o.get_mut("row") {
                    *r = old_row(r)?;
                }
            }
            for (k, x) in o.iter_mut() {
                if k != "surfaces" && k != "row" && k != "surface_edits" {
                    walk(x)?;
                }
            }
        }
        Value::Array(a) => {
            for x in a {
                walk(x)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// 版 1 の面（SurfSpec）を今の面に
fn surface_v1(q: &mut Value) -> Result<(), String> {
    let Value::Object(o) = q else {
        return Err("a surface is not an object".into());
    };
    if let Some(r) = o.remove("row") {
        if !o.is_empty() {
            return Err("a surface written as row has other keys".into());
        }
        *q = old_row(&r)?;
        return Ok(());
    }
    if o.get("radius").is_some_and(Value::is_null) {
        o.remove("radius");
    }
    if let Some(g) = o.remove("glass") {
        let m = match g.as_str().map(str::trim) {
            Some(t) => match t.parse::<f64>() {
                Ok(n) => json!(n),
                Err(_) => json!(t),
            },
            None => g,
        };
        o.insert("medium".into(), m);
    }
    if let Some(c) = o.remove("coat") {
        o.insert("coating".into(), c);
    }
    // 版 1 は半直径を省くと 0（自動でない）。今は省くと自動
    if !o.contains_key("semi") {
        o.insert("semi".into(), json!(0.0));
    }
    let mut action: Option<Value> = None;
    match o.remove("shape").as_ref().and_then(Value::as_str) {
        None | Some("standard") => {}
        Some("odd_asph") => {
            o.insert("shape".into(), json!("odd_asphere"));
        }
        Some("toroidal") => {
            o.insert("shape".into(), json!("toroid"));
            if let Some(r) = o.remove("radius_x").filter(|r| !r.is_null()) {
                o.insert("toroid".into(), json!({ "radius_x": r }));
            }
        }
        Some("fresnel") => action = Some(json!({ "fresnel": {} })),
        Some(s) => return Err(format!("surface shape {s}")),
    }
    o.remove("radius_x");
    if let Some(j) = o.remove("jones") {
        action = Some(json!({ "jones": { "matrix": j } }));
    }
    for k in ["polarizer", "waveplate"] {
        if let Some(x) = o.remove(k) {
            action = Some(json!({ k: x }));
        }
    }
    if let Some(b) = o.remove("birefringent") {
        action = Some(match &b {
            Value::String(s) if s == "out" => json!("birefringent_out"),
            Value::Object(m) if m.contains_key("in") => json!({ "birefringent_in": m["in"] }),
            _ => return Err(format!("birefringent {b}")),
        });
    }
    if let Some(a) = action {
        o.insert("action".into(), a);
    }
    if let Some(t) = o.remove("tilt") {
        let t: [f64; 2] = serde_json::from_value(t).map_err(|e| format!("tilt: {e}"))?;
        o.insert("before".into(), json!({ "tilt": [t[0], t[1], 0.0] }));
        o.insert("after".into(), json!("reverse"));
    }
    let order = o.remove("order");
    if let Some(cb) = o.remove("coordbrk") {
        let d: [f64; 5] = serde_json::from_value(cb).map_err(|e| format!("coordbrk: {e}"))?;
        let mut b = json!({ "decenter": [d[0], d[1]], "tilt": [d[2], d[3], d[4]] });
        if let Some(n) = order.filter(|n| n.as_u64().is_some_and(|n| n != 0)) {
            b["order"] = n;
        }
        o.insert("coordinate_break".into(), b);
    }
    // 読み直して確かめ（知らない項目・合わない欄は誤り）、欄の順を型の順に
    let s: SurfSpec = serde_json::from_value(q.clone()).map_err(|e| format!("surface {q}: {e}"))?;
    s.to_row().map_err(|e| format!("surface {q}: {e}"))?;
    *q = serde_json::to_value(s).map_err(|e| e.to_string())?;
    Ok(())
}

/// 版 2 のシステムファイルの行（鏡の行・面の行もこの綴り）を今の面に
fn old_row(r: &Value) -> Result<Value, String> {
    // JSON に書けない数（`{"$f": "inf"}`）はシステムファイルを読むときと同じに数へ戻し、書くときに戻す
    let c = crate::sysfile::from_json(r.clone()).map_err(|e| format!("row {r}: {e}"))?;
    let o: OldRow = crate::lenient::decode(c, "row").map_err(|e| e.to_string())?;
    let s = SurfSpec::from_row(&Row::from(o), CurvWord::C);
    let c = ciborium::value::Value::serialized(&s).map_err(|e| e.to_string())?;
    crate::sysfile::to_json(c).map_err(|e| e.to_string())
}

/// 版 2 のシステムファイルの行の綴り
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OldRow {
    /// 物体面の印（最初の行。読むときは確かめるだけ）
    #[serde(default)]
    object: bool,
    /// 像面の印（最後の行）
    #[serde(default)]
    image: bool,
    #[serde(default)]
    comment: String,
    /// 座標ブレーク（面でなく座標系だけを変える行）
    #[serde(default)]
    coordinate_break: Option<sf::Tilt>,
    /// 面の形（省略は平面の標準面）
    #[serde(default)]
    shape: Option<sf::Shape>,
    /// 面の働き（省略は屈折）
    #[serde(default)]
    action: Option<sf::Action>,
    /// 面の開口（省略は開口なし）
    #[serde(default)]
    aperture: Option<sf::Aperture>,
    /// 膜の名前
    #[serde(default)]
    coating: String,
    /// 絞り
    #[serde(default)]
    stop: bool,
    /// 半直径 [mm]。"auto" は光線から求める
    #[serde(default)]
    semi: Option<sf::Semi>,
    /// 面の前の傾き・偏心
    #[serde(default)]
    before: Option<sf::Tilt>,
    /// 面の後の傾き・偏心（"reverse" は前の変換を戻す）
    #[serde(default)]
    after: Option<sf::After>,
    /// 無視する
    #[serde(default)]
    ignore: bool,
    /// 次の面までの厚さ [mm]
    #[serde(default)]
    t: f64,
    /// 面の後の媒質（省略は空気。鏡・座標ブレークでは前の媒質）
    #[serde(default)]
    medium: Option<sf::Medium>,
    /// 媒質の屈折率のずれ（全波長に足す）
    #[serde(default)]
    dn: f64,
    /// 媒質の分散の相対変化: n = n0(λ) + dn + disp·(n0(λ) − n0(主波長))
    #[serde(default)]
    disp: f64,
    /// ガラスの d 線の屈折率のずれ（OpticStudio の TIND）: モデルガラスの式で nd を変えた差を波長ごとに足す
    #[serde(default)]
    dnd: f64,
    /// ガラスのアッベ数のずれ（OpticStudio の TABB）: モデルガラスの式で vd を変えた差を波長ごとに足す
    #[serde(default)]
    dvd: f64,
    /// 面の熱膨張係数 [1e-6/°C]（OpticStudio のレンズデータの TCE の列。光線追跡には効かない）
    #[serde(default)]
    tce: f64,
    /// 固定した機械半径 [mm]（OpticStudio の Mech Semi-Dia。省略は自動: ガラスでつながる面の縁 + チップゾーンの最大。
    /// 自動より小さければ自動のまま）
    #[serde(default)]
    mech: Option<f64>,
    /// チップゾーン [mm]（OpticStudio の Chip Zone）: 面の形をクリア半径からこの幅だけ外へ延ばし、その外を平らにする
    #[serde(default)]
    chip: f64,
}

impl From<OldRow> for Row {
    fn from(o: OldRow) -> Row {
        Row {
            object: o.object,
            image: o.image,
            comment: o.comment,
            coordinate_break: o.coordinate_break,
            shape: o.shape,
            action: o.action,
            aperture: o.aperture,
            coating: o.coating,
            stop: o.stop,
            semi: o.semi,
            before: o.before,
            after: o.after,
            ignore: o.ignore,
            t: o.t,
            medium: o.medium,
            dn: o.dn,
            disp: o.disp,
            dnd: o.dnd,
            dvd: o.dvd,
            tce: o.tce,
            mech: o.mech,
            chip: o.chip,
        }
    }
}
