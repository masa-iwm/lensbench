//! `waves_from_source`: 光束の光源のスペクトル（× 経路の終わりの検出器の量子効率）から系の波長と重みを作り、それを
//! 当てる文書の操作（`set_project`。系の状態が波長を自分の値で持てばその状態の `set_state`）を返す。系は変えない（当てるのは呼び手が `doc_edit` で。GUI の系の設定の
//! 「光源から」も同じ）

use super::*;
use lensbench_project::source_waves::{source_waves, MAX_WAVES};

/// 既定の波長の数
const DEFAULT_COUNT: usize = 5;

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
    .ok_or_else(|| RpcErr::app("waves_from_source needs a project (with sources)"))?;
    if let Some(b) = &given {
        if proj.beam(b).is_none() {
            return Err(RpcErr::params(format!("no beam {b}")));
        }
    }
    // 光束を与えなければ、読み込んだ状態が光束ならその光束
    let beam = given.or_else(|| spec.state.clone().filter(|s| proj.beam(s).is_some()));
    // 系の状態（光束の状態か読み込んだ状態）が波長・主波長を自分の値で持つなら、その状態の名前
    let state = match &beam {
        Some(b) => proj.beam(b).and_then(|x| x.state.clone()),
        None => spec.state.clone(),
    };
    let own = state.filter(|n| {
        proj.states.iter().any(|s| {
            &s.name == n
                && (s.system.contains_key("wavelengths") || s.system.contains_key("primary"))
        })
    });
    with_source(sess, |src| -> Result<Value, RpcErr> {
        let mut notes = Vec::new();
        let (light, _, _) = crate::defs::beam_source(Some(src), beam.as_deref(), None, &mut notes)?
            .ok_or_else(|| RpcErr::app("the project has no sources"))?;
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
        let fields = json!({"wavelengths": waves, "primary": r.primary});
        // 系の状態が波長を自分の値で持てば、その状態の値を変える（基本の値を変えても今の系の波長は変わらない）
        let op = match &own {
            Some(n) => json!({"op": "set_state", "state": n, "fields": fields}),
            None => json!({"op": "set_project", "fields": fields}),
        };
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
