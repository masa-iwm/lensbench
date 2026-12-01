- **矩形波の MTF・回折限界の重ね描き・Huygens MTF の OTF**: `mtf --part square` で矩形波（バーチャート）の MTF（OpticStudio の
  FFT MTF の Square Wave と 4e-3）、`mtf --show-diff-limit` で回折限界の MTF を結果の `diffraction_limit` に足す（OpticStudio の
  Show Diffraction Limit、GUI は灰色の線で重ねる）。`huygens-mtf --part real|imaginary|phase` で Huygens PSF の複素 OTF
  （OpticStudio の Huygens MTF には Type が無い）
