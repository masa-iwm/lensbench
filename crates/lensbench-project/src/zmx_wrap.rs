//! .zmx の系を、.zmx を 1 つの zmx ブロックとして取り込むプロジェクトに書き換える（GUI が .zmx を組合せとして
//! 開くため）。作り直した系が元の系と同じかは [`same_system`] で確かめる

use super::*;
use serde_json::json;

/// [`zmx_project`] の zmx ブロックの id（GLRS をブロックの面で書くとき）
pub const ZMX_ID: &str = "zmx";

/// .zmx（`path`）の構成ごとの系 cfgs（cfgs[k - 1] が構成 k）の設定と、`path` をまるごと取り込む zmx ブロック 1 つの
/// プロジェクト。系 1 つでマルチコンフィグの表があれば、表から構成ごとの系を作る。構成が 2 つ以上なら、本体は構成 1 で、
/// 構成ごとに状態「Config k」を足す（zmx ブロックの config と、構成で変わる系の値）。
/// 書いた形が読めなければ誤り
pub fn zmx_project(cfgs: &[System], path: &str) -> lensbench_core::Result<Value> {
    let from_table: Vec<System>;
    let cfgs = match cfgs {
        [] => return Err("no system".into()),
        [s] => match s.configs().map(|c| c.n) {
            Some(n) => {
                from_table = (1..=n)
                    .map(|k| s.config(k))
                    .collect::<lensbench_core::Result<_>>()?;
                &from_table[..]
            }
            None => {
                let mut p = settings(s, path)?;
                set_catalogs(&mut p, std::slice::from_ref(s));
                checked(&p)?;
                return Ok(p);
            }
        },
        _ => cfgs,
    };
    let mut p = settings(&cfgs[0], path)?;
    p["blocks"][0]["id"] = json!(ZMX_ID);
    let mut states = Vec::new();
    for (i, s) in cfgs.iter().enumerate() {
        let q = settings(s, path)?;
        let (Some(a), Some(b)) = (p.as_object(), q.as_object()) else {
            unreachable!("settings write an object");
        };
        let mut project = serde_json::Map::new();
        for (key, v) in b {
            if key != "blocks" && a.get(key) != Some(v) {
                project.insert(key.clone(), v.clone());
            }
        }
        // 構成 1 にあって構成 k で省いた値は既定に戻す
        for key in a.keys().filter(|key| !b.contains_key(*key)) {
            let d = match key.as_str() {
                "telecentric" => json!(false),
                "floating_clip" => json!(true),
                "mech_clip" => json!(true),
                "apodization" => json!("uniform"),
                "ropd" => json!(2),
                "aim_pupil" => json!({}),
                "input_pol" => json!({}),
                "glass_template" => {
                    serde_json::to_value(lensbench_core::system::GlassTemplate::default())
                        .unwrap_or_default()
                }
                "environment" => json!({}),
                "afocal" => json!(false),
                "afocal_unit" => json!(AfocalUnit::default()),
                _ => Value::Null,
            };
            project.insert(key.clone(), d);
        }
        let k = i + 1;
        let mut set = json!({ "source": { "file": { "path": path, "config": k } } });
        if stop_face(s) != stop_face(&cfgs[0]) {
            set["stop"] = json!(stop_face(s));
        }
        states.push(json!({
            "name": format!("Config {k}"),
            "set": { ZMX_ID: set },
            "system": project,
        }));
    }
    p["states"] = json!(states);
    set_catalogs(&mut p, cfgs);
    // 書いた形を読めるか、状態を当てられるか
    let pj = checked(&p)?;
    for st in pj.state_names() {
        pj.with_state(st)?;
    }
    Ok(p)
}

/// 系 s の絞りの、まるごと取り込む zmx ブロックの面の番号（面 1 から、座標ブレークを除いて数える）
fn stop_face(s: &System) -> Option<usize> {
    let j = s.surfaces.iter().position(|d| d.stop)?;
    let cb = |d: &&Surface| d.typ() == lensbench_core::surface::SurfType::CoordBrk;
    Some(s.surfaces[1..j].iter().filter(|d| !cb(d)).count())
}

