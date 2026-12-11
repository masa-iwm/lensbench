- **lensbench の .json のカタログをファイルで渡すと読めなかった**: `catalog-search`・`--lens-catalog` などに .json（.json.gz）の
  カタログのファイルを直に渡すと「a lens catalog in a format that can't be read」で止まっていた。フォルダで渡したときと同じに読む。
  名指しのファイルが無いとき・カタログでない .json（品も overlay も無い）のときは誤りにする
