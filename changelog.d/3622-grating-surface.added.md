- **回折格子と Binary 1 の面**: 回折格子（.zmx の `DGRATING`）と Binary 1（`BINARY_1`、x・y の多項式の位相）の面を読み書き・追跡できる。
  プロジェクトファイルでは面の `action` に `{"grating": {"lines_per_mm": 600, "order": 1}}`・`{"binary1": {"phase": {…}}}` と書く
  （`"mirror": true` で反射型）。1 つの面で追うのは 1 つの次数で、回折効率は計算しない。伝わらない次数の光線はその面で止まり、`spot` の
  `rays` の `evanescent` に数える。溝の密度 `lines`・次数 `order`・位相の項 `phx<i>y<j>` は、変数・公差・状態・ピックアップ・面の上書きに使え、
  温度の状態（`make-thermal`）でも伸び縮みする。GUI では面の種類に `DGRATING`・`BINARY_1` を選んで作り、表の列とプロパティで値を変える
