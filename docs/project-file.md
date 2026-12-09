# プロジェクトファイル（ブロック、状態、群）

`.json` のプロジェクトファイルは玉・空気・絞り・ミラー・面の並び・.zmx のインポート・群のブロックでシステムを組む（例は `examples/projects`）。

## JSON スキーマ

JSON スキーマは `docs/schema/` にある: `project`（プロジェクトファイル）・`system`（システムファイル）・`user-catalog`（ユーザーカタログ）・
`swap`（差し替え探索の `--spec`）・`terms`（評価関数の項）・`tolerance`（公差の `--spec`）の `.schema.json`。スキーマはドキュメントの
サイトにも版ごとに置く（`https://masa-iwm.github.io/lensbench/schema/v0.21/project.schema.json` のように lensbench の版の小数第 1 位まで。
リリースの後は書き換えないので、古い版で書いたファイルもその版のスキーマで検査できる）。lensbench（CLI・GUI・Python）が書く
プロジェクト・システム・ユーザーカタログ・公差と差し替えの設定のファイルは、先頭にその版の `"$schema"` を付ける。手で書くファイルも先頭に
`"$schema": "…/schema/v0.21/project.schema.json"` のように書くと、エディタ（VS Code など）で項目の補完・説明・検査が効く
（lensbench は読むときに `$schema` を無視する）。スキーマは serde の型
（`lensbench_project::schema`）から作り、テストで型とずれていないか・例題が合うかを確かめる。型を変えたら
`LENSBENCH_UPDATE_SCHEMA=1 cargo test -p lensbench-project --test it schema::` で作り直す。鍵・型・説明の一覧は
[JSON スキーマの鍵の一覧](reference/schema-keys.md)。

## 形式とブロック

- 形式の印 `"format": "lensbench-project"` と版 `"format_version": 2`。lensbench が書くファイルにはいつも付く。省略したファイルは今の版として読み、
  読める版より新しい版のファイルは誤りにする（知らない項目を落として黙って計算しないため）。版 1 のファイル（v0.20 までの面の書き方）は
  読めないので、一度だけ `lensbench project upgrade <ファイル>…` で書き換える（プロジェクト・ユーザーカタログ・システムファイル（版 2 → 3）を
  その場で書き換え、字下げは元のまま。この変換は次の版で無くなる）
- 玉（`"type": "lens"`）の出どころ `source` は鍵 1 つで種類を書く: 面を直接 `{"surfaces": […]}`、メーカーのカタログの品
  `{"catalog": {"vendor": "THORLABS", "part": "LA1131"}}`、ファイル（.zmx・系の .json）の玉 `{"file": {"path": "a.zmx", "lens": 2, "config": 1}}`
  （`lens` は玉だけを数えた番号、`lens`・`config` の既定は 1）
- 検出器のブロック（`"type"` が組み込みのブロックでない名前）は、この lensbench を組み込んだ版が登録した種類
  （`lensbench_project::detectors`）だけ読める。最後のブロックだけに置け、面は足さない（像面に置く。前の空気のブロックが距離）
- 取り込み（`"type": "import"`）は出どころ `source` が鍵 1 つ: ファイル（.zmx・系の .json）`{"file": {"path": "a.zmx", "from": 3, "to": 9, "config": 1}}`
  か、ユーザーカタログの項目 `{"user": {"path": "my.json", "item": "名前"}}`。状態で変えるときも `source` をまるごと書く（`set` は項目ごとに置き換える）。
  .zmx のインポートは面 `from`〜`to`（既定は面 1〜像面の手前）・構成 `config`。インポートした面の絞りは使わない。.zmx の絞りを
  使うときは、ブロックの `"stop": i` にその面の番号（ブロックの面の番号。`lensbench project upgrade` は .zmx から入れる）を書く
  インポートした .zmx のコーティングファイル（COFN）は、展開したシステムのコーティングファイルになる（コーティングファイルの違う .zmx が 2 つ以上なら最初のもの、注意を出す）
  lensbench のプロジェクト（.json）をインポートするときは、`source.file` にそのプロジェクトの状態 `state` と
  BS の経路 `beam_path` を選べる（省略なら状態の変更なし・そのプロジェクトの `path`）。プロジェクトのインポートやユーザーカタログの項目が
  循環すると、循環の道を並べたエラーにする
- 群（`"type": "group"`）は `role`（`zoom`・`focus`・`fixed`）と移動 `shift` [mm] を持つ。`shift` は前の間隔に足し、後の間隔から引くので、
  群の外の合計長は変わらない（ミラーを含む群は、ミラーの枚数によらず動かせない）。.zmx のインポートでは `groups` に面の範囲（`from`・`to`、その面に始まる玉・面と間の空気）で群を置ける（玉モード）。
  群にも偏心・傾き・ON/OFF を付けられる。

- 絞り（`"type": "stop"`）は半直径 `semi` と開口 `aperture`（面の `aperture` と同じ形。省略なら開口なしで、絞りの外へ打った光線は
  切らない）を持つ。光束が戻って通る復路の絞りの面にも同じ開口が付く
- 空気と媒質のブロックの媒質は、後ろに座標ブレークが続いても前の面に入る（媒質は座標ブレークを通して続く）

## 面

自作の玉（`source.surfaces`）・面の並び（`surfaces`）・鏡の `surface` の面は、システムファイル（版 3）の面と同じ書き方。既定の値の鍵は書かない。

- 形: `radius`（曲率半径 [mm]、0 か省略は平面）か `c`（曲率 [1/mm]）のどちらか一方。手で書くファイルと GUI は `radius`、システムファイルと
  システムからの書き戻しは `c`（値を桁まで保つ）。`conic`、偶数次の係数 `asph`（r⁴ から）。標準でない形は `"shape"` に種類の名前
  （`odd_asphere`・`toroid`・`zernike_standard`・`zernike_fringe`・`grid_sag`・`tilted`・`irregular`・`cylinder`・`user`）を書き、種類の値は
  同じ名前の項目に書く（`"toroid": {"radius_x": 80}`、`"zernike": {…}`、`"grid": {…}`、`"tilted": {"tan": [a, b]}`、`"irregular": {…}`、
  `"user": {"model": …}`。Grid Sag の項は `zernike` ではなく `grid`）
- 媒質: `medium` に硝材の名前（`"N-BK7"`）・屈折率の数（`1.5`）・モデルガラス `{"n": 1.6, "v": 40}`・GRIN `{"grin": {…}}`。省略は空気。
  数を文字列で書いたもの（`"1.5"`・`"1.6,40"`）は誤り
- 働き: `action` に `"reflect"`（鏡）・`{"paraxial": {"f": 50}}`・`{"jones": {"matrix": [8 つ]}}`・`{"polarizer": {…}}`・`{"waveplate": {…}}`・
  `{"binary2": {…}}`・`{"fresnel": {}}`・`{"cylinder_fresnel": {…}}`・`{"birefringent_in": {…}}`・`"birefringent_out"` など。省略は屈折
- 座標ブレーク: `"coordinate_break": {"decenter": [dx, dy], "tilt": [tx, ty, tz], "order": 1}`（形・媒質・働きは書かない）。面の前後の傾き偏心は
  `before`（同じ形）と `after`（同じ形か `"reverse"`＝前の変換を戻す）
- 半直径: `semi`・`mech` は数か `"auto"`。省略は自動（光線から求める）。`chip`（面取り）、`aperture`、`coating`（膜の名前）、`comment`、
  `ignore`、熱の値 `dn`・`disp`・`dnd`・`dvd`・`tce`、次の面までの厚さ `t`
- 知らない鍵、`radius` と `c` の両方、種類の値の項目と `shape` の食い違いは誤りにする。絞り・物体・像（`stop`・`object`・`image`）は
  システムファイルの面だけ（プロジェクトの絞りは絞りのブロックか、ブロックの `stop`）
- 面の番号（面の上書き・面の操作・ピックアップが指す面）はブロックの面を 0 から数え、座標ブレークは数えない

## 状態・面の上書き・ソルブとピックアップ

- 状態（`states`、多重構成に当たる）は名前と変更の組。`set` はブロックの `id` ごとに変える値（`on`・`off`・`t`・`shift`・`decenter`・`tilt`・
  .zmx の構成番号 `config` など、ブロックの JSON の項目）、`system` はシステムの値（`object_distance`・`aperture`・`fields` など）。
  CLI は `--state 名前` で選ぶ（`info` が状態の一覧を出す）。ライブラリは `lensbench_project::expand` に `ExpandOpts { state, .. }` を渡す。
- 状態のピックアップ（`picks`、OpticStudio の構成のピックアップ）: 状態の行 `to` の値を、状態 `from`（省略は基本）の行 `src`
  （省略は `to`）の値 × `scale`（既定 1）＋ `offset`（既定 0）にする。数でない値は写すだけ。行はブロックの項目
  `{"block": id, "item": 名前}`（`set` と同じ名前）、系の値 `{"system": 名前}`（状態の `system` と同じ名前）、ブロックの面の欄
  `{"block": id, "surface": i, "field": 名前}`（`surface_edits` と同じ番号。欄は `surface_edits` の `set` の鍵 `radius`・`c`・`conic`・`asph`・`t`・`medium`・`semi`・`mech`・
  `dn`・`disp`・`chip`・`coating`・`comment`・`ignore`・`aperture` で、値もブロックを光が進む向きの符号（平面の `radius` は null）。
  並びの値は `"index"` で何番目か）。
  `set`・`system` の後に当て、面の欄は中身（カタログ・.zmx）の値から求める。元の状態のピックアップもたどり、輪は誤り。
  GUI の多重構成の表のピックアップもここに保存する。群の移動は群のブロックの項目 `{"block": "G1", "item": "shift"}`、視野の重みは
  `{"system": "fields/weights/0"}`（`weights` を省いた視野は 1 として読む）
