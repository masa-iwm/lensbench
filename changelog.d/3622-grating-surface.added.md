- **回折格子と Binary 1 の面**: 回折格子（.zmx の `DGRATING`）と Binary 1（`BINARY_1`、x・y の多項式の位相）の面を読み書き・追跡できる。
  プロジェクトファイルでは面の `action` に `{"grating": {"lines_per_mm": 600, "order": 1}}`・`{"binary1": {"phase": {…}}}` と書く
  （`"mirror": true` で反射型）。1 つの面で追うのは 1 つの次数で、回折効率は計算しない。伝わらない次数の光線はその面で止まり、`spot` の
  `rays` の `evanescent` に数える。パラメータの変数・公差・GUI での編集・熱の伸び縮みには、まだ対応していない
