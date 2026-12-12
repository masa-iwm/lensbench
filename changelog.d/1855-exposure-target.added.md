- **露光の目標**: カメラの検出器に `exposure_target_e`（1 露光あたりの、最も明るい画素の雑音なしの電子数 [e⁻]）を足した。
  `exposure_s` とどちらか 1 つ。`power-budget` は目標になる露光時間を `exposure_s` に出し、どちらで決めたかを `exposure_from`
  （`time`・`target`）に出す。目標がセンサの飽和を超えると注意を出す