- 自動の半径: 面の `semi` を `"auto"` にすると、半径を光線から求める（OpticStudio の Automatic と同じ決め方: 全視野・全波長の
  瞳の縁の光線の高さの最大。回転対称なシステムは視野の値 (x, y) の向きの上下 2 本、そうでないシステムは縁の 8 本）。システムやパラメータを変えるたびに求め直し、
  描画・機構部品の検査・書き出し・Floating 開口に使う。ブロックの `surface_edits` の `"semi": "auto"`、システムファイルの面の `"semi": "auto"`、
  .zmx の `DIAM 値 0`（自動）も同じ。カタログの玉の半径はファイルの値で固定
- 玉の縁でけられる: 半直径を数で固定した面のうち前後で媒質が変わる面（ガラスと空気・別のガラスの境。座標ブレーク・同じガラスどうしの面は除く。前がガラスの鏡の面にも付く）で開口の無い面は、展開で浮動開口に
  なり、縁の外を通る光線はけられる（玉の外の光線は玉を通らない。.zmx の読込・OpticStudio の読込と同じ規則なので、.zmx に書いて
  読み直しても同じ光線がけられる）。半直径を `"auto"` にした面、書いていない面（0）、絞りの大きさで決める系（`float`）の絞りには付けない
- 面の値の上書き（ブロックの `surface_edits`）: 玉・絞り・ミラー・面の並び・取り込み（`import`）・群のブロックと、.zmx の取り込みの群
  （`groups` の項目）に `"surface_edits": [{"surface": 1, "set": {"radius": -40, "semi": 8}}]` のように書き、そのブロックの
  面の値を展開の最後に変える。`surface` はそのブロックの面のうち座標ブレークを除いて数えた番号（0 始まり。偏心・傾きを付け外ししても
  変わらない）、`set` は面の書式（`surfaces` の項目）と同じキーで、書いたキーだけを変える: `radius`・`c`（どちらか一方）・`conic`・`asph`・
  `toroid`・`medium`・`coating`・`semi`（数か `"auto"`）・`mech`・`chip`・`ignore`・`comment`・`t`・`dn`・`disp`・`aperture`・`before`・`after`・`action`・`scatter`・`reflectance`（仕上げ、非順次の追跡だけ）。
  面の種類は `shape`（形の種類の名前）、偶数次非球面にするのは空の `asph`（`[]`。係数を消すのは `null`）、paraxial・jones にするのは値の無い `action`（`{"paraxial": {}}`）で変える。
  値はブロックの光の向きの符号（ブロックの中身の面と同じ）で書き、展開がミラーの後の面では符号を変えて当てる（ブロックをミラーの後に
  動かしても書き直さなくてよい）。`null` は既定に戻す（`radius`・`c` は平面、`medium` は空気、`semi` は自動）。
  `{"coordinate_break": i, "set": {…}}` はブロックの面の座標ブレークだけを数えた番号 i（ブロックの偏心・傾きの入口・戻りの座標ブレークは数えない）の
  座標ブレークを変え、`set` は `coordinate_break`（`decenter`・`tilt`・`order`）・`t`・`semi`・`aperture`・`ignore`・`comment`（往復するブロックでは使えない）。
  状態の `set` の `surface_edits` は基本の上書きに足し、同じ面の同じキーは状態の値が勝つ。
  ミラーの `back` で往復するブロックでは、番号は往路の面で数え、復路の同じ面にも当てる（逆の順にたどるので、厚み・材料は 1 つずれた面に、
  厚みは符号を逆に）。往路の最後の面の厚み・材料はブロックの外（後の空気のブロック）なので変えられない。
  展開した系では、鏡の `back`・光束の `turn` で同じ面を 2 回以上通るとき、2 回目からの面は最初に通った面のピックアップになる（曲率・
  円錐係数・面のパラメータ・面だけの偏心と傾きは同じ値、面の後の厚み・屈折率のずれ・分散の変化は同じ媒質の欄に、厚みは向きで符号を
  変えて）。展開した系の面のパラメータ（`3.c`・`3.t` など、最適化の変数・公差・`grad=`）を変えると、往路と復路の両方が変わる。
  `surface_ops` でピックアップ・ソルブを置いた面の量はそのまま
- ブロックの id のパラメータ: 空気・媒質のブロックの厚みは `id.t`、絞りの半直径は `id.semi` で引ける（最適化の変数・公差・
  `grad=`・serve の `param`）。`id.t` は間隔の最初の面の厚み（展開した系の符号。鏡の後は負）で、同じ空気を復路で通る面はその
  ピックアップ（符号と差を合わせる）、`id.semi` は絞りの面で、復路の絞りの面もピックアップになる。鏡のブロックは鏡の面の形を
  `id.c`・`id.r`・`id.k` で引ける。id のあるブロックの剛体の動き（`id.dx`・`id.dy`・`id.tx`・`id.ty` など）は玉・群のパラメータ
  （鏡は頂点のまわりに鏡の面だけが動く）
  カタログの玉は型番のまま上書きを持てる。id の無いブロックにも書ける。GUI の面の表で組合せの玉の面を変えると、これで保存される
- 絞りの面（ブロックの `stop`）: `"stop": i` でそのブロックの面 i（玉の前面は 0）を絞りにする。玉・面の並び・インポート・鏡のブロックに書け、
  あれば絞りのブロックは無くてよい（あれば絞りは面に移り、絞りのブロックは絞りでない面になる）。通ったブロックの `stop` はちょうど 1 つ、
  無ければ絞りのブロックがちょうど 1 つ。状態で絞りを移すときは、`set` の移す先に `"stop": i`、元に `"stop": null` を書く。
  インポートの番号は .zmx の面で数えるので、状態で群を OFF にしても絞りの面はずれない（絞りの面を OFF にすると誤り）
- ソルブ・ピックアップ（ブロックの `surface_ops`）: serve の `edit` の `add_solve`・`add_macro_solve`・`add_pickup`・`remove_solve`・
  `remove_macro_solve`・`remove_pickup` と同じ形で、当てる面（`surface`・`dst`）はそのブロックの面の番号（`surface_edits` と同じ数え方。往復するブロックは
  往路の面）。参照する面（`src`・`other`）は、ブロックの面 `{"block": "L1", "surface": 0}`（座標ブレークは `"coordbrk": true`）だけ。展開したシステムの面の番号・名前で指すのはシステムファイルと serve の操作だけ。
  座標ブレークは `{"block": "S3", "surface": 0, "coordbrk": true}`（ブロックの座標ブレークだけを数えた番号。`dst` も、自分のブロックでもこの形）で指す。
  ミラーの `back` で戻る復路の面は `{"block": "L1", "surface": 0, "back": true}`（番号は往路と同じ。復路は逆の順に通る）で指し、
  `dst` に書けば復路の面にソルブ・ピックアップを置ける。往復を重ねて同じ向きに 2 回以上通るブロックは `"pass": 1` のように何回目か
  （0 始まり）を足す。システムの `glrs` も同じ形で書ける。復路の座標ブレークは指せない。
  ほかの操作・知らないキーは読むときにエラー。例（id L2 の玉に）:
  `"surface_ops": [{"op": "add_solve", "surface": 1, "kind": "marginal_height"},
  {"op": "add_pickup", "dst": 1, "src": {"block": "L1", "surface": 0}, "what": "c", "scale": -1}]`。
  `surface_edits` と `stop` の後に、ブロックの順に当てる。
  状態で外したブロック・通らない経路のブロックの上書き・操作は当てない。参照するほかのブロックが無ければ当てずに注意を出す。
  `remove_solve`・`remove_macro_solve`・`remove_pickup` はブロックの元（.zmx など）にあるソルブ・ピックアップを外す
  （値はそのまま残る。外すものが無ければ当てずに注意）。GUI の面の表で組合せの玉の元のソルブを外すと、これで保存される

## システムの値（視野・像面・物体・アフォーカル・瞳・環境）

- 視野の種類（`fields.type`）は `angle`・`object_height`・`paraxial_image_height`・`real_image_height` と、条件で定める視野 `solve`。
  `solve` では `fields.solve` の条件について、視野の (x, y) が目標値になる物体（有限なら物点、無限遠なら方向）を主波長の主光線で解く。
  条件は `{"cond": "position", "surface": 面}`（面での位置。像面なら実像高と同じ）、`{"cond": "dir_sum", "s1": 面, "s2": 面}`
  （2 面での方向余弦 l・m の和。法線入射で戻る主光線なら 0）、`dir_diff`（差）。面はブロックの面 `{"block": "L1", "surface": 0}`
  （数え方は `surface_edits` と同じ。`coordbrk`・`back`・`pass` も書ける）か `"object"`・`"image"`。番号・名前は書けない。
  パラメータを変えると解き直す。
  .zmx には書けない（OpticStudio にない）。Python は `s.set_field_type("solve", ("dirsum", 1, 6), fields=[(0, 0)])`
