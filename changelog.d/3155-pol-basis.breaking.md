- Rust の `lensbench_analysis::polgrid::basis_coeffs`・`obj_dir` を消し、入射の偏光の基底は `PolIn::basis`（`PolBasis`）で選ぶようにした。
  `PolGrid::trace` の引数に `PolBasis` が増えた
