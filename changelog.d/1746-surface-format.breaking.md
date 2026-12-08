- **面の書き方を 1 つに（プロジェクト版 2・システムファイル版 3）**: 玉・面の並び・鏡の `row`・像面と物体面・システムファイルの面を同じ書き方にした。
  面は `radius` か `c`、`medium`（ガラスの名前・屈折率の数・`{n, v}`・`{grin}`）、`coating`、`semi`・`mech`（数か `"auto"`、省略は自動）、
  `shape` に種類の名前と同じ名前の項目に値（`toroid`・`zernike`・`grid`・`tilted`・`irregular`・`user`）、`action`（`reflect`・`jones`・
  `polarizer`・`waveplate`・`birefringent_in` など）、`coordinate_break`、`before`・`after`。特別な面の `row` はやめ、面に直接書く。
  知らない鍵は誤り。前の版のファイルは読まないので、一度だけ `lensbench project upgrade <ファイル>…` で書き換える（プロジェクト・
  ユーザーカタログ・システムファイル、字下げは元のまま。この変換は次の版で無くなる）
