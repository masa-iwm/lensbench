- **serve: 場の文書はプロジェクトに**: `combo_get`・`combo_set`・`combo_edit` と `load` の `combo` をやめ、`doc_get`・`doc_set`・
  `doc_edit` にした。場の文書は読み込んだプロジェクトに、その後の `set`・`edit`・最適化の反映をブロックへ書き戻したもの
  （`doc_get` の `project`、書き戻せない変更は `notes`）。`doc_edit` の `ops` はブロックを id で指す操作（`set_block`・
  `set_air`・`insert_block`・`remove_block`・`set_project`、スキーマ `doc-ops`）。`undo`・`redo` の結果の `combo` は
  `project` に、段の名前の `{"combo": …}` は `{"doc": …}` になった。GUI の組合せの JSON を serve に渡すことはなくなった
