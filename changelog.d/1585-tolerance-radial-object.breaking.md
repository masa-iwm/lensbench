- **公差の設定の `radial` はオブジェクトに**: `"radial": true` は `"radial": {}`、`"radial": "normal"`・`"normal:3"` は
  `{"dist": "normal"}`・`{"dist": "normal:3"}` と書く（省けば今までどおり組にしない）。公差の設定のスキーマに、省いたときの
  既定（試行の数・分布・評価のしかたなど）が入った
