- **FFT の PSF・MTF の像の目盛りを参照球の上の位置で決める**: 今までは瞳の縁の光線の向きの差で決めていて、大きな焦点ずれでは
  像が (R − δ) / R に縮んだ（R は参照球の半径、δ は焦点ずれ）。例えば `encircled examples/projects/P1_tilted.json` の半径 1 mm の
  割合は 0.829 → 0.611 で、Huygens・幾何と合う。よく結像した系でも縁の光線の横収差の分だけ目盛りが変わる（A 系・B 系で 0.5〜1 %、
  球面収差の大きい B2 で 2〜3 %、MTF の差は最大 1.9e-2。OpticStudio とはその分違う、`docs/os-diff.md`）。Huygens の既定の像の間隔、`psf`・`mtf`・`encircled`・`line-spread` などの fft も同じ