- 視野の正規化は `fields.norm`（`radial` 既定・`rect`、.zmx の FTYP の正規化と同じ）。ケラレ係数は `fields.vignetting` に視野ごとの
  `[VDX, VDY, VCX, VCY, VAN]`（VAN は度、省略した視野は 0。.zmx の VDXN〜VANN と同じ）。
- 大域座標の基準の面（.zmx の GLRS、書き出し・3D の座標の原点）は `"glrs"`。ブロックの面 `{"block": "L1", "surface": 0}`（数え方は
  `surface_edits` と同じ）か `"object"`・`"image"`。番号・名前は書けない。省略で面 1
- 像面の形・傾きは `"image"`（省略は平面で傾きなし）。「面」の節と同じ書き方で、
  `shape`（曲がった像面など）・`before`（像面の傾き偏心）・`aperture` などを書く。`t`・`medium`・`stop`・`coordinate_break` は書けない。
  GUI が像面を傾けた .zmx を組合せで開くときもこれで書く。
- 物体面の形・開口は `"object"`（省略は平面で開口なし）。`image` と同じ書き方で、`shape`（傾いた平面など）・`aperture` を書く。
  `medium` は物体空間の媒質（液浸など。省略は空気）。厚みは `object_distance` で、`t`・`stop`・`coordinate_break`・`before`・`after` は書けない。
  GUI が物体空間・像空間の空気でない .zmx を組合せで開くときは、物体空間の媒質をこれで書き、像空間の媒質は最後の空気のブロックの
  `medium`（要素に分けられないときは .zmx の取り込みの最後の面）が持つ。
  面 1 から取り込んだ .zmx の物体空間の媒質がこれと違えば注意を出す（プロジェクトの媒質を使う）。
- 像空間をアフォーカルにするには `"afocal": true`、角度の単位は `"afocal_unit"`（`microradians`・`milliradians`（既定）・`radians`・
  `arc_seconds`・`arc_minutes`・`degrees`。.zmx の Afocal Image Space と同じ。システムファイルの同じ名前の項目と同じ）。
  物体側テレセントリックは `"telecentric": true`（有限の `object_distance`、開口は `na` か `cone`、エイミングなし）。どちらも状態の `system` で変えられる。
- クリア半径を固定した面（浮動開口）の外の光線をけないようにするには `"floating_clip": false`（既定はける。OpticStudio と同じ）。
  機構部品（`mechanics`）の穴の外の光線をけないようにするには `"mech_clip": false`（既定はける。下の「機構部品と品の形」）。
- 定義した視野以外の点のケラレ係数の求め方は `"vig_interp"`（`"continuous"`（既定、視野の間で連続）・`"opticstudio"`（OpticStudio と同じ、視野の間で段差。x ≠ 0 の視野があると補間せず物理座標で最も近い視野の係数を使う。OpticStudio 2026 R1.01 で Remove Vignetting Factors を切ると、A6 の視野 0.86 で相対照度が 0.85→0.47 と跳ぶ）。
  システムファイルの同じ名前の項目と同じ）。
- 瞳の振幅の分布は `"apodization"`（`"uniform"`（既定）・`{"gaussian": G}`・`"cosine_cubed"`。.zmx の GFAC と同じ）、OPD の基準は
  `"ropd"`（既定 2。.zmx の ROPD と同じ）、光線エイミングの瞳のずれ・圧縮は `"aim_pupil": {"shift": [x, y, z], "compress": [x, y],
  "scale_by_field": false, "auto_shift": true}`（省略は全部 0。.zmx の PUSH と RAIM の 10 番目と同じ。追跡には効かない）、系の入射偏光は
  `"input_pol": {"unpolarized": false, "jx": 1, "jy": 0, "phase_x": 0, "phase_y": 0}`（省略は偏光なし。.zmx の POLS と同じ。Jx・Jy は
  正規化しない。膜・偏光を入れる解析（`polarization`）の入射の偏光）。最適化のガラスの置き換えの候補を絞るガラス置換のテンプレートは
  `"glass_template": {"enabled": true, "max": [相対価格, CR, FR, SR, AR, PR], "exclude_incomplete": false,
  "status": [標準, 推奨, 廃止, 特殊], "check": [6 つ]}`（省略は使わない。.zmx の GSTD と同じ並び、[最適化](optimize.md)）。
- 温度・気圧は `"environment": {"temperature_c": 25, "pressure_atm": 1, "adjust_index": false}`（省略で 20 °C・1 atm・屈折率を補正する。
  .zmx の ENVD と同じ。システムファイルの `system.environment` も同じ形）。既定は補正するので、基準温度が 20 °C でないガラス（OHARA・HOYA の
  25 °C など）は 20 °C でも屈折率がカタログの値と違う（OpticStudio の既定は補正しない。.zmx を開いたプロジェクトは .zmx の値を書く）。
  ガラスの屈折率はこの環境で計算し、インポートした .zmx の環境と違えば注意を出す。
- 設計の設定は `design` に置く: `optimize`（最適化の変数と評価関数、[最適化](optimize.md)）・`tolerance`（[公差](tolerance.md)、
  `tolerance.schema.json`）・`swap`（[差し替え探索](swap.md)、`swap.schema.json`）・`zoom`（[ズーム](zoom.md)）。形は CLI の設定と同じで、
  GUI のパネルが保存・読込する。展開には使わない。
- 知らないキー（綴りの違いなど）はエラーにする（`design` の中の項目名も）。GUI は見え方（組合せの表など）を `gui` に残す。

## ビームスプリッター

