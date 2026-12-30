//! 動き（プロジェクトの `motions`）: ズーム・フォーカスの位置ごとの、群の移動・間隔などの値の表。位置を 1 つ選んで
//! 当てると（[`Project::with_motions`]）、表の点の間を滑らかに補間した値の系になる。文書の値は変えない。
//!
//! 当てる順は 基本 → 状態 → ズーム → フォーカス。動きが持つ量は、状態の値より動きが勝つ

use std::collections::{BTreeMap, BTreeSet};

use lensbench_core::error::{code, Error};
use lensbench_core::pchip::Pchip;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::model::{find_node_mut, NodeMut, STATE_FIXED};
use crate::state_picks::{owner_value, patch, value_of, PickedFace, STATE_FIXED_SYSTEM};
use crate::value_at::ValueAt;
use crate::{Block, Project};

pub use crate::motion_pos::{
    from_json, only_iris, split_iris, stop_iris, to_json, MotionPos, IRIS,
};

/// 動かせる面の欄（`surface_edits` の項目のうち、連続に変えられる数。平面をまたいで補間できない `radius` は `c` で書く。
/// 円の開口の外の半径は [`APERTURE_MAX`]）
pub(crate) const FACE_FIELDS: [&str; 8] = [
    "c",
    "conic",
    "asph",
    "t",
    "semi",
    "mech",
    "chip",
    APERTURE_MAX,
];

/// 円の開口（面の欄 `aperture` の `circular`）の外の半径 `max` を指す、動きの面の欄の名前
pub(crate) const APERTURE_MAX: &str = "aperture_max";

/// 動きの役。同じ役の動きは 1 つだけ
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MotionRole {
    /// ズーム（先に当てる）
    Zoom,
    /// フォーカス（ズームの後に当てる）
    Focus,
}

/// 位置の数の意味
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MotionAxis {
    /// 焦点距離 [mm]（対数で補間）
    Efl,
    /// 近軸倍率（対数で補間）
    Pmag,
    /// 物体面から最初のブロックまで [mm]、null は無限遠（逆数で補間）。システムの `object_distance` も位置の値になる
    ObjectDistance,
    /// 決まった意味の無い数（そのまま補間）
    Free,
}

impl MotionAxis {
    /// 位置の数の後ろに付ける単位
    pub fn unit(self) -> &'static str {
        match self {
            MotionAxis::Efl | MotionAxis::ObjectDistance => " mm",
            MotionAxis::Pmag => "×",
            MotionAxis::Free => "",
        }
    }
}

/// 足す量の表
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MotionAdd {
    /// `at` の点ごと
    Line(Vec<f64>),
    /// もう 1 つの動きの位置（`over.at`）ごとの、`at` の点ごと
    Table(Vec<Vec<f64>>),
}

/// 足す量がもう 1 つの動きの位置で変わるときの、その動きと位置の並び
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MotionOver {
    /// もう 1 つの動き（ズーム）の名前
    pub motion: String,
    /// その動きの位置（増える順か減る順）。その動きの範囲を全部覆う
    pub at: Vec<Option<f64>>,
}

/// 動きの位置と状態の対応
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MotionMark {
    /// 位置
    pub at: Option<f64>,
    /// 状態の名前
    pub state: String,
}

/// 動き（[`Project::motions`]）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Motion {
    /// 名前（位置を選ぶときに書く。`iris` は絞りの位置の名前なので使えない）
    pub name: String,
    /// 役
    pub role: MotionRole,
    /// 位置の数の意味
    pub axis: MotionAxis,
    /// 表の点の位置（2 つ以上、増える順か減る順）
    pub at: Vec<Option<f64>>,
    /// その値にする量: 量の住所 → `at` の点ごとの値。住所はブロックの項目（`G2.shift`・`A3.t`）、システムの値
    /// （`object_distance` など。無限遠は null）、ブロックの面の欄（`Z:3.t`）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, Vec<Option<f64>>>,
    /// 今の値に足す量: 量の住所（ブロックの項目かシステムの値）→ `at` の点ごとの値。`over` があれば `over.at` ごとの行の並び
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub add: BTreeMap<String, MotionAdd>,
    /// 足す量がズームの位置で変わるとき（フォーカスの動きだけ）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<MotionOver>,
    /// 状態に当たる位置
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<MotionMark>,
}

