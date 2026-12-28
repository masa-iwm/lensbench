//! 系に入らないが文書と一緒に保存する設定（実行の設定・解析の設定・レポートの並び・見るパラメータ）。保存した・開いた
//! ときの物を覚えて比べ、保存していない変更の印に数える。解析のカードの並びと見せ方・比べる相手・レイアウトに重ねる物は、
//! 見て回っただけで変わるので数えない

use lensbench_project::report_layout::ReportLayout;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::sets::{Sets, SetsRef};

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
}

/// 今の設定を借りた物
#[derive(Clone, Copy)]
pub struct ExtrasRef<'a> {
    pub sets: SetsRef<'a>,
    pub anas: Option<&'a Value>,
    pub report: Option<&'a ReportLayout>,
    pub params: &'a [String],
}

impl ExtrasRef<'_> {
    pub fn to_extras(&self) -> Extras {
        Extras {
            sets: self.sets.to_sets(),
            anas: self.anas.cloned(),
            report: self.report.cloned(),
            params: self.params.to_vec(),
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
        }
    }

    /// 今の設定 `now` が、覚えた物から変わっているか。毎フレーム呼ぶ。足す前の名前を書く欄は数えない
    pub fn changed(&self, now: ExtrasRef<'_>) -> bool {
        self.params != now.params
            || self.report.as_ref() != now.report
            || self.anas.as_ref() != now.anas
            || self.sets.changed(now.sets)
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
    }
}

/// 設定 `x` を保存する `design` の形に（使えない字のある種類は入れない）
pub fn design(x: ExtrasRef<'_>) -> Map<String, Value> {
    let mut v = x.sets.design();
    v.extend(x.anas.map(|a| ("analyses".to_owned(), a.clone())));
    v.extend(x.report.map(|l| ("report".to_owned(), l.to_value())));
    v
}
