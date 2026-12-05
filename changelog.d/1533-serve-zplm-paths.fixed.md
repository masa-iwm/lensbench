- **serve の `--root`・`--allow-remote` で、差し替え探索の項と spread・diff の中の zplm の項のファイルも確かめる**: これまでは `swap` の `terms` と、
  spread・diff の項の中の zplm の `file`・`macro_dirs` を確かめずに読んでいた
  （形の読めない zplm の項は、ファイルを限るときは確かめられないのでエラーにする）
