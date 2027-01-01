# 別アプリとの解析ループ（serve・watch）

「lensbench で解析 → 別アプリでシステムを更新 → lensbench で再解析」のループを、毎回の起動・読み込み・前処理なしで回す。

| 方法 | 使いどころ |
| --- | --- |
| `lensbench serve` | システムを読み込んだまま待ち受け、JSON-RPC で値の変更・解析を繰り返す。どの言語からでも呼べる |
| `lensbench watch` | システムのファイルの更新を見張り、変わるたびに解析して結果のファイルを書く。ファイルしか扱えないアプリ向け |
| Python バインディング（`import lensbench`） | 同じプロセスの中で一番速く呼ぶ（[Python から使う](python-guide.md)） |

```sh
lensbench --threads 1 serve system.zmx --glass-dir catalogs      # 127.0.0.1:7010 で JSON-RPC（配列はバイナリ）
lensbench watch -- spot system.zmx --json --save out.json       # システムのファイルが変わるたびに再解析して書く
```

## serve

```sh
lensbench --threads 1 serve system.zmx --glass-dir catalogs            # 127.0.0.1:7010 で待つ
lensbench serve --port 0 --port-file port.txt                          # 空いているポート（最初の行と port.txt に出す）
lensbench serve --pipe lb1 system.zmx                                  # TCP の代わりにパイプ（下の「パイプ」）
```

- 起動すると最初の行に `{"listening": "127.0.0.1:7010", "port": 7010, "version": "..."}` を出す（`--pipe` なら `{"listening", "pipe", "version"}`）
- デフォルトは 127.0.0.1 だけで待ち受ける。認証はないので、ほかのアドレスは `--allow-remote` を付けたときだけ
- 要求で与えたパス（`load` の file・glass_dirs・lens_catalogs、`write` の path、`analyze` の save・out・coatings、`edit` のコーティングファイルと機構部品の STEP）の扱い:
  - デフォルト（localhost だけ）: そのまま読み書きする（同じユーザーからの要求なので）
  - `--root DIR`: DIR の下だけ（相対パスは DIR から。シンボリックリンクは先の実体で確かめる。出力先のフォルダはまだ無くてもよい。先の無いリンクも、指している所で確かめる）。外は `--root の外` のエラー。読み込むファイルの中のパス（プロジェクトの .zmx・カタログ・コーティングのファイル、.zmx のコーティングファイルやマクロなど。選んでいない状態・経路の中のものも）も同じ。ただし、起動した人が決めたものは DIR の外でも読む: 起動の引数のシステムが読むファイル（全部の状態・光束・経路の .zmx・カタログ・マクロと、コーティングファイルとそのフォルダのコーティング。起動と `reload` のときに調べる。システムのファイルが DIR の中にあるときは起動のときだけ）と `--glass-dir`・`--lens-catalog`、環境変数のガラス・マクロのフォルダ、STEP のキャッシュ
  - `--allow-remote` で `--root` なし: 要求ではファイルを読み書きしない。起動時に与えたシステムと、その読み方での `reload`・ファイルを書かない解析だけ。計算の間も、読むのは上の「起動した人が決めたもの」だけ
  - `--allow-remote` では、`cad_step` はカタログに書いた URL へ STEP を取りに行かない（キャッシュと共有の保管場所だけ）
- 同時の接続は 256 本まで（`--pipe`・`--http` もそれぞれ別に 256 本まで）。超えた接続には `too many connections` を返して閉じる
- 1 つの要求の配列の合計は `--max-request-bytes`（デフォルト 2 GiB）まで。形の積があふれるもの・上限を超えるものは確保の前に断り、接続を閉じる。メモリは届いた分だけ使う
- TCP の接続は、要求を送りかけたまま 60 秒黙ると閉じる（要求の間はいくら空いてもよい）。応答を受け取らないまま 10 分進まないときも閉じる
- 1 プロセスに文書（システムと元に戻す段の組）を複数開ける（下の「文書を複数開く」）。`doc` を省いた要求はデフォルトの文書に行く。システムを変える要求（`load`・`set`・`edit`・`undo` など）は文書ごとに 1 つずつ順に処理し、読むだけの要求（`get`・`surface`・`analyze`・`trace`・`layout` など）は複数の接続から並行に処理する。
  `optimize`・`tolerance`・`swap`・`zoom` は始めたときのシステムで回し、その間も他の要求を止めない（同じ文書のこれらどうしは 1 つずつ）。`optimize` の `apply` は、回している間にシステムが変わっていれば当てない（`notes` に出る）。
  `--threads 1` で 1 プロセス 1 スレッド（結果はスレッド数によらない）。`--max-memory 4G` で解析が使ってよいメモリの上限
  （プロセスで 1 つ。省略で環境変数 `LENSBENCH_MAX_MEMORY`、無ければ実メモリの半分。超える解析は `resource.memory` のエラー）
- `--cfg`・`--state`・`--beam-path`・`--lens-catalog` は CLI と同じ（システムの読み方。`load` でも選べる）

### 書式

1 行 1 要求の JSON-RPC 2.0（改行で終わる JSON）。応答も 1 行の JSON で、`elapsed_ms`（サーバーの中の処理時間）が付く。

```json
{"jsonrpc": "2.0", "id": 1, "method": "set", "params": {"values": {"3.t": 10.5}}}
{"jsonrpc": "2.0", "id": 1, "result": {"changed": ["3.t"]}, "elapsed_ms": 0.02}
```

配列はバイナリで渡す。ヘッダの `"bin"` に `{"name", "dtype", "shape"}` を並べ、改行のすぐ後にその順で生のバイト列を続ける
（リトルエンディアン、C 順。dtype は `<f8`・`<i4`・`|u1`・`|b1`（真偽）・`<c16`（複素数、実部・虚部の順））。要求・応答とも同じ形で、`bin` のないメッセージは JSON の 1 行だけ。
配列は共有メモリにも置ける（下の「共有メモリ」）。

```
{"jsonrpc":"2.0","id":2,"method":"trace","params":{"field":2},"bin":[{"name":"px","dtype":"<f8","shape":[1000]},{"name":"py","dtype":"<f8","shape":[1000]}]}\n
<px の 8000 バイト><py の 8000 バイト>
```

ヘッダの 1 行は 1 MiB まで（超えると接続を切る。大きな配列は `bin` か共有メモリで）。

エラーは `{"error": {"code", "message"}}`（-32700 JSON が読めない、-32601 method がない、-32602 引数のエラー、-32000 解析の失敗）。
計算のエラーには `data.kind`（`invalid` 値・状態が不正、`not_implemented` 対応していない機能、`io` 読込、`cancelled` 中断した）が付く（Python のクライアントは `RpcError.kind`）。
機械で見分けるときは `data.code` を使う（文は表示の言語で変わる）。今ある符号: `file.not_found`（ファイルが無い）・`file.is_folder`（フォルダを渡した）・`glass.not_found`（ガラス・ガラスカタログが無い）・
`project.state_not_found`（無い状態の名前）・`project.block_not_found`（無いブロックの id）・`project.bad_id`（ブロックの id に `/`・`:`・前後の空白がある、id が重なる）・`catalog.lens_not_found`（カタログに無い品）・
`argument.invalid`（状態・経路の指定のエラー）・`system.pupil_vignetted`（瞳の光線が像面に届かず、MTF などで瞳の大きさを決められない）・`system.all_vignetted`（視野の光線が全部ケラレ、像面に届く光線が無い。全視野の解析ではその視野を注意 `field N: …` にして飛ばす）・`system.chief_ray_missed`（主光線が像面に届かず、OPD の基準が決まらない。全視野の解析ではその視野を注意にして飛ばす。広い視野では光線エイミングを入れると届くことがある）・`system.opd_reference_missed`（光線が主光線の像点から射出瞳の距離より遠くを通り、参照球に届かないので OPD が決まらない。全視野の解析ではその視野を注意にして飛ばす）・`resource.memory`（解析の配列がメモリの上限を超える。上限は `--max-memory`・環境変数 `LENSBENCH_MAX_MEMORY`、デフォルトは実メモリの半分）。符号の無いエラーの `code` は種類と同じ。

### method