/// 補間で横軸（と物体距離の値）にする数の取り方
#[derive(Clone, Copy, PartialEq)]
enum Scale {
    Plain,
    /// 対数
    Log,
    /// 逆数（無限遠は 0）
    Inverse,
}

impl Scale {
    /// v の、補間に使う数。使えない値なら None
    fn to(self, v: Option<f64>) -> Option<f64> {
        let x = match (self, v) {
            (Scale::Inverse, None) => return Some(0.0),
            (_, None) => return None,
            (Scale::Plain, Some(x)) => x,
            (Scale::Log, Some(x)) => x.abs().ln(),
            (Scale::Inverse, Some(x)) => 1.0 / x,
        };
        x.is_finite().then_some(x)
    }

    /// 値の補間の後で元の数に戻す
    fn back(self, x: f64) -> Option<f64> {
        match self {
            Scale::Inverse if x == 0.0 => None,
            Scale::Inverse => Some(1.0 / x),
            _ => Some(x),
        }
    }
}

impl MotionAxis {
    fn scale(self) -> Scale {
        match self {
            MotionAxis::Efl | MotionAxis::Pmag => Scale::Log,
            MotionAxis::ObjectDistance => Scale::Inverse,
            MotionAxis::Free => Scale::Plain,
        }
    }
}

/// 位置の表示
fn text(at: Option<f64>) -> String {
    at.map_or("∞".into(), |x| x.to_string())
}

/// 位置の並びの、補間に使う横軸の数。2 つ未満・使えない数・並びが増える順でも減る順でもなければ誤り
fn nodes(axis: MotionAxis, at: &[Option<f64>], what: &str) -> Result<Vec<f64>, String> {
    if at.len() < 2 {
        return Err(format!("{what} needs 2 or more positions"));
    }
    let bad = |v: &Option<f64>| format!("{what}: {} can't be a position here", text(*v));
    let x = (at.iter())
        .map(|v| axis.scale().to(*v).ok_or_else(|| bad(v)))
        .collect::<Result<Vec<_>, _>>()?;
    let sign = |v: &Option<f64>| v.is_some_and(|x| x < 0.0);
    if axis.scale() == Scale::Log && at.iter().any(|v| sign(v) != sign(&at[0])) {
        return Err(format!("{what}: the positions must have the same sign"));
    }
    if !(x.windows(2).all(|w| w[1] > w[0]) || x.windows(2).all(|w| w[1] < w[0])) {
        return Err(format!("{what} must be in order, without repeats"));
    }
    Ok(x)
}

/// 位置 at の横軸の数。範囲の外なら None。端の丸めの差は端とみる
fn locate(axis: MotionAxis, x: &[f64], ends: [Option<f64>; 2], at: Option<f64>) -> Option<f64> {
    let t = axis.scale().to(at)?;
    if axis.scale() == Scale::Log && (at? < 0.0) != (ends[0]? < 0.0) {
        return None;
    }
    let (a, b) = (x[0], x[x.len() - 1]);
    let (lo, hi) = (a.min(b), a.max(b));
    let slack = 1e-9 * (hi - lo);
    (t >= lo - slack && t <= hi + slack).then(|| t.clamp(lo, hi))
}

/// 点 (x, y) の間の t の値。x は増える順か減る順で、t はその範囲の中。点の上では点の値そのもの
fn between(x: &[f64], y: &[f64], t: f64) -> Option<f64> {
    if let Some(i) = x.iter().position(|v| *v == t) {
        return y.get(i).copied();
    }
    let (mut x, mut y) = (x.to_vec(), y.to_vec());
    if x[0] > x[x.len() - 1] {
        x.reverse();
        y.reverse();
    }
    Pchip::new(x, y)?.eval(t)
}

