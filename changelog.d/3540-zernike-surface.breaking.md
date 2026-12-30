- **`zernike`・`zernike-field`・`full-field-aberration` の設定 `surface` を消した**: 途中の面での評価は共通の `image_at` に替わった。同じ値になる書き方は
  `--image-at 4 --image-offset focus`（`docs/changes.md`）。前の `surface` は、開口を像側の F 値・近軸作動 F 値で決めたシステムで、面の後ろを除いた後の
  焦点距離から入射瞳径を求め直した、元のシステムと違う太さの光束の値だった。`image_at` は元のシステムの光束で計算するので、そのシステムでは値が変わる
