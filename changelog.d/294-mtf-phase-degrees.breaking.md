- **MTF の位相を度に**: `surface-mtf`・`mtf`・`mtf-focus`・`mtf-field` の `--part phase` の値を度で出す（OpticStudio の MTF の
  Phase と同じ。膜・偏光の解析の位相とも同じ）。`--phase-unit rad` で前と同じラジアン。結果に `phase_unit`（位相のときだけ）を書き、GUI の
  図の縦軸もそれに合わせる。`surface-mtf` の位相は 0.14.0 ではラジアンだった。
