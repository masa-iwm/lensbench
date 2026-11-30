- **`serve --gui` の終わりの一時フォルダ**: JSON-RPC の `shutdown` で終えたとき・起こした CLI が終わったときも、窓を閉じたときと
  同じく非順次のゴーストの一時フォルダ（`%TEMP%\lensbench\nsc-ghosts-<PID>`）と組合せの作業のファイルを消す（今までは次の起動まで残った）
