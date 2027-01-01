//! 光束の光源から系の値を作る（ボタンで合わせるもの）。どれも系は変えず、当てる文書の操作 `ops` を返す（当てるのは
//! 呼び手が `doc_edit` で。GUI の系の設定のボタンも同じ）。系の状態（光束の状態か読み込んだ状態）が変える項目を自分の
//! 値で持てば、その状態の `set_state`、無ければ `set_project`
//!
//! - `waves_from_source`: 光源のスペクトル（× 経路の終わりの検出器の量子効率）から波長と重み
//! - `aperture_from_source`: ファイバーの光源の遠視野から物体側の NA とガウスのアポダイゼーション
//!
//! どれも読み込んだファイルの系の読み方 [`FileSource`]（serve は読み込んだ後の変更も当てたもの、CLI・Python は
//! ファイルそのもの）から計算する。合わせた値が今も合っているかの判定（[`fit_notes`]）も同じ計算で、serve の
//! `fit_check`（GUI の系の設定の注意）と解析の結果の `warnings`（CLI・Python・serve）が使う

use super::*;
use crate::defs::source_waves::DEFAULT_COUNT;
use crate::source::FileSource;
use lensbench_project::source_waves::MAX_WAVES;

/// 光源から合わせる先: 光束と、変える項目を自分の値で持つ系の状態
struct Target {
    beam: Option<String>,
    own: Option<String>,
}

impl Target {
    /// p の `beam`（無ければ読み込んだ状態が光束ならその光束）と、keys のどれかを自分の値で持つ系の状態
    fn of(fs: &FileSource, p: &Value, method: &str, keys: &[&str]) -> Result<Target, RpcErr> {
        let given = match p.get("beam") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_str()
                    .ok_or_else(|| RpcErr::params("beam must be a string"))?
                    .to_string(),
            ),
        };
        let spec = fs.c;
        let file = fs.file()?;
        let proj = file
            .project()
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
pub(super) fn waves_from_source(fs: &FileSource, p: &Value) -> Result<Value, RpcErr> {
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
    let t = Target::of(fs, p, "waves_from_source", &["wavelengths", "primary"])?;
    let (beam, own) = (t.beam.clone(), t.own.clone());
    let mark = mark_op(
        fs,
        lensbench_project::FitMark::Waves {
            beam: beam.clone(),
            count,
            qe,
        },
    )?;
    let src: &dyn lensbench_analysis::Source = fs;
    let a = crate::defs::SourceWavesParams {
        beam: beam.clone(),
        count,
        qe,
        channel: None,
    };
    let r = crate::defs::source_waves::compute(src, &a)?;
    let waves = serde_json::to_value(&r.wavelengths).map_err(|e| RpcErr::app(e.to_string()))?;
    let op = t.op(json!({"wavelengths": waves, "primary": r.primary}));
    Ok(json!({
        "state": own,
        "beam": beam,
        "source": r.source,
        "detector": r.detector,
        "wavelengths": waves,
        "primary": r.primary,
        "ops": [op, mark],
        "notes": r.notes,
    }))
}

/// `aperture_from_source` {beam, scale}: ファイバーの光源の遠視野の 1/e² の NA（MFD で書いた光源は主波長で
/// λ/(π w₀)）の scale 倍を物体側の NA に、開口の縁の強度が exp(−2 scale²) になるガウスのアポダイゼーション
/// （G = scale²）にする。scale 1 で開口の縁が遠視野の 1/e²
pub(super) fn aperture_from_source(fs: &FileSource, p: &Value) -> Result<Value, RpcErr> {
    known_keys(p, &["beam", "scale"])?;
    let scale = opt_f64(p, "scale")?.unwrap_or(1.0);
    if !(scale > 0.0 && scale.is_finite()) {
        return Err(RpcErr::params(format!("scale {scale} (more than 0)")));
    }
    let t = Target::of(fs, p, "aperture_from_source", &["aperture", "apodization"])?;
    let mark = mark_op(
        fs,
        lensbench_project::FitMark::Aperture {
            beam: t.beam.clone(),
            scale,
        },
    )?;
    let src: &dyn lensbench_analysis::Source = fs;
    {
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
            "ops": [t.op(fields), mark],
            "notes": notes,
        }))
    }
}

