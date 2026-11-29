- **Huygens・幾何のスルーフォーカス MTF とフィールド MTF**: `mtf-focus`・`mtf-field` に `method`（`fft`・`huygens`・`geometric`）。
  各点で `huygens-mtf`・`geo-mtf` と同じ計算（幾何は `diff_limit` も）。CLI・GUI の設定・Python の `analyze`・serve に
