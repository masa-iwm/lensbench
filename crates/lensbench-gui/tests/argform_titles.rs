//! 解析の引数の欄の名前: 同梱の解析の引数はどれも短い名前があるか、説明の頭が短い（解析の引数を足したら GUI の
//! 引数の欄の表にも名前を足す）。このファイルは単独でも組める（ほかのモジュールを使わない）。lib の試験が #[path] で取り込み、
//! 非公開 CI では lensbench-pubtest-gui が結合試験として回す

#[test]
fn analysis_args_have_titles() {
    let v = lensbench_gui::testing::args_without_titles();
    assert!(v.is_empty(), "短い名前の無い引数:\n{}", v.join("\n"));
}