- ビームスプリッター（`"type": "splitter"`）: 形は `cube`（`size` 一辺・`glass`、斜面が 45°）・`plate`（`thickness`・`glass`・`semi`、
  `wedge` でくさび、`split_face` で分ける面 front・back）・`ideal`（厚みのない面）。分ける面の傾きは `angle`（既定 [45, 0]、ミラーの `fold` と同じ約束）。
  分岐比は `ratio`（偏光によらない理想コーティングの強度透過率、既定 0.5）・`coat`（コーティングファイル・LBCM のコーティング）・`pbs`（理想の偏光ビームスプリッター
  `{"tp": 1, "ts": 0}`、反射は 1 − T）のどれか。ほかの面のコーティングは `ar`（既定）と `faces`（キューブは `a`〜`d`、平板は分けない面の
  `front`・`back`）。理想コーティングは `I.s=Ts,p=Tp` とも書ける（s・p で別の透過率）。`id` が要る。偏心・傾き・ON/OFF も付けられる（OFF は素通り）。
  - カタログの BS: `"source": {"catalog": {"vendor": "LB", "part": "BS-127"}}`（登録されたカタログの品）か
    `"source": {"user": {"path": "parts.json", "item": "BS-127"}}`（プロジェクトのフォルダからのユーザーカタログの品）で、
    中身（形・寸法・硝材・コーティング・分岐比）は展開のときに品から引く。ブロックに書けるのは使い方（`angle`・`arm`・口の先・`at`）と
    置き方だけで、中身の項目を書くとエラー（中身を変えるなら品を写して `source` を外す。上書きの口は作らない）
  - 口: A（入射）、B（透過）、C（反射）、D（C の反対。B から戻る光の反射）。透過は A↔B・C↔D、反射は A↔C・B↔D。
  - 経路: BS を通る順の T・R（`TR` = 往きは透過、戻りは反射）。CLI は `--beam-path`、プロジェクトは `"path"`（状態の `system` でも）、
    省くと各 BS の `arm`（既定 t）。`info` が経路の一覧（`paths`）を出す。Python は `load(..., beam_path="TR")`・`System.beam_paths(path)`
  - 光束の組（`beams`）: 経路に名前を付けて並べる。`{"name": "test", "path": "TR", "role": "sample"}` のように、`name`（状態の名前と
    重ならない。干渉で参照球を表す `0`・`ref`・`reference`、`+` を含む名前、ブロックの id と同じ名前は使えない）・`path`（省略は状態・プロジェクトの `path`）・`state`（この光束に当てる状態の名前。経路ごとに物体距離・開口などを変える）・
    `role`（`sample`・`reference`・`stray`。表示と既定の組だけに使う）・`analyze`（false で解析の既定の組から外す）。光束の名前は状態の名前と同じ所
    （CLI の `--state`、干渉の 2 つの光束など）で選べ、光束の状態を当てて経路を選んだシステムになる。経路を持つ光束に `--beam-path` は
    一緒に渡せない。`状態+光束`（`wide+test` など）と書くと、状態を当ててから光束の経路・`turn` を選ぶ（状態を持つ光束には書けない）。
    状態の `system` で `beams` は変えられない。`info` が光束の一覧（`beams`）を出す。
    `layout --beams all` で光束を重ねて描き（`zmx --beams all` は光束ごとに 1 構成の .zmx）、解析 `beams`（光束の表）が光束ごとの
    瞳で平均した透過率（膜・フレネル・分岐比、偏光なし）・けられた光線の割合・主光線の像面までの光路長と参照の光束（`reference`、
    省略は `role` が `reference` の最初の光束）との差を出す。GUI は組合せの道具の列の「光束」で一覧・編集、Python は `System.beams`・
    `System.load_beams`・`System.beam_table`
  - 光束の `turn`: `{"name": "ghost", "path": "TT", "turn": {"block": "W", "surface": 0}}` のように、玉（`lens` ブロック）の面で
    部分反射して来た道を戻る経路（窓・試料の裏面の反射、迷光の経路）。`block`・`surface` は面の参照と同じで、面の番号は往路の番号
    （`pass` は前の折り返しから何回目に通るときか、最初の折り返しは初めから）。反射は屈折面での反射（ゴーストと同じ、面の後ろの媒質を
    反対側にした境界の反射、コーティング込み）で、戻りはミラーの `back` と同じく前のブロックをたどり、BS では経路の文字で口を選ぶ。
  - 折り返しは並びで何回でも書ける: `"turn": [{"block": "L", "surface": 1}, {"block": "L", "surface": 0}]` は L の面 1 で戻り、
    面 0 で再び進む 2 回反射のゴースト（`ghost_system` の面 a・b と同じ光線）。向きは並びの順に往・復・往…と入れ替わり、復路の
    折り返しは戻る途中の玉の面（同じ玉の中でも、前のブロックでも）、往路の折り返しはその先の面。最後の折り返しが復路なら戻った先で
    系は終わり（像面）、往路なら後ろのブロックをたどって元の像面へ。1 つだけのときはオブジェクトのまま書く（前の形と同じ）。群の中の
    玉でも折り返せ、戻る道は群の中の前のブロックを戻ってから群の偏心・傾き・移動を戻し、群の前のブロックを戻る（群の中の玉では、戻る道で
    もう一度往路へ折り返すことと、群の中の BS の分岐の玉は不可）。鏡を含む玉は不可、偏心・傾きを付けた玉は往路の 1 回だけ。分岐のない BS
    から A 以外の口へ戻る道も不可（腕を BS の口の先 `ports` に書く）。非順次の経路の表（`nsc --sequential`）は、玉の面での反射を並べた光束を「順次の系」に出す
  - 口の先 `ports: {"b": […], "c": […], "d": […]}` は口 B・C・D の先のブロック（口の名前は合流の `port` と同じ）（分岐のある BS は並びの最後）。分岐のない BS では、後ろのブロックが 1 回目に出た口に続く。
  - ミラーの `back` で戻って BS に来たら、経路の文字で口を選ぶ。A へ出れば前のブロックをさらに戻り、ほかの口へ出ればその口の分岐へ
    （分岐がなければミラーの後のブロックへ）進む。強度・Jones には通った面の係数の積が入り、腕どうしの光路差もそのまま出る
    （例は `P16_twyman_green.json`: 被検の腕 `TR` と参照の腕 `RT` が口 D で重なる）。
  - 合流（`"type": "join"`）: `{"type": "join", "splitter": "BS2", "port": "d"}` で、別の腕に置いた BS `splitter` へ口 `port`（`a`〜`d`）
    から入る（マッハツェンダー・リング。例は `P20_mach_zehnder.json`）。BS の位置はその BS を書いた所で決まり、合流までの間は BS の口へ座標ブレークで移す（距離は書かない。
    合流の前の `air` は位置に効かない）。光束が口の外から口へ向かっていないと誤り。並びの最後に置き、BS を通った後は経路の文字で選んだ口の
    分岐へ進む。合流を通らない経路に置いた BS にだけ合流できる。戻り（ミラーの `back`・`turn`）で合流は通れない。BS を置いた腕の鏡を
    傾けると BS も一緒に動き、合流の腕の鏡を傾けると合流の腕の光束だけが動く。照合は `crates/lensbench-project/tests/join.rs`
    （45° の鏡 2 枚のマッハツェンダーで、経路 TT と RR・TR と RT が像面で位置 1e-9 mm・向き 1e-12 で重なる。キューブ・平板・理想面）
  - リング: 合流で同じ経路で通った BS へ戻ってもよい（サニャック・リング共振器）。BS を通るたびに経路の文字を 1 つ使う。経路の一覧
    （`paths`・非順次の場面）は輪を 3 周（`RING_TRIPS`）までの経路を入れる。光束にはそれより多く回る経路も書ける（BS を通る回数は 64 回まで）。
    サニャックの右回り・左回りが同じ所・同じ向き・同じ光路長で出ること、リング共振器の周回ごとの光路長、非順次の枝との一致を試験で確かめた
  - 大域の座標に置く（`at`）: `"at": {"o": [0, 50, 70], "tilt": [-90, 0, 180]}` で、BS の口 A の軸の原点 `o` [mm] と向き `tilt`
    （入る光の向きが z。大域の軸から x → y → z の順に回す角 [deg]）を大域の座標（最初のブロックの頂点が原点、z が最初の光軸）で決める。
    前のブロックから口 A までは座標ブレークで移す（前の `air` の長さは位置に効かない）。光束が口 A の外から口へ向かっていないと誤り。
    偏心・傾きとは一緒に使えない。腕の鏡を傾けても大域に置いた BS は動かず、その腕の光束だけが BS の上で動く
  - 面は BS の座標に固定して、通るたびに座標ブレークでその位置へ移して足す。分ける面での反射は、屈折面での反射（ゴーストと同じ、
    反対側の媒質つき）で、コーティングの係数は `コーティング|入射側|反対側|R` の境界の反射。キューブの斜面は硝材どうしの境界のコーティングとして扱う
    （OpticStudio の順次のシステムで斜面をミラー MIRROR にすると、コーティングの基板が硝材でなくなるので係数が違う）。
  - 口の軸の原点: キューブは各面の中心、平板は A が表の頂点・B が軸上で厚みだけ進んだ点（傾けた玉と同じ）・C・D が分ける面の頂点、理想面は面の上。
    くさびのある平板でも B の軸は A の軸のまま（光線は曲がる）。
  - 照合（`crates/lensbench-project/tests/splitter.rs`）: 平板の透過は傾けた玉、理想面の反射は折り曲げのミラー、キューブの透過はガラスの塊、
    キューブの反射はガラスの中の 45° のミラーを並べた .zmx と、像面の大域の位置・方向・光路長が 1e-11 で一致。くさびの振れ、Michelson の
    2 つの腕の光路差（腕の差の 2 倍）、分岐比・理想 PBS の s・p の強度も式どおり。
  - OpticStudio 26.1 との照合（`tests/splitter`、8 経路: キューブ・平板（くさび、表・裏で分ける）の透過・反射、往き透過・戻り反射、
    Michelson の 2 つの腕）: 書き出した各経路の .zmx の像面の位置 1.2e-13 mm・方向 8e-15・光路長 7e-13 mm、透過の経路の偏光の電場
    1.5e-9（コーティング BS3・AR2、`LBBS.DAT`。ガラスは試験のカタログを OpticStudio に入れて同じにした）。分ける面のコーティングの反射（硝材どうし・空気から）は
    Reflection vs Angle と R 5e-8・位相 5e-5°。OpticStudio の順次のシステムでは反射の面はコーティングなしのミラーで書いて形だけを比べる
    （キューブの斜面を MIRROR にすると 45° の BS3 で Rs 0.413 になり、Reflection vs Angle の硝材どうしの境界の値 0.497 と合わない）。

## カタログ

- ユーザーカタログ（JSON）: 玉モードで得た玉や組んだブロック（測定系・被検レンズなど）を名前で保存し、`{"type": "import", "source": {"user": {"path": "my.json", "item": "名前"}}}`
  のブロックで他のプロジェクトから使う（群と同じに入り、偏心・傾き・ON/OFF・状態も使える）。登録されたレンズカタログ（`lens_catalogs`）にある
  lensbench 形式のカタログの品は `{"type": "import", "source": {"catalog": {"vendor": "LB", "part": "SL-254-50"}}}` とメーカーと型番で引ける
  （パスを書かない。型番は大文字・小文字を区別しない。GUI はこの形で書く）。.zmx の玉は面を直接書いた玉に、.zmx のインポートと
  ユーザーカタログの参照のパスは絶対パスにして保存する。メーカーのレンズカタログの玉（`source.catalog`）は参照のまま保存するので、使う側でも
  同じレンズカタログが要る（CLI は `--lens-catalog`、ライブラリは `Env::catalog`）。玉のガラスのカタログは項目に記録し、使うときに足す。
  ガラスの名前（面の `medium` など、プロジェクトでもユーザーカタログでも）は「名前@カタログ」でもよく、そのカタログ（`glass_catalogs`
  か、ガラスのフォルダ）のその名前のガラスを引く。.zmx の取り込みが `glass_catalogs` と同じ名前で値の違うガラスを使うと、取り込んだ方を
  この名前で持つ（同じ名前のカタログ 2 つとぶつかれば「名前@カタログ#2」）。
  項目が自分自身を（間接にも）参照するとエラー。CLI は `catalog-add`（`--from` の .zmx・.json の `--lens k`、または .json の `--block id`。`--block` を 2 つ渡すと最上位の並びのその間の範囲、ブロックの `surface_edits`（面の表の変更）は玉の面に焼き込む）と `catalog-list`。GUI の組合せからも保存できる。
- レンズカタログの束（.lbcat）: メーカーのカタログをインポートのときに 1 回だけ変換した、玉の .zmx の束。zlib で圧縮した UTF-8 の文で、1 行目が
  `LBCAT 1<TAB>メーカー<TAB>変換元`、続いて玉ごとに `型番<TAB>焦点距離<TAB>.zmx のバイト数` の行と .zmx の本文（`lensbench_core::catalog::encode_lbcat`）。
  レンズカタログのフォルダに置くと .zmx の玉と同じに並ぶ（メーカーは束の値、無ければファイル名）。
