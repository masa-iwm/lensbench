- **系の値の書き方をそろえた（プロジェクト版 2・システムファイル版 3）**: アフォーカルは `"afocal": true` と単位 `"afocal_unit"`
  （`milliradians` など。前の `"afocal": "mr"`）。システムファイルの温度・気圧・屈折率の補正は、プロジェクトと同じ `system.environment` に
  まとめた。`lensbench project upgrade` が書き換える
- **屈折率の環境の補正の既定を「補正する」に**: プロジェクトの `environment.adjust_index` の既定を true にした（システムファイルと同じ）。
  基準温度が 25 °C のガラス（同梱の OHARA・HOYA）は 20 °C でも屈折率が変わり、それを使う系の結果が変わる（f≈48 mm の単レンズの焦点で
  S-BSL7 +1.2 µm、S-FPL51 −3.0 µm。N-BK7 は変わらない）。OpticStudio の既定（補正しない）とは違う。.zmx を開いたプロジェクトは .zmx の
  値（多くは `"adjust_index": false`）を書く
