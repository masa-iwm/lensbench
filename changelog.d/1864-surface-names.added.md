- **解析に渡す面をブロックの面の名前で指す**: プロジェクトから展開した系の面に、ブロックの面の名前 `L1:0`・`L1:0:back`（戻る道）・
  `L1:0:p1`（2 回目の通過）・`T/L2:1`（取り込みの中のブロック）を付けた。解析の面の引数（zernike・footprint・ghost・cardinal・
  surface-data・pop・pop-beam・trace の `surface` など）と Python の `find_surface` が番号・コメントのほかにこの名前を受ける。
  光束を替えて面の番号が変わっても同じ名前で同じ面を指せる。名前はシステムファイルにも残る
