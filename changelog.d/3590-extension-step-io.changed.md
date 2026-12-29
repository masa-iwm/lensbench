- **拡張の雛形に step-io のプロファイルの設定を足した**: STEP の読み書きの step-io が依存に入り、最適化 3 のままだと Windows の
  release の組み立てで rustc がスタックを使い切って落ちることがある。写したリポジトリにも同じ 2 行を足す（移し方は `docs/changes.md`）
