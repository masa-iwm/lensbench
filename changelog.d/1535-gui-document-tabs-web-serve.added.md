- **文書のタブ（Web 版・serve --gui）**: Web 版は計算の Web Worker を文書で分け合い（中で文書ごとに場を持つ。文書を増やしても wasm の
  メモリは増えない）、別のタブ・窓に出したパネルも出した文書に付いたまま（題に文書の名前）。`serve --gui` の窓は serve の `doc_open` で
  開いた文書ごとにタブを出し、`doc_close` で閉じる。`gui_open` の `doc` でその文書のタブにする