/// `fit_camera` {beam, mount, window}: 経路の終わりのカメラ（センサがカタログのカメラの参照）の品の値で系を合わせる。
/// `window`（既定 true）: 品のセンサの前の板（カバーガラス・IRCF など）を、品の膜（無ければ損失の無い理想膜
/// [`LOSSLESS`]）を付けた平らな玉としてカメラの前に品の順・間隔で足す（id は `<カメラの id>_<種類>`、同じ種類の 2 枚目からは番号を付ける。最後の板の後ろの空気はセンサまでの空気）。
/// `mount`（ブロックの id）: その最後の面をレンズのマウントの面とみて、そこから像面（センサ）までの空気換算の長さ
/// Σ t/n（主波長）が品のフランジバック（品に無ければマウントの規格の値）になるよう、マウントのすぐ後の空気を変える。
/// 板があるとセンサの面までの機械の長さはその分 Σ t(1 − 1/n) だけ長い。`mount` が無ければセンサの位置を変えないよう、
/// カメラの前の空気を足した板の分だけ縮める。カメラとマウントは最上位の並びのブロックだけ。
/// 操作は、外れる板の `remove_block`（状態の値など、板を指す所も外れる）と、最上位の並びの `replace_blocks`（id の無い
/// カメラの前にも足せるように）
pub(super) fn fit_camera(fs: &FileSource, p: &Value) -> Result<Value, RpcErr> {
    Ok(fit_camera_noted(fs, p)?.0)
}

