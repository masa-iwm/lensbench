//! 視野・開口の種類を、ほかの状態と動きの表の値と一緒に替える（serve の `change_type` に頼む）。
//!
//! 欄だけを換算すると、ほかの状態と動きの表の数が新しい種類の値として読まれ、15° が 15 mm になる。値を換算するには状態と
//! 動きの位置ごとに系を組むので、serve に頼んで返った文書の操作を当てる。頼めなかったら、これまでどおり欄だけを替え
//! （視野の点は [`super::follow_fields`]）、換算していない所を知らせる

use std::collections::BTreeSet;

use lensbench_core::system::{ApertureKind, FieldKind};
use lensbench_core::text::fmt_sig;
use lensbench_docedit::sysset::{ApertureField, Choice};
use lensbench_gui_base::i18n::{n_, tr, trf};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::Project;
use serde_json::{json, Map, Value};

use super::field_kind::told;
use super::{notes_of, SysForm};

/// 替える種類（前と後）
#[derive(Debug, Clone, Copy, PartialEq)]
enum To {
    Fields(FieldKind, FieldKind),
    Aperture(ApertureKind, ApertureKind),
}

/// 返事を待っている間の文
pub const CONVERTING: &str = n_("Converting the values of all states and motions…");

/// serve の `change_type` への頼み
#[derive(Debug, Clone, PartialEq)]
pub struct TypeRequest {
    pub params: Value,
    to: To,
}

/// 種類を替えた後に欄の下に出すもの
#[derive(Debug, Clone, PartialEq)]
pub struct TypeNote {
    to: To,
    lines: Vec<String>,
    left: BTreeSet<String>,
}

/// 欄を was から now に変えたのが種類の変更で、serve に頼む物なら、その頼み。`own` は、その状態だけの値を変えているときの
/// 状態の名前。視野は、ほかの状態も動きも無ければ欄の換算で足りる。条件で定める視野には換算する値が無い
pub fn type_request(
    p: &Project,
    own: Option<&str>,
    was: &SysForm,
    now: &SysForm,
) -> Option<TypeRequest> {
    let mut q = Map::new();
    let to = if was.field_kind != now.field_kind {
        let plain = ![was.field_kind, now.field_kind].contains(&FieldKind::Solve);
        if !plain || (p.states.is_empty() && p.motions.is_empty()) {
            return None;
        }
        q.insert("fields".into(), json!(now.field_kind.key()));
        To::Fields(was.field_kind, now.field_kind)
    } else if was.aperture != now.aperture {
        q.insert("aperture".into(), json!(now.aperture));
        To::Aperture(was.aperture, now.aperture)
    } else {
        return None;
    };
    if let Some(n) = own {
        q.insert("state".into(), json!(n));
    }
    let params = Value::Object(q);
    Some(TypeRequest { params, to })
}

impl TypeRequest {
    /// 開口の種類か（false は視野の種類）
    pub fn on_aperture(&self) -> bool {
        matches!(self.to, To::Aperture(..))
    }

    /// 返事 v の操作を当てた後の知らせ
    pub fn done(&self, v: &Value) -> TypeNote {
        let said = converted(self.to, v);
        let left = v["left"].as_array().into_iter().flatten();
        TypeNote {
            to: self.to,
            lines: said.into_iter().chain(notes_of(v)).collect(),
            left: left.filter_map(|k| Some(k.as_str()?.to_owned())).collect(),
        }
    }

    /// 理由 why で頼めず、文書 p の欄だけを替えたときの知らせ
    pub fn failed(&self, p: &Project, why: &str) -> TypeNote {
        let top = match self.to {
            To::Fields(..) => "fields",
            To::Aperture(..) => "aperture",
        };
        let mut lines = vec![trf(
            "The values could not be converted for all states and motions: {}",
            &[&why],
        )];
        let own = p.states.iter().filter(|s| s.system.contains_key(top));
        let own: Vec<&str> = own.map(|s| s.name.as_str()).collect();
        if !own.is_empty() {
            lines.push(trf(
                "The states with their own values keep the previous type: {}",
                &[&own.join(", ")],
            ));
        }
        let keys = p.motions.iter().flat_map(|m| m.moves());
        // 絞りの面の半径の表は、開口の種類が変わっても同じ意味
        let left = keys.filter(|k| k.split('/').next() == Some(top));
        TypeNote {
            to: self.to,
            lines,
            left: left.map(|k| k.to_string()).collect(),
        }
    }
}

