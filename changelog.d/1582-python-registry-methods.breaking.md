- **Python: 解析のメソッドを登録簿から作る（API 3.0）**: 登録簿の解析は全部 `System` のメソッドになった（名前の `-` を `_` に。引数・
  既定値・説明・型スタブは CLI・serve・GUI と同じ定義から作り、解析を足すと Python にも出る）。名前で回すのは `System.run`・`run_file`。
  結果は CLI の `--json` と同じ形で、数の並びは NumPy、数だけの点の並びは列の dict（`raw=True` でリストのまま）。手書きだった `mtf`・
  `mtf_focus`・`mtf_field`・`geo_mtf`・`huygens_mtf`・`psf`・`huygens_psf`（`psf(huygens=True)`）・`rms`・`cardinal`・`mech_check` は
  置き換え、引数と結果は CLI と同じ名前・形になった（読み替えは docs/python.md の 3.0）。`System.analyze`・`analyze_file` は非推奨の別名
