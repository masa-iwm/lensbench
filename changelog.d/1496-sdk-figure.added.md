- **SDK から図の記述**: `lensbench_sdk::analysis::figure`（図の記述の型）と `read_json` を再輸出した。外のクレートの拡張の解析も
  `Analysis::figure` で図を返し、GUI・レポート・CLI の `--plot` が同じように描く
