//! 動き（[`crate::motions`]）と絞りの位置の並び: コマンドライン・serve・Python の書き方と、組んだ系の絞り。文書は変えない

use lensbench_core::error::code;
use lensbench_core::iris::{self, Stopped};
use lensbench_core::{Error, System};
use serde_json::{Map, Value};

/// 絞りの位置の名前（位置は F 値。プロジェクトに何も書かなくても、どの系でも使える）
pub const IRIS: &str = "iris";

/// 動き 1 つの位置
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MotionPos {
    /// 動きの名前（絞りは [`IRIS`]）
    pub name: String,
    /// 位置。None は無限遠（物体距離で動かすフォーカス）
    pub at: Option<f64>,
}

fn bad(m: String) -> Error {
    Error::Invalid(m).with_code(code::BAD_ARGUMENT)
}

/// `名前=位置`（コマンドラインの書き方）
impl std::fmt::Display for MotionPos {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.at {
            Some(x) => write!(f, "{}={x}", self.name),
            None => write!(f, "{}=inf", self.name),
        }
    }
}

impl std::str::FromStr for MotionPos {
    type Err = String;

    /// `名前=位置`（位置は数か inf）
    fn from_str(t: &str) -> Result<Self, String> {
        let form = || format!("{t}: a position is NAME=VALUE (such as iris=5.6)");
        let (name, v) = t.split_once('=').ok_or_else(form)?;
        let (name, v) = (name.trim(), v.trim());
        let x: f64 = v.parse().map_err(|_| form())?;
        if name.is_empty() || x.is_nan() || x == f64::NEG_INFINITY {
            return Err(form());
        }
        Ok(MotionPos {
            name: name.into(),
            at: x.is_finite().then_some(x),
        })
    }
}

/// serve・Python の書き方 {"iris": 5.6, "focus": null} を並びに
pub fn from_json(v: &Value) -> Result<Vec<MotionPos>, String> {
    let form = || {
        "at must be an object of motion names and positions (a number, or null for infinity), such as {\"iris\": 5.6}".to_string()
    };
    match v {
        Value::Null => Ok(Vec::new()),
        Value::Object(m) => m
            .iter()
            .map(|(k, v)| {
                let at = match v {
                    Value::Null => None,
                    v => Some(v.as_f64().ok_or_else(form)?),
                };
                Ok(MotionPos {
                    name: k.clone(),
                    at,
                })
            })
            .collect(),
        _ => Err(form()),
    }
}

/// [`from_json`] の逆
pub fn to_json(at: &[MotionPos]) -> Value {
    let m: Map<String, Value> = at
        .iter()
        .map(|p| (p.name.clone(), serde_json::json!(p.at)))
        .collect();
    Value::Object(m)
}

/// 位置の並びを、プロジェクトの動きの位置と絞りの F 値に分ける。同じ名前が 2 つあれば誤り
pub fn split_iris(at: &[MotionPos]) -> Result<(Vec<MotionPos>, Option<f64>), Error> {
    let mut moves: Vec<MotionPos> = Vec::new();
    let mut f = None;
    for (i, p) in at.iter().enumerate() {
        if at[..i].iter().any(|q| q.name == p.name) {
            return Err(bad(format!("two positions are given for {}", p.name)));
        }
        if p.name == IRIS {
            f = Some(p.at.ok_or_else(|| bad("the iris position must be an F-number".into()))?);
        } else {
            moves.push(p.clone());
        }
    }
    Ok((moves, f))
}

/// 組んだ系 s を F 値 f まで絞り、注意を notes に足す
pub fn stop_iris(s: &mut System, f: f64, notes: &mut Vec<String>) -> Result<Stopped, Error> {
    let r = iris::stop_down(s, f)?;
    if r.clamped {
        notes.push(format!(
            "the iris is fully open at F/{:.4}, so F/{f} is not reached",
            r.open
        ));
    }
    notes.extend(r.notes.iter().cloned());
    Ok(r)
}

/// 位置を当てられないファイル（.zmx・系ファイル）に、プロジェクトの動きの位置が与えられていれば誤り
pub fn only_iris(moves: &[MotionPos]) -> Result<(), Error> {
    match moves.first() {
        Some(p) => Err(bad(format!(
            "motion {}: only project files have motions (the iris works with every system)",
            p.name
        ))),
        None => Ok(()),
    }
}

impl crate::Project {
    /// 状態 state を当てたプロジェクトに、動きの位置 moves（絞りを除く。[`split_iris`]）を当てたもの。空ならそのまま
    pub fn with_positions(
        self,
        moves: &[MotionPos],
        state: Option<&str>,
    ) -> Result<crate::Project, Error> {
        if moves.is_empty() {
            return Ok(self);
        }
        self.with_motions(moves, state)
    }
}
