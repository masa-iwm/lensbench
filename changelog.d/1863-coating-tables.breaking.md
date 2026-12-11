- **システムファイルの `coatings` はシステムの `coating_tables` に**: システムファイルの一番上の `coatings`（実測表・モデルのパス）は
  `system.coating_tables` に移り、一番上の知らない鍵は誤りになった。Python の `coatings=` はシステムの `coating_tables` の後に足す
