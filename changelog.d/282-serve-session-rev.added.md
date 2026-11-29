- **serve の場の版**: 系か元に戻す段を変える要求（`load`・`reload`・`set`・`edit`・`undo`・`redo`・最適化の反映など）のたびに上がる版を
  場に持たせた（Rust の `Session::rev`）。serve はプロセスで共通の場を使い、同じプロセスの GUI が同じ系を見られるようにした。method `gui_open`
  （同じプロセスの GUI の窓を出す）の口も足した（GUI が無いときはエラー）
