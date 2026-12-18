- **波長とウェイトを光源から（CLI・Python）**: システムの設定の「光源から」と同じ計算を解析 `source-waves` にした
  （`lensbench source-waves project.json --count 5`、Python は `System.run_file(path, "source-waves", count=5)`、serve の `analyze`）。
  光束の光源のスペクトル × 経路の終わりの検出器の QE から波長・ウェイト・主波長を返し、プロジェクトは変えない。GUI のボタンも同じ計算を呼ぶ
