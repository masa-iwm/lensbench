- **GUI の拡張の図の口**: 拡張の解析が GUI に手描きの図を渡す口（`lensbench_gui::ext::Analysis::figure`・`figure_params`・
  `ext::fig`）を消した。拡張の解析も図は解析の `Analysis::figure`（図の記述）で返し、GUI・レポート・CLI の `--plot` が同じように描く
