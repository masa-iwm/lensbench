//! マルチコンフィグのピックアップ（状態の `picks`。OpticStudio の構成のピックアップ）: 状態の行の値を、別の状態（か基本）の
//! 行の値 × 倍率 ＋ オフセットにする。ブロックの項目と系の値は [`crate::Project::with_state`] が、面の欄は中身
//! （カタログ・.zmx）の値が要るので [`crate::expand`] が当てる

use crate::expand::{expand, ExpandOpts, Expansion};
use crate::model::{count_id, find_node_mut, unknown_keys, NodeMut, State, STATE_FIXED};
use crate::turn_edits::{kind_of, turned_face, turned_pick};
pub use crate::value_at::{FaceAt, ItemAt, SystemAt, ValueAt};
use crate::{Env, Project};
use lensbench_core::error::{code, Error};
use lensbench_core::System;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::borrow::Cow;

/// 状態で変えられないシステムの項目
pub(crate) const STATE_FIXED_SYSTEM: [&str; 5] =
    ["blocks", "states", "beams", "motions", "projection"];

/// 状態のピックアップ 1 つ: 行 `to` の値を、状態 `from`（省略は基本）の行 `src`（省略は `to`）の値 × `scale` ＋ `offset`
/// にする。数でない値は写すだけ
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StatePick {
    /// 値を写される行
    pub to: ValueAt,
    /// 元の状態の名前（省くと基本）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub from: String,
    /// 元の行（省くと `to` と同じ行）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub src: Option<ValueAt>,
    /// 倍率（既定 1）
    #[serde(
        default = "crate::defaults::one_f64",
        skip_serializing_if = "crate::defaults::is_one"
    )]
    pub scale: f64,
    /// 足す値（既定 0）
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub offset: f64,
}

impl StatePick {
    pub fn src(&self) -> &ValueAt {
        self.src.as_ref().unwrap_or(&self.to)
    }

    /// 元の値 v から先の値
    pub(crate) fn value(&self, v: &Value) -> Value {
        match v.as_f64() {
            Some(x) => serde_json::Number::from_f64(x * self.scale + self.offset)
                .map_or(Value::Null, Value::Number),
            None => v.clone(),
        }
    }
}

/// 面の欄のピックアップの、展開で当てる残り（状態を当てたプロジェクトが持つ）
#[derive(Debug)]
pub(crate) struct PendingPicks {
    /// 状態を当てる前のプロジェクト（元の状態を展開する）
    pub base: Project,
    /// 当てる状態の名前（誤りの文）
    pub state: String,
    pub picks: Vec<StatePick>,
}

/// 展開のための写し（同じものを指すときだけ等しい。読み書きする値ではない）
impl PartialEq for PendingPicks {
    fn eq(&self, o: &Self) -> bool {
        std::ptr::eq(self, o)
    }
}

/// 並びの値の index 番目か、値そのもの
fn at(v: &Value, index: Option<usize>) -> Option<Value> {
    match index {
        Some(i) => v.as_array()?.get(i).cloned(),
        None => Some(v.clone()),
    }
}

/// 展開した系の、ブロックの面の往路の面の番号（往路を何回か通れば全部）
fn face_surfaces(e: &Expansion, block: &str, surface: usize) -> lensbench_core::Result<Vec<usize>> {
    let spans = e.block_spans();
    // 取り込みの範囲から外れた前の面も数えた番号（面の上書きと同じ）
    let cut = (e.map.iter().find(|o| o.is_in(block))).map_or(0, |o| o.edit.cut(block));
    let surface = surface.checked_sub(cut).ok_or_else(|| {
        format!(
            "block {block} surface {surface} is before the imported surfaces (the first is {cut})"
        )
    })?;
    let all = crate::face_surfaces(&e.system, &spans, block, surface)?;
    Ok(all
        .into_iter()
        .filter(|&j| !e.map.get(j).is_some_and(|o| o.back))
        .collect())
}

/// Zernike の項の係数の並び・正規化半径（`surface_edits` では `zernike` の中の `coef`・`norm`）
const ZERNIKE_COEF: &str = "zernike_coef";
const ZERNIKE_NORM: &str = "zernike_norm";

/// 回折格子の溝の密度・次数と、Binary 1 の位相（`surface_edits` では `action` の中）
const LINES: &str = "grating_lines";
const ORDER: &str = "grating_order";
const BINARY1: &str = "binary1";

