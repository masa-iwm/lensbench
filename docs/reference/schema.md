# JSON スキーマ

lensbench が読み書きする JSON ファイルのスキーマです。ファイルの先頭に `"$schema"` を書くと、エディタの補完・検査が効きます
（[プロジェクトファイル](../project-file.md)）。lensbench が書くファイルには先頭に付きます。

下の表はこのドキュメントと同じ版のスキーマです。版ごとのスキーマは `https://masa-iwm.github.io/lensbench/schema/v<版>/<名前>.schema.json`
（版は `0.5` のように小数第 1 位まで）にあり、リリースの後は書き換えません。`"$schema"` にはこちらを書きます。

| スキーマ | ファイル |
|---|---|
| [project](../schema/project.schema.json) | プロジェクトファイル |
| [system](../schema/system.schema.json) | システムファイル（`lensbench convert` の .json、版 3） |
| [user-catalog](../schema/user-catalog.schema.json) | ユーザーカタログ |
| [swap](../schema/swap.schema.json) | レンズの差し替えの `--spec` |
| [terms](../schema/terms.schema.json) | メリットファンクションの項（`optimize --terms`、1 つか並び） |
| [tolerance](../schema/tolerance.schema.json) | モンテカルロ公差の `--spec` |
| [edit-ops](../schema/edit-ops.schema.json) | システムの編集の操作の並び（serve の `edit` の `ops`。プロジェクトのブロックの `surface_ops` は project の中） |
| [doc-ops](../schema/doc-ops.schema.json) | 文書の操作の並び（serve の `doc_edit` の `ops`。ブロックを id で指して変える・足す・消す） |
| [report-layout](../schema/report-layout.schema.json) | システムのまとめの並び（プロジェクトの `design.report`、`report` の `--layout`・serve の `layout`） |

スキーマの定義ごとの鍵・型・説明は [鍵の一覧](schema-keys.md)（スキーマから作ったページ。手引きに綴りが出てこない鍵もここにあります）。

serde の型から作っているので、型を変えたら `LENSBENCH_UPDATE_SCHEMA=1 cargo test -p lensbench-project -p lensbench-design --test it schema::` で作り直す（swap・terms・tolerance は lensbench-design）。

## システムファイル（版 3）

システムファイルの `system` は、ユーザーが書いた値（処方）だけを、内部の構造体と切り離して決めた形で書きます。面はプロジェクトの面と
同じ書き方です（[プロジェクトファイル](../project-file.md) の「面」）。

```json
{"format": "lensbench-system", "format_version": 3, "lensbench": "0.21.0", "hash": "sha256:…", "coatings": [],
 "system": {
  "name": "LB ACH-45",
  "wavelengths": [{"um": 0.4861327}, {"um": 0.5875618}, {"um": 0.6562725}], "primary": 2,
  "aperture": {"type": "epd", "value": 10.0}, "fields": {"points": [[0.0, 0.0]]},
  "surfaces": [
   {"object": true, "t": {"$f": "inf"}},
   {"c": 0.02702702702702703, "medium": "N-SK16", "semi": 6.35, "stop": true, "t": 5.0},
   {"c": -0.037037037037037035, "medium": "F2", "semi": 6.35, "t": 2.0},
   {"c": -0.00909090909090909, "semi": 6.35, "t": 57.0},
   {"image": true}],
  "glass_catalogs": [{"name": "SCHOTT", "hash": "sha256:…"}]}}
```

- `surfaces` は 1 行に「面 ＋ その後の間隔」（番号は OpticStudio と同じ）。行は曲率 `c`・`conic`・`asph`、標準でない形は `shape` に種類の名前
  （`odd_asphere`・`toroid`・`zernike_standard`・`zernike_fringe`・`grid_sag`・`tilted`・`irregular`・`cylinder`・`user`）と同じ名前の項目に値、
  働き `action`（省くと屈折。`reflect`・`paraxial`・`jones`・`polarizer`・`waveplate`・`binary2`・`fresnel`・`cylinder_fresnel`・`birefringent_in`・
  `birefringent_out`・`user` など）、`aperture`・`coating`・`stop`・`semi`（数か `"auto"`、省略は自動）・`before`・`after`（チルト・偏心、`"reverse"`）・
  `ignore`・`comment`・厚み `t`・媒質 `medium`・`dn`・`disp`。座標ブレークは `coordinate_break` の行。デフォルト値の欄は省く。
- 曲率は半径でなく曲率 `c` で書く（往復で値のビットが変わらない）。
- 媒質は省略（空気。ミラー・座標ブレークは前の媒質）・ガラスの名前・屈折率の数・モデルガラス `{"n": …, "v": …, "dpgf": …}`
  （`v` 0 は分散なし）・屈折率分布 `{"grin": …}`。ガラスの名前は「名前@カタログ」でもよく、そのカタログ（`glass_catalogs` か
  ガラスのフォルダ）のその名前のガラスを引く（`glass_catalogs` の並びで前のカタログにある同じ名前の別のガラスと分ける。
  「名前@カタログ#2」の番号は、同じ名前のカタログが 2 つあって分けたときのもので、引くのはそのカタログ）。
- 書かないもの: 求めた屈折率、自動のクリア半径の値、ガラスの式。ガラスは名前でカタログから引き、`glass_catalogs` に使ったカタログの名前と
  ファイルの SHA-256 を残す（見つからないカタログは名前だけ。プロジェクトの `glass_catalogs` と同じ書き方）。保存では、このプロセスで読んだ AGF・デフォルトのフォルダ（`LENSBENCH_GLASSCAT`）の順にシステムのガラスと
  値が同じファイルを探す。見つからないカタログは名前だけにし、注意を出す。
- 読むときは、カタログを渡したフォルダ（`--glass-dir`・`glass_dirs`）・システムファイルのフォルダ・デフォルトのフォルダ・このプロセスで
  読んだ AGF の順に探し、最初に見つかったファイル（今のカタログ）を使う（hash が合うものを選ぶのではない）。hash が保存した
  ときと違えば注意、`hash` が空なら値を確かめられないと注意を出す。どれも値は今のカタログで求める。見つからなければエラー。
- コーティングファイルの外で定めたコーティングは `coatings`（プロジェクトの `coatings` と同じ形。.zmx の TABLE コーティングは `{"type": "table", "rows": […],
  "phase": […]}`、`phase` は行ごとの位相 [rs, rp, ts, tp] で、0 ばかりなら書かない）。
- 数の書き方は前と同じ（JSON に書けない数は `{"$f": "inf"}`、実数の欄は整数でもよい、エラーには欄の道が付く）。
- 版 2（v0.20 までの面の書き方）は読まない。v0.21.0 の `lensbench project upgrade <ファイル>` で一度だけ版 3 に書き換える（変換は v0.22.0 で無くなった）。版 1 は 0.6.0 から読まない。