/// 値の表 v の、横軸 t の値（null は無限遠で、物体距離だけ）
fn value_between(at: &ValueAt, x: &[f64], v: &[Option<f64>], t: f64) -> Option<Option<f64>> {
    if let Some(i) = x.iter().position(|a| *a == t) {
        return v.get(i).copied();
    }
    let s = value_scale(at);
    let y: Option<Vec<f64>> = v.iter().map(|v| s.to(*v)).collect();
    between(x, &y?, t).map(|y| s.back(y))
}

fn is_object_distance(at: &ValueAt) -> bool {
    matches!(at, ValueAt::System(s) if s.system == "object_distance")
}

fn value_scale(at: &ValueAt) -> Scale {
    match is_object_distance(at) {
        true => Scale::Inverse,
        false => Scale::Plain,
    }
}

impl Motion {
    /// 位置 at の、表の始めを 0・終わりを 1 とした割合（補間の横軸で等間隔）。範囲の外なら None
    pub fn fraction(&self, at: Option<f64>) -> Option<f64> {
        let x = nodes(self.axis, &self.at, "at").ok()?;
        let t = locate(self.axis, &x, self.ends(), at)?;
        let (a, b) = (x[0], x[x.len() - 1]);
        Some((t - a) / (b - a))
    }

    /// 割合 f（0〜1）の位置（[`Motion::fraction`] の逆）
    pub fn at_fraction(&self, f: f64) -> Option<f64> {
        let [a, b] = self.ends();
        if f <= 0.0 {
            return a;
        }
        if f >= 1.0 {
            return b;
        }
        let s = self.axis.scale();
        let (x, y) = (s.to(a)?, s.to(b)?);
        let v = x + (y - x) * f;
        match s {
            Scale::Log => Some(v.exp().copysign(a?)),
            s => s.back(v),
        }
    }

    /// 表の両端の位置（書いた順）
    pub fn ends(&self) -> [Option<f64>; 2] {
        [
            self.at.first().copied().flatten(),
            self.at.last().copied().flatten(),
        ]
    }