/// 面の誤差の、効くか・大きさの値・倍率・角度（`surface_edits` では `figure_error` の中の `on`・`size.value`・`scale`・`angle`）
const FIGURE: &str = "figure_error_";

/// 面の欄 field を v にする面の上書きの `set`
fn face_set(field: &str, v: Value) -> Map<String, Value> {
    let figure = field.strip_prefix(FIGURE).map(|k| match k {
        "size" => serde_json::json!({ "size": { "value": v } }),
        k => serde_json::json!({ k: v }),
    });
    if let Some(v) = figure {
        return Map::from_iter([("figure_error".to_string(), v)]);
    }
    let (k, v) = match (field, field.strip_prefix("zernike_")) {
        (_, Some(k)) => ("zernike", serde_json::json!({ k: v })),
        (LINES, _) => (
            "action",
            serde_json::json!({ "grating": { "lines_per_mm": v } }),
        ),
        (ORDER, _) => ("action", serde_json::json!({ "grating": { "order": v } })),
        (BINARY1, _) => ("action", serde_json::json!({ "binary1": { "phase": v } })),
        _ => (field, v),
    };
    Map::from_iter([(k.to_string(), v)])
}

/// ピックアップで読み書きできる面の欄（面の書式・`surface_edits` の鍵）と、それを読む系の面の値の名前
const FACE_KEYS: &[(&str, &[&str])] = &[
    ("radius", &["c"]),
    ("c", &["c"]),
    ("conic", &["k"]),
    ("asph", &["asph"]),
    // Zernike の項の係数の並びと、正規化半径
    (ZERNIKE_COEF, &["zern_coef"]),
    (ZERNIKE_NORM, &["zern_norm"]),
    // x の向きの断面と XY 多項式は、項目をまとめた 1 つの値
    ("biconic", &["bic_free", "bic_cx", "bic_kx"]),
    ("xy", &["xy_norm", "xy_coef"]),
    (LINES, &["grating_lines"]),
    (ORDER, &["grating_order"]),
    // 位相は、項目をまとめた 1 つの値
    (BINARY1, &["binary1_order", "binary1_norm", "binary1_coef"]),
    ("figure_error_on", &["err_on"]),
    ("figure_error_size", &["err_size"]),
    ("figure_error_scale", &["err_scale"]),
    ("figure_error_angle", &["err_angle"]),
    ("t", &["t"]),
    ("medium", &["material"]),
    ("semi", &["semi", "semi_auto"]),
    ("mech", &["mech", "mech_auto"]),
    ("dn", &["dn"]),
    ("disp", &["disp"]),
    ("nd", &["nd"]),
    ("vd", &["vd"]),
    ("dpgf", &["dpgf"]),
    ("chip", &["chip"]),
    ("coating", &["coating"]),
    ("comment", &["comment"]),
    ("ignore", &["ignore"]),
    ("aperture", &["aperture"]),
];

/// 欄の名前 r.field を確かめる
fn face_key(r: &FaceAt) -> lensbench_core::Result<&'static [&'static str]> {
    FACE_KEYS
        .iter()
        .find(|(k, _)| *k == r.field)
        .map(|(_, f)| *f)
        .ok_or_else(|| {
            let names: Vec<&str> = FACE_KEYS.iter().map(|(k, _)| *k).collect();
            format!(
                "surface value {} (block {} surface {}): write one of {}",
                r.field,
                r.block,
                r.surface,
                names.join(" ")
            )
            .into()
        })
}

