- **スクリプトの表・図と引数の欄**: `lensbench_client.table(rows, name)`・`lensbench_client.figure(fig, name)` で、スクリプトの結果の表と
  図（serve の図の記述と同じ形。`System.run(..., figure=True)["figure"]` も、手で書いた dict も）を GUI のスクリプトのパネルに出す。
  スクリプトの頭に `# lensbench-arg: --trials 100  説明` と書くと、パネルにその引数の欄が出る。窓の外では表はタブ区切りで書き、図は何もしない
