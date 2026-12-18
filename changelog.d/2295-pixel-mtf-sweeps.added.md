- **掃引の MTF にも画素の MTF**: `mtf-focus`・`mtf-field`・`mtf-map` に `--pixel-mtf`（Python の `pixel_mtf=True`、GUI の「画素の MTF をかける」）。
  `mtf` と同じく、像面の検出器のセンサの画素の MTF を点ごと・曲線の向きごとにかけ、結果に `pixel_mtf_um`。どの求め方（fft・huygens・geometric）でも同じ
