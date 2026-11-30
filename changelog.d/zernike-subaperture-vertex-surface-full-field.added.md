- **Zernike の部分開口・頂点の基準・中間の面と、視野全体の収差**: `zernike`・`zernike-field` に `subaperture`（Sx, Sy, Sr）・`vertex`
  （OPD を像面の頂点に対して）・`surface`（中間の面で、その面の近軸の焦点に像面を置いて評価）を足した。新しい解析 `full-field-aberration`
  は視野のグリッドの上の Zernike の焦点ずれ・非点・コマ（大きさと向き）か 1 つの項を出す（OpticStudio の Full-Field Aberration、GUI の地図も）。
  どれも OpticStudio 2026 R1.01 と表の桁で合わせた
