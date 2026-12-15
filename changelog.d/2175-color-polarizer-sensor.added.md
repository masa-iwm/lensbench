- **カタログのカラーの偏光センサ**: カタログのセンサの `filter` に `bayer` と `polarizer` を並べて書けるようにした（偏光子の下にベイヤー。
  `bayer_cell` はベイヤーの 1 色の升の辺の画素の数で、Sony Polarsens の MYR は 2）。`qe` は色ごとの透過軸に沿った直線偏光での QE、
  消光比は色ごとの表も書ける。プロジェクトのセンサには選んだ色の QE をその色の消光比で偏光していない光の値にして渡す。検索の `filter` は
  `bayer_polarizer`。見本の `examples/lenses/LBD/devices.json` に `CAM-5PC-GE` を足した
