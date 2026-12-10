- **レイアウト図の注記**: 2D の書き出し（SVG・PNG・DXF）に、プロジェクトの品の名前・型番の引き出し線と、主な空気の間隔・全長の
  寸法線を書けるようにした（`layout --notes labels,dims`。文字は重ならないよう上下・段に振る）。文字の大きさ `--note-size` と
  小数の桁 `--note-digits` を選べる。SVG は別のグループ、DXF は NOTES の層。serve の `layout_export`、GUI の「光線・書き出しの設定」、
  レポートの `--layout-notes` からも使える
