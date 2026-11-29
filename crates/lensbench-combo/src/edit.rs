//! 組合せの書き換え（[`Edit`]）: 組合せの保存の形の上の「場所と新しい値」の並び。GUI の欄は描いた後に変わった所だけを
//! 書き換えとして出し、serve の `combo_edit` も同じ形で受ける。
//! 書き換えは組合せの保存の形（`gui.combo` と同じ JSON）の上の「場所と新しい値」の並びなので、記録して後から
//! 同じ文書に流し直せる

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::combo::Combo;

/// 組合せの保存の形の中の場所の 1 段: 鍵か並びの番号
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Seg {
    Key(String),
    Index(usize),
}

/// 1 か所の書き換え: 場所と新しい値（None は鍵を消す）
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Op {
    pub path: Vec<Seg>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

/// 組合せの欄の値の書き換え（変わった所だけ。いちばん深い所で値を替え、並びの長さが変わればその並びごと替える）
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edit {
    pub ops: Vec<Op>,
}

impl Edit {
    /// a から b への書き換え（同じなら None）
    pub fn between(a: &Combo, b: &Combo) -> Option<Edit> {
        if a == b {
            return None;
        }
        let (va, vb) = (to_value(a), to_value(b));
        let mut ops = Vec::new();
        diff(&va, &vb, &mut Vec::new(), &mut ops);
        (!ops.is_empty()).then_some(Edit { ops })
    }

    /// 組合せに当てる（場所が無い・形が合わないときは何も変えずに誤りを返す）
    pub fn apply(&self, c: &mut Combo) -> Result<(), String> {
        let mut v = to_value(c);
        for op in &self.ops {
            put(&mut v, &op.path, op.value.clone())?;
        }
        *c = serde_json::from_value(v).map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// 組合せの保存の形（`gui.combo` と同じ）
fn to_value(c: &Combo) -> Value {
    serde_json::to_value(c).unwrap_or(Value::Null)
}

fn diff(a: &Value, b: &Value, path: &mut Vec<Seg>, ops: &mut Vec<Op>) {
    if a == b {
        return;
    }
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, va) in x {
                path.push(Seg::Key(k.clone()));
                match y.get(k) {
                    Some(vb) => diff(va, vb, path, ops),
                    None => ops.push(Op {
                        path: path.clone(),
                        value: None,
                    }),
                }
                path.pop();
            }
            for (k, vb) in y.iter().filter(|(k, _)| !x.contains_key(*k)) {
                path.push(Seg::Key(k.clone()));
                ops.push(Op {
                    path: path.clone(),
                    value: Some(vb.clone()),
                });
                path.pop();
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (va, vb)) in x.iter().zip(y).enumerate() {
                path.push(Seg::Index(i));
                diff(va, vb, path, ops);
                path.pop();
            }
        }
        _ => ops.push(Op {
            path: path.clone(),
            value: Some(b.clone()),
        }),
    }
}

/// path の所を value にする（None は鍵を消す）。途中の場所が無ければ誤り
fn put(root: &mut Value, path: &[Seg], value: Option<Value>) -> Result<(), String> {
    let Some((last, head)) = path.split_last() else {
        return match value {
            Some(v) => {
                *root = v;
                Ok(())
            }
            None => Err("cannot remove the whole document".into()),
        };
    };
    let mut cur = root;
    for s in head {
        cur = match (s, cur) {
            (Seg::Key(k), Value::Object(m)) => m.get_mut(k),
            (Seg::Index(i), Value::Array(v)) => v.get_mut(*i),
            _ => None,
        }
        .ok_or_else(|| format!("no place {}", show(path)))?;
    }
    match (last, cur, value) {
        (Seg::Key(k), Value::Object(m), Some(v)) => {
            m.insert(k.clone(), v);
        }
        (Seg::Key(k), Value::Object(m), None) => {
            m.remove(k);
        }
        (Seg::Index(i), Value::Array(a), Some(v)) if *i < a.len() => a[*i] = v,
        _ => return Err(format!("no place {}", show(path))),
    }
    Ok(())
}

fn show(path: &[Seg]) -> String {
    path.iter()
        .map(|s| match s {
            Seg::Key(k) => format!("/{k}"),
            Seg::Index(i) => format!("/{i}"),
        })
        .collect()
}
