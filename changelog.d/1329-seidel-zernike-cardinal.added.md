- **ザイデル係数の表を全部**: `seidel` に横収差・縦収差の係数（TSPH〜TLAC・LSPH〜LLAC に当たる）、波面の係数 W020・W111・W220S/M/T、
  ペッツバール半径・ラグランジュ不変量・近軸光線の傾きを足し、ミラーのある系も計算する（鏡の後ろの屈折率を負とする）。
  OpticStudio 2026 R1.01 と照合（横収差の軸上色・倍率色は OpticStudio の出力が自身のマニュアルと符号が逆で、lensbench はマニュアルどおり）
- **円環の Zernike と Zernike と視野**: `zernike --kind annular --obscuration ε`（Zernike Annular Coefficients）と、
  新しい解析 `zernike-field`（Zernike Coefficients vs. Field、GUI は項ごとの線）
- **基点の解析**: 新しい解析 `cardinal`（Cardinal Points、面の範囲 `first`・`last`）を CLI・GUI・Python の `analyze` に
