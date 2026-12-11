- **差し替え探索で理想レンズの所に品を当てる・2 枚組**: `swap` の所（`slots` の `block`）に理想レンズ（paraxial の面 1 つだけの面のブロック）を
  書けるようにした。候補を置いた組では理想レンズが同じ id の玉のブロックに替わり、`filter.efl` を省けば理想レンズの焦点距離の ±10 % を候補に
  する。所の `pair` で玉 2 枚の組（同じ品 2 枚か違う品の組、`flip` で 2 枚それぞれの向き）を当て、間の空気 `<id>-gap.t` を変数にする
  （`filter.efl` は合成の焦点距離）。`swap --write`（Python は `swap_search(write=…)`）で最良の組のプロジェクトを、置き換えたブロックと
  最適化した間隔・群の移動を入れて書き出す。例 `examples/projects/P22_swap_ideal_pair.json`
