- **公差の設定の `radial` はオブジェクトに**: `"radial": true` は `"radial": {}`、`"radial": "normal"`・`"normal:3"` は
  `{"dist": "normal"}`・`{"dist": "normal:3"}` と書く（省けば今までどおり組にしない）。公差の設定のスキーマに、省いたときの
  既定（試行の数・分布・評価のしかたなど）が入った。値を持つ項目（`trials`・`seed`・`dist`・`preset`・`wedge_face`・`catalog`・`comp_iters`・`comp_mode`・`method`・`surrogate_tol`・`merit`・`rings`・`reference`・`sensitivity`・`percentiles`・`samples`）に `null` を書くと誤りになる（前は既定として読んだ）。`null` は項目ごと消す
