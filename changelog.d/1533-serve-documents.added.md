- **serve で複数のシステムを開く**: 新しい method `doc_open`・`doc_close`・`doc_list` と、どの method にも使える params の `doc` で、
  1 つの serve に文書（システムと元に戻す段）を複数開ける。`doc` を省いた要求は今までどおり既定の文書に行く。別の文書の要求は互いに待たず、
  `cancel`・`stop`・`undo` は文書ごと。スレッドとメモリの上限は全部の文書で分け合い、別の文書の長い要求（`optimize` など）が同時に回るときは
  メモリの上限を割って使う（docs/serve.md の「文書を複数開く」）。Python のクライアントに `open_doc`・`with_doc`・`close_doc`・`doc_list`
