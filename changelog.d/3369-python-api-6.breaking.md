- **Python API 6.0**: 非推奨だった `System.analyze`・`System.analyze_file` を消した（`System.run`・`System.run_file` に `raw=True`）。
  `read_batch`・`run_batch` の再開は、JSON でない `NaN`・`Infinity` を含む古い版の行を読まない。移し方は
  [壊れる変更](docs/changes.md)