    /// 始めから終わりまで、補間の横軸で等間隔の n 点（両端を含む）と、その間の印の位置（書いた順の向き）
    pub fn steps(&self, n: usize) -> Vec<Option<f64>> {
        let n = n.max(2);
        let mut at: Vec<(f64, Option<f64>)> = (self.marks.iter())
            .filter_map(|m| Some((self.fraction(m.at)?, m.at)))
            .collect();
        for i in 0..n {
            let f = i as f64 / (n - 1) as f64;
            // 印と重なる点は、印の数のほうを残す
            if !at.iter().any(|(g, _)| (f - g).abs() < 1e-6) {
                at.push((f, self.at_fraction(f)));
            }
        }
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        at.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-12);
        at.into_iter().map(|(_, at)| at).collect()
    }

    /// 状態 state の印の位置
    pub fn mark_of(&self, state: &str) -> Option<Option<f64>> {
        self.marks.iter().find(|m| m.state == state).map(|m| m.at)
    }

    /// 動かす量の住所（`values` と `add`。横軸が物体距離ならシステムの物体距離も）
    pub fn moves(&self) -> BTreeSet<&str> {
        let own = (self.axis == MotionAxis::ObjectDistance).then_some("object_distance");
        (self.values.keys().chain(self.add.keys()))
            .map(String::as_str)
            .chain(own)
            .collect()
    }

    /// 位置 at の横軸の数（`nodes` の数）。範囲の外なら誤り
    fn locate(&self, x: &[f64], at: Option<f64>) -> Result<f64, String> {
        let [a, b] = self.ends();
        locate(self.axis, x, [a, b], at)
            .ok_or_else(|| format!("{} is outside {} to {}", text(at), text(a), text(b)))
    }

    /// 自分だけで決まる書き方の誤り（住所の先は見ない）
    fn check(&self) -> Result<(), String> {
        let n = self.at.len();
        let x = nodes(self.axis, &self.at, "at")?;
        if self.moves().is_empty() {
            return Err("it moves nothing (write values or add)".into());
        }
        // 重なりは住所の文字で比べるので、同じ量の書き方は 1 つだけにする
        for k in self.values.keys().chain(self.add.keys()) {
            let one = k.parse::<ValueAt>()?.to_string();
            if *k != one {
                return Err(format!("the address {k:?} must be written as {one}"));
            }
        }
        for (k, v) in &self.values {
            let at: ValueAt = k.parse()?;
            if v.len() != n {
                return Err(format!("{k} has {} values for {n} positions", v.len()));
            }
            if self.add.contains_key(k) {
                return Err(format!("{k} is in both values and add"));
            }
            if is_object_distance(&at) && self.axis == MotionAxis::ObjectDistance {
                return Err(format!("{k} is already the position"));
            }
            if v.iter().any(|v| value_scale(&at).to(*v).is_none()) {
                return Err(format!("{k}: every value must be a finite number"));
            }
        }
        for (k, v) in &self.add {
            let at: ValueAt = k.parse()?;
            if matches!(at, ValueAt::Face(_)) {
                return Err(format!("{k}: a surface field can't be in add (use values)"));
            }
            if is_object_distance(&at) {
                return Err(format!("{k} can't be in add (use values)"));
            }
            let rows: Vec<&Vec<f64>> = match (v, &self.over) {
                (MotionAdd::Line(v), None) => vec![v],
                (MotionAdd::Table(t), Some(o)) if t.len() == o.at.len() => t.iter().collect(),
                (MotionAdd::Table(t), Some(o)) => {
                    let (a, b) = (t.len(), o.at.len());
                    return Err(format!("{k} has {a} rows for {b} positions in over"));
                }
                (MotionAdd::Line(_), Some(_)) => {
                    return Err(format!(
                        "{k}: with over, write one row per position of over"
                    ))
                }
                (MotionAdd::Table(_), None) => {
                    return Err(format!("{k}: rows need over (the motion the rows follow)"))
                }
            };
            for r in rows {
                if r.len() != n {
                    return Err(format!("{k} has {} values for {n} positions", r.len()));
                }
                if r.iter().any(|v| !v.is_finite()) {
                    return Err(format!("{k}: every value must be a finite number"));
                }
            }
        }
        if self.over.is_some() && self.add.is_empty() {
            return Err("over needs add".into());
        }
        for (i, m) in self.marks.iter().enumerate() {
            (self.locate(&x, m.at)).map_err(|e| format!("the mark of {}: {e}", m.state))?;
            if self.marks[..i].iter().any(|o| o.state == m.state) {
                return Err(format!("two marks for state {}", m.state));
            }
        }
        Ok(())
    }

    /// 位置 at での `values` の値（表の補間）
    pub fn values_at(&self, at: Option<f64>) -> Result<BTreeMap<String, Option<f64>>, String> {
        let x = nodes(self.axis, &self.at, "at")?;
        let t = self.locate(&x, at)?;
        (self.values.iter())
            .map(|(k, v)| {
                let v = value_between(&k.parse()?, &x, v, t)
                    .ok_or_else(|| format!("{k} can't be interpolated"))?;
                Ok((k.clone(), v))
            })
            .collect()
    }

    /// 位置 at で当てる値。over は `over` の動きの横軸の種類と位置
    fn at_position(
        &self,
        at: Option<f64>,
        over: Option<(&Motion, Option<f64>)>,
    ) -> Result<Vec<(ValueAt, Set)>, String> {
        let x = nodes(self.axis, &self.at, "at")?;
        let t = self.locate(&x, at)?;
        let gap = |k: &str| format!("{k} can't be interpolated");
        let mut out = Vec::new();
        if self.axis == MotionAxis::ObjectDistance {
            out.push(("object_distance".parse()?, Set::To(at)));
        }
        for (k, v) in self.values_at(at)? {
            out.push((k.parse()?, Set::To(v)));
        }
        for (k, v) in &self.add {
            let v = match (v, &self.over, over) {
                (MotionAdd::Line(v), ..) => between(&x, v, t),
                (MotionAdd::Table(rows), Some(o), Some((m, at))) => {
                    let ox = nodes(m.axis, &o.at, "over")?;
                    let ends = [o.at[0], o.at[o.at.len() - 1]];
                    let u = locate(m.axis, &ox, ends, at).ok_or_else(|| gap(k))?;
                    let row: Option<Vec<f64>> = rows.iter().map(|r| between(&x, r, t)).collect();
                    row.and_then(|r| between(&ox, &r, u))
                }
                _ => None,
            };
            out.push((k.parse()?, Set::Add(v.ok_or_else(|| gap(k))?)));
        }
        Ok(out)
    }
}

