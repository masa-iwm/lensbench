- **面の上書きにスパイダーの開口を書けない**: `surface_edits` で `"type": "spider"` を書くと、腕の数 `arms` を読めずにエラーになっていた
- **面の上書きの浮動開口で、半径を省くと 0 になる**: `surface_edits` で `{"type": "floating"}` と書くと、半径が黙って 0 になり光線が通らなかった。
  面に直接書いたときと同じく、面の半直径にする（serve の `edit` の `set_surface`・`insert_surface` も同じ）