/// [`fit_camera`] の答えと、`notes` のうち合わせた系の解析の結果にも出す注意（足した板の厚さが推定・板が分からない）
fn fit_camera_noted(fs: &FileSource, p: &Value) -> Result<(Value, Vec<String>), RpcErr> {
    known_keys(p, &["beam", "mount", "window"])?;
    let mount = match p.get("mount") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_str()
                .ok_or_else(|| RpcErr::params("mount must be a block id"))?
                .to_string(),
        ),
    };
    let want_window = match p.get("window") {
        None | Some(Value::Null) => true,
        Some(v) => v
            .as_bool()
            .ok_or_else(|| RpcErr::params("window must be true or false"))?,
    };
    let t = Target::of(fs, p, "fit_camera", &[])?;
    let spec = fs.c;
    let file = fs.file()?;
    let proj = file
        .project()
        .ok_or_else(|| RpcErr::app("fit_camera needs a project"))?;
    // カメラのある並び（今の経路の光が終わる所: 最上位の並びか、BS の口の先）
    let mut shown = match t.beam.as_ref().or(spec.state.as_ref()) {
        Some(n) => proj.with_state(n)?,
        None => proj.clone(),
    };
    if t.beam
        .as_ref()
        .and_then(|b| proj.beam(b)?.path.as_ref())
        .is_none()
    {
        shown.path = spec.path.clone().or(shown.path);
    }
    let end = lensbench_project::rows::exit(&shown);
    let blocks: Vec<Value> = proj
        .exit_list(&end)
        .ok_or_else(|| RpcErr::app("no camera at the end of the path"))?
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<_, _>>()
        .map_err(|e| RpcErr::app(e.to_string()))?;
    // その並びを v に替えたプロジェクト
    let with_list = |v: &[Value]| -> Result<lensbench_project::Project, RpcErr> {
        let mut q = proj.clone();
        let list = q
            .exit_list_mut(&end)
            .ok_or_else(|| RpcErr::app("no camera at the end of the path"))?;
        *list = serde_json::from_value(Value::Array(v.to_vec()))
            .map_err(|e| RpcErr::app(e.to_string()))?;
        Ok(q)
    };
    let id_of = |b: &Value| b.get("id").and_then(Value::as_str).map(str::to_string);
    // 長さは状態を当てない基本の系で測る（書き換えるのも基本のブロックの並び）。経路は光束のものか読み込んだもの
    let state = spec.state.clone();
    let beam = t.beam.as_ref().and_then(|b| proj.beam(b));
    let state = match beam {
        Some(b) => b.state.clone(),
        None => state.filter(|s| proj.beam(s).is_none()),
    };
    let base = LoadSpec {
        cfg: 1,
        state: None,
        path: shown.path.clone(),
        ..spec.clone()
    };
    let o = crate::load::load_source_turns(&file, &base)?;
    let mut notes = Vec::new();
    let mut keep = Vec::new();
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
    .ok_or_else(|| RpcErr::app("the camera is not the last block of the list the light ends in"))?;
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
    // センサの前の板（id は「カメラの id」_種類、id の無いカメラは camera_種類）。品の順にカメラの前へ
    let cam_id = id_of(&blocks[k]).unwrap_or_else(|| lensbench_project::fit_mark::CAMERA.into());
    let mut added = 0.0;
    let mut added_ids = Vec::new();
    // 前に足した板（カメラのすぐ前に続く、id が「カメラの id」_種類 の玉と、その後ろの空気「カメラの id」_種類_air）は、
    // 合わせ直すとき今の品の板に置き換え（品を替えたら板も替わる）、板を足さない（window が false）なら外す。j0..j1 が前の板、removed は系に入っていた長さ
    // （玉の最後の面の厚さは系に入らないので数えない）
    let is_plate = |b: &Value| {
        let ty = b.get("type").and_then(Value::as_str);
        id_of(b).is_some_and(|i| {
            let want = lensbench_project::fit_mark::plate_type(&cam_id, &i);
            want.is_some() && ty == want
        })
    };
    // 名前の無い空気は、板の間と板の後ろにあってもよい（GUI は、開くときに要素の間へ厚さ 0 の空気を入れる）。
    // カメラとの間の空気 j1..k は残す
    let unnamed_air = |b: &Value| b["type"] == "air" && id_of(b).is_none();
    let (mut j0, mut j1) = (k, k);
    let mut at = k;
    while at > 0 {
        at -= 1;
        if is_plate(&blocks[at]) {
            if j0 == k {
                j1 = at + 1;
            }
            j0 = at;
        } else if !unnamed_air(&blocks[at]) {
            break;
        }
    }
    if !want_window && mount.is_none() && j0 == k {
        return Err(RpcErr::params(
            "nothing to fit (give mount for the flange back, or window)",
        ));
    }
    let removed: f64 = blocks[j0..j1].iter().map(plate_length).sum();
    new.drain(j0..j1);
    if want_window {
        // 前の板を外した文書（足す板の名前が、並びの外のブロックとも重ならないか見る）
        let rest = serde_json::to_value(with_list(&new)?.blocks)
            .map_err(|e| RpcErr::app(e.to_string()))?;
        match &item.window {
            None => keep.push(format!(
                "camera {part}: it is unknown whether there are plates in front of the sensor (none are added)"
            )),
            Some(w) if w.is_empty() => {
                notes.push(format!("camera {part} has no window plates"));
            }
            Some(_) => {}
        }
        let mut seen = std::collections::BTreeMap::new();
        let mut at = j0;
        for w in item.window.iter().flatten() {
            let kind = w.kind.name();
            let nth = seen.entry(kind).or_insert(0);
            *nth += 1;
            let id = match *nth {
                1 => format!("{cam_id}_{kind}"),
                n => format!("{cam_id}_{kind}{n}"),
            };
            for id in [id.clone(), format!("{id}_air")] {
                if has_id(&rest, &id) {
                    return Err(RpcErr::app(format!(
                        "the block id {id} for the {kind} plate is used elsewhere"
                    )));
                }
            }
            if w.glass.is_empty() {
                keep.push(format!(
                    "camera {part}: the {kind} plate's material is unknown (not added)"
                ));
                continue;
            }
            keep.extend(w.note().map(|n| format!("camera {part}: {n}")));
            if w.removable {
                notes.push(format!(
                    "camera {part}: the {kind} plate {id} is removable (delete the block if it is taken off)"
                ));
            }
            // 膜: 品に書いてあればそれ（ゴーストに板の反射が出る。損失は系でも数える）、無ければ損失の無い理想膜
            let front = if w.coating.is_empty() {
                LOSSLESS
            } else {
                w.coating.as_str()
            };
            let back = match (w.coating_back.is_empty(), w.coating.is_empty()) {
                (false, _) => w.coating_back.as_str(),
                (true, false) => w.coating.as_str(),
                (true, true) => LOSSLESS,
            };
            if front != LOSSLESS || back != LOSSLESS {
                notes.push(format!(
                    "camera {part}: the {kind} plate {id} has its coatings ({front}, {back}): its reflections and losses are counted in the system too (check that the QE or the transmission does not count them again)"
                ));
            }
            added += w.thickness_mm + w.air_after_mm;
            new.insert(
                at,
                json!({
                    "type": "lens", "id": id,
                    "source": {"surfaces": [
                        {"t": w.thickness_mm, "medium": w.glass, "coating": front},
                        {"coating": back}
                    ]}
                }),
            );
            at += 1;
            // 板の後ろの空気は空気のブロックで（玉の最後の面の厚さは系に入らない）
            if w.air_after_mm != 0.0 {
                new.insert(
                    at,
                    json!({"type": "air", "id": format!("{id}_air"), "t": w.air_after_mm}),
                );
                at += 1;
            }
            added_ids.push(id);
        }
    }
    // 足したブロックを文書の書き方にそろえる（同じ板に置き換えたときに、変わっていないと分かるように）
    let new: Vec<Value> = {
        let typed: Vec<lensbench_project::Block> =
            serde_json::from_value(Value::Array(new)).map_err(|e| RpcErr::app(e.to_string()))?;
        typed
            .iter()
            .map(serde_json::to_value)
            .collect::<Result<_, _>>()
            .map_err(|e| RpcErr::app(e.to_string()))?
    };
    // 違いが名前の無い厚さ 0 の空気だけなら、変わっていない
    let solid = |v: &[Value]| -> Vec<Value> {
        let zero = |b: &Value| unnamed_air(b) && b["t"].as_f64().unwrap_or(0.0) == 0.0;
        v.iter().filter(|b| !zero(b)).cloned().collect()
    };
    let mut new = if solid(&new) == solid(&blocks) {
        blocks.clone()
    } else {
        new
    };
    // 外れる板（と、その後ろの空気）。ほかの所からの参照（状態の値など）も一緒に外す（remove_block）
    let gone: Vec<String> = {
        let left: Vec<String> = new.iter().filter_map(id_of).collect();
        let ids = blocks[j0..j1].iter().filter_map(id_of);
        ids.filter(|i| !left.contains(i)).collect()
    };
    let removes: Vec<Value> = (gone.iter())
        .map(|i| json!({"op": "remove_block", "block": i}))
        .collect();
    // 外れる板の値を変えている状態と、その状態での板の長さの、基本との差（状態の値で前の空気を縮めていた分）
    let mut state_removed = std::collections::BTreeMap::new();
    for s in &proj.states {
        let ids: Vec<&str> = (gone.iter().map(String::as_str))
            .filter(|i| s.set.contains_key(*i))
            .collect();
        if ids.is_empty() {
            continue;
        }
        notes.push(format!(
            "state {}: its values for {} are removed with the plates",
            s.name,
            ids.join(", ")
        ));
        let q = proj.with_state(&s.name)?;
        let list = q.exit_list(&end).map(Vec::as_slice).unwrap_or_default();
        let mut d = 0.0;
        for i in ids {
            let len = |v: Option<Value>| v.as_ref().map_or(0.0, plate_length);
            let own = list.iter().find(|b| b.id() == i);
            let own = own.and_then(|b| serde_json::to_value(b).ok());
            let base = blocks.iter().find(|b| id_of(b).as_deref() == Some(i));
            d += len(own) - len(base.cloned());
        }
        if d.abs() > 1e-9 {
            state_removed.insert(s.name.clone(), d);
        }
    }
    // 板を足し引きした並び v のプロジェクト（外れる板への参照も外す）
    let fitted_with = |v: &[Value]| -> Result<lensbench_project::Project, RpcErr> {
        let ops: Vec<lensbench_project::doc_ops::DocOp> =
            serde_json::from_value(Value::Array(removes.clone()))
                .map_err(|e| RpcErr::app(e.to_string()))?;
        let mut q = lensbench_project::doc_ops::apply(proj, &ops).map_err(RpcErr::app)?;
        q.blocks = with_list(v)?.blocks;
        Ok(q)
    };
    // 最上位の i 番目のブロックの空気の厚さ
    let air = |i: usize, what: &str| -> Result<f64, RpcErr> {
        match blocks.get(i) {
            Some(b) if b.get("type").and_then(Value::as_str) == Some("air") => {
                Ok(b.get("t").and_then(Value::as_f64).unwrap_or(0.0))
            }
            _ => Err(RpcErr::app(format!("no air {what}"))),
        }
    };
    // 並び v のうち、外れる板でないブロック（外れる板に状態が当てる値は、合わせた後の長さを変えない）
    let stay = |v: &[Value]| -> Vec<Value> {
        let off = |b: &&Value| id_of(b).is_none_or(|i| !gone.contains(&i));
        v.iter().filter(off).cloned().collect()
    };
    let mut flange = Value::Null;
    if let Some(m) = &mount {
        let (fb, standard) = item.flange_back().ok_or_else(|| {
            RpcErr::app(format!(
                "camera {part} has no flange_back_mm (and its mount has no standard flange back)"
            ))
        })?;
        if standard {
            notes.push(format!(
                "camera {part}: the flange back {fb} mm is the standard value of the {} mount",
                item.mount
            ));
        }
        let mi = blocks
            .iter()
            .position(|b| id_of(b).as_deref() == Some(m.as_str()))
            .filter(|&i| i < j0)
            .ok_or_else(|| {
                RpcErr::params(format!(
                    "mount {m} is not a block before the camera in the same list (the top level or a BS port)"
                ))
            })?;
        // 板を足した系（足していなければ今の系）で、マウント（群なら群）の最後の面から像面までの軸上の長さ:
        // (機械の長さ Σ t、空気換算の長さ Σ t/n、マウントの後の媒質の屈折率)。屈折率は主波長
        let with = if new == blocks {
            None
        } else {
            let q = fitted_with(&new)?;
            Some(
                file.with_project(q)
                    .ok_or_else(|| RpcErr::app("fit_camera needs a project"))?,
            )
        };
        let src = with.as_ref().unwrap_or(&file);
        let length = |o: &lensbench_project::open::Opened| -> Result<[f64; 3], RpcErr> {
            let last = o
                .blocks
                .iter()
                .filter(|b| &b.id == m)
                .flat_map(|b| b.forward.iter().map(|r| r[1]))
                .max()
                .ok_or_else(|| RpcErr::app(format!("mount {m} has no surface on the path")))?;
            let s = &o.system;
            let w = s.primary;
            let [mech, reduced] = axial_length(s, last)?;
            Ok([mech, reduced, s.n(last)[w]])
        };
        let before = length(&o)?;
        let [mech, reduced, n_air] = if with.is_some() {
            length(&crate::load::load_source_turns(src, &base)?)?
        } else {
            before
        };
        // 状態が変えると長さが変わるブロック: マウントの後からカメラまでと、マウント（群）の最後の面より後ろの空気と、
        // 群の終わりの入れ子の群自身（面を足さない空気と群の shift の戻りは前の面の厚さに入るので、像面までの長さに入る）。
        // 群の中のほかの要素の値は、群の最後の面から像面までの長さに依らないので見ない
        let inner: Vec<Value> = {
            // マウントのブロック自身に当てる値（shift・on・off など）も長さを変えるので、id を見る
            let mut v = vec![json!({"id": m})];
            let _ = trailing_air(&blocks[mi], &mut v);
            v.extend_from_slice(&stay(&blocks[mi + 1..=k]));
            v
        };
        // 状態がマウントからカメラまでのブロックを変えるなら、マウントの後の空気の厚さだけは状態の値も合わせる
        if let Some((n, air_id, t_state)) =
            state_air(&state, &state_set, &inner, &blocks[mi + 1], m)?
        {
            let ss = LoadSpec {
                state: Some(n.clone()),
                ..base.clone()
            };
            let [_, r_s, n_s] = length(&crate::load::load_source_turns(src, &ss)?)?;
            let g = t_state + (fb - r_s) * n_s;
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
        let a = air(mi + 1, &format!("right after mount {m}"))?;
        other_state_notes(proj, &state, &blocks[mi + 1], &mut notes);
        let gap = a + (fb - reduced) * n_air;
        if gap < 0.0 {
            return Err(RpcErr::app(format!(
                "the flange back {fb} mm is shorter than the parts between mount {m} and the sensor (air {gap:.4} mm)"
            )));
        }
        // 足し引きの丸めの誤差を残さない（1 pm に丸める）
        let gap = (gap * 1e9).round() / 1e9;
        new[mi + 1]["t"] = json!(gap);
        // センサの面までの機械の長さ（合わせた後）と、空気換算との差（板の分 Σ t(1 − 1/n)）
        let mech_after = mech + gap - a;
        flange = json!({
            "flange_back_mm": fb,
            "standard": standard,
            "was_mm": before[1],
            "air_mm": gap,
            "mechanical_mm": (mech_after * 1e9).round() / 1e9,
            "plates_shift_mm": ((mech_after - fb) * 1e9).round() / 1e9,
        });
    } else if (added - removed).abs() > 1e-12 {
        // 板の長さが変わった分だけ、板の前の空気を変えてセンサの位置を保つ
        let added = added - removed;
        let gap = air(j0.wrapping_sub(1), "right before the camera")?;
        if gap < added {
            return Err(RpcErr::app(format!(
                "the air before the camera ({gap} mm) is thinner than the window plates ({added} mm)"
            )));
        }
        new[j0 - 1]["t"] = json!(((gap - added) * 1e9).round() / 1e9);
        other_state_notes(proj, &state, &blocks[j0 - 1], &mut notes);
        if let Some((n, air_id, t_state)) = state_air(
            &state,
            &state_set,
            &stay(&blocks[j0 - 1..=k]),
            &blocks[j0 - 1],
            "the last air",
        )? {
            // 状態が板の長さを変えていたなら、その長さの分で合わせる
            let added = added - state_removed.remove(&n).unwrap_or(0.0);
            if t_state < added {
                return Err(RpcErr::app(format!(
                    "the air before the camera in state {n} ({t_state} mm) is thinner than the window plates ({added} mm)"
                )));
            }
            state_owns = true;
            state_ops.push(json!({"op": "set_state", "state": n, "block": air_id, "fields": {"t": ((t_state - added) * 1e9).round() / 1e9}}));
        }
    }
    if mount.is_none() {
        for (n, d) in &state_removed {
            notes.push(format!(
                "state {n} gave the removed plates another length: the sensor moves by {:.4} mm in that state (check the air before the camera)",
                -d
            ));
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
        let mut ops = removes.clone();
        ops.push(json!({"op": "replace_blocks", "blocks": with_list(&new)?.blocks}));
        ops
    };
    ops.extend(state_ops);
    ops.push(mark_op(
        fs,
        lensbench_project::FitMark::Camera {
            beam: t.beam.clone(),
            mount: mount.clone(),
            window: want_window,
        },
    )?);
    notes.extend(keep.iter().cloned());
    let out = json!({
        "beam": t.beam,
        "camera": id_of(&blocks[k]),
        "part": part,
        "window": added_ids,
        "flange": flange,
        "ops": ops,
        "notes": notes,
    });
    Ok((out, keep))
}

/// 合わせた印 m を文書の合わせた印（`fitted`）に入れる操作（同じ種類・同じ光束の印は置き換える）。何にも合わせていない
/// カメラの印（板を外しただけ）は入れず、前の印を消す
fn mark_op(fs: &FileSource, m: lensbench_project::FitMark) -> Result<Value, RpcErr> {
    let file = fs.file()?;
    let p = file
        .project()
        .ok_or_else(|| RpcErr::app("the loaded system is not a project"))?;
    let mut list: Vec<lensbench_project::FitMark> = p
        .fitted
        .iter()
        .filter(|x| !(x.kind() == m.kind() && x.beam() == m.beam()))
        .cloned()
        .collect();
    let nothing = matches!(
        m,
        lensbench_project::FitMark::Camera {
            mount: None,
            window: false,
            ..
        }
    );
    if !nothing {
        list.push(m);
    }
    Ok(json!({"op": "set_project", "fields": {"fitted": list}}))
}

/// 操作 o が合わせた印の操作か
fn is_mark_op(o: &Value) -> bool {
    o["op"] == "set_project" && o["fields"].get("fitted").is_some()
}

/// `fit_check` {}: 合わせた印（`fitted`）ごとに、同じ引数で合わせ直した値と今の系の値を比べる。ずれていれば注意。
/// 長さの差は 1 µm、ほかの数（波長・重み・NA・アポダイゼーション）は相対 1e-6 まで許す
pub(super) fn fit_check(sess: &Session, p: &Value) -> Result<Value, RpcErr> {
    known_keys(p, &[])?;
    let f = sess.fit();
    Ok(json!({"checks": f.checks, "notes": f.notes}))
}

/// 合わせた値の判定（[`fit_check`] の `checks` と `notes`）
#[derive(Debug, Default)]
pub(crate) struct Fit {
    pub checks: Vec<Value>,
    pub notes: Vec<String>,
}

/// 合わせた値が今の光源・カメラに合っていないときの注意（[`fit_check`] の `notes`。印が無い・プロジェクトでなければ
/// 空）と、系 sys の厚みが負のガラス（[`glass_notes`]）・重なる玉や鏡（[`overlap_notes`]）・室温から遠い温度（[`temperature_note`]）と、光束が玉や鏡より太い・鏡の縁の外で反射するときの注意。解析の結果の `warnings` に足す（CLI・Python・serve で同じ文）。判定できなければその誤りを注意に
pub fn system_notes(fs: &FileSource, sys: &lensbench_core::System) -> Vec<String> {
    let mut out = fit(fs).notes;
    out.extend(glass_notes(sys));
    out.extend(overlap_notes(sys));
    out.extend(temperature_note(sys));
    out.extend(lensbench_analysis::footprint::overfill_note(sys));
    out.extend(lensbench_analysis::footprint::spill_notes(sys));
    out
}

/// 厚みが負のガラス（裏返ったレンズ。計算はそのまま通り、値も普通に出る）の注意。ガラスに入る面を言う
pub(crate) fn glass_notes(sys: &lensbench_core::System) -> Vec<String> {
    (sys.negative_glass().iter())
        .map(|(k, t)| {
            let t = lensbench_core::text::fmt_num((t * 1e6).round() / 1e6);
            format!("surface {k}: the glass after it has a negative thickness ({t} mm), so the results are not those of a lens that can be made")
        })
        .collect()
}

/// 室温から遠い温度で、ガラスの屈折率を外挿している注意
pub(crate) fn temperature_note(sys: &lensbench_core::System) -> Option<String> {
    lensbench_core::thermal::extrapolation_note(sys, &[sys.temperature])
}

/// 光の進む向きに見て、次の玉か鏡が手前にある（間の空気の合計が負の）注意。前の面を言う
pub(crate) fn overlap_notes(sys: &lensbench_core::System) -> Vec<String> {
    (sys.overlaps().iter())
        .map(|(k, j, t)| {
            let t = lensbench_core::text::fmt_num((t * 1e6).round() / 1e6);
            format!("surface {k}: the air up to the next lens or mirror (surface {j}) is negative in total ({t} mm), so the two overlap")
        })
        .collect()
}

/// 合わせた値の注意と、印ごとの `checks`
pub(crate) fn fit(fs: &FileSource) -> Fit {
    // 印の無い系（.zmx・系ファイル・合わせていないプロジェクト）は何も計算しない。まだ読んでいないファイル
    // （CLI・Python）は、文書に印の鍵が無ければプロジェクトとして読みもしない（面の多い系でも解析の速さを変えない）
    if !lensbench_project::open::is_json(&fs.c.file) {
        return Fit::default();
    }
    if !fs.has_file() {
        match lensbench_core::vfs::read_to_string(&fs.c.file) {
            Ok(t) if t.contains("\"fitted\"") => {}
            _ => return Fit::default(),
        }
    }
    match fs.file() {
        Ok(f) if f.project().is_some_and(|p| !p.fitted.is_empty()) => {}
        _ => return Fit::default(),
    }
    match checks(fs) {
        Ok((checks, notes)) => Fit { checks, notes },
        Err(e) => Fit {
            checks: Vec::new(),
            notes: vec![format!(
                "can't check the values set from the light source and the camera: {e}",
                e = e.msg
            )],
        },
    }
}

fn checks(fs: &FileSource) -> Result<(Vec<Value>, Vec<String>), RpcErr> {
    let file = fs.file()?;
    let Some(proj) = file.project() else {
        return Ok((Vec::new(), Vec::new()));
    };
    let doc = serde_json::to_value(proj).map_err(|e| RpcErr::app(e.to_string()))?;
    let mut checks = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    for m in &proj.fitted {
        let mut keep = Vec::new();
        use lensbench_project::FitMark as F;
        let (r, tol, what, cant) = match m {
            F::Waves { beam, count, qe } => (
                waves_from_source(fs, &json!({"beam": beam, "count": count, "qe": qe})),
                Tol::Rel(1e-6),
                "the wavelengths and weights no longer match the light source and the detector (set them from the light source again)",
                (|e| format!("the wavelengths were set from the light source but can't be set now: {e}")) as fn(&str) -> String,
            ),
            F::Aperture { beam, scale } => (
                aperture_from_source(fs, &json!({"beam": beam, "scale": scale})),
                Tol::Rel(1e-6),
                "the object-side NA and apodization no longer match the fiber light source (set them from the light source again)",
                (|e| format!("the aperture was set from the light source but can't be set now: {e}")) as fn(&str) -> String,
            ),
            F::Camera {
                beam,
                mount,
                window,
            } => (
                fit_camera_noted(
                    fs,
                    &json!({"beam": beam, "mount": mount, "window": window}),
                )
                .map(|(v, k)| {
                    keep = k;
                    v
                }),
                Tol::Abs(1e-3),
                "the system no longer matches the camera (fit to the camera again)",
                (|e| format!("the system was fitted to the camera but can't be fitted now: {e}")) as fn(&str) -> String,
            ),
        };
        let (ok, note) = match r {
            Ok(v) => {
                // QE の無いカメラで重みを作った（QE = 1）
                if v["notes"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|n| n == lensbench_project::light::NO_QE_NOTE))
                {
                    let n = lensbench_project::light::NO_QE_NOTE.to_string();
                    if !notes.contains(&n) {
                        notes.push(n);
                    }
                }
                let off = v["ops"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|o| !is_mark_op(o))
                    .any(|o| !op_holds(&doc, o, tol));
                (!off, off.then(|| what.to_string()))
            }
            Err(e) => (false, Some(cant(&e.msg))),
        };
        notes.extend(note.clone());
        for n in keep {
            if !notes.contains(&n) {
                notes.push(n);
            }
        }
        checks.push(json!({"fit": m.kind(), "beam": m.beam(), "ok": ok, "note": note}));
    }
    Ok((checks, notes))
}

