//! 光束の光源から系の値を作る（ボタンで合わせるもの）。どれも系は変えず、当てる文書の操作 `ops` を返す（当てるのは
//! 呼び手が `doc_edit` で。GUI の系の設定のボタンも同じ）。系の状態（光束の状態か読み込んだ状態）が変える項目を自分の
//! 値で持てば、その状態の `set_state`、無ければ `set_project`
//!
//! - `waves_from_source`: 光源のスペクトル（× 経路の終わりの検出器の量子効率）から波長と重み
//! - `aperture_from_source`: ファイバーの光源の遠視野から物体側の NA とガウスのアポダイゼーション

use super::*;
use lensbench_project::source_waves::{source_waves, MAX_WAVES};

/// 既定の波長の数
const DEFAULT_COUNT: usize = 5;

/// 光源から合わせる先: 光束と、変える項目を自分の値で持つ系の状態
struct Target {
    beam: Option<String>,
    own: Option<String>,
}

impl Target {
    /// p の `beam`（無ければ読み込んだ状態が光束ならその光束）と、keys のどれかを自分の値で持つ系の状態
    fn of(sess: &Session, p: &Value, method: &str, keys: &[&str]) -> Result<Target, RpcErr> {
        let given = match p.get("beam") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_str()
                    .ok_or_else(|| RpcErr::params("beam must be a string"))?
                    .to_string(),
            ),
        };
        let (_, spec) = sess.current()?;
        let proj = {
            let g = sess.served();
            g.as_ref().and_then(|x| x.src.project().cloned())
        }
        .ok_or_else(|| RpcErr::app(format!("{method} needs a project (with sources)")))?;
        if let Some(b) = &given {
            if proj.beam(b).is_none() {
                return Err(RpcErr::params(format!("no beam {b}")));
            }
        }
        let beam = given.or_else(|| spec.state.clone().filter(|s| proj.beam(s).is_some()));
        let state = match &beam {
            Some(b) => proj.beam(b).and_then(|x| x.state.clone()),
            None => spec.state.clone(),
        };
        let own = state.filter(|n| {
            proj.states
                .iter()
                .any(|s| &s.name == n && keys.iter().any(|k| s.system.contains_key(*k)))
        });
        Ok(Target { beam, own })
    }

    /// 項目 fields を変える操作
    fn op(&self, fields: Value) -> Value {
        match &self.own {
            Some(n) => json!({"op": "set_state", "state": n, "fields": fields}),
            None => json!({"op": "set_project", "fields": fields}),
        }
    }

    /// 光束の光源（カタログの光源は品の値に置き換えたもの）
    fn source(
        &self,
        src: &dyn lensbench_analysis::Source,
        notes: &mut Vec<String>,
    ) -> Result<lensbench_project::LightSource, RpcErr> {
        let (light, _, _) = crate::defs::beam_source(Some(src), self.beam.as_deref(), None, notes)?
            .ok_or_else(|| RpcErr::app("the project has no sources"))?;
        Ok(light)
    }
}

