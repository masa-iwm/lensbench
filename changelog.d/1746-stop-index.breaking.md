- **絞りの面をブロックの `stop: i` に（プロジェクト版 2）**: 玉・面の並び・.zmx のインポート・鏡のブロックの `"stop": i` で、そのブロックの面 i
  （玉の前面は 0）を絞りにする。玉の `"stop": true`、インポートの `"stop": true/false`、`surface_ops` の `set_stop` はやめた。.zmx のインポートは
  .zmx の絞りを使わなくなり、使うときは `stop` にその面の番号を書く（状態で群を OFF にしても番号はずれない）。状態で絞りを移すときは
  `set` の移す先に `stop`、元に `"stop": null`。`lensbench project upgrade` が書き換える（.zmx の絞りの番号は .zmx から入れる）
