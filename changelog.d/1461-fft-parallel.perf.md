- **FFT 系の解析の並列**: `encircled`・`line-spread` は視野を、`image-sim` は波長 × PSF の格子点を、メモリの予算に収まる数ずつ並べて
  求める。光量を数える所（`encircled` の大きさの二分法）・PSF の瞳の行・瞳の区間の面積の割合も並列・省略にした。2 次元 FFT は
  1 つの部品（行と列とも並列、計画を使い回す）にまとめた（`pop`・`image-sim`・2 次元の OTF）。C0 の既定（クラウド 4 コア）で
  `encircled` 16.6 → 4 s・`line-spread` 10.1 → 3 s・`image-sim` 14.3 → 4.6 s・`psf` 2.9 → 1.1〜1.4 s（瞳の補間と合わせて）
