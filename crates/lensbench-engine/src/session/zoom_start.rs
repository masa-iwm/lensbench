//! `zoom_from_states`: ズーム軌跡の設定の初めの値を、状態の今の値から作る（GUI の「状態から入れる」）。解く状態は全部、
//! 目標は今の近軸量、解くパラメータは状態で値が違う群の移動か間隔。`motion_from_states`（動きの表を作る）もここ

use super::optim::config_system;
use super::*;
use crate::motion::movable;
use crate::zoom::num;
use lensbench_optim::ParaxQ;
use lensbench_project::{Block, Project};

/// 状態の間で同じ値とみる差 [mm]
const SAME: f64 = 1e-9;

/// 状態ごとの値を持つパラメータ
struct Var {
    name: String,
    values: Vec<f64>,
}

impl Var {
    /// 状態で値が違うか（どれかの状態で値が無ければ、解くパラメータにできない）
    fn differs(&self) -> bool {
        let all = self.values.iter().all(|v| v.is_finite());
        all && self
            .values
            .iter()
            .any(|v| (v - self.values[0]).abs() > SAME)
    }
}

/// blocks の群の移動（shift）か、id のある空気の厚み（shift が false）
fn read(blocks: &[Block], shift: bool, out: &mut Vec<(String, f64)>) {
    for b in blocks {
        match b {
            Block::Air { id, t, .. } if !shift && !id.is_empty() => {
                out.push((format!("{id}.t"), *t))
            }
            Block::Group {
                id,
                shift: x,
                blocks,
                ..
            } => {
                if shift && !id.is_empty() {
                    out.push((format!("{id}.shift"), *x));
                }
                read(blocks, shift, out);
            }
            Block::Splitter { spec, .. } => {
                for k in [&spec.ports.b, &spec.ports.c, &spec.ports.d] {
                    read(k, shift, out);
                }
            }
            _ => {}
        }
    }
}

/// 状態を当てた文書 docs で値が違うパラメータ
fn differing(docs: &[Project], shift: bool) -> Vec<Var> {
    let rows: Vec<Vec<(String, f64)>> = (docs.iter())
        .map(|d| {
            let mut v = Vec::new();
            read(&d.blocks, shift, &mut v);
            v
        })
        .collect();
    let Some(first) = rows.first() else {
        return Vec::new();
    };
    (first.iter())
        .map(|(name, _)| Var {
            name: name.clone(),
            values: (rows.iter())
                .map(|r| r.iter().find(|x| x.0 == *name).map_or(f64::NAN, |x| x.1))
                .collect(),
        })
        .filter(Var::differs)
        .collect()
}

/// 面の間隔のうち、構成で値が違うもの（プロジェクトでない系）
fn thicknesses(systems: &[System]) -> Vec<Var> {
    let n = systems.first().map_or(0, |s| s.surfaces.len());
    if systems.iter().any(|s| s.surfaces.len() != n) {
        return Vec::new();
    }
    (1..n.saturating_sub(1))
        .map(|j| Var {
            name: format!("{j}.t"),
            values: systems.iter().map(|s| s.surfaces[j].t).collect(),
        })
        .filter(Var::differs)
        .collect()
}

