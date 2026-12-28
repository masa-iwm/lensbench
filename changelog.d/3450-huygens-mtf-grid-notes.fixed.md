- **Huygens の MTF の注意**: 収差の大きいシステムで像のグリッドが PSF を覆っていなくても、`huygens-mtf` が何も知らせていなかった。
  `psf --huygens` と同じ注意（グリッドに入った光の割合、瞳の隣り合う標本の位相差、GPU が使えないとき）を、`huygens-mtf` と
  `surface-mtf --method huygens` は視野ごとに、`mtf-focus`・`mtf-field`・`mtf-map` の `--method huygens` は 1 行にまとめて出す。値は変わらない