/// 系 s の設定と zmx ブロック 1 つのプロジェクト（マルチコンフィグの表は見ない）
pub(crate) fn settings(s: &System, path: &str) -> lensbench_core::Result<Value> {
    let ap = match s.aperture.0 {
        ApertureKind::Epd => "epd",
        ApertureKind::FNum => "fnum",
        ApertureKind::Na => "na",
        ApertureKind::Float => "float",
        ApertureKind::Pwfn => "pwfn",
        ApertureKind::Cone => "cone",
    };
    let ft = match s.field_type {
        FieldType::Angle => "angle",
        FieldType::ObjH => "object_height",
        FieldType::ParH => "paraxial_image_height",
        FieldType::RealH => "real_image_height",
        FieldType::Solve(_) => "solve",
    };
    let mut fields = json!({
        "type": ft,
        "points": s.fields.iter().map(|f| [f.x, f.y]).collect::<Vec<_>>(),
    });
    // 全部 1 の重みは書かない（系の設定の欄が書き戻す形と同じ）
    if s.fields.iter().any(|f| f.w != 1.0) {
        fields["weights"] = json!(s.fields.iter().map(|f| f.w).collect::<Vec<_>>());
    }
    // 条件の面は取り込みのブロックの面（物体面・像面は object・image）
    if let FieldType::Solve(c) = s.field_type {
        let at = |j: usize| surf_at(s, j);
        fields["solve"] = match c {
            FieldCond::Position { surf } => json!({ "cond": "position", "surface": at(surf) }),
            FieldCond::DirSum { s1, s2 } => {
                json!({ "cond": "dir_sum", "s1": at(s1), "s2": at(s2) })
            }
            FieldCond::DirDiff { s1, s2 } => {
                json!({ "cond": "dir_diff", "s1": at(s1), "s2": at(s2) })
            }
        };
    }
    if s.field_norm == FieldNorm::Rect {
        fields["norm"] = json!("rect");
    }
    let vig: Vec<[f64; 5]> = s
        .fields
        .iter()
        .map(|f| [f.vdx, f.vdy, f.vcx, f.vcy, f.van])
        .collect();
    if vig.iter().flatten().any(|&x| x != 0.0) {
        fields["vignetting"] = json!(vig);
    }
    let mut p = json!({
        "name": s.name,
        "wavelengths": s.wavelengths.iter().zip(&s.weights)
            .map(|(um, w)| json!({ "um": um, "weight": w }))
            .collect::<Vec<_>>(),
        "primary": s.primary + 1,
        "aperture": { "type": ap, "value": s.aperture.1 },
        "fields": fields,
        "aiming": match s.aiming {
            Aiming::Off => "off",
            Aiming::Paraxial => "paraxial",
            Aiming::Real => "real",
        },
        "blocks": [{ "type": "import", "source": { "file": { "path": path } } }],
    });
    if let Some(i) = stop_face(s) {
        p["blocks"][0]["stop"] = json!(i);
    }
    let t0 = s.surfaces.first().map_or(f64::INFINITY, |o| o.t);
    if t0.is_finite() {
        p["object_distance"] = json!(t0);
    }
    if s.telecentric {
        p["telecentric"] = json!(true);
    }
    if s.afocal {
        p["afocal"] = json!(true);
        if s.afocal_unit != AfocalUnit::default() {
            p["afocal_unit"] = json!(s.afocal_unit);
        }
    }
    if !s.floating_clip {
        p["floating_clip"] = json!(false);
    }
    if !s.mech_clip {
        p["mech_clip"] = json!(false);
    }
    if s.apodization != lensbench_core::pupil::Apodization::Uniform {
        p["apodization"] = serde_json::to_value(s.apodization).map_err(|e| e.to_string())?;
    }
    if s.ropd != 2 {
        p["ropd"] = json!(s.ropd);
    }
    if !s.glass_template.is_default() {
        p["glass_template"] = serde_json::to_value(s.glass_template).map_err(|e| e.to_string())?;
    }
    if !s.input_pol.is_default() {
        p["input_pol"] = serde_json::to_value(s.input_pol).map_err(|e| e.to_string())?;
    }
    if !s.aim_pupil.is_default() {
        p["aim_pupil"] = serde_json::to_value(s.aim_pupil).map_err(|e| e.to_string())?;
    }
    // GLRS はブロックの面で書く（前に要素を足しても同じ面を指す）。物体面・像面は object・image
    let image = s.surfaces.len().saturating_sub(1);
    if s.glrs != 1 {
        p["glrs"] = surf_at(s, s.glrs);
    }
    // 取り込みのブロックの面を指したら、ブロックに id を付ける
    let solve_at = p["fields"]["solve"]
        .as_object()
        .is_some_and(|o| o.values().any(|x| x.get("block").is_some()));
    if p["glrs"].get("block").is_some() || solve_at {
        p["blocks"][0]["id"] = json!(ZMX_ID);
    }
    // .zmx の環境をそのまま（屈折率の補正の既定は .zmx と違う）
    let env = crate::Environment {
        temperature_c: s.temperature,
        pressure_atm: s.pressure,
        adjust_index: s.adjust_index,
    };
    if !env.is_default() {
        p["environment"] = json!(env);
    }
    // 物体面の形・開口・物体空間の媒質（平面で開口なし・空気なら書かない。厚さは object_distance、コメントは zmx
    // ブロックが持ち越す）
    if let Some(obj) = s.surfaces.first() {
        let mut r = crate::sysfile_v2::write::surface_row(obj, false)?;
        r.semi = None;
        r.stop = false;
        r.object = false;
        r.t = 0.0;
        r.comment.clear();
        if r != crate::sysfile_v2::Row::default() {
            p["object"] = serde_json::to_value(&r).map_err(|e| e.to_string())?;
        }
    }
    // 像面の形・傾き（平面で傾きなしなら書かない。半直径は描画にだけ使うので書かない。像面の後ろは無いので厚さも書かない）
    if let Some(img) = s.surfaces.last().filter(|_| image > 0) {
        let mut r = crate::sysfile_v2::write::surface_row(img, false)?;
        r.semi = None;
        r.stop = false;
        r.t = 0.0;
        // 浮動開口の半径は面の半直径に付いてくるので、半直径を書かない像面では値を書く
        if let (
            Some(crate::sysfile_v2::Aperture::Floating { semi: v @ None }),
            lensbench_core::surface::Aperture::Floating { semi },
        ) = (r.aperture.as_mut(), img.ap)
        {
            *v = Some(semi);
        }
        if r != crate::sysfile_v2::Row::default() {
            p["image"] = serde_json::to_value(&r).map_err(|e| e.to_string())?;
        }
    }
    Ok(p)
}

