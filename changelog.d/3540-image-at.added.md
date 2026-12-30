- **途中の面での評価**: 像面で決まる解析（スポット・波面・Zernike・MTF・PSF・収差図など）を、ファイルを変えずに、途中の面を通った直後の光で
  計算できる。面から像面までの距離か近軸の焦点、平行光としての評価を選べる。CLI は `--image-at`・`--image-offset`・`--image-afocal`、serve は
  `analyze` の `image_at`、Python は `run` の `image_at` と `System.image_at`（`docs/analysis.md`）
