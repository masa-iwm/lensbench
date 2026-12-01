- **非球面にする面の探索**: `optimize --best-asphere`（serve・Python の `best_asphere`、GUI の最適化の「非球面にする面を探す」）で、最適化の後に
  候補の面を 1 つずつ偶数次非球面にし、円錐係数と r⁴ からの偶数次の係数を段ごとに足して最適化して、評価関数の下がり方で面を並べる
  （OpticStudio の Find Best Asphere に当たる。システムは変えない）。Python API 2.14
- **局所の曲率の項 `local_curv`**: 面の断面の局所の曲率の最小・最大と変曲点の印（`inflection`、0 以上なら変曲点なし）。最適球のずれ
  （`bfs` の `depth`・`slope`）と合わせて、非球面の作りやすさを評価関数に入れる書き方を docs の「非球面にする面の探索」に