/// 数を同じとみる差
#[derive(Clone, Copy)]
enum Tol {
    /// 差の絶対値（長さ [mm]）
    Abs(f64),
    /// 大きい方に対する相対の差
    Rel(f64),
}

/// 操作 o が当てる値が、文書 doc にもう（数は tol の差まで）入っているか
fn op_holds(doc: &Value, o: &Value, tol: Tol) -> bool {
    match o["op"].as_str() {
        Some("set_project") => o["fields"]
            .as_object()
            .is_some_and(|f| f.iter().all(|(k, v)| close_json(&doc[k], v, tol))),
        Some("set_state") => {
            let st = doc["states"]
                .as_array()
                .and_then(|a| a.iter().find(|s| s["name"] == o["state"]));
            let Some(st) = st else { return false };
            let Some(f) = o["fields"].as_object() else {
                return false;
            };
            match o["block"].as_str() {
                // 状態がブロックに当てる値
                Some(b) => f.iter().all(|(k, v)| close_json(&st["set"][b][k], v, tol)),
                // 状態の系の値
                None => f.iter().all(|(k, v)| close_json(&st["system"][k], v, tol)),
            }
        }
        Some("replace_blocks") => close_json(&doc["blocks"], &o["blocks"], tol),
        _ => false,
    }
}