/// `waves_from_source` {beam, count, qe}
pub(super) fn waves_from_source(sess: &Session, p: &Value) -> Result<Value, RpcErr> {
    known_keys(p, &["beam", "count", "qe"])?;
    let count = opt_usize(p, "count")?.unwrap_or(DEFAULT_COUNT);
    if !(1..=MAX_WAVES).contains(&count) {
        return Err(RpcErr::params(format!("count {count} (1 to {MAX_WAVES})")));
    }
    let qe = match p.get("qe") {
        None | Some(Value::Null) => true,
        Some(v) => v
            .as_bool()
            .ok_or_else(|| RpcErr::params("qe must be true or false"))?,
    };
    let t = Target::of(sess, p, "waves_from_source", &["wavelengths", "primary"])?;
    let (beam, own) = (t.beam.clone(), t.own.clone());
    with_source(sess, |src| -> Result<Value, RpcErr> {
        let mut notes = Vec::new();
        let light = t.source(src, &mut notes)?;
        let spectrum = light.spectrum.as_ref().ok_or_else(|| {
            let id = &light.id;
            RpcErr::app(format!(
                "source {id} has no spectrum (give it spectrum or a catalog light source)"
            ))
        })?;
        // 経路の終わりの検出器のセンサ（無ければ光源のパワーのまま）
        let mut detector = Value::Null;
        let sensor = if qe {
            let v = lensbench_analysis::Variant {
                beam: beam.clone(),
                ..Default::default()
            };
            match src.block_map(&v)?.and_then(|m| {
                let d = m.detector?;
                let s = d.get("sensor")?.clone();
                Some((d, s, m.notes))
            }) {
                Some((d, s, n)) => {
                    notes.extend(n);
                    detector = d.get("id").cloned().unwrap_or(Value::Null);
                    let s: lensbench_project::Sensor = serde_json::from_value(s)
                        .map_err(|e| RpcErr::app(format!("detector sensor: {e}")))?;
                    s.check().map_err(RpcErr::app)?;
                    Some(s)
                }
                None => {
                    notes.push(
                        "no detector with a sensor at the end of the path: the weights are the source power"
                            .into(),
                    );
                    None
                }
            }
        } else {
            None
        };
        let r = source_waves(spectrum, sensor.as_ref(), count).map_err(RpcErr::app)?;
        notes.extend(r.notes);
        let waves = serde_json::to_value(&r.waves).map_err(|e| RpcErr::app(e.to_string()))?;
        let op = t.op(json!({"wavelengths": waves, "primary": r.primary}));
        Ok(json!({
            "state": own,
            "beam": beam,
            "source": light.id,
            "detector": detector,
            "wavelengths": waves,
            "primary": r.primary,
            "ops": [op],
            "notes": notes,
        }))
    })?
}

/// `aperture_from_source` {beam, scale}: ファイバーの光源の遠視野の 1/e² の NA（MFD で書いた光源は主波長で
/// λ/(π w₀)）の scale 倍を物体側の NA に、開口の縁の強度が exp(−2 scale²) になるガウスのアポダイゼーション
/// （G = scale²）にする。scale 1 で開口の縁が遠視野の 1/e²
pub(super) fn aperture_from_source(sess: &Session, p: &Value) -> Result<Value, RpcErr> {
    known_keys(p, &["beam", "scale"])?;
    let scale = opt_f64(p, "scale")?.unwrap_or(1.0);
    if !(scale > 0.0 && scale.is_finite()) {
        return Err(RpcErr::params(format!("scale {scale} (more than 0)")));
    }
    let t = Target::of(
        sess,
        p,
        "aperture_from_source",
        &["aperture", "apodization"],
    )?;
    with_source(sess, |src| -> Result<Value, RpcErr> {
        let mut notes = Vec::new();
        let light = t.source(src, &mut notes)?;
        let id = &light.id;
        let v = lensbench_analysis::Variant {
            beam: t.beam.clone(),
            ..Default::default()
        };
        let sys = src.load(&v, &mut notes)?;
        if sys.infinite() {
            return Err(RpcErr::app(format!(
                "source {id}: a fiber needs a finite object (the object is at infinity)"
            )));
        }
        let l = sys.wavelengths[sys.primary];
        let na = light
            .fiber_na(l)
            .ok_or_else(|| RpcErr::app(format!("source {id} is not a fiber (emission: fiber)")))?;
        if matches!(
            &light.emission,
            Some(lensbench_project::light::Emission::Fiber(f)) if f.na.is_none()
        ) {
            // MFD の遠視野の広がりは波長に比例する（系の主波長が光源の波長でなければ NA がずれる）
            notes.push(format!(
                "source {id}: the NA from the mode field diameter is at the primary wavelength {l} µm (set the wavelengths from the source first)"
            ));
        }
        let value = scale * na;
        if !(value > 0.0 && value < 1.0) {
            return Err(RpcErr::app(format!(
                "source {id}: the aperture NA {value} is not between 0 and 1"
            )));
        }
        // 値は有効 6 桁
        let value = format!("{value:.6e}").parse::<f64>().unwrap_or(value);
        let g = scale * scale;
        let fields = json!({
            "aperture": {"type": "na", "value": value},
            "apodization": {"gaussian": g},
        });
        Ok(json!({
            "state": t.own,
            "beam": t.beam,
            "source": light.id,
            "fiber_na": na,
            "na": value,
            "gaussian": g,
            "ops": [t.op(fields)],
            "notes": notes,
        }))
    })?
}

