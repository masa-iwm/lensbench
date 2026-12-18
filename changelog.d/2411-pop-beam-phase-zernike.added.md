- **pop-beam の位相の地図と Zernike**: `--grid` で照度に加えて位相の格子 `grid_phase`（パイロットの傾きと球面を除き
  2 次元でつないだ rad）を、`--zernike`（円は `--zernike-circle x,y,r`、省くと光のある所全部）で終わりの面の位相の
  Standard の Zernike Z1〜Z37 [波] と残りの RMS を出す（基準の球面波は `--zernike-sphere d` で像点などに置ける。省くとパイロット）（照度でウェイト付け。位相をつなげない標本は外して `warnings` に）。
  GUI の POP through the system のパネルは照度・位相・Zernike の札で見られる。Python は `zernike=True`
