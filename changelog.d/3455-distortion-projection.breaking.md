- **歪曲の理想の像高も射影方式で選べる**: `field-curvature`・`grid-distortion`・`camera-correction`・メリットファンクションの `distortion` の項に `projection`、
  `image-sim` に `correct_projection` を足した。省くとシステムの射影方式（`projection`、デフォルト f tan θ）を使う。f θ などは角度でない視野でも使え、
  90° を超える視野の歪曲も出せる。`field-curvature` の設定 `distortion`（`f-tan`・`f-theta`）は `projection`（`tan`・`theta` など）に、結果の
  `distortion_kind` は `projection` に、メリットファンクションの `ftheta` は `calibrated_ftheta` に名前を変えた。f tan θ のままなら値は変わらない