/// 系 s の面 j の欄 r.field の値（面の書式の鍵で、ブロックを光が進む向きの符号。`surface_edits` と同じ）
fn read_face(s: &System, j: usize, r: &FaceAt) -> lensbench_core::Result<Value> {
    let names = face_key(r)?;
    let mut all = crate::edit_ops::surf_fields_json(s, j)?;
    if let lensbench_core::material::Material::Model { nd, vd, dpgf } = s.surfaces[j].mat {
        for (k, x) in [("nd", nd), ("vd", vd), ("dpgf", dpgf)] {
            all[k] = Value::from(x);
        }
    }
    let sub: Map<String, Value> = names
        .iter()
        .filter_map(|k| all.get(*k).map(|v| (k.to_string(), v.clone())))
        .collect();
    let (sc, st) = crate::surface_edit::signs_at(s, j);
    let set = crate::surface_edit::fields_to_set(&sub, false, sc, st)?;
    let v = match r.field.as_str() {
        // 半径は曲率から（平面は null）
        "radius" => match set.get("c").and_then(Value::as_f64) {
            Some(c) if c != 0.0 => Value::from(1.0 / c),
            _ => Value::Null,
        },
        ZERNIKE_COEF => set["zernike"]["coef"].clone(),
        ZERNIKE_NORM => set["zernike"]["norm"].clone(),
        LINES => set["action"]["grating"]["lines_per_mm"].clone(),
        ORDER => set["action"]["grating"]["order"].clone(),
        BINARY1 => set["action"]["binary1"]["phase"].clone(),
        "figure_error_size" => set
            .get("figure_error")
            .map_or(Value::Null, |e| e["size"]["value"].clone()),
        k => match k.strip_prefix(FIGURE) {
            Some(k) => (set.get("figure_error")).map_or(Value::Null, |e| e[k].clone()),
            None => set.get(k).cloned().unwrap_or(Value::Null),
        },
    };
    at(&v, r.index).ok_or_else(|| {
        format!(
            "surface value {}[{}] (block {} surface {})",
            r.field,
            r.index.unwrap_or(0),
            r.block,
            r.surface
        )
        .into()
    })
}

/// 展開した系 x の面 j の欄 r の値を、面の上書きで書く値にしたもの（厚さは、傾けた置き方の戻りの後へ回した分、取り込みの外で
/// 足した空気の分を直す）
fn written_face(x: &Expansion, j: usize, r: &FaceAt) -> lensbench_core::Result<Value> {
    let v = read_face(&x.system, j, r)?;
    Ok(match (v.as_f64(), r.field.as_str(), x.map.get(j)) {
        (Some(t), "t", Some(o)) => Value::from(
            crate::replace_ret::gap_to_next_face(&x.system, &x.map, j, &r.block)
                .unwrap_or_else(|| o.edit.t(&r.block, t)),
        ),
        _ => v,
    })
}

/// 展開した系 x の、ブロックの面の欄 r の値（面の上書きに書く値）。ブロックの面が系に無ければ None
pub(crate) fn face_value(x: &Expansion, r: &FaceAt) -> lensbench_core::Result<Option<Value>> {
    match face_surfaces(x, &r.block, r.surface)?.first() {
        Some(&j) => written_face(x, j, r).map(Some),
        None => Ok(None),
    }
}

/// 面の欄のピックアップ・動き（[`crate::motions`]）で求めた値（状態を当てたプロジェクトが持ち、展開が面の上書きの後に当てる、
/// [`crate::faces::apply_picked_faces`]）
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PickedFace {
    /// 値を書いた所（誤りの文の頭。`state 名前: pickup`・`motion 名前`）
    pub by: String,
    pub to: FaceAt,
    pub value: Value,
}

impl PickedFace {
    /// 同じ値を書いた面の上書き。並びの値の 1 つ（`index`）は、系 s の面 j（系に無ければ None）の今の並びの
    /// ほかの値を残す
    pub(crate) fn edit(
        &self,
        s: &System,
        j: Option<usize>,
    ) -> lensbench_core::Result<crate::SurfaceEdit> {
        let r = &self.to;
        if r.field == crate::motions::APERTURE_MAX {
            return self.edit_aperture(s, j);
        }
        face_key(r)?;
        let v = match (r.index, j) {
            (Some(i), Some(j)) => {
                let whole = FaceAt {
                    index: None,
                    ..r.clone()
                };
                let mut a = read_face(s, j, &whole)?
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                if a.len() <= i {
                    a.resize(i + 1, Value::from(0.0));
                }
                a[i] = self.value.clone();
                Value::Array(a)
            }
            _ => self.value.clone(),
        };
        Ok(crate::SurfaceEdit {
            surface: r.surface,
            coordbrk: false,
            set: face_set(&r.field, v),
        })
    }
}

impl PickedFace {
    /// 円の開口の外の半径だけを変える面の上書き
    fn edit_aperture(
        &self,
        s: &System,
        j: Option<usize>,
    ) -> lensbench_core::Result<crate::SurfaceEdit> {
        let whole = FaceAt {
            field: "aperture".into(),
            ..self.to.clone()
        };
        let mut v = match j {
            Some(j) => read_face(s, j, &whole)?,
            None => Value::Null,
        };
        if v["type"] != "circular" {
            return Err(format!("{}: the surface has no circular aperture", self.to_text()).into());
        }
        v["max"] = self.value.clone();
        Ok(crate::SurfaceEdit {
            surface: self.to.surface,
            coordbrk: false,
            set: Map::from_iter([("aperture".to_string(), v)]),
        })
    }