- lensbench 形式のカタログ: ユーザーカタログの .json をレンズカタログのフォルダに置くと、項目を GUI のカタログ・serve `lenses` に
  カタログの品として並べる（メーカーはカタログの `vendor`、無ければフォルダの名前。型番は項目の名前）。ミラー・BS のブロック 1 つだけの項目は
  ミラー・BS の品（市販の BS・コーティング付きのミラーなど。ミラーのコーティングは面の `coating`、BS の面のコーティングは `ar`・`faces`）で、組合せに足すと中身を写したブロックになる
  （向き・経路・寸法は組合せで変えられる）。ほかの項目は玉として取り込み（`source.user`）で参照する。例: `examples/lenses/LBP/parts.json`
  gzip で圧縮した `.json.gz` もそのまま読む（同じ名前の `.json` があればそちら）。プロジェクトなどで `x.json` を指していて `x.json.gz`
  だけがあるときも、それを読む（リリースのカタログは .json.gz で配る）。

## 偏光子・波長板・複屈折材

- 偏光子・波長板の面: 面の並び（`surfaces`）の面に `"action": {"polarizer": {"axis_deg", "extinction_ratio", "transmittance"}}`（理想の直線偏光子。
  透過軸の強度透過率と消光比、省略は 1 と無限）か `"action": {"waveplate": {"retardance", "wavelength_um", "axis_deg", "order", "transmittance"}}`
  （速い軸 axis_deg、設計波長での遅延 retardance 波長、多次は整数の order。遅延は波長ごとに (order + retardance)·wavelength_um/λ）を書く。
  平面の Jones 面になり、偏光の追跡は波長ごとの行列 R(−θ)·diag(tx·e^{+iφ/2}, ty·e^{−iφ/2})·R(θ)（遅い軸が位相 −。OpticStudio の伝播の位相 e^{−i2πnd/λ}・厚みのある結晶板と同じ向き）を使う。
  .zmx には設計波長の行列の JONESMAT で書く（OpticStudio の JONESMAT は波長によらない）。
- 複屈折材の波長板: `waveplate` に `"material": "QUARTZ"`（常光はガラス QUARTZ、異常光は QUARTZ-E。OpticStudio の
  複屈折材の名前の約束）と `"thickness_mm"` を書くと、厚みのある結晶板（平行平板）になる。厚みを省くと設計波長の遅延
  order + retardance から決める（d = (order + retardance)·λ0/|Δn(λ0)|、Δn = ne − no、カタログ温度の屈折率）。
  `"plates": [{"material", "thickness_mm", "axis_deg"}, …]` は板の組（光の通る順、`axis_deg` は波長板の速い軸からの各板の
  速い軸の向き）で、アクロマティック波長板は速い軸を直交させた 2 材（MgF₂ + 水晶など）で書く。板は面の並びの
  入口（`birefringent_in`、後ろは常光の材料、厚みは板の厚み、結晶軸は面内で遅い軸（ne > no の材料）か速い軸の向き）と
  出口（`birefringent_out`、後ろは次の板の材料で厚み 0 か、空気で元の面の `t`）になり、システムは板の厚みだけ長くなる。光線は常光の屈折率で進み、
  出口で異常光の成分（結晶軸の光線に垂直な向き）に exp(−i·2π·(n(θ) − no)·L/λ) の位相を付ける
  （n(θ) = 1/√(cos²θ/no² + sin²θ/ne²)、θ は板の中の光線と結晶軸の角、L は板の中の長さ。斜めに入る光の遅延の変化も入る）。
  OpticStudio の Birefringent In（Mode 2、波長板モード）/ Out と同じで、.zmx にもその面で書く（BIRE__IN・BIRE_OUT）。
  位相の向きは OpticStudio と同じ（遅い軸が e^{−iφ}）で、理想の波長板（`material` なし、Jones 面）とも同じ。外側の 2 面のコーティングは波長板の面の `coating`、無ければ透過率 `transmittance`
  からの理想コーティング（1 面あたり √T、T = 1 は `I.99999999`）。貼り合わせの面はコーティングなし（Fresnel）。境界の Fresnel は常光・異常光で分けて求める: 板の中の電場を常光の成分（光線と結晶軸を含む面に垂直）と異常光の成分に分け、常光は no、異常光は n(θ) を板の側の屈折率にした係数をかける（入口・出口とも、斜めの光線・コーティングファイルの層のコーティングも。理想コーティング・実測表・コーティングのモデルは屈折率によらないので同じ係数）。垂直入射の片面の透過は 2√no/(1+no)・2√ne/(1+ne)。板どうしの貼り合わせ（出口の面の厚み 0 で、すぐ後に同じ形・コーティングなしの次の板の入口）は境界 1 回として、前の板の常光・異常光の成分を次の板の常光・異常光の基底へ分け、前の板の屈折率（no₁ か n₁(θ)）から次の板の屈折率（no₂ か n₂(θ)）への係数をかける（垂直入射で 2√(n₁n₂)/(n₁+n₂)）。光線の道は常光のまま（walk-off は扱わない）。コーティングなしの板では OpticStudio と最大 5e-4 違う（OS は面に垂直な光線で、実験室の x・y のうち結晶軸に近い方に ne の透過を入口の面だけで使い、結晶軸の向きと合わない。物理的に正しい式を採る。コーティングのある板は一致）。テスト用の水晶・MgF₂ は
  `tests/glass/LBCRYSTAL.AGF`（refractiveindex.info、CC0）。GUI の面の並びの波長板にも複屈折材・厚み（2 材まで）の欄がある。
- 複屈折材の板を面で直接書く: 面の並びに `{"medium": "QUARTZ", "t": 1, "action": {"birefringent_in": {"axis": [x, y, z]}}}`
  （結晶軸は面の局所座標、`"mode": 0` で常光の成分だけ、`1`・`3` で異常光の道。省略は 2）と `{"t": 5, "action": "birefringent_out"}`。入口と出口の間にほかの面は置けない。
  .zmx の BIRE__IN・BIRE_OUT も読める。Gradient Mode は未対応。
- 異常光の道（Mode 1・3）: 光線は入口で異常光として屈折し（波数ベクトル m = n(θ) k̂ の接線の成分が続く。θ は波面法線 k̂ と結晶軸の角）、
  板の中はエネルギーの向き（m/ne² + (1/no² − 1/ne²)(m·a) a、walk-off）へ進み、出口で m から等方な媒質へ屈折する。光路長は異常光で数える
  （光線の長さ L に m·ŝ をかける。垂直入射の平行な板では n(θ)·厚み）。Mode 1 は出口で異常光の成分だけを通し、Mode 3 は常光の成分に
  異常光に対する位相 exp(+i·2π·(n(θ) − no)·L(k̂·ŝ)/λ) を付ける（Mode 2 と同じ位相の差を、異常光の道で）。境界の Fresnel は波面法線の向きで求める。
  板の中に鏡・GRIN の媒質・屈折する面があると追跡の入口で断る。近軸量は常光の屈折率で出る。
  OpticStudio 26.1 と照合（結晶軸を法線から 30° 傾けた水晶 1 mm、`tests/birefringent/os_b5.json`）: 光線の位置・向き（walk-off を含む）と
  Mode 1 の偏光は一致する。OS は異常光の道の光路長を no × 光線の長さで数え（垂直入射で 1 mm あたり約 2e-3 mm 短い）、Mode 2・3 の常光・異常光の
  位相の差にも no·(光線の長さ − 厚み) を足す（この例で 0.02〜0.04 波）。どちらも物理の式（波数ベクトルの位相）を採る。.zmx を読むと、この違いが出る板（Mode 1・3 と、結晶軸を法線から傾けた Mode 2・3）を読込の注意で知らせる。

## 特別な面・鏡・コーティング・マクロ

- 標準でない面（Zernike Standard / Fringe Sag・Grid Sag・Irregular・Tilted・Binary 2・Cylinder Fresnel・理想レンズ・GRIN の媒質・無視する面など）も
  「面」の節の鍵で直接書く。玉の最後の面の厚み・媒質は使わない（後ろの空気のブロック）。面の前後の傾き偏心（`before`・`after`）を書いた面を含む玉は
  裏返せず、面の並びは復路を通れない。座標ブレークの面（`coordinate_break`）も玉の面に書け（開口（浮動の開口も）・`ignore` も書ける）、面の上書き・操作の面の番号では数えない。面の `ignore: true` はその面を無視する（OpticStudio の Ignore This Surface）。
  ミラーの `back` の復路は、面の並び・玉の中の z 軸まわりの回転だけの座標ブレーク（逆の回転にする）と Jones 面・偏光子・波長板（行列を転置する。
  同じ x・y の基底で逆向きに通る行列は相反性で転置。直線の波長板・偏光子は変わらず、旋光は往復で打ち消す）を通れる。偏心・x・y 軸まわりの傾きのある
  座標ブレークは復路を通れない。Jones 面・偏光子・波長板は玉の中（`medium` を書いた面）にも置ける。
