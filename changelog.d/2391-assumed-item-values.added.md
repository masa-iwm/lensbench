- **カタログの品の寸法の出どころ**: 品の `specs` に `thickness_source`・`diameter_source`・`clear_aperture_source`
  （`page`・`step`・`family`・`assumed`）を書ける。見積り（`assumed`）の値を持つ品を置くと、展開の注意（CLI は標準エラーの
  `warning:`、serve・Python・GUI は読み込みの注意）に品と値ごとに 1 行を出し、GUI のカタログの一覧はその寸法に「≈」を付ける
