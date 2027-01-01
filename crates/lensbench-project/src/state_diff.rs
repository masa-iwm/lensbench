//! 状態の間（と基本）で違う量（[`Source::state_diff`]）: 状態の値から動き（[`crate::motions`]）の表を作る元。連続に
//! 変えられる数は状態ごとの値に、ほかの違い（ガラス・品・面の数など）は住所の並びにする

use std::collections::{BTreeMap, BTreeSet};

use lensbench_core::error::{code, Error};
use serde_json::Value;

use crate::motions::{APERTURE_MAX, FACE_FIELDS};
use crate::open::{OpenSpec, Source};
use crate::state_picks::{face_value, shown_face, value_of};
use crate::value_at::{FaceAt, ItemAt, SystemAt, ValueAt};
use crate::Project;

/// 状態で違う量
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StateDiff {
    /// 量の住所 → 状態ごとの値（渡した状態の順。null は無限遠の物体距離）。どの状態でも同じで基本とだけ違う量も入れる
    pub values: BTreeMap<String, Vec<Option<f64>>>,
    /// 状態の間で違うが、連続に変えられない量の住所
    pub stuck: Vec<String>,
    /// どの状態でも同じで基本とだけ違う、連続に変えられない量の住所
    pub base_only: Vec<String>,
}

impl StateDiff {
    /// 住所 at の、状態ごとの値 v（最後は基本）を分ける。None は無い項目
    fn sort(&mut self, at: ValueAt, v: &[Option<&Value>]) {
        let states = &v[..v.len() - 1];
        if v.iter().all(|x| *x == v[0]) {
            return;
        }
        let is_distance = matches!(&at, ValueAt::System(s) if s.system == "object_distance");
        let number = |x: &Option<&Value>| match x {
            Some(Value::Number(n)) if n.is_f64() => Some(n.as_f64()),
            Some(Value::Null) if is_distance => Some(None),
            _ => None,
        };
        // 基本に無くても、状態の値がそろえば足りる
        if let Some(n) = states.iter().map(number).collect::<Option<Vec<_>>>() {
            if v[states.len()].is_none_or(|b| number(&Some(b)).is_some()) {
                self.values.insert(at.to_string(), n);
                return;
            }
        }
        // 同じ形の入れ子は中へ
        let Some(keys) = same_keys(v) else {
            let list = match states.iter().all(|x| *x == states[0]) {
                true => &mut self.base_only,
                false => &mut self.stuck,
            };
            list.push(at.to_string());
            return;
        };
        for k in keys {
            let inner: Vec<Option<&Value>> = v
                .iter()
                .map(|x| {
                    x.and_then(|x| match x {
                        Value::Array(a) => a.get(k.parse::<usize>().ok()?),
                        x => x.get(&k),
                    })
                })
                .collect();
            let mut at = at.clone();
            match &mut at {
                ValueAt::Item(i) => i.item = format!("{}/{k}", i.item),
                ValueAt::System(s) => s.system = format!("{}/{k}", s.system),
                ValueAt::Face(_) => {}
            }
            self.sort(at, &inner);
        }
    }
}

/// 値が全部、同じ鍵の object か同じ長さの並びなら、その鍵（並びは番号）
fn same_keys(v: &[Option<&Value>]) -> Option<Vec<String>> {
    let keys = |x: &Option<&Value>| match x {
        Some(Value::Object(o)) => Some((true, o.keys().cloned().collect::<Vec<_>>())),
        Some(Value::Array(a)) => Some((false, (0..a.len()).map(|i| i.to_string()).collect())),
        _ => None,
    };
    let first = keys(&v[0])?;
    (v.iter().all(|x| keys(x).as_ref() == Some(&first))).then_some(first.1)
}

/// 面の上書きの並び v の、面の欄の住所を out に足す。座標ブレークの上書きがあれば、その項目の住所を返す
fn edited(block: &str, v: Option<&Value>, out: &mut BTreeSet<(usize, String)>) -> Vec<String> {
    let mut other = Vec::new();
    for e in v.and_then(Value::as_array).into_iter().flatten() {
        let (Some(j), Some(set)) = (e["surface"].as_u64(), e["set"].as_object()) else {
            other.push(format!("{block}.surface_edits"));
            continue;
        };
        for (k, v) in set {
            // 面の誤差は、効くか・大きさの値・倍率・角度だけが欄
            if let ("figure_error", Some(o)) = (k.as_str(), v.as_object()) {
                for (part, v) in o {
                    let value = v.as_object().is_some_and(|s| s.keys().eq(["value"]));
                    if matches!(part.as_str(), "on" | "scale" | "angle") || part == "size" && value
                    {
                        out.insert((j as usize, format!("figure_error_{part}")));
                    } else {
                        other.push(format!("{block}:{j}.figure_error.{part}"));
                    }
                }
                continue;
            }
            if k == "figure_error" {
                other.push(format!("{block}:{j}.figure_error"));
                continue;
            }
            // Zernike の項は、係数の並びと正規化半径だけが欄（[`crate::state_picks`]）
            let inside = v.as_object().filter(|_| k == "zernike");
            for part in inside.into_iter().flat_map(|o| o.keys()) {
                match part.as_str() {
                    "coef" | "norm" => {
                        out.insert((j as usize, format!("zernike_{part}")));
                    }
                    _ => other.push(format!("{block}:{j}.zernike.{part}")),
                }
            }
            if inside.is_none() {
                out.insert((j as usize, k.clone()));
            }
        }
    }
    other
}