    fn to_text(&self) -> String {
        ValueAt::Face(self.to.clone()).to_string()
    }
}

/// ブロック block の面の番号が BS の経路で変わるか（中に BS のある群・品）
fn branched(p: &Project, x: &Expansion, block: &str) -> bool {
    crate::faces::branched(&p.blocks, block)
        || (x.map.iter()).any(|o| o.edit.turns && o.is_in(block))
}

/// 展開した系 x の、ブロックの面の数
fn face_count(x: &Expansion, block: &str) -> usize {
    let has = |i: &usize| face_surfaces(x, block, *i).is_ok_and(|v| !v.is_empty());
    (0..).take_while(has).count()
}

/// 基本の向きの番号で書いた面の欄 r の、向きを変えた系 x での面の番号
pub(crate) fn shown_face(x: &Expansion, r: &FaceAt) -> Option<usize> {
    turned_face(&r.field, r.surface, face_count(x, &r.block))
}

/// 基本と向きの違う系 x の、面の欄 r の値 v を、反対の向きの番号と値に。r と v は、based なら基本の向き、そうでなければ x の並びのもの
fn flipped(x: &Expansion, r: &FaceAt, v: &Value, based: bool) -> Option<(usize, Value)> {
    let n = face_count(x, &r.block);
    let here = if based {
        n.checked_sub(r.surface + 1)?
    } else {
        r.surface
    };
    let j = *face_surfaces(x, &r.block, here).ok()?.first()?;
    let kinds = |t| kind_of(&x.system.surfaces[j], t);
    turned_pick((&r.field, r.index), r.surface, n, v, &kinds)
}

/// 面の欄のピックアップの値を求めて、展開が当てる形（[`Project::picked`]）で持たせたプロジェクト（無ければそのまま）。元の状態の展開は
/// 同じ env・経路の決め方で作る
pub(crate) fn resolve_face_picks<'p>(
    p: &'p Project,
    env: &Env,
    o: &ExpandOpts,
) -> lensbench_core::Result<Cow<'p, Project>> {
    let Some(pending) = &p.pending_picks else {
        return Ok(Cow::Borrowed(p));
    };
    let err = |m: String| -> lensbench_core::Error {
        format!("state {}: pickup: {m}", pending.state).into()
    };
    let mut p = p.clone();
    p.pending_picks = None;
    // 取り込んだ側のピックアップの値（[`Ctx::picked_inside`]）は、このプロジェクトのピックアップに勝つ
    let outer = std::mem::take(&mut p.picked);
    let mut cache: Vec<((String, bool), Expansion)> = Vec::new();
    for pk in &pending.picks {
        let ValueAt::Face(to) = &pk.to else { continue };
        let ValueAt::Face(src) = pk.src() else {
            return Err(err("a surface value picks up only a surface value".into()));
        };
        // 番号と値は基本の向きのもの。状態が向きを変えるブロックでは、系の並びに直して読み書きする
        let turned = |n: &str, r: &FaceAt| {
            crate::turn_edits::turned_ids(&pending.base, Some(n)).contains(&r.block)
        };
        let own = pk.from == pending.state;
        // 元の状態の系（along なら、写す先と同じ経路で組んだもの）。同じ状態の値は、ここまでのピックアップを当てた系から読む
        let path = o.path.or(p.path.as_deref());
        let load = |from: &str, along: bool| {
            let (q, state, path) = if from == pending.state {
                (&p, None, o.path)
            } else {
                let from = (!from.is_empty()).then_some(from);
                (&pending.base, from, path.filter(|_| along))
            };
            let opts = ExpandOpts {
                state,
                path,
                cache: o.cache,
                within: o.within,
            };
            expand(q, env, &opts)
        };
        // 展開の控えの番号（無ければ展開して足す）
        let at = |cache: &mut Vec<((String, bool), Expansion)>,
                  from: &str,
                  along: bool|
         -> lensbench_core::Result<usize> {
            if let Some(k) = (cache.iter()).position(|((n, a), _)| n == from && *a == along) {
                return Ok(k);
            }
            cache.push(((from.to_string(), along), load(from, along)?));
            Ok(cache.len() - 1)
        };
        let mut k = at(&mut cache, &pk.from, false).map_err(|e| err(e.to_string()))?;
        // BS を持つ群・品の面の番号は経路で変わるので、写す先と同じ経路で読む。元の状態がその経路で組めなければ、
        // どの面のことか決まらないので誤り
        if !own {
            if let Some(path) = path.filter(|_| branched(&pending.base, &cache[k].1, &src.block)) {
                k = at(&mut cache, &pk.from, true).map_err(|e| {
                    err(format!(
                        "the surface numbers of {} depend on the beam splitter path, and its source can't be expanded along path {path}: {e}",
                        src.block
                    ))
                })?;
            }
        }
        let x = &cache[k].1;
        let no = |r: &FaceAt| {
            let at = ValueAt::Face(r.clone());
            err(format!(
                "{at} can't be picked up while a state reverses {}",
                r.block
            ))
        };
        let mut src = src.clone();
        let flip = turned(&pk.from, &src);
        if flip {
            src.surface = shown_face(x, &src).ok_or_else(|| no(&src))?;
        }
        let src = &src;
        let j = *face_surfaces(x, &src.block, src.surface)?
            .first()
            .ok_or_else(|| {
                err(if own {
                    format!("no block {} in the system", src.block)
                } else {
                    format!("no block {} in state {}", src.block, pk.from)
                })
            })?;
        let mut v = written_face(x, j, src)?;
        if flip {
            v = flipped(x, src, &v, false).ok_or_else(|| no(src))?.1;
        }
        let mut value = pk.value(&v);
        let mut to = to.clone();
        if turned(&pending.state, &to) {
            let k = at(&mut cache, &pending.state, false).map_err(|e| err(e.to_string()))?;
            let x = &cache[k].1;
            (to.surface, value) = flipped(x, &to, &value, true).ok_or_else(|| no(&to))?;
        }
        p.picked.push(PickedFace {
            by: format!("state {}: pickup", pending.state),
            to,
            value,
        });
        cache.retain(|((n, _), _)| *n != pending.state);
    }
    p.picked.extend(outer);
    Ok(Cow::Owned(p))
}