/// `zoom_from_states`（params なし）。結果:
/// - quantity: 目標の量（"efl"。全部の状態で物体が有限なら "pmag"）
/// - states: 状態ごとの {name（.zmx は構成の番号）, value（今の近軸量。決まらなければ null）}
/// - vars: 状態で値が違うパラメータの {name, values}。群の移動が違えば群の移動だけ（群を動かす系の間隔は、解いた値を
///   状態に入れられない）、違わなければ間隔
/// - notes: 入れなかった物・系を組めなかった状態の注意
pub(super) fn zoom_from_states(sess: &Session, p: &Value) -> Result<Value, RpcErr> {
    known_keys(p, &[])?;
    let Current {
        sys: cur,
        spec,
        src,
        faces,
        log,
        ..
    } = sess.current_full()?;
    let c = configs(sess)?;
    let names: Vec<Value> = match c["states"].as_array() {
        Some(st) if !st.is_empty() => st.clone(),
        _ if c["cfgs"].as_u64().unwrap_or(1) > 1 => {
            let n = c["cfgs"].as_u64().unwrap_or(1);
            (1..=n).map(|k| json!(k)).collect()
        }
        _ => return Err(RpcErr::app("the system has no states")),
    };
    let mut notes = Vec::new();
    let systems = names
        .iter()
        .map(|b| config_system(b, &cur, &spec, &src, (&log, &faces), &mut notes))
        .collect::<Result<Vec<_>, _>>()?;
    let q = match systems
        .iter()
        .all(|s| s.surfaces.first().is_some_and(|o| o.t.is_finite()))
    {
        true => ParaxQ::Pmag,
        false => ParaxQ::Efl,
    };
    let vars = match src.project() {
        Some(p) => {
            let docs = (names.iter().filter_map(Value::as_str))
                .map(|n| p.with_state(n))
                .collect::<lensbench_core::Result<Vec<_>>>()?;
            let (moves, gaps) = (differing(&docs, true), differing(&docs, false));
            if moves.is_empty() {
                gaps
            } else {
                if !gaps.is_empty() {
                    let list: Vec<&str> = gaps.iter().map(|v| v.name.as_str()).collect();
                    notes.push(format!(
                        "{} also differ between the states but were left out (solved gaps cannot be put into states with moved groups)",
                        list.join(", ")
                    ));
                }
                moves
            }
        }
        None => thicknesses(&systems),
    };
    let (vars, held): (Vec<Var>, Vec<Var>) =
        (vars.into_iter()).partition(|v| movable(&systems, &v.name));
    if !held.is_empty() {
        let list: Vec<&str> = held.iter().map(|v| v.name.as_str()).collect();
        notes.push(format!(
            "{} also differ between the states but were left out (set by a solve or a pickup)",
            list.join(", ")
        ));
    }
    let afocal = systems.iter().any(|s| s.afocal);
    if afocal && matches!(q, ParaxQ::Efl) {
        notes.push("the system is afocal, so the targets were left empty".into());
    }
    let states: Vec<Value> = (names.iter().zip(&systems))
        .map(|(n, s)| {
            let name = n.as_str().map_or_else(|| n.to_string(), String::from);
            // 像空間がアフォーカルなら、焦点距離は目標にならない
            let v = match (&q, s.afocal) {
                (ParaxQ::Efl, true) => Value::Null,
                _ => num(q.value(s)),
            };
            json!({ "name": name, "value": v })
        })
        .collect();
    let vars: Vec<Value> = (vars.iter())
        .map(|v| json!({ "name": v.name, "values": v.values }))
        .collect();
    Ok(json!({ "quantity": q.name(), "states": states, "vars": vars, "notes": notes }))
}

/// 要求 what の設定 p（省けば既定）
fn settings<T: Default + serde::de::DeserializeOwned>(what: &str, p: &Value) -> Result<T, RpcErr> {
    match p.is_null() {
        true => Ok(T::default()),
        false => {
            serde_json::from_value(p.clone()).map_err(|e| RpcErr::params(format!("{what}: {e}")))
        }
    }
}

/// 読み込んだ後の変更（set・edit）は文書に無いので、文書から作る物には入らない、という注意
fn unsaved(changed: bool) -> Option<String> {
    changed.then(|| {
        "changes made after loading (set, edit) are not in the document, so they were not used"
            .into()
    })
}

/// `motion_from_states`（params は [`crate::motion::MotionParams`]）: 読み込んだ文書の状態から動きの表を作る。結果は
/// [`crate::motion::MotionView`]。文書は変えない（入れるのは呼ぶ側）
pub(super) fn motion_from_states(sess: &Session, p: &Value) -> Result<Value, RpcErr> {
    let a: crate::motion::MotionParams = settings("motion_from_states", p)?;
    let Current { spec, src, log, .. } = sess.current_full()?;
    let mut v = crate::motion::motion_from_states(&src, &spec, &a)?;
    v.notes.extend(unsaved(!log.is_empty()));
    serde_json::to_value(v).map_err(|e| RpcErr::app(e.to_string()))
}

/// `focus_curve`（params は [`crate::focus_curve::FocusParams`]）: 読み込んだ文書のフォーカスカーブを解く。結果は
/// [`lensbench_design::views::FocusView`]。文書は変えない（入れるのは呼ぶ側）
pub(super) fn focus_curve(sess: &Session, p: &Value) -> Result<Value, RpcErr> {
    let a: crate::focus_curve::FocusParams = settings("focus_curve", p)?;
    let Current { spec, src, log, .. } = sess.current_full()?;
    let mut v = crate::focus_curve::focus_curve(&src, &spec, &a)?;
    v.notes.extend(unsaved(!log.is_empty()));
    serde_json::to_value(v).map_err(|e| RpcErr::app(e.to_string()))
}