/// 返事 v の前後の値（`from`・`to`）を言う文
fn converted(kinds: To, v: &Value) -> Option<String> {
    let list = |k: &str| {
        let l = v[k].as_array().into_iter().flatten();
        l.filter_map(Value::as_f64).collect::<Vec<_>>()
    };
    let (from, to) = (list("from"), list("to"));
    match kinds {
        To::Fields(a, b) => {
            let points = |l: &[f64]| l.as_chunks::<2>().0.to_vec();
            told(&points(&from), &points(&to), (a, b))
        }
        To::Aperture(a, b) => match (&from[..], &to[..]) {
            (&[x], &[y]) => Some(trf(
                "The aperture was converted so that the light stays the same ({} → {})",
                &[&size(a, x), &size(b, y)],
            )),
            _ => None,
        },
    }
}

/// まとめた頼みの中の変更 q（`{state, fields | aperture}`）への答え r を言う文。もうその種類だったなら None
pub(crate) fn type_told(q: &Value, r: &Value) -> Option<String> {
    fn kind<T: serde::de::DeserializeOwned>(v: &Value) -> Option<T> {
        serde_json::from_value(v.clone()).ok()
    }
    let kinds = match q.get("fields") {
        Some(k) => To::Fields(kind(&r["was"])?, kind(k)?),
        None => To::Aperture(kind(&r["was"])?, kind(&q["aperture"])?),
    };
    converted(kinds, r)
}

/// 換算できずに動きの表に残った量 left の注意
pub(crate) fn left_text(left: &BTreeSet<String>) -> String {
    let names: Vec<&str> = left.iter().map(String::as_str).collect();
    trf(
        "The tables of the motions still hold values of the previous type, which no longer give the same light: {}",
        &[&names.join(", ")],
    )
}

impl TypeNote {
    /// 今の欄 f に出す行。種類をさらに変えたら（元に戻すも）出さない
    fn now(&self, f: &SysForm) -> bool {
        match self.to {
            To::Fields(_, k) => f.field_kind == k,
            To::Aperture(_, k) => f.aperture == k,
        }
    }

    /// 開口の欄の下に出すか（false は視野の種類の欄の下）
    pub fn on_aperture(&self) -> bool {
        matches!(self.to, To::Aperture(..))
    }

    pub fn shown(&self, f: &SysForm) -> &[String] {
        if self.now(f) {
            &self.lines
        } else {
            &[]
        }
    }

    /// 文書 p の動きの表に残っている、前の種類の値のままの量と、その注意
    pub fn left(&self, p: &Project, f: &SysForm) -> Option<(BTreeSet<String>, String)> {
        if self.left.is_empty() {
            return None;
        }
        let has = |k: &&String| p.motions.iter().any(|m| m.moves().iter().any(|x| x == *k));
        let left: BTreeSet<String> = self.left.iter().filter(has).cloned().collect();
        if left.is_empty() || !self.now(f) {
            return None;
        }
        let text = left_text(&left);
        Some((left, text))
    }
}

/// 残った量 `left` を動きの表から外すボタンの名前
pub fn remove_label() -> &'static str {
    tr("Remove them from the tables")
}

/// 残った量 `left` を動きの表から外す操作
pub fn remove_left(p: &Project, left: &BTreeSet<String>) -> DocOp {
    let motions = json!(p.motions_without(left));
    DocOp::SetProject {
        fields: Map::from_iter([("motions".to_owned(), motions)]),
        rows: None,
    }
}

fn size(k: ApertureKind, x: f64) -> String {
    let x = fmt_sig(x, 4);
    match k {
        // 絞りの半径
        ApertureKind::Float => trf("stop radius {} mm", &[&x]),
        k => format!("{} {x} {}", k.label(), k.unit())
            .trim_end()
            .to_owned(),
    }
}
