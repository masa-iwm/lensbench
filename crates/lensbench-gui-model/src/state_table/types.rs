//! 表の編集のうち視野・開口の種類の変更: 値を同じ光になるように換算する（serve の `change_type` に頼む）。
//!
//! 1 度の編集（貼り付け・何列かまとめて替える）で替える種類を全部まとめて頼み、返った操作を当ててから、表の編集をそのまま当てる。
//! 換算できた種類の編集はもう同じ種類なので何も変えず、一緒に貼った値は換算した値を置き換える。換算できなかった種類だけ、
//! 種類だけが替わる

use std::collections::{BTreeMap, BTreeSet};

use lensbench_core::system::{ApertureKind, FieldKind};
use lensbench_docedit::sysset::Choice;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::doc_ops::DocOp;
use lensbench_project::Project;
use serde_json::{json, Value};

use super::{Item, McEdit, SysQ, Val};
use crate::sys_fields::{left_text, notes_of, type_told};

/// 種類を替える編集の、serve への頼み
#[derive(Debug, Clone, PartialEq)]
pub struct TypeEdits {
    /// 頼み（`{"changes": […]}`）
    pub params: Value,
    /// 替える状態の名前（None は基本）。頼みの並びの順
    at: Vec<Option<String>>,
}

/// 種類を替えた後の知らせ（表の下の行に出す）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TypesSaid {
    lines: Vec<String>,
    /// 換算できなかった所・残った表がある
    pub bad: bool,
}

/// 状態ごとの今の種類
struct Now<'a> {
    p: &'a Project,
    at: BTreeMap<Option<String>, (FieldKind, ApertureKind)>,
}

impl Now<'_> {
    fn of(&mut self, st: Option<&str>) -> Option<(FieldKind, ApertureKind)> {
        let key = st.map(str::to_owned);
        if let Some(k) = self.at.get(&key) {
            return Some(*k);
        }
        let k = match st {
            Some(n) => {
                let p = self.p.with_state(n).ok()?;
                (p.fields.kind, p.aperture.kind)
            }
            None => (self.p.fields.kind, self.p.aperture.kind),
        };
        self.at.insert(key, k);
        Some(k)
    }
}

impl TypeEdits {
    /// 編集 edits が種類を替えるなら、その頼み。条件で定める視野には換算する値が無いので入れない
    pub fn of(p: &Project, edits: &[McEdit]) -> Option<TypeEdits> {
        let mut now = Now {
            p,
            at: BTreeMap::new(),
        };
        let (mut list, mut at) = (Vec::new(), Vec::new());
        // この編集で替える基本の種類
        let mut base = now.of(None)?;
        let mut differs = false;
        let mut fields = |st: Option<&str>, k: FieldKind, now: &mut Now| {
            let Some((was, _)) = now.of(st) else { return };
            if [was, k].contains(&FieldKind::Solve) {
                return;
            }
            differs |= was != k;
            list.push(json!({"state": st, "fields": k}));
            at.push(st.map(str::to_owned));
        };
        let mut apertures = Vec::new();
        for e in edits {
            match e {
                McEdit::Set(Item::Sys(SysQ::FieldType), st, Val::Choice(i, _)) => {
                    let k = *FieldKind::ALL.get(*i)?;
                    fields(st.as_deref(), k, &mut now);
                    if st.is_none() {
                        base.0 = k;
                    }
                }
                // 基本の種類に戻す。視野の値は状態に残る
                McEdit::Clear(Item::Sys(SysQ::FieldType), n) => fields(Some(n), base.0, &mut now),
                McEdit::RemoveRows(rows) if rows.contains(&Item::Sys(SysQ::FieldType)) => {
                    for s in &p.states {
                        fields(Some(&s.name), base.0, &mut now);
                    }
                }
                McEdit::Pick(Item::Sys(SysQ::FieldType), n, Some((src, ..)))
                    if src.row.is_empty() =>
                {
                    let from = (!src.from.is_empty()).then_some(src.from.as_str());
                    let k = match from {
                        None => Some(base.0),
                        Some(_) => now.of(from).map(|k| k.0),
                    };
                    if let Some(k) = k {
                        fields(Some(n), k, &mut now);
                    }
                }
                McEdit::Set(Item::Sys(SysQ::ApType), st, Val::Choice(i, _)) => {
                    apertures.push((st.clone(), *ApertureKind::ALL.get(*i)?));
                }
                _ => {}
            }
        }
        for (st, k) in apertures {
            let Some((_, was)) = now.of(st.as_deref()) else {
                continue;
            };
            differs |= was != k;
            list.push(json!({"state": st, "aperture": k}));
            at.push(st);
        }
        differs.then(|| TypeEdits {
            params: json!({ "changes": list }),
            at,
        })
    }

    /// 返事 v の操作と知らせ
    pub fn done(&self, v: &Value) -> Result<(Vec<DocOp>, TypesSaid), String> {
        let ops = serde_json::from_value(v["ops"].clone()).map_err(|e| e.to_string())?;
        let list = v["changes"].as_array().map_or(&[][..], Vec::as_slice);
        let asked = self.params["changes"].as_array().into_iter().flatten();
        let mut said = TypesSaid::default();
        let (mut left, mut told, mut notes) = (BTreeSet::new(), Vec::new(), Vec::new());
        for ((st, q), r) in self.at.iter().zip(asked).zip(list) {
            if let Some(why) = r["error"].as_str() {
                said.fail(st, &lensbench_core::i18n::tr(why));
                continue;
            }
            told.extend(type_told(q, r).map(|t| (name(st), t)));
            for n in notes_of(r) {
                if !notes.contains(&n) {
                    notes.push(n);
                }
            }
            let l = r["left"].as_array().into_iter().flatten();
            left.extend(l.filter_map(|k| Some(k.as_str()?.to_owned())));
        }
        match &mut told[..] {
            [] => {}
            [(_, t)] => said.lines.push(std::mem::take(t)),
            l => {
                let names: BTreeSet<&str> = l.iter().map(|x| x.0.as_str()).collect();
                let names = names.into_iter().collect::<Vec<_>>().join(", ");
                said.lines.push(trf(
                    "The values were converted so that the light stays the same: {}",
                    &[&names],
                ));
            }
        }
        said.lines.extend(notes);
        if !left.is_empty() {
            said.bad = true;
            said.lines.push(left_text(&left));
        }
        Ok((ops, said))
    }

    /// 理由 why で、どれも頼めなかったときの知らせ
    pub fn failed(&self, why: &str) -> TypesSaid {
        let mut said = TypesSaid::default();
        let names: BTreeSet<String> = self.at.iter().map(name).collect();
        let names = names.into_iter().collect::<Vec<_>>().join(", ");
        said.not_converted(&names, why);
        said
    }
}

impl TypesSaid {
    fn fail(&mut self, st: &Option<String>, why: &str) {
        self.not_converted(&name(st), why);
    }

    fn not_converted(&mut self, names: &str, why: &str) {
        self.bad = true;
        self.lines.push(trf(
            "The type was changed without converting the values ({}): {}",
            &[&names, &why],
        ));
    }

    /// 下の行に出す 1 つの文
    pub fn text(&self) -> String {
        self.lines.join(" / ")
    }
}

/// 列の名前（None は基本）
fn name(st: &Option<String>) -> String {
    st.clone().unwrap_or_else(|| tr("Base").to_owned())
}
