- **Zernike の面を画面で作る**: レンズデータのタイプの列で SZERNSAG・FZERNSAG を選ぶと、今の曲率・コーニック・偶数次の係数を残したまま、
  係数 0（正規化半径はクリア半径）の Zernike の面になる。係数・正規化半径・項の偏心は、表の列とプロパティの欄（項数も）で変えられ、
  自作のレンズと面の並びでは要素の中身に入る。状態の表の行にもできる（誤差の有り・無しを状態で比べられる）。
  Standard と Fringe の間で替えると、同じ形になるように係数を書き直す
- **面の上書きの `zernike`**: `surface_edits` の `set` に `zernike`（`coef`・`norm`・`extrapolate`・`dx`・`dy`）を書ける。状態のピックアップの欄は
  `zernike_coef`・`zernike_norm`、serve・Python の `set_surface` の値は `zern_coef`・`zern_norm`・`zern_extrapolate`・`zern_dx`・`zern_dy`