impl Source {
    /// 状態 names と基本を比べた、違う量。面の欄（面の上書き・ピックアップ）は状態ごとに展開して読む
    pub fn state_diff(&self, o: &OpenSpec, names: &[String]) -> lensbench_core::Result<StateDiff> {
        let mut out = StateDiff::default();
        let Some(p) = self.project() else {
            return Err(Error::Invalid("only a project file has states".into()));
        };
        let states = names
            .iter()
            .map(|n| {
                (p.states.iter().find(|s| s.name == *n)).ok_or_else(|| {
                    Error::Invalid(format!("no state {n}")).with_code(code::STATE_NOT_FOUND)
                })
            })
            .collect::<lensbench_core::Result<Vec<_>>>()?;
        let mut docs = (names.iter())
            .map(|n| p.with_state(n))
            .collect::<lensbench_core::Result<Vec<_>>>()?;
        for d in &mut docs {
            self.settle(o, d)?;
        }
        docs.push(p.clone());

        // 状態が書く行だけが違いうる
        let mut system: BTreeSet<&str> = BTreeSet::new();
        let mut items: BTreeSet<(&str, &str)> = BTreeSet::new();
        let mut faces: BTreeSet<(String, usize, String)> = BTreeSet::new();
        fn top(x: &str) -> &str {
            x.split('/').next().unwrap_or(x)
        }
        for (n, s) in states.iter().enumerate() {
            system.extend(s.system.keys().map(String::as_str));
            for (id, set) in &s.set {
                items.extend(set.keys().map(|k| (id.as_str(), k.as_str())));
            }
            for k in &s.picks {
                match &k.to {
                    ValueAt::System(x) => {
                        system.insert(top(&x.system));
                    }
                    ValueAt::Item(x) => {
                        items.insert((&x.block, top(&x.item)));
                    }
                    ValueAt::Face(x) => {
                        // 欄は、状態の系で光が当たる順の番号で比べる
                        let surface = match crate::turn_edits::turned_by(p, s, &x.block) {
                            true => shown_face(&self.expand_doc(o, &docs[n])?, x),
                            false => Some(x.surface),
                        };
                        faces.extend(surface.map(|i| (x.block.clone(), i, x.field.clone())));
                    }
                }
            }
        }
        for k in system {
            let at = ValueAt::System(SystemAt { system: k.into() });
            let v = read(&docs, &at)?;
            out.sort(at, &refs(&v));
        }
        for (id, k) in items {
            let at = ValueAt::Item(ItemAt {
                block: id.into(),
                item: k.into(),
            });
            // 取り込んだファイルの中の値は、状態の書いた値だけが分かる
            if id.contains('/') {
                let get = |s: &&crate::State| s.set.get(id).and_then(|m| m.get(k)).map(as_float);
                let mut v: Vec<Option<Value>> = states.iter().map(get).collect();
                v.push(None);
                let here = refs(&v);
                match here[..states.len()].iter().all(Option::is_some) {
                    true => out.sort(at, &here),
                    false => out.stuck.push(at.to_string()),
                }
                continue;
            }
            let v = read(&docs, &at)?;
            if k != "surface_edits" {
                out.sort(at, &refs(&v));
                continue;
            }
            if v.iter().all(|x| *x == v[0]) {
                continue;
            }
            let mut set = BTreeSet::new();
            let other: BTreeSet<String> = (v.iter())
                .flat_map(|v| edited(id, v.as_ref(), &mut set))
                .collect();
            out.stuck.extend(other);
            faces.extend(set.into_iter().map(|(j, k)| (id.to_string(), j, k)));
        }
        if !faces.is_empty() {
            self.face_diff(o, &docs, faces, &mut out)?;
        }
        Ok(out)
    }