/// 量への当て方
enum Set {
    To(Option<f64>),
    Add(f64),
}

impl Set {
    /// 今の値 old からの新しい値（null にできるのは物体距離だけで、ここには来ない）
    fn value(&self, old: f64) -> f64 {
        match self {
            Set::To(v) => v.unwrap_or(f64::INFINITY),
            Set::Add(d) => old + d,
        }
    }
}

/// v の中の path の数を set の値にして、最上位の項目の名前と値を返す
fn put(mut v: Value, path: &str, set: &Set, fixed: &[&str]) -> Result<Map<String, Value>, String> {
    let top = path.split('/').next().unwrap_or(path);
    if fixed.contains(&top) {
        return Err(format!("{path} can't be changed"));
    }
    let slot = (v.pointer_mut(&format!("/{path}"))).ok_or_else(|| format!("no value {path}"))?;
    // 整数の項目（番号）は連続に変えられない
    let old = match slot {
        Value::Number(n) if n.is_f64() => n.as_f64().unwrap_or_default(),
        _ => return Err(format!("{path} is not a value that can change smoothly")),
    };
    *slot = Value::from(set.value(old));
    Ok(Map::from_iter([(top.to_string(), v[top].take())]))
}

impl Project {
    /// 名前 name の動き
    pub fn motion(&self, name: &str) -> Option<&Motion> {
        self.motions.iter().find(|m| m.name == name)
    }

    /// 動きの誤り: 名前・役の重なり、表の数と並び、無い量・数でない量、2 つの動きが取り合う量、`over` と印の先
    pub fn check_motions(&self) -> lensbench_core::Result<()> {
        for (i, m) in self.motions.iter().enumerate() {
            let err = |e: String| Error::Invalid(format!("motion {}: {e}", m.name));
            if m.name.is_empty() || m.name.trim() != m.name || m.name.contains(['=', ',']) {
                return Err(format!(
                    "motions: {:?} can't be a name (no spaces at the ends, no = and no comma)",
                    m.name
                )
                .into());
            }
            if m.name == IRIS {
                return Err(err("the name is kept for the aperture stop".into()));
            }
            for o in &self.motions[..i] {
                if o.name == m.name {
                    return Err(err("the name is used twice".into()));
                }
                if o.role == m.role {
                    return Err(err(format!("{} has the same role", o.name)));
                }
                // 先に当てる動きの値を、後の動きが黙って消さない
                let (first, last) = if o.role < m.role { (o, m) } else { (m, o) };
                let set = |k: &&str| !last.add.contains_key(*k);
                if let Some(k) = (last.moves().into_iter())
                    .filter(set)
                    .find(|k| first.moves().contains(k))
                {
                    return Err(err(format!("{k} is also moved by {}", o.name)));
                }
            }
            m.check().map_err(err)?;
            for k in m.moves() {
                self.check_moved(k, m.add.contains_key(k))
                    .map_err(|e| e.map_message(|e| format!("motion {}: {k}: {e}", m.name)))?;
            }
            if let Some(o) = &m.over {
                self.check_over(m, o).map_err(err)?;
            }
            for k in &m.marks {
                if !self.states.iter().any(|s| s.name == k.state) {
                    return Err(err(format!("a mark has no state {}", k.state))
                        .with_code(code::STATE_NOT_FOUND));
                }
            }
        }
        Ok(())
    }

