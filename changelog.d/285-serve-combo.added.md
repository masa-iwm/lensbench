- **serve の組合せ**: GUI の組合せを serve の場の文書にする method `combo_get`・`combo_set`・`combo_edit` を足した。組合せは
  元に戻す段にも積み、`reload` で組み直す。組合せを置いている間は `set`・`edit` を受けず（`combo_edit` で変える）、最適化の結果も当てない