/// `fit_camera` {beam, mount, cover_glass}: 経路の終わりのカメラ（センサがカタログのカメラの参照）の品の値で系を合わせる。
/// `cover_glass`（既定 true）: 品のカバーガラスを平らな玉としてカメラのすぐ前に足す（id は `<カメラの id>_cover`、後ろの空気 0）。
/// `mount`（ブロックの id）: その最後の面をレンズのマウントの面とみて、そこから像面（センサ）までの軸上の長さが品の
/// フランジバックになるよう、マウントのすぐ後の空気を変える（カバーガラスはその中）。`mount` が無ければセンサの位置を
/// 変えないよう、カメラの前の空気をカバーガラスの厚さだけ縮める。カメラとマウントは最上位の並びのブロックだけ。
/// 操作は最上位の並びの `replace_blocks`（id の無いカメラの前にも足せるように。消すブロックは無い）
pub(super) fn fit_camera(sess: &Session, p: &Value) -> Result<Value, RpcErr> {
    known_keys(p, &["beam", "mount", "cover_glass"])?;
    let mount = match p.get("mount") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_str()
                .ok_or_else(|| RpcErr::params("mount must be a block id"))?
                .to_string(),
        ),
    };
    let want_cover = match p.get("cover_glass") {
        None | Some(Value::Null) => true,
        Some(v) => v
            .as_bool()
            .ok_or_else(|| RpcErr::params("cover_glass must be true or false"))?,
    };
    if !want_cover && mount.is_none() {
        return Err(RpcErr::params(
            "nothing to fit (give mount for the flange back, or cover_glass)",
        ));
    }
    let t = Target::of(sess, p, "fit_camera", &[])?;
    let (_, spec) = sess.current()?;
    let proj = {
        let g = sess.served();
        g.as_ref().and_then(|x| x.src.project().cloned())
    }
    .ok_or_else(|| RpcErr::app("fit_camera needs a project"))?;
    let blocks: Vec<Value> = proj
        .blocks
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<_, _>>()
        .map_err(|e| RpcErr::app(e.to_string()))?;
    let id_of = |b: &Value| b.get("id").and_then(Value::as_str).map(str::to_string);
    // 長さは状態を当てない基本の系で測る（書き換えるのも基本のブロックの並び）。経路は光束のものか読み込んだもの
    let (file, state) = {
        let g = sess.served();
        let x = g
            .as_ref()
            .ok_or_else(|| RpcErr::app("no system (load first)"))?;
        (x.src.clone(), x.spec.state.clone())
    };
    let beam = t.beam.as_ref().and_then(|b| proj.beam(b));
    let state = match beam {
        Some(b) => b.state.clone(),
        None => state.filter(|s| proj.beam(s).is_none()),
    };
    let base = LoadSpec {
        cfg: 1,
        state: None,
        path: beam
            .and_then(|b| b.path.clone())
            .or_else(|| spec.path.clone()),
        ..spec.clone()
    };
    let o = crate::load::load_source_turns(&file, &base)?;
    {
        let mut notes = Vec::new();
        // 状態がブロックに当てる値（id → 項目）
        let state_set = state
            .as_ref()
            .and_then(|n| proj.states.iter().find(|x| &x.name == n))
            .map(|x| x.set.clone())
            .unwrap_or_default();
        let mut state_ops = Vec::new();
        let mut state_owns = false;
        let det = o
            .detector
            .as_ref()
            .and_then(|d| serde_json::to_value(d).ok())
            .ok_or_else(|| RpcErr::app("no camera at the end of the path"))?;
        let det = &det;
        let k = match id_of(det) {
            Some(i) => blocks
                .iter()
                .position(|b| id_of(b).as_deref() == Some(i.as_str())),
            None => (blocks.last().map(|b| b.get("type")) == Some(det.get("type")))
                .then(|| blocks.len() - 1),
        }
        .ok_or_else(|| RpcErr::app("the camera is not in the top-level sequence of blocks"))?;
        let r = match blocks[k]
            .get("sensor")
            .and_then(lensbench_project::device_ref::sensor_ref)
        {
            Some(r) => r.map_err(RpcErr::app)?,
            None => {
                return Err(RpcErr::app(
                    "the camera's sensor is not a catalog camera (sensor: {\"catalog\": …})",
                ))
            }
        };
        let cat = lensbench_project::Registered::load(&spec.lens_catalog)?;
        let item = lensbench_project::device_ref::camera_item(&cat, &r.catalog)?;
        let part = format!("{} {}", r.catalog.vendor, r.catalog.part);
        let mut new = blocks.clone();
        // カバーガラス（id は「カメラの id」_cover、id の無いカメラは camera_cover）
        let cover_id = format!(
            "{}_cover",
            id_of(&blocks[k]).unwrap_or_else(|| "camera".into())
        );
        let mut added = 0.0;
        if want_cover {
            match &item.cover_glass {
                None => notes.push(format!("camera {part} has no cover glass")),
                Some(_) if has_id(&Value::Array(blocks.clone()), &cover_id) => {
                    notes.push(format!("the cover glass {cover_id} is already there"))
                }
                Some(c) if c.glass.is_empty() => notes.push(format!(
                    "camera {part}: the cover glass material is unknown (not added)"
                )),
                Some(c) => {
                    added = c.thickness_mm;
                    new.insert(
                        k,
                        json!({
                            "type": "lens", "id": cover_id,
                            "source": {"surfaces": [{"t": c.thickness_mm, "medium": c.glass}, {}]}
                        }),
                    );
                }
            }
        }
        // 最上位の i 番目のブロックの空気の厚さ
        let air = |i: usize, what: &str| -> Result<f64, RpcErr> {
            match blocks.get(i) {
                Some(b) if b.get("type").and_then(Value::as_str) == Some("air") => {
                    Ok(b.get("t").and_then(Value::as_f64).unwrap_or(0.0))
                }
                _ => Err(RpcErr::app(format!("no air {what}"))),
            }
        };
        let mut flange = Value::Null;
        if let Some(m) = &mount {
            let fb = item
                .flange_back_mm
                .ok_or_else(|| RpcErr::app(format!("camera {part} has no flange_back_mm")))?;
            let mi = blocks
                .iter()
                .position(|b| id_of(b).as_deref() == Some(m.as_str()))
                .filter(|&i| i < k)
                .ok_or_else(|| {
                    RpcErr::params(format!(
                        "mount {m} is not a block before the camera in the top-level sequence"
                    ))
                })?;
            // マウント（群なら群）の最後の面から像面までの軸上の長さ
            let length = |o: &lensbench_project::open::Opened| -> Result<f64, RpcErr> {
                let last = o
                    .blocks
                    .iter()
                    .filter(|b| &b.id == m)
                    .flat_map(|b| b.forward.iter().map(|r| r[1]))
                    .max()
                    .ok_or_else(|| RpcErr::app(format!("mount {m} has no surface on the path")))?;
                let n = o.system.surfaces.len();
                Ok(o.system.surfaces[last..n - 1].iter().map(|s| s.t).sum())
            };
            let now = length(&o)?;
            // 状態がマウントからカメラまでのブロックを変えるなら、マウントの後の空気の厚さだけは状態の値も合わせる
            if let Some((n, air_id, t_state)) =
                state_air(&state, &state_set, &blocks[mi..=k], &blocks[mi + 1], m)?
            {
                let ss = LoadSpec {
                    state: Some(n.clone()),
                    ..base.clone()
                };
                let os = crate::load::load_source_turns(&file, &ss)?;
                let g = t_state + fb - length(&os)? - added;
                if g < 0.0 {
                    return Err(RpcErr::app(format!(
                        "the flange back {fb} mm is shorter than the parts between mount {m} and the sensor in state {n}"
                    )));
                }
                let g = (g * 1e9).round() / 1e9;
                state_owns = true;
                if (g - t_state).abs() > 1e-9 {
                    state_ops.push(
                        json!({"op": "set_state", "state": n, "block": air_id, "fields": {"t": g}}),
                    );
                }
            }
            let gap = air(mi + 1, &format!("right after mount {m}"))? + fb - now - added;
            if gap < 0.0 {
                return Err(RpcErr::app(format!(
                    "the flange back {fb} mm is shorter than the parts between mount {m} and the sensor (air {gap:.4} mm)"
                )));
            }
            // 足し引きの丸めの誤差を残さない（1 pm に丸める）
            let gap = (gap * 1e9).round() / 1e9;
            new[mi + 1]["t"] = json!(gap);
            flange = json!({"flange_back_mm": fb, "was_mm": now, "air_mm": gap});
        } else if added > 0.0 {
            let gap = air(k.wrapping_sub(1), "right before the camera")?;
            if gap < added {
                return Err(RpcErr::app(format!(
                    "the air before the camera ({gap} mm) is thinner than the cover glass ({added} mm)"
                )));
            }
            new[k - 1]["t"] = json!(gap - added);
            if let Some((n, air_id, t_state)) = state_air(
                &state,
                &state_set,
                &blocks[k - 1..=k],
                &blocks[k - 1],
                "the last air",
            )? {
                if t_state < added {
                    return Err(RpcErr::app(format!(
                        "the air before the camera in state {n} ({t_state} mm) is thinner than the cover glass ({added} mm)"
                    )));
                }
                state_owns = true;
                state_ops.push(json!({"op": "set_state", "state": n, "block": air_id, "fields": {"t": t_state - added}}));
            }
        }
        if let Some(n) = state.as_ref().filter(|_| !state_owns) {
            notes.push(format!(
                "fitted on the base values (state {n} does not change the blocks between the mount and the camera)"
            ));
        }
        let mut ops = if new == blocks {
            Vec::new()
        } else {
            vec![json!({"op": "replace_blocks", "blocks": new})]
        };
        ops.extend(state_ops);
        Ok(json!({
            "beam": t.beam,
            "camera": id_of(&blocks[k]),
            "part": part,
            "cover_glass": if added > 0.0 { json!(cover_id) } else { Value::Null },
            "flange": flange,
            "ops": ops,
            "notes": notes,
        }))
    }
}

