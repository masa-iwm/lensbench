- **図の記述を Python・serve から**: serve の `analyze` に `figure: true`、Python の `System.analyze`・`analyze_file` に `figure=True` を
  渡すと、GUI・レポート・CLI の `--plot` と同じ図の記述が結果の `figure` に入る（図に要る設定は省けば足す）。`lensbench.plot_figure`
  （serve のクライアントからは `lensbench_plot.plot_figure`）で matplotlib に描ける。形は docs/serve.md の「図の記述」。Python API 2.15
