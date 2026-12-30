- **CLI がプロジェクトを上書きして壊す**: `optimize P.json … --out P.json` で、元のプロジェクトが .zmx の中身に変わって開けなくなった（`tolerance`・`convert`・
  `make-thermal`・`zmx`、解析の `--save` も、ブロック・状態・光束を失った）。読んでいるファイルを書き出し先にすると、計算の前にエラーにする。serve の
  `save`・`write` も同じ
