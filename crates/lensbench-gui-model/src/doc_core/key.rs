//! 文書を比べる鍵。組んだ文書・serve の場の文書・serve の段から戻った文書が同じ物かを、これで見る

use serde_json::Value;

/// 文書を比べる鍵: 型で読み直した JSON（書き方の違い（既定の値の有無・数の書き方・鍵の順）を比べない）を書き出した
/// 文字列とその hash。組むたびに [`super::DocLoc`] の履歴と
/// 比べるので、JSON の木どうしではなく hash から比べる（面の多い系では、木の比べが値を変えた直後のフレームの大半を
/// 占めていた）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocKey {
    hash: u64,
    text: String,
}

impl DocKey {
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// 型で書き出した直後のプロジェクト JSON（すでに既定値が省かれた正規の形）から比べの鍵を作る
pub fn norm_serialized(v: &Value) -> DocKey {
    use std::hash::{Hash as _, Hasher as _};
    let mut v = v.clone();
    // 型の中の自由な表（Map）は読んだ順のまま。木の比べ（順によらない）と同じになるように並べる
    v.sort_all_objects();
    let text = v.to_string();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    DocKey {
        hash: h.finish(),
        text,
    }
}

/// 文書 v（プロジェクトの JSON）の比べの鍵。プロジェクトとして読めなければ None
pub fn norm(v: &Value) -> Option<DocKey> {
    // doc_mark 比較用の正規化鍵であり、未知の鍵などがあっても同じ構造なら同じ鍵を返す意図で型を通す
    let p: lensbench_project::Project = serde_json::from_value(v.clone()).ok()?;
    let v = serde_json::to_value(p).ok()?;
    Some(norm_serialized(&v))
}