/// JSON の値 v の中（入れ子も）に id のブロックがあるか
fn has_id(v: &Value, id: &str) -> bool {
    match v {
        Value::Object(m) => {
            m.get("id").and_then(Value::as_str) == Some(id) || m.values().any(|x| has_id(x, id))
        }
        Value::Array(a) => a.iter().any(|x| has_id(x, id)),
        _ => false,
    }
}

/// 系の状態 state が、並び range（マウントかカメラの前の空気からカメラまで）のブロックに値を当てるとき: 当てるのが
/// 空気 air の厚さだけなら (状態, 空気の id, 状態の厚さ)、ほかの値も当てるなら誤り（基本の値で合わせても状態の系の
/// 長さは合わない）。当てなければ None
fn state_air(
    state: &Option<String>,
    set: &std::collections::BTreeMap<String, Map<String, Value>>,
    range: &[Value],
    air: &Value,
    at: &str,
) -> Result<Option<(String, String, f64)>, RpcErr> {
    let Some(n) = state else {
        return Ok(None);
    };
    let mut ids = Vec::new();
    for b in range {
        collect_ids(b, &mut ids);
    }
    let touched: Vec<&String> = ids.iter().filter(|i| set.contains_key(*i)).collect();
    if touched.is_empty() {
        return Ok(None);
    }
    let air_id = air.get("id").and_then(Value::as_str);
    match (touched.as_slice(), air_id) {
        ([one], Some(a)) if one.as_str() == a && set[a].keys().all(|k| k == "t") => {
            let t = set[a]
                .get("t")
                .and_then(Value::as_f64)
                .ok_or_else(|| RpcErr::app(format!("state {n}: block {a}: t is not a number")))?;
            Ok(Some((n.clone(), a.to_string(), t)))
        }
        _ => {
            let list: Vec<&str> = touched.iter().map(|s| s.as_str()).collect();
            Err(RpcErr::app(format!(
                "state {n} changes {} between {at} and the camera: fit with another state loaded, or set the air in the state by hand",
                list.join(", ")
            )))
        }
    }
}

/// ブロックの JSON（入れ子も）の id
fn collect_ids(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            if let Some(i) = m.get("id").and_then(Value::as_str) {
                out.push(i.to_string());
            }
            m.values().for_each(|x| collect_ids(x, out));
        }
        Value::Array(a) => a.iter().for_each(|x| collect_ids(x, out)),
        _ => {}
    }
}
