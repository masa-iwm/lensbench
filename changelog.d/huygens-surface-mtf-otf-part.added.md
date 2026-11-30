- **Huygens Surface MTF と 1 次元 MTF の Type**: `surface-mtf --method huygens` で像面の上の Huygens PSF から 2 次元の OTF を求める
  （OpticStudio の Huygens Surface MTF、`--image`・`--pixel`）。`mtf`・`mtf-focus`・`mtf-field` に `--part real|imaginary|phase`
  （method fft、OpticStudio の MTF の Type）を足し、GUI の図の縦軸もそれに合わせる。
- **幾何 MTF・RMS の偏光**: `geo-mtf`・`rms`・`rms-map` と、`mtf-focus`・`mtf-field`・`mtf-map` の method huygens・geometric に
  `--polarization`（OpticStudio の Use Polarization）を足す。
