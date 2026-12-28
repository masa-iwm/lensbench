//! 系に入らないが文書と一緒に保存する設定（実行の設定・解析の設定・レポートの並び・見るパラメータ・ボードの解析のカードと
//! 比べる相手）。保存した・開いたときの物を覚えて比べ、保存していない変更の印に数える。カードの並び・大きさ・見せ方と、
//! レイアウトに重ねる物は、見て回っただけで変わるので数えない

use lensbench_project::report_layout::ReportLayout;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::kept_cards::{drop_defaults, KeptCards, Specs};
use super::sets::{Sets, SetsRef, KINDS};

/// 保存した・開いたときの設定
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Extras {
    pub sets: Sets,
    /// 実行で回す解析の設定（`design.analyses`。無ければ None）
    pub anas: Option<Value>,
    /// 文書のレポートの並び（`design.report`）
    pub report: Option<ReportLayout>,
    /// 見るパラメータ（`gui.board.params`）
    pub params: Vec<String>,
    /// 解析のカードと比べる相手（`gui.board` の `cards`・`spaces`・`compare`）
    pub cards: KeptCards,
}

/// 今の設定を借りた物
#[derive(Clone, Copy)]
pub struct ExtrasRef<'a> {
    pub sets: SetsRef<'a>,
    pub anas: Option<&'a Value>,
    pub report: Option<&'a ReportLayout>,
    pub params: &'a [String],
    pub cards: &'a KeptCards,
}

impl ExtrasRef<'_> {
    pub fn to_extras(&self) -> Extras {
        Extras {
            sets: self.sets.to_sets(),
            anas: self.anas.cloned(),
            report: self.report.cloned(),
            params: self.params.to_vec(),
            cards: self.cards.clone(),
        }
    }
}

impl Extras {
    pub fn view(&self) -> ExtrasRef<'_> {
        ExtrasRef {
            sets: self.sets.view(),
            anas: self.anas.as_ref(),
            report: self.report.as_ref(),
            params: &self.params,
            cards: &self.cards,
        }
    }

    /// 今の設定 `now` が、覚えた物から変わっているか。毎フレーム呼ぶ。足す前の名前を書く欄と、手で既定に戻した値は
    /// 数えない。`args` は解析の引数の一覧（違う所があるときだけ聞く）
    pub fn changed(&self, now: ExtrasRef<'_>, args: &dyn Fn(&str) -> Specs) -> bool {
        self.params != now.params
            || self.report.as_ref() != now.report
            || self.anas.as_ref() != now.anas
                && plain(self.anas.as_ref(), args) != plain(now.anas, args)
            || self.cards != *now.cards
            || self.sets.changed(now.sets) && !same_saved(self.sets.view(), now.sets)
    }

    /// 画面が面の番号の名前をブロックの名前に直して `was` から `now` になった。利用者の変更でないので、`was` のとき
    /// 変わっていなかった設定は `now` を覚え直す
    pub fn renamed(&mut self, was: &Extras, now: Extras) {
        if !self.sets.changed(was.sets.view()) {
            self.sets = now.sets;
        }
        if self.anas == was.anas {
            self.anas = now.anas;
        }
        if self.report == was.report {
            self.report = now.report;
        }
        if self.params == was.params {
            self.params = now.params;
        }
        if self.cards == was.cards {
            self.cards = now.cards;
        }
    }
}

/// 保存する形が、どの種類も同じ（使えない字のある種類は、字が違えば違う）
fn same_saved(a: SetsRef<'_>, b: SetsRef<'_>) -> bool {
    (KINDS.into_iter()).all(|k| matches!((a.saved(k), b.saved(k)), (Ok(x), Ok(y)) if x == y))
}

/// 解析の設定 `v`（種類の名前 → 設定）から、既定と同じ値と、空になった種類を除いた物
fn plain(v: Option<&Value>, args: &dyn Fn(&str) -> Specs) -> Map<String, Value> {
    let mut all = v.and_then(Value::as_object).cloned().unwrap_or_default();
    for (k, v) in &mut all {
        if let Some(m) = v.as_object_mut() {
            drop_defaults(m, &args(k));
        }
    }
    all.retain(|_, v| v.as_object().is_none_or(|m| !m.is_empty()));
    all
}

/// 設定 `x` を保存する `design` の形に（使えない字のある種類は入れない）
pub fn design(x: ExtrasRef<'_>) -> Map<String, Value> {
    let mut v = x.sets.design();
    v.extend(x.anas.map(|a| ("analyses".to_owned(), a.clone())));
    v.extend(x.report.map(|l| ("report".to_owned(), l.to_value())));
    v
}