impl Project {
    /// 状態 st の系の値（`system`）とブロックの値（`set`）を当てたプロジェクト（ピックアップは当てない）
    pub(crate) fn state_values(&self, st: &State) -> lensbench_core::Result<Project> {
        let name = st.name.as_str();
        // 当てるのは変える項目を持つ所（系の値、id のブロック・群）だけで、プロジェクト全体を JSON に往復させない。
        // 変えてよいかは型が読むか（unknown_keys）で決める（前は書き出した JSON にキーがあるかで決めたので、
        // 既定値で省かれる項目は変えられなかった）
        let mut p = self.clone();
        if !st.system.is_empty() {
            let blocks = std::mem::take(&mut p.blocks);
            let states = std::mem::take(&mut p.states);
            let beams = std::mem::take(&mut p.beams);
            patch(&mut p, &st.system, &STATE_FIXED_SYSTEM, |k| {
                format!("system value {k} can't be changed")
            })
            .map_err(|e| in_state(e, name))?;
            p.blocks = blocks;
            p.states = states;
            p.beams = beams;
        }
        set_blocks(&mut p.blocks, &st.set).map_err(|e| in_state(e, name))?;
        Ok(p)
    }

    /// 状態 st のピックアップを p（st の `set`・`project` を当てたもの）に当てる。面の欄は展開に残す
    /// （[`crate::state_picks`]）
    pub(crate) fn apply_picks(&self, p: &mut Project, st: &State) -> lensbench_core::Result<()> {
        use crate::state_picks::{PendingPicks, ValueAt};
        if st.picks.is_empty() {
            return Ok(());
        }
        let name = st.name.as_str();
        self.check_pick_loop(name, &mut Vec::new())?;
        let mut froms: Vec<(String, Project)> = Vec::new();
        let mut faces = Vec::new();
        for pk in &st.picks {
            if matches!(pk.to, ValueAt::Face(_)) {
                faces.push(pk.clone());
                continue;
            }
            if pk.from != name && !pk.from.is_empty() && !froms.iter().any(|(n, _)| *n == pk.from) {
                let q = self.state_only(&pk.from)?;
                froms.push((pk.from.clone(), q));
            }
            let v = {
                let src: &Project = if pk.from.is_empty() {
                    self
                } else if pk.from == name {
                    p
                } else {
                    &froms.iter().find(|(n, _)| *n == pk.from).expect("pushed").1
                };
                pick_read(src, pk.src(), name)?
            };
            let src: &Project = match pk.from.as_str() {
                "" => self,
                n if n == name => p,
                n => &froms.iter().find(|(x, _)| x == n).expect("pushed").1,
            };
            self.check_edits_pick(pk, src, p, name)?;
            pick_write(p, &pk.to, pk.value(&v), name)?;
        }
        if !faces.is_empty() {
            let mut base = self.clone();
            base.pending_picks = None;
            p.pending_picks = Some(std::sync::Arc::new(PendingPicks {
                base,
                state: name.to_string(),
                picks: faces,
            }));
        }
        Ok(())
    }

