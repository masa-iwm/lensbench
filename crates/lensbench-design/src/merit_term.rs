//! 評価関数の 1 つの項を、要求・設定を読む段で型にしたもの（[`MeritTerm`]）。共通のキー `weight`・`config`・
//! `min`・`max` を外して [`TermSpec`] を読む。構成の番号の範囲と、系を見て決まること（目標が 1 つの値の項か、
//! マクロ・プラグインの準備）は項を作るとき（[`crate::merit::term_of`]）に確かめる。
//! JSON の形は今までどおり（書き出すと同じ形に戻る。省いたキーは null）

use lensbench_optim::Side;
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::term_spec::{CommentSpec, TermSpec, ZplmSpec};

/// 評価関数の 1 つの項
#[derive(Debug, Clone, PartialEq)]
pub struct MeritTerm {
    /// 種類（小文字の `type`。誤りの文に使う）
    pub ty: String,
    /// 種類ごとのキー
    pub spec: TermSpec,
    /// 重み（既定 1）
    pub weight: f64,
    /// 構成の番号（1 始まり。範囲は項を作るときに確かめる）。省けば 1
    pub config: Option<u64>,
    /// 目標の向き（`min`・`max` で書いたら Min・Max。値は spec の target）
    pub side: Side,
}

/// コメントの行（`{"type": "comment", "text": ...}`）か。項の並びを読むときに飛ばす（番号は飛ばさずに数える）
pub fn is_comment(v: &Value) -> bool {
    v.get("type")
        .and_then(Value::as_str)
        .is_some_and(|t| t.eq_ignore_ascii_case("comment"))
}

/// 種類の名前（[`TermSpec`] の `type`）
const TYPES: [&str; 33] = [
    "spot",
    "wavefront",
    "mtf",
    "paraxial",
    "ray",
    "centroid",
    "opd",
    "zernike",
    "coupling",
    "thickness",
    "surface",
    "volume",
    "tsag",
    "bfs",
    "local_curv",
    "cardinal",
    "dispersion",
    "fnum",
    "seidel",
    "distortion",
    "energy",
    "strehl",
    "param",
    "illum",
    "longitudinal",
    "lateral_color",
    "semi",
    "zplm",
    "plugin",
    "calc",
    "spread",
    "diff",
    "comment",
];

impl MeritTerm {
    /// 項の JSON を読む。コメントの行は中を確かめない（評価関数に入らない）
    pub fn from_value(v: &Value) -> Result<MeritTerm, String> {
        if is_comment(v) {
            return Ok(MeritTerm {
                ty: "comment".into(),
                spec: TermSpec::Comment(CommentSpec {
                    text: v.get("text").and_then(Value::as_str).map(str::to_string),
                }),
                weight: 1.0,
                config: None,
                side: Side::Eq,
            });
        }
        let mut m = v
            .as_object()
            .ok_or_else(|| format!("a term is an object {{\"type\": ...}} ({v})"))?
            .clone();
        m.retain(|_, x| !x.is_null());
        // 片側の条件: "min"（値 ≥ min）・"max"（値 ≤ max）は target の代わりに書く
        let mut side = Side::Eq;
        for (k, sd) in [("min", Side::Min), ("max", Side::Max)] {
            if let Some(b) = m.remove(k) {
                if side != Side::Eq || m.contains_key("target") {
                    return Err("exactly one of target, min and max".into());
                }
                m.insert("target".into(), b);
                side = sd;
            }
        }
        let weight = match m.remove("weight") {
            None => 1.0,
            Some(v) => {
                let k = "weight";
                v.as_f64()
                    .ok_or_else(|| format!("{k} must be a number ({v})"))?
            }
        };
        let config = match m.remove("config") {
            None => None,
            Some(c) => Some(
                c.as_u64()
                    .ok_or_else(|| format!("config must be an integer 1 or more ({c})"))?,
            ),
        };
        if let Some(Value::String(t)) = m.get_mut("type") {
            *t = t.to_ascii_lowercase();
        }
        let ty = m
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if ty.is_empty() {
            return Err("no type".into());
        }
        if !TYPES.contains(&ty.as_str()) {
            return Err(format!("type {ty} (one of {})", TYPES.join(", ")));
        }
        if side != Side::Eq && ["spot", "wavefront", "zplm", "plugin"].contains(&ty.as_str()) {
            return Err(format!(
                "{ty} terms can't use min or max (only terms with a single target value)"
            ));
        }
        let spec: TermSpec =
            serde_json::from_value(Value::Object(m)).map_err(|e| format!("{ty} term: {e}"))?;
        Ok(MeritTerm {
            ty,
            spec,
            weight,
            config,
            side,
        })
    }

