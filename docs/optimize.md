# 最適化（減衰最小二乗）

## 変数とメリットファンクション

- `optimize`: 変数（`--var`、`with_params` と同じ書き方。範囲は `"7.t=0.5:3"`、片側は `"7.t=0.5:"`）を減衰最小二乗
  （Levenberg–Marquardt）で最適化する。メリットファンクション（`--merit`）は全視野（視野のウェイト）・多色の RMS スポット（`spot`）か
  RMS 波面（`wavefront`）。値は √(Σ ウェイト × RMS² / Σ ウェイト)（`rms` と同じ光線・ウェイト・基準 `--reference`）。`--out` で最適化したシステムを
  .zmx か .json のシステムファイルに（拡張子で決まる）。
- 範囲は、名前で書いた変数（`bfl.t`・`L1:0.r`）では要素の値（光の進む向きで書いた、プロジェクトのその項目の値）。ミラーの後ろの間隔も
  `"bfl.t=10:80"` と正の数で書く。面の番号で書いた変数（`7.t`）では面の表の値そのまま（ミラーの後ろの厚みは負）。結果の `x` は
  どちらも面の表の値で、要素の値は serve の `own`
- プロジェクトの間隔・厚みの変数は、名前で書いても面の番号で書いても、下限を書かなければ 0 で止まる。負の値も探すときは
  `"bfl.t=-30:"` のように下限を書く。今の値が負の間隔、.zmx を直に開いたシステムの変数、インポートしたファイルの中の面を番号で書いた
  変数は、下限なしのまま。
  範囲の端で止まり、外へ動かせば良くなる変数は、結果の注意（`notes`）に名前と止まった値を出す（もっと良い値が範囲の外にあるかもしれない。範囲を広げて回し直す）
- 今の値が範囲の外の変数は、範囲の端から始める。`merit0` は範囲に切り詰める前の今のシステムの値で、結果のほうが悪いことがある。
  どちらも注意（`notes`）に出る。GUI は、回す前にも変数の表の「現在」の欄に印を付ける
- ケラレのあるシステムでは、少ないリング（`--rings`、デフォルト 3）でケラレの境がリングの間に落ち、メリットファンクションの値が `spot` と
  合わないことがある。最適化の後にリングを 4 倍（12 本以上）にして確かめ、値が 10 % より変われば注意（`notes`）に出す。リングを増やして回し直す
- 設定は `--spec` の JSON（serve の `optimize` と同じ形: `vars`・`merit`・`terms`・`configs`・`iters` など）か、省けばプロジェクトの
  `design.optimize`（GUI の最適化のパネルが保存する設定）を土台にし、コマンド行で与えた引数だけで上書きする（`--var` を省ける）。
  `--var` は変数の並びを置き換え、`--term`・`--terms` は項を足す。設定の `configs`（状態の番号か状態の名前）は `--cfgs`・`--states`・
  `--beam-paths`・`--beams` を与えなければ使う。`--qr`・`--hammer` などの旗は付ければ入るだけで、土台の値を切ることはできない。

## 反復と微分

- ヤコビアンは、スポット・波面では解析的な微分（着地点の微分と光路長の微分）。面ごとの随伴を像面から物体へ 1 回逆に運んで
  全部の変数の列を一緒に求めるので、手間は変数の数にほぼよらない（スポットでは位置の成分だけを運ぶ）。変数で
  光線の始め方が変わる列（絞りより前の面・エイミングなど。変数ごとに確かめる）は、始め方の動きだけを ±h のシステムの中心差分で求めて
  連鎖律で足す（システムは追い直さない）。物点を動かす変数・レンズや群の変数・MTF の項は中心差分。状態の光線の項（スポット・波面・光線・OPD）で、変数がその状態では無視して
  いる面だけを動かすなら列は 0（追わない）。項ごとに解析的に求められる列が 2 個（200 面以上のシステムでは 3 個）より少なければ中心差分にする（そのほうが速い。
  Rust では `Problem::analytic_min`、0 で常に解析的）。`--jac fd` ですべて中心差分、`--jac forward` ですべて前進差分（差分の追跡が
  半分で済むが、誤差は刻みの 1 次）。
- 反復の設定（デフォルトはどれも切ってある）: `--qr` は一歩を正規方程式でなく、列の大きさで無次元にした [J D⁻¹; √μ I] の QR で解く
  （条件数を 2 乗にしない。数学的には同じ一歩だが、条件の悪い問題では丸めの差で反復の道筋が変わる）。`--gtol g` は残差と変数ごとの
  列のなす角の余弦の最大が g 未満で止める（`small_gradient`。0 は判定しない）。`--active-set` は一歩で範囲を出る変数を境界に固定して
  残りを解き直す（デフォルトは成分ごとに範囲へ切り詰める）。serve の `optimize` は `qr`・`gtol`・`active_set`、Python は同じ名前の引数、
  Rust は `DlsOpts`。

## 止まった光線・回転対称でないシステム

- 止まった光線（全反射・面に届かない）は、デフォルトでは項全体が評価できないエラーになる（最適化はその一歩を捨てて減衰を強める）。
  `--stopped-as-vignetted`（serve・Python は `stopped_as_vignetted`、Rust は `Problem::stopped_as_vignetted`）で、ケラレた光線と
  同じく除いて残りのウェイトで割り直す。どちらの場合も、瞳の光線を並べる項の結果の `rays` にケラレた・止まった光線の数が出る。
- 回転対称でないシステムの波面は、射出瞳を実光線の外挿で求める（OpticStudio と同じ）のでメリットファンクションに 1e-8 程度の揺れがあり、
  差分の刻みを大きめ（相対 1e-3）にする。偏心・チルトが 0 の点では射出瞳の求め方が切り替わるので、メリットファンクションはわずかに不連続。

## ブロックの住所の変数（プロジェクト）