    /// 面の欄 faces（ブロック・面・欄）の、docs（最後は基本）を展開した値の違い
    fn face_diff(
        &self,
        o: &OpenSpec,
        docs: &[Project],
        faces: BTreeSet<(String, usize, String)>,
        out: &mut StateDiff,
    ) -> lensbench_core::Result<()> {
        let xs = (docs.iter())
            .map(|d| self.expand_doc(o, d))
            .collect::<lensbench_core::Result<Vec<_>>>()?;
        // 半径は平面をまたげるように曲率で
        let faces: BTreeSet<_> = (faces.into_iter())
            .map(|(b, j, k)| (b, j, if k == "radius" { "c".into() } else { k }))
            .collect();
        for (block, surface, field) in faces {
            let at = |index| FaceAt {
                block: block.clone(),
                surface,
                field: field.clone(),
                index,
            };
            let whole = (xs.iter())
                .map(|x| face_value(x, &at(None)))
                .collect::<lensbench_core::Result<Vec<_>>>()?;
            if whole.iter().all(|v| *v == whole[0]) {
                continue;
            }
            if field == "asph" {
                // 短い並びの残りは 0
                let len = |v: &Option<Value>| v.as_ref()?.as_array().map(Vec::len);
                let n = whole.iter().filter_map(len).max().unwrap_or(0);
                for i in 0..n {
                    let v: Vec<Option<Value>> = (whole.iter())
                        .map(|v| {
                            let x = v.as_ref().and_then(|v| v.get(i)).and_then(Value::as_f64);
                            Some(Value::from(x.unwrap_or(0.0)))
                        })
                        .collect();
                    out.sort(ValueAt::Face(at(Some(i))), &refs(&v));
                }
                continue;
            }
            if let Some(v) = circles(&whole).filter(|_| field == "aperture") {
                let to = FaceAt {
                    field: APERTURE_MAX.into(),
                    ..at(None)
                };
                out.sort(ValueAt::Face(to), &refs(&v));
                continue;
            }
            let v: Vec<Option<Value>> = whole.iter().map(|v| v.as_ref().map(as_float)).collect();
            if FACE_FIELDS.contains(&field.as_str()) {
                out.sort(ValueAt::Face(at(None)), &refs(&v));
            } else {
                let same = v[..v.len() - 1].iter().all(|x| *x == v[0]);
                let list = if same {
                    &mut out.base_only
                } else {
                    &mut out.stuck
                };
                list.push(ValueAt::Face(at(None)).to_string());
            }
        }
        Ok(())
    }
}

impl Source {
    /// 状態を当てた後のプロジェクト p の、動きの量 at（住所の文字の形）の今の値。取り込んだファイルの中の値と、無い量は None
    /// （物体距離の無限遠は Some(None)）
    pub fn moved_values(
        &self,
        o: &OpenSpec,
        p: &Project,
        at: &[&str],
    ) -> lensbench_core::Result<Vec<Option<Option<f64>>>> {
        let at = (at.iter())
            .map(|k| k.parse::<ValueAt>().map_err(Error::Invalid))
            .collect::<lensbench_core::Result<Vec<_>>>()?;
        // 面の欄があるときだけ展開する
        let x = match at.iter().any(|a| matches!(a, ValueAt::Face(_))) {
            true => Some(self.expand_doc(o, p)?),
            false => None,
        };
        (at.iter())
            .map(|a| {
                let v = match (a, &x) {
                    (ValueAt::Face(f), Some(x)) if f.field == APERTURE_MAX => {
                        let whole = FaceAt {
                            field: "aperture".into(),
                            ..f.clone()
                        };
                        face_value(x, &whole)?.map(|v| v["max"].clone())
                    }
                    (ValueAt::Face(f), Some(x)) => face_value(x, f)?,
                    (a, _) if a.block().is_some_and(|b| b.contains('/')) => None,
                    (a, _) => value_of(p, a)?,
                };
                Ok(v.and_then(|v| match v {
                    Value::Null => Some(None),
                    v => v.as_f64().map(Some),
                }))
            })
            .collect()
    }
}

/// 開口 v が全部、外の半径だけが違う円なら、その半径
fn circles(v: &[Option<Value>]) -> Option<Vec<Option<Value>>> {
    let split = |v: &Option<Value>| {
        let mut v = v.clone().filter(|v| v["type"] == "circular")?;
        let max = v["max"].take().as_f64()?;
        Some((v, Some(Value::from(max))))
    };
    let all = v.iter().map(split).collect::<Option<Vec<_>>>()?;
    let same = all.iter().all(|x| x.0 == all[0].0);
    same.then(|| all.into_iter().map(|x| x.1).collect())
}

/// 整数で書いた数も実数に（面の欄・取り込みの中の値は型を通っていない）
fn as_float(v: &Value) -> Value {
    match v {
        Value::Number(n) => n.as_f64().map_or(Value::Null, Value::from),
        v => v.clone(),
    }
}

fn read(docs: &[Project], at: &ValueAt) -> lensbench_core::Result<Vec<Option<Value>>> {
    docs.iter().map(|d| value_of(d, at)).collect()
}

fn refs(v: &[Option<Value>]) -> Vec<Option<&Value>> {
    v.iter().map(Option::as_ref).collect()
}
