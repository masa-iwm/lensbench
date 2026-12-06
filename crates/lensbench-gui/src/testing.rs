//! 試験用の口: 結合試験（tests/）から中の関数を呼ぶ。利用者向けの API ではない

/// 同梱の解析の引数で、GUI の引数の欄に出す短い名前も短い説明の頭も無いもの（空が正しい）
pub fn args_without_titles() -> Vec<String> {
    crate::argform::args_without_titles()
}
