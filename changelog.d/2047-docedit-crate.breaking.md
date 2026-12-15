- **Rust のクレート `lensbench-combo` を `lensbench-docedit` に**: 組合せの型が無くなり、GUI の編集を文書の操作にする層に
  なったので名前を替えた。中のモジュールも `combo*` から替わり、要素の型 `Pick` はブロックのトレイトになった。依存と `use` を
  書き換える（`docs/changes.md`）。文書の操作との境目はマニュアルの「ライブラリ（Rust）」
