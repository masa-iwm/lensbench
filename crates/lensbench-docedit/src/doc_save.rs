//! 文書のファイルの決まり: 保存する JSON、保存した後に変えたか

use std::path::Path;

use lensbench_project::doc_ops::relativize;
use serde_json::Value;

use crate::board::Board;
use crate::doc::Doc;

/// 保存する JSON: 文書と見え方に、パネルの設定 `design`（オブジェクトの項目ごと）と `board`（`gui.board`）を足す。
/// 文書は絶対パスで持つので、保存先のフォルダ `dir` の中のファイルは相対パスで書く（フォルダごと別の所・PC へ動かしても
/// 読める。控えの文書も。None なら絶対のまま）
pub fn content(d: &Doc, design: &Value, mut board: Board, dir: Option<&Path>) -> Value {
    let mut v = d.file();
    if let Some(dir) = dir {
        relativize(&mut v, dir);
        for k in &mut board.keeps {
            relativize(&mut k.project, dir);
        }
    }
    for (k, x) in design.as_object().into_iter().flatten() {
        v["design"][k] = x.clone();
    }
    let board = board.to_value();
    if !board.is_null() {
        v["gui"]["board"] = board;
    }
    v
}

/// 保存していない変更がある（タブの印。閉じる前に聞く）。`keeps` は控えを変えてから保存していないか、`saved` は
/// 最後に保存した・開いた文書と同じか（保存先の無い文書は None で、要素があれば変更あり）
pub fn dirty(keeps: bool, saved: Option<bool>, empty: impl FnOnce() -> bool) -> bool {
    keeps || saved.map_or_else(|| !empty(), |same| !same)
}

/// アプリを終えると失う変更がある。一度もファイルに保存・ファイルから開いていない文書（`filed` でない）は作業の保存に
/// 残り、次に起動したときに戻るので失わない（毎回の閉じる確認を出さない）。タブを閉じるときは戻せないので [`dirty`] で聞く
pub fn quit_loses(dirty: bool, filed: bool) -> bool {
    dirty && filed
}
