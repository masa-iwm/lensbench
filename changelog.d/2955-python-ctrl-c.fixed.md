- **Python の Ctrl-C と型スタブ**: `run_batch`・`zoom`・`swap_search`・`image_sim`・`run`（解析）・`merit_jacobian` が、計算の途中の Ctrl-C で止まらなかった。型スタブの
  `run_batch` の `progress`（dict 1 つを受ける関数）・`dz`（数 1 つ）・変数の範囲（片側だけ `None`）・`object`（無限遠では方向 (l, m, n)）を実装に合わせた
