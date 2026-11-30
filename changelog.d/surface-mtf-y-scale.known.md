- **Surface MTF の y の目盛りの OpticStudio との違い**: y に傾いた視野の y の断面が OpticStudio と 0.04〜0.1 違っていた原因は、
  OpticStudio の FFT Surface MTF の y の周波数の目盛りが OpticStudio 自身の FFT MTF（子午）と cos² θ′（θ′ は像空間の主光線の角）
  ずれていることだった。lensbench は 1 次元の `mtf` と合う方のままにし、照合は目盛りを読み替えて 1e-2 以内で合わせた。