/// JSON の a と b が同じか（数は tol の差まで）
fn close_json(a: &Value, b: &Value, tol: Tol) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (
                x.as_f64().unwrap_or(f64::NAN),
                y.as_f64().unwrap_or(f64::NAN),
            );
            match tol {
                Tol::Abs(t) => (x - y).abs() <= t,
                Tol::Rel(t) => (x - y).abs() <= t * x.abs().max(y.abs()),
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| close_json(p, q, tol))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| close_json(v, w, tol)))
        }
        _ => a == b,
    }
}

/// `fit_camera` が足す板の、品に膜の無い面の膜: 損失の無い理想膜。板の透過（面の反射・IRCF の膜）は品の値（QE か
/// IRCF の `transmission`）だけで数え、光量の計算で二重に数えない。そのためゴーストに板の反射は出ない（出すには品に
/// 板の `coating` を書く）
const LOSSLESS: &str = "I.s=1,p=1";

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

/// 系の状態 state が、並び range（マウントの後の空気、またはカメラの前の空気から、カメラまで）のブロックに値を当てるとき: 当てるのが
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

/// 面 last の後から像面までの、光の進む向きに測った長さ [機械の長さ Σ t, 空気換算の長さ Σ t/n]（屈折率は主波長）。
///
/// 厚さは面の後の座標系の z に沿った量で、折り返した後は光が −z へ進むので符号が逆になる。どちらへ進むかは鏡の数だけでは
/// 決まらない（BS のキューブ・プリズムは、鏡の後でも座標ブレークで向きを戻して置く）ので、軸の光線（視野・瞳の中心、
/// 主波長）を追って面ごとに見る
fn axial_length(s: &lensbench_core::system::System, last: usize) -> Result<[f64; 2], RpcErr> {
    use lensbench_core::math::{col, dot, mtv, I3};
    use lensbench_core::system::{step_frame, TraceOpts};
    let fail = |e: lensbench_core::Error| RpcErr::app(e.to_string());
    let w = s.primary;
    let spec = s.object_spec(0.0, 0.0).map_err(fail)?;
    let o = TraceOpts::new().hxy((0.0, 0.0)).record();
    let tr = s.trace_spec(spec, &[0.0], &[0.0], w, o);
    if !tr.traced(0) {
        return Err(RpcErr::app(
            "the ray through the pupil center does not reach the camera, so the flange back cannot be measured",
        ));
    }
    let (mut mech, mut reduced) = (0.0, 0.0);
    // 記録は無視しない面だけ（無視する面の厚さは系に入らない）
    for r in tr
        .rec
        .iter()
        .filter(|r| (last..s.surfaces.len() - 1).contains(&r.surf))
    {
        let j = r.surf;
        let d = &s.surfaces[j];
        // 面の座標系から見た、厚さを進める z の向き（面の後の傾き・戻しの後）
        let ((_, frame), (_, next)) = step_frame([0.0; 3], I3, d);
        let z = mtv(&frame, col(&next, 2));
        let t = if dot(r.lmn[0], z) < 0.0 { -d.t } else { d.t };
        mech += t;
        reduced += t / s.n(j)[w];
    }
    Ok([mech, reduced])
}

