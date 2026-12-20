- **Rust: プリズムの `mode` の型と種類**: `lensbench_project::prism::PrismSpec` の `mode` が `Option<RightUse>` になった（`RightUse` から。
  `None` は「書いていない」で、カタログのプリズムでは品の `mode` に従う）。使い方は `PrismSpec::use_mode()` で読む。`PrismKind` に
  `HypotenuseMirror` が増えたので、`match` に腕を足す（`docs/changes.md`）。ファイルの書き方は変わらない
