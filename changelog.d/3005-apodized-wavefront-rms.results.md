- **アポダイゼーションのあるシステムの波面の RMS とストレール比**: `wavefront` の RMS、`zernike` の `rms_chief`・`rms_centroid`・
  `strehl`、瞳の上の干渉縞（`interference`）の `rms_waves`（図・GUI のカード・レポート・Python・プラグインの同じ値も）が、瞳の
  アポダイゼーション（.zmx の `GFAC`、プロジェクトの `apodization`）のウェイトを入れずに一様な瞳の値を出していた（注意も出ず、`rms` の
  値とも食い違った。0.27.0 も同じ）。瞳の振幅でウェイトを付ける（`wavefront` と `zernike` は OpticStudio と同じ）。収差が瞳の縁で大きい
  システムでは、前の RMS は大きすぎた（Cooke トリプレットの 7° の視野で、ガウス 1.5 で 15 %、3 で 34 %）。軸上では逆に約 10 %
  小さかった。Zernike の係数・P-V・縞の強度、`rms`・最適化・PSF・MTF と、アポダイゼーションの無いシステムの値は変わらない
