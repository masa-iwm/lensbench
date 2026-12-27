//! プロジェクトの `design` の、読めなかった設定。画面は既定の値になるか、欄に使えない字が入るので、そのことを知らせ、保存する
//! ときに元の値をファイルに残す

use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::report_layout::ReportLayout;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::sets::{Sets, KINDS};
use lensbench_docedit::runs::RunKind;

/// 開いた（保存した）`design` と、その中の読めなかった項目
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Unread {
    items: Vec<Item>,
    /// ファイルの `design`
    file: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq)]
struct Item {
    /// `design` の鍵と、解析の設定ならその中の解析の名前
    at: (&'static str, Option<String>),
    how: How,
    why: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum How {
    /// 読めないので、画面は既定の値
    Default,
    /// 欄に読んだが、使えない値がある（欄で直せる）
    Fields,
    /// 知らない名前の解析
    Unknown,
}

impl Unread {
    /// `design` を読んで、読めない項目を集める
    pub fn of(design: &Value) -> Unread {
        Self::of_with(design, |_, _| Ok(()))
    }

    /// 同じ。解析の設定を欄に読む画面では、`ana` が種類 k の設定の欄に使えない値があるかを言う
    pub fn of_with(design: &Value, ana: impl Fn(RunKind, &Value) -> Result<(), String>) -> Unread {
        let mut items = Vec::new();
        let mut look = |at, how, r: Result<(), String>| {
            if let Err(why) = r {
                items.push(Item { at, how, why });
            }
        };
        let mut s = Sets::default();
        for k in KINDS {
            let Some(v) = design.get(k.name()) else {
                continue;
            };
            let at = (k.name(), None);
            match s.load(k, v) {
                Ok(()) => look(at, How::Fields, s.view().saved(k).map(drop)),
                e => look(at, How::Default, e),
            }
        }
        let object = |v: &Value| match v.is_object() {
            true => Ok(()),
            false => Err(tr("Not a JSON object").to_owned()),
        };
        if let Some(a) = design.get("analyses") {
            look(("analyses", None), How::Default, object(a));
            for (name, v) in a.as_object().into_iter().flatten() {
                let at = ("analyses", Some(name.clone()));
                let mut kinds = RunKind::ALL.into_iter().filter(|k| k.is_analysis());
                match (kinds.find(|k| k.name() == name), object(v)) {
                    (None, _) => look(at, How::Unknown, Err(String::new())),
                    (Some(k), Ok(())) => look(at, How::Fields, ana(k, v)),
                    (_, e) => look(at, How::Default, e),
                }
            }
        }
        if let Some(v) = design.get("report") {
            let r = ReportLayout::from_value(v);
            let r = r.map(drop).map_err(|e| e.to_string());
            look(("report", None), How::Default, r);
        }
        Unread {
            items,
            file: design.as_object().cloned().unwrap_or_default(),
        }
    }

    /// 保存する `design` に、読めなかった項目と、欄に使えない値があって書けない種類（`stuck`）を、ファイルの値で足す
    /// （画面で設定し直した項目は、画面の値のまま）
    pub fn fill(&self, design: &mut Map<String, Value>, stuck: impl Fn(RunKind) -> bool) {
        let kinds = RunKind::ALL.into_iter().filter(|k| stuck(*k));
        let kinds = kinds.map(|k| match k.is_analysis() {
            true => ("analyses", Some(k.name())),
            false => (k.name(), None),
        });
        let items = self.items.iter().filter(|i| i.how != How::Fields);
        for (key, sub) in items.map(|i| (i.at.0, i.at.1.as_deref())).chain(kinds) {
            let Some(raw) = self.file.get(key) else {
                continue;
            };
            let Some(sub) = sub else {
                design.entry(key).or_insert_with(|| raw.clone());
                continue;
            };
            let Some(raw) = raw.get(sub) else {
                continue;
            };
            let all = design.entry(key).or_insert_with(|| Map::new().into());
            if let Some(m) = all.as_object_mut() {
                m.entry(sub).or_insert_with(|| raw.clone());
            }
        }
    }

    /// 知らせの文（項目ごと）
    pub fn texts(&self) -> Vec<String> {
        let one = |i: &Item| {
            let at = match &i.at {
                (k, None) => format!("design.{k}"),
                (k, Some(s)) => format!("design.{k}.{s}"),
            };
            let why = lensbench_core::i18n::tr(&i.why);
            match i.how {
                How::Default => trf(
                    "{} can't be read ({}). The defaults are shown, and the file keeps its own values until you change these settings",
                    &[&at, &why],
                ),
                How::Fields => trf(
                    "{} has a value that can't be used ({}). The file keeps its own values until you correct it in the settings",
                    &[&at, &why],
                ),
                How::Unknown => trf(
                    "{} is not an analysis known here. The file keeps it as it is",
                    &[&at],
                ),
            }
        };
        self.items.iter().map(one).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// 欄に使えない値があって種類 `k` の設定を保存に書けないことの知らせ。`design` は書いた `design`（前の設定が残っていれば
/// 入っている。[`Unread::fill`]）
pub fn not_saved(k: RunKind, why: &str, design: &Value) -> String {
    let kept = match k.is_analysis() {
        true => design["analyses"].get(k.name()),
        false => design.get(k.name()),
    };
    let what: [&dyn std::fmt::Display; 2] = [&super::sets::settings_label(k), &why];
    match kept {
        Some(_) => trf(
            "{}: not saved because a value can't be used ({}). The file keeps the settings it had",
            &what,
        ),
        None => trf(
            "{}: not saved because a value can't be used ({}). The file has no settings for it",
            &what,
        ),
    }
}

/// 設定 `raw` を欄に読んだときに、黙って落とした物が無いか。`raw` は設定の型 `T` で読めないのに、欄から作り直した `now` が
/// 同じ誤りにならないなら、読めない所を落としている（`now` を作れないか同じ誤りなら、使えない値は欄に残っている）
pub(super) fn nothing_dropped<T: DeserializeOwned>(
    raw: &Value,
    now: Result<Value, String>,
) -> Result<(), String> {
    let mut raw = raw.clone();
    if let Some(m) = raw.as_object_mut() {
        // エディタの検査用（保存するときに付け直す）
        m.remove("$schema");
    }
    let read = |v: &Value| lensbench_design::dls_spec::read::<T>(v).map_err(|e| e.to_string());
    let Ok(now) = now else {
        return Ok(());
    };
    let same = |raw: &Value, now: &Value| match (read(raw), read(now)) {
        (Err(e), Err(n)) if e == n => Ok(()),
        (r, _) => r.map(drop),
    };
    same(&raw, &now)?;
    // 欄に残した誤りの陰で、ほかの鍵が落ちていないか（鍵を 1 つずつ読める型だけ）
    if read(&Value::Object(Map::new())).is_err() {
        return Ok(());
    }
    for (k, v) in raw.as_object().into_iter().flatten() {
        let one = |v: Option<&Value>| {
            Value::Object(v.map(|v| (k.clone(), v.clone())).into_iter().collect())
        };
        same(&one(Some(v)), &one(now.get(k)))?;
    }
    Ok(())
}
