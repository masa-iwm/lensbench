- **`spot` の `points` は値を求めた光線の点になった**: 前は設定によらず 8 リングの六角の点で、先頭が主光線だった。今は `rings` のガウス求積の光線（主光線は含まない。
  原点は前と同じ主波長の主光線）。Rust の `analysis::spot_points` は求めたスポットを受け取り、`analysis::hexapolar` は無くなった