    /// 項の並びを読む（配列か 1 つの項。誤りには何番目の項か（1 始まり、コメントの行も数える）を付ける）
    pub fn list(v: &Value) -> Result<Vec<MeritTerm>, String> {
        match v {
            Value::Null => Ok(Vec::new()),
            Value::Array(a) => a
                .iter()
                .enumerate()
                .map(|(i, t)| MeritTerm::from_value(t).map_err(|e| format!("term {}: {e}", i + 1)))
                .collect(),
            _ => Ok(vec![MeritTerm::from_value(v)?]),
        }
    }

    /// コメントの行
    pub fn is_comment(&self) -> bool {
        matches!(self.spec, TermSpec::Comment(_))
    }

    /// 項の JSON（読んだ形に戻す。片側の条件は min・max）
    pub fn to_value(&self) -> Value {
        let mut v = serde_json::to_value(&self.spec).unwrap_or(Value::Null);
        strip_nulls(&mut v);
        if let Value::Object(o) = &mut v {
            if self.is_comment() {
                return v;
            }
            if self.weight != 1.0 {
                o.insert("weight".into(), self.weight.into());
            }
            if let Some(c) = self.config {
                o.insert("config".into(), c.into());
            }
            let key = match self.side {
                Side::Eq => None,
                Side::Min => Some("min"),
                Side::Max => Some("max"),
            };
            // 片側の条件だけ target を min・max に移す（target の項は target のまま）
            if let Some(k) = key {
                if let Some(t) = o.remove("target") {
                    o.insert(k.into(), t);
                }
            }
        }
        v
    }

    /// zplm の項（spread・diff の中の項も）のファイルのパスを f で置き換える。fixed なら既定の場所
    /// （LENSBENCH_MACROS・今のフォルダ）を探さない（`default_dirs: false`）。serve が要求のファイルを限るときに使う
    pub fn map_zplm_paths<E>(
        &mut self,
        fixed: bool,
        f: &mut dyn FnMut(&str) -> Result<String, E>,
    ) -> Result<(), E> {
        map_spec(&mut self.spec, fixed, f)
    }
}

/// 省いたキー（null）を中の項（spread・diff・calc の term）まで外す。配列の中の null はそのまま。
/// plugin の項（`"type": "plugin"`）の `args`・`inputs` は利用者が書いた値なので、中の null も残す
fn strip_nulls(v: &mut Value) {
    match v {
        Value::Object(o) => {
            o.retain(|_, x| !x.is_null());
            let plugin = o.get("type").and_then(Value::as_str) == Some("plugin");
            for (k, x) in o.iter_mut() {
                if !(plugin && (k == "args" || k == "inputs")) {
                    strip_nulls(x);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(strip_nulls),
        _ => {}
    }
}

fn map_spec<E>(
    s: &mut TermSpec,
    fixed: bool,
    f: &mut dyn FnMut(&str) -> Result<String, E>,
) -> Result<(), E> {
    match s {
        TermSpec::Spread(x) => map_spec(&mut x.term, fixed, f),
        TermSpec::Diff(x) => map_spec(&mut x.term, fixed, f),
        TermSpec::Zplm(z) => map_zplm(z, fixed, f),
        _ => Ok(()),
    }
}

fn map_zplm<E>(
    z: &mut ZplmSpec,
    fixed: bool,
    f: &mut dyn FnMut(&str) -> Result<String, E>,
) -> Result<(), E> {
    if let Some(p) = &z.file {
        z.file = Some(f(p)?);
    }
    if let Some(ds) = &mut z.macro_dirs {
        for d in ds.iter_mut() {
            *d = f(d)?;
        }
    }
    if fixed {
        z.default_dirs = Some(false);
    }
    Ok(())
}

impl<'de> Deserialize<'de> for MeritTerm {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        MeritTerm::from_value(&v).map_err(serde::de::Error::custom)
    }
}

impl Serialize for MeritTerm {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.to_value().serialize(s)
    }
}

impl JsonSchema for MeritTerm {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "MeritTerm".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        // 項の形は `terms.schema.json`（共通のキーも足したもの）が決める。ここは何でも通す
        schemars::Schema::from(true)
    }
}

/// 項の並び（配列か 1 つの項、null は空）を読む serde の口。誤りには何番目の項かを付ける
pub fn seq<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<MeritTerm>, D::Error> {
    let v = Value::deserialize(d)?;
    MeritTerm::list(&v).map_err(serde::de::Error::custom)
}

/// 省ける項の並び（[`seq`] の Option 版。null・省略は None）
pub fn opt_seq<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<MeritTerm>>, D::Error> {
    let v = Value::deserialize(d)?;
    if v.is_null() {
        return Ok(None);
    }
    MeritTerm::list(&v)
        .map(Some)
        .map_err(serde::de::Error::custom)
}