    /// 動かす量 k があって、動かせる数か（add は今の値に足す）
    fn check_moved(&self, k: &str, add: bool) -> lensbench_core::Result<()> {
        let at: ValueAt = k.parse().map_err(|e: String| Error::Invalid(e))?;
        if let Some(b) = at.block() {
            let head = b.split('/').next().unwrap_or(b);
            let mut blocks = self.blocks.clone();
            let node = find_node_mut(&mut blocks, head).ok_or_else(|| {
                Error::Invalid(format!("no block {b}")).with_code(code::BLOCK_NOT_FOUND)
            })?;
            if head != b {
                if !matches!(node, NodeMut::Block(Block::Import { .. })) {
                    return Err(format!("block {head} isn't an import").into());
                }
                // 取り込んだファイルの中の値は、展開するまで読めない
                let nested = matches!(&at, ValueAt::Item(i) if i.item.contains('/'));
                if add || nested {
                    return Err("inside an import only whole values can be set".into());
                }
                return Ok(());
            }
        }
        match &at {
            ValueAt::Face(f) => {
                if !FACE_FIELDS.contains(&f.field.as_str()) {
                    let names = FACE_FIELDS.join(" ");
                    return Err(format!("the surface field must be one of {names}").into());
                }
                if (f.field == "asph") != f.index.is_some() {
                    return Err("write the coefficient as asph/0, asph/1, ...".into());
                }
                Ok(())
            }
            at if is_object_distance(at) => Ok(()),
            // 同じ値を書いてみる
            at => self.clone().set_moved("", at, &Set::Add(0.0)),
        }
    }

    /// `over` の先の動きがあり、その範囲を覆うか
    fn check_over(&self, m: &Motion, o: &MotionOver) -> Result<(), String> {
        let zoom = (self.motion(&o.motion))
            .filter(|z| z.role == MotionRole::Zoom && m.role == MotionRole::Focus)
            .ok_or("over must name a zoom motion, in a focus motion")?;
        let x = nodes(zoom.axis, &o.at, "over")?;
        let ends = [o.at[0], o.at[o.at.len() - 1]];
        for at in zoom.ends() {
            if locate(zoom.axis, &x, ends, at).is_none() {
                return Err(format!("over doesn't cover {} at {}", zoom.name, text(at)));
            }
        }
        Ok(())
    }

    /// 動きの位置 at を当てたプロジェクト。自分は状態を当てた後のもので、state はその状態（`over` の動きの位置を選んで
    /// いないときに、状態の印の位置を使う）。並びの順によらず、ズーム → フォーカスの順に当てる
    pub fn with_motions(
        &self,
        at: &[MotionPos],
        state: Option<&str>,
    ) -> lensbench_core::Result<Project> {
        let bad = |m: String| Error::Invalid(m).with_code(code::BAD_ARGUMENT);
        let mut chosen: Vec<(&Motion, Option<f64>)> = Vec::new();
        for p in at {
            let m = self.motion(&p.name).ok_or_else(|| {
                let names: Vec<&str> = self.motions.iter().map(|m| m.name.as_str()).collect();
                bad(match names.is_empty() {
                    true => format!("no motion {} (the project has no motions)", p.name),
                    false => format!("no motion {} ({})", p.name, names.join(", ")),
                })
            })?;
            if chosen.iter().any(|(o, _)| o.name == m.name) {
                return Err(bad(format!("motion {}: two positions", m.name)));
            }
            chosen.push((m, p.at));
        }
        chosen.sort_by_key(|(m, _)| m.role);
        let mut p = self.clone();
        for (m, at) in &chosen {
            let over = match &m.over {
                Some(o) => {
                    let z = self.motion(&o.motion);
                    let here = z.and_then(|z| {
                        let given = chosen.iter().find(|(c, _)| c.name == z.name).map(|c| c.1);
                        let state = state.and_then(|s| self.state_of(s));
                        Some((z, given.or_else(|| z.mark_of(&state?.name))?))
                    });
                    Some(here.ok_or_else(|| {
                        bad(format!(
                            "motion {}: a position of {} is needed too",
                            m.name, o.motion
                        ))
                    })?)
                }
                None => None,
            };
            let sets =
                (m.at_position(*at, over)).map_err(|e| bad(format!("motion {}: {e}", m.name)))?;
            for (to, set) in sets {
                p.set_moved(&m.name, &to, &set)
                    .map_err(|e| e.map_message(|e| format!("motion {}: {to}: {e}", m.name)))?;
            }
        }
        Ok(p)
    }

