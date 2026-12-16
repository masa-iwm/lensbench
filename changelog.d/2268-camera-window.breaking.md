- **カタログのカメラの品のカバーガラスは、センサの前の板の並び `window` になった**: `camera.cover_glass`（`thickness_mm`・`glass`）は
  `camera.window`（光の進む順の板の並び。`kind`（`cover`・`ircf`・`olpf`・`protect`）・`thickness_mm`・`glass`・`air_after_mm`・
  `removable`・`transmission`・`coating`・`coating_back`）に替わった。`flange_back_mm` は空気換算の長さ（規格のフランジバックの意味）と決めた。
  QE が IR カットフィルタを含むかを `camera.qe_includes_ircf` に書け、`false` なら IR カットフィルタの透過率をセンサの QE に掛ける
  （分からなければ掛けずに注意）。書き換え方は「壊れる変更」
