- **MTF の掃引の並列をメモリの上限から決める**: mtf-focus・mtf-field・mtf-map（FFT）が、点 1 つが使うメモリの見積もりから
  上限に収まる数ずつ点を並列に求める（前は重い点が 1 つでもあれば 1 点ずつ）。収差の大きい系（tests/surftypes_os/O5）の
  `mtf-focus --freqs 20` が 176 秒から 90 秒、`mtf-field --freqs 20` が 19.5 秒から 10.9 秒（4 コア・メモリ 15 GB）