    /// 量 keys（住所）を外した動きの並び。動かす量の無くなった動きと、その動きに沿う（`over`）動きは外す
    pub fn motions_without(&self, keys: &BTreeSet<String>) -> Vec<Motion> {
        let mut gone = Vec::new();
        let mut out = self.motions.clone();
        out.retain_mut(|m| {
            m.values.retain(|k, _| !keys.contains(k));
            m.add.retain(|k, _| !keys.contains(k));
            if m.add.is_empty() {
                m.over = None;
            }
            let keep = !m.moves().is_empty();
            if !keep {
                gone.push(m.name.clone());
            }
            keep
        });
        out.retain(|m| m.over.as_ref().is_none_or(|o| !gone.contains(&o.motion)));
        out
    }

    /// 位置 at（[`Project::with_motions`] と同じ）で動きが決める量: 量の住所 → (動きの名前, 当てた値)。同じ量を 2 つの動きが
    /// 動かせば、後に当てる動きの名前。placed は at を当てたプロジェクト（足す量は、足した後の値をここから読む）
    pub fn moved_at(
        &self,
        at: &[MotionPos],
        placed: &Project,
    ) -> lensbench_core::Result<BTreeMap<String, (String, Option<f64>)>> {
        let mut chosen: Vec<(&Motion, Option<f64>)> = (at.iter())
            .filter_map(|p| Some((self.motion(&p.name)?, p.at)))
            .collect();
        chosen.sort_by_key(|(m, _)| m.role);
        let mut out = BTreeMap::new();
        for (m, at) in chosen {
            let table = m.values_at(at).map_err(Error::Invalid)?;
            for k in m.moves() {
                let v = match table.get(k) {
                    Some(v) => *v,
                    None if k == "object_distance" => at,
                    None => value_of(placed, &k.parse().map_err(Error::Invalid)?)?
                        .and_then(|v| v.as_f64()),
                };
                out.insert(k.to_string(), (m.name.clone(), v));
            }
        }
        Ok(out)
    }

    /// 動きの表の値を全部ごくわずかにずらしたプロジェクト。もとと展開して比べると、動きが決める面の値が分かる。
    /// ずらす幅は量ごとに変える（隣り合う群が同じだけ動くと、間の間隔の変化が打ち消し合う）
    pub fn with_nudged_motions(&self) -> Project {
        let nudge = |v: &mut f64, by: f64| *v += by * if *v == 0.0 { 1e-9 } else { *v * 1e-6 };
        let mut p = self.clone();
        let mut by = 1.0;
        let mut next = || {
            by += 0.37;
            by
        };
        for m in &mut p.motions {
            for v in m.values.values_mut() {
                let by = next();
                v.iter_mut().flatten().for_each(|v| nudge(v, by));
            }
            for v in m.add.values_mut() {
                let by = next();
                match v {
                    MotionAdd::Line(v) => v.iter_mut().for_each(|v| nudge(v, by)),
                    MotionAdd::Table(t) => t.iter_mut().flatten().for_each(|v| nudge(v, by)),
                }
            }
        }
        p
    }

