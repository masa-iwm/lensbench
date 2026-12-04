- **レポートの図を選ぶ**: `lensbench report --analyses spot,wavefront,psf,seidel`（serve の `report` の `analyses`）で、レポートに載せる解析の図を
  並べた順に選べる。図の記述のある解析ならどれでも（拡張の解析も）、GUI の解析の窓・`--plot` と同じ図を載せる。Rust の
  `report::Options` に `analyses` を足した