- 媒質で満たす間隔（液浸）: 空気のブロックに `"medium"`（面の `medium` と同じ形: 硝材の名前・屈折率の数・モデルガラス `{n, v}`）を書くと、前の面の後をその媒質にする
  （`{"type": "air", "t": 0.2, "medium": "WATER"}`）。最後の空気のブロックなら像空間の媒質。前が鏡・硝材の間隔には書けない。ミラーの `back` の復路も同じ媒質を通る（BS の面に貼ったフィルムなど）。
  GUI が像空間の空気でない .zmx を要素に分けるとき、最後の間隔をこれで書く（後ろに要素を足すと、その要素は媒質の中に入るので注意が出る）。
- 玉の中の鏡（裏面鏡・プリズムやキューブ BS の中の反射）: 自作の玉の面に、働きが鏡の面（`{"action": "reflect", …}`、
  媒質は書かない）を書く。厚み `t` は鏡から次の面まで、光の進む向きで正（展開で鏡の後の向きの符号にする）。鏡の後の面は
  ほかの鏡の後と同じく裏返して置く。最初と最後の面は鏡にできない。鏡のある玉は裏返せず、復路も通れない。傾け・偏心して置くこと
  （`decenter`・`tilt`）と、外して空気にすることもできない（鏡は自分で傾ける）。面の並び（空気中）には鏡を書けない（鏡のブロックで）。
  GUI が .zmx を要素に分けるとき、ガラスの中の鏡はこの形で書く。
- 鏡のブロック: `{"type": "mirror", "id": "M1", "fold": [45, 0], "surface": {"radius": -500, "semi": 12.7, "coating": "AL"}}`。
  鏡の面は `surface` に「面」の節の鍵で書く（Zernike・Grid Sag なども同じ。省略は平面で半直径は自動）。働きを書かなければ反射
  （`mirror` の付く働きも書ける）。厚み `t`・媒質 `medium`・`stop` は書けない（間隔は後ろの空気のブロック）。`fold` は折り曲げの角
  x・y [deg] で、鏡の前後で同じ角だけ回し、光軸が反射した向きに従う（後ろは回す順を逆にして、2 軸でも後の軸が反射した光軸に乗る）。
  ほかのブロックと同じ置き方（`on`・`decenter`・`tilt[3]`）は鏡だけを動かす取り付けのずれで、光軸は `fold` の向きのまま
  （鏡の頂点のまわり。反射した光はずれの分だけ曲がる）。`back`（往路を戻る）の鏡は `fold` を書けず、傾けるのは `tilt`
  （復路の光線は傾きの 2 倍の角で戻る）。面の `before`・`after`（.zmx の面の傾きをそのまま）は `fold`・置き方のずれと一緒には書けない。
  鏡の後（向きが逆の所）に置くと、ほかの面と同じく裏返して置く。裏返すのは面の形だけで、`before`・`after` はそのまま（鏡の後の座標の値と
  して、OpticStudio と同じに読む。面の並び・自作の玉の面も同じ）。GUI は .zmx の空気中の鏡を鏡の要素に分け、標準面でないものも面で書く
  （面の表で変えた値は面の上書き）。
  カタログの鏡は `"source": {"catalog": {"vendor": "LB", "part": "CM-254-100"}}`（登録されたカタログの品をメーカーと型番で引く）か
  `"source": {"user": {"path": "parts.json", "item": "CM-254-100"}}`（プロジェクトのフォルダからのユーザーカタログの品）で書き、面は
  展開のときに品から引く（lensbench 形式のカタログの品は品の鏡のブロックの面、メーカーの .zmx のカタログは最初の鏡の面）。
  登録されたカタログはレンズカタログのフォルダ（CLI の `--lens-catalog`、serve・Python の `lens_catalogs`、GUI の設定）の
  .zmx・ZMF・lbcat と lensbench 形式のカタログ（.json・.json.gz、メーカーは `vendor` か無ければフォルダの名前）で、型番は
  大文字・小文字を区別しない。GUI はカタログの鏡・BS をこの `catalog` の形で書く（パスを書かない）。`source` があると `surface` は
  書けず、半直径・膜などを変えるのは `surface_edits`（面 0）。引けない品・鏡でない品はエラー
- 絞りのブロック: `{"type": "stop", "semi": 5}`。ほかのブロックと同じ置き方（`on`・`decenter`・`tilt`）を持てる
- コーティングファイル: `"coating_file": "COATING.DAT"`（OpticStudio のコーティングファイルの形。相対パスはプロジェクトのフォルダから、そこに無ければ .zmx のコーティングファイルと同じく材料の検索フォルダから）。面の `coating` の名前を、
  `coatings` に無ければこのファイルで引く。取り込んだ .zmx のコーティングファイルより優先（違えば注意）。GUI が .zmx を要素に分けると、
  その .zmx のコーティングファイルをここに書く（材料の検索フォルダで見つけたものはそこからの相対パス）。
- ZPL マクロのソルブ: `"macros": [{"name": "MIRR", "source": "…"}]`（.ZPL の中身をそのまま。マクロのファイルは読まない。同じ名前は 2 つ書けない）と書き、
  ブロックの `surface_ops` に `{"op": "add_solve", "surface": 1, "kind": "macro_curv", "macro": "MIRR"}`（厚みは `macro_thick`）で
  `macro` にマクロの名前（大文字・小文字は区別しない。0 始まりの番号でもよい、`param` に番号でも読む）を書く。円錐係数・半直径・
  面タイプのパラメータは `{"op": "add_macro_solve", "surface": 0, "macro": "K", "what": "k"}`（`what` は `k`・`semi`・`mech`・`p1` …）。
  OpticStudio の Macro Solve と同じに解く（.zmx のマクロのソルブと同じ）。マクロの中の面の番号は展開したシステムの面の番号
  （`SOSO(0)` からの相対でなければ、前に面を足し引きすると指す面が変わる。OpticStudio と同じ）。
  GUI がマクロのソルブのある .zmx を要素に分けると、マクロをここに書き、ソルブは名前で指す。
- フィルタ・ダイクロイックのコーティング: プロジェクトかユーザーカタログの `"coatings": {名前: コーティング}` に書いたコーティングを、面の `coating`・BS の `coat`
  に名前で使う（TABLE コーティングとして偏光の追跡・透過に効く。プロジェクトの同じ名前がカタログより優先、コーティングファイルの同じ名前より優先）。
  コーティングは `{"type": "table", "rows": [[入射角 deg, 波長 µm, Rs, Rp, Ts, Tp], …]}`（表そのまま。行ごとの位相 [rs, rp, ts, tp] deg は `"phase"` に同じ数の行で、省略は 0）、`curve`（`wavelengths_nm`・`t`・`r`、
  角度・偏光によらない。色ガラス・吸収型 ND を 1 面で表すときなど）、仕様からの理想の形の `longpass`・`shortpass`（`edge_nm` = 透過 50 %）・
  `bandpass`・`notch`（`center_nm`・`fwhm_nm`）・`nd`（`od`）。理想の形は帯域内の透過 `t`（0.95）、帯域外の OD `od`（4）、
  エッジの 10〜90 % の幅 `width_nm`、斜め入射のエッジのずれ λ(θ) = λ0·√(1 − (sinθ/neff)²) の `neff`（2）、反射は 1 − T
  （`absorptive` で 0）。ダイクロイック BS は BS の `coat` にロングパス・ショートパスを書くと、波長で T・R の経路の強度が分かれる。
  色ガラス・吸収型 ND は、内部透過率（AGF の IT 行）のあるガラスでも表せる（厚みに応じた吸収）。
  理想の形の表は入射角 0〜75°、`curve`・`nd` は 0〜89° で作る。表の角度の範囲より大きい入射角の光線は、表の端の値を使わず
  エラー（「入射角 … が表の範囲の外」）で止まる（`table` は書いた行の角度の範囲）。
  .zmx に書き出すと、これらのコーティングは表（TABLE）にして `.zmx` の隣の `名前_coat.dat`（COATING.DAT 形式。システムのコーティングファイルがあれば
  その中身も入れる）に書き、COFN はそのファイルを指す。lensbench は `.zmx` のフォルダから読む。OpticStudio で開くときは
  このファイルを OpticStudio の Coatings フォルダに写す。OpticStudio の TABLE は全部の角度で同じ波長の並びでないと、
  エラーを出さずに表全体を R = T = 0 として読むので、書き出しでは全角度の波長の和集合に並べ直す（lensbench では同じ値）。
  理想の形の表は点が多く（1 コーティングで 1,500〜3,600 波長 × 13 角度）、コーティングファイルが大きいと OpticStudio の読み込みに数十秒かかる。
- 面の傾き: 面に `"before": {"tilt": [tx, ty, 0]}, "after": "reverse"`（deg）で、その面だけを頂点のまわりに傾ける（後の面の座標は元の軸に戻す。OpticStudio の面の Tilt/Decenter の後を Reverse）。くさびのウィンドウは 2 面目に書く（くさび角 3′ なら 0.05）。

## 機構部品と品の形