| method | params | result |
| --- | --- | --- |
| `ping` | | `version` |
| `describe` | | `version`・`protocol`（書式の版、今は 1）・`methods`（使える method の名前）・`analyses`（`analyze` に渡せる解析の名前）。クライアントがつないだ先の機能を確かめるのに |
| `progress` | | 処理している要求を待たずに答える。`running`（要求を処理しているか）・`optimize`（反復ごとのメリットファンクションの値）・`tolerance`・`swap`（(終えた数, 全体の数)）。走っていなければ null |
| `cancel` | | 処理している要求（読むだけの要求が並行に回っていれば、その全部）に途中でやめるよう頼む（待たずに答える。頼んだ要求があれば true）。解析・`zoom`・`thermal` は「中断した」のエラーで返る。最適化・公差・レンズの差し替えは止まらないことがあるので `stop` で止める |
| `stop` | `what`（`optimize`・`tolerance`・`swap`） | 最適化・公差・レンズの差し替えを止め、そこまでの結果を返させる（待たずに答える） |
| `gui_open` | `panel`（任意。パネルの名前）・`doc`（任意。文書）・`params`（任意。解析のパネルの設定） | `serve --gui` の GUI のウィンドウを前に出す（`doc` を与えればその文書のタブに、`panel` を与えればそのパネルも。`params` は `analyze` と同じ引数のオブジェクトで、そのパネルの設定を置き換える）。待たずに答える（true）。下の「GUI のウィンドウに出す（--gui）」。知らないパネルはエラー（-32602）、GUI が無いとき（ふつうの `lensbench serve`）もエラー |
| `doc_open` | 任意で `load` と同じ params | 新しい文書を作って id（`doc`）を返す。`load` の params を与えれば読み込み、その結果が `loaded`（無ければ null）。読めなければ文書は作らない。下の「文書を複数開く」 |
| `doc_close` | `doc` | 文書を閉じる（処理している要求に中断を頼み、作業のファイルを消す。回っている要求があれば、それが抜けてから消す）。`closed`。デフォルトの文書・閉じた id はエラー（-32602） |
| `doc_list` | | 開いている文書 `docs`（`doc`・`default`（デフォルトの文書か）・`file`（読み込んだファイル、無ければ null）・`rev`（版）・`running`（要求を処理しているか）） |
| `gui_url` | `panel`（任意。解析のサブコマンドの名前、デフォルト `layout`） | `--http` で配っている Web 版の画面で、その解析のパネルを開く URL（`url`）。別アプリがブラウザ（埋め込みのブラウザ部品でもよい）で開く。下の「ブラウザに出す（--http）」。`--http` なしではエラー |
| `load` | （下の節） | （下の節） |
| `reload` | `history`（`load` と同じ） | 同じ読み方でファイルを読み直す（`set` で変えた値は捨てる）。別アプリがシステムのファイルを書き換えた後に |
| `system` | | システムの概要（`load` と同じ。`notes` は読んだときの注意） |
| `undo`・`redo` | （下の節） | （下の節） |
| `history` | （下の節） | （下の節） |
| `get` | `param`（1 つ）か `params`（並び） | `value` か `values` |
| `set` | `values`: `{"3.t": 10.5, "G1.shift": 0.2}` か `[["3.t", 10.5], ...]` | `changed`（まとめて変える） |
| `motion_at` | `at`: `{"iris": 5.6}`（空の `{}` で外す） | 動き（ズーム・フォーカス）と絞りの位置を当てる。文書・読み込んだ値・元に戻す段は変えない。`rev`・`at`・`iris`・`at_notes`・`moved`。下の「動きと絞りの位置（motion_at）」 |
| `write` | `path`・`thermal`・`current_state` | 今のシステムを .zmx に書く（別アプリに渡す）。状態が 2 つ以上あれば全部の状態をコンフィグとして書き、`configs` に状態の名前を返す。`current_state` を `true` にすると今の状態だけ。`written`・`notes`（.zmx に書けず落とした・変えたものの注意）。`thermal` に `{"temps": [-20, 60], "pressures": [1, 1]}`（pressures は省略可）を与えると、温度の状態を作ったシステムを書く（読み込んだシステムは変えない、[エクスポート](export.md) の make-thermal） |
| `save` | `path` | 今のシステム（`set`・`edit` の後）をシステムファイル（.json）に書く。`written`・`system_hash`・`notes`（値が同じカタログのファイルが見つからず hash を書けないカタログ）。読み込んだプロジェクトの上には書けない（ブロック・状態・光束が失われるため。`write` も同じ。プロジェクトとして保存するのは `save_project`） |
| `save_project` | （下の節） | （下の節） |
| `write_back` | （下の節） | （下の節） |
| `save_range` | `path`・`from`・`to` | 今のシステムの面 from〜to と物体面・像面だけをシステムファイルに書く（範囲の外を参照するピックアップ・ソルブは外れ、絞りが外なら from を絞りに）。`written`・`surfaces`・`notes`（`save` と同じ） |
| `edit` | `ops`: 操作の並び（下） | システムを編集する。`notes`（外したピックアップなど）・`surfaces`（面の数）・`system_hash`。どれかが失敗すればシステムは変えない |
| `doc_get` | | 場の文書（`project`: 読み込んだプロジェクトに、その後の `set`・`edit`・最適化の適用をブロックの面の上書きとして書き戻したもの。ブロックの最後の面の厚みは後ろの空気のブロックの間隔に。.zmx・システムファイルを読んだ場は null）、書き戻せなかった変更の説明 `notes`、場の版 `rev`、元に戻す段の数と一覧（`history` と同じ） |
| `doc_set` | `project`（プロジェクトの JSON）・`glass_dirs`・`lens_catalogs`・`state`（任意、`load` と同じ。`null` は基本のシステム、省くと前と同じ状態） | プロジェクトを場の文書にしてシステムを組む（元に戻す段に積む）。`system`（概要）・`history`・`rev`。`--allow-remote` で場所を絞っていないときは使えない。中のパス（.zmx のレンズ・カタログ・機構部品のファイル）は絶対パスで、`--root` のときは root の下だけ（外を指せばエラー。上の「要求で与えたパス」） |
| `doc_edit` | `ops`: 文書の操作の並び（[スキーマ](schema/doc-ops.schema.json)）。`{"op": "set_block", "block": id, "fields": {…}}`（ブロックの項目を変える。null は消す。`surface_edits` を変えると、状態の `surface_edits` のうち基本と同じ値の項目は新しい値に合わせ、状態で変えた項目は残す。比べるのは面と鍵ごとの値で、`asph` のような並びは丸ごと同じときだけ合わせる。面の誤差 `figure_error` は中の項目ごとに比べる）、`{"op": "set_air", "after": id, "fields": {"t": 5}}`（ブロックのすぐ後ろの間隔。`after` を省くと前の絞りの後）、`{"op": "set_lead", "stop": {"type": "stop", "semi": 2.5}}`（前の絞り（先頭の id の無い絞り）を置く・置き換える。先頭の id の無い空気はその後ろの間隔になり、無ければ厚み 0 の空気を足す。`stop` を省くと外し、後ろの間隔は先頭の空気として残る）、`{"op": "insert_block", "block": {…}, "after"\|"before"\|"into": id}`（どれも省くと最上位の並びの最後。最後が検出器ならその前）、`{"op": "remove_block", "block": id, "air": false}`（消えたブロックを指す状態の値・ピックアップ・光束の折り返し・`surface_ops`・`glrs`・機構部品の `holds`・設計の変数と、消えたブロックをマウントにした合わせた印 `fitted` も消す。消えたブロックに置いた機構部品（`on`・`seat`・`gap`）とその後ろにつないだ部品（`after`）は部品ごと消し、名前を返事の `notes` に出す。視野の条件の面・合流が指していればエラー。`air` ならすぐ後に続く空気も消す。id のある空気を指す参照も消える）、`{"op": "replace_block", "block": id, "with": {…}}`（ブロックを同じ場所・同じ id のまま置き換える。種類が変わってもよい。ほかの所からの参照はそのまま）、`{"op": "move_block", "block": id, "after"\|"before"\|"into": id, "air": false}`（群への出し入れも。`air` ならすぐ後に続く空気もいっしょに動かす）、`{"op": "rename_block", "block": id, "to": id}`（id を指す参照と、設計の設定 `design` の変数の名前と、解析の引数の面・要素の名前と、合わせた印 `fitted` のマウントも直す。消した要素・面を指す解析の引数には `L1?:0`・`L1:1?` のように印を付ける）、`{"op": "group", "first": id, "last": id, "group": id}`（同じ並びの first から last まで、間の空気も群にまとめる）、`{"op": "ungroup", "group": id}`（中のブロックをその場所に戻し、群を指す状態の値などを消す。群の面を番号で指す所（機構部品・変数・解析の面・ピックアップなど）は、中のブロックの同じ面を指すようにする。面を決められない所は消し、消した部品は `notes` に出す）、`{"op": "merge_blocks", "first": id, "last": id}`（同じ並びの first から last まで、間の空気も 1 つの面の並び `surfaces` にまとめる。id は first。システムの面は変わらず、面を指す所は同じ面に付いて行く。まとめられない物・要素まるごとを指す設定があればエラー）、`{"op": "split_block", "block": id, "after": i, "to": id}`（面の並びを面 i の後の空気で 2 つに分ける。後ろの分の id は `to`、間は id のある空気のブロックになり、その厚みを指す所は空気に付いて行く。インポートした .zmx なら、ファイルの面の範囲 `from`・`to` を分けた 2 つのインポートにする。間隔は前のインポートの最後の面の厚みのままで、分けた所をまたぐピックアップ・ソルブは値になる（システムの注意に出る）。ファイルの中の場所 `file` は省けばファイルを読んで入れる）、`{"op": "reverse_group", "group": id}`（群を同じ場所で前後に[反転](project-file.md#群の反転)する。中のブロックの面の数と長さ `sizes` は省けばシステムを組んで測る。反転できない群はエラー）、`{"op": "renumber_surfaces", "block": id, "at": i, "remove": false, "coordbrk": false}`（ブロックの面 i の前に面を足す・`remove` なら面 i を消す前に、ほかの所の面の参照 `{"block": id, "surface": …}` の番号を付け替える。`coordbrk` なら座標ブレーク（座標ブレークだけを数えた番号）を指す参照 `{"block": id, "surface": …, "coordbrk": true}` と状態の座標ブレークの上書きを付け替える。設計の変数の名前 `id:面.種類` も付け替える。ブロックの中身は変えないので、続けて `set_block` で面を書く。消える面を指すピックアップ・光束の折り返し・状態の上書き・設計の変数は外し、`glrs` はデフォルトに戻す。視野の条件・機構部品・状態のシステムの値が指していればエラー）、`{"op": "renumber_groups", "block": id, "map": [null, 0, 1]}`（インポートの群 `groups` を消す・並べ替える前に、群を番号で指す所（状態のピックアップの `groups/i/…`・設計の変数の名前 `id.groups/i/…`・GUI の見え方 `gui.view.mc_order` の `zshift:i`）の番号を付け替える。`map` は前の群の番号ごとの後の番号で、null は消す群。消える群を指すものは外す。ブロックの中身は変えないので、続けて `set_block` で群を書く）、`{"op": "set_project", "fields": {…}, "rows": […]}`（システムの値。`fields`・`wavelengths` の行を足す・消す・並べ替えると、行を番号で指す所が同じ行に付いて行く: 設計の設定 `design` の項の `field`・`wave`・`wave2`、解析の引数 `field`・`wave`・`fields`・`waves`（実行のパネル・システムのまとめ・結果のカード）、主波長 `primary`、状態のピックアップと `ranges` の `fields/points/i/…`・`wavelengths/i/…`、`gui.view.mc_order`。消えた行を指す項・ピックアップ・範囲は外し、解析の引数には `2?` のように印を付ける（計算はエラーになる）。省いた番号はデフォルト（1 番目の視野・主波長）のまま。どの行がどこへ動いたかは、同じ値の行、無ければ同じ場所の行とみる。値で見分けられないとき（同じ値の行を足した・全部の行を書き換えながら並べ替えた）は `rows` に `{"list": "fields"\|"wavelengths", "map": [null, 0, 1]}`（前の行の番号ごとの後の番号、0 始まり、null は消した行。`state` を付けると、自分の並びを持つ状態の行）を書く。`"rows": []` はどの行も動いていない。同じ操作の `fields` に書いた `design`・`primary` などはそのまま使う。`states` をまるごと書くと、状態の番号・名前も名前でつないで付いて行く）、`{"op": "replace_blocks", "blocks": […]}`（ブロックの並びをまるごと置き換える。消えたブロックを指す参照は直さない）、`{"op": "add_state", "state": 名前, "from": 名前, "after": 名前}`（`from` の値を写す。状態を足す・動かす・消す・改名すると、設計の設定の構成の番号（`configs` が `"all"` のときの項の `config`・変数の `configs`）と状態の名前（`configs`・差し替えの `states`・ズームの `states`・解析の引数 `beam`・`beam1`・`beam2`・`beams`・`state`）が同じ状態に付いて行く。消えた状態の項は外し、引数には `B?` のように印を付ける。名前を並べた `configs`・`states` が空になるときは、その名前を残す）、`{"op": "move_state", "state": 名前, "after": 名前}`（`after` の状態のすぐ後へ。省くと最初へ）、`{"op": "rename_state", "state": 名前, "to": 名前}`、`{"op": "remove_state", "state": 名前}`、`{"op": "set_state", "state": 名前, "block": id, "fields": {…}}`（`block` を省くと状態のシステムの値。null は状態から外す。状態の `fields`・`wavelengths` の行を変えたときの `rows` は `set_project` と同じ）、`{"op": "set_picks", "state": 名前, "picks": […]}`（状態のピックアップ `picks` を置き換える。空は外す） | 場の文書に操作を当ててシステムを組み直す（どれかが失敗すれば何も変えない。操作で無い id を指す参照ができてもエラー）。何も変わらなければ `changed: false` と `rev`。書き戻せない変更（`doc_get` の `notes`）が残っているときはエラー（先に保存するか元に戻す）。読み込んだファイルの相対パスはそのフォルダからの絶対パスにする |
| `change_type` | `fields`（視野の種類 `angle`・`object_height`・`paraxial_image_height`・`real_image_height`）か `aperture`（開口の種類。プロジェクトの `aperture.type` と同じ名前）のどちらか 1 つ・`state`（その状態だけの値を替えるとき。省くと基本） | 視野・開口の種類を、光が変わらないように値を換算して替える `doc_edit` の操作 `ops` を作る。同じ種類の値を使う全部の状態と、動きの表の値も、状態・位置ごとに組んで換算する（`state` を付けると、動きの表がその値を持たなければその状態だけ）。視野は主光線、開口は光束の太さが同じになる値で、絞りの径 `float` にするときは絞りの半径を絞りのブロック（面）と状態・表に書く。`from`・`to`（替えた所の前後の値。視野は x・y の並び、開口は 1 つで、`float` は絞りの半径）、`left`（換算できずに残った、動きの表の量の名前）、`notes`（自分の値を持つようにした状態、前の種類のままの状態、外したピックアップ（同じ光が元の値の倍率で決まらなくなった物）、動きの位置で前と同じ光にならない状態など）。システムは変えない。`state`（省けば基本）の値を換算できなければエラー。いくつかまとめて替えるときは `changes` に {`state`, `fields` か `aperture`} の並びを渡す。前の変更を当てた文書に順に当て、`ops`（全部の操作）と `changes`（変更ごとの `was`（前の種類。もうその種類なら null）・`from`・`to`・`left`・`notes`、換算できなかった変更は `error` だけで飛ばす）を返す |
| `waves_from_source` | `beam`（光束の名前、省くと読み込んだ状態が光束ならそれ、無ければ唯一の光源）・`count`（作る波長の数 1〜24、デフォルト 5）・`qe`（デフォルト true。false で検出器の QE を掛けない） | 光束の光源のスペクトル（カタログの光源はその品の。光束をつなぐ光源はつなぐ元を追った表）に、光束の経路の終わりの検出器のセンサの量子効率（偏光していない光の QE）を掛けてシステムの波長とウェイトを作る。ウェイトは検出器があれば電子の数（パワー × QE × λ）、無ければ光源のパワーに比例し、分布の両端 0.1 % ずつを除いた範囲を同じ幅の `count` 個の区間に分けて、区間の積分をウェイト（最大 1、小数 4 桁）、重心を波長（0.01 nm に丸める）にする。光がほぼ無い区間は除く。QE が表なら表の範囲で切る。返すのは `wavelengths`（`um`・`weight`）・`primary`（ウェイトの最も大きい波長、1 始まり）・`source`・`detector`（検出器の id、無ければ null）・`beam`・`notes` と、それを当てる `doc_edit` の操作 `ops`（`set_project`。システムの状態（光束の状態か読み込んだ状態）が波長・主波長を自分の値（状態の `system`）で持てば、その状態の `set_state` で、`state` にその名前。最後に合わせた印を `fitted` に入れる `set_project`）。システムは変えない（当てた後は普通の波長とウェイトで、光源・センサを変えても付いていかない）。プロジェクトでなければ・光源にスペクトルが無ければエラー。波長とウェイトの計算は解析 `source-waves` と同じ |
| `aperture_from_source` | `beam`（`waves_from_source` と同じ）・`scale`（遠視野の 1/e² の NA の何倍を開口にするか、デフォルト 1） | 光束のファイバーの光源（`emission` の `fiber`、カタログの光源は品の値）の遠視野の 1/e² の NA（`mfd_um` で書いた光源は光束のシステムの主波長で λ/(π w₀)）の `scale` 倍を物体側の NA（開口 `na`、有効 6 桁）に、縁の強度が exp(−2 `scale`²) のガウスのアポダイゼーション（`{"gaussian": scale²}`。瞳の座標が sin θ に比例するとみた近似）にする。返すのは `na`・`fiber_na`・`gaussian`・`source`・`beam`・`state`・`notes` と、当てる操作 `ops`（`set_project`、システムの状態が `aperture`・`apodization` を自分の値で持てばその状態の `set_state`。最後に合わせた印を `fitted` に入れる `set_project`）。`mfd_um` の光源は、NA が主波長での値だと `notes` に出す（先に `waves_from_source` で波長を光源から作る）。システムは変えない。ファイバーでない光源・無限遠の物体・NA が 1 以上はエラー |
| `fit_camera` | `beam`（`waves_from_source` と同じ）・`mount`（マウントの面にするブロックの id。省くとフランジバックは合わせない）・`window`（デフォルト true） | 光束の経路の終わりのカメラ（センサがカタログのカメラの参照）の品の値でシステムを合わせる。`window`: 品のセンサの前の板（`camera.window`）を、両面に損失の無い理想コーティング `I.s=1,p=1` を付けた平らなレンズ（板の透過は品の QE か IRCF の `transmission` で数えるため。ゴーストに板の反射は出ない。品の板に `coating`・`coating_back` があればそのコーティングで足し、注意を出す） `<カメラの id>_<種類>`（id の無いカメラは `camera_<種類>`、同じ種類の 2 枚目からは番号を付ける）として品の順にカメラの前に足し、板の後ろの空気 `air_after_mm` は板のすぐ後ろの間隔のブロック `<板の id>_air` にする（材料の分からない板は足さず `notes` に出す。足す板の id がカメラの前の板の外で使われていればエラー）。`mount`: そのブロック（群なら群の最後の面）から像面（センサ）までの空気換算の長さ Σ t/n（主波長）が品の `flange_back_mm`（無ければマウントの規格の値）になるよう、マウントのすぐ後ろの間隔を変える。`mount` が無ければセンサの位置を変えないよう、板の並びのすぐ前の空気を足した板（後ろの空気を含む）の分だけ縮める。前に足した板（カメラのすぐ前に続く `<カメラの id>_<種類>` のレンズとその後ろの空気 `<カメラの id>_<種類>_air`）は今の品の板に置き換える（品を替えたら合わせ直せる）。`window` が false なら、前に足した板を外す（`mount` が無ければ、センサの位置を変えないよう前の空気を外した分だけ延ばす）。外れる板に状態が当てている値は一緒に外し、`notes` に出す。カメラは光束の経路の光が終わる並び（最上位か、BS のポートの先）の最後のブロックで、マウント・空気は同じ並びのブロックだけ。長さは状態を当てない基本のシステムで測り、基本のブロックを変える（光束の状態か読み込んだ状態があれば、その値は変えないと `notes` に出す）。状態がマウントのすぐ後ろの間隔の厚みだけを変えるなら、その状態の値もその状態のシステムで合わせる。状態がマウント自身・マウントの群の終わりの空気と入れ子の群・その後ろからカメラまでのブロックのほかの値を変えるならエラー（群の中のほかの要素の値は、群の最後の面から像面までの長さに依らないので見ない）。返すのは `camera`・`part`・`window`（足したレンズの id の並び）・`flange`（`flange_back_mm`・`standard` 規格の値を使ったか・`was_mm` 合わせる前の空気換算の長さ・`air_mm`・`mechanical_mm` 合わせた後のセンサの面までの機械の長さ・`plates_shift_mm` 機械の長さとフランジバックの差）・`notes` と、当てる操作 `ops`（最上位の並び全体の `replace_blocks`（BS のポートの先のカメラでも。変わらなければ無し）と、最後に合わせた印を `fitted` に入れる `set_project`）。システムは変えない |
| `fit_check` | なし | ボタンで合わせた値（`waves_from_source`・`aperture_from_source`・`fit_camera`。当てる `ops` の最後に、合わせた印をプロジェクトの `fitted` に入れる `set_project` が入る）が、今の光源・カメラにまだ合っているか。印ごとに同じ引数で合わせ直した値と今の文書の値を比べ（長さは 1 µm、ほかの数は相対 1e-6 まで同じとみる）、`checks`（`fit`・`beam`・`ok`・`note`）と、合っていない印の注意 `notes` を返す。印が無ければ空。合わせ直せない（マウントを消した・カタログのカメラでなくなった）ときも合っていないとして注意。同じ注意は `analyze` の結果の `warnings` の頭にも入る（システムの版ごとに判定を覚えて、`fit_check` と解析で使い回す）。システムは変えない |
| `notices` | なし | 読み込んだ文書の注意を 1 つの一覧にする（GUI の注意の一覧の中身）。`notices` の各行は `kind`（`fit`: ボタンで合わせた値が今の光源・カメラに合っていない（`fit_check` と同じ判定で、文は印ごとの `checks` の `note`。QE の無いカメラの注意は `no_qe` がカメラを指して出す）、`catalog`: カタログの品の値の出どころ（グラフから読んだ・ガウス近似のスペクトルなど）と引けない品、`motion`: 動きの表が、印の状態の値やその焦点距離と違ってきたことと、印の無い状態の視野・開口を表が別の値に替えること、`no_qe`: QE の無いセンサ（QE = 1 で計算）、`nominal_spectrum`: 公称の波長だけの光源、`mech`: 機構部品の当たり・はみ出し・重なりなど（`trace` の `fit` と同じ）、`model_glass`: カタログに無いガラスの代わりのモデルガラス（プロジェクトの `glass_stand_ins`）を今も使っていること、`coating`: 要素に名前を書いたコーティングのデータがどこにも無いこと（透過率・偏光を計算できない）、`glass_thickness`: ガラスの厚みが負（厚みの向きが逆で、計算は通るが実際のレンズの値ではない。解析の結果の `warnings` にも付く。指す物はガラスに入る面の要素）、`overlap`: 続くレンズ・ミラーの間の空気が、間の仮の面・絞りも通した合計で負（2 つが重なっている。物体・像面までは見ない。解析の結果の `warnings` にも付く。指す物は前の要素）、`temperature`: 温度が −150〜200 °C の外で、カタログのガラスの屈折率が外挿になること（屈折率を環境に合わせるシステムだけ。解析の結果の `warnings` にも付く）、`overfill`: 光束がレンズ・ミラーより太く、軸に一番近い視野の主波長の光線の 2 割より多くが通らないこと（解析の結果の `warnings` にも付く。指す物は一番多く止める要素）、`spill`: ミラーの数で固定したクリア半径の外で反射する光線があり、切られずに結果に入っていること（解析の結果の `warnings` にも付く。開口を付けたミラーと、`floating_clip` を切ったシステムでは出さない）、`macro`: 途中でエラーになって止まる・外して値で固定した ZPL マクロのソルブ（値は OpticStudio と同じで、書いた式の値ではない）、`load`: 読んだときの注意。インポートしたファイルの面・行の番号を言う文は頭に `import 名前: ` が付く）・`error`（エラーなら true、注意なら false）・`text`（英語の文）・`target`（指す物。`{"block": id}`・`{"source": id}`・`{"beam": 名前}`・`{"mech": 部品の名前}`、文書の全体と id の無いブロックなら無い）。並びは 合わせた値 → 動き → 光源 → 検出器 → 機構部品 → 代わりのモデルガラス → データの無いコーティング → 厚みが負のガラス → 重なるレンズ・ミラー → 室温から遠い温度 → 光束がレンズより太い → ミラーの縁の外の光 → マクロのソルブ → 読んだとき。光源と検出器は今の状態を当てた値で見る。システムは変えない |
| `surface` | `surface`（番号か名前、省くと全部） | 面の値（面の名前 `name`（`L1:0`。名前の無い面には無い）と `fields`、全部なら `surfaces` の並びと、レンズ・群の面の範囲 `units`（name・spans・auto、偏心・チルト `motion`（dx dy tx ty tz）・移動 `shift`・媒質の `dn`・`disp`（面ごとに違えば null）、公差のレンズなら `lens`（外径 `dia`・焦点距離 `efl`・ガラスの枚数 `glasses`・カタログのレンズのメーカー `vendor`・公差の設定でこのレンズを指すほかの名前 `aliases`））。値は文書のもので、動きの位置を当てている間は、位置で変わる項目の値を面ごとの `moved`（`fields` と同じ鍵）に足す |
| `surface_data` | `surface`（番号か名前） | 面のデータを全部の項目で（`data`。core の面の serde の形、屈折率 n は除く）と、その面のソルブ `solves`・ピックアップ `pickups` |
| `system_data` | （下の節） | （下の節） |
| `config_table` | | 状態の表: 状態の数 `n`・今の状態 `active`・行 `rows`（`param`・状態ごとの `values`・材料の行の材料の名前 `names`（values はその番号）・状態のピックアップ `picks`（`k`・`from`・`scale`・`offset`））。.zmx なら、ファイルのコンフィグの数 `zmx_cfgs` と読んだコンフィグ `zmx_cfg` |
| `config_diff` | | .zmx のコンフィグを表にする `edit` の操作 `ops`（各コンフィグを読み、コンフィグで違う曲率・コーニック・厚み・非球面・チルト偏心・dn・disp を行に）と、表にできない違い（ガラス・無視・半径・絞り・視野・波長）の `notes`、行の数 `rows`。システムは変えない |
| `analyze` | （下の節） | （下の節） |
| `analysis_args` | `cmd` | 解析のサブコマンドの引数の一覧（GUI の設定欄）: `args`（`name`・`type`・`default`・`unit`・`doc`、選択肢は `choices`、旗を繰り返すものは `repeat`）。`type` は `num`・`count`（0 以上の整数）・`int`・`flag`・`str`・`choice`・`nums`（数のカンマ区切り、JSON では並び）・`path`・`surface`（面: 番号か名前 `L1:0`。数字だけなら番号の数で渡す）・`surfaces`（面の並び: 番号か名前のカンマ区切り、JSON では並びも）。システムの読み方の引数は除く |
| `plugins` | | 登録された解析・検出器のプラグインの一覧: `plugins`（`name`・`kind`・`doc`・`needs_system`・`config`・`params`・`inputs`・`outputs`）。`params` は設定の項目の型・デフォルト（`analysis_args` の `args` と同じ形、個数の決まった並びは `len`）。CLI の `plugins --json` と同じ |
| `catalog_add` | （下の節） | （下の節） |
| `catalog_items` | `catalog` | `vendor`・`items`（`name`・`description`・`glass_catalogs`・`blocks`（ブロックの数）） |
| `catalog_edit` | `catalog`、`name`、`rename`・`description`・`delete: true`・`vendor`（どれか） | 項目の名前の変更・説明の変更・削除。結果は `catalog_items` と同じ |
| `catalog_fill` | （下の節） | （下の節） |
| `cad_step` | （下の節） | （下の節） |
| `catalog_step` | `files`（測る STEP のファイルの並び）、`hold`（部品が保つ光学素子の径の目安 mm、省略可）、`fold`（true で光軸を折る部品として測る。`hold` が要る） | `files`（ファイルごとに CLI の `catalog-step --json` と同じ測った値に `file`。読めないファイルは `file` と `error`）。GUI の未完の品を補うウィンドウの「STEP を測る」 |
| `plugin` | `name`、`config`（数・文字列・数の並び）、`inputs`（JSON の数の並び、入れ子で多次元）か bin | プラグインを 1 回呼ぶ。システムの要るもの（spot・mtf など）には読み込んだシステム（`set`・`edit` の後）とコーティングを渡す。出力は bin（`<f8`・`<c16`・`|b1`、形つき）、数 1 つの出力は `values` にも入れる。コーティングの注意（同じ名前のコーティングのどれを使ったかなど）は `warnings` |
| `trace` | `px`・`py`（bin か JSON の並び）、`field`（1 始まり）か `hx`・`hy`、`wave`、`last`、`global` | `rays`・`ok`・`hx`・`hy`・`wave`・`last`、bin に `x y z l m n opl`（<f8）・`err vig`（<i4） |
| `layout` | （下の節） | （下の節） |
| `layout_export` | （下の節） | （下の節） |
| `drawing` | `file`（`.html` は全部の図面を 1 つに、`.svg` は 1 枚ずつ）、`tolerance`（tolerance の JSON のオブジェクトか、そのファイル）・`catalog`（true でカタログ品も）・`elements`（描く要素の名前の並び）・`title`・`date` | `written`（書いたファイルの並び）・`elements`（`name`・`surfaces` [前, 後]・`part`）・`notes`。中身は CLI の `drawing`（[エクスポート](export.md)）と同じ。GUI の「要素の図面（ISO 10110）…」 |
| `report` | `file`（エクスポートする .html か .xlsx）、`title`（省略はシステムの名前）・`source`（表紙の「ファイル」に書く名前。フォルダは書かない。省略は読んだファイルの名前、空なら書かない）・`date`（省略は今日、端末の時間帯）・`no_analyses`（true で解析の図を省く）・`analyses`（載せる図の解析の名前の並び、省略は `spot`・`mtf`・`field-curvature`）・`layout_notes`（`"labels,dims"`・`"all"` で注記つきのレイアウト図を足す）・`layout`（節・シートの並び `{"items": [...]}`。形は CLI の `--layout` のファイル。省略はプロジェクトの `design.report`、それも無ければデフォルトの並び。`analyses` とは一緒に書けない） | `written`・`parts`（部品表の置いた品の数）・`notes`（書けなかった節）。読み込んだシステム（`set`・`edit` の後）のレポート。中身は CLI の `report`（[エクスポート](export.md)）と同じ。状態の節・シートは、状態ごとのシステムにも読み込んだ後の変更を当てる。GUI の「システムのレポート（HTML）…」「システムのまとめ（Excel）…」 |
| `optimize` | （下の節） | （下の節） |
| `tolerance` | （下の節） | （下の節） |
| `zoom` | （下の節） | （下の節） |
| `zoom_from_states` | | `zoom` の設定の初めの値を、状態の今の値から: `quantity`（`efl`、物体が全部の状態で有限なら `pmag`）・`states`（`name` と今の値 `value`）・`vars`（状態で違うパラメータの `name` と状態ごとの `values`。群の移動が違えば群の移動だけ、違わなければ間隔。ソルブ・ピックアップで決まる物は入れない）・`notes`。状態の無いシステムはエラー |
| `motion_from_states` | `name`・`role`（`zoom`・`focus`）・`axis`（`efl`・`pmag`・`object_distance`・`free`）・`states`・`vars`・`steps`（10）・`solve`（true）・`min_gap`（要素の間隔の下限 [mm]、0）・`merit`・`reference`・`rings`・`stopped_as_vignetted`。どれも省ける | 状態から動きの表を作る（[ズームカーブ](zoom.md#状態から動きを作る)）。`motion`（プロジェクトの `motions` に入れる形）・`solved`・`points`・`notes`。文書は変えない |
| `focus_curve` | `vars`（要る）・`linked`（`[{"name", "ratio"}]`）・`near`・`far`・`points`（11）・`distances`・`zoom`・`state`・`name`・`min_gap`（動かす量が 2 つ以上のときの間隔の下限 [mm]、0）・`focus`（`image`・`paraxial`）・`merit`・`reference`・`rings`・`stopped_as_vignetted`。距離の null は無限遠 | フォーカスカーブを解く（[ズームカーブ](zoom.md#フォーカスカーブ)）。`motion`（プロジェクトの `motions` に入れる形）・`moved`・`zoom`・`curves`・`zoom_spread`・`notes`。文書は変えない |
| `thermal` | `temps`（足す状態の温度 [°C]）・`pressures`（足す状態の気圧 [atm]、省くと今の気圧）・`housing_tce`（鏡筒の線膨張係数 [1e-6/°C]、省くと伸びない） | 温度の状態を作って表にする（読み込んだシステムは変えない。.zmx に書くのは `write` の `thermal`、規則は[エクスポート](export.md) の make-thermal）。状態 1 が今のシステムの `configs`（`temperature`・`pressure`・焦点距離 `efl`・実光線の作動 F 値 `wfno`（`info` の `wfno` と同じ）・像面から近軸の像までの距離 `focus` [mm]。主波長、無限大は null）、状態の表の行 `rows`（`config_table` と同じ形）、使った `housing_tce`（指定しなければ null）、`warnings` |
| `swap` | （下の節） | （下の節） |
| `configs` | | 重ねて描ける状態: `cfgs`（.zmx のコンフィグの数）、`states`（プロジェクトの状態の名前）、`beams`（光束の名前。`states` と同じく選べる）、`paths`（今の状態で BS のとれる経路） |
| `echo` | 任意の bin | 同じ bin を返す（通信の時間を測る） |
| `glasses` | `glass_dirs`（並び、省略可。LENSBENCH_GLASSCAT も使う） | `catalogs`（名前・パス・数）、`glasses`（`name`・`catalog`・`nd`・`vd`・`dpgf`・`formula`・`range_um`）。`dpgf` は AGF の ΔPgF（無ければ null）、nd・vd はカタログ温度の分散式から |
| `lenses` | （下の節） | （下の節） |
| `catalog_search` | `lenses` と同じに加えて `kinds`（品の種類の並び）・`vendor`・`text`・`specs`（`名前>=値` などの並び、CLI `catalog-search --spec` と同じ書き方）・`fits`（径 [mm]。その光学素子が入る機構部品だけ、CLI `--fits`） | `lenses` と同じ形で、条件に合う品だけ |
| `shutdown` | | サーバーを止める |

- パラメータの名前は Python の `get_param`・`set_param` と同じ（`3.t`・`STOP.r`・`lens2.tx`・`G1.shift` など）
- `analyze` で動くのは、解析の登録簿の解析（info・spot・wavefront・zernike・ghost・mtf・mtf-focus・mtf-field・mtf-map・iris-table・motion-curve・motion-check・cam-table・geo-mtf・huygens-mtf・rms・rms-map・full-field-aberration・psf・surface-mtf・
  color-psf・color-focus・bokeh・camera-correction・encircled・line-spread・rays・pop・mech-check・elements・interference・nsc・pst と、拡張（`Extensions::analysis`）で足した解析）と `coatings` だけ。
  最適化・公差・差し替え・ズーム・レイアウトのエクスポートは専用のメソッド（`optimize`・`tolerance`・`swap`・`zoom`・`layout_export`）で。
  設定の JSON をそのまま渡す。鍵は CLI の旗の `-` を `_` にしたもの（`-` のままでもよい）、値は型のまま（数・`true`・数の並びは配列・
  パスの並びは配列）。前の受け方の数の文字列（`"2"`）・カンマ区切りの文字列（`"10,20"`）・1 つのパスも受ける。`json` は読み飛ばす。
  知らない鍵・読めない値は要求のエラー（−32602）。引数の一覧とデフォルト値は `analysis_args`。
  `{"cmd": "mtf", "field": 2, "freqs": [10, 20]}` は `lensbench mtf <システム> --field 2 --freqs 10,20` と同じ。
  システムの読み方（`cfg`・`state`・`beam_path`・`glass_dirs`・`lens_catalogs`）は `load` で選ぶ（`analyze` で与えるとエラー）。
  値がオブジェクトの設定（センサの設定など）はオブジェクトのまま渡す（CLI では JSON の文字列で渡す）
- `trace` の結果は最後の面（`last`、省くと像面）のローカル座標、`global: true` ならグローバル座標。`err`・`vig` が 0 の光線が通った光線。
  `opl` は幾何的な光路長。コアの追跡とビット一致する
- `edit` の操作は `op` と引数（面は番号か名前）で、一覧は下の「edit の操作」の表。
  例: `{"ops": [{"op": "insert_surface", "at": 3, "surface": {"r": 50, "t": 5, "material": "N-BK7"}}]}`
  操作の形はスキーマ [edit-ops](schema/edit-ops.schema.json)（レンズ・群の `define_unit`・`set_unit`・`remove_unit`、機構部品の `add_mech`・`set_mech`・`remove_mech` も）。
  知らない操作・キー・型の合わない値は、どの操作も当てる前に invalid params（-32602）のエラー（「操作 2 (set_stop): unknown field …」）
- `load` はシステムファイルも読める（`format` が `lensbench-system` の .json）。ガラスのカタログは `glass_dirs`・システムファイルのフォルダ・
  LENSBENCH_GLASSCAT から探す
- 数は JSON から丸めずに読む（Python の `float` を送れば同じ f64 が届く）
- 像面距離などの解き（ソルブ）のあるシステムでは、値を変えてから元に戻すと、解きを前の値から解き直すので 1e-14 程度の差が残ることがある

### 長い method の params・result

#### `load`

- params: `file`、`cfg`・`state`・`beam_path`・`glass_dirs`・`lens_catalogs`・`history`・`step`（省略可。`history: "push"` の段の名前。`{"gui": 名前}` で積む。GUI がシステムを変えて組み直すとき）・`strict_macros`（省略可。true で .zmx のマクロのソルブを解けなければエラー、CLI の `--strict-macros`）・`at`（省略可。`motion_at` と同じ。省くと、`history` が `clear` なら位置なし、`push`・`keep` なら今の位置を当て直す）
- result: システムの概要（面の数・視野・波長など）と `notes`（読んだときの注意: プロジェクトの展開・分散式・マクロ・.zmx の読めなかった行など。CLI では標準エラーに出るもの）、`blocks`（プロジェクトの id のあるブロック・群ごとのシステムの面の範囲 `{id, forward: [[最初, 最後], …], back, turned}`。群が中のブロックより先、`back` はミラーの復路の範囲、`turned` は光束の `turn` で折り返したレンズの `[システムの面, レンズの面の番号]`（折り返しが無ければ出ない）。BS はミラーで戻って BS を通る面も BS の範囲（口の先の面は入らない）。面を足す・消す `edit` の後は空。`system` の結果にも）。`history` は元に戻す段の扱い: `clear`（デフォルト、段を空に）・`push`（前のシステムを 1 段積み、開くを `undo` で戻せる）・`keep`（段はそのまま）。`push`・`keep` は結果に `undo`・`redo`・`undo_list`・`redo_list`

#### 動きと絞りの位置（`motion_at`）

- params: `at`（動きの名前と位置のオブジェクト。`iris` は F 値で、意味と絞り方は[使い方](cli.md)の「絞りの位置」。ほかの名前はプロジェクトの[動き](project-file.md#動き)で、`null` は無限遠。与えたものだけが当たり、`{}` で全部外れる）
- result: `rev`・`at`（当てている位置）・`iris`（`f_number`: 当てた F 値、`open`: 開放の F 値、`clamped`: 開放より明るい値を頼まれて開放で止めたか、
  `aperture`: 絞った開口（`type`・`value`。プロジェクトの `aperture` の形で、絞り径で書いたシステムは入射瞳径に直す）、
  `vignetting`・`apodization`: 絞って求め直したケラレ係数（プロジェクトの `fields` の `vignetting` の形）とガウスのアポダイゼーション（変わったときだけ）。
  アフォーカルなど F 値の無いシステムは null）・`at_notes`（注意）・`actual`（動きを 1 つだけ当てていて、当てたシステムの焦点距離か倍率が位置の数と 0.2 % より違うとき、動きの名前 → その値）・`moved`（動きの位置が決めている量。住所（`G2.shift`・`L1:0.c`・`object_distance`）→
  `motion`: 動きの名前、`value`: 位置での値で、無限遠は null。動きを当てていなければ `{}`）。同じ 5 つは `load`・`system`・`set`・`edit`・`undo`・`doc_set`・`doc_edit` などの返事のシステムの概要にも入る
- 当てられない位置（知らない動き、0 以下の F 値など）はエラーで、前の位置のまま
- 位置を当てたシステムで計算するのは `analyze`・`layout`・`layout_export`・`trace`・`plugin`・`report`・`write`。`get`・`set`・`edit`・`surface`・`system_data`・`save`・`save_project`・
  `optimize`・`tolerance`・`swap`・`zoom`・`thermal`・`drawing`・`doc_*` は、位置を当てない文書の値で動く
- `set`・`edit`・`undo`・`reload`・`doc_set`・`doc_edit` の後も同じ位置を当て直す（状態を変えても選んだ F 値が残る）。当てられなくなった位置は外して、`at_notes` に理由を出す

#### `undo`・`redo`

- params: `steps`（まとめて戻す段の数、省略で 1）
- result: 読み込んだ後の `set`・`edit`（最適化の結果を当てたものも）を 1 段ずつ元に戻す・やり直す（100 段まで、同じパラメータの `set` が 1 秒以内に続けば 1 段、戻した後に変えるとやり直す段は消える、`load`・`reload` で空。`history: "push"` で読んだときは読む前のシステムも 1 段）。`surfaces`・`system_hash`・残りの段の数 `undo`・`redo`。開く・読み直すを越えて戻した・やり直したときは `loaded`（そのシステムの概要、`load` の結果と同じ）。戻した後の場の版 `rev`、プロジェクトを読んだ場は戻した後の場の文書 `project`（`doc_get` と同じ）と書き戻せなかった変更の説明 `doc_notes`。`set`・`edit` の結果にも `undo`・`redo`

#### `history`

- params: なし
- result: 元に戻せる段・やり直せる段の数 `undo`・`redo` と、その変更 `undo_list`（新しい順）・`redo_list`（次にやり直す順）。set は `{"set": [名前]}`、開く・読み直すは `{"open": ファイル名}`・`{"reload": ファイル名}`、GUI（serve --gui）でシステムを変えた・戻したは `{"gui": 段の名前}`、`doc_set`・`doc_edit` は `{"doc": "set"}`・`{"doc": "edit"}`、edit は `{"edit": [{op, surface, param, fields（項目の名前）…}]}`。`set`・`edit`・`undo`・`redo` の結果にも

#### `save_project`

- params: `path`
- result: 読み込んだプロジェクト（.json）に、読み込んだ後の面の変更（`set` の面の値 `3.t`・`3.c`・`3.radius`・`3.thickness` など。非球面係数 `3.a4`・Zernike・偏心などの面のパラメータは、変わった面のデータの項目、`edit` の `set_surface`・`set_surface_data`・`set_material`・`set_stop`・`add_solve`・`add_macro_solve`・`add_pickup`・`remove_solve`・`remove_macro_solve`・`remove_pickup`）を、面を足したブロックの `surface_edits`・`surface_ops` として書き足して書く。面はどのブロックの何番目の面かで戻す。書き戻せない変更（面を入れる・消す `edit` とその後の変更、座標ブレーク・復路の面、後ろの空気へ書けないブロックの最後の面の厚み（偏心・チルトのあるブロック、往復するブロック、状態で間隔を変える空気、群の最後の面。ほかは後ろの空気のブロックの間隔の増分として書く）、往復するブロックの最後の面の材料（同じ）、ピックアップの元・ソルブの参照が id の無いブロックの面、レンズ・群・システムの設定、`set` の面でないパラメータ、書き足すと今の状態・経路でプロジェクトが展開できなくなる上書き（往復するブロックの面の前後の偏心、ミラーの面の dn など））は書かずに `notes`。書いたプロジェクトは必ず読める。往復するブロックの面の値は復路の面にも当たる（編集したシステムでも、復路の面は往路の面のピックアップなので同じ）。`written`・`notes`

#### `write_back`

- params: `ops`: 操作の並び（`edit` と同じ形）
- result: 読み込んだプロジェクトに ops を `save_project` と同じく書き戻し、面の上書き・操作が変わったブロックを返す。保存も、読み込んだシステムの変更もしない（GUI のシステムの面の表が要素に当てて組み直す）。ソルブ・ピックアップは同じ面・量のものを 1 つにまとめ、ブロックの元（.zmx など）にあるものを置き換える・外すときは外す操作も置く。`blocks`（`id`・`faces`（`surface_edits`・`surface_ops`）・`last_surface`（ブロックの最後の面の番号。この面の厚みはブロックの後ろの間隔。今の状態・経路の光路に無いブロックは null）、id のあるブロックだけ）・`notes`

#### `system_data`

- params: なし
- result: システム全体の設定: `data` に name・wavelengths（µm）・weights・primary（0 始まり）・fields（x y w vdx vdy vcx vcy van）・field_type・field_norm・projection（射影方式、デフォルト `"tan"`。形は[プロジェクトファイル](project-file.md)と同じ）・aperture・telecentric・aiming・afocal・afocal_unit・floating_clip（浮動開口でケラレさせるか、デフォルト true）・mech_clip（機構部品でケラレさせるか、デフォルト true）・temperature・pressure・adjust_index・glrs・ropd・aim_pupil・input_pol・coating_file。core のシステムの serde の形

#### `analyze`

- params: `cmd` と CLI と同じ引数。`figure: true` で結果に図の記述を足す（`save` とは一緒に使えない）
- `image_at`（省略可。像面で決まる解析だけ）: 途中の面を像面にして計算する。`{"surface": "L1:1", "offset": 2.5, "afocal": false}`（`surface` は番号か名前、`offset` は mm か `"focus"`）。
  読み込んだシステムは変えない。[途中の面での評価](analysis.md#途中の面での評価像面を途中の面に置く)
- result: CLI の `--json` と同じ結果。`figure: true` なら `figure`（GUI・レポート・CLI の `--plot` が描くのと同じ図の記述。形は下の「図の記述」、図の無い解析は null）を足す。干渉（`interference`）は下の「干渉の解析」。`coatings` は読み込んだシステム（今の状態、.zmx でなくても）のコーティングの境界で、引数は `table`（実測表・モデルを足す）と `table_rows`（true で表のコーティングの行も返す）だけ: `coating_file_path`・`wavelengths_um`・`interfaces`（`surface`・`key`・`kind`・`note`）・`needs_table`（実測表が要る境界の KEY）・`auto_coatings`・`registered_coatings`・`notes`（同じ名前のコーティングの優先などの注意）・
  `available`（システムで使えるコーティングの名前 `coat` と由来 `origin`: `system`（システムに書いた表）・登録したコーティングの一覧の名前・コーティングファイルやフォルダのファイルの名前・`store`（フォルダの目録 `lbcb-remote.json` で共有の保管場所から取るコーティング）。
  使われる順に並び、同じ名前は先のものだけ。GUI のレンズデータのコーティングの列の候補）。
  `table_rows` が true なら `tables`（表のコーティング: `coat`・`origin`（`system` はシステムに書いた表で、プロジェクト・カタログのコーティングを表にしたものも含む。ほかはコーティングファイルの名前）・`rows`（`[入射角 deg, 波長 µm, Rs, Rp, Ts, Tp]`）・`phase`（行ごとの位相 `[rs, rp, ts, tp]` deg。位相が無ければ空）。GUI の「システムの表のコーティングを写す」）

#### `catalog_add`

- params: `catalog`（ユーザーカタログのファイル）、`name`、`blocks`（ブロックの id の並び: 1 つか、最上位の並びの範囲の最初と最後）か `mech`（機構部品の名前）、`description`・`replace`・`vendor`（省略可）、`kind`（`mech` だけ。品の種類 `tube`・`cage_plate`・`mount`・`rod`・`spacer`・`retaining_ring`・`adapter`。省略は種類なし）
- result: 読み込んだプロジェクト（状態を当てて）のブロック・範囲（間の空気も）を項目に保存する（CLI の `catalog-add --block`）。ブロックの面の表の変更（`surface_edits`）はレンズの面に焼き込む。`mech` は機構部品（名前が同じ部品が 2 つ以上あればエラー）の寸法（カタログの品ならその品の寸法。寸法にねじの名前がどれも無ければ品の仕様のねじの系列を `thread` に写す）を機構部品の項目にする（GUI の機構部品の寸法の「製品として保存…」）。ファイルが無ければ作る。結果は `catalog_items` と同じと `added`

#### `catalog_fill`

- params: `catalog`（未完の品のあるカタログ）、`item`、`out`（補足のカタログのファイル。無ければ作る）、`thickness`・`diameter`（mm。径は数か [幅, 高さ]。足りない値の分）、`from`（`page`・`step`・`manual`）、`frame`（省略可。枠付きの品の枠。ユーザーカタログの `mech` と同じ形）・`frame_reversed`（光は枠の z の大きい端から入る）、`spec`（省略可。仕様表の値 `thickness`・`diameter`・`mount_thickness`・`mount_diameter`・`clear_aperture`）・`glass_visible`（STEP のガラスと枠が 1 つの立体で、ガラスの径が見えている径）
- result: 未完の品（`missing` のある項目）に値を足して `out` に同じ型番の普通の品として書く。`frame` は品の `frame` に入れる。`spec` があれば、ガラス・枠の寸法と仕様表の値を比べ、0.05 mm より違う項目（有効径は枠の最小の穴より大きい時）を `notes` に書き、品に有効径が無ければ `spec` の有効径を入れる。`out` は 1 つのメーカーの品だけ。結果は `catalog`・`item`・`vendor`・`specs`・`notes`・`frame`・`frame_reversed`

#### `cad_step`

- params: `catalog`（ユーザーカタログ）、`item`、`cache`（省略可。キャッシュのフォルダ。省略で CLI の cad-step と同じデフォルトの場所。`--root` のときはその中だけ）
- result: 品の STEP を 1 件だけ取ってキャッシュに置く（キャッシュ → 共有の保管場所 → `cad.step` の配布元の順。保管場所は docs/project-file.md。`--allow-remote` では配布元へは行かない）。結果は `item`・`url`・`path`（キャッシュのファイル）・`cached`・`source`（`cache`・`store`（共有の保管場所から）・`vendor`・`vendor_uploaded`（配布元から取り保管場所にも上げた））・`store_notes`（保管場所を読めない・上げられない理由）・`measured`（catalog-step と同じ測った値）・`notes`（簡易外形の長さ・外径・外形の形との食い違い。空なら合う）。取れなければエラー（品ページの URL を添える）。Web 版は取りに行かず、キャッシュ（`/cad`）にある STEP を測るだけ（GUI が共有の保管場所から取ってキャッシュに入れる）。無ければエラー

#### `layout`

- params: `field`・`wave`（1 始まりの並び、省略は全視野・主波長）、`plane`（見る面 `yz`・`xz`・`3d`、デフォルト `yz`）、`unfold`（true で光路に沿って展開、2D だけ）、`whole_rays`（true で像面まで届く光線だけを描く。途中の開口・機構部品（`mech_clip` が false でも）・エラーで止まる光線は除き、その数を結果の `hidden_rays` に書く）、`fan`（`y`・`x`・`cross`・`grid`・`ring`、デフォルトは見る面の向き、3d は `ring`）、`rays`（デフォルト 7、ring は 12）、`first`・`last`、`color`（光線の色分け `field`・`wave`・`cfg`。与えると結果に `color`）
- `at`（省略可。`motion_at` の `at` と同じ形）を書くと、今の位置の代わりにその位置を当てた図を返す。当てている位置は変えない。`layout_export` も同じ
- `image_at`（省略可。`analyze` の `image_at` と同じ形）を書くと、途中の面での評価の像面の位置を、結果の `plates` に `kind: "evaluation"`（名前は `EVAL`）で足す。光線は変えない。
  置けないときは描かずに、結果の `notes` に理由を書く。`layout_export` も同じ
- result: 見る面の断面（[z, y] の点、`xz` なら [z, x]）: `plane`、`solids`（レンズ・ミラー、`surfaces`。状態・経路を重ねたときも今のシステムの面の番号で、今のシステムに無い面は null）、`plates`（像面・物体面・理想レンズ、像面の検出器のセンサの外形 `kind: "sensor"`（名前は検出器の id、`pts` は両端の 2 点）。[エクスポート](export.md)）、`rays`（`field`・`wave`・`px`・`py`・`vig`・`err`・`pts`、機構部品に切られる光線は `faint`: 切られる点の `pts` での番号。`mech_clip` が false ならそこから後ろを薄く描く）、`surfaces`（`vertex`・`stop`・`mirror`・`semi`・`t`・`depth`＝頂点の、見る面に垂直な座標・`axis`＝その面を出た後の光軸の向き（光の進む向きの単位ベクトル。見る面の 2 つの成分と垂直な成分。偏心・チルトした要素を出ると元の光軸に戻る））、`points`（光軸の上の点。システム全体の近軸の量で、`kind` は `focal`・`principal`・`nodal`・`pupil`・`paraxial_image`・`stop`、`image_side` は像空間の点（`pupil` なら射出瞳）、`value` は面 `surface`（物体空間は面 1、像空間は像面）からその空間の光軸に沿った位置 mm（面の間は厚みで数える）、`at` は図の位置（見る面の 2 つの成分と垂直な成分）、`axis` は軸の向き、`semi` は瞳・絞りの半径、`wave` は波長（瞳は主波長、ほかは描く波長のうち主波長か先頭）。無限遠なら `value`・`at` は null。断面図だけ）、`units`（レンズ・群の名前 `name` と面の範囲 `spans`、動き `motion`・`shift`、読み込みで付けた名前（lens1 …）なら `auto: true`）、`blocks`（`load` と同じブロック・群ごとの面の範囲。GUI は要素の面をこれで引く。インポートの中の最後の面の後ろに厚みがあれば `tail` に、最初の面の前に長さがあれば（先頭が空気のカタログの品など）`head` に mm で入り、前後の空気との間にその長さがある）、`configs`（重ねた状態の名前）。GUI のレイアウト図。`cfgs`（.zmx のコンフィグの番号）・`states`（状態の名前）・`beam_paths`（BS の経路）・`beams`（プロジェクトの光束）を並びか `"all"` で与えると、その状態を重ねる（CLI の `layout --cfgs/--states/--beam-paths/--beams` と同じ）。.zmx のコンフィグは読み込んだシステムの状態の表から作るので `set`・`edit` の変更が入る（表を読めなかった .zmx と、プロジェクトの別の状態・経路は、読んだときのファイルから作って変更を当て直す。状態で値の違うパラメータの `set` は当てずに `notes` へ）。読み込んだ後にファイルを書き換えても `reload` までは読んだときのもの。`with_current`（名前）を与えると、選んだ物に今のシステムが無いとき、今のシステムも最初（`cfg` 0）に描く（名前は今の経路か状態。どちらでもなければ与えた名前）。`offset` [dx, dy, dz] で状態 k を k 倍ずらす。光線の `cfg` は状態の番号（0 始まり）。`unfold` はミラー・BS の反射ごとに後ろをミラーの頂点の接平面で鏡映し、折れる前の光軸の延長に並べ直す（`surfaces` の `vertex` も展開した位置、結果に `unfold: true`。座標ブレークの点は光線から除く）。`plane: "3d"` は断面の代わりに `meshes`（立体・面の網: `kind` は `glass`・`mirror`・`image`・`object`・`paraxial`・`sensor`、`surfaces` [前, 後]、`pos` は [x, y, z] を平らに並べた mm、`tris` は 3 つずつの番号）と `rays`（`pts` は [x, y, z]）、`surfaces`（`vertex` [x, y, z]・`stop`）・`units`（断面と同じ）・`configs`。`mech_detail: true` で、3D の機構部品を取った品の STEP の詳しい形で描く（キャッシュに STEP の無い部品は簡易外形。描けずに除いた面があれば、その数を `missing_faces` に書く）

#### `layout_export`

- params: `file`（エクスポートするファイル。形式は拡張子で `svg`・`png`・`dxf`・`gltf`・`glb`・`obj`・`stl`・`step`・`stp`）と `layout` と同じ引数（状態の重ね描き・`offset` も）。2D の形式は `plane` の面（`3d` なら `yz`）、3D の形式は 3D の場面（`unfold` は無視）。`color`（デフォルトは重ね描きなら `cfg`、ほかは `field`）・`width`（PNG の横幅 px、デフォルト 1600）・`segments`（周方向・面の線の分割数、デフォルト 64）・`rings`（3D の半径方向の分割数、デフォルト 16）・`tube`（3D の光線の管の半径 mm）・`mech_detail`（true で機構部品を取った品の STEP の形で書く。3D の形式は三角形、STEP は元の立体を写す）・`notes`（2D の注記: `"labels,dims"`・`"all"`・`"none"`）・`note_size`（文字の高さ px、4〜200）・`note_digits`（寸法の小数の桁、0〜6）・`background`（SVG・PNG（動画の連番も）の背景 `"white"`・`"transparent"`、デフォルト `"white"`。GIF はいつも白）。CLI の `layout -o` と同じエクスポート
- `motion`（動きの名前）を与えると、その動きに沿った断面図の動画を `file`（`gif` か、連番にする `png`）に書く（連番の画像も、前からあれば上書きする）。`frames`（片道のコマの数、デフォルト 30）・`fps`（GIF の 1 秒のコマ数、デフォルト 15）。ほかの動きと絞りは今の位置（`at` があればそれ）のまま、図の範囲は全部のコマで同じ。result は `written`（最初のファイル）・`files`（書いたファイルの並び）・`format`・`frames`・`notes`
- result: `written`（パス）・`format`・`solids`（立体の数）・`rays`（光線の数）・`hidden_rays`（`whole_rays` のとき、除いた光線の数）・`notes`（状態を当てられなかった説明、STEP に写した品の長さを mm に直せなかった実体など）。GUI のレイアウトのエクスポート

#### `optimize`

- params: 設定は CLI の `optimize`・Python の `System.optimize` と同じ型（`lensbench_design::dls_spec::OptimizeParams`、知らないキーはエラー）。`vars`（`"7.t"`・`"7.t=0.5:3"` か `{"name", "lo", "hi", "configs"}` の並び）、`merit`（`spot`・`wavefront`・`none`）・`rings`・`reference`、`terms`（CLI の `--term` と同じ JSON の項の並び）、`configs`（.zmx のコンフィグ番号か状態の名前の並び。省けば読み込んだシステムだけ）、`iters`・`jac`（`auto`・`fd`・`forward`）・`qr`・`gtol`・`active_set`（[最適化](optimize.md) の反復の設定）、`stopped_as_vignetted`（止まった光線をケラレた光線と同じく除く）、`starts`・`seed`・`keep`・`spread`（[大域の探索](optimize.md#大域の探索)、`starts` が 2 以上で回す）、`hammer`（[Hammer](optimize.md#hammer): `rounds`・`seconds`・`batch`・`temperature`・`patience`。`{}` でデフォルト、`rounds`・`seconds` とも 0 なら `optimize_cancel`・`stop` で止めるまで回す。CLI・Python では断る）、`glass`（[ガラスの置き換え](optimize.md#ガラスの置き換え): `surfaces`・`catalogs`・`candidates`・`passes`）、`apply`
- result: 減衰最小二乗。`names`・`x0`・`x`・`merit0`・`merit`・`spot_unit`（スポットの大きさの単位。ふつうは `mm`、アフォーカルは `mrad` などの角度の単位、状態で違えば空。像がスポットの `merit0`・`merit` もこの単位。`tolerance`・`zoom`・`focus_curve`・`swap` の結果にも付く）・`history`・`iterations`・`stop`、`terms`（項ごとの `value0`・`value` と値の意味 `value_kind`（目標のある項は量そのもの `quantity`、ない項は √Σr² の `rms`）、メリットファンクションへの寄与 [%] `contrib0`・`contrib`（ウェイト × Σ残差² の全体に対する割合）、瞳の光線を並べる項は最適化の後の光線の数 `rays`（`total`・`vignetted`・`stopped`）、デフォルトのメリットファンクションの項は `default: true`）、`own0`・`own`（`x0`・`x` を、名前の指す面・空気だけの値にしたもの: 光の進む向きの符号で書き、合わさったほかの間隔を除く。プロジェクトのその項目に書ける）、`applicable`（読み込んだシステムの状態に効く変数。`{"on": false, "off": "air"}` で外したレンズの厚みは、その状態にレンズが無いので `false`。`apply` では、残した空気の長さだけを合わせて変える）、`configs`（変数ごとの効くコンフィグ・状態の番号の並び。params の `configs` の並びの 1 始まり、全部に効く変数は null。[状態で値の違う変数](optimize.md#状態で値の違う変数)は、同じ名前が値の違う状態の数だけ並ぶ）。`apply: true` なら効く変数を読み込んだシステムに `set` する（`applied`。ガラスの置き換えで変わった材料も当てる。選んだガラスがシステムのガラスの表に無ければ何も当てず `notes` に書く）。大域の探索を回したときは `global_search`（`ran`・`failed`・`best_start`・`solutions`）、ガラスの置き換えを回したときは `glass`（`changes`・`materials`・`tried`・`merit_before`）が付く。他の状態は、.zmx なら読み込んだシステムの状態の表から（変更が入ったまま）、表の無い .zmx とプロジェクトの状態は読んだときのファイルから作って読み込んだ後の変更を当てる（当てられない `set` は `notes`）。GUI の最適化パネル

#### `tolerance`

- params: `lensbench tolerance --spec` と同じ JSON（`trials`・`seed`・`dist`・`preset`・`catalog`・`lenses`・`groups`・`tols`・`compensators`・`merit`・`terms` など、`lensbench_design::tolerance`）に加えて `configs`（optimize と同じ）。`along`（[動きに沿った公差](tolerance.md#ズームフォーカスの動きに沿った公差)）とは一緒に使えない
- result: モンテカルロ公差。`nominal`・`merit`（統計）・`cdf`（メリットファンクションの昇順）・`terms`（項ごとの統計と `cdf`）・`compensators`（試行ごとの `values` も）・`tilt_magnitudes`（tx・ty の組の大きさ [分]）・`merit_values`・`sensitivity`（公差ごとの lo・hi のメリットファンクションの変化、悪い順）・`rss_estimate`・`correlation`・`failed`・`errors`・`configs`・`worst_config`（状態か動きの位置ごとの統計と、いちばん悪い所の統計）・`along`（動きの位置）。読み込んだシステム（set・edit の後）を使う。進み具合は `tolerance_progress()`、中止は `tolerance_cancel()`

#### `zoom`

- params: 設定は CLI の `zoom`・Python の `zoom` と同じ型（`ZoomParams`、知らないキーはエラー）。`configs`（状態の名前か .zmx のコンフィグ番号の並び、省けばすべて）・`vars`（`"G2.shift"`・`"G2.shift=-5:20"` か `{name, lo, hi}`）・`efl` か `pmag`（状態ごとの目標の並び、`null` は目標なし。CLI の書き方 `"95,-,130"` も可）・`steps`・`min_gap`（動く要素の間隔の下限 [mm]、0）・`merit`・`reference`・`rings`・`iters`・`tol`・`method`（`penalty`・`lagrange`）・`qr`・`gtol`・`active_set`・`stopped_as_vignetted`
- result: ズームカーブ（CLI の `zoom --json` と同じ: `quantity`・`vars`・`path`・`warnings`。`path` の点の `own` は変数の値を要素の値にしたもの）と `notes`。読み込んだ後の値の変更は各状態のシステムにも当てる

#### `swap`

- params: `lensbench swap --spec` と同じ設定（`slots`・`vars`・`merit`・`reference`・`rings`・`iters`・`efl`・`state`・`max_count`）、`project`（プロジェクトの JSON。省けば読み込んだファイル。`--allow-remote`・`--root` では使えない）、`top`（50、0 はすべて）・`threads`・`count_only`
- result: カタログレンズの差し替え。`count`・`done`・`failed`・`cancelled`・`seconds`・`slots`（所ごとの候補）・`results`（メリットファンクションの小さい順、CLI と同じ行）。`count_only` なら `count`・`slots` だけ。読み込んだシステムのガラス・レンズカタログのフォルダを使う。GUI のレンズの差し替えパネル

#### `lenses`

- params: `lens_catalogs`（.zmx のファイル・フォルダの並び）、`glass_dirs`
- result: `lenses`（`vendor`・`part`・`efl`・`diameter`・`thickness`・`elements`・`pieces`（ガラスの枚数、貼り合わせは 2 枚以上）・`surfaces`・`glasses`・`mirror`・`aspheric`（非球面かコーニックのある面があるか）・`curv`（最初のレンズの前・後ろの面の曲率 [1/mm]）、読めなければ `error`）。efl はカタログの値、無ければ主波長の近軸の値。レンズの無いミラーは `mirror: true` とミラーの面の `radius`・`conic`（efl は −radius/2）。`kind` は `lens`・`mirror`・`splitter`。フォルダの中の lensbench 形式のカタログ（ユーザーカタログの .json）の項目も並べ、`source`（`catalog` の絶対パス・`item`）、`description`、ミラー・BS のコーティングの `coat`、BS の中身の `splitter`（`form`・`size`・`glass`・`ratio`・`ar` など。経路・向きは除く）を付ける。`category`（品の種類: lens・mirror・splitter・polarizer・waveplate・window・filter・prism・other）、.json の品の `url`・`specs`・`tags`・`spec_source`・`checked`、同じメーカーの .json の `overlay`・`url_template` で足した値も付ける。面の並びだけの品は `kind: "surfaces"`（`jones` は Jones 面があるか）。未完の品（`missing` のある項目）は `kind: "incomplete"`・`incomplete: true`・`missing`（分かっている `diameter`・`thickness` は仕様から）で、同じメーカー・型番の普通の品があれば並べない。カタログのカメラ・光源の品（ブロックとして置けない品）は `kind`・`category` が `camera`・`source` の行で、品の中身の `camera`（と引いたセンサ `sensor`・量子効率 `qe`）・`light`、`placeable: false` を付けて並べる（`catalog_search` の結果も同じ）

### edit の操作

| op | 引数 |
| --- | --- |
| `insert_surface` | at・surface（面の値: type comment t c r k asph cx material coating semi mech chip ignore aperture cb cb_order cb_return focal jones dn disp） |
| `delete_surface` | surface |
| `set_surface` | surface・fields |
| `set_surface_type` | surface・type、 `set_material` surface・material |
| `set_stop` | surface |
| `add_pickup` | dst・src・what（c r t k p1〜 dn disp semi before0〜4 after0〜4）・scale・offset・from（元の量、省くと what） |
| `remove_pickup` | dst・what、 `add_solve` surface・kind（marginal_height など、Python の add_solve と同じ名前）・value・other（別の面）・param・macro（macro_curv・macro_thick のマクロの名前か番号） |
| `remove_solve` | surface・what（t か c） |
| `add_macro_solve` | surface・macro（システムのマクロの名前か番号）・what（k・semi・mech・p1〜。コーニック・クリア半径・機械半径・面タイプのパラメータを ZPL マクロで解く） |
| `remove_macro_solve` | surface・what（k・semi・mech・p1〜。add_macro_solve で置いたマクロのソルブを外す。値は今のまま） |
| `set_param` | param・value |
| `set_config_count` | n |
| `set_config_row` | param・values |
| `set_config_materials` | param（`N.material`）・names（状態ごとの材料の名前） |
| `set_config_coatings` | param（`N.coating`）・names（状態ごとのコーティングの名前、空はコーティングなし） |
| `add_config_row` | param（どの状態も今の値。材料・コーティングの行は今の名前）、 `remove_config_row` param |
| `insert_config` | at（新しい状態の番号 1〜n+1）・from（値を写す状態、省略は今の状態、pickup なら 1）・pickup（true で新しい状態を from のピックアップに。OpticStudio の Insert Configuration with Pickups） |
| `remove_config` | k（状態が 1 つになると表を消す） |
| `set_config_pickup` | param・k・from・row（省略可）・scale（デフォルト 1）・offset（デフォルト 0）（状態 k の値 = 状態 from の値 × scale + offset。row を書くと表の別の行 row（同じ量の種類の行、例 `T2` → `T3`）の状態 from（k と同じでもよい）の値から写す。OpticStudio が拾うのは上の行・前か同じ状態からだけなので、ほかは .zmx に値だけ書く。ピックアップの状態の値を直接変えると外れる） |
| `remove_config_pickup` | param・k |
| `make_thermal` | temps（足す状態の温度 [°C]）・pressures（足す状態の気圧 [atm]、省くと今の気圧）・housing_tce（鏡筒の線膨張係数 [1e-6/°C]、省くと伸びない）。今の状態を状態 1 にして温度の状態を作る（[エクスポート](export.md) の make-thermal） |
| `set_config` | k（表の操作でない操作・`set` で表の行の値を変えると、今の状態の列も変わる） |
| `set_system_data` | data（`system_data` の data と同じ形で、書いた項目だけ変える。波長・視野の数も変えられる） |
| `set_surface_data` | surface・data（`surface_data` の data と同じ形で、書いた項目だけ変える。開口 ap・前後のチルト偏心 before・after・面タイプの形のデータ zern grid bin1 bin2 grating x xy（バイコーニックの X 断面と XY 多項式）cylf grin もここで。stop・mirror・n は変えない）。開口は `{"type": "circular", "max": 3}` か null、inf は `{"$f": "inf"}` |

`glasses`・`lenses`・`catalog_search` は読み込んだシステムと関係なく使える（GUI のカタログブラウザ）。

### 干渉の解析（interference）

`analyze` の `cmd` に `interference`（単色の干渉縞）を渡すと、CLI と同じ引数・同じ結果を返す。

```json
{"method": "analyze", "params": {"cmd": "interference", "beam1": "1", "beam2": "2", "mode": "detector"}}
```

- 2 つの光束は `load` の `cfg`・`state` によらず、`beam1`・`beam2`（.zmx は状態の番号、プロジェクトは状態・光束の名前）で選ぶ。省いたときの決まりは [CLI](cli.md) と同じ。`beams`（光束の名前をカンマで区切るか `all`、`mode` は `detector`）なら 3 本以上の光束を重ねる（偏光なしでは光束ごとの瞳の平均の透過率を強さにかける。`beam_weight`）。
  光束ごとにシステムのファイルをその状態で読み、読み込んだ後の変更（`set`・`edit`）を順に当てる
- `set` のパラメータで、その光束のファイルの値が読み込んだシステムの変える前の値と違うもの（状態の表で状態ごとに値が違うもの）は当てず、
  結果の `notes` に書く。例: 状態 1 を読み込み、試料の腕だけの厚みを `set` すると、参照（状態 2）の厚みは変えない
- プロジェクトの別の状態・BS の経路のシステムでは、変更の面を番号でなく、どのブロックの何番目の面かで探す（状態で前のレンズを外して
  面の番号がずれても、変えたレンズの面に当たる）。その状態に無い面（外したレンズの面、状態で面の数が変わったブロックの面など）への変更は当てず、結果の `notes` に書く。
  面を入れる・消す `edit` も同じ面の前・その面に当てる（当てられなければ、後の面の変更は当てない）
- `reload`・`load` で変更の記録も消える。変更がなければ CLI と同じ（ビット一致）
- `"grid": true`（CLI の `--grid`）で結果にグリッド `grid` も入れる（番号 j·nx + i、行 j は +y の向きで j = 0 が下、データの無い画素は null）。GUI の図はこれを使う
- 拡張の解析（`lensbench_engine::register`）は、システムの読み方（`Cx::source`）で別に読んだシステムにも読み込んだ後の変更が当たる

### 図の記述（figure）

`analyze` に `figure: true` を渡すと、結果の `figure` に解析の図の記述が入る（GUI の結果のカード・レポート・CLI の `--plot` が描くのと同じもの。
図に要る設定、たとえば波面の `map` や干渉の `grid` は与えなければ足す）。Python は `System.run(..., figure=True)`（解析ごとのメソッドも同じ）と
`lensbench.plot_figure(fig)`（matplotlib で描く）。形:

- `Figure`: `title`（文）・`notes`（文の並び、図の上の断り書き）・`warnings`（文の並び、結果への注意。GUI は図に描かず、カードの題の行の印から見せる）・`views`（見方の並び。GUI は札で選び、エクスポートは全部を縦に並べる）・`wavelengths`（システムの波長 µm、波長の色に使う）
- `View`: `label`（札の名前）・`notes`・`columns`（1 行に並べるグラフの数）・`panels`・`key`（図の下の凡例: `label`・`tone`・`stroke`）
- `Panel`: `title`・`x`・`y`（軸: `label`・`unit`・`include`（必ず入れる値）・`range`（決めた範囲）・`ticks`（名前の目盛り `at`・`label`））・
  `series`（折れ線: `name`・`tone`・`stroke`（`solid`・`dashed`・`dotted`）・`points`（[x, y]、NaN で線を切る）・`legend`・`dots`（線でなく点の印））・
  `rules`（縦横の線: `vertical`・`at`・`tone`・`stroke`）・`cursor`（`x`・`y`、カーソルで読む軸）・`legend`・
  `image`（色の図: `w`・`h`・`values`（w × h、行 0 が上 = +y、NaN は透明）・`extent` [x0, x1, y0, y1]・`colors`（`viridis`・`cool_warm`・`gray`）・
  `range`（色の範囲）・`value`（値の名前）・`log`（対数でも見せてよい）・`fringes`（値が波面で、干渉縞でも見せてよい）・`rgb`（色そのもの、あれば values の代わり））・
  `bars`（棒: `name`・`tone`・`bars`（[x, 高さ]）・`width`・`labels`）・`equal`（縦横の縮尺を同じに）・
  `table`（表の行 `label`・`value`（どちらも文）。あればグラフの代わりに表を描く）
- `tone`（色の意味）: `{"kind": "field", "n": 1}`（視野、1 始まり）・`{"kind": "wave", "n": 1}`（波長、1 始まり）・`{"kind": "index", "n": 0}`（並び、0 始まり）・`{"kind": "ref"}`（参照の弱い線）・`{"kind": "ink"}`（文字と同じ色、レンズの外形など）
- 文: `{"key": "Field {}", "args": ["1"]}`。`key` の `{}` を `args`（文字、または入れ子の文）で順に埋める。`key` は英語（訳は描く側で）

GUI のスクリプトの実行（`lensbench_client.figure`）はこの形を読む。読むときは、文は文字だけ（穴の無い `key`）でもよく、省いた項目は
デフォルト（線の `tone` は並びの最初、`legend` は true）、数の並びの null は NaN。

### ブラウザに出す（--http）

`--http PORT` で、Web 版の画面（`scripts/build_web.sh` の出力。`--web-dir`、デフォルトは exe の隣の `web/`）も配る。
別アプリは `gui_url` で受けた URL をブラウザで開くと、serve のシステムの解析のパネルが 1 枚のウィンドウに出る。

```sh
lensbench serve system.zmx --http 7011                    # 最初の行に "http": 7011 が入る
```

```python
lb = Client.spawn("system.zmx", args=["--http", "0"])   # 空いているポートで
url = lb.gui_url("spot")    # "http://127.0.0.1:<port>/?panel=1&main=...&ws=1&cmd=spot"
webbrowser.open(url)
```

- ウィンドウは Web 版の「別のウィンドウ」と同じ作りで、計算はウィンドウ（ブラウザ）が自分でする。serve は WebSocket（`/ws`）でシステムの写しを送るだけで、
  `set`・`edit`・`undo` などでシステムを変えるたびに送り直す（ウィンドウは追って解析し直す）。ウィンドウでの設定（解析の種類・視野など）はウィンドウの中だけ
- 写すのは平たいシステムファイルと、そのガラスのカタログのファイル。プロジェクトの状態の切り替え・コーティングのファイルはウィンドウでは使えない
- 今出せるのは解析のパネル（`analyze` の名前）だけ
- 安全のため:
  - デフォルトは 127.0.0.1 だけで待ち受ける（`--host` と同じ。ほかは `--allow-remote` のときだけ）。Host の見出しが localhost の名前でなければ断る（DNS の付け替えで、よそのページから読ませない）
  - WebSocket は URL の `main=` の token が合うときだけつなぐ。token は起動ごとの乱数で、`gui_url` の答えにだけ入る。同じ Host から開いたページ（Origin）だけ
  - 画面のファイル（wasm・JS）は token なしで配る（中身は公開の Web 版と同じ）。ウィンドウに届くのはシステムで、ウィンドウから serve のシステムは変えられない
  - `--allow-remote` では Host を確かめない。認証は token だけで通信は暗号化しないので、信頼できるネットワークだけで

### GUI のウィンドウに出す（--gui）

`--gui` で、serve と同じプロセスに GUI のウィンドウも出す（実行ファイルの隣の `lensbench-gui` を起こし、その中で待ち受ける）。
ウィンドウと serve は同じ場を見る: 外からの `set`・`edit`・`doc_edit` はウィンドウのシステムに出て（GUI が場の文書をシステムにして組み直す。システムに書き戻せない変更はウィンドウのシステムに出さない）、ウィンドウでの変更は serve の要求にも見える。

```sh
lensbench serve system.zmx --gui --port 0     # 窓が系を開いてから、最初の行（準備ができた知らせ）を出す
```

```python
lb = Client.spawn("system.zmx", args=["--gui"])
lb.gui_open(panel="spot")      # 窓を前に出し、スポットのパネルを出す
```

- システムのファイルを与えると、serve が読んだ後にウィンドウも同じファイルをシステムとして開き、それを serve の文書にする（`doc_get` で読める）。
  準備ができた知らせはウィンドウが読み終えてから（30 秒で打ち切る）
- `gui_open` の `panel` は解析でないパネルの名前（`catalog`・`layout`・`settings`・`lens data`・`multi configuration`・
  `optimize`・`swap`・`tolerance`・`zoom`・`thermal`・`script`。大文字小文字は問わない）か、解析の名前（`spot` など、拡張の解析も）。
  `settings` はプロパティ（選んだ物の欄。何も選んでいなければシステムのプロパティ）。
  1 枚だけのパネルはあれば表に出し、解析は同じ解析のパネルがあればそれを、無ければ足す
- `params`（解析の `panel` のときだけ）は、そのパネルの設定を置き換えて計算し直す: 欄のある引数は欄に、`field`・`wave` は視野・波長の選びに、
  欄の無い引数と入れ子の値は「詳細（追加の引数の JSON）」に入る（与えなかった引数はデフォルトに戻る）。解析でないパネルに与えるとエラー（-32602）
- 文書（`doc_open`）を開くとウィンドウにその文書のタブが増えて同じシステムを開き、`doc_close` で閉じるとタブも閉じる。`gui_open` の `doc`
  （`"default"` はデフォルトの文書）でそのタブにする（ウィンドウで閉じたタブも出し直す）。ウィンドウで閉じたタブは serve の文書を閉じない。
  ウィンドウで新しく作ったタブは serve の文書の表に入らない
- ウィンドウを閉じると serve も終わる。serve がエラーで終わるとウィンドウも閉じる。`lensbench serve --gui` を止めるとウィンドウも閉じる
- `--allow-remote`・`--root` とは使えない（ウィンドウはユーザーのファイルを読み書きするので、要求のファイルを制限できない）
- ウィンドウでシステムを変えて組み直すと、serve の段にも `{"gui": 段の名前}` で積む。serve の `undo` で戻すとウィンドウが追う（ウィンドウの段には「serve から」で積む）。
  元に戻す段は serve の 1 本だけ: ウィンドウの元に戻す・やり直す（Ctrl+Z・Ctrl+Y、上の帯の履歴）は serve の `undo`・`redo` を送り、ウィンドウの履歴の一覧は serve の `undo_list`・`redo_list`。
  serve の外から戻してもウィンドウから戻しても同じ段が動く。ウィンドウで別のファイルを開くと serve の段は空から（開く・新規の段はウィンドウが持ち、戻すと前の文書を開き直す）

GUI のウィンドウから流すスクリプトは逆向きにつなぐ: GUI が自分のプロセスでパイプの serve を待ち受け、スクリプトは
`Client.from_env()`（環境変数 `LENSBENCH_GUI`）でつなぐ。method は同じで、`shutdown` だけ断る（[GUI のスクリプト](gui.md#スクリプト)）。

### 文書を複数開く

1 つの serve で複数のシステムを開いて並べて回す（比べる・片方を最適化しながらもう片方を解析する）。

```json
{"jsonrpc": "2.0", "id": 1, "method": "doc_open", "params": {"file": "b.zmx", "glass_dirs": ["catalogs"]}}
{"jsonrpc": "2.0", "id": 1, "result": {"doc": "d1", "loaded": {"surfaces": 9, ...}}, "elapsed_ms": 3.1}
{"jsonrpc": "2.0", "id": 2, "method": "analyze", "params": {"doc": "d1", "cmd": "spot"}}
```

- どの method も params の `doc`（`doc_open` の id）でその文書に行く。`doc` を省くか `"default"` ならデフォルトの文書（起動の引数で読んだシステム。
  `doc` の無い今までの要求・結果は変わらない）。閉じた・無い id はエラー（-32602）
- 文書ごとの物: システム・元に戻す段・版 `rev`・システムと作業のファイル・長い要求の順番待ち・`progress`・`cancel`・`stop`（`doc` の文書の要求だけに効く）。
  別の文書の要求は互いに待たない（片方の `optimize` の間も、もう片方の `set`・`analyze` が返る）
- 全体で分け合う物: スレッド（`--threads` の数のプールを全部の文書で使う。文書を開いてもスレッドは増えない）と、メモリの上限（`--max-memory`）。
  長い要求（`optimize`・`tolerance`・`swap`・`zoom`）が別の文書で同時に回るときは、上限をそのとき回っている長い要求の数で割る
  （2 つなら半分ずつ。見積もるたびに数え直すので、先に始めた要求も、後の要求が始まった後の配列は割った上限で見積もる。既に取った配列は数えない）
- 要求で与えたパスの扱い（`--root`・`--allow-remote`）と計算のデフォルトはデフォルトの文書と同じ
- `--gui` のウィンドウは文書ごとにタブを出す（下の「GUI のウィンドウに出す（--gui）」）。`--http` のウィンドウが見るのはデフォルトの文書だけ
- `shutdown` は全部の文書の作業のファイルを消す

### パイプ

`--pipe NAME` で TCP の代わりにパイプで待ち受ける。書式・method は TCP と同じ。

- Windows: 名前付きパイプ `\\.\pipe\NAME`（NAME が `\\.\pipe\` で始まればそのまま）。同じ PC からだけつなげる（リモートの接続は断る）。
  開けるのは起動したユーザー・SYSTEM・管理者だけ（ほかのユーザーは読むだけもできない）。同じ名前のパイプが既にあれば起動しない
- ほかの OS: NAME のパスの Unix ドメインソケット（0600、起動したユーザーだけ）。前に止まったサーバーのソケットが残っていれば作り直す（ソケットでないファイルがあれば起動しない）
- 要求で与えたパスは localhost の TCP と同じに扱う（`--root` が効く）

### 共有メモリ

大きい配列は、ストリームで送る代わりに共有メモリに置ける（Windows・Linux）。クライアントが区画を作り、名前を渡す。

```
{"jsonrpc":"2.0","id":3,"method":"trace","params":{"field":2},"shm":{"name":"psm_1a2b","out":16000000},
 "bin":[{"name":"px","dtype":"<f8","shape":[1000000],"offset":0},{"name":"py","dtype":"<f8","shape":[1000000],"offset":8000000}]}\n
```

- `shm.name` は Python の `multiprocessing.shared_memory.SharedMemory` の `name`（Windows は名前付きのファイルマッピング、
  Linux は `/dev/shm/名前` のファイル）。英数字と `_` `.` `-` だけ
- bin に `offset`（区画の先頭からのバイト位置）があればその配列は共有メモリから読み、ストリームには続けない（`offset` のない bin はストリームから）
- 要求に `shm` があれば、応答の配列も区画に書く（`shm.out` のバイト位置から 64 バイトそろえ、デフォルト 0）。応答の bin に `offset` が付く。
  収まらなければ今までどおりストリームで返す（bin に `offset` がない）。次の要求で上書きするので、クライアントは読んだら写す
- 範囲の外・名前のエラーはエラー（-32602）で、接続は続く。`--allow-remote` では使わない

### 同じプロセスから呼ぶ（GUI）

`Session::preview_layout(load, layout)` は `load` と同じ params のシステムを読んで `layout` の結果を返す（状態の重ね描きも同じ。読み込んだシステムは変えず、順番も待たない。GUI のレイアウト図の下書き）。型の口 `Session::preview` は答えを `Answer` で返し、3D の図（`plane: "3d"`）は網と光線を型のまま持つ `Answer::Layout3d`（GUI は JSON を通さずに描く。描く形は `Layout3d::figure`、JSON は `Answer::into_json`。Web 版は計算の Web Worker から画面へ `Layout3d::to_bytes` のバイト列で渡し、`Layout3d::from_bytes` で同じ値に戻す）。

`lensbench_engine::Session::call(method, &params, threads)` は TCP の要求と同じ method・params・result を同じプロセスの中で処理する
（システムは場に 1 つ、システムを変える要求は場ごとに 1 つずつ順に。場は `Session::new()` でいくつでも作れる）。bin の配列は使えない
（`trace` の px・py は JSON の並びで渡す）。結果の配列は `call_arrays` で受け取る（名前と f64 の並び）。`shutdown` はプロセスを止めない。
`optimize` を回している間は、別のスレッドから `Session::optimize_progress()`（反復ごとのメリットファンクションの値）で進み具合を読み、
`optimize_cancel()` で止められる（`tolerance` も同じく `tolerance_progress()`・`tolerance_cancel()`）（その反復までの結果を返す）。TCP・パイプでは別の接続から `progress`・`stop` を送る。進み具合・中止は場ごと。
`swap` も同じく `swap_progress()`（終えた組と組の数）・`swap_cancel()`（走っている組は終わらせ、そこまでの結果を返す）。

場ごとの計算のデフォルト: `Session::with_scope(files, Scope { glass_dirs, macro_dirs, ext })` で作った場は、要求の処理の間だけ
ガラス・マクロのデフォルトのフォルダ（`LENSBENCH_GLASSCAT`・`LENSBENCH_MACROS` の代わり）と拡張の表をその値にする（`None` はプロセスのデフォルト）。
同じプロセスに置いた場どうしは互いに響かない。プロセスで共通の場 `lensbench_engine::global()` は入口（GUI の起動・`serve`・Web 版の
計算の Worker）だけが使い、そこから場を下へ渡す（GUI は起動時に共通の場を取り、計算の順番待ちに渡す。`serve --gui` の serve と同じ場）。
`cancel`（処理している要求の中断）でも、走っている最適化・公差・レンズの差し替えはそこまでの結果を返す。
Rust から計算を直に呼ぶときの進み具合・中断の口は `lensbench_core::par` の `with_progress`（`Event` を受ける関数）と `with_cancel`（中断の印）。

### Python のクライアント

`lensbench_client`（標準ライブラリだけで動く。numpy があれば配列は numpy で返す）。Python の `lensbench` の wheel に同梱で、
`pip install` すれば `import lensbench_client` で使える（元は `crates/lensbench-py/lensbench_client.py`。wheel を入れずに 1 ファイルだけ写しても動く）。

```python
from lensbench_client import Client

with Client.spawn("system.zmx", glass_dirs=["catalogs"], threads=1) as lb:   # serve を起動してつなぐ（抜けると止める。exe は exe=、環境変数 LENSBENCH_EXE、PATH の lensbench の順）
    for t in [10.0, 10.5, 11.0]:
        lb.set({"3.t": t})                          # 外で決めた値を入れる
        print(lb.analyze("spot", field=1)["spot"][0]["rms_centroid"])
    r = lb.trace(px, py, field=2)                   # r["x"], r["y"], r["opl"], r["vig"] は numpy 配列
```

`Client("127.0.0.1", 7010)` で動いている serve につなぐ（パイプは `Client(pipe="lb1")`）。
`Client.spawn(..., pipe=True)` でパイプ、`lb.use_shm(128 << 20)` で共有メモリ（numpy が要る、`use_shm(0)` でやめる）。
長い要求（`optimize`・`tolerance`・`swap`）を回している間は、`o = lb.another()` で別の接続を開いて `o.progress()`・`o.stop("tolerance")`・`o.cancel()` を送る（別のスレッドから）。
表にない method も `lb.history()`・`lb.undo(steps=1)` のように名前で呼べる（キーワード引数が params、結果は `result`。名前は `describe` の `methods` で確かめる）。
`lb.gui_url("spot")` は `--http` で起動した serve の解析のパネルの URL（上の「ブラウザに出す」）。
文書を複数開くときは `b = lb.open_doc("b.zmx", glass_dirs=["catalogs"])` で新しい文書の接続を受け取る（`b.doc` が id。`b` の要求は全部その文書に行き、
別の接続なので `lb` の要求と並行に回る）。`b.close_doc()` で閉じる。既にある文書は `lb.with_doc("d1")`、一覧は `lb.doc_list()`。
`lb.interference(...)` は `analyze("interference", ...)` と同じ。`lb.plugin("spot", field=np.array(2.0))` でプラグインを呼ぶ
（numpy の float64・complex128・bool はそのまま送る）。例: `examples/loop/serve_loop.py`（間隔を変えて再解析を繰り返し、往復の時間を出す。CI で回す）。

### 往復の時間

`examples/loop/serve_loop.py`・`crates/lensbench-cli/tests/serve.rs` で測る（`cargo test --release -p lensbench-cli --test it serve:: -- --nocapture`）。
クラウドの Linux（2026-11-08、1 スレッド）の例:

| 往復 | 時間 |
| --- | --- |
| ping | 0.02〜0.04 ms |
| set + get + spot（10 面、視野 1 つ） | 0.6 ms |
| trace 10 万本（入 1.6 MB・出 7.2 MB、Rust のクライアント） | 46 ms |
| echo 4 MB（Python、numpy） | 8〜10 ms |
| trace 100 万本（Python、入 16 MB・出 72 MB） | 410 ms（うちサーバー内 290 ms） |

配列の受け渡しは追跡の時間より短い（100 万本で追跡 290 ms に対して通信 120 ms）。

TCP・パイプ・共有メモリの比較（`examples/loop/serve_loop.py` の最後、trace 100 万本、Python、クラウドの Linux 2026-11-08、5 回の最小）:

| 受け渡し | 往復 | うち通信 |
| --- | --- | --- |
| TCP | 262〜290 ms | 70〜93 ms |
| TCP + 共有メモリ | 257〜260 ms | 64〜66 ms |
| パイプ（Unix ドメインソケット） | 276〜285 ms | 88 ms |
| パイプ + 共有メモリ | 253〜255 ms | 62 ms |

Windows（CI の windows-latest、同じ日）: TCP 351 ms（通信 109 ms）、TCP + 共有メモリ 329 ms（81 ms）、名前付きパイプ 352 ms（107 ms）、
パイプ + 共有メモリ 326 ms（81 ms）。

共有メモリで通信は 2〜3 割減るが、往復全体では 1 割弱。通信の残りは、配列とバイト列の変換と、クライアントが結果を写す分。

## watch

```sh
lensbench watch --status status.json -- spot system.zmx --glass-dir catalogs --json --save out.json
```

- `--` の後は CLI と同じ解析のコマンド（`zoom`・`swap`・`optimize`・`tolerance` も）。最初に 1 回、その後は見張るファイルが変わるたびに実行する
- 見張るのは、システム・プロジェクトのファイル、解析の中で読んだファイル（プロジェクトが参照する .zmx・レンズカタログ・ガラスのカタログ・マクロなど。回すたびに足す）、`--also` のファイル。フォルダは見ない（新しく置いたファイルは `--also` で）。解析の中で並列に読んだファイル（解析を回すスレッドとは別のスレッドで読んだもの）は入らないので、それも `--also` で
- 見張りは `--interval`（デフォルト 0.5 s）ごとに更新時刻と大きさを見る。変わった後、変化が止まるまで 1 間隔待ってから読む（書きかけを読まない）
- 結果（`--save`）と `--status` は一時ファイルに書いてから置き換えるので、読む側が書きかけを見ることはない
- 1 回ごとに 1 行の JSON（`run`・`ok`・`error`・`elapsed_ms`・`written`）を標準出力と `--status` に出す。`run` は 1 からの通し番号で、
  読む側は番号が進んだら結果を読めばよい。解析が失敗しても見張りは続ける
- `--max-runs N` で N 回で終える。`--print` で結果の全体も標準出力に出す（`--save` がなければ常に出す）
