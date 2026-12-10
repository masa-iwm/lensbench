- **CLI の `optimize`・`zoom` がプロジェクトの `design` を読む**: `optimize` は `--spec` の設定ファイル（新しい引数）か、省けば
  プロジェクトの `design.optimize`、`zoom` は `design.zoom`（どちらも GUI のパネルが保存する設定）を土台にし、コマンド行で与えた
  引数だけで上書きする。`--var` は省けるようになった（与えれば変数の並びを置き換える。`optimize` の `--term`・`--terms` は項を足す）。
  GUI で保存した最適化・ズームの設定を CLI からそのまま流せる