/// 群 b の終わりに並ぶ空気（その後ろに面が無い）を out に足す（入れ子の群の終わりも）。終わりの入れ子の群は id も足す
/// （群の `shift` は後の間隔から引く分が最後の面の厚さに入り、像面までの長さを変える）。空気だけの入れ子の群は
/// 面を足さないので、その前もたどる。面のあるブロックに着いたら true
fn trailing_air(b: &Value, out: &mut Vec<Value>) -> bool {
    let Some(kids) = b
        .get("type")
        .and_then(Value::as_str)
        .filter(|t| *t == "group")
        .and_then(|_| b.get("blocks"))
        .and_then(Value::as_array)
    else {
        return true;
    };
    for c in kids.iter().rev() {
        match c.get("type").and_then(Value::as_str) {
            Some("air") => out.push(c.clone()),
            Some("group") => {
                if let Some(i) = c.get("id") {
                    out.push(json!({"id": i}));
                }
                if trailing_air(c, out) {
                    return true;
                }
            }
            _ => return true,
        }
    }
    false
}

/// 合わせる空気 air の `t` を、読み込んでいないほかの状態も持つとき、notes に出す（その状態は合わせない）
fn other_state_notes(
    proj: &lensbench_project::Project,
    loaded: &Option<String>,
    air: &Value,
    notes: &mut Vec<String>,
) {
    let Some(id) = air.get("id").and_then(Value::as_str) else {
        return;
    };
    for s in &proj.states {
        if loaded.as_ref() != Some(&s.name) && s.set.get(id).is_some_and(|m| m.contains_key("t")) {
            let n = &s.name;
            notes.push(format!("state {n} also sets the air {id} (not fitted)"));
        }
    }
}

/// カメラの前の板か空気 b が系で占める長さ（玉の最後の面の厚さは系に入らないので数えない。長さごと外した板は 0）
fn plate_length(b: &Value) -> f64 {
    let t = |x: &Value| x.get("t").and_then(Value::as_f64).unwrap_or(0.0);
    if b["on"] == false && b["off"] != "air" {
        return 0.0;
    }
    match b["source"]["surfaces"].as_array() {
        Some(s) => s[..s.len().saturating_sub(1)].iter().map(t).sum(),
        None => t(b),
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
