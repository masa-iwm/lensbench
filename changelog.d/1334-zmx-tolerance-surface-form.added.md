- **.zmx の面の形の公差**: `tolerance --zmx-tol` で TFRN（縞）・TIRX・TIRY（TIR）・TIRR（不規則性）・TEXI・TEZI（Zernike の
  不規則性）・TSDR・TEDR（半径の向きの偏心）・TWAV も読む。OpticStudio 2026 R1.01 の感度と評価の丸めまで同じ。試行では TIRR の
  非点収差の向き、TEZI の係数の向き、TSDR・TEDR の偏心の向きを乱数で引く（公差の分布 `dir_angle`・`dir_comp`）。