プロジェクトのシステムでは、変数をブロックの id で書ける。システムの面の番号（`7.t`）はブロックを足すとずれるが、id の住所はずれない。
GUI は設定の面・空気・レンズをこの形で書く（番号で打った名前も、開いた設定の番号も、この形に直す。[GUI](gui.md#設定が指す面)）。

| 値 | 名前 |
|---|---|
| ブロックの面の形・中の厚み | `L1:0.c`・`L1:0.r`・`L1:0.k`・`L1:0.a4`・`L1:0.t` |
| ブロックの面の後のモデルガラスの数 | `L1:0.nd`・`L1:0.vd`・`L1:0.dpgf` |
| 空気のブロックの厚み | `A3.t`（空気の id。id が無ければ前の要素の id に `_air` を付けて `L1_air.t`） |
| レンズ・群の偏心・チルト（剛体の動き） | `L1.decenter/0`・`L1.decenter/1`・`L1.tilt/0`〜`L1.tilt/2`（`L1.dx`・`L1.dy`・`L1.tx`〜`L1.tz` と同じ） |
| 群の移動（光を折る部品は剛体の動きで、近軸量とソルブに効かない） | `G1.shift` |

偏心・チルトの変数は、ブロックの今の置き方からの動き（前面の頂点のまわりに「偏心のあと X→Y→Z」）。GUI は結果を要素・群の
置き方に足して当てる（偏心した要素を x・y のまわりに傾ける結果は置き方で書けないので当てない）。

メリットファンクションの項の面（`surf`・`to`・`from`）、ガラスの置き換え・非球面の探索の `surfaces`（CLI は `--glass-surfaces`・
`--best-asphere-surfaces`）、公差の対象とコンペンセータも、番号のほかに面の名前（`L1:0`・`L1:0:back`、像面は `image`。
[番号の約束](conventions.md)）で書ける。例: `{"type": "thickness", "surf": "L1:0", "min": 2}`、公差の `{"param": "L1:0.nd", "pm": 0.0005}`。

状態によって番号の違う面・空気・レンズを名前で書いた変数は、状態ごとの同じ物をつないで動かす。効く状態（`configs`）を書かなければ、
その名前の無い状態には効かない。ミラーを外して光の向きが変わる状態では符号を合わせる。要素を外して前後の空気が 1 つに合わさる状態・群を
移動する状態では、その空気の分だけを動かす。レンズを外して同じ長さの空気にする状態（`"off": "air"`）では、そのレンズの厚み（`L1:0.t`）・群の中の空気を
変えると、残した空気の長さも同じだけ変わる（結果の値は、ほかの分の入っていない最初の状態のもの）。ビームスプリッターの中の厚み（`B:0.t`）は、
そのビームスプリッターを空気に替える状態と一緒には変数にできない（エラーになる）。項は自分の `config` の状態で名前を引く。1 つの番号を全部の状態に使うもの（`spread`・`diff` の中の項、
ガラスの置き換え、非球面の探索、公差）は、名前の指す番号が状態で違えばエラーになる。

### 状態で値の違う変数

ズームの群の移動（`G2.shift`）のように、並べた状態（`configs`）で今の値が違うものを変数にすると、値の違う状態ごとの別の変数になり、
それぞれの今の値から解き始める。結果の変数は同じ名前で並び、どの状態に効くかは serve の `configs`・CLI の `--json` の `vars` の `configs`
（並べた順の番号、1 始まり）・GUI の変数の行の `G2.shift (mid)` で分かる。値の同じ状態は 1 つの変数のまま動く。特定の状態だけに効かせるときは、
変数に効く状態を書く。

状態を分ける目標（状態ごとの焦点距離など）が無いと、どの状態も同じ位置に着くことがある。違う値から始めた変数が同じ値に着いたときは、
結果の注意に出す。状態ごとの目標は、項の `config` で書く（`--term paraxial:q=efl,target=140,config=1` を状態の数だけ）。

## 複数の状態と、反復を自前で回す口

- Rust の `optim::Problem` は複数の状態（ズームなど）と状態ごとの変数、MTF の項も扱う。`Problem::jacobian` は
  残差とヤコビアンだけを返す（反復を自前で回す使い方）。Python は `System.optimize(vars, merit=...)`（最適化したシステムは `"system"`）と
  `System.merit_jacobian(vars, ...)`。

## 光束をまたぐ最適化

プロジェクトの光束（[プロジェクトファイル](project-file.md) の `beams`）を状態にして、共通のブロックを一緒に最適化する。

- CLI は `optimize --beams all`（名前の並びでも。`--states`・`--beam-paths`・.zmx の `--cfgs` も同じ書き方で状態を並べる）、serve は
  `configs` に光束・状態の名前。デフォルトのメリットファンクションは状態ごとの項、`--term` の `config`・`diff` の `a`・`b` は並べた順の番号
- 変数 `ブロック:面.種類`（例 `TEST:0.r`、面は座標ブレークを除いて 0 から）は、状態ごとにそのブロックの面が通るすべての面に同じ値を
  当てる（ミラーの後で光の向きが逆の面では符号を合わせる）: 光束ごとに番号の違う面、ミラーの `back` で往復する 2 面、光束の `turn` で戻る面。種類は面の形（`c`・`r`・`k`・非球面・
  Zernike の係数、`radius`・`conic` とも書ける）、ブロックの中の厚み `t`（往路を 1 回だけ通るブロック。最後の面の後の厚みは
  後ろの間隔のブロックの `id.t`）、面の後のモデルガラスの数 `nd`・`vd`・`dpgf`（戻る光が通る同じガラスにも当たる）。つないだ面の微分は差分
- 光束ごとの光路長の差は `diff` の項で合わせる（例: 2 本の腕の主光線の光路長をそろえる）
- システムの面を足す・消す変更の入った serve のシステムでは、ブロックの面の変数は使えない（展開したままの面で引くため）

## 大域の探索

減衰最小二乗は始点の近くの谷に落ちる。`--starts N`（serve・Python は `starts`、Rust は `optim::global_search`）は始点を変えて
最適化を N 回繰り返し、メリットファンクションの良い解を残す（OpticStudio の Global Search に当たる）。良い解の近くを繰り返し探すのは次の [Hammer](#hammer)。

- 始点 1 は今の値（範囲に切り詰めたもの）。始点 2 以降は、両側に範囲のある変数は範囲の中で一様に、範囲の無い側のある変数は
  今の値 ± `--spread`（デフォルト 0.5）× max(|今の値|, 種類ごとの目安の大きさ) の中で一様に振り、範囲で切る。目安の大きさは曲率 0.01、
  半径 10、コーニック 1、dn 0.001、disp 0.01、モデルガラスの nd 0.1・vd 10・dpgf 0.01、ほかは 1。範囲を書いた変数のほうが振り方の意味がはっきりするので、変数に範囲を付けて使う。
- 乱数は (`--seed`, 始点の番号) で決まる列なので、同じ種なら並列の数・終わる順によらず同じ結果になる。
- 始点ごとの局所の最適化は並列に回す。進み具合は始点が終わるたびに、それまでの最良のメリットファンクションの値を出す。止めると新しい始点を
  始めず、そこまでの最良の解を返す（`stop` は `cancelled`）。光線が通らない始点（面に届かないなど）は数えて捨てる
  （`--stopped-as-vignetted` を付けると、ケラレたとみなして評価を続ける）。
- 結果は最良の解（`x`・`merit` とシステム）と、`global_search`: 回した始点の数 `ran`・捨てた数 `failed`・止めたので始めなかった始点の数
  `skipped`（`ran`・`failed` のどちらにも数えない）・最良の解の始点 `best_start`
  （0 は今の値）・残した解 `solutions`（良い順に `--keep` 個まで、デフォルト 5。変数の差がどれも目安の大きさの 1e-4 倍以下の解は同じ解として 1 つに）。
  `merit0` は今の値のメリットファンクション。
- 例（トリプレット A0 の曲率 6 つ、範囲 ±0.08）: 局所の最適化が RMS スポット 13.3 µm の谷に止まる始点から、始点 32 で 7.1 µm の谷を見つける。

```
lensbench optimize lens.zmx --var 1.c=-0.08:0.08 --var 2.c=-0.08:0.08 ... --starts 32 --seed 1 --stopped-as-vignetted
```

## Hammer

`--hammer`（serve・Python は `hammer: {...}`、Rust は `optim::hammer`）は、局所の最適化（`--starts` があれば大域の探索）の後に、
今の解の変数を大きく振っては減衰最小二乗で詰めることを繰り返し、メリットファンクションの良い解を残す（OpticStudio の Hammer に当たる）。
始点を独立に振る大域の探索と違い、良い解の近くを繰り返し探す。カタログ品の差し替えと組み合わせた探索は [レンズの差し替え](swap.md)の Hammer。

1. 試し 0: 今の値から局所の最適化。これが「今の解」と「最良の解」の始まり。
2. 1 回りに `--hammer-batch`（デフォルト 16）個の試しを作る。試しごとに変数を 1 つは必ず、残りはそれぞれ半分の確率で、±幅の中で一様に振り、
   局所の最適化で詰める（並列）。幅は、両側に範囲のある変数は 範囲 × `--spread`、それ以外は max(|値|, 種類ごとの目安の大きさ) × `--spread`
   （目安は[大域の探索](#大域の探索)と同じ）。範囲を出たら境界で折り返す。
3. 回りの最良の試しが今の解より良ければ今の解にする。悪くても確率 exp(−(悪くなった比) / 温度) で今の解にする（焼きなまし。温度は
   `--hammer-temperature`、デフォルト 0.05 から回りごとに 0.8 倍）。
4. 最良の解が良くならない回りでは幅を 0.7 倍にする（下限は `--spread` / 32）。`--hammer-patience`（デフォルト 6）回り続けて良くならなければ、
   最良の解へ戻り、幅と温度を初めに戻す。
5. `--hammer-rounds`（デフォルト 20）回りか `--hammer-seconds` 秒（回りの終わりで見る。0 は上限なし、どちらか 1 つは要る）で止める。
   GUI・serve では止めるまで回せる（回りの上限も時間の上限も 0。止める手段の無い CLI・Python では断る）。

- 乱数は (`--seed`, 回り, 試し) で決まり、回りの終わりで試しを番号の順にまとめるので、同じ種・同じ回りの数なら並列の数によらず
  同じ結果になる。時間で止めたときは、結果の `rounds` を `--hammer-rounds` にすれば同じ結果を再現できる。
- 進み具合は試しが終わるたびに、それまでの最良のメリットファンクションの値を出す。止めると新しい試しを始めず、そこまでの最良の解を返す
  （`stop` は `cancelled`。止めた回りの終えた試しも含む）。光線が通らない試しは数えて捨てる（`--stopped-as-vignetted` を付けると
  ケラレたとみなして続ける）。
- 結果の `hammer`: 終えた回りの数 `rounds`・回した試しの数 `tried`（試し 0 を含む）・捨てた数 `failed`・今の解を入れ替えた回りの数
  `accepted`・最良の解へ戻った数 `restarts`・最良の解の試し `best_trial`（0 は今の値から。回り g の k 番目（0 から）は (g − 1) × batch + k + 1）・
  最良のメリットファンクションの移り `history`（試し 0 と回りごと）・止まった理由 `end`（`rounds`・`time`・`cancelled`・`no_vars`）・経過 `elapsed` [s]・
  残した解 `solutions`（大域の探索と同じ形、`start` は試しの番号）。
- `--glass-surfaces` があれば、Hammer の後にガラスの置き換えを回す。
- 例（トリプレット A0 の曲率 6 つ、範囲 ±0.08、上の大域の探索と同じ始点）: 局所の最適化 13.3 µm、大域の探索（始点 33）7.13 µm に対し、
  同じ 33 回の局所の最適化を使う Hammer（4 回り × 8 試し）は 4.89 µm に届く。
  ただしこの 4.89 µm の解は焦点距離 869 mm・F/87 のほぼ屈折力の無いシステム（遅いのでスポットが小さい）。メリットファンクションにスポットしか無いと
  Hammer はこういう解も見つけるので、焦点距離などの拘束（`--term`）を入れて回す。
- OpticStudio 26.1 の Hammer との比べ（同じ始点で範囲なし、同じメリットファンクション（RMS スポット・重心・3 リング 6 アーム、lb の値は OS の √2 倍）、
  同じ PC の 4 コア）: OS の Hammer は 10〜120 s のどれも OS の局所の最適化の解（lb の単位で 12.49 µm）から下がらなかった。lb の局所の
  最適化は別の極小（13.27 µm）で止まるが、lb の Hammer は 10 s（26 回り）で OS と同じ極小（12.45 µm）に、60 s（143 回り）で上の
  4.89 µm の解に届いた。同じ曲率を OS で評価した値とは 0.3 % 以内で合う。OS の最適化ウィザードはデフォルトで軸対称を仮定し
  （Assume Axial Symmetry）、x 方向の視野があるシステムではメリットファンクションが正しくないので外して比べた。

```
lensbench optimize lens.zmx --var 1.c=-0.08:0.08 --var 2.c=-0.08:0.08 ... --hammer --hammer-rounds 4 --hammer-batch 8 --stopped-as-vignetted
```

## 非球面にする面の探索

`--best-asphere`（serve・Python は `best_asphere: {"surfaces": [], "terms": 2, "conic": true}`、GUI の「非球面にする面を探す」、
Rust は `optim::best_asphere`）は、すべての最適化（大域の探索・Hammer・ガラスの置き換え）の後に、候補の面を 1 つずつ偶数次非球面にして
最適化し、メリットファンクションの下がり方で面を並べる（OpticStudio の Find Best Asphere に当たる）。カタログ品で性能が足りないときに、どの面を
特注の非球面にすれば効くかの見当をつける。結果のシステムは変えない（選んだ面を非球面にして、`N.k`・`N.a4` … を変数に足して最適化し直す）。

- 候補の面は `--best-asphere-surfaces`（番号か名前。省けば、面 1 から像面の手前の、屈折するか反射する標準面・偶数次非球面のすべて。前後の媒質の
  主波長の屈折率が同じ面（空気の中の絞りなど）は除く）。
- 段: 段 0 はコーニックだけ、段 L はコーニックと r⁴ から r^(2L+2) までの L 個の係数（`--best-asphere-terms`、デフォルト 2 で r⁶ まで、最大 7）。
  `--best-asphere-no-conic` ならコーニックは変えず、段 1 から係数だけを足す。既に変数の係数は足さない。
- (面, 段) ごとに、今の変数に足した変数で、最適化の後の値から局所の最適化をする（並列、並列の数によらず同じ結果）。段を上げても
  局所の最適化の行き先が変わるので、メリットファンクションが下がるとは限らない。
- 結果の `best_asphere`: 球面のままのメリットファンクション `base_merit`・候補の面 `surfaces`・(面, 段) ごとの結果 `tries`（メリットファンクションの良い順、
  `surface`・`level`・`merit`・足した変数の名前と値 `added`・追跡できなかったときの理由 `note`）。GUI は面ごとの最良と変化の率を出す。
- 例（トリプレット A0 の曲率 6 つを変数に RMS スポットで最適化した 12.45 µm から、`terms` 2）: 面 1 が 9.43 µm で最良、続いて面 3
  （9.54）・7（10.24）・2（10.50）・6（10.61）・4（10.96）。
- `--stopped-as-vignetted` でも、球面のままのシステムで止まる光線が無ければ、(面, 段) の最適化は止まる光線をエラーとして回す（大きなコーニックで
  光線を面に届かなくし、ケラレたとみなしてメリットファンクションを下げる偽の解を選ばないため）。
- OpticStudio 26.1 の Find Best Asphere との比べ（上と同じシステムを OS で最適化した点から）: OS のツールはコーニックだけ（Conic）か、コーニックを 0 に
  固定して係数だけ（Polynomial）で、コーニックと係数を一緒に動かす段は無い。係数だけの段は `--best-asphere-no-conic` と面ごとに 1 % 以内で
  合い、並びも面 3・1・7・2・6・4 で同じ。コーニックと係数を一緒に動かす段は、OS で同じ手順を回したものと面 1・3・7・2・4 の値が 1 % 以内で
  合う。面 6 だけは OS がコーニック −660 の別の極小（lb は −1.4）に落ち、並びの 6 と 7 が入れ替わる。

非球面の作りやすさはメリットファンクションの項で入れる（片側の条件 `min`・`max` で）:

- 最適球からのずれの最大: `{"type": "bfs", "surf": 1, "q": "depth", "max": 0.05}`（削る深さ、レンズ単位）。RMS は `depth_rms`
- ずれの勾配の最大: `{"type": "bfs", "surf": 1, "q": "slope", "max": 0.01}`（面と最適球の dz/dr の差）
- 変曲点を作らない: `{"type": "local_curv", "surf": 1, "q": "inflection", "min": 0}`（断面の曲率の符号が変わらない）
- 曲率の大きさ（研磨の工具の半径など）: `{"type": "local_curv", "surf": 1, "q": "max", "max": 0.1}`

## ガラスの置き換え

`--glass-surfaces 1,3,6`（`L2:0` のような名前でも。serve・Python は `glass: {"surfaces": [1, 3, 6], ...}`、Rust は `lensbench_design::glass_sub`）は、
最適化（大域の探索・Hammer）の後に、並べた面のガラスをカタログの実在のガラスから選ぶ（OpticStudio のガラス置換、Hammer のガラスの入れ替えに当たる）。
最適化せずに近いガラスを並べて見るだけなら、解析 `glass-near`（同じ近さ。GUI では[近いガラスの候補](gui.md#近いガラスの候補)）を使う。

- 面ごとに、今の媒質の実効の nd・vd（d・F・C 線、システムの温度・気圧で）に近いガラスを `--glass-candidates`（デフォルト 8）個選び、
  それぞれに入れ替えたシステムで残りの変数を最適化し直して、メリットファンクションの最も良いガラスを残す。近さは (Δnd / `--glass-nd-step`)² +
  (Δvd / `--glass-vd-step`)²（デフォルト 0.01 と 1 で、nd の 0.01 を vd の 1 と同じに数える）。`--glass-dpgf-step` を与えれば (ΔPgF / 刻み)² も足す
  （今の媒質の ΔPgF はモデルガラスならその値、ガラスならカタログの値、候補はカタログの値。値が無ければ 0）。
  システムの波長がガラスの分散式の範囲の外になるガラスは候補にしない。
- 2 つの使い方を同じ設定で扱う:
  - **モデルガラスで設計してから実在のガラスへ寄せる**: モデルガラス（`"1.62,36"`）・屈折率だけの媒質・dn か disp が 0 でない面は、
    必ず候補のどれかに置き換える。モデルガラスの数 `N.nd`・`N.vd`・`N.dpgf` を変数にして最適化すれば、ガラスの nd・vd を動かす設計
    （OpticStudio のモデルガラスの変数）になる。`N.nd=1.45:1.95` のように、実在のガラスのある範囲を付けて使う。カタログのガラスの面では、
    屈折率のずれ `N.dn` と分散の変化 `N.disp` を変数にできる。置き換えた面のこれらの変数は以後の最適化から外し（結果の `x` では、
    モデルガラスの数は置き換えたガラスの値、dn・disp は 0）、dn・disp は 0 にする。
  - **実在のガラスを入れ替えて比べる**: ガラスの面は今のガラスも候補に入れ、メリットファンクションが良くなるときだけ入れ替える。
- 面を順に 1 つずつ置き換え（前の面の置き換えの結果から次を始める）、どの面も変わらなくなるまで `--glass-passes`（デフォルト 2）周まで繰り返す。
- 候補のカタログは `--glass-catalog SCHOTT`（複数可、`--glass-catalog SCHOTT,OHARA` のようにカンマでも並べられる。serve・Python は `catalogs`）。カタログは `--glass-dir`（serve は読込の
  `glass_dirs`）、`LENSBENCH_GLASSCAT`、同梱の SCHOTT・OHARA の順に探す。省けばシステムに読み込んだガラスから選ぶ。
- 候補の絞り込み（OpticStudio のガラス置換のテンプレートに当たる。serve・Python は同じ名前の鍵）:
  - `--glass-max-cost`（`max_cost`）: 相対価格の上限（AGF の OD の行の 1 番目）。
  - `--glass-max-cr`・`--glass-max-fr`・`--glass-max-sr`・`--glass-max-ar`・`--glass-max-pr`（`max_cr` …）: 耐候性・耐汚染性・耐酸性・
    耐アルカリ性・耐リン酸塩性の等級の上限（OD の 2〜6 番目）。
  - `--glass-status standard,preferred`（`status`）: 使ってよいカタログの状態（`standard` 標準・`preferred` 推奨・`obsolete` 廃止・
    `special` 特殊・`melt` 溶解。AGF の NM の行の 8 番目）。省けばすべて。
  - `--glass-exclude N-LASF9,F2@OHARA`（`exclude`）: 候補にしないガラス（大文字小文字は問わない。`名前@カタログ` ならそのカタログのものだけ）。
  - `--glass-exclude-incomplete`（`exclude_incomplete`）: 上限を入れた性質（上限 0 は除く）に値の無いガラスを除く（OpticStudio の
    Exclude Glasses With Incomplete Data）。OD の -1・OD の行が無いものに加え、相対価格・CR・SR・AR・PR の 0 も値なしとする（FR の 0 は
    等級。OpticStudio 2026 R1.01 と同じ）。
  - 絞り込みの欄を何も書かなければ、システムのガラス置換のテンプレート（`glass_template`、.zmx の GSTD）が使う設定ならそれを使う
    （確かめる性質・上限 0 より大きい上限・選んだ状態。溶解はテンプレートでは選べず除く。OpticStudio と同じ）。欄を 1 つでも書けば
    書いた欄だけ。
  - カタログに値の無い性質（OD の -1、OD の行が無い）・状態の無いガラスは、除く設定にしなければ、その上限・状態では除かない
    （OpticStudio のデフォルトと同じ）。同梱の SCHOTT・OHARA には
    価格・耐性・状態が無いので、絞り込むにはメーカーの AGF を使う。カタログで置き換えから除く印（NM の 7 番目、OpticStudio の
    Exclude Substitution）の付いたガラスは使わない。
  - 絞り込みに合わない今のガラスの面は、モデルガラスと同じく必ず置き換える。絞り込みに合うガラスが 1 つも無ければエラー。
- 状態で面の材料が状態によって違う（状態の表の材料の行、.zmx の GLSS）ときは、同じ材料の状態の組ごとに別々に置き換える
  （組ごとに目標の nd・vd を取り、その組の状態だけに入れる）。`changes` の `configs` が置き換えた状態（渡した状態の順で 1 から。`configs` に 2,3 を渡したなら 1 は .zmx のコンフィグ 2。すべての状態なら省く）。
- 結果の `glass`: 置き換えの記録 `changes`（面・前の材料・選んだガラス・前の実効の nd・vd・選んだガラスの nd・vd・置き換えた後のメリットファンクション）、
  面ごとの最後の材料 `materials`（最初の状態の材料）、最後の材料が状態で違う面の状態ごとの材料 `config_materials`、置き換えで 0 にした
  変数でない dn・disp とその前の値 `reset`、評価した候補の数 `tried`、置き換える前のメリットファンクション `merit_before`。
- serve の `apply` と GUI の「適用」は、置き換えた材料も当て、置き換えた面の dn・disp（変数でないものも）を 0 にする。
  serve の `apply` は、状態の表に面の材料の行があればその行の置き換えた状態の欄を書き換える（表の行が面の表の材料より先に効くため）。
  選んだガラスのカタログがシステムのガラスカタログに無いときは、serve は何も当てず `notes` に書く（先にカタログをシステムに足す）。
  GUI の「適用」は最初の状態の材料を当てる。
- 例（トリプレットのガラスをモデルガラス 1.64/58・1.60/38・1.64/58 にして最適化し、SCHOTT から選ぶ）: 凸の 2 枚は低分散の
  クラウン系、凹は高分散のフリント系のガラスになり、置き換えて最適化し直した RMS スポットはモデルガラスのときより小さくなった（9.9 → 5.3 µm）。

## メリットファンクションの項

`--term '{"type":"paraxial","q":"efl","target":50,"weight":10}'`（複数可）か `--terms 項の配列.json` でデフォルトのメリットファンクションに項を足す（`--merit none` なら足した項だけ）。種類:

- `spot`: アフォーカル像空間のシステムは解析のスポットと同じ角度
- `wavefront`
- `mtf`: `dir`: both（デフォルト、残差 2 つ）・tan・sag・avg（タンジェンシャルとサジタルの平均、MTFA）。`kind`: diffraction（デフォルト、回折 MTF）・square（矩形波の縞の応答。回折 MTF の奇数倍の周波数の級数 (4/π) Σ (−1)^k M((2k+1)ν)/(2k+1) を、使う波長の最大の遮断周波数まで足す。MSW*）・geometric（幾何 MTF、GMT*。`diff_limit`（デフォルト true）で視野・波長ごとの回折限界の MTF をかける）・huygens（像面の Huygens PSF の MTF、MTH*）
- `paraxial`: `q`: efl・pmag・enpp・epd・expp・expd・wfno・pwfn・isfn・pimh・totr・obsn・isna・amag・linv・petc・petz。値は System Data と同じ。efl・pimh は `wave` でその波長を主波長にした値、OpticStudio の EFFL・PIMH の Wave。amag（角倍率、AMAG）・linv（ラグランジュ不変量、絞りの後の n · 近軸主光線の勾配 · 近軸周辺光線の高さ、LINV）・petc（ペッツバール曲率 −n′ Σ (n′ − n) c / (n n′)、PETC）・petz（その逆数、PETZ）・wlen（波長 [µm]、WLEN。.zmx の Wave 0 は波長 1）は `wave` の波長で近軸光線を追う（入射瞳は主波長のまま）。ミラーのあるシステムの petc・petz と、絞りの前にミラーのあるシステムの linv は項のエラー（OpticStudio で確かめていない）
- `ray`: 1 本の実光線の面 `surf` のローカル座標での `q`: x・y・z・l・m・n、OpticStudio の REAX〜REAC 相当。`trax`・`tray`・`trar` は主波長の主光線からのずれ、TRAX・TRAY・TRAR。`anax`・`anay`・`anar` は方向余弦 l・m の主波長の主光線との差と √(Δl² + Δm²)、ANAX・ANAY・ANAR。`dxdx`・`dxdy`・`dydx`・`dydy` は交点 x・y の正規化瞳座標 px・py での微分（刻み 0.001 の中心差分）、DXDX〜DYDY。`fcgt`・`fcgs` は正規化瞳座標を y・x の向きに ±0.001 ずらした 2 本の光線が最も近づく点の、面からの z の距離（像面湾曲、FCGT・FCGS。OpticStudio は主光線と +0.001 の片側の差分で、ずらす向きが視野の向きと垂直でなければ 1e-4 ほど違う）。`opth` は面 `surf` までの光路長、OPTH。無限遠物体では同じ波長の主光線が面 1 を通る点を通り光線に垂直な面から測る。`gx`・`gy`・`gz`・`gl`・`gm`・`gn` はグローバル座標の交点と面の後の方向余弦、RAGX〜RAGC。`r` は交点の √(x² + y²)、REAR。`ang` は面の後の方向と z 軸の角 [rad]、RANG。`tanx`・`tany` は l/n・m/n、RETX・RETY。`nl`・`nm`・`nn` は交点での面の法線（−z 寄り）、RENA〜RENC。`aoi`・`aoe` は面の法線との入射角・射出角 [度]、RAID・RAED。`cosi`・`cose` はその cos、RAIN・RAEN。`to` を書くと面 `surf` から `to` まで: `opth` は面の間の光路長（PLEN。`surf` 0 は OPTH と同じ基準）、`aoi`・`aoe` は `min`・`max` と面ごとに比べてはみ出しを足す（MNRI・MXRI・MNRE・MXRE と同じ値）。`paraxial: true` は近軸光線（x・y を別々に近軸で追い、位置は頂点面、方向は勾配 (u_x, u_y, 1) の向き、法線はその位置での面の法線。`q` は x・y・z・l・m・n・r・nl・nm・nn・tanx・tany、PARX〜PATY。角度の視野の無限遠物体か物体高の視野）
- `opd`: 1 本の光線の OPD [波]、OPDC 相当
- `zernike`: 係数 [波]。`kind` のデフォルトは `fringe`（Zernike 係数の解析のデフォルトと同じ）。`standard` は同じ番号の項でも値が違うので、比べるときは種類をそろえる
- `coupling`: ファイバ結合効率
- `thickness`: 面 `surf` から `to` までの中心の厚みの和。OpticStudio の CTVA・TTHI、`min`・`max` で CTGT・CTLT。`edge: true` で縁の厚み（面と次の面の矢高を、それぞれの面の形が終わる半径（中心の合った円形の開口の面は開口の最大の半径、ほかはクリア半径。面の無い所（球の半径の外）までは伸びない。どちらもチップゾーンを足す）× `zone`（デフォルト 1）の高さで測る。`clear: true` はクリア半径 × `zone` で測る。`axis` は矢高を測る向き（面のローカル座標の `"+y"`（デフォルト）・`"+x"`・`"-y"`・`"-x"`）。ETVA・ETGT・ETLT（Mode 0・1、Code 0〜3））。`each` は和でなく面ごとに `min`・`max` と比べてはみ出しを足す（`all`・`air`・`glass` の面だけ。MNCT・MNCA・MNCG・MNET・MNEA・MNEG・MX* と同じ値）
- `calc`: `op`: sum・diff・prod・div・abs・sqrt（√|a|）・reci・max・min・qsum（√Σa²）・sin・cos・tan・asin・acos・atan（ラジアン）を、`args` の数か 1 つの値の項（weight・config・min・max は書かない）に。OpticStudio の SUMM・OSUM・DIFF・PROD・DIVI・ABSO・SQRT・RECI・MAXX・MINN・QSUM・SINE〜ATAN。0 で割る・asin や acos の定義域の外は項のエラー。OpticStudio は 0 で割ると 1e13 や 1e20 の値を返す
- `surface`: 面 `surf` の量 `q`: `curv` 曲率・`conic` コーニック・`sag` 点 (`x`, `y`) の矢高・`sagx`・`sagy` クリア半径での矢高・`thick` 点 (`x`, `y`) での次の面までの厚み・`total` 包む厚み（中心の厚み + max(0, 次の面の矢高) − min(0, 面の矢高)。矢高はそれぞれの面の形が終わる半径（中心の合った円形の開口の面は開口の最大の半径、ほかはクリア半径。面の無い所（球の半径の外）までは伸びない。どちらもチップゾーンを足す。その外で面は平ら）の点で、(`x`, `y`) は測る向き（デフォルト +y））・`total_clear` 矢高をクリア半径の点で測る `total`・`param` 面タイプのパラメータ（`param` に .zmx の PARM の番号。値を持たない番号は 0）・`diam` 直径・`mech_diam` レンズの直径（ガラスでつながる面の「縁 + チップゾーン」と固定した機械半径の最大の 2 倍。縁は円形の開口の面なら開口の最大の半径、ほかはクリア半径。無視した面は飛ばす。固定した機械半径が自動より小さければ使わない）・`gx`・`gy`・`gz` 頂点のグローバル座標・`ga`・`gb`・`gc` 面のローカル座標の z 軸のグローバル座標での向き・`nd`・`vd`・`dpgf`・`cost`・`tce` 面の後のガラスの d 線の屈折率・アッベ数（カタログの温度の分散式から）・ΔPgF・相対価格・熱膨張係数（カタログの ED・OD の行。空気は 0。カタログに価格の無いガラス（OD の最初の値が −1 など）はその値のまま）・`surf_tce` 面の熱膨張係数（レンズデータの TCE の列、.zmx の TCED。ガラスの面でも面の値で、設定しなければ 0。光線追跡には効かない。TCVA・TCGT・TCLT）・`power` 面のパワー (n′ − n) c・`ynip` 近軸周辺光線の y · n · i・`index` 面の後の屈折率（この 3 つは `wave` で波長を選ぶ。POWR・YNIP・INDX。ミラーの面の `power` と、その面までにミラーのある `ynip` は項のエラー）。OpticStudio の CVVA・COVA・SSAG・SAGX・SAGY・STHI・DMVA（Mode 1・0）・GLCX〜GLCZ・GLCA〜GLCC・GCOS・GTCE・TTVA（Code 0〜3 = +y・+x・−y・−x、Mode 0 は `total`・1 は `total_clear`）・PMVA、`min`・`max` で CVGT・CVLT・COGT・COLT・DMGT・DMLT・TTGT・TTLT・PMGT・PMLT。`to` を書くと面 `surf` から `to` までを面ごとに `min` か `max` と比べてはみ出しを足す（`semi`・`nd`・`vd`・`dpgf`・`cost`・`tce` だけ。ガラスの量はガラスの面だけ数える。値は目標 ± Σ はみ出しで、OpticStudio の MNSD・MXSD・MNIN・MXIN・MNAB・MXAB・MNPD・MXPD）。クリア半径を読む `diam`・`mech_diam`・`sagx`・`sagy`・`total`・`total_clear` と縁の厚み・体積の項があれば、自動のクリア半径を評価のたびに求め直す
- `volume`: 面 `surf` から `to`（デフォルト `surf`）の要素の体積 [cm³]。面 i の要素は面 i と i + 1 の間で、空気の間も含む。`mass: true` でガラスの要素だけの質量 [g]（密度はカタログの ED の行）。外径は 2 面の半径の大きい方（デフォルトはレンズの半径 = `mech_diam` の半分で、面は縁 + チップゾーンの外で縁の高さのまま平ら。縁は中心の合った円形の開口の面なら開口の最大の半径、ほかはクリア半径（球の半径で止まる）。`clear: true` は外径を縁の半径にし、チップゾーンを数えない）。自由曲面に接する要素も同じ円柱で数える（[OpticStudio との違い](os-diff.md)）。面のローカル座標で数値積分する。`cylinder: true` は要素の形でなく、面 `surf` から `to` + 1 を包む最小の円柱（長さは頂点の間の厚みの和、半径は面の半径の最大で、`clear: true` はクリア半径。矢高は入れない）の体積 [cm³]。OpticStudio の VOLU・TMAS（Mode 0・1）・CVOL（面 Surf1〜Surf2 は `surf` = Surf1、`to` = Surf2 − 1。値はレンズ単位³）。ミラーのあるシステムと、無視する面・座標ブレークに接する要素は項のエラー
- `tsag`: 面 `surf` のローカル座標の点 `point`（[x, y, z]、デフォルト 0）から、z 軸を `tilt`（x・y・z 軸まわりの角 [deg]、デフォルト 0。向きは Rz(−tz) Ry(−ty) Rx(−tx) ẑ で、tx が正なら +y へ、ty が正なら −x へ傾く）だけ回した向きに面まで測った距離 [レンズ単位]（面が向きの先なら正）。`flat: true` は機械半径が縁の半径（円形の開口があればその半径、無ければクリア半径）より大きい面を、縁の半径 + チップゾーンの外で縁の矢高のまま平らにする。OpticStudio の TSAG（Mode 0・1）。線が面に当たらなければ項のエラー（チルト 0 の線が球に当たらない点では OpticStudio は曲率半径を返す）
- `bfs`: 面 `surf` の y の向きの断面に、半径 `rmin`（デフォルト 0）から `rmax`（デフォルト 0 はクリア半径）でフィッティングした最適球の量 `q`: `curv` 曲率・`radius` 曲率半径（平面は 0。`min`・`max` では小さい値として効く）・`vertex` 球の頂点の z・`depth` 削る深さの最大・`volume` 削る体積 [レンズ単位³]・`slope` 面と球の勾配 dz/dr の差の最大・`depth_rms`・`slope_rms` 深さ・勾配の差の面積のウェイトの RMS。球は面の空気の側に置き（面の後がガラスなら前）、面との差が 0 以上で削る体積が最小になる曲率を 4001 点の台形で探す。OpticStudio の BFSD（Data 0〜7）。曲率は 1.6e-5、ほかの量は 2.7e-3 の相対差で合う
- `local_curv`: 面 `surf` の y の向きの断面の、半径 `rmin`（デフォルト 0）から `rmax`（デフォルト 0 はクリア半径）の局所の曲率 κ = z'' / (1 + z'²)^(3/2) [1/レンズ単位] の量 `q`: `min` 最小・`max` 最大・`inflection` 変曲点の印（κ に |κ| の最も大きい所の κ の符号を掛けた最小。0 以上なら範囲の中で曲率の符号が変わらない＝変曲点が無い）。2001 点で、z'' は勾配の中心差分。OpticStudio に同じ量の演算子は無い。非球面の作りやすさの項の書き方は[非球面にする面の探索](#非球面にする面の探索)
- `cardinal`: 面 `from` から `to`（デフォルトは面 1 から像面の手前の面まで）の近軸のシステムの量 `q`: `efl` 空気換算の焦点距離 1/パワー・`f_object`・`f_image` 媒質の中の焦点距離・`focal_*` 焦点・`principal_*` 主点・`anti_principal_*` 反主点・`nodal_*` 節点・`anti_nodal_*` 反節点（`*` は `object`・`image`。物体空間の点は面 `from` の頂点から、像空間の点は面 `to` の頂点から測る）。`wave` で波長。OpticStudio の CARD（Data 0〜11）・EFLX・EFLY。.zmx の EFLA は面 Surf と Surf + 1 が空気中の単レンズのときだけ読む（ほかは OpticStudio が 1e8 を返す）。X の向き（EFLX・CARD の Orientation 1）は回転対称のシステムだけ読む
- `dispersion`: 視野 `field`・正規化瞳 `px`・`py`（デフォルト 0）・中心波長 `wave`（デフォルトは主波長）の 1 本の光線の量 `q`: `phase_path`・`group_path` [mm]・`group_delay` [fs]・`gdd` [fs²]・`tod` [fs³]（解析 `dispersion` と同じ量。屈折率は真空に対する値、微分は分散式から）。2 本の光束の差は `diff` の項で（例: `{"type": "diff", "a": 1, "b": 2, "term": {"type": "dispersion", "q": "gdd", "field": 1}}`）。微分は差分
- `fnum`: 視野 `field`・波長 `wave` の実光線の F ナンバー 1/(n′(sin θ₊ + sin θ₋))。θ± は主光線と瞳の縁の 2 本の光線の像空間での角度で、`dir` が `tan`（デフォルト）なら瞳の y の縁 (0, ±1)、`sag` なら x の縁 (±1, 0)。OpticStudio の TFNO・SFNO
- `seidel`: 面 `surf`（0・省略は全部の面の和）のザイデル収差係数 [波]: `q` が `spha` W040 = S_I/8λ・`coma` W131 = S_II/2λ・`asti` W222 = S_III/2λ・`fcur` W220 = S_IV/4λ・`dist` W311 = S_V/2λ。近軸周辺光線と最大の視野へ合わせた近軸主光線から（主光線は主波長の入射瞳の中心を通す）。`wave` で波長。OpticStudio の SPHA・COMA・ASTI・FCUR・DIST（面の寄与）。不変量 H は物体空間の n (ū y − u ȳ) で、OpticStudio は絞りの n ū y を使うので、主波長でない FCUR・DIST は少し違う（Double Gauss で最大 0.9%）。標準面・偶数次非球面（r⁴ の項まで）だけ。ミラーのあるシステムはミラーの後ろの屈折率を負として同じ式で（OpticStudio と一致）
- `distortion`: 視野 `field`（デフォルトは正規化視野 [0, 1]）の主光線の像面の点 p と、基準の視野 `reference` から線形に予測した点の差 d: |d|（符号は、基準からの実際の変位が予測の変位より長ければ正、短ければ負（像が予測より内側）。近軸像高が負の倒立した像でも同じ）[レンズ単位] を `absolute: true` で、デフォルトは予測の変位の長さに対する %。予測は基準の視野の主光線の点 p_r + J (t − t_r) で、t は角度の視野なら各向きの角の tan、実像高（か、ほかの実主光線の条件）の視野ならその主光線の物体側の角の tan、ほかは視野の座標、J は基準の視野での ∂p/∂t（グリッド歪曲の A・B・C・D）。基準が省略・軸上の視野なら近軸主光線の倍率で予測する（回転対称なシステムだけ）。t の作り方は射影方式 `projection`（省略はシステムの設定、デフォルト `tan`）で変わり、`tan` でなければ、どの種類の視野でも主光線の物体側の角 θ から長さ h/f = g(θ) のベクトルにする（`theta` なら θ [rad]）。`peak: true` は軸上から `field` までの線を 100 等分した点の絶対値の最大、`calibrated_ftheta: true`（`projection` とは一緒に書けない）は y の向きの視野を 100 等分した角 θ の主光線の高さ y に原点を通る y = cθ を最小二乗で当てたずれの最大（|y − cθ|、% は |y − cθ| / |cθ|。角度の視野だけ）。`wave` で波長。`coef`（`a`〜`d`）は基準の視野での J の成分 [[a, b], [c, d]]（ABCD）。`abcd: [A, B, C, D]` は J の代わりに使う係数で、`component` が `x`・`y` なら差と予測の変位のその成分の絶対値で測る（符号は実際の変位の成分の絶対値が予測より大きければ正。デフォルト `radial`。DISA）。アフォーカル像空間では点を像空間の主光線の向きの tan（l/n・m/n）にする。.zmx には予測が f tan θ の項だけを書く。OpticStudio の DIST の Surf 0 と Absolute、DISG（Wave が負で長さ）、DIMX、DISC、ABCD、DISA。視野が実像高のシステムの途中の視野は OpticStudio と取り方が違う（[OpticStudio との違い](os-diff.md)）。Double Gauss 28 で 1e-10、アフォーカル像空間の倒立・正立の望遠鏡（OpticStudio 2026 R1.01）で 1e-8 で一致。
  DIST の Surf に像面などの番号を入れた行（Absolute なし）は Seidel の面の DIST で、OpticStudio のアフォーカル像空間のシステムでは行の並びで値が変わるので合わせていない
- `longitudinal`: 軸上の光線が光軸を横切る点の像面の頂点からの距離 [レンズ単位]。`zone` 0（デフォルト）は近軸周辺光線、0 < `zone` ≤ 1 は正規化瞳座標 (0, `zone`) の実光線。`wave` で波長、`wave2` があればその波長の距離 − `wave` の距離（軸上色収差）。OpticStudio の LONA・AXCL
- `lateral_color`: 最大の視野の近軸主光線の像面での高さの `wave2` − `wave` [レンズ単位]。OpticStudio の LACL（.zmx の行の波長のどちらかが 0 なら、最短と最長の波長の差。AXCL・SPCH も同じ）
- `semi`: 面 `surf` から `to`（デフォルト `surf`）のクリア半径を面ごとに `min` か `max` と比べ、はみ出しを足す。OpticStudio の MNSD・MXSD。自動のクリア半径は評価のたびに求め直す
- `energy`: 視野 `field`・波長 `wave`（省略はウェイトのある全波長）の包囲エネルギー。`size_at` は光量のその割合が入る大きさ [レンズ単位]、`fraction_at` はその大きさに入る光量の割合。`shape` は `circle`（デフォルト、半径）・`x`・`y`（帯の半幅）・`square`（正方形の半幅）、`center` は `chief`（デフォルト、主波長の主光線）・`centroid`・`vertex`（像面の原点）・`middle`（点の広がりの中心。geometric だけ）。`method` は `geometric`（デフォルト、瞳の `n` × `n`（デフォルト 256）の升の中心の光線。波長ごとの光量は波長のウェイト）・`fft`・`huygens`（像面の PSF の画素の光量を画素の中に一様に広げて数える）。`airy: true` は geometric の円で、点ごとに視野・波長ごとの回折限界のエアリー像の半径 r の円の割合をかける。OpticStudio の GENC・GENF・DENC・DENF
- `strehl`: FFT の PSF のピークの、無収差の PSF のピークに対する比。`wave` 省略は多色。STRH
- `param`: システムのパラメータ `name`（変数と同じ書き方: `6.t`・`3.c`・`wave1`・`aper` など）の、項の状態 `config` のシステムでの値。.zmx の MCOV・MCOG・MCOL は状態の表の行 Op# のパラメータの状態 Cfg# の項にする（行は THIC・SDIA・CRVT・CONN・PRAM・WAVE・WLWT・PRWV・APER・XFIE・YFIE・FLWT・FVDX・FVDY・FVCX・FVCY・FVAN・FTAN・SATP・STPS・IGNR・APMX・APMN・APDX・APDY・APTP・CBDX〜CBTZ・CBOR・CADX〜CATZ・CAOR・MIND・MABB・MDPG・TCEX・MCSD・CHZN・CROR・CRSR・CSP1・CSP2・TSP1〜TSP3・PSP1〜PSP3・TEMP・PRES・AFOC・APDT・APDF・RAAM・OPDR・PSHX〜PSCY・GPIU・GPJX・GPJY・GPPX・GPPY）。エクスポートはしない
- `spread`: 1 つの値の項 `term`（weight・config・min・max は書かない）の、問題のすべての状態での値の最大 − 最小。`max` を付けた厚みの項の `spread` は OpticStudio の ZTHI（Surf2 が像面なら像面の手前まで）。微分は差分で、変数ごとにすべての状態のシステムをずらす
- `diff`: 1 つの値の項 `term` の、状態 `a` の値 − 状態 `b` の値（`a`・`b` は 1 始まりの状態の番号、`target` は省略で 0）。光束の間の光路長の差（`term` に `{"type": "ray", "q": "opth", ...}`）など。微分は差分で、変数ごとにすべての状態のシステムをずらす
- `illum`: 視野 `field`・波長 `wave`（デフォルトは主波長）の主光線が像面に当たる点に届く光の、像空間の向きの射影立体角 Ωp から。`q` が `relative` なら軸上の視野に対する相対照度（RELI）、`fno` なら実効 F ナンバー 1/(2 √(Ωp n′² / π))（EFNO）。像点に入る向きを先に決めて光線を解き、主光線の向きから瞳の縁までの範囲の、像面の接平面への成分の面積を Ωp にする（その外でもう一度瞳を通る光は数えない）。瞳のアポダイゼーションがあれば光の量 A² のウェイトを掛けて積分する（OpticStudio の RELI・EFNO は A⁴ に当たる）。ケラレ係数は使わず、面の開口でケラレる向きは、ケラレる境目を縁にする。`n` は縁の点の数（デフォルト 128）。アフォーカルのシステムは項のエラー
- `comment`: `text` の文だけのコメントの行。OpticStudio の BLNK。項の並びを読むときに飛ばし（エラーの「term N」の番号は数える）、.zmx にエクスポートすると BLNK の行になる

視野・波長は 1 始まり（視野は `[hx, hy]` も可）、目標 `target` のデフォルトは 0（MTF・結合効率は 1）。目標が 1 つの値の項（mtf の tan・sag・avg、paraxial・ray・opd・zernike・coupling・energy・strehl・illum など）は `target` の代わりに片側の条件 `min`（値 ≥ min なら残差 0）・`max`（値 ≤ max なら残差 0）を書ける。キーの一覧は `lensbench_design::merit`、スキーマは [terms](schema/terms.schema.json)（種類ごとに使えるキーだけを受け、知らないキーはエラー）。結果の `terms` に足した項の前後の値。

- 光線（z を除く）・OPD の項はスポット・波面と同じく解析的に微分し、近軸量・Zernike・結合効率は差分。
- Zernike の項は `fit` 項でフィッティングした係数（デフォルトは `term` と 37 の大きい方。グリッドの上の最小二乗ではフィッティングする項の数で低い次の係数が動くので、デフォルトは項を多くとった値に寄せる）。OpticStudio 26.1 の ZERN は Fringe がいつも 37 項、Standard が隣り合う ZERN の行（Term のほかが同じ）の一番大きい Term と 11 の大きい方でフィッティングする。`--zmx-merit` で読んだ ZERN の行は `fit` をそれに合わせるので OpticStudio と同じ値になる（Double Gauss 28 の視野 2 の Standard Z11 は 11 項で 0.04221、37 項で 0.04100 波）。

## .zmx のメリットファンクション

- .zmx のメリットファンクション: `--zmx-merit` で .zmx に保存したメリットファンクション（面の後の行）を項にして使う（`--merit` のデフォルトのメリットファンクションは足さない。`--term`・`--terms` の項はその後に足す）。
- 写すオペランドは EFFL・ENPP・EPDI・EXPD・EXPP・ISFN・ISNA・PIMH・PMAG・WFNO・OBSN・TOTR（波長は主波長だけ）・WLEN、RSCE・RSCH・RWCE・RWCH（目標 0 だけ）、 OPDC、ZERN（Fringe・Standard）、MTFT・MTFS・MTFA（FFT の変調）・MSWT・MSWS・MSWA・GMTT・GMTS・GMTA・MTHT・MTHS・MTHA（Grid 0・1 を同じ量として読み、Data Type 0 だけ）、GENC・GENF・DENC・DENF（大きさは µm を mm に）・STRH・RELI・EFNO（標本は読まず lensbench のデフォルト）、TCVA・TCGT・TCLT、MCOV・MCOG・MCOL、ZTHI、TSAG・BFSD、REAX〜REAC、CENX・CENY（像面）、面の量（CVGT〜COVA・DMGT〜DMVA・SAGX・SAGY・SSAG・STHI・GLCX〜GLCZ。192 行で相対 1.8e-15 一致）、厚み（CTGT・CTLT・CTVA・TTHI・ETGT・ETLT・ETVA と範囲の境界 MNCT〜MNEG。Double Gauss 28 の 943 行で 6e-14 mm 一致。物体面からの TTHI と Surf1 > Surf2 の範囲は飛ばす）、計算の行（SUMM・OSUM・DIFF・PROD・DIVI・ABSO・SQRT・RECI・CONS・MAXX・MINN・QSUM・SINE〜ATAN・OPVA を `calc` の項に、ABGT・ABLT は abs の `calc` の項の `min`・`max` に。参照する行は引数に入れ子にし、行の番号 0 は行 1、範囲の外・後ろの行・BLNK は 0 と OpticStudio に合わせる。片側の条件の行（CTGT・OPGT など）を参照する行と、レンズ単位が mm でない .zmx の計算の行は飛ばす）と、それらを参照する OPGT・OPLT （`min`・`max`）。
- CONF n の後の行はコンフィグ n の項で、使うコンフィグをまとめて最適化する。
- ウェイト 0 の行は飛ばし、写せない行・負のウェイト（OpticStudio のラグランジュの拘束）は行の番号つきの警告にして残りで最適化する。
  その行の構成（CONF）のシステムで計算できない行（視野が角度でないときの DISC、
  回転対称でないシステムの軸上を基準にした歪曲と SPHA〜DIST、ミラーのあるシステムの PETZ・PETC など）も同じ。
- 長さの目標はレンズ単位から mm に直す。
- RSCE・RSCH・RWCE・RWCH は `quadrature: "opticstudio"` の項にし、瞳の求積を OpticStudio 26.1 と同じにする（腕 2·Ring 本を 90° 回して置く。Double Gauss 28 の Ring 2〜6・6 視野・各波長で 1e-10 で一致。Ring 1 の Hx = 0 の RSCE だけは数 % 違う（OpticStudio 2026 R1.01 はこのときだけ重心を引かず、RSCH と同じ値を返す。Hx を 1e-6 ずらすと重心を引いた値になる）。アフォーカル系のちょうど軸上の RSCE も OpticStudio だけ別の計算で Ring ごとに値が揃わない（Hy を 1e-4 ずらすと Ring 3〜6 が揃い lensbench と一致）。どちらも OpticStudio 側の例外の扱いと見て、lensbench は合わせない。多色の RWCE は波長ごとのチルトの除き方が違い、Ring 2 以上で 1.4e-5、Ring 1 では大きく違う。OpticStudio の RSCE などは面の開口でケラレさせないが、lensbench の項はケラレた光線を除く。ケラレのあるシステムでは値が違う）。
- RSRE・RSRH・RWRE・RWRH（目標 0 だけ）は `quadrature: "grid"` の項（`n` は 2·Samp）にし、Double Gauss 28 などで 1e-11 で一致する（Hx ≠ 0 の視野の RSRH と、多色の RWRE の軸外 1e-5 は違う。前者は読むと警告を出す。OpticStudio 2026 R1.01 の RSRH はグリッドの Px > 0 の半分の瞳だけで計算していて（左右対称を仮定した近道）、x にずれた視野では対称でなくなるので値が狂う。回転対称のシステムで視野 (0.6, 0)・(0, 0.6)・(−0.6, 0) が 0.00797・0.00699・0.00585 と違い、瞳全体なら 0.00724 で lensbench と同じ。lensbench は合わせない）。
- TRAI は面 `surf` の `trar`、ANAX〜ANAR・DXDX〜DYDY は像面の `anax`〜`dydy`（Wave 0 の ANAX・ANAY は OpticStudio では 0 だが、主波長として読み、警告を出す）、SPCH は帯 Zone と帯 0 の `longitudinal` の差の `calc` の項にする。
- DIMX・DISG・DISC・ABCD・DISA は `distortion` の `peak`・`reference`・`calibrated_ftheta`・`coef`・`abcd` の項、BSER は軸上の視野の像面の `r` を近軸の `efl` で割る `calc` の項、FCGS・FCGT は像面の `fcgs`・`fcgt` にする（DISG の Px・Py は OpticStudio でも値を変えないので読まない）。
- 像の質の行は OpticStudio の標本を上げると lensbench の値に近づく（Double Gauss 28 の 3 視野・3 波長と多色で、MTF* は Samp 6 で 3.1e-4、MSW* は Samp 5 で 1.8e-3（標本を 1 段上げるごとに差が半分）、GMT* は 1.2e-4、STRH は OpticStudio が Samp 4 でもまだ動いていて 6e-3、RELI は 1e-5〜1.8e-4、EFNO は OpticStudio の標本の 1/Samp の誤差を外挿して 3.6e-5、GENC・GENF は 1.5e-3）。
- `--out` の .zmx には STRH を Samp 5、RELI・EFNO を Samp 100 で書く（それでも OpticStudio の EFNO は 1/Samp の誤差で 0.5% ほど違う）。
- MTH* は OpticStudio の Samp 1〜3 の値が大きくずれる（像のグリッドが小さい）ので、lensbench の回折 MTF との差（8.6e-3）で確かめた。
- DENC・DENF は OpticStudio が主光線に垂直な面で測り、lensbench は像面で測るので軸外で違う（視野 3 で 1.2%。主光線に垂直な面の PSF で計算すると 3e-3〜6.2e-3 で一致）。
- 原点が基準の GENC・GENF（Refp 2）は OpticStudio の値が 0.6% 大きいが、OpticStudio 2026 R1.01 では像の広がりが 11 µm のシステムで Frac を動かすと値が約 240 µm の幅で変わり、GENF が 1 を超える（最大 1.108）ので、OpticStudio 側の不具合と見て合わせない（読むと警告を出す）。
- XENC・XENF・MECS などの MEC*・ERFP は読まない。
- 行の流れを変える行も OpticStudio 26.1 の実測どおりに読む: ENDX の後の行は項にしない。
- GOTO n は自分の行から行 n の手前までを飛ばす（n が自分の行以下なら何も飛ばさない）。
- FDMO は FDRE（または最後）まで、視野の番号で指す行の視野を Hx・Hy（正規化視野）に変える（Hx・Hy を直接書いた行は変えない。ケラレ係数は使わず、0 でなければ警告を出す）。
- lensbench の項のデフォルト（`quadrature: "lensbench"`、腕 4·rings + 2 本）は少ない rings でも収束に近く、Ring が小さいと OpticStudio の値と違う（DG28 の RSCH の Ring 2 で 14%）。
- メリットファンクションの Wizard の行（DMFS の後の「Operands for field N.」の OPDX・TRAR・TRAC・TRAD・TRAE・TRCX・TRCY）は、状態・視野ごとにまとめてスポット・波面の項 1 つ（x+y の行は `axis` が x と y の 2 つ）にし、ウェイトを行のウェイトの和にする。
- 瞳の点は DMFS の次の BLNK の設定文から、GQ は `quadrature: "opticstudio"` と `arms` （腕を 0° から等間隔に）、RA n × n は `quadrature: "grid"` と `n`（n × n の升の中心で瞳の中の点を等しいウェイトで）。
- Ignore Lateral Color（PRIM の行）は波長ごとの単色の項にする。
- 境界の行（MNCA など）も項にするので、メリットファンクションの値は OpticStudio と同じになる（DG28 の Wizard の 7 つの .zmx で、スポットは 3e-13、多色の波面は 7.7e-6。Wizard の設定は .zmx にこの文しか残らない）。
- Assume Axial Symmetry の Wizard は瞳の半分だけの行を並べるが、項は瞳全体の点を使う（回転対称なシステムでは同じ値）。
- PTV など RMS でない Wizard の行は 1 行ずつ読む。
- MTF の標本は渡さず、 lensbench が収束する求積点の数を選ぶ。
- `--out` の .zmx には、読んだメリットファンクションの行（写せなかった行も含めそのまま）と、 `--term`・`--terms` の項を写した行を面の後に書く（OpticStudio で開くとメリットファンクションに入る）。
- 項を写せないもの（coupling・plugin・名前で指定した zplm・pwfn、正規化視野で書いた mtf・zernike・centroid）は警告にして書かない。
- `min`・`max` はウェイト 0 の行とそれを参照する OPGT・OPLT の 2 行に、MTF の both は MTFT・MTFS の 2 行にする。
- 読んだ .zmx のレンズ単位が mm でなければ読んだ行は書かない（警告を出す）。
- 読めなかった行は番号を保つため BLNK にして元の文字をコメントに残す。
- 状態が 2 つ以上のときは状態 1 のシステムを書き、状態の表は読んだ値のまま（表を書けないシステムでは状態 2 以降の行を書かない）。
- 近軸量の行の波長は主波長の番号で書く。
- Rust は `lensbench_formats::zmx::merit`（行）、`lensbench_design::merit_zmx`（項と行の写し）、 `lensbench_formats::zmx_write::save_with_merit`。

## 自前の項（Python・ZPL マクロ・プラグイン）

- Python で定義する項（UDOP 相当）: `System.optimize(vars, merit=None, terms=[{"type": "user", "fn": f}])`。`f(systems)` は
  System の list を受け取り、システムごとの残差を (システムの数, 残差の数) の配列で返す。差分のヤコビアンではずらしたシステムをまとめて
  1 回で渡す。`"jac": g`（`g(system, names)` が (残差の数, 変数の数) を返す）を与えると微分はそれを使う。
  `merit_jacobian` も `terms=` を受け付ける（Gauss–Newton などを自前で回す使い方）。Rust は `optim::UserTerm`。
- ZPL マクロの項（ZPLM 相当）: `{"type": "zplm", "macro": 17, "data": 0, "target": 0}` は ZPL17.ZPL を走らせ、
  `OPTRETURN 0, 値` の値 − target を残差にする（`macro` は名前でも、`file` で .ZPL のパスでも）。マクロはシステムを読む関数・命令
  （CURV・THIC・RAYTRACE・RAYX など、Macro Solve と同じ解釈系）と、項の `hx`・`hy`・`px`・`py` を返す PVHX()・PVHY()・
  PVPX()・PVPY() を使える。探す順は `file`、`macro_dirs`、システムに読み込んだマクロ、LENSBENCH_MACROS、今のフォルダ。serve を `--root`・`--allow-remote` で
  起動したときは、`file`・`macro_dirs` も `--root` の下だけで、LENSBENCH_MACROS・今のフォルダは探さない。JSON で書けるので
  CLI・serve・GUI（最適化・公差のパネル）・Python のどこでも使える。止まったときなどは OpticStudio 26.1.1 の実測に合わせる:
  `OPTRETURN data` を呼ばなかった番号は 0、範囲外の RAYTRACE はそこで黙って終わりそれまでの値、実行時のエラー（未定義の変数など）・
  値が有限でないときは評価できない（OpticStudio はメリットファンクションの全体を 9.0E+09 にする。公差では失敗の試行）。lensbench が対応していない
  命令・関数と文法のエラーはエラーにする（OpticStudio は知らない命令で黙って止まり、文法のエラーでは何も走らせず 0）。
- プラグインの項: `{"type": "plugin", "name": "rms", "field": 1, "output": "wfe", "args": {"rings": 4}, "target": 0}` は
  登録したプラグイン（同梱の解析、非公開版や Python で足した分）にシステムを渡し、出力 `output` の配列（`index` でその要素だけ）
  − target を残差にする。`args` は設定、`inputs` は入力の配列（`field` は `inputs` の field の略）。残差の数は読込のときに 1 回評価して決める。

## 例

カタログレンズ 3 枚の組（examples/projects/P9_catalog_three.json）の 2 つの空気間隔を RMS スポットで最適化する。

システム:

{{#include gen/sys-P9.md}}

{{#include gen/optimize.md}}
