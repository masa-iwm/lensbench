- **スクリプトの系を窓のタブに出す**: `lensbench_client.show(system, name)` がスクリプトの中で組んだ系（`lensbench.System` か系のファイル）を
  GUI のタブに出し（同じ name は置き換え）、`lensbench_client.progress(割合, 文)` がスクリプトのパネルに進み具合を出す。どちらも
  GUI の外で流したときは何もしないので、同じスクリプトが窓の外でも動く
