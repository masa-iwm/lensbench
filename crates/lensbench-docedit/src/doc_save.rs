//! 文書のファイルの決まり: 保存する JSON、保存した後に変えたか

use std::path::Path;

use lensbench_project::doc_ops::relativize;
use serde_json::Value;

use crate::board::Board;
use crate::doc::Doc;
use crate::doc_edit::name_air_ops;

/// 保存する JSON: 文書と見え方に、パネルの設定 `design`（オブジェクトの項目ごと）と `board`（`gui.board`）を足す。
/// 文書は絶対パスで持つので、保存先のフォルダ `dir` の中のファイルは相対パスで書く（フォルダごと別の所・PC へ動かしても
/// 読める。控えの文書も。None なら絶対のまま）。変数が名前の無い空気を指していれば、書く文書にだけ名前を付ける
pub fn content(d: &Doc, design: &Value, mut board: Board, dir: Option<&Path>) -> Value {
    let named = with_named_airs(d, design);
    let mut v = named.as_ref().unwrap_or(d).file();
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

/// x の中の文字と、表の鍵（差し替え探索の出発点の変数の名前）
fn strings<'a>(x: &'a Value, out: &mut Vec<&'a str>) {
    match x {
        Value::String(s) => out.push(s),
        Value::Array(a) => a.iter().for_each(|y| strings(y, out)),
        Value::Object(o) => {
            for (k, y) in o {
                out.push(k);
                strings(y, out);
            }
        }
        _ => {}
    }
}

/// `design` の実行の設定（最適化・ズーム・フォーカスカーブ・公差・差し替え）の名前が、文書に無い「要素の id_air」を指していれば、その空気に名前を付けた文書（画面は回すまで
/// 文書に名前を付けない。付けずに書くと、ほかの道具が変数を読めない）
fn with_named_airs(d: &Doc, design: &Value) -> Option<Doc> {
    let mut texts = Vec::new();
    for k in ["optimize", "zoom", "focus_curve", "tolerance", "swap"] {
        strings(&design[k], &mut texts);
    }
    // 範囲つきの変数（`L1_air.t=0:10`）と、カンマ区切りの並びも
    let names = (texts.iter().flat_map(|s| s.split(',')))
        .filter_map(|s| s.split('=').next()?.trim().strip_suffix(".t"));
    let mut wanted: Vec<_> = names.filter(|n| n.contains("_air")).collect();
    if wanted.is_empty() {
        return None;
    }
    let ids = lensbench_project::refs::ids(&serde_json::to_value(&*d.project).ok()?);
    wanted.retain(|n| !ids.contains(*n));
    let mut out = None;
    for id in ids
        .iter()
        .filter(|x| wanted.iter().any(|n| n.starts_with(*x)))
    {
        let now = out.as_ref().unwrap_or(d);
        if let Some((ops, _)) =
            name_air_ops(&now.project, id).filter(|x| wanted.contains(&x.1.as_str()))
        {
            out = Some(now.apply(&ops).ok()?);
        }
    }
    out
}

/// ファイルの中身の印（FNV-1a）。開いた・保存したときの物を文書が持ち、上書きする前に [`changed_on_disk`] で比べる。
/// 前回の作業にも書くので、版や OS で変わらない形にする
pub fn file_mark(bytes: &[u8]) -> String {
    let step = |h: u64, b: &u8| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
    let h = bytes.iter().fold(0xcbf2_9ce4_8422_2325, step);
    format!("{:x}-{h:016x}", bytes.len())
}

/// ファイル `p` の今の中身の印（読めなければ None）
pub fn mark_of(p: &Path) -> Option<String> {
    lensbench_core::vfs::read(p).ok().map(|b| file_mark(&b))
}

/// 開いた・保存した後（印 `mark`）に、ほかのタブかほかのアプリが `p` を書き換えた。このまま書くとその変更が消える。印が
/// 分からないときと、ファイルが無くなったとき（書いても失う物が無い）は false
pub fn changed_on_disk(p: &Path, mark: Option<&str>) -> bool {
    mark.is_some_and(|m| mark_of(p).is_some_and(|now| now != m))
}

/// 保存していない変更がある（タブの印。閉じる前に聞く）。
///
/// - `beside`: 控えがあるか、系に入らない設定（実行の設定・レポートの並び・見るパラメータ）を変えてから保存していない
/// - `saved`: 最後に保存した・開いた文書と同じか。保存先の無い文書は None で、新しい文書のまま
///   （[`crate::doc::Doc::is_new`]）でなければ変更あり（要素が無くても、入れた設定は閉じると失う）
pub fn dirty(beside: bool, saved: Option<bool>, new: impl FnOnce() -> bool) -> bool {
    beside || saved.map_or_else(|| !new(), |same| !same)
}

/// アプリを終えると失う変更がある。一度もファイルに保存・ファイルから開いていない文書（`filed` でない）は作業の保存に
/// 残り、次に起動したときに戻るので失わない（毎回の閉じる確認を出さない）。タブを閉じるときは戻せないので [`dirty`] で聞く
pub fn quit_loses(dirty: bool, filed: bool) -> bool {
    dirty && filed
}