- 機構部品: ユーザーカタログの品に `kind`（tube・cage_plate・mount・rod・adapter）と `mech`
  （`bores`: 光の通る穴 `{"z0", "z1", "diameter"}` の並び、z は部品の基準面から光の進む向き。`length`・`outer_diameter`・
  `thread`・`rod_spacing`・`holds` `{"diameter", "seat_z", "max_diameter"}`（`max_diameter` は上下から挟むホルダー（バー型・ジョー型）のように径を選ばない部品の入る径の上限で、`diameter`〜`max_diameter` の素子が入る。保持径が太すぎる確認はしない）・`front_thread`・`back_thread`・`outline`）を書く（`blocks` は省略できる）。プロジェクトの `mechanics` に
  `{"name", "source": {"catalog": {"vendor", "part"}}, "on": {"block": id, "surface": i}, "offset": [dx, dy, dz], "tilt": [tx, ty, tz]}`
  （`source` は登録されたカタログの品をメーカーと型番で引く `catalog` か、プロジェクトのフォルダからのユーザーカタログの品
  `{"user": {"path", "item"}}`。`source` の代わりに寸法の `mech` をその場で書いてもよい（両方は誤り）。前の `catalog`（ファイル）・
  `item` は `lensbench project upgrade` が `source.user` に書き換え、絶対パスはファイルのフォルダからの相対パスにする（別のドライブ
  などで相対パスにできなければ絶対パスのまま注意を出す）。`on` を省くと系の最初の面。`tilt` はずらした後に x → y → z の順で、ブロックの置き方の
  `tilt` と同じ）で、ブロックの面の局所座標に置く。展開したシステムの面の番号では置けない（BS の `at` は大域の座標で、意味が違う）。
  光学系の位置は変えない。面と面の間の直線が穴（円柱）の z の範囲で半径の外に出た光線を切る（物体面から面 1 までの区間は見ない。
  GRIN の媒質の中は端の点を結ぶ直線で見る）。
- 機構部品で光線をけるか: システムの設定 `"mech_clip"`（既定 true）。true なら光線の追跡（スポット・収差図・MTF・相対照度・
  フットプリント・ケラレの割合などすべての解析）で部品の穴の外に出た光線をけり、けられた面はその区間の終わりの面として数える。
  光線エイミングは部品を見ない。レイアウト図（2D・3D・書き出し）の光線は部品に切られる点で終わる。false なら追跡では切らず、
  けられは `mech-check` だけで見る。レイアウト図では光線を最後まで描き、部品に切られる点から後ろを薄く描く（serve の `layout` の光線の
  `faint` はその点の番号）。機構部品の無い系では何も変わらない。システムファイル・状態の `system`・serve の `set_system_data`・
  Python の `System.mech_clip`・GUI のシステムの設定でも変えられる。.zmx への書き出しでは穴の両端の円形開口のダミー面にする
  （[.zmx の約束](zmx.md)）。
- `lensbench mech-check` は設定によらず、瞳の格子の光線を面 1 から部品で切らずに追い、視野と波長ごとに、どこでも切れずに通った割合
  （`passed_pct`）、部品より先にシステムの開口で切れた割合（`optical_pct`）、追跡が止まった割合（`failed_pct`）、部品ごとに最初に切った割合
  （`first_pct`、光の通る順で最初）を出す。この 4 つの合計は 100 %。部品ごとの、穴の外に出た光線の割合（`clipped_pct`、ほかで先に
  切れた光線も数える）も出す。瞳の点ごとの結果も出す（`pupil.px`・`pupil.py` が正規化した瞳の点、各行の `state` が点ごとに 0 = 通る、
  -1 = 開口、-2 = 止まる、k ≥ 1 = `parts` の k 番目が最初に切った）。`mech_clip` は設定の値。例は `examples/projects/P19_tube_cage.json`（20° の光線はチューブとケージ板で
  全部切れる）。Python は `System.mech_check()`（CLI の `mech-check` と同じ dict）。GUI の「機構のケラレ」は行が視野・波長の 1 枚の表と、
  視野・波長ごとの瞳の点を通る・どこで切れたかで色分けした図。
- 枠付きの品: ユーザーカタログの品に `frame`（`mech` と同じ形。z は枠の端から光の進む向き、`holds.seat_z` はガラスの前面の位置）を
  書くと、`blocks`（ガラスだけ）をプロジェクトに `import` のブロック（`source` の `user`）で置いたとき、枠がガラスの最初の面に機構部品（名前は「ブロック id の枠」、
  保持する素子はその品の面）として付き、`mech-check` のケラレ・当たりと描画に入る。品ページの STEP を測ると（GUI の補う窓）、
  組立の置き方どおりに置いた立体のうち、光軸と同じ軸の穴（内壁の円柱）を持つものを枠、持たないものをガラスとして分ける。
  ガラスと枠が 1 つの立体なら、光軸をふさぐ面（縁が 1 つの円だけの面）の間をガラスとする（ガラスの径は見えている径）。ガラスの無い機構部品（チューブ・ケージ板・マウント）の STEP は、全体を枠として穴・長さ・外径（ケージ板・キューブは一辺）・内側のねじ（SM05〜SM3・C マウント、保持する素子の径はねじの呼び。ねじは外径の円柱で描く STEP（Thorlabs）と、メスを山の径（内径）の円柱で描く STEP（Edmund）のどちらも読む。C マウントのメスを外径 25.4 で描く STEP は、1 インチの素子の穴と区別するため、端のねじで奥に逃げの溝があるときだけ）・ロッドの間隔（規格の 16・26.87（Edmund の 25・30 mm のケージ）・30・60 mm に近い穴を優先。規格に合わなければちょうど 4 つの穴の組）。ねじとロッドの間隔の規格の表は同梱の JSON（`crates/lensbench-catalog/src/step/geom/standards.json`: `threads` の `name`・`major_mm`（外径）・`pitch_mm`・`holds_mm`（入る素子の径、0 は入れない）・`female_major`（メスを外径の円柱でも判定するか）と `rod_spacings_mm`）で、環境変数 `LENSBENCH_STEP_STANDARDS` に同じ形の JSON のファイルを与えると、そのねじ（同じ名前は置き換え）と間隔を足す（読めなければ測りはエラー）。光軸は半周以上の弧の円のうち最大のもの（ロッドの穴の周りの溝のような短い弧は除く）、光軸の穴の無い板はロッドの穴の正方形の中心。ロッドの間隔の規格に合う組が 2 つ（間隔を変える板）なら大きい方・座（止め輪の奥の面か、枠の端から続く保持径より細い穴の段）を測る（`lensbench catalog-step`）。付属の止め輪（本体より短く、外径が本体の穴に入る輪）は素子に合わせて動かすので枠の穴に含めず、`retaining_rings`（z・内径・外径）に分けて返す。仕様表の値と 0.05 mm より違う寸法（有効径は枠の最小の穴より大きい時）は `notes` に書く（serve の `catalog_fill` の `spec`）。
  枠の向きは品の `frame_reversed`（false: 光は枠の z の小さい端から入る、true: 大きい端から）。STEP から測った枠は STEP の
  座標の向きなので、図面の矢印などで決める
- 機構の配置の確認と描画: `mechanics` の項目に `"holds": [ブロック id]` で、部品が保持する素子を書ける。`mech-check` の
  `fit` は、素子の面の縁が部品の内壁（穴の半径と保持径の半分の大きい方）に当たる `collision`、保持する素子が部品の z の範囲から
  はみ出す `protrude`、保持径より素子が 0.5 mm 以上細い `loose`（注意）、部品どうしの壁が重なる `overlap`、同じ軸のケージ板の組の
  ロッドの要る長さ `rod`（注意）とロッドの間隔の違い `rod_mismatch` を出す。`layout` の 2D（SVG・DXF の MECH レイヤー・PNG）・
  3D（glTF・OBJ・STL）・STEP は部品を軸のまわりの輪（内壁〜外径。穴のない区間は詰まった円柱）で描く。寸法に
  `"outline": "square"` を書くと外形を正方形の柱（一辺は `outer_diameter`、辺は部品の x・y 軸に沿う。ケージ板・キューブ）で描く
  （省略時は `"round"`、円柱）。`catalog-step` は、光軸に直交する向きの幅の最小が軸の円の径より太ければ角とする。
  GUI では、カタログの機構部品の行を足すと組合せの「機構部品」に入り（選んでいる要素に置く）、置く要素・面・ずれ・保持する要素を
  変えられる。レイアウト図・3D 表示に部品を描き、ケラレ・当たりは解析の「機構のケラレ」で見る。
- 面の仕上げ（`scatter`・`reflectance`）: 面の行・面の上書き（`surface_edits` の `set`）・絞りのブロック・玉のブロックの `edge`
  （レンズの縁）・機構部品の項目に、散乱（Lambert・Gauss・ABg）と光を通さない面の反射率を書く。非順次の追跡（`nsc`・`pst`）だけが使う（[非順次の追跡](nsc.md)の「散乱と仕上げ」）
- 機構部品を素子に合わせて置く: `mechanics` の項目に `"seat": true` と `"holds": [ブロック id]` で、部品の座（寸法の
  `holds.seat_z`）を保持する最初の素子の前面に合わせて置く（`on` は要らない。`offset` はそこからのずれ）。GUI では機構部品の欄の
  「座に合わせる」。素子が入る機構部品は `lensbench catalog-search <カタログ> --fits <径>`（保持径が径以上で 0.25 mm より
  太くないもの）で探せ、GUI のカタログの詳細にも「入る機構部品」を出す