/// 2 つの系が同じか。名前・読込の注意・ガラスの表（屈折率は面ごとに比べる）・玉の表と、物体面・像面の半直径
/// （描画にだけ使う）は見ない。自動の半直径は光線から求めた値なので 1e-9 mm まで。違えば最初のいくつかの違い。
///
/// a は元の系、b はそれを書き直した系: 傾けた範囲の戻りの関係（[`lensbench_core::place_return`]）は、展開が足したもの（a に
/// 無く b にある）は値だけを比べ、a にあれば b にも要る
pub fn same_system(a: &System, b: &System) -> lensbench_core::Result<()> {
    let va = comparable(a)?;
    let vb = if a.place_returns.is_empty() {
        comparable(&b.without_place_returns()?)?
    } else {
        comparable(b)?
    };
    let mut out = Vec::new();
    diff(&va, &vb, &mut String::new(), &mut out);
    if out.is_empty() {
        Ok(())
    } else {
        out.truncate(5);
        Err(lensbench_core::Error::Invalid(out.join("; ")))
    }
}

fn comparable(s: &System) -> lensbench_core::Result<Value> {
    let mut v = sysfile::internal_value(s)?;
    let m = v.as_object_mut().ok_or("system is not an object")?;
    // パラメータ・面の別名（ブロックの id）は値を変えないので比べない
    for k in [
        "name",
        "import_notes",
        "macro_notes",
        "glasses",
        "units",
        "configs",
        "names",
        "surface_names",
    ] {
        m.remove(k);
    }
    // 傾けた範囲の戻りは、どの面が従うかだけ（値は面の並びにある）
    m.remove("place_returns");
    let list = &s.place_returns.list;
    if !list.is_empty() {
        let at: Vec<_> = list.iter().map(|r| (r.span, r.back, r.gap)).collect();
        m.insert("place_returns".into(), json!(at));
    }
    // 物体面・像面の半直径は描画にだけ使うので、そのピックアップも見ない
    let last = s.surfaces.len().saturating_sub(1);
    if let Some(Value::Array(ps)) = m.get_mut("pickups") {
        ps.retain(|q| {
            let dst = q["dst"].as_u64().map(|d| d as usize);
            !(q["what"] == "Semi" && (dst == Some(0) || dst == Some(last)))
        });
        if ps.is_empty() {
            m.remove("pickups");
        }
    }
    // 面の後の媒質の屈折率（同じ名前のガラスを別のカタログから引いたら違う。ガラスの表そのものは比べない）
    let n: Vec<&[f64]> = (0..s.surfaces.len()).map(|j| s.n(j)).collect();
    m.insert("media_n".into(), json!(n));
    // 無限遠系でなければ無限遠系の単位は使わない
    if m.get("afocal") != Some(&Value::Bool(true)) {
        m.remove("afocal_unit");
    }
    // ZPL マクロのソルブ・OPD のソルブの値は光線から繰り返して求めた値（解く順で最後の桁が変わる）なので、その面の値は 10 桁まで
    let solved_by_macro: Vec<usize> = s
        .macro_parms
        .iter()
        .map(|q| q.surf)
        .chain(s.solves.iter().filter_map(|q| {
            matches!(
                q.kind,
                lensbench_core::solves::SolveKind::MacroCurv { .. }
                    | lensbench_core::solves::SolveKind::MacroThick { .. }
                    | lensbench_core::solves::SolveKind::Opd { .. }
            )
            .then_some(q.surf)
        }))
        .collect();
    fn round10(v: &mut Value) {
        match v {
            Value::Number(n) if n.is_f64() => {
                if let Some(x) = n.as_f64().filter(|x| x.is_finite()) {
                    let r: f64 = format!("{x:.9e}").parse().unwrap_or(x);
                    // ±0 と 1e-15 ほどの差は 0
                    *v = json!(if r.abs() < 1e-12 { 0.0 } else { r });
                }
            }
            Value::Array(a) => a.iter_mut().for_each(round10),
            Value::Object(o) => o.values_mut().for_each(round10),
            _ => {}
        }
    }
    if let Some(Value::Array(sf)) = m.get_mut("surfaces") {
        for &k in &solved_by_macro {
            if let Some(x) = sf.get_mut(k) {
                round10(x);
            }
        }
        let last = sf.len().saturating_sub(1);
        for (i, x) in sf.iter_mut().enumerate() {
            let Some(o) = x.as_object_mut() else { continue };
            if i == 0 || i == last {
                o.remove("semi");
                o.remove("semi_auto");
            } else if o.get("semi_auto") == Some(&Value::Bool(true))
                && o.get("ignore") == Some(&Value::Bool(true))
            {
                // 無視する面には光線が届かず、自動の半直径は前の値のまま残る（追跡にも効かない）ので比べない
                o.remove("semi");
            } else if o.get("semi_auto") == Some(&Value::Bool(true)) {
                if let Some(r) = o.get("semi").and_then(Value::as_f64) {
                    o.insert("semi".into(), json!((r * 1e9).round() / 1e9));
                }
            }
        }
    }
    Ok(v)
}

