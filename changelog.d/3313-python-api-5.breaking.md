- **Python の `API_VERSION` は 5.0**: `System.mech_check`・`System.range_check` の引数 `grid` は `rays` に替わり、`System.zernike`・
  `System.zernike_field` の `kind` のデフォルトは `standard` から `fringe` になった。`lensbench.API_VERSION[0] == 4` を確かめている
  スクリプトは直す