    /// 動き name の量 to を set の値にする（面の欄は展開が当てる）
    fn set_moved(&mut self, name: &str, to: &ValueAt, set: &Set) -> lensbench_core::Result<()> {
        let cant = |k: &str| format!("{k} can't be changed");
        match to {
            ValueAt::System(_) if is_object_distance(to) => {
                if let Set::To(v) = set {
                    self.object_distance = *v;
                }
                Ok(())
            }
            ValueAt::System(_) => {
                // 大きい所は書き出さない
                let blocks = std::mem::take(&mut self.blocks);
                let states = std::mem::take(&mut self.states);
                let beams = std::mem::take(&mut self.beams);
                let motions = std::mem::take(&mut self.motions);
                // 読み書きしない項目は、書き直すと消える
                let turn = std::mem::take(&mut self.turn);
                let pending = self.pending_picks.take();
                let picked = std::mem::take(&mut self.picked);
                let r = owner_value(self, to, "")
                    .and_then(|(v, path)| Ok(put(v, path, set, &STATE_FIXED_SYSTEM)?))
                    .and_then(|m| patch(self, &m, &STATE_FIXED_SYSTEM, cant));
                self.blocks = blocks;
                self.states = states;
                self.beams = beams;
                self.motions = motions;
                self.turn = turn;
                self.pending_picks = pending;
                self.picked = picked;
                r
            }
            ValueAt::Item(i) if i.block.contains('/') => {
                let Set::To(v) = set else {
                    return Err("inside an import only whole values can be set".into());
                };
                let fields = Map::from_iter([(i.item.clone(), Value::from(*v))]);
                let set = BTreeMap::from([(i.block.clone(), fields)]);
                crate::state_picks::set_blocks(&mut self.blocks, &set)
            }
            ValueAt::Item(i) => {
                let node = find_node_mut(&mut self.blocks, &i.block);
                let full = |x: &dyn Fn() -> serde_json::Result<Value>| {
                    crate::defaults::writing_defaults(x).map_err(|e| e.to_string())
                };
                match node {
                    // 間隔と群の移動は書き出さずに変える（群は中のブロックを全部持つ）
                    Some(NodeMut::Block(Block::Air { t, .. })) if i.item == "t" => {
                        *t = set.value(*t);
                        Ok(())
                    }
                    Some(NodeMut::Block(Block::Group { shift, .. })) if i.item == "shift" => {
                        *shift = set.value(*shift);
                        Ok(())
                    }
                    Some(NodeMut::Block(b)) => {
                        let v = full(&|| serde_json::to_value(&*b))?;
                        patch(b, &put(v, &i.item, set, &STATE_FIXED)?, &STATE_FIXED, cant)
                    }
                    Some(NodeMut::ZmxGroup(g)) => {
                        let v = full(&|| serde_json::to_value(&*g))?;
                        patch(g, &put(v, &i.item, set, &STATE_FIXED)?, &STATE_FIXED, cant)
                    }
                    None => Err(Error::Invalid(format!("no block {}", i.block))
                        .with_code(code::BLOCK_NOT_FOUND)),
                }
            }
            ValueAt::Face(f) => {
                if let Set::To(Some(v)) = set {
                    self.picked.push(PickedFace {
                        by: format!("motion {name}"),
                        to: f.clone(),
                        value: Value::from(*v),
                    });
                }
                Ok(())
            }
        }
    }
}

/// 文書 v の動きの量の住所を f で直す（None はそのまま、Some(None) は無くなった量で表から外す）。動かす量の無くなった動きと、
/// その動きに沿う（`over`）動きは外す
pub(crate) fn map_moved(v: &mut Value, f: &dyn Fn(&str) -> Option<Option<String>>) {
    let Some(Value::Array(ms)) = v.get_mut("motions") else {
        return;
    };
    let mut gone: Vec<Value> = Vec::new();
    ms.retain_mut(|m| {
        let (mut had, mut left) = (0, 0);
        for k in ["values", "add"] {
            let Some(Value::Object(o)) = m.get_mut(k) else {
                continue;
            };
            had += o.len();
            for (name, x) in std::mem::take(o) {
                match f(&name) {
                    Some(Some(new)) => o.insert(new, x),
                    Some(None) => continue,
                    None => o.insert(name, x),
                };
            }
            left += o.len();
        }
        // 足す量が無くなれば、沿う動きも要らない
        if m["add"].as_object().is_none_or(Map::is_empty) {
            m.as_object_mut().map(|m| m.remove("over"));
        }
        let keep = left > 0 || had == 0;
        if !keep {
            gone.push(m["name"].clone());
        }
        keep
    });
    ms.retain(|m| m["over"].is_null() || !gone.contains(&m["over"]["motion"]));
}

/// 文書 v の動きの印を、状態の名前の変わり方 f で直す（None は消えた状態で、印を外す）
pub(crate) fn map_marks(v: &mut Value, f: &dyn Fn(&str) -> Option<String>) {
    for m in crate::refs::arr_mut(v, "motions") {
        if let Some(Value::Array(a)) = m.get_mut("marks") {
            a.retain_mut(|k| match k["state"].as_str().map(f) {
                Some(Some(s)) => {
                    k["state"] = Value::from(s);
                    true
                }
                Some(None) => false,
                None => true,
            });
        }
    }
}
