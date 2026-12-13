- **カタログのカメラと光源の品**: ユーザーカタログに種類 `camera`（センサの画素・画素数・フィルタ・量子効率と出どころ `qe_from`、
  測った条件ごとの EMVA 1288 の値の組 `modes`、マウント・フランジバック・カバーガラス・筐体）と `source`（スペクトルと出どころ、
  最大の出力、出方、ファイバー）の品を書けるようにした。センサはカタログ全体の `sensors` に書いて `sensor_model` で引くので、
  同じセンサの機種違いは量子効率を写さずに済む。`catalog-search` は品の中身から作った仕様（`pixel_um`・`megapixels`・`qe_peak`・
  `full_well`・`wavelength_nm`・`fwhm_nm`・`power_mw` など）と、波長ごとの量子効率（`qe@633>0.5`、カラーは `qe_g@` など）で絞れる。
  Python（API 4.3）は `catalog_search` と、品からプロジェクトのセンサの形を作る `camera_sensor`。プロジェクトから品を参照するのはこれから
  （今はブロックとして置くと誤りで、GUI のカタログと serve の `lenses` にはまだ並べない）。見本は `examples/lenses/LBD/devices.json`