    /// 面の上書きの並び（`surface_edits` の中）を写すピックアップ pk の、先 p と元 src のブロックが、どちらも基本と同じ向きか。
    /// 向きを変えた状態では番号と符号が違うので、そのまま写すと別の面に入る（面の欄のピックアップで書けば合う）
    fn check_edits_pick(
        &self,
        pk: &StatePick,
        src: &Project,
        p: &Project,
        name: &str,
    ) -> lensbench_core::Result<()> {
        for (v, q) in [(&pk.to, p), (pk.src(), src)] {
            let ValueAt::Item(i) = v else { continue };
            if i.item.split('/').next() != Some("surface_edits") {
                continue;
            }
            let way = |q: &Project| {
                crate::doc_ops::find_block(&q.blocks, &i.block).map(crate::Block::is_reversed)
            };
            if way(q) != way(self) {
                return Err(format!(
                    "state {name}: pickup: {} of a reversed block {} can't be picked up; pick up the surface value (surface and field)",
                    i.item, i.block
                )
                .into());
            }
        }
        Ok(())
    }

    /// 状態のピックアップの元の状態をたどって輪にならないか
    fn check_pick_loop<'x>(
        &'x self,
        name: &'x str,
        stack: &mut Vec<&'x str>,
    ) -> lensbench_core::Result<()> {
        if stack.contains(&name) {
            stack.push(name);
            return Err(format!("state pickups make a loop: {}", stack.join(" -> ")).into());
        }
        stack.push(name);
        for st in self.states.iter().filter(|s| s.name == name) {
            for pk in &st.picks {
                if !pk.from.is_empty() && pk.from != name {
                    self.check_pick_loop(&pk.from, stack)?;
                }
            }
        }
        stack.pop();
        Ok(())
    }
}

/// 行の持ち主（系の値はプロジェクト、ブロックの項目はブロック）の JSON（省いた既定の値も書く）と、持ち主の中の道
pub(crate) fn owner_value<'r>(
    p: &Project,
    r: &'r ValueAt,
    name: &str,
) -> lensbench_core::Result<(Value, &'r str)> {
    let all = |x: &dyn erased::Ser| crate::defaults::writing_defaults(|| x.value());
    match r {
        ValueAt::System(s) => {
            let mut v = all(p)?;
            // 視野の重みは省略・短ければ 1（読む・書く前に視野の数まで埋める）
            let n = v["fields"]["points"].as_array().map_or(0, Vec::len);
            if let Some(w) = v["fields"]["weights"].as_array_mut() {
                if w.len() < n {
                    w.resize(n, Value::from(1.0));
                }
            } else if n > 0 && v["fields"].is_object() {
                v["fields"]["weights"] = Value::Array(vec![Value::from(1.0); n]);
            }
            Ok((v, s.system.as_str()))
        }
        ValueAt::Item(i) => {
            let mut blocks = p.blocks.clone();
            let v = match find_node_mut(&mut blocks, &i.block) {
                Some(NodeMut::Block(b)) => all(&*b)?,
                Some(NodeMut::ZmxGroup(g)) => all(&*g)?,
                None => {
                    return Err(Error::Invalid(format!(
                        "state {name}: pickup: no block {}",
                        i.block
                    ))
                    .with_code(code::BLOCK_NOT_FOUND))
                }
            };
            Ok((v, i.item.as_str()))
        }
        ValueAt::Face(_) => Err(format!(
            "state {name}: pickup: a block or system value can't pick up a surface value"
        )
        .into()),
    }
}

/// プロジェクト p の住所 r の値（省いた既定の値も読む。面の欄は読めない）。無ければ None
pub fn value_of(p: &Project, r: &ValueAt) -> lensbench_core::Result<Option<Value>> {
    let (v, path) = owner_value(p, r, "")?;
    Ok(v.pointer(&format!("/{path}")).cloned())
}