fn diff(a: &Value, b: &Value, path: &mut String, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                let n = path.len();
                path.push('/');
                path.push_str(k);
                match (x.get(k), y.get(k)) {
                    (Some(u), Some(w)) => diff(u, w, path, out),
                    _ => out.push(format!("{path} on one side only")),
                }
                path.truncate(n);
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (u, w)) in x.iter().zip(y).enumerate() {
                let n = path.len();
                path.push_str(&format!("/{i}"));
                diff(u, w, path, out);
                path.truncate(n);
            }
        }
        _ if a != b => out.push(format!("{path}: {a} vs {b}")),
        _ => {}
    }
}

/// 書いたプロジェクトを読み直す。読めなければ null の欄（有限でない値は JSON で null になる）の場所を理由に足す
pub(crate) fn checked(p: &Value) -> lensbench_core::Result<Project> {
    fn nulls(v: &Value, at: &str, out: &mut Vec<String>) {
        match v {
            Value::Null => out.push(at.to_string()),
            Value::Array(a) => a
                .iter()
                .enumerate()
                .for_each(|(i, x)| nulls(x, &format!("{at}/{i}"), out)),
            Value::Object(o) => o
                .iter()
                .for_each(|(k, x)| nulls(x, &format!("{at}/{k}"), out)),
            _ => {}
        }
    }
    Project::from_json(&p.to_string()).map_err(|e| {
        let mut at = Vec::new();
        nulls(p, "", &mut at);
        if at.is_empty() {
            e
        } else {
            e.map_message(|e| format!("{e} (null at {})", at.join(", ")))
        }
    })
}

/// 構成のガラスを引くカタログ（.zmx の GCAT で引いたものと同じガラスになる並び）を `glass_catalogs` に書く。
/// 既定の並びでは、同じ名前のガラスを別のカタログから引くことがある
pub(crate) fn set_catalogs(p: &mut Value, cfgs: &[System]) {
    let mut names: Vec<String> = Vec::new();
    for s in cfgs {
        for n in crate::sysfile_v2::catalogs::names(s) {
            if !names.contains(&n) {
                names.push(n);
            }
        }
    }
    if !names.is_empty() && names != crate::defaults::default_catalogs() {
        p["glass_catalogs"] = json!(names);
    }
}

/// 系 s の面 j を、.zmx をまるごと取り込むブロックの面（座標ブレークは座標ブレークだけを数えた番号）か、物体面・像面で
fn surf_at(s: &System, j: usize) -> Value {
    let image = s.surfaces.len().saturating_sub(1);
    if j == 0 {
        return json!("object");
    }
    if j >= image {
        return json!("image");
    }
    let cb = |j: usize| s.surfaces[j].is_coord_break();
    let c = cb(j);
    let k = (1..j).filter(|&i| cb(i) == c).count();
    if c {
        json!({ "block": ZMX_ID, "surface": k, "coordbrk": true })
    } else {
        json!({ "block": ZMX_ID, "surface": k })
    }
}
