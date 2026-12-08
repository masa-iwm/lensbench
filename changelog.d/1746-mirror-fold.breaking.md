- **鏡のブロックを面と折り曲げ角で（プロジェクト版 2）**: 鏡の面は `surface`（面の書式。`radius`・`conic`・`semi`・`aperture`・`coating`、
  Zernike などの形も同じ）に書き、`radius`・`conic`・`semi`・`aperture`・`coat`・`row` をやめた。折り曲げの角は `fold: [x, y]`（前の `tilt`）。
  ほかのブロックと同じ置き方（`on`・`off`・`decenter`・`tilt[3]`）を持ち、偏心・傾きは鏡だけを動かす取り付けのずれ（光軸は `fold` のまま）。
  往路を戻る鏡（`back`）の傾きは `tilt`。絞りのブロックも置き方を持てる。半直径を書かない鏡は自動の半直径になる（前は 0）。
  `lensbench project upgrade` が書き換える（状態の `set` の鏡の値も）