- 機構部品をつなぐ: `mechanics` の項目に `"after": "前の部品の名前"` で、前に書いた部品の z の大きい端につなぐ（`on`・`seat` は
  使わない。同じ面・傾きに置き、`offset` は前の部品の座標でのずれ、`tilt` は使えない。同じ名前が複数あれば最後のもの）。
  寸法の `front_thread`（z 0 の端）・`back_thread`（z の大きい端）に `{"thread": "SM1", "male": true, "length": 3.0}` を書くと、
  つなぐ両端のねじが同じ名前でオスとメスか確かめ（違えば注記して突き当てる）、オスのねじの長さだけ重ねる（ねじ込む）。
  ねじの穴の端が部品の外形の端より奥にあれば `recess`（引っ込み、mm）を書き、オスはその分も奥へ入る。
  `catalog-step` は両端のねじも読む（端に接するねじの谷の径の外向きの円柱がオスで、長さは端から外径より細い部分。端から最も近い
  内壁がねじの谷の径ならメスで、1 mm を超えて奥にあれば `recess`）。
  GUI では機構部品の欄の置く所で「〜の後ろにつなぐ」。`"reversed": true` で部品を反転して置く（光が z の大きい端から入る。穴・座・
  両端のねじも入れ替わる。`seat` なら座は保持する素子の後ろの面に当たる）。チューブの外側のねじ（オス）をケージ板の SM1 の
  穴（メス）にねじ込む組み方もこれで書ける（ケージ板の後ろにチューブ、または反転たチューブの後ろにケージ板）。ケージ板どうしは
  `after` と `offset`（間隔）で並べ、ロッドの間隔の違い・要る長さは `mech-check` の `fit` で見る
- 品の詳しい形（公式の STEP）: カタログには機構部品の簡易外形（`mech`）だけを入れ、STEP は入れない。品に
  `"cad": {"step": "<STEP の URL>", "pdf": "<図面の URL>"}`（メーカーの配布元。STEP は .step・.stp か、それを含む zip）を書くと、
  `lensbench cad-step --catalog <カタログ> --item <品>`（serve の `cad_step`、GUI のカタログの詳細の「詳しい形（STEP）を取る」）で、
  その品の STEP を 1 件だけ取ってキャッシュ（`--cache`、省略で環境変数 `LENSBENCH_CAD_CACHE`、なければ Windows は
  `%APPDATA%\lensbench\cad`・ほかは `~/.cache/lensbench/cad`。GUI は設定のフォルダの `cad`）に置く。キャッシュのファイルは品の名前と
  URL で決まり（`<品>-<URL のハッシュ>.step.gz`、gzip の STEP。以前の `.step` も読む）、2 回目からはキャッシュを使う（URL が変われば取り直す）。裏でまとめて取りには行かない。取った STEP は `catalog-step` と
  同じ読み方で測り、簡易外形と長さ・外径が 0.05 mm より違うか、外形の形（丸・角）が違えば知らせる。取れなければ（中身が STEP で
  ない・つながらない）エラーで、品ページの URL を示す（表示は簡易外形のまま）。
  **共有の置き場**: 自前の HTTP の口（`GET <URL>/<鍵>` で STEP、無ければ 404。`PUT <URL>/<鍵>` で上げる。鍵はキャッシュの
  ファイル名から `.gz` を除いたもの。STEP は gzip で上げ、取るときに展開する）を決めておくと、キャッシュに無い品は配布元より先に置き場を見て、配布元から取った STEP は置き場にも上げる。
  `cad.step` の無い品も、置き場に上げてあれば取れる。決め方は、GUI の「カタログのフォルダ」の窓の「品の STEP の置き場」、
  環境変数 `LENSBENCH_CAD_STORE`（URL）、配る版がビルドのときに組み込んだ置き場（`lensbench_cad::set_default_store`）の順。
  Cloudflare Access で守った口（Cloudflare R2 を Pages Functions で返すなど）には、Access のサービストークンを GUI の
  Client ID・Client Secret か環境変数 `LENSBENCH_CAD_STORE_ID`・`LENSBENCH_CAD_STORE_SECRET` で渡す
  （見出し `CF-Access-Client-Id`・`CF-Access-Client-Secret`。トークンを送るのは https の口だけ。GUI の Secret は設定のファイルに平文で残る）。置き場に届かなくても配布元から取る（結果に理由を添える）。
  手元にある STEP を上げるのはライブラリの `lensbench_cad::upload_jobs`・`upload_file`（ファイル名に品の名前を含む .step・.stp・
  .zip を機構部品の品に当てる。STEP を 2 つ以上束ねた zip は中の STEP を 1 つずつ当てる。カタログにフォルダを渡すと
  中の .json・.json.gz を全部読む。キャッシュのファイルをそのまま上げることもできる）。置き場にある鍵は上げない（上げ直す指定もある）。
  置き場を持つ配る版は、これを呼ぶ保守の道具を自分の exe に足す（公開版の CLI には無い）。
  STEP を取ってある品を `mechanics` に置き、`lensbench layout --mech-detail`（serve の `layout`・`layout_export` の
  `mech_detail`、GUI のレイアウトの設定の「機構部品を詳しい形で」）で描くと、3D（glTF・OBJ・STL と GUI の 3D 表示）は
  STEP を三角形にした形（面からのずれ 0.2 mm まで。三角形にできない面・境の読めない面は除く）、STEP の書き出しは元の立体を
  写したもの（名前は「部品の名前 detail 番号」）で描く。STEP の立体は catalog-step と同じ測り方で部品の座標（z は枠の端から光軸の向き、
  x は角の部品の辺に直交）に置くので、簡易外形と同じ所に重なる（`reversed` なら反転する）。2D の断面図・`mech-check` の
  ケラレ・当たりは簡易外形のまま

## カタログの品の種類・未完の品

- カタログの品の種類・仕様・リンク: 項目に `kind`（lens・mirror・splitter・polarizer・waveplate・window・filter・prism・other、
  省略時はブロックから）、`url`（製品ページ）、`specs`（名前 → 数・[下限, 上限]・文字列。名前の決まったものは
  `lensbench catalog-search x --list-specs`: wavelength_nm・diameter・thickness・coating・split_ratio・extinction_ratio・retardance・wedge・flatness など）、
  `tags`、出典 `source`・確認日 `checked`。カタログ全体の `url_template`（`{part}` を型番に）と `overlay`（型番のパターン `*`・`?` → `specs`・`url`・
  `tags`・`description`・`kind`）は、同じメーカー（大文字小文字・空白・記号は無視）のほかのカタログの品（ZMF・.zmx の玉など）にも当てる。
  品が自分で持つ値が先、overlay は `*` の無い型番、長いパターンの順。品の無い overlay だけの .json も置ける。
  `lensbench catalog-search` は種類（`--kind`）・メーカー（`--vendor`）・語（`--text`）・仕様（`--spec 名前=値`。数は一致、範囲の仕様は値を含む、
  文字列は含む。`名前=a..b`、`名前>=値`・`<=`・`>`・`<`（範囲の仕様は重なりで）、`名前` だけはある品）で絞り込む。`efl`・`diameter`・`thickness` は
  一覧の値でも比べる。serve は `catalog_search`。
- 未完の品: blocks の無い項目に `missing`（足りない値の名前 `thickness`・`diameter`）を書くと、配置できない「未完の品」として並ぶ
  （`title`・`notes` も持てる）。GUI でこの品を選ぶと補う窓が開き、品ページの仕様表（`Thickness (mm):` など）か、CAD 欄から落とした
  STEP を測って足りない値を入れ、ユーザーが確かめて確定する。確定した品は設定のフォルダの `catalog-fill/<メーカー>.json`
  （ユーザーカタログ）に普通の品（ミラーは平面ミラー、ほかは `specs.material` の平行平板。分からない基板は N-BK7 で代用。四角い品は矩形の開口）として保存し、
  次からは未完の品の代わりに並ぶ（元のカタログは書き換えない）。serve は `catalog_fill`。品ページは選んだ品の 1 件だけを開き、
  まとめて取りに行くことはしない。

## 状態の例

```json
"states": [
  {"name": "near", "system": {"object_distance": 500}, "set": {"front": {"shift": -0.4}}},
  {"name": "no L3", "set": {"L3": {"on": false, "off": "air"}}},
  {"name": "near x2", "picks": [
    {"to": {"block": "front", "item": "shift"}, "from": "near", "scale": 2},
    {"to": {"block": "L1", "surface": 0, "field": "c"}, "from": "near", "scale": 1.01}
  ]}
]
```

## コーティングの境界

`coatings` は全コンフィグの境界（`コーティング|前の媒質|後の媒質`）とコーティングの扱い（コーティングなし、理想コーティング、コーティングファイルの薄膜・表、実測表、モデル）を一覧にし、
偏光追跡に実測表かモデルが要る境界（暗号化されたコーティングなど）を `needs_table` に挙げる。
プロジェクトファイル（.json）を渡すと状態ごと（`configurations` の各項目に `state`）、システムファイルなら 1 つの構成として一覧にする。

コーティングファイル（COATING.DAT 形式）の多層膜は、透過・ミラーとも OpticStudio と同じ約束で計算する（層はコーティングの外側から順、
後ろの媒質が空気なら基板は前の媒質、ミラーの基板は最後の層の材料、係数に掛かる位相。`lensbench_core::coating` の
`Coatings::prepare` に説明）。膜厚が波長単位の層はシステムの主波長で厚みを決める。
