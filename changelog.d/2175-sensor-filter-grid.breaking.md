- **カタログのセンサのフィルタの Rust の型**: `lensbench_project::device_item::SensorFilter` の `Bayer`・`Polarizer` を
  `Grid(FilterGrid)` にまとめ、`PolarizerFilter::extinction` を `Option<CatalogQe>`、`CameraItem::sensor` を `Option<Box<SensorSpec>>` にした。
  カタログの JSON の形は変わらない（移し方は `docs/changes.md`）
