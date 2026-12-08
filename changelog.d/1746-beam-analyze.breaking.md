- **光束の `off` を `analyze` に（プロジェクト版 2）**: 解析の既定の組から光束を外すのは `"analyze": false`（前の `"off": true`。`off` は
  ブロックの OFF の残し方だけの意味になる）。GUI の光束の表の列は「解析」、Python の `beams()` の辞書の鍵と CLI `beams` の JSON の行の鍵も `analyze`。
  `lensbench project upgrade` が書き換える
