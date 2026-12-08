- **取り込みのブロックを `import` 1 つに（プロジェクト版 2）**: .zmx・系の取り込み（前の `"type": "zmx"`）とユーザーカタログの項目
  （前の `"type": "user"`）は `"type": "import"` で、出どころを `source` に書く: `{"file": {"path", "from", "to", "config", "state", "beam_path"}}`・
  `{"user": {"path", "item"}}`（ユーザーカタログのファイルの鍵も `catalog` から `path` に）。群 `groups`・絞り `stop`・置き方はブロックの直下のまま。
  状態で出どころを変えるときは `source` をまるごと書く。`lensbench project upgrade` が書き換える（状態の `set` も）
