- **Zernike 係数の種類のデフォルトを Fringe にそろえた**: `zernike`・`zernike-field` の解析（CLI・serve・Python・GUI のカード）と
  プラグイン `zernike` は、`kind` を省くと `fringe` で求める（前は `standard`。メリットファンクションの項は前から `fringe`）。種類を書いていない
  呼び出しと保存したカードは、エラーにならずに係数の値が変わる。前の値が要るときは `standard` を選ぶ（移し方は「壊れる変更」）
