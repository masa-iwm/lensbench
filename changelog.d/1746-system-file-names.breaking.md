- **システムファイルのガラスカタログ・膜の名前をプロジェクトとそろえた（システムファイル版 3）**: `catalogs` は `glass_catalogs`
  （hash の無いカタログは名前だけ）、`coat_tables` は `coatings`（プロジェクトの `coatings` と同じ形。TABLE 膜は `{"type": "table",
  "rows", "phase"}`）。表の膜の定義（プロジェクト・システムファイル）は行ごとの位相 `phase` を書ける。`lensbench project upgrade` が書き換える
