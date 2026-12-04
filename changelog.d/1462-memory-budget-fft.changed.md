- **FFT 系の解析もメモリの上限に載せた**: psf・Huygens PSF・encircled・line-spread・image-sim・surface-mtf の自動の瞳の格子は、
  上限（`--max-memory`、既定は実メモリの半分）に収まる大きさまでにした。像の格子が求める瞳の格子が上限を超えるときは、前の
  「瞳の格子 4096 まで」の固定の上限に代えて、エラーの符号 `resource.memory` で止まる。視野ごとに並列に求める解析
  （psf・surface-mtf）は、上限に収まる数ずつ視野を並列に求める。瞳関数の表も上限の 1/64 までにした