/// プロジェクト p の行の値（ブロックの項目・系の値。道は `/` で区切る: `decenter/0`・`wavelengths/1/um`）
fn pick_read(p: &Project, r: &ValueAt, name: &str) -> lensbench_core::Result<Value> {
    let (v, path) = owner_value(p, r, name)?;
    v.pointer(&format!("/{path}"))
        .cloned()
        .ok_or_else(|| format!("state {name}: pickup: no value {path}").into())
}

/// 状態を当てたプロジェクト p の行に v を書く（状態の `set`・`project` と同じ決まり）
fn pick_write(p: &mut Project, r: &ValueAt, v: Value, name: &str) -> lensbench_core::Result<()> {
    if matches!(r, ValueAt::Face(_)) {
        return Ok(());
    }
    let (mut whole, path) = owner_value(p, r, name)?;
    let top = path.split('/').next().unwrap_or(path);
    let slot = whole
        .pointer_mut(&format!("/{path}"))
        .ok_or_else(|| format!("state {name}: pickup: no value {path}"))?;
    *slot = as_slot_type(slot, v).ok_or_else(|| {
        format!("state {name}: pickup: {path} takes an integer, but the picked value is not one")
    })?;
    let mut m = Map::new();
    m.insert(top.to_string(), whole[top].take());
    match r {
        ValueAt::System(_) => {
            let blocks = std::mem::take(&mut p.blocks);
            let states = std::mem::take(&mut p.states);
            let beams = std::mem::take(&mut p.beams);
            let r = patch(p, &m, &STATE_FIXED_SYSTEM, |k| {
                format!("system value {k} can't be changed")
            });
            p.blocks = blocks;
            p.states = states;
            p.beams = beams;
            r.map_err(|e| in_state(e, name))
        }
        ValueAt::Item(i) => {
            let fixed = ["type", "id", "blocks", "groups"];
            let id = i.block.as_str();
            if id.contains('/') {
                return set_blocks(&mut p.blocks, &[(id.to_string(), m)].into())
                    .map_err(|e| in_state(e, name));
            }
            let key = id;
            let msg = |k: &str| format!("{k} of block {key} can't be changed");
            match find_node_mut(&mut p.blocks, id) {
                Some(NodeMut::Block(b)) => {
                    let was = crate::turn_edits::way(b);
                    patch(b, &m, &fixed, msg).map(|()| crate::turn_edits::turned_by_state(b, was))
                }
                Some(NodeMut::ZmxGroup(g)) => patch(g, &m, &fixed, msg),
                None => Ok(()),
            }
            .map_err(|e| in_state(e, name))
        }
        ValueAt::Face(_) => Ok(()),
    }
}

/// 写す値 v を、書く先の今の値 old と同じ数の型に（整数の欄（主の波長・構成の番号）には整数で書く）。
/// 整数の欄に整数でない値を書くときは None
fn as_slot_type(old: &Value, v: Value) -> Option<Value> {
    if !(old.is_u64() || old.is_i64()) {
        return Some(v);
    }
    let Some(x) = v.as_f64().filter(|_| !(v.is_u64() || v.is_i64())) else {
        return Some(v);
    };
    if x.fract() != 0.0 || !x.is_finite() || x.abs() > 9.0e15 {
        return None;
    }
    Some(if x >= 0.0 {
        Value::from(x as u64)
    } else {
        Value::from(x as i64)
    })
}

/// 型を問わず JSON にする（[`pick_read`]）
mod erased {
    pub(super) trait Ser {
        fn value(&self) -> lensbench_core::Result<serde_json::Value>;
    }
    impl<T: serde::Serialize> Ser for T {
        fn value(&self) -> lensbench_core::Result<serde_json::Value> {
            serde_json::to_value(self).map_err(|e| e.to_string().into())
        }
    }
}

/// 状態 name の値を当てるときの誤り e に状態の名前を付ける（符号はそのまま）
fn in_state(e: Error, name: &str) -> Error {
    e.map_message(|e| format!("state {name}: {e}"))
}

