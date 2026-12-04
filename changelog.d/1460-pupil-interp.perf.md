- **FFT の PSF 系の瞳を補間で**: `psf`・`encircled`・`line-spread`・`image-sim` の FFT で、瞳の格子が 256 を超えるときは瞳の OPD を
  粗い格子の追跡と補間で求める（区間の中点で直接追った値との差 1e-6 波以下）。C0 の既定で `psf` の時間が約 1/2、ピークのメモリが
  約 2/3（`encircled`・`line-spread`・`image-sim` は時間 0.7〜0.85 倍、メモリ約 2/3。残りは光量を数える所と FFT）
