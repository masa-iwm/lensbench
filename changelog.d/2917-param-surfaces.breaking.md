- **解析の引数の一覧に面の並びの型 `surfaces` が増えた**: serve の `analysis_args` と Rust の `ParamTy` に `surfaces` が入る
  （`rays` の `surface` など。前は `str`）。Rust で `ParamTy` を全部挙げて分けていたら `ParamTy::Surfaces` を足す。
  あわせて `lensbench_optim::Var::links` は `Link` になり、Python の `run_batch` の関数は `threads=1` でも主スレッドの外で呼ばれる
  （[移し方](https://masa-iwm.github.io/lensbench/changes.html)）