/// ブロックの id → 変える値 を blocks に当てる（状態の `set`、取り込みの `set`）。取り込みの中の
/// ブロックへの道 `T/L2`（入れ子は `T/U/L2`）の値は取り込み T の `set` の `L2` に足し、中身を展開するときに当てる
pub(crate) fn set_blocks(
    blocks: &mut [crate::Block],
    set: &std::collections::BTreeMap<String, Map<String, Value>>,
) -> lensbench_core::Result<()> {
    for (key, fields) in set {
        let (id, rest) = match key.split_once('/') {
            Some((h, r)) => (h, Some(r)),
            None => (key.as_str(), None),
        };
        let n = count_id(blocks, id);
        if n == 0 {
            return Err(Error::Invalid(format!("no block {id}")).with_code(code::BLOCK_NOT_FOUND));
        }
        if n > 1 {
            return Err(format!("two or more blocks with id {id}").into());
        }
        let node = find_node_mut(blocks, id).expect("counted above");
        if let Some(rest) = rest {
            let NodeMut::Block(crate::Block::Import { set: inner, .. }) = node else {
                return Err(format!("{key}: block {id} isn't an import").into());
            };
            let to = inner.entry(rest.to_string()).or_default();
            for (k, v) in fields {
                to.insert(k.clone(), v.clone());
            }
            continue;
        }
        let msg = |k: &str| format!("{k} of block {key} can't be changed");
        match node {
            NodeMut::Block(b) => {
                let was = crate::turn_edits::way(b);
                patch(b, fields, &STATE_FIXED, msg)?;
                crate::turn_edits::turned_by_state(b, was);
            }
            NodeMut::ZmxGroup(g) => patch(g, fields, &STATE_FIXED, msg)?,
        }
        // 状態が書いた絞りは、展開で同じ経路のほかのブロックの基本の絞りに勝つ（[`crate::FaceMods::state_stop`]）
        if fields.get("stop").is_some_and(Value::is_u64) {
            let f = match find_node_mut(blocks, id).expect("counted above") {
                NodeMut::Block(b) => b.faces_mut(),
                NodeMut::ZmxGroup(g) => Some(&mut g.faces),
            };
            if let Some(f) = f {
                f.state_stop = true;
            }
        }
    }
    Ok(())
}

/// 取り込むプロジェクト q に取り込みのブロックの `set` を当てる。状態 state を選ぶなら、その状態の `set` に足して
/// 状態の `set` の値に勝たせる（状態のピックアップはその後に当たる。状態の無いプロジェクトは基本のブロックに当てる）
pub(crate) fn with_set(
    mut q: Project,
    state: Option<&str>,
    set: &std::collections::BTreeMap<String, Map<String, Value>>,
) -> lensbench_core::Result<Project> {
    if set.is_empty() {
        return Ok(q);
    }
    match state.and_then(|n| q.states.iter_mut().find(|s| s.name == n)) {
        Some(st) => {
            for (id, fields) in set {
                let to = st.set.entry(id.clone()).or_default();
                for (k, v) in fields {
                    to.insert(k.clone(), v.clone());
                }
            }
            // 足した値も読む前に確かめる（綴りの誤り・無いブロック）
            let st = st.clone();
            q.state_values(&st)?;
        }
        None => {
            set_blocks(&mut q.blocks, set).map_err(|e| e.map_message(|e| format!("set: {e}")))?
        }
    }
    Ok(q)
}

/// x の項目 fields を置き換える（x を JSON にして当て、読み直す）。fixed の項目と、型が読まない項目は誤り（msg）
pub(crate) fn patch<T: Serialize + serde::de::DeserializeOwned>(
    x: &mut T,
    fields: &Map<String, Value>,
    fixed: &[&str],
    msg: impl Fn(&str) -> String,
) -> lensbench_core::Result<()> {
    let mut v = serde_json::to_value(&*x).map_err(|e| Error::Invalid(e.to_string()))?;
    let obj = v.as_object_mut().expect("block and project are objects");
    for (k, val) in fields {
        if fixed.contains(&k.as_str()) {
            return Err(msg(k).into());
        }
        obj.insert(k.clone(), val.clone());
    }
    let y: T = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
    // 型が読まない項目（書いても効かない）は誤り。fields の中のキーだけを見る（入れ子の中は値の誤り）
    let unknown = unknown_keys(&v, &y);
    if let Some(k) = fields.keys().find(|k| {
        unknown
            .iter()
            .any(|u| u == *k || u.starts_with(&format!("{k}/")))
    }) {
        if unknown.iter().any(|u| u == k) {
            return Err(msg(k).into());
        }
        let u: Vec<&str> = unknown.iter().map(String::as_str).collect();
        return Err(format!("unknown key {}", u.join(", ")).into());
    }
    *x = y;
    Ok(())
}
