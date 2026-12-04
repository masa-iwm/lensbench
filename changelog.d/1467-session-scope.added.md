- **場ごとのガラス・マクロのフォルダと拡張の表（Rust API）**: `Session::with_scope` で作った場は、要求の処理の間だけ既定のガラス・マクロの
  フォルダと拡張の表をその値にする。同じプロセスの場どうしは互いに響かない（`lensbench_core::glass::with_default_dirs`・
  `zpl_solve::with_default_dirs` も足した）
