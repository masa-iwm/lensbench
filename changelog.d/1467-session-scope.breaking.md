- **Rust API の serve の場**: プロセスで共通の場を使う関数（`lensbench_engine::call`・`request`・`preview_layout`・`optimize_progress` など）を
  消した。場の値のメソッド（`Session::call` など）を使う。`lensbench_engine::global()` は `&'static Arc<Session>` を返す。CLI・serve・GUI・Python の
  動きは同じ
