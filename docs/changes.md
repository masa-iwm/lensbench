# 壊れる変更

版を上げるときに読むための、使い方が変わる変更の一覧（新しい順）。細かい経緯は各 PR。版ごとのまとめは
[CHANGELOG](https://github.com/masa-iwm/lensbench/blob/main/CHANGELOG.md)、版の付け方は [版の付け方](versioning.md)。

## v0.33.0 の後・v0.34.0 まで

- **`field-curvature` の `max_distortion` に符号が付いた**: 絶対値が最大の歪曲を、たる形は負・糸巻き形は正で返す（前は絶対値。`grid-distortion` は
  前から符号つき）。大きさだけを見るスクリプトは絶対値を取る。見る側で `max_distortion < 2` のように上限だけを確かめていると、
  大きなたる形を通してしまうので直す
- **偏光の解析（`transmission`・`transmission-fan`・`pol-pupil-map`・`pol-phase`・`pol-ray-trace`）の入射の偏光**: 設定に書かなければシステムの
  入射偏光（`input_pol`）を使う。`input_pol` を書いていないシステム（偏光なし）では、値は前のデフォルトと同じ。偏光を書いたシステムで前と同じ値に
  するには、`transmission`・`transmission-fan` は `"unpolarized": true`、ほかは `"jx": 0, "jy": 1` を書く。`unpolarized` のデフォルトは
  `false`（システムに従う）になり、`true` は `jx` などと一緒に書けない。`"unpolarized": false` だけを書いて y の直線偏光にしていたときは
  `"jy": 1` に書き換える
- **グリッドの点の書き方**: プロジェクトとシステムファイルの Grid Sag の面・面の誤差のグリッドの `z` と `nodata` を、数・真偽の並びでなく Base64 の文字列で
  書くようになった（`nodata` は、値の無い点が無ければ書かない）。書き出したファイルの点をほかのプログラムで読んでいれば、
  [グリッドの書き方](project-file.md#面) のとおりに読む。並びで書いたファイルはそのまま読める
- **グリッドのあるシステムの `system_hash`**: Grid Sag の面・面の誤差のグリッドのあるシステムは、上の書き方の変更で前の版と違う値になる
  （計算の結果は変わらない）。前の結果に刻んだ hash とは合わない
- **ブロックの最後の面の厚みの上書き**: `surface_edits`（とピックアップ・動き）で変える最後の面の `t` は、ブロックの中までの厚みになった。
  後ろの空気のブロックは別に足される（偏心・チルトしたブロックでは前からこの動き）。偏心・チルトしていないブロックで前と同じ間隔にするには、
  後ろの空気の厚みを引いた値を書く（後ろの空気が 7 mm で `"t": 9` なら `"t": 2`）か、`t` の上書きを消して空気のブロックの厚みを変える
- **光を折る部品の移動 `shift`**（変数・公差・`set_params` など）: 反射で出るビームスプリッター・折り曲げミラーを含む群・別の口から入る
  ビームスプリッターの移動は、その部品だけを入口の軸に沿って動かす（前は前後の間隔の厚みを変え、後ろの部品まで動いた）。面の厚みは
  変わらず、偏心・チルトと同じく近軸量とソルブには効かない。前と同じ動きにするには、前後の間隔の厚み（`3.t`・`7.t`）を逆の符号で一緒に変える
- **状態で反転するレンズの面の上書き**: 状態の `set` で `reversed` を変えるレンズ・インポートでは、`surface_edits` とピックアップ `picks` の面の
  番号と値の符号が、どの状態でもブロックの基本の向きのものになった。上書きは面に付いて動く（前は、どの向きでも光が当たる順の同じ番号に
  当たり、反転した状態では反対の端の面が変わった）。該当するのは、状態の `set` に `reversed` があり、そのブロックの基本か状態に
  `surface_edits`・`picks` があるプロジェクトだけ。前と同じシステムにするには、その状態の並びを基本の向きに書き直す: 面 n 枚のレンズの
  番号 i を n−1−i に（間隔の値 `t`・`medium`・`nd`・`vd`・`dpgf`・`dn`・`disp` は n−2−i に）し、曲率半径・非球面係数などの符号を
  反対にする（`asph` のうち、Tilted は 1 番目、Irregular は偏心 y・傾き y の 2・4 番目の値だけ変えない）。`surface_edits` を項目で写す
  ピックアップは、向きを変える状態ではエラーになるので、面の欄で写す。基本の上書きを反転した状態だけで前と同じ端に当てるときは、状態に自分の `surface_edits` を書く。
  serve の `write_back` が返す `faces.surface_edits` も基本の向き
- **ミラーの後の Irregular の面の上書き**: ミラーの後（奇数回反射した後）の Irregular の面で、`surface_edits` の `asph`・状態のピックアップ・動き・
  最適化の変数の範囲に書いた偏心（1・2 番目）と角度（8 番目）の符号が、面の行に書いたときと同じになった（前は逆の符号で当たっていた）。
  前の版でこの値を合わせたファイルと同じシステムにするには、この 3 つの符号を逆にする

## v0.32.0 の後・v0.33.0 まで

- **公差の設定で `tols` を書いて `preset` を省いたとき**: 書いた公差だけを使う（前は `commercial` の組とカタログのレンズの公差も足した）。
  前と同じにするには `"preset": "commercial"` を書く。GUI で保存したプロジェクトも、個別の公差があってレンズの公差の組が既定のままなら同じで、
  この版で開くと「組なし」になる（前の GUI は既定の組を書かずに保存していた）。公差のパネルで組を選び直す
- **.zmx の公差の表の不規則性**（TIRR・TEXI・TEZI）: 標準面を Irregular・Zernike Sag の面に変えて読むのをやめ、どの種類の面でも `irr` の公差
  （[公差](tolerance.md)）にする。近軸のソルブのあるシステムでは TEXI・TEZI の値が変わる。前と同じ値がほしければ、面を Zernike Sag にして
  `{"params": ["3.z4", …]}` で書く。`--out` の .zmx では、不規則性は次の面に矢高を足す面（Composite）になるので、面の番号が増える
  （[.zmx の対応範囲](zmx.md#composite-の面)）。古い OpticStudio（22.3 より前）では開けない見込みなので、そのときは .json に書く
- **往復するレンズの自動の名前**: プロジェクトで光が 2 回以上通るレンズは、自動の名前（`lens1` …）が 1 つになり、通る所を全部動かす。
  2 回目からの名前（往復する 2 枚なら `lens3`・`lens4`）は無くなった。変数・公差（`lenses.lens4`・`lens4.dx`）に書いていれば、最初に
  通る所の名前か、レンズのブロックの id に直す。ビームスプリッターも同じで、ミラーの `back` で戻るときも口の先のブロックから戻るときも 1 つになる
- **2 回以上通るビームスプリッターの面**: 2 回目からの面の曲率・チルト・偏心と、面の間の厚み・屈折率は、最初に通った同じ面・間隔・ガラスに
  従う（ピックアップ）。変数・公差に 2 回目の面の番号（`12.tx` など）を書いていれば、最初に通る面の番号に直す
- **ビームスプリッターの公差の名前**: 簡易設定の名前の番号を、光が通る順に付け直した（`lens1 thickness 3` → `lens1 thickness 2`、
  `lens1 wedge x` → `lens1 wedge x 1`）。反射して出る側のガラスの厚みにも公差が付く
- **偏心・チルトしたレンズや群の後ろの間隔の上書き**: インポート・群の `surface_edits`（とピックアップ）で、中の偏心・チルトしたレンズ・群の
  最後の面の `t` を変えると、次の面までの間隔がその値になる（偏心・チルトしていないときと同じ）。前は元の空気に足された
  （空気で始まる群を偏心・チルトしたときの、その前の間隔も同じ）。前と同じ間隔に
  するには、元の空気の厚みを足した値を書く（元が 2.3 mm で `"t": 5.9` なら `"t": 8.2`）
- **`zernike`・`zernike-field`・`full-field-aberration` の設定 `surface` を消した**: 途中の面での評価は、像面で決まる解析に共通の `image_at` になった。
  同じ値にするには近軸の焦点を選ぶ: CLI は `--surface 4` を `--image-at 4 --image-offset focus` に、serve・レポートの並び・Python の `run` は
  `"surface": 4` を `"image_at": {"surface": 4, "offset": "focus"}` に書き換える。面の後の光が平行（アフォーカル）なら、焦点の代わりに
  `--image-afocal`（`"afocal": true`）にする。Python の `System.zernike(surface=4)` などは `s.image_at(4, "focus").zernike()` に書き換える。
  Python の `API_VERSION` は 8.0。`API_VERSION[0] == 7` を確かめているスクリプトは直す

## v0.31.0 の後・v0.32.0 まで

- **公差の代理モデル**: 確かめをメリットファンクションだけでなく項ごとの値でもするので、全追跡に戻ることが増える（`surrogate.max_err` も
  項の差を含む）。確かめた試行・感度の値は、全追跡の値に置き換わらない
- **拡張の雛形を写したリポジトリ**: `Cargo.toml` に次の 2 行を足す（STEP の読み書きの step-io が依存に入った。無いと Windows の
  release の組み立てで、rustc がスタックを使い切って落ちることがある。プロファイルの設定は git 依存からは伝わらない）。

  ```toml
  [profile.release.package.step-io]
  opt-level = 1
  ```

- **CLI の `--out` は拡張子で形式を決める**: `optimize --out x.json` はシステムファイルを書く（前は .json にも .zmx の中身を書いた）。
  `convert`・`make-thermal`・`tolerance`・`optimize` の `--out` は .json か .zmx、`zmx`・`elements` は .zmx だけを受ける。ほかの拡張子を使っているときは直す
- CLI と serve の `save`・`write` は、読んでいるプロジェクトの上にシステムを書かない。CLI は、解析の結果・図・レポートも読んでいるファイルの上に書かない。
  別の名前に書く
- 結果を標準出力に書けないときの CLI の終了コードは 3（前は 0）。レポート・図面のファイルに書けないときも 3（前は 1）

## v0.30.0 の後・v0.31.0 まで

- **歪曲の理想の像高の設定**: `field-curvature` の設定 `distortion`（`f-tan`・`f-theta`）は `projection`（`tan`・`theta`・`equisolid`・`stereographic`・`sin`。
  省くとシステムの設定）になった（CLI は `--distortion f-theta` を `--projection theta` に、Python の `System.field_curvature` は
  `distortion="f-theta"` を `projection="theta"` に）。結果の `distortion_kind` は `projection` になった。
  像が理想と反対側に、理想の長さを超えて出るシステムでは、f θ の歪曲 % の符号が前と変わる（f tan θ と同じく、理想より長ければ正）
- **メリットファンクションの `distortion` の項**: 校正した f-θ 歪曲（DISC）のキー `ftheta` は `calibrated_ftheta` になった
- Rust の `seidel::distortion_point`・`distortion_ref`・`distortion_at`・`distortion_max`・`grid_field` は、2 番目の引数に射影方式 `&Projection` を取る
  （前と同じ値は `&Projection::Tan`）。`DistRef` に `projection` が加わり、`Copy` でなくなった
- **像面のずらしの向き**: `mtf-focus`・`color-focus`・`rms --vs focus` のずらし（結果の `dz`・`shift`・`best_focus`）は、光の進む向きに正になった。
  ミラーが奇数枚のシステムだけ符号が逆になる（前は像面の手前の面の厚みに足す量）。そのシステムで `dz` を面の厚みに足しているときは、引くように直す。
  Python の `API_VERSION` は 7.0。`API_VERSION[0] == 6` を確かめているスクリプトは直す
- カタログのカメラの品 `camera`:
  - `mount` の `F`・`EF`・`RF`・`E` は規格のフランジバックを引かなくなった。`Nikon F`・`Canon EF`・`Canon RF`・`Sony E` と書く
    （名前の一覧は [プロジェクトファイル](project-file.md)）
  - `window` の省略は「板があるか分からない」になり、「カメラに合わせる」とその後の解析に注意が出る。板の無い品は `"window": []` と書く
- Rust の `lensbench_project`: `CameraItem::window` は `Option<Vec<WindowPlate>>`、`ModeFrom` は `Copy` でなくなった。`SensorFilter::bayer()` は
  `is_color()` に替えた。`PixelFilter` に `xtrans` を足した

## v0.29.0 の後・v0.30.0 まで
- **Python の `API_VERSION` は 6.2**: 非推奨だった `System.analyze(name, …)`・`System.analyze_file(path, name, …)` を消した。`System.run(name, raw=True, …)`・
  `System.run_file(path, name, raw=True, …)` に書き換える（`raw=True` を省くと数の並びは NumPy の配列）。`API_VERSION[0] == 5` を
  確かめているスクリプトは 6 に直す
- **バッチの結果のファイル**: `read_batch` と `run_batch` の再開は、JSON でない `NaN`・`Infinity` を含む行（古い版が書いたもの）を読まない。
  今の版は `null` で書く。古いファイルを使うときは、`NaN`・`Infinity` を `null` に置き換える
- **ズームカーブの位置は 1 始まり**: `zoom` の結果の `path` の `pos`（CLI の `--json`・serve・Python）は、k 番目の状態が k になった（前は 0 始まりで
  k − 1）。Python の `state` も 1 始まり。`path` の `state` で系の並びを引くときは 1 を引く（`r["systems"][p["state"] - 1]`）

## v0.28.0 の後・v0.29.0 まで

- 状態（コンフィグ）を並べた最適化で、並べた状態で今の値が違う変数（ズームの群の移動 `G2.shift` など）は、値の違う状態ごとの別の
  変数になった（同じ名前が並び、効く状態は結果の `configs`。CLI の `--json`・serve）。前は、最初の状態の値にそろえてから 1 つの変数で解いた。
  名前で結果を引く自前のプログラムは `configs` も見る。1 つの値にそろえたいときは、先に状態の値を同じにする。公差のコンペンセータは、
  状態の値の差を保って同じだけ動かす（平面と曲面の状態が混ざる半径 `r` はエラーになる。曲率 `c` を使う）
- 機構のケラレ（`mech-check`）と範囲の確かめ（`range-check`）の設定 `grid`（瞳のグリッドの一辺の光線の数）は無くなり、`rays`（瞳の
  光線の数、省くと 1000）になった（CLI の `--rays`・serve・Python の `mech_check(rays=…)`・`range_check(rays=…)`）。`grid` を書いた
  呼び出し・プロジェクトファイルのカードはエラーになるので、`rays` に書き直す。割合の値も変わる（瞳の面積に対する割合に近くなる）
- コンフィグの表を持つシステムの .json を、プロジェクトのインポート・レンズの出どころ（`source.file`）に `config` を書かずに使うと、コンフィグ 1 の
  値になる。前は、ファイルを書いたときのコンフィグの値だった。その値が要るときは `config` に番号を書く
- 状態が 2 つ以上あるプロジェクトを .zmx に書くと、全部の状態がコンフィグとして入る（CLI の `zmx`・`convert`、serve の `write`、GUI の
  「.zmx にエクスポート…」）。前は今の状態（CLI は状態なしの値）だけを何も言わずに書いていた。1 つの状態だけを書くときは、CLI は `--state 名前`、
  serve は `"current_state": true`、Python の `Client.write` は `current_state=True`、GUI は「今の状態だけを .zmx にエクスポート…」
- 最適化・差し替え・公差の補償子・ズームカーブの変数の範囲は、名前で書いた変数（`bfl.t`・`L1:0.r`）では要素の値（光の進む向きで書いた値）になった。
  前は面の表の値で、奇数枚のミラーの後ろでは符号が逆だった（`bfl.t=10:80` の間隔が −10 mm から始まった）。ミラーの後ろの範囲を負の数で書いていたら
  正に直す（`-80:-10` → `10:80`）。面の番号で書いた変数（`7.t`）の範囲は前と同じ
- 最適化とズームカーブの、プロジェクトの間隔・厚みの変数は、下限を書かなければ 0 で止まる。負の値まで探すときは下限を書く（`bfl.t=-30:`）
- GUI の `gui.board` に、見るパラメータの名前の並び `params` を足した。0.28.0 までの版は `params` の入ったボードを読めない（カードが初めの
  並びになる）
- Zernike 係数の解析（`zernike`・`zernike-field`。CLI・serve・Python・GUI のカード）とプラグイン `zernike` の `kind` のデフォルトは
  `fringe` になった（前は `standard`。メリットファンクションの項 `zernike` は前から `fringe`）。`kind` を書いていない呼び出し・
  プロジェクトファイルのカード・`--params-file`・メリットファンクションの項 `plugin` は、エラーにならずに値が変わる（同じ番号の項でも種類で
  意味が違う。デフォーカスの Z4 は √3 倍）。前の値が要るときは `kind` に `standard` と書く。GUI では、前の版で standard を選んで保存した
  カードにも種類は書かれていないので、カードの設定で standard を選び直す（種類は図の題と縦軸に出る）。`fringe` は 37 項までなので、`terms` を
  38 以上にして `kind` を省くとエラーになる。照合のファイル（`verify`）も、`config` に `kind` が無ければ書き足す
- Python の `API_VERSION` は 5.0（互換を壊すのは、上の `mech_check`・`range_check` の `grid` と `zernike` の `kind` のデフォルト）。
  `API_VERSION[0] == 4` を確かめているスクリプトは直す
- 部品表（`bom`、レポート、レイアウト図の品の名前の注記）の型番は、注文の型番になった（`LMR1_M` → `LMR1/M`。カタログの `slash` があるとき）。
  プロジェクトの `parts` を型番で書いていたら、`part` を注文の型番に直す（`LMR1_M` のままの項目は、どの品にも当たらず価格・メモが出ない）。
  `count` の列は `part` の隣に移った（CSV を列の番号で読んでいたら直す）
- Rust の `lensbench_cad::detail::details()` は `Option` でなく `Details` を返す（詳しい形を読めないビルドでは、どの部品も簡易外形になる）
- Rust の `lensbench_analysis::polgrid` の `basis_coeffs`・`obj_dir` を消した。入射の偏光を光線に垂直な面の正規直交の基底で与えるときは、
  `PolIn::new(..).basis(PolBasis::Orthonormal)` と書く。`PolGrid::trace` は引数に `PolBasis` を取り（前と同じ値は `Projected`）、格子の値は
  6 つ（Jones 行列と z 成分）になった

## v0.27.0 の後・v0.28.0 まで

- 光量の通し計算（`power-budget`）の照度の平均 `mean_w_mm2` は、センサの面全体の平均（入るパワー ÷ センサの面積）になった。前は光線の
  当たった箱だけの平均。光がセンサに当たらないときの `peak_w_mm2`・`peak_pixel_e_per_s` は null でなく 0 になる
- GUI の操作の記録（`lensbench-gui-ops`）の版が 4 になった。見るパラメータの値の変更は、操作 `set_param` でなく文書の変更 `edit` として
  残る。版 3 までの記録は読まないので、記録し直す
- 面の `medium`（面の上書き `surface_edits`・レンズの面・空気のブロックなど）に `MIRROR` と書くとエラーになる。前は面の上書きに書くと
  その面だけが反射に変わり、後ろの面が反射した向きに並ばない誤ったシステムになっていた（レンズデータの表で、レンズの最後の面の材料に
  MIRROR と打って保存したファイルにも入る）。そのファイルは、テキストエディタで `surface_edits` の `"medium": "MIRROR"` を消してから開く。
  反射させるときはミラーのブロックを使うか、レンズの中の面に `"action": "reflect"` と書く。ミラーの面の媒質の上書きもエラーになる
- 奇数枚のミラーの後のインポート（`import` の `file`）は、中身を丸ごと鏡に映して置く。インポートの中の座標ブレークと面の前後の傾き x・y は、
  展開したシステムでは符号が逆になる（偏心と z まわりの回転はそのまま）。インポートのブロックの `surface_edits` で `before`・`after`・
  `coordinate_break` を書いていたら、x・y の傾きの符号を確かめる（値はミラーの後の座標で読む）
- Python の引数の多いメソッドの設定は、名前でだけ渡せる。`optimize(vars, *, merit=…)`・`image_sim(image, *, …)`・`zoom(systems, vars, *, …)`・
  `interference_detector(sample, reference, *, …)`・`trace(field, px, py, waves, *, …)`・`trace_rays(start, direction, waves, *, …)`・
  `trace_many(systems, field, px, py, waves, *, …)`。`optimize(v, "spot")` のように並び順で渡していたら `optimize(v, merit="spot")` と書く
- Python の `run_batch` の関数は、`threads=1` でも主スレッドの外で呼ばれる（待つ側が Ctrl-C を受けるため）。主スレッドでしか使えない物
  （`signal.signal` など）は関数の外で用意する。拡張の検査 `lensbench_sdk::check` は、試しの設定を作れないモデルも挙げる（`example_config` を書く）
- 傾けた（`tilt`）レンズ・群のすぐ後ろの面の厚みのパラメータ（`a9.t`・`7.t`）は、後ろの間隔だけの値になった（空気のブロックに書いた値と同じ）。
  前は、元の光軸へ戻る座標ブレークの分（1 mm に満たない端数）も入っていた。前の版で読んだ値を範囲や目標に書いていたら、空気の値に直す。
  面の表の `t` は前と同じ和のまま。傾けた群の最後の空気の名前（`g1.t`）も、この面の厚みを指す（前は動かしても正しくない面を指していた）
- 傾けたブロックのあるシステムを書いたシステムファイルに `place_returns`（後ろの要素が従う範囲）が入り、`system_hash` が変わる。0.27.0 までの版は
  このファイルを読めない。.zmx には値で書くので、OpticStudio や .zmx を直に開いた系では、傾けた範囲の中の厚みを変えても後ろは動かない
- Rust の評価関数の項（`lensbench_design::term_spec`）の `surf`・`to`・`from` は `usize` から `lensbench_core::SurfSel`（番号か名前）に、
  `GlassParams::surfaces`・`AsphereParams::surfaces` は `Vec<usize>` から `SurfList` になった。番号は `5.into()`、並びは
  `SurfList(vec![1.into(), 3.into()])` と書く。JSON・CLI・Python の番号の書き方はそのまま使える
- 複数の状態を並べた最適化で、空気・玉などの名前で書いた変数（`A3.t`・`L1.dx`）は、状態ごとにその名前の物を動かす。前は最初の状態で
  引いた番号を全部の状態に使い、要素を外した状態などで別の面を動かしていた。ミラーを外して光の向きが変わる状態では厚さと曲率の符号を
  合わせ、空気が 1 つに合わさる状態ではその空気の分だけを動かす。公差では、名前の指す番号か、前にある反射の数が状態で違えばエラーになる
- 奇数回の反射の後にある群の `shift`（変数・公差・`set_params` など）は、光の進む向きが正になった（前は逆。プロジェクトファイルの `shift` は
  前から光の進む向きが正）。Rust の `lensbench_optim::Var::links` は `(構成, パラメータ)` の組から `Link` になった
- 解析の引数の一覧（serve の `analysis_args`、Rust の `ParamTy`）に、面の並びの型 `surfaces` が増えた（`rays` の `surface` など。前は `str`）。
  `coating-curve`・`pol-pupil-map`・`surface-map`・`surface-section`・`sag-table` の `surface` は `str` から `surface` になった。
  値の書き方は同じ。Rust で `ParamTy` を全部挙げて分けていたら `ParamTy::Surfaces` を足す
- 往復するシステムで、id の無い空気の厚みを番号（`5.t`）で変えると、復路の同じ空気も一緒に変わる（id のある空気と同じ）。前は往路だけが変わり、
  1 つの空気の厚みが行きと帰りで違うシステムになっていた。展開したシステムに復路のピックアップが増え、書き出したシステムファイルの `system_hash` も
  変わる
- 面の名前 `object`・`image` は、物体面・像面を指す（コメントが `image` の別の面より先に引く）
- 図の記述の JSON（serve の `figure: true`、Python の `plot_figure` に渡すもの）で、結果への注意が `notes` から新しい欄 `warnings` に
  分かれた。`notes` は図に添える断り書きだけになる。注意の文を `notes` から読んでいたコードは `warnings` を読む
- `spot` の `points`（スポットダイアグラムの点）は、値を求めた光線の点になった。前は `rings` によらず 8 リングの六角の点で、先頭が
  主光線だった。前と近い細かさの点が要るときは `rings` を 8 にする（値も 8 リングで求まる）。主光線の位置は `chief` で読む。Rust の
  `analysis::spot_points(s, field, sp, waves)` は `analysis::spot` の結果を渡す形になり、`analysis::hexapolar` は無くなった
- GUI の「システム」と「システムの設定」のパネルは、プロパティ（選んだ物に従う 1 枚のパネル）になった。serve の `gui_open` の `panel` の
  `system` は無くなり、`settings` はプロパティを出す（選んでいる物があればその欄。システムの設定を見るには選択を外す）。`system` を
  渡していたコードは `settings` にする
- GUI のスクリプトのパネルは、実行の種類の 1 つになった（上の帯の「▼」で「スクリプト」を選ぶ）。serve の `gui_open` の `panel` に
  `scripts` を渡していたコードは `script` にする
- GUI の `gui.board` に、組むのほかのワークスペースのカード `spaces`（`evaluate`・`design`・`tolerance`・`measure`・`output` をキーにした
  カードの並び）を足した。`cards` は組むのワークスペースのカード。0.27.0 までの版は `spaces` の入ったボードを読めない（カードが初めの並びになる）
- GUI の「画面の配置」の初期の並び（解析中心・カタログとシステム・2 画面）は無くなり、ワークスペースに替わった
- GUI の操作の履歴はパネルでなくなった（上の帯の元に戻す・やり直すの右の「▼」で開く）。serve の `gui_open` の `panel` に `history` を
  渡すとエラーになる
- GUI の解析の「コピー」「保存」の CSV・テキスト（タブ区切り）は、画面の表と同じ形になった。行の中の小さい組は `rays.total` のような列に、
  同じ項目を持つ組の並びは 1 つの表に、行列は 1 つの表にまとまり、座標・方向の 3 つ組は `vertex[1]`・`vertex[2]`・`vertex[3]` の列に、文字の並びは 1 つの欄に入る。前は組ごと・行ごとに別の表だった。
  列の名前や `# 名前` の行で表を探していたコードは直す。JSON の形は変わらない（決まった形が要るときは JSON を使う）
- GUI のパネルは役割の決まったエリアに入る。名前を付けて保存した並び（「今の並びを保存」）は無くなり、前の版で閉じたときのパネルの並びは
  読まない（初めの並びになる）。エリアの大きさとたたみはアプリの設定 `frame` に入る
- 機構部品の寸法の `holds` に `seat_back` を足した。光の入る側の止め輪で奥の固定の縁に押し当てる部品は、座を縁（光学素子の後ろの面が
  当たる位置）にして `seat_back: true` と書く。`catalog-step`・`cad-step` は、止め輪が前半にあり、その奥に保持径より細い穴の縁が
  あれば、座を縁にして `seat_back` を返す（前は止め輪の奥の面を前面の座にしていた）。カタログのそのような品を `"seat": true` で
  置いたプロジェクトは、光学素子の厚みで部品の位置が変わる（厚みが前の座から縁までの長さと違うとき）。自分で測って保存した品は
  そのまま読める
- 機構部品の `fold`（光軸を折る部品）は、保持する光学素子の座に置く（`holds` に書き、`"seat": true`）。`on`・`at`・`gap`・`after` で置くと
  「光軸を折る部品は保持する光学素子の座に置きます」のエラーになる。光を分ける部品（`fold.through`）は `reversed` でもエラーになる。前の版の
  まっすぐな部品として置いていたプロジェクトは、光学素子の座に置き直す（光を分ける部品は `reversed` も外す）
- アプリの設定: 図の書き出しの設定（幅・注記の大きさと桁数など。`rays` から `export` に移った）と、レンズデータで隠した列（`lens_hide` から
  `lens_table.hide` に移った）は、前の版で保存した設定を読むと初めの値に戻る。見た目・フォルダ・メモリの上限・計算時間の表示・開いていた文書と
  最適化の設定は残る
- 機構部品の外形（`outer_diameter`）を書いた部品は、壁を外形までにした（`outline` が `square` なら正方形）。前は穴の外の光をすべて切っていたので、外形の外を通る光と
  光学素子は切れず、`mech-check` の `collision` にもならない。同じミラーを別のブロックでもう一度書いた系では、`holds` に 1 つ目だけを書くと 2 つ目の面は
  切られなくなる。両方を `holds` に書く
- `"seat": true` で置く機構部品は、光学素子の面が座の縁で当たる所（矢高）で置く。前は面の頂点を座に合わせていたので、座の穴に
  入る凸の面・縁で当たる凹の面の部品は、矢高の分だけ位置が変わる。裏返した部品（`reversed`）の座は、光学素子の後ろの面が当たる
  座になる（`MechSpec::flipped` は厚みを取らない）
- GUI の解析の ☰ の「設定に名前を付けて保存」と「設定を読む」は、カードのセット（「カードのセットとして保存…」と、結果のボードの「カードのセット」）に
  替わった。前の版で名前を付けた設定（アプリの設定の `ana_presets`）は読まないので、残したいものは前の版で「設定をファイルに保存…」で書き出し、
  「設定をファイルから読む…」で読んでからセットに保存する
- 状態のピックアップ（`picks`）の `to` に、面の上書き（`surface_edits`）で変えられない欄を書くとエラーになる（レンズの最後の面の `t`、往復する
  ブロックの往路の最後の面の `t`・`medium`・`dn`・`disp`、戻るミラーの `t`・`medium`）。レンズの最後の面の `t` を変えていたピックアップは、後ろの
  間隔のブロックに id を付けて `{"to": {"block": "d1", "item": "t"}, …}` にする（値・倍率・足す量はそのまま）
- 群・カタログの品の中のミラーの `back` や BS から戻る光は、群（品）の前のブロックも戻る。`join` で群の中の BS に入った光は、群の後ろの
  ブロックへ続く。前は群の端で黙って終わっていた（像面がそこに来た）。群の端で終わらせていたプロジェクトは、群の前のブロックを
  通った後の系になるので、像面の位置を見直す。偏心・チルト・移動のある群から出る形と、`join` で途中から入る群の `surface_edits`・
  `surface_ops`・`stop` が BS より後の面に当たる形はエラーになる
- 状態のピックアップの `to` にビームスプリッターの面の欄を書くとエラーになる。大きさ・ガラスなどはブロックの項目（`{"block": "BS", "item": "size"}`）で変える。
  カタログの品の中でファイルをインポートしたブロックの中（`T/L`）の面の欄もエラーになる
- 光束がビームスプリッターを 2 回以上通る経路では、群の面の上書き（`surface_edits`・ピックアップ）でそのビームスプリッターの面を指すとエラーになる
  （ビームスプリッターのブロックを変える）。中にビームスプリッターか戻るミラー（`back`）のあるカタログの品を 2 回以上通るときの、品の面の上書きも同じ
  （品の中身を変える）
- インポートしたプロジェクトの面を外から上書きするとき（`surface_edits`・ピックアップ。インポートを入れた群の面も）、次はエラーになる。
  インポートの中のブロックで変える（インポートの `set`、ピックアップなら道 `T/L`）
  - 中の偏心・チルトしたブロックの面の `t`
  - 中で光束が 2 回以上通る面（中に戻るミラーがあるなど）の、`radius`・`c`・`conic`・`t`・`medium`・`dn`・`disp` 以外の欄。2 回以上通る
    ビームスプリッターの面は全部の欄

- v0.27.0 までの GUI の面の表の「状態ごとに変える」で足した行（`states` の `set` の `surface_edits`）には、次の 2 つの形が文書に残る。
  自動では直さない。当てはまる文書は直す
  - 要素（レンズ）の最後の面の `t`（`"surface_edits": [{"surface": 最後の面, "set": {"t": 値}}]`）: その状態を選ぶと
    `the thickness after the last surface of a lens isn't used` の誤りで組めない。値は、要素の後ろの空気のブロックに `id` を付けて
    状態の `set` に `{"d1": {"t": 値}}` と書き、最後の面の `t` の行は消す（GUI では状態の表の要素の「後ろの間隔」の行）
  - 鏡で折り返した後の要素の面の `radius`・`c`・`asph` の係数・途中の面の `t`（`radius`・`c`・`asph` はその面より前の反射面が奇数枚、
    `t` は面自身までを数えて奇数枚）: 値が系の符号（折り返した後の向き）で書かれていたので、状態を選ぶと符号が基本と反対になる
    （値を変えていなくても）。0.28.0 から値は要素を光が進む向きで書く（基本の `surface_edits` と同じ）。値の符号を逆にするか
    （`conic` は変えない）、行を消して状態の表で足し直す
  - 同じ折り返した後の面を行き先にした状態のピックアップ（`states[].picks` の `to` が `{"block": id, "surface": i, "field": "radius"}` など）:
    `offset` も系の符号で書かれていたので、符号が反対になる。`radius`・`c`・`asph`・`t` の行き先は `offset` の符号を逆にする
    （`scale` は、行き先と元の面で折り返しの向き〔反射面の枚数の奇数・偶数〕が違うときだけ逆にする）。またはピックアップを付け直す

### Rust の API
- 拡張の SDK の `gui` から `egui` の再輸出を外した（渡す口はもう無い）。GUI の見せ方の型は `lensbench_gui::ext` から
  `lensbench_gui_model::ext`、`GuiExtensions` は `lensbench_gui_run::ext` に移った（`lensbench_sdk::gui` からの名前は変わらない）。
  読む口は `Analysis::cmd()`・`object_arg()`・`Detector::object_arg()` の代わりに欄 `cmd`・`object` を読む。`ObjectArg` の
  `specs()`・`specs_for(..)` は `fields(chosen, plugin_params)`（検出器は `Detector::fields()`）、`json(..)`・`json_for(..)` は
  `lensbench_gui_model::ext::object_json(&fields, ..)` にする
- 図の記述 `lensbench_analysis::figure::Figure` に欄 `warnings`（結果への注意）を足し、`notes` から分けた
- 面の表の答え（serve の `surface`、`Answer` の面の表）の型 `SurfacesView`・`SurfaceView`・`UnitView`・`SolveView`・`PickupView` は、
  `lensbench_engine::session::views` から `lensbench_project::surface_view` に移った。`use` の行を直す（欄と JSON の形は変わらない）
- 注意の一覧（serve の `notices`）の型 `Notice`・`Target`・`NoticesView` は、`lensbench_engine::session::notices` から
  `lensbench_project::notices` に移った。`use` の行を直す（欄と JSON の形は変わらない）
- 熱の構成の設定 `lensbench_engine::ThermalReq` は消え、`lensbench_core::thermal::ThermalSpec`（serde で読み書きできるようになった）に
  なった。型の名前を替える（欄と JSON の形は変わらない）
- 最適化・ズーム軌跡・熱の構成の結果の型 `OptimizeView`・`TermValue`・`RayCount`・`GlobalView`・`HammerView`・`SolutionView`・`AsphereView`・
  `AsphereTryView`・`GlassView`・`GlassChangeView`・`ZoomView`・`ZoomPoint`・`ThermalView`・`ThermalPoint` と、状態の表の行
  `ConfigRow` は、`lensbench_engine::session::views` から `lensbench_design::views` に移った。`use` の行を直す（欄と JSON の形は変わらない）
- カタログの一覧の行を分ける欄の名前 `REST_KEYS` は、`lensbench_engine` から `lensbench_catalog::spec` に移った。`use` の行を直す（中身は同じ）
- Web Worker の入口 `lensbench_gui::web_worker` は、新しいクレート `lensbench-gui-run` の `lensbench_gui_run::worker::entry` に移った。
  `call`・`stop`・`progress` は、初めに計算の場（`lensbench_engine::global()`）を受け取る
- `lensbench_project::SplitterSpec` の `coat` は `String` から `Option<String>` になった（`None` は「書いていない」、空の字は「コーティングに
  すると決めて、名前がまだ無い」）。読む側は、空の字もコーティングなしとして扱う（分岐比で計算する）。ファイルの書き方は変わらない
- Web 版の入口の `Extra::lens_index`（前もって作ったカタログの一覧）は、置き場のパスでなく、ページからの相対の URL になった
  （例 `vendor/lenses.json.gz`）。一覧はファイルの束（`packs`）に入れず、そのまま置く
- システムのまとめの並び: `lensbench_engine::report::Options` に欄 `layout`（`Option<ReportLayout>`）を足し、`Options::analysis_names()` を
  消した（使う並びは `Options::layout()`、解析は並びの `ReportItem::Analysis`）。`ReportReq` に欄 `layout`、`lensbench_project::Design` に
  欄 `report` が増えた。構造体の式で作っているコードは `..Default::default()` を足す
- 機構部品の詳しい形の読み手 `lensbench_export::detail::DetailSource::load`（と `Details::load`、閉包の形）に、光軸を折る部品の
  置き方 `fold: Option<detail::Fold>` を足した（同軸の部品は `None`）。`lensbench_cad::detail::detail_of_step`・`load_detail` も同じ。
  `lensbench_export::scene::MechShape` に欄 `fold`・`fold_with` が増えた（光軸を折る部品の置き方と対の枝の名前。同軸の部品は `None`・空）
- 3D のレイアウト図の答え: `Session::preview` は `Answer` を返す（前は `Value`）。`layout`・`preview` の `plane: "3d"` の答えは
  `Answer::Layout3d`（網と光線を型のまま持つ `lensbench_engine::Layout3d`）になった。JSON（serve の結果と同じ形）が要るときは
  `Answer::into_json` か `Layout3d::to_json`。断面図の答えは今までどおり `Answer::Json`。`Session::preview_layout` と serve の結果は変わらない

## v0.26.0 の後・v0.27.0 まで

- カタログのプリズム（`source` のあるプリズムのブロック）は、ブロックに `mode` を書かなければ品に書いた `mode` で置く（前は品の `mode` を
  使わず、ブロックに書かなければ `fold` だった）。`"mode": "retro"` の品（retro の直角プリズムをユーザーカタログに保存した項目など）を
  `mode` なしで置いていたプロジェクトは、fold から retro に変わる。fold のままにするには、ブロックに `"mode": "fold"` を書く（GUI では
  プリズムの使い方で「90° 折り曲げ」を選ぶ）。品に `mode` が無ければ前と同じ fold

### Rust の API
- `lensbench_project::prism::PrismSpec` の `mode` は `RightUse` から `Option<RightUse>` になった（`None` は「書いていない」で、カタログの
  プリズムでは品の `mode` に従う）。使い方を読むときは `PrismSpec::use_mode()`（省けば fold）を使う。`PrismKind` に
  `HypotenuseMirror`（斜面の外側がミラーの直角プリズムミラー）が増えたので、`match` に腕を足す

## v0.25.0 の後・v0.26.0 まで

### Rust の API
- `lensbench_project::Sensor::qe` は `SensorQe` から `Option<SensorQe>` になった（`None` は QE の分からない品。QE を読む計算は QE = 1 で注意を出す。
  `Sensor::no_qe_note` で読む）。`PixelFilter` の `polarizer`（`Option<PixelPolarizer>`）で偏光子を持ち、
  `PixelPolarizer::extinction_at(l, channel)` は色ごとの表のために色（`Option<Channel>`）を取る。`match` と呼び出しを直す
- 光束の折り返し `lensbench_project::Beam` の `turn`・`Project` の `turn` の型を `BlockFace` から `TurnFace` に変えた（BS の面
  `face` を足し、`surface` は `Option<usize>`。`coordbrk`・`back` は無い）。玉の面は `TurnFace::lens(id, i)` で作る。
  `turn_points` と `Opened::turns` も `TurnFace`。ファイルの書き方は変わらない（`turn` に `back`・`coordbrk` を書くと、前と同じく誤り）

## v0.24.0 の後・v0.25.0 まで

- カタログのカメラの品（ユーザーカタログの `camera`）の `cover_glass: {"thickness_mm": t, "glass": g}` は
  `window: [{"kind": "cover", "thickness_mm": t, "glass": g}]` に書き替える（IR カットフィルタなどほかの板は、レンズの側から順に
  並べる。板の後ろの空気は `air_after_mm`）。`flange_back_mm` は空気換算の長さ（板の厚さ t を t/n で数える。規格のフランジバックの
  意味）。センサの面までの機械の長さを書いていたなら、板の分 Σ t(1 − 1/n) を引いた値にする。`cover_glass` はエラーになる
- Rust の `lensbench_docedit::fmt_num`・`lensbench_docedit::i18n::fill` は `lensbench_core::text::fmt_num`・
  `lensbench_core::text::fill` に移った。`use` の道を替える
- 公差の設定（`tolerance --spec`・serve の `tolerance`・Python・プロジェクトの `design.tolerance`）の `radial` は
  オブジェクトになった。`"radial": true` は `"radial": {}`、`"radial": "normal"` は `{"dist": "normal"}`、`"radial": "normal:3"` は
  `{"dist": "normal:3"}` に書き替える。`false` は項目ごと消す。前の書き方はエラーになる。値を持つ項目（`trials`・`seed`・`dist`・`preset`・`wedge_face`・`catalog`・`comp_iters`・`comp_mode`・`method`・`surrogate_tol`・`merit`・`rings`・`reference`・`sensitivity`・`percentiles`・`samples`）に `null` を書くと誤りになる（前は `{"trials": null}` を既定として読んだ）。`null` は項目ごと消す。省いてよい欄（`lenses` の値の `null` ＝公差なし、など）は今までどおり
- Rust の `lensbench_project::device_item`（カタログのカメラの品）: `SensorFilter` の `Bayer { bayer }`・`Polarizer { polarizer }` は
  `Grid(FilterGrid { bayer, bayer_cell, polarizer })` の 1 つになった（ベイヤーと偏光子を両方持てる）。並びと偏光子は
  `SensorFilter::bayer()`・`SensorFilter::polarizer()` で読む。`PolarizerFilter::extinction` は `Option<Qe>` から `Option<CatalogQe>`
  （色ごとの表も持てる）に、`CameraItem::sensor` は `Option<Box<SensorSpec>>` になった。カタログの JSON の形は変わらない

## v0.23.0 の後・v0.24.0 まで

- GUI の操作の記録で、レンズデータの表へカタログの行を落とす操作（`drop_pick`）に `lock`（足した玉をロックするか）が要る
  ようになった。前の版で記録した `drop_pick` を含むファイルは流し直せないので、記録し直す
- プロジェクト・システムファイルの面の行で `semi` を省くと、自動（光線から求める）になった（前は 0 の固定）。書いていない物体面・
  像面も自動。座標ブレークの面は前と同じく 0。前の版が書いたシステムファイルで半直径 0 の面は `semi` を省いているので、自動として
  読む（0 の固定にしたい面は `"semi": 0` と書く）。半直径は追跡には効かない（浮動開口は、数で固定した面にだけ付く）が、処方箋・
  レイアウト・機構部品の検査・CAD と .zmx の書き出しの値が変わる
- 上の変更で、省いた半直径が自動になった系は `system_hash` が変わる（v0.23.0 の見本を含む）。`system_hash` を v0.23.0 以前の値と
  比べていたら、結果を残し直す
- Rust のクレート `lensbench-combo` は `lensbench-docedit` に名前が変わった（組合せの型 `Combo` は無くなり、GUI の編集を文書の
  操作にする層になった）。依存に書いていたら名前を替え、`use lensbench_combo::…` を `use lensbench_docedit::…` にする。
  モジュールも `combo` → `elem`、`combo_from` → `doc_from`、`combo_groups` → `group_edit`、`combo_reshape` → `reshape`、
  `combo_split` → `split`、`combo_tree` → `face_items` に替わった。要素の型 `Pick` は無くなり、要素はブロック
  （`lensbench_project::Block`）のまま `lensbench_docedit::elem::prelude::*` のトレイトで読み書きする。
  文書の操作そのものは `lensbench_project::doc_ops`（[ライブラリ](rust.md) の「文書の編集」）

## v0.22.0 の後・v0.23.0 まで

- v0.22.0 が書いた `System` の pickle は読めない（システムファイルから作り直す）
- システムの hash（`system_hash`・`s.hash`・解析の結果の `system_hash`）は、コーティングファイルのパスの代わりに、コーティングの
  ファイル（コーティングファイル・隣の自動の表・`coating_tables`）の名前と中身の SHA-256 を入れるようになった。コーティングファイルを
  使う系は前の版と違う値になるので、前の結果に刻んだ hash・`runs` の続き（`resume`）とは合わない。システムファイルには
  `system.coating_files` が増える
- プロジェクトから展開したシステムには、ブロックの面の名前（`system.surface_names`）が入るようになった。プロジェクトの系の hash は
  前の版と違う値になり、前の結果に刻んだ hash・`runs` の続き（`resume`）とは合わない
- システムファイルの一番上の `coatings`（コーティングの実測表・モデルのパス）は、システムの中の `system.coating_tables` に移った。
  一番上に知らない鍵があると誤りになるので、`coatings` を書いたファイルはその並びを `system` の中の `coating_tables` へ移す
  （相対パスは前と同じくファイルのフォルダから）。Python の `coatings=` は置き換えではなく、プロジェクト・システムファイルの
  `coating_tables` の後に足す。Rust の `sysfile::save`・`to_string` は膜のパスの引数を取らず、`sysfile::Meta`・`open::Opened` の
  `coatings` は無い（`System::coating_tables` を使う）
- ブロック・群・取り込みの群の `id` に `/`・`:`・前後の空白を使えなくなり、木の中で同じ id を 2 回使うと誤りになった（前は BS の
  id だけ検査していた）。読めなくなったプロジェクトは、誤りの文が示す id を書き換える（状態の `set`・光束の `turn`・面の参照・
  値の住所などでその id を指している所も一緒に）

## v0.21.0 の後・v0.22.0 まで

- CLI の `project upgrade` は無くなった。v0.21.0 より前に書いたプロジェクト・ユーザーカタログ・システムファイルは、v0.21.0 の
  `lensbench project upgrade <ファイル>…` で一度だけ書き換えてから読む（古い書式を読んだときの誤りの文がこの手順を案内する）。
  Rust の `lensbench_project::upgrade` も無い
- GUI の「ファイル > 操作を記録」のファイルは版 3（文書の変更を serve の `doc_edit` と同じ操作で持つ）。0.21.0 までに記録した
  ファイル（版 2）は流し直せないので、要るものは記録し直す
- GUI が次に開いたときに戻す作業の状態は、前の版で保存したものを戻さない（空の組合せで始まる。開いていたファイルは開き直す）。
  保存していない組合せは、版を上げる前にプロジェクトとして保存しておく
- 拡張（`lensbench-sdk` の `gui` 機能）が再輸出する `egui` は 0.38 になった。パネルを持つ拡張は、egui 0.38 に合わせて組み直す
- レポート（CLI の `report --json`・serve の `report`）の結果の `catalog_parts`（カタログの玉の数）は `parts`（部品表の置いた品の数、
  機構部品・特注の品も含む）になった。レポートの「カタログ品」の節は「部品表」（`bom` を品ごとにまとめた表）に置き換わった。
  Rust の `lensbench_engine::report::html` は `CatalogPart` の並びの代わりに部品表の置いた品ごとの行（`defs::bom::placements`）を取る

## v0.20.0 の後・v0.21.0 まで

### 先にすること: ファイルを一度だけ書き換える
- プロジェクトの書式は版 2、システムファイルは版 3 になった。前の版のファイルは読まない（誤りの文が変換を案内する）。
  `lensbench project upgrade <ファイル>…` で、プロジェクト・ユーザーカタログ・システムファイルをその場で書き換える（字下げは元のまま。
  控えを取ってから）。書き換えた後に今の版で読めるかを確かめ、読めなければ誤りで止まる。この変換は v0.21.0 にだけある（v0.22.0 で無くなった）
- 変換が直さない所（手で直す）:
  - ミラーの後のブロックの面の上書き（`surface_edits`）の `radius`・`c`・`t`・`asph`・`toroid` の符号。今の版はブロックを光が進む向きの
    符号で書く（前はミラーの後は展開したシステムの符号）
  - `fields.solve`・`glrs` に展開したシステムの面の番号を書いたファイル（読み込みで誤り。ブロックの面 `{"block": "L1", "surface": 0}` か
    `"object"`・`"image"` に直す）。機構部品の `at` が面 1 以外の面の番号のファイルも同じ（`on` にブロックの面を書く）
  - 面の種類を Fresnel・Binary 2・GRIN などに変える面の上書き（変換が誤りで止まる。今の版の面の上書きには書けない）
  - 屈折率の環境の補正: 既定が「補正する」に変わった（下の「結果が変わる所」）。変換は値を足さないので、前と同じ結果にするには
    プロジェクトに `"environment": {"adjust_index": false}` を書く
  - 玉のブロックでない縁の仕上げ（`finishes` の縁）は捨てて注意を出す
- GUI: マルチコンフィグの表のピックアップのうち `gui.view.mc_picks` にあったものは外れる（値は状態に残る。つなぎ直す）。操作の記録（版 1）と、
  前の版の GUI が残した作業の状態は読まない

### 結果が変わる所
- 屈折率の環境の補正の既定: プロジェクトの `environment.adjust_index` の既定が true。基準温度が 25 °C のガラス（同梱の OHARA・HOYA）を
  使うプロジェクトは 20 °C でも屈折率が変わる（f≈48 mm の単レンズの焦点で S-BSL7 +1.2 µm、S-FPL51 −3.0 µm。N-BK7 は変わらない）。
  .zmx を直接読む系は変わらない。今の版で .zmx を開いて作るプロジェクトは .zmx の値（多くは補正しない）を書くが、前の版で作った
  プロジェクトは値を持たないので、変換した後は新しい既定になる
- 鏡の後ろの透過・鏡の前の反射の Binary 2 と利用者定義の形の位相: 近軸量（EFL・BFL・瞳の位置など）の符号を直した。実光線は変わらない
- 偏心・傾けたブロックの厚さを面の上書きで変えた系: 後ろの面が、中身を書き換えたときと同じ所に置かれる（傾き 5° の玉で最大 0.17 mm）
- 玉の中身の最後の面の `t` を面の上書きに書くと誤り（後の間隔は後の空気のブロックに書く）
- `info` の `system_hash`: システムの書き方が変わったので、全部の系で前の版と違う値になる
- ほかの系・ほかの解析の値は変わらない（例と試験の 153 系の総当たりで、例は前の版のファイルを変換して比べ、`system_hash` のほかは
  v0.20.0 と同じ出力。前の版が書いたシステムファイルを変換したものも同じ）

### プロジェクトファイル（版 2）の書き方
前の書き方と今の書き方。どれも `lensbench project upgrade` が書き換える（上の「直さない所」を除く）。説明は [プロジェクトファイル](project-file.md)。

| 対象 | 前 | 今 |
|---|---|---|
| 面（玉・面の並び・像面・物体面） | `glass`・`coat`、特別な面の `row` | `medium`・`coating`、種類は `shape`・`action` などを面に直接。知らない鍵は誤り |
| 媒質の数 | `"1.5"`・`"1.6,40"`（文字列） | `1.5`・`{"n": 1.6, "v": 40}` |
| 鏡 | `radius`・`conic`・`semi`・`aperture`・`coat`・`row`、折り曲げの `tilt` | 面は `surface`、折り曲げは `fold: [x, y]`。置き方（`decenter`・`tilt[3]`）は取り付けのずれ |
| 絞り | 玉の `"stop": true`、取り込みの `"stop": true/false`、`surface_ops` の `set_stop` | ブロックの `"stop": i`（そのブロックの面 i） |
| 面の上書き | `{"surface", "coordbrk", "fields"}` | `{"surface": i, "set": {…}}`・`{"coordinate_break": i, "set": {…}}`（面の書式と同じ鍵） |
| BS の分岐 | `t`・`r`・`d` | `"ports": {"b": […], "c": […], "d": […]}` |
| 光束を既定の解析から外す | `"off": true` | `"analyze": false` |
| .zmx・系・ユーザーカタログの取り込み | `"type": "zmx"`・`"type": "user"` | `"type": "import"` と `source`（`file`・`user`・`catalog`） |
| 玉の出どころ | `{"vendor", "part"}`・`{"zmx", "lens", "config"}` | `{"catalog": {"vendor", "part"}}`・`{"file": {"path", "lens", "config"}}` |
| カタログの鏡・BS・機構部品 | 中身をブロックに写す、`catalog`（パス）・`item`、`gui.view.parts` | `source`（`{"catalog": {"vendor", "part"}}` か `{"user": {"path", "item"}}`）。中身は展開のときに品から引く |
| 機構部品を置く面 | `at`、`tilt` 2 つ | `on: {"block": id, "surface": i}`、`tilt` 3 つ |
| 面の仕上げ | 最上位の `finishes` の一覧 | 面の `scatter`・`reflectance`、玉の `edge`、機構部品の項目 |
| 面の参照（ピックアップの `src`・ソルブの `other`・視野の条件・`glrs`） | 展開したシステムの面の番号・名前 | `{"block": id, "surface": i}`、物体面・像面は `"object"`・`"image"` |
| 状態の系の値 | `project` | `system` |
| マルチコンフィグの表のピックアップ | `gui.view.mc_picks` | 状態の `picks`（CLI・Python でも効く） |
| アフォーカル | `"afocal": "mr"` | `"afocal": true` と `"afocal_unit"` |
| 最適化・公差・差し替え探索・ズームの設定 | `gui.optimize` など | 最上位の `design`（`optimize`・`tolerance`・`swap`・`zoom`） |
| システムファイル | `catalogs`・`coat_tables`、`temperature_c`・`pressure_atm`・`adjust_index`、機構部品の `tilt` 2 つ | `glass_catalogs`・`coatings`、`environment`、`tilt` 3 つ |

- 光束の名前: `+` を含む名前と、ブロックの id と同じ名前は誤り（名前を変える）
- 状態の `set`・`system` の綴りの誤り・無いブロック・変えられない項目は、プロジェクトを読むときに誤りになる（前はその状態を選んだとき）
- BS の口の先で、往路を戻る鏡（`back`）の後にブロックがあるプロジェクトは読むときに誤りになる

### serve
- `combo_get`・`combo_set`・`combo_edit` と `load` の `combo` をやめ、`doc_get`・`doc_set`・`doc_edit` にした。場の文書はプロジェクトで、
  `doc_edit` の `ops` はブロックを id で指す操作（スキーマ `doc-ops`）。`undo`・`redo` の結果の `combo` は `project`、段の名前の
  `{"combo": …}` は `{"doc": …}`

### CLI・Python・GUI
- Python の `beams()` の辞書の鍵と CLI `beams` の JSON の行の鍵: `off` → `analyze`（意味が逆。`analyze` が false の光束が既定の組から外れる）
- Python の API は 4.0（壊れる変更は上の `beams()` の鍵と、`from_project` に渡す辞書の書式。`lensbench.__build__`・`register_surface` を足した）
- CLI: `lensbench project upgrade`・`lensbench version` を足した。`tolerance`・`swap` は `--spec` を省くとプロジェクトの `design` の設定を使う
- GUI: カタログの鏡・BS の中身の欄は変えられない（品から引くため）。絞りの面・.zmx の座標ブレークの面の値・コメント行・id の無い群の
  移動の行はピックアップを持てない。状態ごとの値を書いた要素は、その時の名前（ブロックの id）に固まる


## v0.19.0 の後・v0.20.0 まで

### 結果が変わる所
- 数値の約束を変えた（[数値の再現性の約束](numerics.md)）: 同じ実行ファイル・同じ CPU ではスレッド数によらず同じビット。CPU の
  種類（FMA の有無）・Web 版の違いは相対 1e-12 程度まで。AVX2・FMA のある CPU では、sin・cos・Huygens の和・MTF の瞳の補間を
  通る値（Huygens の `psf`・`huygens-mtf`・`mtf`・`pol-phase` など）の末尾の桁が前の版と変わる
- `optimize` の `--jac auto`: 解析的に求められる列が 2 個以上の項は解析的な微分（今までは 16 個以上）。反復の道筋と終わりの値が
  変わることがある（C0 の例で評価関数 0.1289 → 0.1263）。`--jac fd`・`forward` は前と同じ値
- `tolerance`: 試行・感度の値が既定で代理モデル（1 次の感度）の値。今までと同じ値は `"method": "full"`
- `nsc`: 分け方の既定が `auto`。作業の量の見積もりが大きい系はモンテカルロで追う（`warnings` に出る）。小さい系は前と同じ値
- `image-sim`: 回折 PSF が標本不足の点は幾何 PSF を使う（像面が焦点から大きく外れた系。前は明るすぎる像）
- `pop-beam`・`pop`: 面を通しても格子が変わらない段で、落ちていた縁の行・列の光が残る。光が格子の縁まで届く系では値が変わる
  （例と試験の系で M² が最大 2.7 %）。対称な系の重心・傾きは 0 に近づく
- 超広角の系（W2）の外側の視野: 瞳の縁で解ける光線が増える分、`mtf` のほか `rms`・`wavefront`・`zernike`・`psf`・`encircled`・
  `transmission` なども変わる（視野 4 で RMS スポット 0.6959 → 0.7005、波面の RMS 43.640 → 43.624 波）
- Grid Sag 面のある系: 矢高の計算をまとめた分、値が丸めの大きさ（相対 1e-11 以下）で変わる。Grid Sag 面の後ろにソルブのある系は
  `info` の `system_hash` が前の版と違う値になる
- 折り返しの系（P4・P14）の `relative-illumination`: 表示の末尾の桁（1e-5）
- ほかの系・ほかの解析の値は変わらない（例と試験の 153 系の総当たりで v0.19.0 と同じ出力。スレッド数によらず同じ）

### Python の API（3.0）
- 登録簿の解析は全部 `System` のメソッド（名前の `-` を `_` に）。名前で回すのは `System.run`・`run_file`
- 手書きだった `mtf`・`mtf_focus`・`mtf_field`・`geo_mtf`・`huygens_mtf`・`psf`・`rms`・`cardinal`・`mech_check` は引数と結果が CLI と
  同じ名前・形になった。`huygens_psf` は `psf(huygens=True)`。読み替えは [Python](python.md) の 3.0
- `System.analyze`・`analyze_file` は非推奨の別名（`run`・`run_file` を使う）

### serve・CLI・GUI
- CLI・serve の引数と名前は変わらない。公差の設定に `method`・`surrogate_tol` を足した
- GUI: 操作中の下書きは、自動の格子が 64 点以下の解析では作らない。比べる相手の結果で整数の差（`pupil_diff` など）を出さない

## v0.18.0 の後・v0.19.0 まで

### 結果が変わる所
- 超広角の系（画角 70° 以上）と折り返しの系: `relative-illumination`・`image-sim` は縁の光線の扱いで 6 桁目が変わる（超広角の
  系の外側の視野で +1e-6）。超広角の系の `psf`・`encircled`・`line-spread`・`mtf-focus` は 1e-4 ほどの桁で動くことがある
- `mtf-focus`: 自動の求積の点数を掃引の点の最大にそろえるので、点数が増える点の値が求積の差だけ変わる（多くの系は 1e-5 以下、
  例の系の最大は 1.0e-3）
- 瞳が切れた系の `mtf`（補間の格子が使えない縁の点がある系）: 周波数 0 が 1 になるよう光量の数え方を直した分、ほかの周波数も
  変わる（超広角の系の端の視野で数 %）。けられの無い系は変わらない
- Grid Sag 面のある系: 交点と法線の計算を整理した分、値が丸めの大きさ（相対 1e-8 以下）で変わる。Grid Sag 面の後ろにソルブの
  ある系はソルブの厚さも同じ大きさで変わるので、`info` の `system_hash` が前の版と違う値になる
- ほかの系・ほかの解析の値は変わらない（例の系の総当たりで v0.18.0 と同じ出力。スレッド数によらず同じ）

### Rust の API
- `System::ray_tracer`（波長ごとに 1 本ずつ像面まで追う関数）を足した（壊れる変更ではない）

### serve・CLI・GUI
- CLI・serve・Python の引数と名前は変わらない
- GUI: `lensbench-gui --perf OUT システムのファイル`（速さの計測、開発用）を足した

## v0.17.0 の後・v0.18.0 まで

### 結果が変わる所
- 解析の値は変わらない（例の系の総当たりで v0.17.1 と同じ出力）

### Rust の API
- 図の記述（`lensbench_analysis::figure`）に欄を足した: `Series::layer`（線の出どころ `Layer::{Now, Prev, Other}`）、`Panel::head` と
  `Row::more`（図の表の足した列）、`Figure::fields`（系の波長・視野）。構造体の式で作っているコードは `..Default::default()` を足す。
  線の種類に `Stroke::DashDot` を足した（`match` で全部の種類を並べているコードは枝を足す）
- 2 つ目の結果を重ねる `Figure::overlay(&other, &Overlay::…)` と、結果の JSON に相手の値と差を並べる `lensbench_analysis::compare::merge`
  を足した。解析は `Analysis::axes()` で横軸の鍵（`compare::AxisKey`）を名指しできる（既定は無し。壊れる変更ではない）

### serve・CLI
- serve: params の `doc` はどの method でも文書の id として読む（省けば今までどおり既定の文書）。`doc` という名前の鍵を別の意味で
  送っていたクライアントは無いはずだが、文字列でない `doc` は誤り（-32602）になる
- serve の `--root`・`--allow-remote`: 差し替え探索の項と spread・diff の中の zplm の項のファイルも確かめ、読めない zplm の項は誤りにする
  （前は確かめずに読んでいた）
- CLI: どの解析にも `--compare <FILE>` を足した（壊れる変更ではない）

## v0.16.0 の後・v0.17.0 まで

### 結果が変わる所
- FFT の `psf`・`encircled`・`line-spread`・`image-sim`: 瞳の格子が 256 を超えるとき、瞳の OPD を粗い格子の補間で求める。
  OPD の差は区間の中点で 1e-6 波以下で、例の系の総当たりでは出力の最後の桁が変わる程度。前と同じ値は `--exact-pupil`
- 実光線エイミング: 差分の刻みと初期値の当てはめを束によらないものにした。収束した光線の値はエイミングの許容の内で変わる
  （例の系の総当たりでは出力の最後の桁と、同じ値の点の選び方・縁の 1 標本の入れ替わり）。超広角の系（tests/aim_wide/W2）で、
  前は小さな束で落ちていた光線が通り、MTF・PSF 系の値が変わる。その光線を継続法で解く分、W2 の `mtf` は約 2 倍、`mtf-focus` は
  約 3.5 倍の時間がかかる
- 解析のメモリの上限: 解析が使ってよいメモリを 1 か所で決め、既定は実メモリの半分（Web 版は 1 GB）。前の版で通っていた大きい
  格子が、上限を超えると誤り（コード `resource.memory`）で止まる。自動の瞳の格子と掃引（`mtf-focus` など）は上限に収まる大きさ・
  同時に求める点の数まで下げ、下げたときは `warnings` に 1 行出す（値が瞳の格子に依る系では前と変わる）。上限は `--max-memory`
  （`8G`・`512M`・`50%`）か環境変数 `LENSBENCH_MAX_MEMORY` で変える
- `encircled` の x・y の帯と `line-spread` で `max` を与えたとき: 自動の像の格子を `max` までではなく PSF の広がりまで広げる
  （前は格子の外の光を落とし、収差のある軸外の視野で 0.04 ほど低かった）。円・正方形と、`max` を与えないときは変わらない
- `line-spread` の位置の両端の標本: 格子の端の点に乗る位置が、丸めによって 0 になることがあった。端の点の値を返す

### Rust の API
- `lensbench_engine::report::Options` に `analyses`（載せる解析の図）を足した。構造体の式で作っているコードは `..Default::default()` を足す
- SDK の `lensbench_sdk::analysis` に図の記述 `figure`（`lensbench_analysis::figure`）と `read_json` を足した（壊れる変更ではない）。拡張の解析は
  `Analysis::figure` で図を返せる
- `lensbench_core::par::Ctx` に `exact_pupil` を足した（`with_exact_pupil`）。構造体の式で作っているコードは `..current()` などで補う
- 非順次の追跡を `lensbench_project::nsc` から新しいクレート `lensbench-nsc`（`lensbench_nsc`）へ移した。`use lensbench_project::nsc::…` は
  `use lensbench_nsc::…` に書き換える（中身・結果は同じ）。物の場面（`lensbench_project::scene`）と出来事の列（`lensbench_project::raypath`）は
  元のまま
- serve の場: プロセスで共通の場を使う関数（`lensbench_engine::call`・`call_arrays`・`call_answer`・`request`・`preview_layout`・`preview`・
  `catalog`・`browse`・`optimize_progress`・`optimize_cancel`・`tolerance_*`・`swap_*`）を消した。場の値のメソッド（`Session::call` など）を使い、
  場は `Session::new()` で作るか、入口で `lensbench_engine::global()`（`&'static Arc<Session>` を返すようにした）から取って渡す
- GUI の拡張の図の口（`lensbench_gui::ext::Analysis::figure`・`figure_params`、`ext::fig`・`Figure`・`FigureParams`、SDK の
  `lensbench_sdk::gui::{fig, Figure, FigureParams}`）を消した。拡張の解析の図は解析の `Analysis::figure`（`lensbench_analysis::figure` の
  図の記述）で返す。GUI・レポート・CLI の `--plot` が同じように描く
- `lensbench_core::par::Ctx` に `glass_dirs`・`macro_dirs` を足した（構造体の式で作るコードは `..par::current()` を足す）。
  `glass::with_default_dirs`・`zpl_solve::with_default_dirs`・`lensbench_engine::Scope`・`Session::with_scope`・`Session::enter` を足した

## v0.15.0 の後・v0.16.0 まで

### 結果が変わる所
- fft の `psf`・`mtf`・`encircled`・`line-spread` など（と Huygens の既定の像の間隔）: 像の目盛りを参照球の上の位置で決める
  （前は瞳の縁の光線の向きの差）。大きな焦点ずれの系で値が変わる（`encircled examples/projects/P1_tilted.json` の半径 1 mm の割合
  0.829 → 0.611）。よく結像した系でも目盛りが 0.5〜1 %（球面収差の大きい系で 2〜3 %）変わり、MTF で最大 1.9e-2
  `mtf`・`geo-mtf` などの遮断周波数（`cutoff`）と、そこから決める既定の周波数の並び（`freqs`）も同じ率で変わる。決まった周波数で
  比べるなら `--freqs` を与える
- `encircled`・`line-spread` の `method: huygens`: 自動のグリッドで瞳のグリッドが 256 を超える視野（スポットが回折よりずっと広い）は
  幾何のスポットで数え、`warnings` に 1 行出す。Huygens のまま求めるには `image`・`pixel` を与える
- `encircled`・`line-spread` の既定（fft）も、自動のグリッドで瞳のグリッドが 2048 を超える視野は幾何のスポットで数え、`warnings` に
  1 行出す（v0.15.0 はメモリを多く使って FFT で求めていた。往復の見本 P4_double_pass・P14_tilted_spherical_double_pass など）。
  `psf` などで自動の瞳のグリッドが 4096 を超えるときは誤りにする
- `rms`・`rms-map` の `--polarization` の多色の波面: 波長の取り分を振幅の透過率の平均にした（前は光量の透過率。差は 1e-4 の桁）
- 日本語の表示の `rms-map`・`full-field-aberration`・`transmission`・`transmission-fan` の注意の文（後ろの文も訳す。v0.15.0 だけ英語だった）

### Rust の API
- `lensbench_design` の `OptimizeParams` に `hammer`・`best_asphere`、差し替え探索の設定に `hammer` の欄を足した。構造体の式で作っている
  コードは `None` を足す。MTF の設定に `show_diff_limit`、結果に `diffraction_limit`（`Option`）を足した

### 出力に足した鍵
- `mtf` の `diffraction_limit`（`--show-diff-limit` のとき）、`huygens-mtf` の `part`・`phase_unit`（`--part` を付けたとき）
- `optimize` の結果の `hammer`・`best_asphere`（それぞれの設定を付けたとき）

## v0.14.0 の後・v0.15.0 まで

### 結果が変わる所
- `surface-mtf --part phase` の値を度で出す（v0.14.0 はラジアン）。前と同じ値は `--phase-unit rad`。結果に `phase_unit` が入る。
  0.15.0 で足した `mtf`・`mtf-focus`・`mtf-field` の `--part phase` も同じく既定は度
- `encircled`・`line-spread` の値は変わらないが、自動の瞳の格子が大きいときに `warnings` に 1 行の注意が入る

### 出力に足した鍵
- `surface-mtf` の `method`（`fft`・`huygens`）と、位相のときの `phase_unit`

## v0.13.0 の後・v0.14.0 まで

### Rust の API
- `lensbench_analysis::analysis::Mtf` に、使った瞳の標本の数の欄 `pupil`（`Option<usize>`）を足した。`Mtf { .. }` の式で作っている
  コードは `pupil: None` を足す。JSON・Python の出力は鍵が増えただけ

### 結果が変わる所
- アフォーカル像空間の系の `longitudinal`（縦収差）を視度で出す（前は長さ [mm] のまま）。像面から軸を横切る点までの距離 [m] の
  逆数で、`focal-shift`・`field-curvature` と同じ約束。`unit` は `diopters`。焦点を結ぶ系は変わらない

### 出力に足した鍵
- `mtf`・`huygens-mtf` の視野ごとの `pupil`、`psf` の `sampling` の `pupil`、標本の数が大きいときの `warnings` の 1 行
- `seidel` に横収差・縦収差・波面の係数とペッツバール半径など（前からある鍵の値は同じ）

## v0.12.0 の後・v0.13.0 まで

### Rust の API
- 光束の折り返し `lensbench_project::Beam` の `turn` と、当てた光束の `Project` の `turn` を、`Option<BlockFace>` から
  `Vec<BlockFace>`（折り返す順の並び、空は折り返しなし）に変えた。`Some(x)` は `vec![x]`、`None` は `Vec::new()` にする。
  プロジェクトのファイルは 1 つならオブジェクト・2 つ以上は並びで、前のファイルはそのまま読める。Python の `System.beams` の
  `turn` も 1 つなら dict のまま

### 結果が変わる所
- 非順次の追跡（`nsc`・`pst`）の、大域の座標に置いた（`at`）ビームスプリッターと合流（`join`）で入るビームスプリッターを通る
  斜めの光線: キューブの面の両側の媒質が逆に入っていたのを直した。ガラスに入る角度が n 倍になっていたのが 1/n 倍になり、
  順次の系の光線と合う。面に垂直な光線の向きは変わらない。見本 P20（マッハツェンダー）は迷光の経路の並びと PST の値が変わる
  （2° の PST 0.0122779 → 0.0121587 など）

## v0.11.0 の後・v0.12.0 まで

### Rust の API
- 追跡の結果 `Trace` に光線ごとの重みの欄 `w: Option<Vec<f64>>` を足した（`System::trace_source` の結果だけ Some）。`Trace { … }` を
  自分で組み立てるコードは `w: None` を足す。追跡の値は変わらない
- 別に読む系の選び方 `lensbench_analysis::Variant` にビームスプリッターの経路の欄 `path: Option<String>` を足した。`Variant { … }` を
  自分で組み立てるコードは `..Default::default()` を足す

## v0.10.0 の後・v0.11.0 まで

### 結果の形
- 解析の結果の `warnings` のうち、視野・波長ごとの計算の失敗の注意（`field 3: …` など）を、表示の言語によらず英語の文にした
  （前は日本語の表示で日本語になり、ほかの英語の注意と混ざっていた）。種類の前置き `invalid: ` も外した。CLI の標準エラーには
  前のとおり訳して出す。日本語の文で照合していたら英語の文にする

### GUI の操作
- 通し確認（`lensbench-gui --tour`）は利用者の設定を読み書きしない（前は OS の場所の設定を読み、終わりに書き換えていた）。
  窓の大きさは 1600×1000（`LENSBENCH_TOUR_SIZE` で変えられる。画面より大きければ画面の大きさ）
### 結果が変わる所
- 物体が有限距離で視野を角度で与えた系の、近軸主光線の大きさ: 主光線を最大の視野に合わせる倍率に、物体距離（物体から入射瞳まで）を
  掛けるようにした（前は無限遠の物体と同じ tan だけで、向きも逆だった）。この形の系では、グリッド歪曲・像面湾曲の歪曲（前は 2 万 % ほど）、
  歪曲の演算子 DISG・DIMX・DISA と項 `distortion`、ザイデル係数（`seidel`、SPHA 以外が桁で小さかった）と色収差の係数・LACL、LINV、
  主光線の角度・高さ・法線のソルブの値が変わり、OpticStudio 2026 R1.01 と合う（tests/refs/B3 で歪曲 −0.128305 %、ザイデル係数とも
  1e-6 以内）。無限遠の物体や、物体高・近軸像高の視野の系は変わらない（LINV を除く）。
- LINV（評価関数の近軸のラグランジュ不変量）の像高の視野（近軸像高・実像高）の系: 近軸主光線を最大の視野に合わせる倍率を、ザイデル係数と
  同じく近軸像高から物体側へ直した値にした（前は像高の値をそのまま倍率に掛けていた）。この形の系の LINV の値が変わる。
- 相対照度・実効 F ナンバーの縁の光線: 縁の光線が像点に一度で着かないとき、中心から半径を少しずつ広げて解き続けるようにした（前は
  最初に解けなかった半径をけられの境目としていた）。像面が焦点から大きく外れた系（tests/double_pass/P4 など）で、けられが無いのに
  曲線が所々 0.2〜3 % 落ちることが無くなる（P4 の視野 1 で 0.967897 → 1.00017）。開口や機構部品で本当にけられる系でも、前は解けなかった
  だけの向きをけられとしていた所が変わる: tests/splitter/mich_RT の視野 0.9・0.95・1 で 1.042・0.993・0.972 → 1.078・1.086・1.085、
  examples/projects/P19_tube_cage の 13°・14° で 0.82131・0.586594 → 0.828706・0.588847。新しい値は、一様な物体面（無限遠の物体は
  一様な向き）から光線を総当たりで追って像点の周りの小さな箱に入る光の量で照度を数えた値（mich_RT 1.0788・1.0842・1.0848、
  P19 0.8286・0.5890）と合う。けられの縁が尖っている系（P19）は、縁の点の数（`--rim`）で 2e-4 ほど変わる。縁の光線が一度で着く系
  （照合の A0・A6・W2 など）は変わらない。

## v0.9.0 の後・v0.10.0 まで

### 結果が変わる所
- 機構部品（`mechanics`）の穴の外に出た光線を、光線の追跡でもける（システムの設定 `mech_clip`、既定 true）。機構部品のある
  プロジェクトは、スポット・収差図・MTF・相対照度・フットプリントなどすべての解析の結果が変わる（例 `P19_tube_cage` の 20° は
  全部けられる）。前と同じ結果にするにはシステムに `"mech_clip": false` を書く。機構部品の無い系（.zmx から読んだ系を含む）は変わらない。
- `mech_clip` が true のとき、.zmx の書き出しは機構部品の穴を円形開口のダミー面として書くので、面の数が増える。
- `image-sim --aberrations geometric` の幾何 PSF は、けられた光線を数えない（前は数えていた）。瞳の一部がけられる
  視野の点で、幾何 PSF の像が変わる。けられの無い系は変わらない。

### GUI の操作
- 図・グラフの右ドラッグは移動ではなく右クリックのメニュー（全体・前の表示に戻る・画像のコピーと保存、グラフは軸の範囲・データのコピー）に
  なった。移動は中ドラッグか Space＋左ドラッグ（左ドラッグにほかの役の無いグラフ・スポット図・ガラスマップは左ドラッグでも、3D は Shift＋左ドラッグでも）。
- パネルいっぱいの図（レイアウトのパネルの図 2D・3D、ガラスマップ）は、素のホイールでも拡大縮小する（前はパネルのスクロールで、
  拡大縮小は Ctrl（⌘）＋ホイールだけ）。パネルの中の図・グラフは前のとおり素のホイールでスクロールする。

## v0.8.0 の後・v0.9.0 まで

### 結果が変わる所
- 歪曲の演算子（DISG・DISA）と項 `distortion` の符号を、基準からの実際の変位が予測の変位より長ければ正にした（前は差と予測の
  変位の内積の符号）。DISA の `x`・`y` の成分は絶対値で測る。実際の点が予測と逆の向きにあるとき（アフォーカル像空間の倒立の系や、
  DISA に大きく違う A〜D を与えたとき）に符号が変わる（OpticStudio 2026 R1.01 と同じ）。
  解析の `grid-distortion`・`field-curvature` の歪曲 % も同じ式なので、同じ場合に符号が変わる。
- .zmx の POLS（系の入射偏光）を読むようにした。偏光ありの POLS を持つ .zmx では、`--polarization` の MTF・PSF・Huygens・相対照度の値が
  変わる（前は POLS を読まず、いつも偏光なしで計算していた）。前と同じ値にするにはシステムの `input_pol` を偏光なし
  （`{"unpolarized": true}`）にする。
- .zmx の GSTD（ガラス置換のテンプレート）を読むようにした。テンプレートを使う設定（GSTD の 1 番目が 1）の .zmx では、最適化のガラスの
  置き換えで絞り込みの欄を何も書かないとき、候補がテンプレートで絞られる（前は GSTD を読まず、絞らなかった）。前と同じにするには
  システムの `glass_template` の `enabled` を false にする
- 公差の `j.vd`（`j.nd` も）は、面のガラスの nd・vd のずれ（`dnd`・`dvd`）として与え、モデルガラスの式の差を波長ごとにそのまま足す
  （前は `dn` と `disp` に直していた）。`j.vd` の結果が OpticStudio の TABB と同じになり、±5 では前と公称の評価の 1% ほど変わる。
  Rust の `lensbench_design::montecarlo::GlassShift` は面の番号と種類（`surf`・`abbe`）だけになった
- 超広角の系の相対照度・実効 F ナンバー: エイミングが探りの点で失敗して、届く光線を届かないとして縁を内側に取ることが減った。
  W2（tests/aim_wide）の視野 0.5 より外で相対照度が最大 2.5e-5 大きくなる（視野 0.48 までは差 1e-13 以下）。
- キューブの BS で向きを変えた後の移動が新しい z 軸に沿う移動なら、座標ブレークの厚さで書くようにした（OpticStudio と同じ）。
  BS の偏心した腕を持つ系で、近軸の距離（瞳の位置・照準）とそれを使う値が変わる（前は偏心の分ずれていた）。
- 公差の近軸の焦点の補償（`comp_mode: "paraxial"`）が、像面の前の厚さそのものの公差も打ち消すようにした（OpticStudio の
  Paraxial Focus と同じ）。その行の感度は 0 になる。ほかの公差の値は変わらない。

### ファイルの形式
- コーティングのモデルのバイナリに `LBCM 4`（補間の点の数 `ORDER` と大きな値の変換を持つ）を足した。`ORDER` を持つモデルと
  値の大きなモデルは `LBCM 4` で書かれ、v0.8.0 までの lensbench では読めない。今の `.lbcb`（`LBCM 3`）は v0.9.0 でもそのまま読め、結果も変わらない。

### Rust の API
- `ShapeInstance` に既定つきの `phase`・`jones`、`SurfaceInstance` に既定つきの `jones` を足した（壊れる変更ではない。
  実装しなければ今までどおり）。`trace::PolSurf` に欄 `user_jones` が増えた（欄をすべて書いて作っていると組めなくなる）。
- SDK の `lensbench_sdk::coating` に係数を計算で返す膜の口（`CoatingModel`・`CoatInput`・`CoatCoefs`・`CoatPath`・
  `check_coating_model`）を足した（壊れる変更ではない）。
- `lensbench_core::coating::Coatings` に欄 `user`、`CoatKind` に `User` が増えた。欄をすべて書いて作っている・`CoatKind` を
  漏れなく match していると組めなくなる。`CoatingSet` にも欄 `user` が増えた（`non_exhaustive` なので外からは作り方は変わらない）。

## v0.7.0 の後・v0.8.0 まで

### 結果が変わる所
- GPU のある PC では、Huygens PSF・MTF を既定（`device` が `auto`）で GPU の単精度の和で計算する。CPU の既定の近似と、値が収差のない
  中心の値の 1e-7 の桁で変わる。前と同じ値にするには `device` を `cpu` にする（CLI は `--device cpu`）。`--exact` はいつも CPU。
- 超広角の系で 1 本だけ追う光線のエイミングを、主光線から継続法で解き直すようにした。前は届かない光線として止めていた縁の光線が
  通るので、相対照度（縁の光線を 1 本ずつ解く）の値が変わる（`tests/aim_wide/W2` の視野 0.6 で 0.46 → 0.81）。
- .zmx の読込で、半直径を固定した 0 の面には浮動開口を付けない（OpticStudio 2026 R1.01 と同じ）。前は半直径 0 の浮動開口が付き、
  光線が全部けられていた。
- .zmx の書き出しで、開口の無い半直径 0 の面を自動の半直径で書き、自動の機械半径は今の値で書く（前は固定の 0・値 0）。書いた .zmx を
  0.7.0 以前の版や OpticStudio で開いたときのけられ・機械半径のピックアップが変わる。
- アフォーカル像空間の系の歪曲の評価関数の演算子（DISG・DIMX・DISC など）を、像面の位置でなく像空間の向きの tan と近軸の角倍率で
  比べるようにした。アフォーカルの系でこれらの演算子を使う評価関数の値が変わる。
- 公差の感度からの RSS の見積り（`rss_estimate`）で、公差ごとの変化² を悪い側から lo 側と hi 側の平均にした（OpticStudio の
  Estimated change と同じ）。片側だけ悪くなる公差が多いと見積りが小さくなる。

### CLI
- `--glass-dir`・`LENSBENCH_GLASSCAT` の後に、exe の隣の `catalogs/glass` があればそこのガラスカタログも使う。exe の隣にカタログを
  置いた配置では、`--glass-dir` なしのときに使うカタログが同梱の屈折率だけのものから変わる。

### Rust の API
- SDK に `lensbench_sdk::coating`（膜の一覧・膜のファイル形式の口）を足した（壊れる変更ではない）。
- `lensbench_core::coating::Coatings` に欄 `registered`・`auto_stacks`・`notes` が増えた。欄をすべて書いて作っていると
  組めなくなる（`..Default::default()` を付ける）。`lensbench_engine::load::CoatInterfaces` にも `registered`・`notes` が増えた。
- `lensbench_design::montecarlo::Tol` に欄 `glass`（ガラスの nd・vd のずれ、ふだんは `None`）、`McSpec` に `comp_mode`・`inverse`、
  `McResult` に `inverse` が増えた。欄をすべて書いて作っていると組めなくなる。
- 拡張の表に膜の一覧を足すと、.zmx の膜ファイル（COATING.DAT）の同じ名前の膜より一覧の膜が先になる（注意を返す）。

## v0.6.0 の後・v0.7.0 まで

### 和訳の表の場所
- 誤りの文・注意などの和訳の表を `lensbench-core` から新しいクレート `lensbench-lang` に移した。`lensbench_core::i18n` は
  自分では表を持たない。CLI・GUI・Python は今までどおり訳す。計算のクレート（core・project・analysis など）を直接使う
  プログラムで和訳が要るときは、始めに `lensbench_lang::register()` を呼ぶ（呼ばなければ英語のまま）。

### 結果が変わる所
- プロジェクトの展開で、半直径を固定した玉の面のうち前後で媒質が変わる面（ガラスと空気・別のガラスの境）で、開口の無い面に
  浮動開口が付く（.zmx の読込・OpticStudio 2026 R1.01 と同じ）。縁の外を通る光線がけられるようになり、RMS などの値が変わることがある。
- .zmx の読込で浮動開口を足す面も、前後で媒質が変わる面だけにした。同じガラスどうしの面（貼り合わせの中の同じ材料）と、
  ガラスの中の座標ブレークには付かない（前は付き、座標ブレークの半直径が固定の 0 だと光線が全部けられた）。
- Huygens PSF・FFT PSF・MTF の Use Polarization で、入射の偏光 (Jx, Jy) を光線に垂直な面の正規直交の基底（x の射影を規格化
  したものと、光線の向き × それ。OpticStudio と同じ）で与えるようにした。有限物体の系で偏光ありの瞳の振幅・PSF・MTF の値が
  変わる（前は斜めの光線が射影の cos² の分だけ暗かった）。相対照度の `--polarization` の透過率もわずかに変わる。
- .zmx の機械半径のピックアップ `MEMA 値 2 元の面 0 倍率` を読み書きする（前は黙って自動として読んでいた）。機械半径の
  ほかのソルブ（ZPL マクロなど）は今までどおり自動として読み、読込の注意を出す。
- 公差: 往路を戻るミラーで往復する玉に置き方（偏心・傾き）があると、往きと戻りが別の玉（`lens1`・`lens2`）として別々の
  誤差を引いていた。往きと戻りに同じ誤差を入れるようにしたので、公差の結果と行の名前（`L2 R1` など玉の名前）が変わる。

### Rust の API
- `lensbench_analysis::polgrid::PolGrid` の格子点の値が 6 個から 8 個に増えた（`values()`・`eval()` の返す配列の長さ。
  7・8 番目は物体空間の光線の向きの x・y）。外のクレートで配列の長さを決めて受けていると組めなくなる。

### GUI の操作
- 図（レイアウト・スポット・ガラスマップ）とグラフの素のホイールは、拡大でなくパネルのスクロールになった。拡大縮小は
  Ctrl（⌘）＋ホイールかピンチ。グラフの右ドラッグは囲んで拡大でなく移動（囲んで拡大は Ctrl（⌘）＋左ドラッグ）。
  拡大・全体の道具は図の右上から右下へ移した。
- 元に戻すの段の名前が「操作の種類: 何が・どの値からどの値へ」になった（今までの「Combination settings」「Change element N」
  だけの名前は出ない）。

## v0.5.0 の後・v0.6.0 まで

### 結果の型と設定の型
- 結果の型に `#[non_exhaustive]` を付けた: `analysis::{Mtf, MtfWaves, Spot, Zernike, Wavefront}`・`psf::Psf`・`pop::{Prop, RayBeam}`・
  `sweep::{MtfSweep, Rms, RmsSweep}`・`fiber::Coupling`・`raygrid::JonesGrid`（lensbench-analysis）、`opd::Opd`・`system::Paraxial`・
  `trace::{RayCounts, RayOut, RecEntry}`（core）。フィールドは pub のまま読める。外のクレートでは構造体の式で作れない。
- `raygrid::PupilGrid` のフィールド `g` を非公開にし、`PupilGrid::new(g)`（g ≥ 2）と `g()` にした。
- 変えないもの: 設定の型（`PsfOpts`・`RmsOpts`・`FiberOpts`・`LoadOptions` など）は pub フィールドと `..Default::default()` で作る。
  `raygrid::RayGrid` と `coating::Coatings` も外で組み立てる（プラグインの入力・試験の膜）ので同じ扱い。システムの文書の型
  （`Prescription`・`Surface` など）は serde の形そのもので、直すのは `System::edit` を通す。

### 解析の場所
- `lensbench_core::{analysis, psf, pop, sweep, fiber, raygrid}` を `lensbench_analysis::{…}` に移した。core に残るのは OPD と瞳の標本
  （`lensbench_core::opd`: `opd`・`to_ref`・`Opd`・`pupil_grid`・`pupil_gauss`・`gauss_legendre`）と、瞳の区画の面積（`pupil::cell_frac`）。
- `lensbench_core::prelude` から `analysis`・`Mtf`・`Wavefront`・`psf`・`Psf`・`PsfOpts`・`PsfPlane` を外した。.zmx の読込と解析まで含む
  `lensbench_analysis::prelude` を置いた。
- 視野の掃引のために `System::without_vignetting`（ケラレ係数を 0 にした複製）を足した。

### 解析の口
- `lensbench_analysis::registry::Analysis` の結果の型 `Output` は `Send + Sync + 'static` であること（同じプロセスの呼び手へ結果を型のまま
  渡す `DynAnalysis::run_typed`・`Typed`）。外のクレートの解析の結果の型が `Rc`・`RefCell` などを持っていたら書き換える。
- `lensbench_engine::session::Answer::into_json` は `lensbench_core::Result<Value>` を返す（前は `Value`）。呼び手は `?` などで誤りを受ける。

### .zmx の読込の場所
- `lensbench_core::zmx`（`load`・`load_with`・`LoadOptions`・`parse_text`・`build` など）を `lensbench_formats::zmx` に移した。
  `lensbench_core::prelude` から `zmx`・`LoadOptions` を外し、それを足した `lensbench_formats::prelude` を置いた。

### 最適化の項
- `zernike` の項を 37 項以上で当てはめた係数にした（前は `term` 項までで当てはめていた）。格子の上の最小二乗では当てはめる項の
  数で低い次の係数が動き、Double Gauss 28 の視野 2 で Fringe Z9 が 0.0944 → 0.0917 波（OpticStudio 26.1 の ZERN と 9 桁一致）、
  Standard Z11 が 0.0422 → 0.0410 波（OpticStudio は 11 項で当てはめた 0.0422）。目標を前の値で決めていたら見直す。前と同じ値は
  当てはめる項の数 `fit` に `term` と同じ数を書く。
- Rust の `lensbench_optim::TermKind::Spot` に測る向き `axis: SpotAxis` を足した（`SpotAxis::Both` が前と同じ）。`Quad` に
  `Arms(n)`・`Grid(n)` が増えたので、`Quad` を網羅する `match` は書き足す。
- `TermKind` に計算の項 `Calc { op, args, target }` が増えた（`TermKind` を網羅する `match` は書き足す）。`TermKind::target()` は外から使える。
- `TermKind::Thickness` に `edge: Option<f64>`（縁の厚みの高さ）と `each: Option<Each>`（面ごとの境界）を足した（どちらも `None` が前と同じ）。
- `TermKind::Thickness` に `clear: bool`（`false` が前と同じ）と `axis: EdgeAxis`（縁の厚みを測る向き、`EdgeAxis::PosY` が前と同じ）を足した。構造体の式で作るときは書き足す。
- `TermKind::Paraxial` に `wave: Option<usize>`（efl・pimh の波長、`None` が前と同じ主波長）を足した。
- `CalcOp` に `Max`・`Min`・`Qsum`・`Sin`〜`Atan` が増えた（`CalcOp` を網羅する `match` は書き足す）。
- `TermKind::Surface` に `wave: Option<usize>`、`SurfQ` に `Power`・`Ynip`・`Index` が増えた。
- `ParaxQ` に `Amag`・`Linv`・`Petc`・`Petz` が増えた（`ParaxQ::ALL` は 17 個）。
- `TermKind` に `ParaxRay { field, wave, px, py, surf, q, target }`（近軸光線の量）が増えた。
- `TermKind` に `RayPath { field, wave, px, py, surf, to, q, upper, target }`（面の範囲の光線の量）が増えた。
- `TermKind` に `Surface { surf, q: SurfQ, x, y, target }`（面の量）が増えた（`TermKind` を網羅する `match` は書き足す）。
- `RayQ` に `TraX`・`TraY`・`TraR`・`Opth`・`Gx`〜`Gn`・`R`・`Ang`・`TanX`・`TanY`・`Nl`〜`Nn`・`Aoi`・`Aoe`・`CosI`・`CosE` が増えた（`RayQ` を網羅する `match` は書き足す）。

### ユーザーカタログの項目の型
- `lensbench_project::catalog::UserItem` の中身を、レンズ・機構部品・未完成で分けた `body: ItemBody`（`Optic { blocks, frame }`・`Mech(MechSpec)`・
  `Incomplete { missing }`）にした。前の `blocks`・`frame`・`mech`・`missing` の欄は同じ名前の読む口（`blocks()`・`frame()`・`mech()`・`missing()`）から引く。JSON の形は変わらない。
- `lensbench_catalog::spec` の絞り込みは、行を一度だけ読んだ `CatalogRow` に対して行う（`SpecFilter::matches`・`CatalogQuery::matches` の引数）。

### 過去の形式の読込をやめた
- システムファイルの版 1（core の System の serde をそのまま書いた形）は読まない。誤り「version 1 is no longer read」。lensbench 0.5 で
  開いて保存し直すと版 2 になる。
- core の列挙（`ApertureKind`・`Aiming`・`FieldNorm`・`AfocalUnit`・`VigInterp`）の旧名の別名（`"Epd"`・`"FNum"`・`"Real"`・
  `"Milliradians"`・`"OpticStudio"` など）を消した。今の名前（`"epd"`・`"fnum"`・`"real"`・`"milliradians"`・`"opticstudio"`）だけを読む。
- GUI の `lensbench-gui --convert-combo` を消した（前の版の `gui.combo` 入りの保存の変換）。
- Python の pickle は `glass_dirs` の入ったもの（0.5 以降が書いたもの）だけを読む。

### 条件で定める視野
- core の `FieldCond` の JSON を、システムファイル版 2 の `field.solve` と同じ形（`{"cond": "position", "surface": 5}`・
  `{"cond": "dir_sum", "s1": 2, "s2": 7}`）にした。系ファイルの `FieldSolve` は `FieldCond` そのものになった。
  serve の `system_data`・`set_system_data` の `field_type` の `Solve` の中身もこの形。

## v0.4.0 の後・v0.5.0 まで

### システムファイル
- 面の量の型を 1 つにした。ピックアップの量 `lensbench_core::pickup::PickKind` をやめ、パラメータの種類 `lensbench_core::param::Kind` に
  `Semi`・`Parm(番号)`・`Before(i)`・`After(i)`・`Coating` を足した（これらはピックアップ・マクロのソルブだけの量で、パラメータには使えない。
  `Kind::is_pick`・`is_pick_only`）。名前（`Kind::parse`・`name`）も 1 つで、`pick_kind_parse`・`pick_kind_name` はそれを引く。
  マクロのソルブ `MacroParm` は `parm`・`col`（`MacroCol`）をやめて量 `what`（`Parm(番号)`・`Conic`・`Semi`）を持つ。システムファイル版 2 の
  `macro_parms` は `{"surf": 3, "id": 0, "what": {"Parm": 2}}` の形。
- パラメータ（`lensbench_core::param::Param`）の `surf` をやめ、付く先 `target`（`Target::Surf(面)`・`Target::Unit(玉・群)`・`Target::System`）にした
  （番号の意味が種類で変わらない）。システムファイル版 2 のマルチコンフィグの表の行の `param` は `{"target": {"surf": 3}, "kind": "Thick"}` の形。
  Rust は `Param::new(番号, 種類)`（付く先は種類から）・`Param::unit`・`Param::system` で作り、番号は `surface()`・`unit_index()`・`index()`。
- ソルブの書き方を変えた: システムファイル版 2 の `solves` は `{"surf": 5, "type": "edge", "thickness": 1.5, "radius": 4}` のように
  種類（`type`、snake_case）と種類ごとの値の欄を持つ（前の `height` と `kind` はやめた）。版 1 のファイルは読むときに直す。
  Rust は `lensbench_core::param::ThickSolve` を `lensbench_core::solves::Solve { surf, kind }` に、`SolveKind` の各種類が値を持つ
  （`MarginalHeight { height }`・`Edge { thickness, radius }`・`Position { other, length }` など。`value()`・`with_value()` で条件の値）。
  `solve_kind_parse(名前, value, param, other)`・`solve_kind_info` は value も扱う。ピックアップは `lensbench_core::pickup`
  （`PickKind`・`Pickup`・`pick_kind_parse`・`pick_kind_name`・`surf_parm`）、マルチコンフィグの表は `lensbench_core::configs`
  （`Configs`・`ConfigRow`・`ConfigPick`）、`SOLVE_KINDS` は `lensbench_core::solves` に移した。`sweep::solve` は `linalg::solve_or_zero`。
- システムファイルを版 2 にした。`system` は内部の構造体の serde でなく、利用者が書いた値（処方）だけを決めた形で書く
  （[JSON スキーマ](reference/schema.md) の system）。面は形 `shape`・働き `action`・媒質 `medium` などの行で、曲率は `c`。求めた屈折率
  `n`・`n_base`、自動のクリア半径の値、ガラスの式（カタログ全体）は書かない（玉 2 枚の ACH-45 は 760 KB から 1.8 KB）。ガラスは名前と、使った
  カタログの名前・ファイルの hash（`catalogs`）だけを書き、読むときにカタログを `glass_dirs`・システムファイルのフォルダ・LENSBENCH_GLASSCAT・
  そのプロセスで読んだカタログから探す（中身が保存時と違えば注意を出し、今のカタログの値で追う。見つからなければエラー）。
  書くときにシステムのガラスと値が同じカタログのファイルが見つからなければ、そのカタログの hash は空にして注意を出し（CLI・Python の警告、
  serve の `save`・`save_range` の `notes`）、hash が空のカタログを読むときは値を確かめられないと注意を出す。
  版 1 のファイルは読めるが、書くのはいつも版 2。`field_wave`・`import_notes`・`macro_notes` は書かない。
- システムの hash（`system_hash`・`s.hash`・解析の結果の `system_hash`）は中身が変わったので値が変わる。前の結果に刻んだ hash とは合わない。
- 光線が届かず求め直せない自動のクリア半径は、読み直すと 0 になる（前は保存した値が残った）。
- Python の `System.from_json` に `glass_dirs=` を、pickle にカタログのフォルダを足した（古い pickle も読める）。Rust は
  `sysfile::from_str_with`・`load_with`・`catalog_files`、`lensbench_core::glass::loaded_files`・`load_agf_shared`（公開に）。

### プロジェクトの面の上書き・操作
- zmx ブロック（と、取り込んだ系ファイル・入れ子のプロジェクト）の面のガラスは、その .zmx の GCAT で引いたものを使う
  （前は `glass_catalogs` を先に引いた）。`glass_catalogs` に同じ名前で値の違うガラスがあれば、取り込んだ方を「名前@カタログ」の
  名前で持ち、読込の注意（`import_notes`）を出す。.zmx に書き出すときは元の名前で書く。システムファイル・プロジェクト・
  ユーザーカタログのガラスの名前にも「名前@カタログ」を書け、そのカタログ（`catalogs`・`glass_catalogs` か、ガラスのフォルダ）の
  その名前のガラスを引く（付け替えた名前のまま保存しても読み直せる）。複数のカタログに同じ名前で値の違うガラスがあると、
  前のカタログのものを名前だけで、後のものを「名前@カタログ」で引ける
- 鏡のブロック（Rust の `Block::Mirror`）に `row`（`Option<Box<sysfile_v2::Row>>`、radius・conic で書けない鏡の面の行）を足した。
  欄を全部並べて `Block::Mirror` を作るか分けていたら `row` を足す。鏡の面を行にする `lensbench_project::mirror_row` を足した
- Rust の `expand` の誤りを `ExpandError`（誤り `error` と、ブロックの中で起きたときの位置 `block: Option<BlockAt>`）にした。
  `BlockAt` は木の中の位置 `node`（`NodePath`）と名前 `name`（各段の id、id の無いブロックは「#番号」、例 `G1/#2`）。
  `?` で `lensbench_core::Error` に直せ、そのとき文の前に「block G1/#2: 」が付く。`message()`・`kind()`・`code()` はそのまま使える
- Rust の `lensbench_project::open::Source` の `Zmx`・`SystemFile` を `{ path, text }` にした。読んだときの中身を持ち、
  別の構成・波長の置き換え・構成の数（`configurations()`・`zmx_configs()`）はファイルを読み直さずにそこから作る（serve の
  config_table・config_diff・configs・重ね描き・swap も）。core に `zmx::load_text_with`・`zmx::load_configs_text` を足した
- Rust の `ExpandOpts` に `within`（外側で展開中のファイル・項目、ふつうは空）を足した。欄を全部並べて作っていたら
  `..Default::default()` を足す。プロジェクトのインポートの循環は深さ 8 の上限でなく循環の道で見つけ、
  エラーの文は「a loop of imports: a.json → b.json → a.json」になった（ユーザーカタログの項目の循環も同じ文）
- プロジェクトファイルに形式の印 `"format": "lensbench-project"` と版 `"format_version": 1` を足した。書くときはいつも付け、
  読むときは省略を許すが、印が違うか版が新しいファイルは誤りにする。Rust の `Project` に `format`・`format_version`（`Option`）が増えた。
  この版より前の lensbench は、この版が書いたプロジェクトファイルを「unknown key format, format_version」で読めない
- プロジェクトの直下の `surface_edits`・`surface_ops` をやめ、各ブロック（玉・絞り・ミラー・面の並び・zmx・user・群と zmx のインポートの群）が
  持つようにした。`surface_edits` の項目は `block` を書かず `{"surface": i, "fields": {…}}`、`surface_ops` の当てる面
  （`surface`・`dst`）はそのブロックの面の番号（参照する `src`・`other` は前どおり `{"block": id, "surface": i}` かシステムの面）。
  直下に書いた前のファイルは「unknown key」のエラーになるので、項目をそのブロックへ移す。状態で外したブロックの上書き・操作は
  注意なしで当てない（前は「block … not found」の注意）。surface_ops のエラーの文は `block L2 surface_ops 3: …` のようにブロックを示す。
  Rust は `Project::surface_edits`・`surface_ops` をやめ、`Block::faces()`・`ZmxGroup::faces`（`FaceMods`）、`SurfaceEdit` から `block` を外した。
- 面の並び・自作の玉の面に `row`（システムファイル版 2 の面の行）を書けるようにした。Zernike・Grid Sag・Irregular・Tilted・Binary 2・
  理想レンズ・GRIN の媒質・無視する面なども、プロジェクトのブロックで書ける。GUI は鏡・座標ブレークの無い .zmx を、これで要素に分けて開く。
- プロジェクトに像面の `image`（版 2 の面の行: 曲がった像面・傾き偏心など）を足した。像面を傾けた .zmx も組合せで開ける。
- GUI はシステムファイル（`.lbsys.json`）も .zmx と同じく組合せで開く。保存は元のファイルに上書きせず、プロジェクトファイル（.json）として保存先を選ぶ。
- GUI はマルチコンフィグの .zmx も組合せで開く。.zmx の取り込み 1 つと、構成ごとの状態「Config 1」〜「Config n」（取り込みの構成の番号と、構成で変わる開口・視野・物体距離など）になる。
  要素の設定の「構成」は、状態を選んでいればその状態の構成の番号。
- serve の `save_project`・`write_back` は、`set`・`set_param` の厚さ・半径・コーニック以外の面のパラメータ（非球面係数・Zernike・偏心など）も、変わった面のデータの項目としてブロックの面の上書きに書き戻す（前は書き戻さずに注意）。GUI は最適化などの値を組合せに当てるとき、これで厚さ・半径・コーニック以外も要素に入れる。
- `zmx_project`（GUI が .zmx を組合せとして開く）は、条件で定める視野の .zmx も書く。
- GUI の組合せでは、マルチコンフィグのパネルに状態の表（行 = 状態で変えた値、列 = 基本と状態）を出す。
- GUI はファイルを必ず組合せで開く。読めるが組合せで同じシステムを書けないファイルは開かずに理由を出す（前は「開いたシステム」として開いた）。読めないファイル（ガラスが無いなど）の案内は前と同じ。状態で変える欄の無い系の値（温度・気圧など）は組合せがそのまま持って書き戻す。モデルガラスにした写し・ツアーの例も組合せで開く。開いたシステムだけの画面（システムの設定の欄・「このシステムを組合せにする」・開いたシステムの図やレンズデータへのカタログの差し込み）を消した。開いたシステムのマルチコンフィグの表（Multi-Config のパネルは状態の表だけになる）と玉・群・機構部品の欄も消した。Ctrl+A・Ctrl+Shift+A は組合せの次・前の状態にする。ツアーの「玉・群」の段も無くした。レンズデータの開いたシステムだけの操作（玉・群を作る・外す、面を挿入して貼り付け、ファイルごとのブロックのロック）と、差し替え探索のプロジェクトのブロックを使う形も消した。レンズデータの行の右クリックの「前・後に面を挿入」「上書きで貼り付け」「この面を消す」は組合せでも出す。物体面のコメント・物体面を元にするピックアップ・マクロのソルブの注意のある .zmx も組合せで開く（zmx ブロックの展開がこれらを持ち越す）。zmx ブロックの展開は ZPL マクロとマクロのソルブ（パラメータ・円錐係数・半直径）も持ち越す（前は Macros のフォルダが見つかる .zmx が「no macro」で開けなかった）。プロジェクトに瞳の振幅の分布 `apodization` と OPD の基準 `ropd` を足し、.zmx のこれらの値も組合せに残る。無限遠系の単位の大文字・小文字（.zmx の MR など）でも開く。プロジェクトに物体面の形・開口 `object` を足し、物体面を傾けた・物体面に開口のある .zmx も組合せで開く。像面の半直径のピックアップ、無限の厚み（物体面）を写す厚さのピックアップ（1e10 として写す。.zmx に書かれた値と同じ）のある .zmx も開く（像面の厚さは組合せに書かない）。半直径の行の無い像面の浮動開口も半径を持ち越す。.zmx を組合せにするときは .zmx のガラスカタログの指定（GCAT）で引いたガラスと同じになる `glass_catalogs` を書く（前は既定の SCHOTT が先で、同じ名前のガラスが別のカタログにもあると屈折率が変わった。そういう .zmx を組合せにした結果は変わる）。プロジェクトはガラスのカタログを zmx ブロックの .zmx のフォルダでも探す（.zmx を読むときと同じ）。物体空間・像空間が空気でない .zmx（液浸・像側のガラス・ガラスの中へ折り返すミラーなど）も開く（物体空間の媒質はプロジェクトの `object` の `medium` に書く。面 1 から取り込んだ .zmx の物体空間の媒質がこれと違えば、展開の注意 `NoteKind::Medium` を出してプロジェクトの媒質を使う）。マクロが大域座標を読む .zmx は基準の面を決めてから解き直す。マルチコンフィグのどれかの構成が読めないファイルは、開けない理由にどの構成かを出す。GRIN の面の材料名（Gradium の分布の名前など）がガラスのカタログに無い .zmx も開く。
- GUI は間に空気の無い要素（絞りの直後の玉など）のあるプロジェクトも、空気 0 として組合せで開く（examples・tests のブロックのプロジェクトは全部が組合せで開く）。
- プロジェクトの zmx ブロックで取り込んだ .zmx の膜ファイル（COFN）を、展開したシステムの膜ファイルにする（前は膜ファイルが外れ、面の膜を既定の表で引いた）。
  膜ファイルの違う .zmx を 2 つ以上取り込むと、最初のものを使い注意を出す。

### 名前・設定の書き方
- ズーム軌跡（CLI `zoom`・serve `zoom`・Python `zoom`）の目標の満たし方の既定を拡大ラグランジュ法 `lagrange` にした（前は `penalty`）。
  目標が始めの値から遠いと像の評価関数が前より小さくなり、値が変わる。前の結果を出し直すには `--method penalty`（serve・Python は `method`）。
- 解析のサブコマンドに `--params-file`（設定を JSON のファイルで渡す。コマンド行で明示した旗が優先、[CLI](cli.md)）。
- 開口の種類・視野の正規化・エイミング・無限焦点の単位・ケラレの補間を、core・プロジェクト・システムファイルで同じ列挙にした。
  serve の `system_data`・`set_system_data` の `data`（GUI のシステムの設定もこれを使う）と Rust の core の列挙の serde の名前はシステムファイル版 2 と同じ小文字（`"epd"`・`"fnum"`・`"na"`・
  `"float"`・`"pwfn"`・`"cone"`、`"off"`・`"paraxial"`・`"real"`、`"radial"`・`"rect"`、`"degrees"` など、`"opticstudio"`・
  `"continuous"`）。前の名前（`"FNum"`・`"Real"`・`"Rect"` など）も読む。Rust の `lensbench_project::model::ApertureType`・
  `FieldNormSpec`・`AimingSpec` は消し、`lensbench_core::system` の `ApertureKind`・`FieldNorm`・`Aiming` を使う。
- 物体空間 NA の量の名前を `obna` から OpticStudio の演算子名 `obsn` にした: 評価関数の `{"type":"paraxial","q":"obsn"}`、Python の
  `paraxial()` の鍵、`report::SystemData::obsn`、GUI の最適化パネルの選択肢。旧名 `obna` は受けない（エラーになる）。.zmx のシステムの行 `OBNA`（絞りの種類）はそのまま。
- lensbench 自身の古い保存の読み分けを消した: 自動のクリア半径を入れる前の lensbench が書いた .zmx
  （`VERS 260327 42 20120530 20120530` で MEMA の行が無い）のクリア半径を固定として読む分岐と、面の行の `IGNR 1`。そういうファイルは
  OpticStudio と同じく `DIAM 値 0` を自動として読むので、固定にしたい面は `DIAM 値 1` に直す（同梱の例のレンズと BS のマルチコンフィグの試験のシステムは直した。OpticStudio と照合した試験のシステムは OpticStudio と同じ自動で読む）。
  GUI の組合せの視野・波長の数だけの並び（今は `{"y": …}`・`{"um": …}`）、初めてのポータブルで OS の場所の設定を写す処理
  （ポータブルは空の設定と exe の隣の `catalogs/` から始める）、取った品の STEP のキャッシュの gzip でない `.step` も読まない。
- 過去互換の受け口を消した: 評価関数・公差・差し替え探索の `wfe`（`wavefront` に）と MTF の向き `t`・`s`
  （`tan`・`sag` に）の別名、serve の `analyze` が数の文字列（`"2"`）・カンマ区切りの文字列（`"10,20"`）・1 つの数の並び・JSON の
  文字列を読み替えること（値は JSON の型で渡す）、旧名（`glass_dir`・`lens_catalog`・`path`・`ref`・`steps`）を新しい名前で示すエラー
  （serve の `load`・`glasses`・`lenses`・`catalog_search` は知らない鍵をエラーにする。解析は知らない設定のエラー）、環境変数
  `LENSBENCH_FLOATING_CLIP` の注意、GUI の公差パネルの設定の `ref`・CAD 置き場の設定に書いた Client Secret の読み込み。
- メーカー名の比べ方を 1 つにした: 大文字小文字・空白・記号を無視する。差し替え探索の `filter.vendor` は前の
  「一致」から、検索と同じ「カタログのメーカー名に含まれれば合う」に。公差の `catalog_tols` は複数のメーカー名が合えばいちばん
  長い名前を使う（前は書いた順の最初）。ユーザーカタログの品の欄の意味のない組み合わせ（`blocks` と `mech` の両方、面の無い
  `frame`、枠の無い `frame_reversed`、面か `mech` のある品の `missing`）は読むときにエラー。
- 名前を CLI・serve・Python でそろえた（旧名は受けない）:
  Python の `System.geometric_mtf`・`through_focus_mtf`・`field_mtf` は登録簿の名前どおり `geo_mtf`・`mtf_focus`・`mtf_field`。
  `trace`・`trace_rays` の結果の波長の番号の鍵 `wavelengths` は `waves`（引数と同じ）。
  番号の並びを取る `rays`・`mech-check`・`layout` の視野・波長は `--fields`・`--waves`（serve・`analyze` の設定は `fields`・`waves`。
  1 つの番号を取る解析は前どおり `--field`・`--wave`）。`ghost` の書き出し先のフォルダ `--out-dir`（`out_dir`）は `--out`・`-o`（`out`）。
- FFT PSF の既定の面を像面の上にした: 格子の座標は像面の局所座標の x・y（`axes` は x̂・ŷ）で、回折 MTF と同じ
  周波数の面（PSF をフーリエ変換すると回折 MTF になる。x・y の両方に角度のある視野では、回折 MTF の子午・球欠は前と同じく
  瞳の py・px の向きのずれなので、像面の上では少し傾いた向きの周波数に当たる）。x・y の両方に角度のある視野では瞳の格子を
  写して像面の上の位相の傾き J = ∂(L, M)/∂(px, py) の 2×2 全部を入れる（Huygens PSF と同じ形になる）。斜めの視野では子午の既定の間隔が 1/cos だけ広がる
  （E1 の視野 3・主波長で Δy 5.588e-4 → 6.324e-4 mm）。前の主光線に垂直な面は `PsfOpts::plane = PsfPlane::ChiefPerp`
  （CLI・serve の `psf` の `--plane chief`、Python の `psf(plane="chief")`、プラグインの `plane = "chief"`）で、OpticStudio の
  FFT PSF との照合用。`PsfOpts`・`Psf` に `plane` を足した（構造体の式で作るなら `..Default::default()` を）。
  Huygens PSF の既定の間隔も像面の上の値（前は主光線に垂直な面の傾きから決めていた）。
- 瞳の格子を `lensbench_core::pupil::PupilGrid` に、格子の光線と OPD を `PupilFunction` にまとめた:
  `lensbench_analysis::interference::opd_grid` は格子の座標の並びでなく `PupilGrid` を受ける（前の `pupil_grid(n)` の並びは
  `PupilGrid::Interferogram(n)`）。`analysis::pupil_grid`・`wavefront_grid`・`pupil_gauss`・`interference::pupil_grid`・
  `mech::pupil_grid` は残し、`PupilGrid` の値を返す。値は同じ。
  `PupilFunction::trace`・`trace_amp` は `Arc<PupilFunction>` を返す。結果は系にしまい、同じ系・視野・波長・格子なら追い直さない
  （系を直すと捨てる。膜・偏光の振幅つきはしまわない）。
- GUI の組合せの保存は、ブロックが元になった（文書モデル）。`gui.combo`（組合せの編集状態の写し）は書かず、読まない。前の版で
  保存したファイルはブロックから組合せに戻るので、システムはそのまま開けるが、ロック・今の状態・カタログのミラーや平板の品名は外れる。前の版で保存したファイルは `lensbench-gui --convert-combo ファイル…` で一度だけ今の形に直す（元は `.bak` に残す。この変換は次の版で消す）。
- 最適化（`optimize`）とズーム軌跡（`zoom`）の設定を CLI・serve・Python・GUI で 1 つの型にした。serve の `optimize`・`zoom` の
  params は知らないキーがエラー（前は無視）、`merit`・`reference`・`jac`・`method` は決まった綴りだけ（大文字・小文字は問わない。
  エラーの文に鍵の名前が付く）。serve の `optimize` の変数に CLI と同じ範囲の書き方 `"7.t=0.5:3"` を、`zoom` の `efl`・`pmag` に CLI と同じ
  `"50,-,80"` の文字列を足した。`optimize --json` の `merit` は打った綴りでなく正式の名前。
  `zoom` で `efl` と `pmag`（CLI は `--efl` と `--pmag`）を両方与えるとエラー（前は `efl` を使った）。
- Python に、登録簿の解析を名前で回す `System.analyze(name, **settings)`、解析の一覧 `lensbench.analyses()`、既定の設定
  `lensbench.defaults(name)` を足した（CLI のサブコマンド・serve の `analyze` と同じ設定・結果）。
- Rust の 2 次元の結果を `lensbench_core::grid::Grid2` に: `MtfSweep` の `tan`・`sag`（x = 横軸の点、y = 周波数。
  `tan[k][i]` はそのまま。`x`・`freqs` は同名のメソッド）、`DetectorFringe` の画素の値（`n`・`x0`・`y0` は消し、座標は格子の
  `x()`・`y()`、`n()` はメソッド）、`PolGrid` の格子点の値（`nx`・`ny` はメソッド、値は `values()`）。POP の `Beam` は伝搬の作業用の
  形のまま（`u`・`x0`・`dx`）で、座標つきの格子は `Beam::grid()`・`irradiance_grid()`。プラグインの配列は `plugin::Array::grid` で作る。
  Python・CLI・serve の出力は同じ。
- PSF・Huygens PSF・Huygens MTF の像の格子の間隔 `delta` を `pixel` に改名した（干渉縞の位相差 `delta` と同じ名前で別の意味だった）:
  CLI の `--delta` は `--pixel`、Python の `psf()`・`huygens_psf()`・`huygens_mtf()` の引数・結果の鍵、プラグインの設定・出力、Rust の
  `PsfOpts::pixel`・`Psf::pixel`、保存した設定（GUI・serve の JSON）の鍵。旧名 `delta` は残さない（エラー）。
- 差し替え探索の `vars`・`state_vars` にオブジェクトの形 `{"name": "d1.t", "min": 0.5, "max": 40}` を足した（文字の形も前どおり）。
  Rust の `SwapSpec::vars` は `Vec<VarSpec>`（`"d1.t".into()` で作れる）。
- 波長の番号のエラーはどの口でも「no wavelength 9 (1 to 3)」（`lensbench_core::waves::index`）。
- Rust のモジュールの置き場所を変えた: `lensbench_core::zmx_write` は新しいクレートの `lensbench_formats::zmx_write`、
  `lensbench_core::{ghost, interference, polgrid}` は `lensbench_analysis::{ghost, interference, polgrid}`。中身・Python・CLI は同じ。
- カタログ・STEP のクレートを分けた: `lensbench_project::catalog_fill` は `lensbench_catalog::fill`、
  `catalog_spec` の検索・絞り込み（`CatalogQuery`・`SpecFilter`・`spec_of`・`apply_overlays` など）は `lensbench_catalog::spec`
  （型の `ItemKind`・`Overlay`・`SPEC_NAMES`・`spec_unit` は project に残し、spec からも見える）。STEP の読み取りは新しいクレート
  `lensbench_step`（`StepFile`）の 1 本で、寸法の測定（`read_step`・`StepSize`）は `lensbench_catalog::step`。`cad_cache_*` は
  `lensbench_cad` に。機構部品の STEP は大域の差し込み（`install_detail_loader`）をやめ、`Env::step_files`・`open_with` と
  `Options3D`・`OptionsStep` の `mech_detail: Option<Details>`（`lensbench_cad::detail::details()` で作る）で渡す。CLI・Python・GUI は同じ。
- レイアウトの描き方（光線の選び方・書き出しの形）の既定値と範囲を CLI の `layout` と serve の `layout`・`layout_export` で
  1 つにした（`lensbench_engine::layout`）。CLI の `layout --plane xz` で `--fan` を省くと x の扇（前は y の扇。serve と同じ）、
  `--rays` は 1〜200、`--width`・`--segments`・`--rings` は serve と同じ範囲に収める。`--tube` は正の数だけ（0・負の値は使い方のエラー、
  終了コード 2。前は黙って受けた）。`--fan`・`--plane`・`--color` の不正な値は引数の解釈でエラー（終了コード 1 → 2、選択肢を出す）。
  serve の `field`・`wave` に `"all"` を足した。
- 最適化・ズームの結果を型にした: `lensbench_engine::session::views::{OptimizeView, ZoomView}`。serve・CLI はこの型を JSON に、
  GUI は同じ型で読む（鍵が足りなければエラー）。Rust の `lensbench_engine::zoom::zoom_systems` は `Value` でなく `ZoomView` を返す。
- 拡張の登録を拡張の表 1 つに: 検出器の種類（`lensbench_project::detectors`）・拡張の解析（`lensbench_engine::register`）・
  GUI の見せ方（`lensbench_gui::ext`）・Python の模擬の組（`register_native_task`）・Web 版の同梱ファイル（`set_extra`）・膜のモデルを
  取る口（`coating::set_remote_loader`）は、それぞれのプロセス大域の表をやめ、`lensbench_core::ext::Ext` の型ごとの欄
  （`Ext::slot`・`slot_mut`）に載せた。登録の関数は前どおりプロセスの既定に足し、`ext::with` で渡した表はその計算だけに効く。
  `Extensions::core_ext()` は `Extensions::ext()`（名前が組み込みと重なればエラー）に、表に足すのは `add_to`。
- 単色の干渉縞の解析 `fringe` を `interference` に改名した（CLI のサブコマンド・serve の `analyze` の `cmd`・GUI の解析パネル・
  `lensbench_client` の `interference()`）。Python の `fringe_detector` は `interference_detector`、Rust の `lensbench_core::fringe` は
  `lensbench_core::interference`。旧名は残さない（GUI の設定に残った `fringe` のパネルは開き直す）。Zernike の並び `kind = "fringe"` は変えない。
- 引数の名前を CLI・serve・Python で 1 つにそろえ、旧名は消した（旧名はエラー。serve は「X は Y に名前を変えた」と出す）。
  対応表は [Python API の約束](python.md) の「引数の名前」。Python API は 2.0。
- プロジェクトの知らないキーはエラー（GUI だけの設定は `gui` 欄）。`environment` 欄（既定 20°C・1 気圧）。
- 差し替え探索の設定の `merit`・`reference`・`jac` は決まった綴りだけ（大文字小文字を区別する）。
- serve の `analyze` は CLI と同じ `--flag=値` の並びで受ける。
- `tolerance --save-worst` は `--out` に（最も悪い試行のシステムの書き出し先。システムを書き出す旗はどれも `--out`）。`--out` はどのコマンドでも `-o` でも渡せる。
- 評価関数の項（`optimize --term`・`terms` 欄）は種類ごとの型で読む（スキーマ `terms.schema.json`）。`dir`・`reference`・`kind`・
  centroid の `q` は決まった綴りだけ（小文字。`type` は前どおり大文字も可）。型の合わない値・知らないキーのエラーの文は serde のもの
  （例「ray の項: unknown field `taget`, expected one of …」）。
- serve の `edit` の操作とプロジェクトの `surface_ops` は操作ごとの型で読む（スキーマ `edit-ops.schema.json`、`surface_ops` は
  `project.schema.json` の中）。知らないキー（以前は黙って捨てた）・型の合わない値（以前は `scale`・`value` などは既定値にした）はエラー。
  `edit` の読みのエラーは invalid params（-32602、以前は -32000）で、どの操作も当てない。`surface_ops` は `set_stop`・`add_solve`・
  `add_pickup` だけで、ほかの操作は展開のときでなく読むときにエラー。書き直したプロジェクトの `surface_ops` の数は実数で書く（`-1` → `-1.0`）。
- プラグインの約束: 設定の説明は `Plugin::params()` だけ（`Spec::config` を消した）。同梱の解析も型・既定・単位つきの
  項目を持つ。Python の `plugin_spec(name)["config"]` は (名前, 説明) の組でなく項目の dict（name・type・default・unit・doc・choices・len）
  の並び、serve の `plugins` の各プラグインから `config` を消した（`params` だけ）。設定の値に真偽（true・false）を足し、真偽の項目は
  true・false か 0・1 を受ける（Python は True・False がそのまま渡る。前は bool をエラーにした）。省略できる数・整数の項目に NaN を書くと
  「省略」でなくエラー。出力の説明も名前・型（float64・complex128・bool）・形・単位つき（`Spec::outputs` は `OutputSpec` の並び）で、
  Python の `plugin_spec(name)["outputs"]` と serve の `plugins` の `outputs` は dict の並び。
- 公差の設定（`tolerance --spec`）も型で読む（スキーマ `tolerance.schema.json`）。`wedge_face` は小文字の `back`・`front` だけ、
  `relative`・`catalog`・`samples` などの真偽に真偽でない値はエラー（前は無視）。エラーの文は欄の道つきの serde のもの
  （例「tolerance.lenses.L1: unknown field `tlit`, …」）。先頭の `$schema` は受ける。
  `groups` の値は `GroupTol`、`dist` は `Dist` の型で直に読む: `groups` の欄の `null`（以前は 0 扱い）と、
  分布の名前のエラーは読むときのエラー（文は `tolerance.tols[0].dist: distribution …` のように欄の道つき）。

- エラーの符号: core のエラーに機械で見分ける符号（`Error::code`、`lensbench_core::error::code`）を足した。serve のエラーは `data.code`、
  Python の例外は `code`。プロジェクトを読む所（`lensbench_project` の関数）は `Result<_, String>` から core の `Error` に変わり、
  種類（読込・不正）と符号が CLI の終了コード・serve・Python まで残る。表示の文は種類の前置き（`invalid:` など）が付くことがある。
  検出器の種類の `check` は `lensbench_core::Result<()>` を返す。`par::try_map`（エラーが出たら残りを始めない）を足した。
  ズーム軌跡も進み具合（`Event::Count`）を知らせ、CLI の `zoom` は標準エラーに「k / n」を出す。

### 終了コード
- CLI の終了コードをエラーの種類で分けた: 1 失敗（システム・値の不正・計算・照合の不合格・一部の失敗）、2 使い方（引数・設定ファイル）、
  3 ファイルが無い・読めない・書けない、4 未対応の機能、130 中断（以前は引数のエラー 2 のほかは全部 1）。表は [使い方（CLI）](cli.md)・
  `lensbench --help` の末尾。エラーの文の次の行に `案内:` を出すことがある。
- エラーの文の言語: 英語が元で、日本語の表示（`LENSBENCH_LANG=ja`、無ければ OS の言語が日本語のとき）では訳す。種類の前置きは
  英語の表示で `invalid:`・`read:`・`not supported:`・`cancelled`（日本語の表示は前どおり `不正:` など）、案内の行は `hint:`（日本語は `案内:`）。
  引数のエラーは英語の表示で clap の文のまま、日本語の表示では訳す（`lensbench: 知らない引数 --ring（--rings のこと？）`）。
  個々のエラーの文は順に英語へ移す（それまでは日本語だけの文が残る）。
- 最適化の OPD・波面の項は、OPD の基準（ROPD）が射出瞳・無限遠のどちらでもないとき、解析の OPD と同じく「未対応」（終了コード 4、
  前は 1 の不正）にした。

### 結果の形
- `rays --save` の csv・npz は、表を全部メモリに作らずに視野・波長の組ごとに書く（中身は前と同じ）。Rust に
  `table::rays_each`・`table::save_rays`、解析の定義に `Analysis::run_to_file`（書き出すときに run・save の代わりに呼ぶ）。
- STEP の書き出しで、非球面の面を周 9 点 × 断面の有理 B スプライン曲面から、断面の B スプライン曲線を回した
  `SURFACE_OF_REVOLUTION` にした（回転が厳密、断面の区間は許容差 1e-6 mm から決める）。Rust の `OptionsStep` に `profile_tol`。
- 回折 MTF（`mtf`・`geo-mtf`・`huygens-mtf`）の `cutoff` は `[x, y]` から `{"tangential", "sagittal"}` に（JSON・Python）。
  プラグインの出力 `cutoff` は (2,) のまま、並びを [子午, 球欠] にした。
- 遮断周波数は計算した波長の値（以前は単色でも主波長）。多色は主波長のまま。単色の MTF で周波数を省いたときの範囲も
  その波長の遮断周波数の 0〜0.95 になる。

- Huygens MTF（`huygens-mtf`）は、像の格子の間隔 Δ のナイキスト 1/(2Δ) を超える周波数を `null`（NaN）にする（以前は折り返した値）。
  多色の MTF（`mtf-focus`・`mtf-field`・Python の `through_focus_mtf`・`field_mtf` も）で重みのある波長が無いときは、全部 NaN でなくエラー。
- スポット・PSF・RMS の結果の `unit` は `"lens"` から `"mm"` に（意味は同じ。アフォーカル像空間は角度の単位のまま）。
- serve の `load`・`reload`・`system`（と元に戻すで開く前へ戻した `loaded`）に `notes`（読んだときの注意）を足した。
  プロジェクトの展開の注意は解析の `notes` にも入る。Rust の `lensbench_engine::load::load_file` は注意を標準エラーに書かなくなった
  （注意が要るなら `load_file_notes`）。`overlay_systems` はシステムと注意の組を返す。
- serve: 読むだけの要求は並行に、`optimize`・`tolerance`・`swap`・`zoom` は始めたときのシステムで回る。`optimize` の `apply` は
  回している間にシステムが変わっていれば当てない（`applied: false` と `notes`）。
- 公差（`tolerance`・Python の `tolerance`）の結果の `label`（`tolerances`・`sensitivity`・`correlation`）は英語の名前に
  （例: `L1 偏心x` → `L1 decenter x`、`L1 厚さ1` → `L1 thickness 1`、`G1 群の偏心x` → `G1 group decenter x`、`焦点距離` → `focal length`、
  `後の間隔` → `space after`）。名前で項目を探すスクリプトは書き換えが要る。CLI の文字の出力と GUI は表示の言語で出す。
- 最適化の止まった理由（`stop`）: 減衰を強めて一歩が小さくなったときは `small_step` でなく `no_progress`（進めない）に。
  `small_step` は減衰を強めずに求めた一歩が小さいときだけ。変数・評価関数の値は変わらない。
- ズーム軌跡（`zoom`・serve の `zoom`・Python の `zoom`）は、1 点が解けなくても全体をエラーにせず、その点を `stop: "failed"`
  （理由は `error`、変数は解き始めの値、近軸量・評価関数は `null`）として残して続け、`warnings` に出す。中断は前どおりエラー。
- モンテカルロ公差の乱数・抽選を一括実行（`lensbench_runs`）のものと共通にした。同じ種でも試行のずれと統計は前の版と
  違う（統計としては同じ分布。切った正規分布は棄却法から逆関数法に）。感度・公称の値は変わらない。
- 位相の約束を exp(i(ωt − kz))（光路長 L の位相は exp(−ikL)）にそろえた（`lensbench_core::phase`）。POP・
  Huygens PSF・像面上の干渉縞・光線の格子（`raygrid`）を変えた。POP（`pop`）を保存した場（JSON の `grid.phase`、表の位相の列）の位相は符号が逆になる
  （照度は変わらない。前の版の値は −1 倍で移る）。Rust の `pop::Beam` の `u` は前の版の複素共役で、全体の場は
  `u·exp(−ik·パイロット)`（`Beam::from_fn` に渡す残りの場もこの約束で）。プラグインに渡る POP の場（`u`・`input_u`）も前の版の共役。Huygens PSF・干渉縞の強度は変わらない。
  光線の格子（`raygrid::trace_path`・`trace_jones`）の場 `ex`・`ey` と Jones 行列は前の版の複素共役で、入射の偏光
  `InputPol::CircularPlus` の Jones は `(1, −i)/√2`（前は `(1, i)/√2`。同じ向きの円偏光で、`jones()` の値だけが変わる）。
  `lensbench_core::phase::pol_to_scalar` はなくした（約束が 1 つなので要らない）。

### 光学系
- 膜のミラーのモデルが notimpl を返す範囲を広げた: 補間した分岐点（膜の外の媒質で全反射に変わる点）のそばと、分岐点が波長で測った β の
  上端を横切るところ・上端のすぐそばにあるところ（[膜](coatings.md)）。前はそこで OpticStudio と 1e-2〜3e-2 違う値を返した。
- 開口の判定の余裕（縁の上に狙った光線をけらないための幅）を、1e-9 mm の固定から開口の大きさの 1e-9 倍に変えた（`tol::aperture_edge`。外径は外径の、輪帯・遮蔽の内径は内径の比）。光線の狙い（エイミング）の収束の許容・届いたとみなす残差も、1 mm の下限をやめて絞りの半径に対する比にした（`tol::aim_scale`。下限は物体面から絞りまでの長さの 1/100 で、座標の丸めに合わせる）。縁から 1e-9 mm ほどの光線の通る・けられるが変わることがある。楕円の開口は正規化した半径²に 2e-9（前は 1e-9）
- 玉の反転（ブロックの `reversed`、GUI の反転）が、Zernike Standard・Fringe・Grid Sag・Tilted・Irregular・Cylinder Fresnel の面のある玉にも
  できるようになった（形を y 軸のまわりに 180° 回す。Grid Sag は格子を映すので、書き出す .zmx の FIMP は空）。理想レンズ・ユーザー定義の面・
  GRIN の媒質のある玉は今まで通り反転しない。
- ミラーで往復する玉の復路で、面の開口の x の偏心と、x について対称でない面の形が左右に映っていたのを直した（復路は同じ玉を鏡の後の
  座標で書くので映さない）。開口を x に偏心した玉を往復させた系は、結果が変わる。
- ミラーの後に置いた玉・面の並びの Zernike の項・Grid Sag の格子・Cylinder Fresnel の屈折の面が、ほかの形と一緒に裏返るようになった
  （前は裏返らず、ミラーの後のこれらの面の形が逆だった）。これらの面をミラーの後に置いた系は、結果が変わる。
- .zmx の ZPL マクロのソルブ: 途中でエラーになって止まったマクロは、値は前と同じく OpticStudio に合わせる（それまでの
  SOLVERETURN の値か 0、または変えない）が、読込の注意（`System.macro_warnings`、CLI の `warning:`）に止まったこととエラーを出す。
  読込で解き直せないときは、前はすべてのマクロのソルブを外したが、解き直せなくするソルブだけを外し、ほかは残す。
  既定はこのまま（OpticStudio と同じ値＋注意）で、CLI の `--strict-macros`・serve の `load` の `strict_macros: true` で、解けない
  マクロのソルブ（止まった・外した）があればエラーで止める（Rust は `lensbench_engine::SysSpec::strict_macros`）。
- ガラスのフォルダのどこにも無いカタログ SCHOTT・OHARA は、同梱のカタログ（分散式のみ、GUI と同じもの）から取る。
  CLI・serve・Python でも、前は「glass catalog not found」で止まったシステムがフォルダの指定なしで開く。同梱から取ったガラスは
  読込の注意（CLI は標準誤差の `warning:`、`System.import_notes`）に出る。同じ名前の AGF がフォルダにあればそちらが先なので、
  フォルダを渡している使い方の結果は変わらない。同梱のカタログは内部透過率・熱膨張を持たない。
  プロジェクトの「カタログが無い」・「レンズカタログに無い」のエラーに、`--glass-dir`・`--lens-catalog`（serve・Python の名前も）の案内を付けた。
- 共軸の面の間（前の面の後と次の面の前に傾き・座標ブレークがない区間）の座標の変換は、大域の座標の差でなく面の厚さそのものを
  使う。追跡の結果は丸めの分だけ変わる（公開のテスト系 38 本のうち 29 本。光線の座標 1e-12 前後、RMS・波面は相対 5e-10 まで、
  傾きのある C1 で 3e-9 まで、MTF は値が小さい周波数で相対 1e-5 まで）。自動のクリア半径・実光線のソルブの値も丸めの分変わるので `system_hash` も変わる。
- 回折 MTF で、瞳が開口・遮蔽で切れているか（縁に合わせた線ごとの求積にするか）を、求積点がけられた点に当たったかでなく、けられの面積
  （縁を二分法で詰めて測る。単位円の 1e-4 を超えるとき）で決める。外挿しない Zernike 面の縁で光線が落ちる細い帯のような、面積の小さい
  けられでは線ごとの求積に切り替えない（前は点数や点の置き方で切り替わり、値が跳んだ）。けられのありうる系では周波数 0 がちょうど 1 になる
  （前は 1 から 1e-4 ほどずれることがあった）。公開のテスト系では Z3 だけ値が変わる（1e-3 ほど）。
- 2 軸の折り曲げミラー・ビームスプリッターの後の座標の軸の向きが変わる。
- 瞳のアポダイゼーションをシステムの設定にした: .zmx のシステムの行 `GFAC 係数 種類`（種類 1 ガウス・2 Cosine Cubed）を
  `System::apodization`（システムファイルの `apodization`、`set_system_data` でも変えられる）に読み、FFT PSF・Huygens PSF・回折 MTF の
  瞳の振幅に常に入れる。前は一様でない GFAC は読めないエラーだった。一様のシステムの結果はビット単位で同じ。.zmx に書き出すと
  一様でなければ `GFAC` の行を書く。一様でない GFAC を読むと、振幅が回折の解析にだけ入る（スポット・RMS 波面・Zernike・幾何 MTF には入らない）ことを読込の注意に出す。膜の透過率・偏光の振幅は選択式（既定は off）で、Rust は
  `lensbench_analysis::pupil_amp::PolAmp` を `psf::psf_with`・`huygens::huygens_psf_with`・`huygens_mtf_with`・
  `analysis::mtf_amp`・`mtf_waves_amp` に渡す。CLI・serve の `psf`・`mtf`・`huygens-mtf` は `--polarization`。
  `PupilFunction` に振幅の `amp` を足した。
- 膜・偏光の振幅（`--polarization`、`PolAmp`）を入れた多色の PSF・Huygens PSF・MTF は、波長の重みに瞳の上で平均した光量の
  透過率を掛けて足す。前は波長ごとに光量を 1 に揃えてから重みで足したので、膜の透過率が波長で違うと像面に届く光量の比と
  違った。振幅なし・一色の結果は変わらない。重みは `lensbench_core::pupil::wave_weight`。
- 瞳のアポダイゼーション（.zmx の GFAC）を、回折の解析に加えて幾何の解析の光線の重みにも入れる: スポットの重心・
  RMS 半径（`spot`・`rms` とその掃引）、RMS 波面・ストレール比、幾何 MTF、最適化の RMS スポット・RMS 波面・重心の項。重みは
  スポット・重心・幾何 MTF が強度 A²、RMS 波面・ストレール比が振幅 A（収差の無い瞳で規格化したストレール比を波面の 2 次まで
  展開した分散の重み。OpticStudio 26.1 のガウス求積の RSCE・GMTT・RWCE と同じ重みで、Double Gauss 28 のガウスの瞳で RSCE は
  9 桁、RWCE は 1e-5 で一致）。Zernike の当てはめには入れない
  （OpticStudio も同じ）。一様なら値は変わらない。一様でない GFAC を読んだときの注意（回折の解析にだけ入る）は出さない。
  Rust は `lensbench_core::analysis::apodized`（求積の重みに A² を掛ける）。
- MTF の子午・球欠の向きを、既定で視野の向きにした: 子午は視野の座標 (x, y)（角度の視野は (tan θx, tan θy)）の向き、
  球欠はそれに直交する向きの周波数。回転対称なシステムでは、視野の方位によらず同じ MTF になる。前は（OpticStudio の FFT MTF と同じく）
  子午がいつも瞳の py の向きだったので、x だけの視野では子午と球欠が入れ替わり、x・y の両方に角度がある視野では子午面の向きでなかった。
  軸上と y だけの視野の結果はビット単位で同じ。回折 MTF（補間・FFT・けられの求積）・スルーフォーカス・フィールド MTF・幾何 MTF・
  Huygens MTF・最適化の MTF の項が対象。前の向きは設定 `axes` の `pupil` で選べる（CLI・serve・GUI の各 MTF の解析、Python の
  `mtf`・`mtf_focus`・`mtf_field`・`geo_mtf`・`huygens_mtf` の `axes="pupil"`）。`mtf-field` の `axis` が x のときは、既定の子午・球欠が
  前と入れ替わる。Rust は `lensbench_core::analysis::MtfAxes`、`mtf_amp`・`mtf_waves_amp`・`sweep::through_focus_mtf`・`field_mtf` に
  引数 `axes` を足し、`psf::geometric_mtf_axes`・`huygens::huygens_mtf_axes`・`huygens::psf_mtf_dir`・`analysis::mtf_cutoff_axes`・
  `mtf_tangential` を足した。
- 形のパラメータの微分（光路長の微分 `opl_grad`・着地点の微分 `land_grad`、それを使う最適化・公差）を、面の形どおりに求める。
  以前は `asph` をどの型でも偶数次非球面の係数とみていた。Odd Asphere の `a2`, `a4`, … は β1 r, β2 r², …、Tilted の `a2`・`a4` は
  tan α・tan β（z = x tan α + y tan β）、Irregular の `a2`〜`a16` は偏心 x・y、傾き x・y、Zs・Za・Zc、角度で、偏心・傾けた面の c・k の
  微分も変わる。形に効かない値はパラメータにできない（エラー「surface j (TiltSurf): c doesn't change the shape of this surface type」）:
  Tilted の c・R・k と 3 番目からの `asph`、Zernike Sag・Grid Sag でない面に残った Zernike の項（以前は効かない値を変数にでき、
  Zernike の項は効かない微分が付いた）。追跡・近軸量は変わらない。
- トロイダル面の曲率のソルブ（周辺光線・主光線の傾き・垂直・不遊・F/#）が y² の項を近軸の曲率に入れる（近軸の追跡と同じ
  c + 2 a₁）。以前は y² の項がある面で解いた曲率が目標から外れていた（例: 周辺光線の傾き −0.05 の目標で −0.0636）。
- `freeform::sag_xy`（機構部品の確認の素子の縁、Huygens PSF の像面の矢高）が、トロイダル面・Cylinder Fresnel の基板・Fresnel・
  Gradient 9 の傾きの項なども追跡と同じ形で求める（以前は回転対称でない面のほかを c・k・asph の偶数次非球面として求めていた）。
  Fresnel・理想レンズ・Jones の面は平らな基板（矢高 0）。
- 像面上の干渉縞（`interference` の検出面、偏光あり）で円偏光の入射（`+`・`-`）の回る向きが逆に追跡されていた（偏光追跡へ
  Jones ベクトルを約束を直さずに渡していた）。光線の格子と同じ向きに直した。直線偏光・偏光なしは変わらない。

- `spot` の各視野に `rays`（追跡した本数 `total` と、除いた光線の理由ごとの本数 `vignetted`・`missed`・`tir`・`aim_failed`。
  波長の分を足し、主光線は数えない）を足した。Rust は `analysis::Spot::rays`（`trace::RayCounts`）、`RayBuf::counts`・`Trace::counts`。
- 鏡の後ろの面: プロジェクトで鏡の後に置いたトロイダル面・逆向きのレンズのトロイダル面は、c と同じく x 方向の
  曲率 cx の符号も変える（前は c だけ変えて形が違った）。鏡の後の Irregular は傾きと Zs・Za・Zc の符号だけを変え、偏心と項の角度は
  そのままにする（前は 8 つの値を全部変えた）。どちらも結果が変わる。鏡の後にこれらの面が無いシステムは変わらない。
- 曲率の残った Jones の面は、値をそのまま置く作り方（`edit_raw`・`build_raw`・Python の系の組み立て）でもエラーにした（前は交点を頂点の
  平面で、法線を曲率で求めていた）。.zmx の読込・`edit` は前からエラー。
- 形に効かない値で交点の求め方を変えない: c = 0 で非球面の係数・cx も 0 の面は、残った並び（0 の係数）があっても
  平面として交点を求める。Tilted の交点のニュートン法の初期値は頂点の平面（前は c・k の二次曲面。Tilted の形は c・k を使わない）。
  結果は丸めの範囲で変わる。
- 鏡の後ろの媒質: プロジェクトで鏡の後に置いた GRIN の媒質も z について裏返す（Gradium は分布を逆向きに、Gradient 9 は形の傾き
  tan を）。複屈折材の板の結晶軸も z 成分の符号を変える。前は面の形だけ裏返り、媒質はそのままだった（結果が変わる）。
  裏返した Gradium の分布は分布のファイルの組と違うので .zmx には書けない（エラー。システムファイルには書ける）。
  プロジェクトの行（`row`）で書いた GRIN の媒質が「カタログに無いガラス」のエラーで展開できなかったのを直した。
- 鏡の後ろの利用者定義の面は、モデルが裏返しに対応していればモデルが裏返した設定で置き、対応していなければエラーにした（前は
  裏返さずにそのまま置いた）。同梱の `ideal_mapping` は対応する。玉の反転も、対応するモデルの利用者定義の面なら反転できる。
  複屈折材の板のある玉の反転はエラーにした。
- GRIN の媒質のある玉も反転できる（前はエラー）。媒質は反対側の面の後ろに移り、分布を z について裏返して厚さだけずらす。
  Gradient 9 の形の傾き tan は面に残る（傾けた平面は Tilted と行き来する。傾けた曲面の後ろが一様な媒質になるとき、
  Gradium の媒質が傾けた面で終わるとき、玉の最後の面の後ろに GRIN の媒質があるときはエラー）。`elements::reversible` は
  Gradium・Gradient 9 の面も true を返す。復路の面の並びの GRIN は今までどおりエラー。
  GRIN の媒質の次の面に Tilted を置けるようにした（傾けた平面で交点はそのまま求まる。前はエラー）。
- ZPL マクロのソルブの `RADI` は、平面と無い面の番号で 0 を返す（OpticStudio 26.1.1 で測った値。前は未対応のエラーでソルブを外した）。
- 物体が無限遠のときの理想レンズ（`PARAXIAL`・`ideal_mapping`）の OPD: 光が −z へ進むとき（ミラーの後）、入ってくる平行光の
  面内の位相の符号が逆だった（OPD に視野の角に比例する傾きが残った）のを直した。+z へ進む光は変わらない（ビット同じ）。
- Python の `set_param`・`set_params` は、自動の半直径が追跡に効かない系では半直径の求め直しを後回しにし、系を読むときに最後の
  系から 1 回求める（ループで繰り返す `set_param` が 7〜60 倍速い）。最後の系で光線が届く面の半直径は毎回求めたときと同じ。
  届かない面は求め直しで値を変えないので、途中の系で求めた値ではなく、後回しにする前の値が残る。
### Rust API
- `lensbench_project::catalog_system`（レンズカタログの品の .zmx を系にする。構成 1、径はファイルの値で固定）を足した。展開・カタログの一覧・差し替え探索が同じ設定で品を読む。
- .zmx の読込を 2 段に分けた（足しただけで、今の口は変わらない）: `lensbench_core::zmx::document`（`Raw` から系の文書
  `Prescription` と ZPL マクロのソルブの依頼 `import::MacroRequest` を作る）と `System::from_import`（ピックアップを解き、
  マクロを今の系で試して付け、ソルブ・自動のクリア半径を求める。新しいモジュール `lensbench_core::import`）。外の読み手のために
  `grin::GrinData`（`load`・`gradium`・`grad9`）・`glass::missing_note`・`pickup::kind_of_pick`・`form::asph_parm_base` を公開にした。
- 外のクレートから足す口: 新しいクレート `lensbench-sdk`（約束の型の再輸出、入口 `cli::main`・`gui::main`・`py::module`、
  足し忘れの検査 `check`）と雛形 `examples/extension`（[ライブラリ（Rust）](rust.md) の「拡張の約束」）。
  - **壊す変更**: `lensbench_engine::Extensions::merge` は `Result` を返す（2 つの拡張が同じ名前のものを足すと誤り。
    置き換えは後の方に `replacing()`）。
  - `Extensions` に `named`・`replacing`・`with_ext`（表に足す関数）・`on_install`・`messages`（誤りの文の訳）。
  - GUI の `lensbench_gui::ext::GuiExtensions` と `lensbench_gui::main_with`、Python の `lensbench::ext::PyExtensions`
    と `module_with`、CLI の `lensbench_cli::main_with`。Python の `lensbench::ext::system_method`（系を最初の引数に取る
    関数を `lb.System` のメソッドにする。説明と引数の並びはその関数のもの）。
  - `SurfaceModel::example_config`（既定は `params` の既定値。`check` が `check_flip` に渡す）。
  - **壊す変更**: GUI の見せ方の型 `Analysis`・`ObjectArg`・`Detector` はフィールドを隠し、`Analysis::new(cmd, label)` と
    `select`・`figure`・`figure_params`・`object` などのビルダーで作る。大域の `register`・`register_detector`・
    `translations` は消した（`GuiExtensions` の `gui_analysis`・`gui_detector`・`gui_translations` を使う）。
  - Web 版の入口: SDK の feature `web`・`web-worker`・`web-threads` と `lensbench_sdk::web`（`Extra`・`set_extra`・
    wasm-bindgen の再輸出）。`scripts/build_web.sh` は `CRATE`・`MANIFEST` で外のクレートの wasm を作る
    （出力先の相対パスは呼んだ場所から）。雛形に `web` の入口。
  - GUI の設定のオブジェクトの欄 `ObjectArg::specs_from(arg)`: 項目を、解析の引数 arg で選んだプラグインの設定から作る
    （`chosen_plugin`・`specs_for`・`json_for`）。
  - SDK の再輸出に `plugin::Linear`・`plugin::check_cancel`・`surface::ZernSag` を足した。
- lensbench-core の feature `serde`・`schema` を消した。core の型は常に `serde::Serialize`・`Deserialize`・`schemars::JsonSchema` を実装する（依存の `features = ["serde", "schema"]` は消す）。lensbench-runs の `serde`・`schema` は残る。
- `System::semi_affects_trace` を公開した。
- 検出器の露光（`lensbench_runs::SensorNoise::expose`）の正規乱数を Ziggurat 法（`Rng::normal_fast`・`Rng::poisson_fast`）にした。
  分布は厳密に同じで手間はおよそ 1/6、同じ種でも雑音の値は前と違う。`Rng::normal`・`Rng::poisson` はそのまま
  （公差のモンテカルロなどの値は変わらない）。
- 利用者定義の面のモデル `SurfaceModel` に裏返しの口 `flip(config, how) -> Result<Option<Config>>` を足した（既定は None で
  「対応しない」）。`how` は `usersurf::Flip::Z`（z → −z）・`Flip::X`（x → −x）。約束は 2 回で元の設定に戻ること、裏返した面の
  `deflect` が元の面を映したものと合うこと、`paraxial_power` が同じこと。約束は `usersurf::check_flip(model, config)` で確かめられる。
  `Surface::flip_z`・`mirror_x` は `Result<()>` を返す（対応しない利用者定義の面で誤り）。`UserSurf::flipped(how)`。
  Gradium の分布 `GradiumProfile` に `flipped`（裏返したもの）を足した。
- 偏光追跡の電場 `PolTrace::e` を光線ごとの `Vec` の `Vec` から 1 本の配列 `PolField` にした。`t.e[i][m]`・`for e in &t.e`・`t.e.len()` は
  そのまま使える（`t.e[i]` は `&[CV3]`、`Vec` が要るなら `to_vec()`）。並びのまま読むのは `as_flat()`・`into_flat()`、偏光の数は `pols()`。
- `raygrid::JonesGrid` に瞳の縁までの距離 `edge`・その縁の開口の面 `edge_surf`・距離の瞳座標での勾配 `edge_dm` を足した。縁を開口の縁で
  点ごとに決める追跡 `raygrid::trace_jones_edge`（単位円の外 3 格子まで追い、けられた光線の値も残す）を足した。
- 非球面の係数の並び（`Surface::asph`）も種類の枝に移した。`s.asph` は `s.asph()`（読む、係数を持たない種類は空）、
  書くのは `s.asph_mut()`（長さを変えられる種類）・`s.set_asph(v)`・`s.set_asph_at(i, x)`。Tilted は `Form::TiltSurf { tan }`、Irregular は
  `Form::Irregular { p }`（決まった数の値、`asph()` では前と同じ並び）。標準面・Gradium・Gradient 9・Jones・理想レンズ・利用者定義の面・
  座標ブレークは係数を持てない（`set_type` で捨て、`edit` で置くと誤り）。serde の形（`asph` の欄）は同じ。
- 面のデータを serde で読むとき（serve の `set_surface_data`・系ファイル版 1・pickle）、種類に無い欄（標準面の `cb`・`focal`・0 でない
  `asph` など）に既定でない値があれば誤りにした（前は黙って捨てた）。`set_surface_data` で `typ` を変えるときは、書いていない種類ごとの
  値は新しい種類に合わせる（持ち越せない値は既定に）。
- 面の種類ごとの値を種類の枝にまとめた: `Surface` の `typ`・`cx`・`zern`・`grid`・`grid_file`・`bin2`・`cylf`・`grin`・
  `cb`・`cb_order`・`focal`・`opd_mode`・`jones`・`user` をやめ、`form`（`lensbench_core::surface::Form`、`#[non_exhaustive]`）が種類と
  その種類にしか意味の無い値を持つ（例 `Form::CoordBrk { cb, order }`・`Form::Paraxial { focal, opd_mode }`）。曲率・円錐係数・`asph` は
  `Surface` に残る。読むのは `s.typ()`・`s.cb()`・`s.zern()` など（種類が違えば既定の値か `None`）、書くのは `s.set_type(t)`（Zernike の項と
  屈折率分布は持ち越し、ほかは既定に戻す）・`s.form = Form::…`・`s.cb_mut()`・`s.zern_mut()` などの置き場（種類が違えば `None`）。
  種類の枝は `Form::of(t)`・`Form::typ()`。面の量の書き換え（`edit`）で、種類に無い値（トロイダル面でない面の `cx` など）を既定でない値に
  するのは誤りになった（前は使われない値が黙って残った）。追跡・解析の結果は変わらない（全試験・OpticStudio との照合が通る）。
  serde の形（serve の `surface_data`・`set_surface_data`、Python の pickle）は前と同じ平たい欄（`typ`・`cb`・`jones` など）だが、
  読むときは種類に無い値の欄を捨てる。利用者定義の面にするには `typ` と `user` を同じ `set_surface_data` で書く（前は `user` を先に
  書いてから `set_surface_type`）。
- Grid Sag から Zernike Sag に種類を変えた面に残っていた格子をやめた（近軸の曲率にだけ効いていた）。システムファイル版 2 の Zernike の形の
  `grid` もやめた。
- 偏光追跡の入口の引数をまとめた: 入力の偏光・膜・伝搬の位相は `system::PolIn`（`PolIn::new(pols, coat)`、位相を
  かけないなら `.no_phase()`）。`try_trace_pol(field, px, py, w, PolIn)`、`trace_pol_launch(l, w, PolIn, rec)`、`trace_pol_spec` は
  ケラレ係数・視野を `TraceOpts` で受けて `trace_pol_spec(spec, px, py, w, TraceOpts, PolIn)`（`trace_spec` と同じく止める面・面ごとの
  記録も選べる）。`try_trace_pol_opts` は消した（`PolIn::new(..).phase(phase)` で同じ）。値はビット単位で同じ。
- OPD の基準の選び方を `lensbench_core::pupil::RefSurface::of` の 1 か所にした: OPD の値（`analysis::to_ref`）・最適化の微分・
  Huygens PSF が同じ判定（`RefSurface::plane_for`・`pupil::exit_pupil_near`、閾値は `lensbench_core::tol`）を使う。値はビット単位で同じ。
  Huygens PSF は射出瞳が求まらないシステムで、平面の基準に黙って切り替えず OPD と同じエラーを返す（`pupil::check_opd_reference`）。
- 小さな線形代数を `lensbench_core::linalg` に集めた: 最小二乗 `analysis::lstsq` は `linalg::lstsq`（列優先は `lstsq_cols`、
  右辺を何本も解く・残差を出すのは `linalg::Qr`）、`linalg::cholesky_solve(&mut a, &mut b, n)` は `linalg::Cholesky::new(&a, n)?.solve(&b)`
  （対角の残りが 1e-14 · 対角以下なら None）。三重対角は `linalg::solve_tridiag`。補間は `lensbench_core::interp` に: 3 次スプライン
  `coating::Spline` は `interp::Spline`（節点の傾きだけは `Spline::not_a_knot_slopes`）、等間隔の Lagrange の重みは `interp::lagrange::<K>`。
  膜のアドミタンス `coating::admittance` を公開にした。Zernike の当てはめ・MTF の瞳の補間はビット単位で同じ。エイミングの当てはめ・
  減衰最小二乗の一歩・偏光の格子の傾き・自己相関と Huygens MTF の 4 点補間は解き方が変わり、値は丸めの分だけ変わる。
- `lensbench_export::write_layout` は書いた形式の代わりに `Written { format, notes }` を返す。`notes` は STEP に写した品の
  STEP が mm でなく、長さを直す表に無い実体があったときの注意。CLI の `layout` は `written` の行に `notes`、serve の
  `layout_export` は `notes` に足す。`step_embed::embed_shell` は直せなかった型を集める引数を、`StepReport` は `notes` を持つ。
- `lensbench_design::dls_spec::OptimizeParams`・`ZoomParams` と `lensbench_optim::zoom::ZoomSpec` に `stopped_as_vignetted`
  （既定 false。止まった光線をけられた光線と同じく除く）を足した。構造体を全部の欄で書いていれば足す（`..Default::default()` なら要らない）。
  CLI の `optimize`・`zoom` は `--stopped-as-vignetted`、serve・Python は `stopped_as_vignetted`。
- `System` を書き換えられない値にした: 利用者が書く値は `lensbench_core::Prescription`（欄は前の `System` と同じ）に
  移し、`System` はそれを共有して持つ（複製は軽い）。`sys.surfaces` などは前どおり読めるが、`sys.surfaces[j].t = …` のような書き換えと
  `changed()`・`refresh()`・`resolve_pickups()`・`solve_thickness()`・`update_indices()` は外から使えない。直すのは
  `sys.edit(|p| { … Ok(()) })`（屈折率・ピックアップ・ソルブ・自動のクリア半径を作り直す。前の `refresh()` と同じ）か、値をそのまま置く
  `sys.edit_raw(|p| { … Ok(()) })`（前の「書き換えて `changed()`」と同じ）。`edit` の引数は `&mut System` から `&mut Prescription` に。
  足したピックアップ・ソルブを効かせるのは `resolve_links()`。文書からシステムを作るのは `Prescription::build()`（`edit` と同じ後始末）・
  `build_raw()`（確かめだけ）、取り出すのは `sys.prescription()`・`into_prescription()`。結果は前とビット単位で同じ。
- 屈折率を面から外した: `Surface::n`・`n_base` を消した。求めた屈折率は `sys.n(j)`（面 j の後の媒質、波長ごと）と
  `sys.base_index(j, w)`（ずれ `dn`・`disp` をかける前）で読む。屈折率を求めるのはシステムを作る・直すとき（`edit`・`edit_raw`・`build`）の
  1 か所で、ミラー・座標ブレークの後は前の媒質。カタログに無い分散のない媒質（.zmx のモデルガラス "nd,0"・屈折率だけ決めた媒質）は
  `Surface::index`（どの波長でも同じ値）に書く（前は `n` に値を置いた）。`Element` に `n`（`split` が埋める）を足した。
  `set_surface_data` の項目は `n`・`n_base` が無くなり `index` を書ける。版 1 のシステムファイルは、名前から屈折率が決まらない分散のない
  媒質だけ、書いてあった `n` を `index` にして読む。結果は前とビット単位で同じ。
- 面の材料を型にした: `Surface::mat` は文字列から `lensbench_core::surface::Material`（`Air`・`Glass(名前)`・
  `Model { nd, vd, dpgf }`・`Index(n)`・`Mirror`・`Inherit`（座標ブレーク））に。`Surface::mirror` と `Surface::index` を消した
  （ミラーは `d.is_mirror()`、屈折率だけの媒質は `Material::Index`）。名前から作るのは `Material::parse`、名前に戻すのは `name()`
  （serde・システムファイル版 1 の書き方は前と同じ文字列。分散のないモデルガラスは丸めない "nd,0"）、`d.mat == "N-BK7"` のように名前と
  比べられる。`Prescription::material_index`・`material_index_at` は `&Material` を受ける。`Element::materials` は名前の `Vec<String>`。
  玉の展開（project）は分散のあるモデルガラスの玉も受ける（前は「カタログに無い」のエラー）。結果は前とビット単位で同じ。
- `edit_ops::apply` は `&[EditOp]` を受ける（JSON は `edit_ops::parse` で読むか `apply_json`）。`Project::surface_ops` は
  `Vec<Value>` から `Vec<SurfaceOp>` に（型は `lensbench_project::edit_spec`）。
- 差し替え探索 `SwapSearch::eval`・`run`・`run_to` の返り値は `serde_json::Value` から `SwapResult` に（`to_value()` で前と同じ JSON）。
- 粗いふるいがあれば差し替え探索 `SwapSearch::run_to` は一段目の値を `screen_path(out)`（`r.pre.jsonl`）に書く。
  ふるいを止められる形は `SwapSearch::screen(&RunOpts)`。
- 長い計算の進み具合・中断の口を計算の文脈（`lensbench_core::par::Ctx`）に 1 つにした: 進み具合は `par::with_progress(Some(受け手), ..)`
  の受け手に `par::Event`（最適化は `Event::Iter`、公差・runs・差し替え探索は `Event::Count`。差し替え探索の段は `Count::stage` の
  `"screen"`・`"main"`）で届き、中断は `par::with_cancel` の印で頼む。`optim::dls_with`・`montecarlo::run_with` を消し（`dls`・`run` が
  文脈を見る）、`RunOpts` の `progress`・`cancel` を消して `stage` を足した。`SwapSearch::run_to`・`beam_run` は進み具合・中断の引数を取らない。
  ほかの計算の一部として回す最適化は `optim::dls_inner`（進み具合を知らせない）。`CancelToken::child` は親が倒れても倒れる印。
  serve の `cancel`（要求の中断）でも走っている最適化・公差・差し替え探索はそこまでの結果を返す（`stop` と同じ）。
- 多色を受ける解析（spot・mtf・psf・huygens・sweep など）の波長の引数は `Option<usize>` から `Waves`（`All`・`One`）に。
  単色の解析（OPD・波面・Zernike・縞）は `Option<usize>` のまま（None は主波長）。
- 追跡: panic する `System::trace` を消した（`try_trace` を使う）。`try_trace_rec`・`trace_launch_rec` は
  `try_trace`・`trace_launch` にまとめた（記録の引数は `bool` か `RecSel`）。`trace_spec` のケラレ係数・止める面・記録・
  視野は `TraceOpts`（`TraceOpts::new().vig(..).upto(..).record()`）。
- `Mtf.cutoff` は `TanSag<f64>`、`huygens::psf_mtf` の戻りは `TanSag<Vec<f64>>`。遮断周波数は `analysis::mtf_cutoff`。
- core のクレートを分けた: `lensbench_core::runs` → `lensbench_runs`（一括実行・乱数・検出器の雑音）、
  `lensbench_core::{optim, zoom, zplm}` → `lensbench_optim`（`lensbench_optim::dls` など）・`lensbench_optim::{zoom, zplm}`、
  `lensbench_core::huygens` → `lensbench_analysis::huygens`。`lensbench_core::{tolerance, coat_fit, coat_design}` は前の版で
  `lensbench_design::{montecarlo, coat_fit, coat_design}` に移した。
- 拡張の表を値にした: `catalog::register_source`・`catalog::sources`・`usersurf::register`・`unregister`・`get`・
  `models`・`plugin::global` を消し、`lensbench_core::ext::Ext`（カタログの形式・面のモデル・プラグイン）にまとめた。計算ごとに
  `ext::with(Arc<Ext>, || ..)` で渡すか、入口で `ext::set_default`・`update_default` でプロセスの既定にする（今の表は `ext::current()`）。
  `lensbench_engine::Extensions::install` は既定に足す（`core_ext()` で値も作れる）。`LensCatalogSource::load`・`LensCatalog::load`・
  `load_registered` のエラーは `String` から core の `Error` に（読めないファイルは `Error::Io`）。
- core は環境変数 LENSBENCH_GLASSCAT・LENSBENCH_MACROS を読まない。CLI・GUI・Python は前どおり起動時に読む。
  Rust から使うときは `lensbench_core::init_from_env()` を呼ぶか、`glass::set_default_dirs`・`zpl_solve::set_default_dirs` で決める。
- 2 次元の結果は `lensbench_core::grid::Grid2`（座標の並び x・y と行優先の値、`g[iy][ix]`・`rows()`・`data()`）:
  `Psf.x`・`y`・`i` は `Psf.i: Grid2`（座標は `i.x()`・`i.y()`）、`Wavefront.p`・`w` は `Wavefront.w: Grid2`、`Interferogram.p`・
  `delta`・`intensity` は `delta`・`intensity: Grid2`。CLI・serve・Python・プラグインの出力の形は変えない。
- 外から使われていない core の pub の項目（約 50: 追跡の中の関数 `trace_ray`・`trace_lanes`・`isect`・`paraxial_curv`、
  ファイルの読みの部品 `decode_text_enc`・`parse_grd`・`parse_sgrin`・`parse_grad9`、定数 `AUTO_FFT_N`・`LBCAT_VERSION` など）を
  クレートの中だけに。`trace_ray_pol` は使われていないので消した。よく使う型は `lensbench_core::prelude`
  （`use lensbench_core::prelude::*;`）。CLI のクレートの `error`・`run`・`serve` のモジュールは外に出さない。
- 追跡のカーネルを 1 本にした: `batch::Plan::new(sys, frames, w, last, floating_clip)` は面 1 から（`first` を取らない）。
  1 本ずつの追跡も同じカーネル（幅 1）。結果はビット単位で前と同じ。
  面ごとの準備（`Plan`）はシステムのキャッシュに持つ（システムは書き換えられないので、`edit`・`edit_raw` で直すと作り直す）。
- 光線の状態: `RayOut` の `err: usize`・`tir: bool` を `status: RayStatus`（`Ok`・`Missed { surf }`・`Tir { surf }`・`AimFailed { stop }`）にした。
  `r.err == 0` は `r.status.is_ok()`、面の番号は `r.status.surf()`（届いたなら None）か `r.status.code()`（前と同じ数、届いたなら 0）。
  光線のエイミングに失敗した光線は、前は主光線の値のまま `err` に絞りの面を入れていたが、位置・方向・光路長・開始の位置・面ごとの記録・電場をすべて NaN にした。
  Python・JSON の `err` の数は前と同じ。
- 追跡の結果を列で受ける入れ物: `System::try_trace_into`・`trace_launch_into` は `RayBuf`（`RayBuf::with_cols` で選んだ列と状態・けられ。列は `cols()` で読むだけ）に書く。
  値は `Trace` と同じビットで、入れ物は使い回せる（要らない列は確保しない）。`analysis::Opd` の `trace: Trace` は `rays: RayBuf`（`Cols::WAVE`）に。
- 波長を足したシステム `sweep::with_wavelength(&s, lam)` は `System::with_wavelength(lam)` に。屈折率は材料から作り直す（ガラスの温度の補正は
  システムの Adjust Index の設定のまま。前はシステムの値に合う方を 2 通りから選んだ）。材料の屈折率を任意の波長で `System::material_index_at`。
- 膜のモデルの書き出し `format_models`・`format_models_bin` は `lensbench_design::coat_fit` から `lensbench_core::coating` へ移した
  （読みと同じ所。`coating` はモジュールのフォルダに分けた。ほかの公開の名前は変えない）。

- モンテカルロ公差の乱数・抽選・実行を一括実行と共通に: `lensbench_design::montecarlo::Rng` を消した（乱数は
  `lensbench_runs::Rng`）。試行のずれは `McSpec::draws()`（`lensbench_runs::Draws`）で引き、公差ごとの分布は `Tol::sample_dist()`。
  `draw_trial` は `Result<Vec<f64>>` を返す。`montecarlo::run` は感度と試行を `lensbench_runs::run` で回す。
- DLS: `DlsOpts` に `gtol`（勾配の判定、既定 0 で判定しない）・`qr`（一歩を QR で解く、既定 false）・`active_set`
  （境界の有効制約法、既定 false）を足した（構造体を `..Default::default()` なしで書いていれば直す）。`Stop` に `SmallGradient`
  （`small_gradient`）を足した。既定の値の結果は前と同じ。
- ズーム軌跡: `ZoomPoint::stop` は `PointStop`（`Solved(Stop)`・`Failed(String)`）。`zoom::solve` は点が解けなくても
  `Err` を返さない（中断だけ `Err(Cancelled)`）。目標の満たし方 `ZoomSpec::method`（`TargetMethod::Penalty`（既定、前と同じ）・
  `Lagrange`（拡大ラグランジュ法））を足した。設定のエラー（`Problem::check` を通らない: 動かすパラメータが状態のシステムにない、
  範囲が逆など）と `DlsOpts` のエラーは `Failed` の点でなく `Err` を返す。`lensbench_engine::zoom::ZoomOpts` に `method` と
  `dls`（`DlsChoice`: `qr`・`gtol`・`active_set`）を足した（構造体を全部の欄で書いていれば直す）。
- DLS の設定の確かめ: `DlsOpts::check` を足し、`dls` は `ftol`・`xtol`・`gtol` が負か NaN、`damping` が正の有限の値でないと
  エラー（以前は黙って使った）。試しの一歩の評価の途中の中断は `no_progress` でなく `cancelled`。
- 最適化の項の値: `Problem::term_values` は `Vec<TermValue>`、`merit_and_terms` は `(f64, Vec<TermValue>)` を返す
  （`TermValue::Quantity`（目標のある項の量そのもの）・`Rms`（目標のない項の √Σr²）、数は `value()`）。`Problem` に
  `stopped_as_vignetted`（止まった光線をけられた光線と同じく除く。既定 false）と `ray_counts` を足した。JSON・Python の数の
  並びは前と同じで、値の意味を `value_kind`・`term_value_kinds` で足した。
- `lensbench_runs::Sampler` は `params` と `draws: Draws` に（`vars`・`seed` の欄はなくした。種は `draws.seed()`）。`Dist` に
  `End`（lo か hi を半々）と `Disc`（円の中の分布の 1 成分）、組の分布 `Joint::Disc` と `Sampler::with_joints` を足した。
- OpticStudio の MTF システムの基準（mtf.json・mtf_weights.json・mtf_family.json・psf_os.npz）との照合を core の試験から
  `lensbench_verify::mtf_refs`（`fft_mtf`・`mtf_weights`・`through_focus`・`mtf_vs_field`・`rms_family`・`geometric_mtf`・`fft_psf`）に
  移した。`zemax_refs::check_dir` と同じく基準・ガラスのフォルダを渡して、別の基準にも同じ照合をかけられる。
- 展開の入口を 1 本にした: `lensbench_project::expand(&project, &env, &ExpandOpts { state, path, cache })` が
  `Expansion { system, notes, gaps }` を返す。消したのは `expand_state`・`expand_report`・`expand_gaps`・`expand_gaps_cached`・
  `expand_path`・`load`・`load_state`・`load_state_report`・`load_path_report`・`expand_json`・`expand_json_path`。ファイルからは
  `Project::load(path)` で読み、環境は `Env::for_file(path, glass_dirs, catalog)`（相対パスはそのフォルダから）か
  `Env::in_dir(base, …)` で作る。JSON の本文からは `Project::from_json`。前の `expand(p, env)` は `expand(p, env, &ExpandOpts::default())?.system`。
- `LensCache` を `SourceCache` にした: カタログの玉に加えて、`.zmx`・システムファイルのブロックのシステムも覚える（ファイルの
  更新時刻と大きさが変われば読み直す）。`ExpandOpts::cache` に渡す。BS の経路の一覧を同じ使い回しで求めるのは
  `paths_cached`。`open::Source::Project` に欄 `cache` を足した（状態・経路ごとの展開で使い回す）。
- 面の種類ごとのパラメータを番号で読み書きする `Surface::parm(i)`・`Surface::set_parm(i, v)` を足した（.zmx の PARM の番号、
  置けない番号は None・false）。`pickup::surf_parm` はこれを使う。
- 展開の注意 `Expansion::notes` を `Vec<String>` から `Vec<Note>` にした。`Note { kind, block, text }` は種類
  （`NoteKind`: `Pickup`・`Environment`・`Coating`・`Unit`・`SurfaceOp`・`Glrs`・`Mechanics`）、元のブロック・群の id（分かるとき）、
  文を持つ。文は前と同じ（`Display`・`String::from(note)`）。serve・CLI・Python の注意は今までどおり文。
- BS の経路の一覧（`paths`・`paths_cached`）は、経路ごとにブロックをたどるだけにした。系を組んで確かめる・自動の
  半直径を光線で求める・機構部品を置く段はしないので速い。その段の誤りは一覧では出ず、その経路を展開したときに出る。
- メーカー名の比べ方を `lensbench_core::catalog::VendorKey` 1 つに（英数字だけを大文字に）。同じメーカーかは鍵の一致、
  人が書いた名前での絞り込みは `VendorKey::matches`（鍵を含む）。`lensbench_catalog::spec::vendor_key` はなくした。
  `LensCatalog::load_registered` は `Arc<LensCatalog>` を返し、読んだファイルの更新時刻・大きさが変わらなければ読み直さない。
  `UserItem::body` で品の中身（`ItemBody::Optic`・`Mech`・`Incomplete`）を引く。
- `lensbench_runs::run`: `RunOpts::keep_going` で失敗したタスクを結果 `{"error": "…"}` の行にして続ける
  （`RunSummary::failed` に数）。結果のファイルは `lensbench_core::vfs` を通して読み書きし（Web 版でも使える）、再開でファイルを 1 回だけ読む。
- 差し替え探索: 置いた玉の面が同じ候補（型番違いの同じ玉など）の組は 1 回だけ最適化して結果を使い回す
  （`SwapSearch::distinct_count` はまとめた後の組の数）。
- 展開の結果 `Expansion` に `map: Vec<SurfOrigin>`（システムの面ごとの出どころ: 面を足した id のあるブロック・群、往路・復路、
  反転た玉）を足した。ブロック・群の面の範囲は `block_runs(&map, id, back)` で引く。
- 膜のモデル作りの道具（[膜](coatings.md)）: `lensbench coat-model --check 表 --check-tol 値` でモデルを作った点とは別に測った表と比べ、
  最大の差と足す波長を JSON の `check` に出す。`lensbench coat-kinks --min-score`（既定 100）で折れ目の候補にする強さの下限を変えられる。
  `lensbench_design::coat_fit::detect_kinks` は数点の間に並んだ 2 つの折れ目も拾うようになり（同じ表でも折れ目が増えることがある）、
  下限を渡す `detect_kinks_with(m, min_score)` を足した。`lensbench_core::coating::CoatModel::iface(KEY, 波長, n1, n2, 位相)` で
  1 つのモデルから面の境界（`Iface`）を作れる。

### GUI
- 組合せの図のキー: ロックは L から Ctrl+L に。R・F は Ctrl などを押していないときだけ効く。要素を外すのは Delete だけ（Backspace では外さない。文字を消すつもりの誤操作を防ぐ）。
- 既定の組合せの名前は画面の言語で付く（英語の画面では Catalog lens combination）。
- CAD の置き場の Secret は保存しない（環境変数 `LENSBENCH_CAD_STORE_SECRET`）。
