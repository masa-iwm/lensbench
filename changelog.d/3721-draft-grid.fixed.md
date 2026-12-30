- **スルーフォーカス・フィールド・マップの MTF の下書きが誤りになっていた**: 重い系で値を動かすと、回折（fft）と幾何の `mtf-focus`・
  `mtf-field`・`mtf-map` のカードに「pupil and pixel are for method huygens」と出て、粗い格子の下書きが出なかった。求め方ごとに、受け付ける
  格子だけを粗くする。幾何の `encircled`・`line-spread` も同じ
