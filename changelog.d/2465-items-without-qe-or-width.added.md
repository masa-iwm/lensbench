- **QE の無いカメラ・公称の波長だけの光源**: カタログのカメラの品のセンサとプロジェクトの検出器のセンサで `qe`（と品の `qe_from`）を
  省けるようにした。QE を読む計算（`power-budget` の電子数、光源から波長を作るときのウェイト）は QE = 1 として計算し、
  結果の注意に必ず「the sensor has no QE」を出す（`fit_check` にも）。光源のスペクトルに公称の波長だけの `{"nominal": {"center_um", "kind"}}`
  （品の `spectrum_from` は `nominal`）を足した。その 1 本の波長で数えて注意を出し、幅の要る計算は仮の幅（レーザー 1 nm、
  広帯域は中心の 5 %）で計算して注意を出す。検索の仕様の `qe_from` は
  `none`、GUI のカタログの一覧・品を選ぶ欄・状態ごとの型番の表に「QE なし」「幅なし」の印。見本の `examples/lenses/LBD/devices.json` に
  `CAM-2C-NOQE`・`LD-785-NOM` を足した
