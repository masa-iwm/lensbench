- **Rust の API: 3D のレイアウト図の答えを型に**: `lensbench_engine::Session::preview` は `Answer` を返す（前は `Value`）。`layout`・`preview`
  の 3D の図（`plane: "3d"`）の答えは `Answer::Layout3d`（網と光線を型のまま）。JSON は `Answer::into_json` で（`docs/changes.md`）。
  serve・Python・CLI の結果は変わらない
