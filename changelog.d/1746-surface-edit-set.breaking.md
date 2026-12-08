- **面の上書きを面の書式で（プロジェクト版 2）**: ブロックの `surface_edits` を `{"surface": i, "set": {…}}` にした。`set` は面の書式と同じキー
  （`radius`・`c`・`conic`・`asph`・`toroid`・`medium`・`semi`（数か `"auto"`）・`t`・`aperture`・`before`・`after`・`action` など）で、書いたキーだけを変え、
  `null` は既定に戻す。面の種類は `shape`・空の `asph`（偶数次非球面）・値の無い `action` で変える。値はブロックの光の向きの符号で書き、展開がミラーの後では符号を変えて当てる（前はミラーの後は展開したシステムの符号）。
  座標ブレークは `{"coordinate_break": i, "set": {"coordinate_break": {"decenter": […], "tilt": […]}}}`（`coordbrk: true` はやめた）。
  状態の `surface_edits` は基本の上書きに足し、同じキーは状態が勝つ。`lensbench project upgrade` は名前を書き換えるが、ミラーの後の
  ブロックの `radius`・`c`・`t`・`asph`・`toroid` の符号は直さないので、そうしたブロックの上書きは書き換えた後に確かめる
