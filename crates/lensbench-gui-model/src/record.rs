//! 操作の記録と流し直しの中身: 文書に起きた変更を順に覚えたファイルの形（[`Record`]）、記録中の様子（[`Recording`]）、
//! 流し直しを進めてよいかの決まり（[`Replay`]）。ファイルは版つき（[`VERSION`]）で、読むときは今の版だけを読み、違う版は
//! 理由を出して読まない。記録を始めたときの文書も持ち、流し直す前に今の文書をそこへ戻す（[`Record::start_ops`]）。
//!
//! 文書は、頼んだ操作でなく起きた変更を書き換え（[`Rec::Edit`]）として残す。文書を変えない操作は、ほかの [`Rec`] で残す

use crate::lens_data;
use lensbench_docedit::doc_open;
use lensbench_gui_base::i18n::{tr, trf};
use lensbench_project::doc_ops::{self, DocOp};
use lensbench_project::Project;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// 記録のファイルの種類の名前
pub const FORMAT: &str = "lensbench-gui-ops";
/// 記録のファイルの今の版。前の版は読まない（版 3: 文書の変更を組合せの道でなく、serve の `doc_edit` と同じ文書の
/// 操作で残す。記録を始めたときの文書もプロジェクトの形）
pub const VERSION: u32 = 4;

/// 記録した 1 つの操作（ファイルの `ops` の 1 行。`op` で種類を分ける）
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Rec {
    /// 文書に起きた変更（文書の操作、serve の `doc_edit` と同じ）
    Edit {
        ops: Vec<DocOp>,
    },
    /// 元に戻す（back）・やり直す（組合せを変えなかったときだけ）
    Undo {
        back: bool,
        steps: usize,
    },
    /// 見るパラメータを足す・外す（値を変えるのは文書の変更なので [`Rec::Edit`]）
    AddParam {
        param: String,
    },
    RemoveParam {
        index: usize,
    },
    /// マルチコンフィグの次・前（back）の構成（組合せを変えなかったときだけ）
    CycleConfig {
        back: bool,
    },
    /// 今の組合せで系を作る
    Build,
    /// 面の表の編集（組合せを変えなかったとき、つまり開いた系だけ）
    LensData {
        act: lens_data::Act,
    },
}

/// 記録のファイル
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub format: String,
    pub version: u32,
    /// 記録を始めたときの文書（プロジェクトの JSON。組合せでない系を開いていたときは None）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Value>,
    pub ops: Vec<Rec>,
}

impl Record {
    /// 今の文書（正のプロジェクト。組合せが空なら None）から始める
    pub fn new(start: Option<&Project>) -> Record {
        Record {
            format: FORMAT.into(),
            version: VERSION,
            start: start.and_then(|p| serde_json::to_value(p).ok()),
            ops: Vec::new(),
        }
    }

    /// ファイルの中身を読む（今の版以下）
    pub fn read(text: &str) -> Result<Record, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if v["format"] != json!(FORMAT) {
            return Err(tr("This is not a file of recorded operations").into());
        }
        let ver = v["version"].as_u64().unwrap_or(0);
        if ver < VERSION as u64 {
            return Err(trf(
                "Recorded operations of version {} can't be read (this build reads version {})",
                &[&ver.to_string(), &VERSION.to_string()],
            ));
        }
        if ver > VERSION as u64 {
            return Err(trf(
                "Recorded operations of version {} can't be read (this build reads up to version {})",
                &[&ver.to_string(), &VERSION.to_string()],
            ));
        }
        serde_json::from_value(v).map_err(|e| e.to_string())
    }

    /// 今の文書 `now`（空なら None）を、記録を始めたときの文書へ戻す操作（始めたときの文書が無ければ空）
    pub fn start_ops(&self, now: Option<&Project>) -> Result<Vec<DocOp>, String> {
        let Some(start) = &self.start else {
            return Ok(Vec::new());
        };
        let to = Project::deserialize(start).map_err(|e| e.to_string());
        let ops = match now {
            Some(p) => to.and_then(|to| doc_ops::diff(p, &to)),
            None => to.and_then(|to| doc_ops::diff(&doc_open::empty(), &to)),
        };
        ops.map_err(|e| format!("{}: {e}", tr("Recorded operations")))
    }

    /// ファイルに書く中身
    pub fn text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

/// 記録中の様子: 書くファイルと、最後に残した時の文書
pub struct Recording {
    pub file: Record,
    last: Project,
}

impl Recording {
    /// 今の文書（空なら None）から始める
    pub fn new(now: Option<Project>) -> Recording {
        Recording {
            file: Record::new(now.as_ref()),
            last: now.unwrap_or_else(doc_open::empty),
        }
    }

    /// 最後に残した時から文書が変わっていれば（今は `now`、空なら None）、変わった所を文書の操作で残す（変わったら true）
    pub fn note(&mut self, now: Option<Project>) -> bool {
        let Some(p) = now else {
            return false;
        };
        match doc_ops::diff(&self.last, &p) {
            Ok(ops) if !ops.is_empty() => {
                self.file.ops.push(Rec::Edit { ops });
                self.last = p;
                true
            }
            _ => false,
        }
    }
}

/// 流し直しの進み。当たらなかった操作があったら、残りを当てない
pub struct Replay {
    total: usize,
    /// 最初の操作の前の元に戻す段の数
    base: Option<usize>,
    stopped: bool,
}

impl Replay {
    /// 操作が `total` 個の記録
    pub fn new(total: usize) -> Replay {
        Replay {
            total,
            base: None,
            stopped: false,
        }
    }

    /// 始めるときの知らせ
    pub fn started(&self) -> String {
        trf("Replaying {} recorded operations", &[&self.total])
    }

    /// 操作 `i`（1 から）を当ててよいか。`undo` はその操作が戻す段の数（元に戻すでなければ None）、`depth` は今の元に戻す段の数。
    /// 記録を始めた所より前へは戻さない（止めた理由を返す）
    pub fn may(&mut self, i: usize, undo: Option<usize>, depth: usize) -> Result<bool, String> {
        if self.stopped {
            return Ok(false);
        }
        let base = *self.base.get_or_insert(depth);
        if undo.is_some_and(|n| depth < base + n.max(1)) {
            self.stopped = true;
            return Err(trf(
                "Replay stopped at operation {} of {}: it undoes changes made before the recording started",
                &[&i, &self.total],
            ));
        }
        Ok(true)
    }

    /// 操作 `i` が理由 `why` で当たらなかった（残りは当てない）
    pub fn failed(&mut self, i: usize, why: &str) -> String {
        self.stopped = true;
        trf(
            "Replay stopped at operation {} of {}: {}",
            &[&i, &self.total, &why],
        )
    }

    /// 操作 `i` が当たった。最後の操作なら、済んだ知らせ
    pub fn done(&self, i: usize) -> Option<String> {
        (i == self.total).then(|| trf("Replayed {} recorded operations", &[&self.total]))
    }
}

/// 記録した書き換えが何も変えなかったときの理由（記録を始めた文書から順に当てるので、必ず何かを変える。変えなければ当たって
/// いない）
pub fn no_change() -> &'static str {
    tr("The recorded change did not change the document")
}
