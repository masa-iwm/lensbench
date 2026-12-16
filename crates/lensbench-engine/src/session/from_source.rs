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
