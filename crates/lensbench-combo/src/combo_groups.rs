//! 組合せの群: 名前の一覧・欄の補完の候補と、レンズデータの表から群にする・群を解除する操作。
//! 群は要素の並び（[`crate::combo::Elems`]）の中の群のノード（入れ子も）で持つ。群は BS の 1 つの腕（同じ並び）の中に閉じる

use crate::i18n::tr;

/// 欄の文字（外から内を `/` で区切る）を群の道に
pub fn group_path_of(text: &str) -> Vec<String> {
    text.split('/')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// 群の名前に使えるか（空・`/` を含む名前は使えない）
pub(crate) fn name_ok(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err(tr("Enter a group name").into());
    }
    if name.contains('/') {
        return Err(tr("A group name cannot contain /").into());
    }
    Ok(())
}
