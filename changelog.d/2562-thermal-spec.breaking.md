- **Rust の API: 熱の構成の設定を `ThermalSpec` に 1 つに**: `lensbench_engine::ThermalReq` を消し、serve の要求（`thermal` と
  `write` の `thermal`）も `lensbench_core::thermal::ThermalSpec` を使う（欄と JSON の形は同じ、`docs/changes.md`）
