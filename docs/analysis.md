# 解析（MTF・PSF・RMS・収差図）

CLI の MTF・PSF・RMS のまわりの解析と収差図（GUI の解析のパネル・Python・serve の `analyze` も同じ計算と引数）。
スポット・波面・Zernike などほかの解析の引数は [CLI のリファレンス](reference/cli.md)。

## 回折 MTF

`mtf` は回折 MTF（変調度、タンジェンシャル・サジタル）。`--wave` を省くと多色（波長のウェイトで平均）、`--freqs` を省くと 0 から遮断周波数の
0.95 倍までの 21 点（遮断周波数は計算した波長の値、多色は主波長。結果の `cutoff` は `tangential`・`sagittal`）。瞳関数の自己相関を、ずらした 2 つの瞳の重なりで直接求積する（OPD は瞳のグリッドを 1 度追跡して補間）。求積の点の数は
OPD の勾配から自動で決める（`--n` で指定も可）。タンジェンシャル・サジタルの向きは `--axes`: `field`（デフォルト）はタンジェンシャルが視野の向き（物理のタンジェンシャル面）、`pupil` はタンジェンシャルが瞳の y・サジタルが x
（OpticStudio の FFT MTF と同じ）。違うのは x の成分のある視野と、像面を z まわりに回したシステムだけで、OpticStudio と比べるときは `--axes pupil`
（`mtf-focus`・`mtf-field`・`geo-mtf`・`huygens-mtf` も同じ）。`field` の向きは像と一緒に回るので、像面を z まわりに回しても値は変わらない。
`pupil` は、回折 MTF では瞳の y・x のまま（回しても変わらない）、`geo-mtf`・`huygens-mtf` では像面の局所の y・x になる（どれも OpticStudio と同じ）。
`--polarization` でコーティングの透過とフレネル損失を瞳の振幅に入れる（システムの入射偏光 `input_pol`（デフォルトは偏光なし、.zmx の POLS）とシステムのコーティングを使う。OpticStudio の Use Polarization に当たる。
`psf`・`huygens-mtf` も）。システムのコーティングの注意（登録したコーティングの一覧のコーティングがコーティングファイルの同じ名前のコーティングより先に使われた、など）は結果の `warnings` に入る
（`relative-illumination` の `--polarization`・`ghost`・`interference` の `--polarized`・serve の `plugin` も同じ。GUI は結果の上に出す）。瞳のアポダイゼーションは常に入る
（ほかの解析でのウェイトの決まりと入らない値は[波面の RMS とアポダイゼーション](#波面の-rms-とアポダイゼーション)）。照合は `crates/lensbench-verify/src/mtf_refs.rs`（OpticStudio の FFT MTF の sampling 512・256 と 24 本で 3e-4〜2e-3）。
`--each-wave` で多色に加えて波長ごとの MTF（`waves`）も出す（波長ごとの計算を使い回すので別々に求めるより約 2 倍速い。図は視野ごとのグラフに分け、多色と波長ごとの線を描く）。
`--method fft` は瞳関数（直径 512〜4096 点のグリッド）の自己相関を FFT で全周波数まとめて求める: 時間が周波数の数によらないので、
周波数が多いとき（目安 100 点超）や収差の大きいシステムで速い。求積との差は 24 本で 1e-4 以下（`examples/mtf_fft.rs`）。
`--n` を省いて自動で決めた求積の点の数が 1024 を超えるシステム（収差が大きいシステム。E0・E1 の軸外）で、周波数が 8 個以上のときは、
デフォルトでも FFT に切り替える（E1 のデフォルトの 21 点で約 1.8 倍速い。周波数が少ないときは求積の方が速い）。切り替えずに求積で求めるときは `--method interp`、求積点の OPD をすべて直接追跡して確かめるときは `--method direct`。
時間は `examples/mtf_bench.rs`（全視野、多色＋各波長、21 点）。

使った瞳の標本の数は結果に入る: `mtf`・`huygens-mtf` は視野ごとの `pupil`（`mtf` は求積の点の数の目安 `n` の波長の最大、
`huygens-mtf` は瞳のグリッドの一辺）、`psf` は `sampling` の `pupil`。自動で決めた数は位相を細かく標本化するので、収差の大きいシステムでは
OpticStudio のデフォルト（32〜64）よりずっと大きく、時間がかかる。自動の数が大きいとき（`mtf` の `n` が 512 以上、FFT の `psf` のグリッドが
1024 以上、`huygens-mtf`・Huygens の `psf` のグリッドが上限の 256）は `warnings` に 1 行の注意（最大の数とその視野）を出す。
`--n`・`--pupil` で小さく指定すると速くなるが、位相の標本が足りないと値が変わる（`psf` は位相差の注意が出る）。
`mtf` の `--n-max` は自動の数の上限で、波面の勾配がそれより多くを求める視野だけ上限の数で求め、注意を出す（`--n` を書けば使わない）。
GUI の回折 MTF のパネルは、点数も上限も書かなければ上限 256 で求める（収差の大きい途中のシステムを開いた直後に、自動の数が数千になって
数十秒かからないように。サンプルの C0・C1・Z1〜Z3 も止まるが、半分の点数との差が 0.03 未満なので弱い注意）。CLI・Python・serve のデフォルトは上限なし。上限で止めた視野は半分の点数でも求め、
注意に両者の MTF の差（誤差のおおよその目安）を添える。
像面のセンサの画素の MTF をかける `--pixel-mtf` は `project-file.md` の「光源と検出器のセンサ（光量の通し計算）」の節。
FFT の `psf`・`encircled`・`line-spread`・`image-sim` は、瞳のグリッドが 256 を超えるとき、瞳の OPD を粗いグリッド（一辺 64 区間から）の
追跡と 6 点補間で求める（`mtf` の補間と同じ仕組み。区間の中点で直接追った OPD との差が 1e-6 波以下になるまでグリッドを細かくし、
差がそれを超える区間とケラレの縁の標本は直接追う）。瞳のグリッドの半分より細かいグリッドが要る視野と、グリッドを細かくしても差が
ほとんど縮まない視野（絞りの一部に光が届かず、届く縁で OPD が急に変わる視野など）は、補間をやめて全部追う。Grid Sag の面・Fresnel・GRIN・ユーザー定義の面、円形遮蔽・スパイダーの開口のあるシステムも
全部追う。全部追った値と比べるときは `--exact-pupil`（Rust は
`lensbench_core::par::with_exact_pupil`）。
計算中は視野 × 波長ごとの進み具合と残りの見込み（その実行の速さから）を、コマンドラインは標準エラーが端末のとき 1 秒を過ぎてから 1 行に
書き換えて出し（終われば消す。`--json`・リダイレクトでは出さない）、GUI は結果のパネルのスピナーの横に出す。
自動のグリッドで求め直すと（`psf`・`huygens-mtf`）全体の数がその分増える。

## MTF のまわりの解析

既存の MTF・スポット・波面との突き合わせは `tests/mtf_family.rs`、OpticStudio との照合は下の最後の項:

- `mtf-focus`（Through Focus MTF 相当）: 像面を `--range` の ±範囲で `--points` 点ずらした回折 MTF。ずらしは光の進む向きに
  正で、像面の手前の面の厚みを変える（厚みのソルブは解き直さない）。`color-focus`・`rms --vs focus`・`bokeh --shift`・`iris-table` も同じ向き。
  OpticStudio の Through Focus MTF・RMS vs Focus は座標の +z が正なので、ミラーが奇数枚のシステムでは符号が逆（[OpticStudio との違い](os-diff.md)）。
- `mtf-field`（MTF vs Field 相当）: 正規化視野 0〜1 を `--points` 点（`--axis y`・`x`）。OpticStudio と同じくケラレ係数は使わない（`rms --vs field` も）。
- `mtf-focus`・`mtf-field` の `--method`: `fft`（デフォルト、上の回折 MTF）・`huygens`（各点で `huygens-mtf` と同じ計算。`--pupil`・`--image`・`--pixel`。
  Huygens Through Focus MTF・Huygens MTF vs Field 相当）・`geometric`（各点で `geo-mtf` と同じ計算。`--n` は瞳の求積の点の数の目安でデフォルト 128、
  `--diff-limit` で回折限界をかける。Geometric Through Focus MTF・Geometric MTF vs Field 相当）。ずらし 0・視野 0 の点の値はそれぞれの解析と同じ。
  Python は `System.mtf_focus(method="geometric", ...)`。
  OpticStudio との照合（`crates/lensbench-analysis/tests/mtf_combo_refs.rs`、幾何だけ）: OpticStudio の幾何 MTF のタンジェンシャル・サジタルは瞳の y・x の向き
  （`--axes pupil` で合う）。MTF vs Field は FieldDensity 点で求めて 3 次スプラインで補った曲線なので、同じ点（`--points`）で比べると 2e-3。
  ピントを大きく外して光線の点がほぼ一様な円板になると、幾何 MTF は 0 を通るが OpticStudio は 0 まで下がらない（lensbench は瞳のガウス求積で n によらない）。
- `mtf-map`（FFT・Geometric MTF Map 相当）: 視野の値で中心 0・全幅 `--width-x`・`--width-y`（省けば最大の視野の半径の 0.7 倍、OpticStudio と同じ）の
  `--nx` × `--ny` 点の視野のグリッドで、`--freqs` のタンジェンシャル・サジタルの MTF（`maps[].tangential[iy][ix]`、行は y の小さい方から、列は x の小さい方から）。
  `--method` は `mtf-field` と同じ（fft・huygens・geometric）。ケラレ係数は使わない（MTF vs Field と同じ）。OpticStudio の Geometric MTF Map は
  回折限界を常にかける（設定に無い）ので、合わせるなら `--method geometric --diff-limit`。照合（`tests/mtf_combo_refs.rs`、`--axes pupil`）は 1e-3。
- `surface-mtf`（FFT・Huygens Surface MTF 相当）: FFT PSF（瞳のグリッド `--pupil`、像のグリッドはその 2 倍・デフォルトの間隔なので 1 周期ぶんで、OTF は瞳の
  自己相関そのもの）の 2 次元の DFT を 0 周波数で 1 にした OTF。`--method huygens` は像面の上の Huygens PSF（`--pupil`、像のグリッド `--image`（デフォルト 128）・
  間隔 `--pixel`（デフォルトは像面の上で 1 / (2 × 遮断周波数)））の DFT で、周波数の刻みは 1 / (image × pixel)、軸上の x・y の断面は `huygens-mtf` と同じ値。
  `--part modulus|real|imaginary|phase`（OpticStudio の MTF の Type。位相の単位は `--phase-unit deg|rad`、デフォルトは度）、`--plane image|chief`（method fft だけ。chief は主光線に垂直な面、OpticStudio と同じ）、
  `--max-freq` で残す周波数を切る。値は `surfaces[].values[iy][ix]`（周波数 `fy[iy]`・`fx[ix]`）、位相の基準は PSF のグリッドの中心（主波長の主光線の像点）。
  OpticStudio との違い（`tests/mtf_combo_refs.rs`）: OpticStudio は 0 周波数の値が 1 にならない（0.98〜0.995）。y に傾いた視野の y の周波数の目盛りは、
  OpticStudio 自身の FFT MTF のタンジェンシャルと比べると像面の上の周波数 f の値が f cos θ′ の所に出る（θ′ は像空間の主光線と像面の法線の角）。lensbench の
  `--plane chief` は主光線に垂直な面の周波数 f / cos θ′ で、`mtf` のタンジェンシャルと 1e-3 で合う（目盛りは合わせていない）。目盛りを読み替えると、形は軸上・
  y に傾いた視野の x・y の断面とも 2e-3〜1e-2 で合う。
- `mtf-focus`・`mtf-field`・`mtf-map` の `--polarization`（method fft）: `mtf` と同じくコーティングの透過とフレネル損失を瞳の振幅に入れる（点ごとに求める）。
- `mtf`・`mtf-focus`・`mtf-field` の `--part modulus|real|imaginary|phase`（method fft、OpticStudio の MTF の Type）: 複素 OTF（PSF の変換
  ∫ I exp(−2πi f x)、0 周波数で 1）の絶対値・実部・虚部・位相。位相の単位は `--phase-unit deg|rad`（デフォルトは度、OpticStudio と同じ。結果の
  `phase_unit` に書く）。位相の基準は各波長の主光線の像点（多色は波長ごとの OTF をウェイトで足した物）。
  軸上と、y だけの視野のサジタルは虚部 0。照合（`tests/mtf_type_refs.rs`）は OpticStudio の FFT MTF・FFT Through Focus MTF の Real・Imaginary と 4e-3
  （符号も同じ）、Phase は度で、許容差は 4e-3 / 絶対値 [rad] を度にした値。OpticStudio の FFT MTF vs Field には Type が無い。
- `mtf --part square`（OpticStudio の FFT MTF の Type Square Wave）: 矩形波の縞（バーチャート）の応答。正弦波の MTF の Coltman の級数
  (4/π) Σ (−1)^((k−1)/2) M(k f)/k（奇数 k、使う波長の最大の遮断周波数まで）で、級数の k f の MTF も求めるので周波数の数の分だけ遅い。
  OpticStudio と A0・D0 の全視野で 4e-3。`mtf-focus`・`mtf-field`・`huygens-mtf` には無い（OpticStudio にも無い）。
- `mtf --show-diff-limit`（OpticStudio の Show Diffraction Limit）: 結果に `diffraction_limit`（最初の視野の周波数で、タンジェンシャル・サジタル）を足す。
  収差のない円形の瞳の MTF を軸上の遮断周波数で（多色は波長のウェイトで平均、`--part square` なら矩形波）。GUI は灰色の線で重ねる。
  OpticStudio の曲線は解析式より最大 2.7e-3 低い（A0・D0 で同じ形。瞳の標本化によるとみているが、確かめていない）。OpticStudio でも
  FFT MTF にしか無い（Huygens MTF・スルーフォーカス・MTF vs Field には無い）。
- `geo-mtf`・`rms`・`rms-map` と、`mtf-focus`・`mtf-field`・`mtf-map` の method huygens・geometric の `--polarization`: コーティングの透過とフレネル損失を入れる
  （幾何 MTF とスポットは光線のウェイトに透過の強度、波面は瞳の振幅、Huygens は瞳の振幅。多色の波長の取り分は透過した光量の割合。ただし
  RMS の波面は光線を瞳の振幅で重み付けするのに合わせ、波長の取り分も振幅の透過率の平均）。OpticStudio の
  Use Polarization と、コーティングの無い A0 で幾何 MTF 2e-3（偏光あり・なしの差は 5e-4）、RMS のスポット 2e-4・波面 1e-4（最大に対する比）で合う。
- `mtf-field`・`rms`・`field-curvature` など視野を振る解析の `--axis` は `y`・`x` に加えて `-y`・`-x`（OpticStudio の Minus Y・Minus X の走査）。
- `rms-map`（RMS Field Map 相当）: 同じ視野のグリッド（デフォルトの全幅は最大の視野の半径の √2 倍、視野の円に内接する正方形）の `rms` の値
  （`spot`・`wfe`・`strehl` の地図）。`--reference`・`--rings`・`--field-wave` は `rms` と同じ。照合は最大に対して 1e-3。
  GUI はどちらも色の図（MTF は 0〜1）。
- `iris-table`（絞りごとの性能）: F 値 × 像高の値を 1 枚の表にする。各列は、その F 値まで絞ったシステム（[使い方](cli.md)の「絞りの位置」と同じで、
  レンズの径は開放のまま）の `mtf-field`・`rms`・`relative-illumination` の値そのもの。
  - `--f-numbers 1.4,2,2.8`（省くと開放と、その後の整数段 5 つ）、`--points`（像高の刻み）、`--axis`
  - `--quantity mtf`（デフォルト。`values` はタンジェンシャルとサジタルの低い方で、両方の値も `tangential`・`sagittal` に出す）・`spot`（RMS スポット半径）・
    `illumination`（相対照度）
  - 周波数は `--freq` [cycles/mm]。像面にセンサつきの検出器があれば、省くとナイキスト周波数の半分（`--nyquist 0.25` のように比でも決められる）。
    センサも無ければ、開放の回折の遮断周波数の 1/10
  - 像面の位置 `--focus`: `image`（今の位置）・`open`（開放で中心がいちばん良くなる位置に固定。絞ってもピントを動かさない撮り方）・
    `each`（F 値ごとに中心がいちばん良くなる位置）。球面収差のあるレンズは絞るとピントの位置が動くので、どれを選ぶかで値が大きく変わる。
    いちばん良い位置は、`mtf` ではその周波数の中心の MTF が最大の所、ほかは中心の RMS スポットが最小の所
  - 列ごとに、使った像面のずらし `shift`、その F 値でいちばん良い位置 `best_shift`、開放からの焦点移動 `focus_movement`（どれも光の進む向きに正）と、
    使える像高 `usable_percent`（中心から、値がしきい値 `--threshold` を満たし続ける範囲。境目は隣の点と直線でつなぐ。`mtf` のデフォルトは 0.5）を出す
  - 絞った列で周波数が遮断周波数に近いか超えていて、像面を動かしても MTF に山が無ければ、`best_shift`・`focus_movement` は出さず（null）、注意を出す。`--focus` でその位置に合わせる列は、像面を RMS スポットが最小の位置に置く
  - `--at iris=4` と一緒に使うと、その F 値を開放とみなして始まる
- `rms`（RMS vs Field・Focus・Wavelength 相当）: `--vs field|focus|wavelength`。量はスポット半径（`spot`・`spot_x`・`spot_y`）、
  波面収差 `wfe` [波]、ストレール比の近似 `strehl` = exp(−(2π wfe)²)。`--reference centroid`（スポットは重心、波面はピストンとチルトを除く）か
  `chief`（スポットは主光線、波面はピストンだけ除く）。瞳はガウス求積（`--rings`）。波面は各波長の主光線を基準にし、多色は
  分散とストレール比を波長のウェイトで平均（全波長に共通のチルトのフィッティングも、同じウェイト）。`wavelength` はシステムの波長の最小〜最大を単色で（その波長をウェイト 0 で足す。主波長・視野は変えない）。
  `--field-wave`（Python は `field_wave=True`）で、単色の `field`・`wavelength` の掃引の実像高（と条件で定める視野）の視野を解析の波長の主光線で
  解く（OpticStudio の単色の RMS vs Field・vs Wavelength と同じ。デフォルトはスポット・演算子・多色と同じく主波長で解く）。
- `psf`（FFT PSF 相当）: MTF と同じ瞳関数を行列の DFT で、像面のグリッドへ（デフォルト）。`--plane chief` で主光線に垂直な面のグリッドへ（OpticStudio の FFT PSF と同じ。斜めの視野では像面上より 1/cos 細かい）。強度は収差のない同じ瞳の PSF の中心を 1 とする
  （ピークがストレール比の目安）。像のグリッドの間隔はデフォルトで 1 / (2 × 遮断周波数)（多色は最も短い波長）、グリッドの幅は瞳の標本の
  周期（デフォルトの間隔なら `--image` ≤ 2 × `--pupil`）まで。
- `geo-mtf`（Geometric MTF 相当）: 像面の光線の位置の分布の特性関数（多色は全波長の光線をまとめて）。`--diff-limit` で回折限界の MTF をかける。
- `psf --huygens`・`huygens-mtf`（Huygens PSF・Huygens MTF 相当）: 射出瞳の参照球の各点を 2 次波源とし、像面（チルト・曲率込み）の
  グリッドの各点まで距離どおりに足す（瞳から像への写像を近似しない）。座標は像面のローカル座標、MTF の周波数も像面の上。傾いた像面・収差の大きいシステム・
  斜めの視野向け。MTF はどの向きでも PSF のグリッドの調和周波数の値を補間するので、グリッドが PSF を覆いきれないと低周波が下がる（`--image`・`--pixel` で広げる）。
  覆いきれないときは `psf --huygens` と同じ注意（グリッドに入った光の割合）が `warnings` に出る（`surface-mtf` の `--method huygens` も。掃引の
  `mtf-focus`・`mtf-field`・`mtf-map` は、当てはまる点の数といちばん悪い点を 1 行で）。このときの値は目安で、グリッドの大きさで変わる。
  `huygens-mtf --part real|imaginary|phase`（`--phase-unit` は `mtf` と同じ）: Huygens PSF の複素 OTF。位相の基準は像のグリッドの中心
  （主波長の主光線の像点）。OpticStudio 2026 R1 の Huygens MTF の Type は Modulation だけなので照合は無く、A0 の斜めの視野で回折 MTF の
  `--part` と実部 8e-3・虚部 2e-3 で合うことを確かめている（`tests/mtf_type_refs.rs`）。
  OpticStudio の Huygens PSF とは瞳 256 で D0 3e-3・A0 2e-2（OS は瞳の標本を増やすほど lensbench に近づく）、像の間隔を固めた Huygens MTF とは 3e-3
  （`tests/huygens_refs`、許容差と理由は `crates/lensbench-analysis/tests/huygens_refs.rs`）。OS の自動の Huygens MTF は像のグリッドが狭く、低周波が高く出る。収差の大きいシステムでは値そのものが変わる: C0 の視野 4・主波長の瞳 256・像 128 で、OS の自動の間隔 0.19 µm（グリッドの幅 25 µm）は PSF（直径約 1 mm）の中心の平らな所しか見ず、67 c/mm が 0.18 になる（幅 25 µm の開口の変換の形）。グリッドが PSF を覆う設定（瞳 512・像 256・間隔 4 µm、瞳 1024・像 512・間隔 3 µm）では OS も 0.001 以下で、lensbench の Huygens MTF・FFT MTF・幾何 MTF（いずれも 0.001 以下）と合う（OpticStudio 26.1 で実測）。
  デフォルトは速い近似（像のグリッドの区画ごとに瞳の各標本の位相と振幅を 2 次式で近似し、区画は位相の差が 1e-6 rad 以下になる大きさを自動で選ぶ。
  強度は厳密な和と収差のない中心の値の 1e-7 倍程度で合う）。厳密な和は `--exact`（数倍遅い）。
  GPU（Vulkan・DX12・Metal）があれば、近似の代わりに GPU で全部の点を単精度で足す（`--device auto`、デフォルト。位相が大きくならない書き方で、
  強度は厳密な和と 5e-7 倍程度で合う。RTX 3060 で CPU のデフォルトの 10 倍以上速い）。ただし GPU をまだ起動していない（1 回きりの CLI の初回など）ときは、起動（アダプタを探してシェーダーを組む。RTX 3060 で約 0.65 秒）に見合う大きさの和だけ GPU で足し、小さい和は CPU で足す（CPU の時間を光源の数 × 像の点の数から見積もり、0.7 秒を超えるなら GPU。8 コアの PC の C0 ではデフォルトの像 128 は CPU、像 512 は GPU）。GUI・serve で一度 GPU を使った後は、小さい和も GPU。CPU で動くアダプタ（WARP・llvmpipe）と、macOS 以外の内蔵 GPU（Intel UHD 630 で CPU のデフォルトと同じかそれより遅い）は使わない（`--device gpu` なら使う）。
  `--device cpu` で CPU に固定、`--device gpu` は CPU で動くアダプタでも GPU の経路を使う（照合用。使えなければ CPU で計算して `warnings` に書く）。
  `--exact` はいつも CPU。バックエンドは環境変数 `WGPU_BACKEND`（`vulkan`・`dx12`・`metal`）で選べる（`WGPU_POWER_PREF=low` にすると外付けの GPU より内蔵の GPU を選ぶ。内蔵は `auto` では使わないので `--device gpu` と合わせる）。Web 版は CPU だけ。
  結果の `device` に和を計算した装置（`cpu` か `gpu: アダプタの名前`、Python の dict も同じ鍵、GUI はカードの「…」の計算時間の横）を出す。
  `--device auto` で使う GPU は `lensbench devices` で確かめられる（`gpu` が null なら CPU で計算する）。
  `--device auto` では、同じシステム・同じ設定でも、プロセスがもう GPU を起動したか（GUI・serve で前に GPU を使ったか）で CPU と GPU の
  どちらで足すかが変わり、単精度の差で強度が 1e-7 倍程度違うことがある。結果をビットでそろえたいとき（照合・比べる試験）は
  `--device cpu` に固定する。
- 光線が主光線の像点から射出瞳までの距離より遠くを通り、OPD の参照球に届かない点（像面が焦点から大きく外れたシステム）は、波面とストレール比だけを
  空にして `warnings` に理由を残す。OPD を使うほかの解析（波面・Zernike・MTF・PSF など）と最適化の項はエラーになる。平行光を出すシステムは像空間をアフォーカルにする。
- 横軸のある点で計算できない（瞳の縁がケラレるなど）ときはその点を空（NaN）にして `warnings` に理由を残す。
- OpticStudio 26.1 との照合は `tests/refs/<システム>/mtf_family.json`・`psf_os.npz`（24 本、許容差と理由は `crates/lensbench-verify/src/mtf_refs.rs`）。
- Python は `System.mtf`（`method="fft"`・`each_wave=True`・`axes=`・`polarization=`）・`mtf_focus`・`mtf_field`・`rms`（`vs=`）・`psf`（`huygens=True`）・`geo_mtf`・`huygens_mtf`（設定と結果は CLI と同じ）。

## 包囲エネルギー・線像と縁像

- `encircled`（Diffraction・Geometric Encircled Energy 相当）: 円（`--shape circle`、デフォルト）・帯（`x`・`y`、OpticStudio の X Only・Y Only）・
  正方形（`square`、Ensquared）の中の光量の割合を、大きさ（円は半径、ほかは半幅）0〜`--max` の `--points` 点で。
  中心は `--center chief`（主波長の主光線、デフォルト）・`centroid`（光量の重心）・`vertex`（像面の原点）。
  - `--method fft`（デフォルト）は像面の上の FFT PSF（`psf` と同じ `--pupil`・`--image`・`--pixel`・`--polarization`）、`huygens` は Huygens PSF。
    PSF のグリッドの各升の光量は升の中に一様に広げて数え（升より細かい大きさでも曲線は連続）、グリッドの外の光も全光量に入る
    （グリッドが PSF を覆いきれないと曲線は 1 に届かない。`--image`・`--pixel` で広げる）。`--image`・`--pixel` を両方省くと、
    まずデフォルトの PSF（128、間隔 1/(2×遮断周波数)）で広がりを見て、`--max`（省けば光量の 95 % の半径の 2 倍）を覆う 4 倍細かい
    グリッド（huygens は 2 倍、128〜1024 点、huygens は 256 点まで）で求め直す。デフォルトの PSF のグリッドに光の 98 % が入らない
    とき（収差が大きい）は、広がりを幾何のスポット（99 % を含む半径の 1.2 倍に回折の裾としてデフォルトの間隔の 10 倍を足す）で決め、
    間隔はデフォルトのまま（強度の標本化には足りる）グリッドを広げる。
    そのグリッドに huygens は 256、fft は 2048 を超える瞳のグリッドが要る（グリッドの幅が瞳の標本の周期に収まらない。スポットが回折よりずっと広い）
    視野は、幾何のスポット（`--n`）で数えて `warnings` に 1 行出す（瞳のグリッドが上限を超えると huygens は 1 視野に何分もかかり、fft はメモリを
    使い切る。回折の寄与は小さく、例えば P1_tilted の視野 1 で今までの Huygens と半径 1 mm で約 2 % の差）。PSF で求めるには `--image`・`--pixel` を与える（`--pupil` だけを与えてもグリッドは自動なので幾何に替わる）。
  - `--method geometric` は瞳の `--n` × `--n` のグリッドの升の中心の光線の像面の点（多色は波長のウェイトで）。`--airy` で波長ごとに
    同じ形のエアリー像の割合をかける（OpticStudio の Multiply by Diffraction Limit。かけ算なので畳み込みとは違う近似）。帯・正方形の
    エアリー像の割合は円の割合を境界までの距離で角に平均した式（メリットファンクションの `energy` の項と同じ計算）。
  - `--max` を省くと、幾何はいちばん遠い光線まで、fft・huygens は光量の 90 % を含む大きさの 2 倍（PSF のグリッドの中まで）。
  - `--diff-limit` で回折限界の曲線 `diff_limit` を足す: 同じ瞳（視野ごとの瞳の形・ケラレ・アポダイゼーション・遮蔽はそのまま）で
    光路差を 0 にした FFT PSF の、その主光線を中心にした割合（多色は波長のウェイトで）。中心遮蔽やケラレのある瞳でもその瞳の回折限界になる。
    回折限界の PSF のグリッドは中心からデフォルトの間隔の 48 倍（エアリー半径の約 20 倍）までで、それより大きい所はエアリー像の裾
    （1 から欠ける分が大きさに反比例）で延ばす（収差の大きいシステムで曲線の範囲が広くても瞳の標本の周期を超えない）。
  - OpticStudio との違い（`crates/lensbench-analysis/tests/energy_refs.rs`）: OpticStudio の FFT の PSF・線像は主光線に垂直な面の上なので、
    傾いた視野では像面の上の lensbench と位置の目盛りが cos 分違う。OpticStudio の線像の「X」は X に平行な線（y の向きの分布）で、lensbench の
    `lsf_y`・`esf_y` に当たる。OpticStudio の幾何の包囲エネルギーは刻みの数個分より小さい所を均す。Multiply by Diffraction Limit は
    OpticStudio では円だけに効く（帯・正方形では黙って効かない）が、lensbench は形ごとの式でかける。
  - メリットファンクションの項 `energy`（1 点の値）と同じ部品（`crates/lensbench-analysis/src/energy.rs`）で求める。
- `line-spread`（FFT・Geometric Line/Edge Spread 相当）: x・y の線像（`lsf_x`・`lsf_y`、光量を他方の向きに積分した密度。全光量で積分が 1、
  単位は 1/レンズ単位）と縁像（`esf_x`・`esf_y`、各位置より − の側の光量の割合）を、原点（`--center`）から ±`--max` の `--points` 点で。
  fft・huygens は PSF のグリッドの列（行）の和を升の間で直線に補い（縁像は升の中に一様に広げる）、グリッドの外の光は縁像の両側に半分ずつ。
  geometric は位置の間の箱に入る光線の数（線像）と位置以下の光線の数（縁像）。GUI は線像を視野ごとの最大で 1 にして描く。
- Python は `System.encircled(...)`・`System.line_spread(...)`（設定と結果は CLI と同じ）。

## 色つきの点像と断面

波長ごとの光を、波長の色とウェイトで 1 枚に重ねる。色のにじみ（倍率色収差・軸上色収差・色コマ）を見た目で確かめる図で、OpticStudio に同じ物は無い。

- `color-psf`: 視野ごとの白い点の像。`--method fft`（デフォルト、回折 PSF）か `geometric`（光線の密度。瞳の光線 `--rays` 本）。図の広さは全視野で同じ `--half`
  （省くと、光線の 95 % が入る半径の 1.2 倍に回折の広がりを足して切り上げた値）、画素は一辺 2 × `--cells` + 1。中心は主波長の主光線の像点なので、倍率色収差はそのまま
  位置のずれに出る。`fft` でも、光線の届く範囲が PSF のグリッド（一辺 512 点まで）に入りきらない波長が 1 つでもある視野は、全部の波長を光線の密度で求めて注意を出す
  （グリッドの大きさは波長で違うので、切れたまま重ねると実物に無い色が付くため）。結果の `rows[].waves` に、波長ごとの重心のずれ `dx`・`dy` と重心からの RMS 半径（光線）、`inside` に図に入った光の割合。
- `color-focus`: 像面を ±`--range`（`--points` 点、`mtf-focus` と同じ向き）ずらし、そこに届く光を 1 方向に足して図の 1 列にした、スルーフォーカスの断面。縦は `--across y`
  （デフォルト）か `x` で、主波長の主光線から測る。くびれの位置が色ごとに違えば軸上色収差、色が上下に分かれれば倍率色収差。点線と `rows[].waves` は、波長ごとの RMS
  スポット半径が最小になるずらし `best_focus` とその半径。`--range` を省くと、どの波長の最良の像面も入り、焦点深度の数倍まで見える範囲にする。
  - `--method geometric`（デフォルト）は光線の密度。像面が平らなら光線を 1 回だけ追い、同じ物体の点から出た光線をまっすぐ伸ばす。`fft` はずらしごとの回折 PSF で、
    範囲が焦点深度よりずっと広いと時間がかかる（12 枚のレンズの 4 視野・5 波長・81 点で 1 分ほど。`--points` か `--range` を減らす）。視野を像高で決めるシステムでは、
    `mtf-focus` と同じく、ずらした像面の上の像高で主光線を決め直す。
- 波長の色は、CIE 1931 の等色関数の近似式（Wyman ほか 2013）から直線の sRGB にし、色域の外は白を足して中に入れる。明るさは波長のウェイトだけで決め、視感度は掛けない
  （ウェイトを視感度に合わせたシステムで二重に掛けないため）。**全部の波長が同じ所に来る光が白になるように**チャンネルごとに合わせるので、色収差の無い像は白い。
  1 波長だけ・赤だけのように白に合わせられないときは、波長の色のまま。0.38〜0.78 µm の外の波長があれば、短い側を青・長い側を赤にした仮の色にして `warnings` に出す。
- 図は、いちばん明るい所を白にして値の 1/`--gamma` 乗で見せる（デフォルト 2.2）。結果の `image` は R・G・B の直線の明るさ（最大が 1、行 0 が上）で、`peak` が 1 に当たる光の割合。
- `--waves 1,3` で使う波長を選べる。アフォーカル像空間では使えない。

## ボケの図

`bokeh` は、焦点の外れた白い点の像を、手前・奥（横）× 視野（縦）に同じ縮尺で並べる。色の重ね方と明るさの見せ方は「色つきの点像と断面」と同じ。

- 焦点の外し方は次のどちらか。どちらも、レンズと像面（ピント）は文書のまま動かさない。
  - `--distance 1000,10000`: 物体の距離（面 1 から、面 0 の厚みと同じ測り方）。`--infinity` で無限遠の点も足す。点は、視野の主波長の主光線の上に置く（だから像面の
    同じ所にボケが来る）。絞りの大きさとレンズのクリア半径は元のまま。ケラレ係数も元の視野の値のままなので、近い物体で口径食が変わる分まで見るには、レンズに開口を置く
  - `--shift -0.5,0.5`: 像面のずらし（光の進む向きに正。+ は奥の点のボケに当たる）
  - どれも省くと、ボケの直径が像高の 4 % とその半分になるずらしを、手前と奥で 2 つずつ選ぶ
- 絞りは今の位置で計算する。`--at iris=4` で絞ったボケが見られる。
- 数値（結果の `rows[].discs`）: `rms` は重心からの RMS 半径（全部の波長を合わせた光）、`edge` は縁の明るさ / 中心の明るさ（面積あたりの光。輪郭までの 80〜97 % と 40 % まで。
  一様なら 1、輪が出るボケは 1 より大きく、縁の溶けるボケは 1 より小さい）、`roundness` はいちばん狭い差し渡し / いちばん広い差し渡し（円は 1、口径食のレモン形は 1 より小さい）。
  `edge` と `roundness` は波長ごとに求めて光の取り分で平均する。焦点の近くでは円の形にならないので、ボケが収差より十分に大きい所で読む。
- 光は光線の密度（1 波長あたり `--rays` 本）で、縁の回折のしまや、研磨の跡・非球面の輪のような面の細かい凹凸は入らない。

## カメラ内補正の後の性能

`camera-correction` は、歪曲・倍率色収差・周辺光量をカメラの中で補正した後の MTF・像高・残る色のずれ・雑音の目安を、正規化視野 0〜1 で出す。図は補正の前と後を並べる。
回転対称なシステムだけ。

- **位置の補正**: カメラが直せるのは、色のチャンネル（R・G・B）ごとの画像の引き伸ばしだけ。波長は `--split 0.5,0.6`（µm、青と緑・緑と赤の境）で分け、チャンネルの高さは
  その中の波長の主光線のウェイト平均にする。**1 つのチャンネルの中の色のずれは残る**（`lateral_color` の `after`）。
  - デフォルトは、計算した収差をそのまま打ち消す理想の補正。直さないものは `--distortion=false`・`--lateral-color=false`・`--vignetting=false` で外し、直す割合は `--amount 0.5` で選ぶ。
    歪曲の無い高さは `field-curvature` の歪曲の理想の像高と同じ（近軸の倍率と射影方式。`--projection` で替えられ、省くとシステムの設定）
  - `--green k1,k2,…`（`--red`・`--blue` は省くと緑と同じ）で多項式を与えると、代わりに r (1 + k1 ρ² + k2 ρ⁴ + …)、ρ = r / 最大の像高、に引き伸ばす
- **MTF**: `--freqs` は補正した画像の周波数。J 倍に伸びた所の周波数 ν は、センサの上では J ν だったので、波長ごとの OTF をそこで読み、チャンネルごとにずらした位置を入れて
  足す（タンジェンシャルは半径の向き、サジタルは円周の向きの倍率。`stretch_radial`・`stretch_around`）。点像の広がりの中では引き伸ばしを一様とみなす。補正をしなければ `mtf-field` と同じ値
  （視野のケラレ係数を使わないのも同じ）。光がすべてケラレる視野は値なしにして、注意を出す。
- **周辺光量と雑音**: `illumination` は `relative-illumination` と同じ値 E と、補正の後。`gain` は補正のゲイン（E の −`amount` 乗）、`gain_stops` はその段数。`noise` は、補正した画像の
  光のゆらぎの雑音が中心の何倍か（ゲイン × √E）。センサの読み出しの雑音のように光によらない雑音は `gain` 倍になる。
- 画素の補間・デモザイク・シャープ処理によるぼけや雑音の変化は入らない。
- 画像で見るには `image-sim` に `--correct-distortion`・`--correct-lateral-color`・`--correct-vignetting` を付ける（割合は `--correct-amount`、歪曲を直した後の射影方式は `--correct-projection`）。補正の前と後の像を並べ、`--save` は後の像を書く。
  チャンネルごとに、補正の後の画素の位置から像面の位置を求めて 3 次の補間で読むので、画素の補間によるぼけがわずかに入る。画素の数と大きさは変えない。倍率色収差は RGB の画像だけ。
  像に写っていないものは直さずに注意を出す: 視野が実像高のシステムの歪曲、`--aberrations none`（点像の広がりを入れない）の倍率色収差、`--relative-illumination=false` の周辺光量。

## 収差図

OpticStudio の収差図に当たる解析。どれもメリットファンクションの演算子と同じ計算から作るので、図の値は演算子の値と同じ
（`crates/lensbench-optim/tests/aber_figs.rs`）。`--wave` を省くと波長ごとに全波長（重み付きの多色ではない）。

- `ray-fan`（Ray Fan 相当）: 視野・波長ごとに、瞳の y 軸に沿った光線の像面の y（タンジェンシャル ey 対 Py）と x 軸に沿った光線の x（サジタル ex 対 Px）の、
  主波長の主光線との差（TRAY・TRAX）。`--rays n` で瞳の片側 n 本（-1〜1 の 2n+1 点、デフォルト 20）。ケラレた光線は null（図では線を切る）。
  アフォーカル像空間では向きの角度の差。
- `opd-fan`（OPD Fan 相当）: 同じ並びの光路差 [波]。参照球の中心は主波長の主光線、光路の基準は各波長の主光線（OPDC、波面図の基準と同じ）。
- `pupil-fan`（Pupil Aberration Fan 相当）: 同じ並びの瞳座標の近軸の入射瞳へエイミングなしで向けた実光線が絞りの面を通る点の y（タンジェンシャル）・x（サジタル）を、
  近軸の点（瞳座標 × 主波長の近軸の絞りの半径）から実の点を引いた、絞りの半径に対する %。システムのエイミングは使わない（使うと実光線が近軸の点を
  通って 0 になる）。絞りまでにケラレた光線は null。
- `field-curvature`（Field Curvature/Distortion 相当）: 正規化視野 0〜1 を `--points` 点（`--axis y`・`x`）で、主光線の近くの光線のタンジェンシャル・サジタルの焦点の
  像面からの z（FCGT・FCGS: 瞳を ±0.001 ずらした 2 本の光線が最も近づく z）と、実主光線の歪曲 %。歪曲の理想の像高は、
  近軸の倍率 f と射影方式から出す。射影方式はシステムの設定（[プロジェクトファイル](project-file.md)の `projection`。デフォルトは f tan θ で、軸上を基準にした DISG と同じ）で、
  `--projection` で `tan`・`theta`（f θ）・`equisolid`・`stereographic`・`sin` に替えられる（視野の種類によらない。係数・表の方式はシステムの設定で使う）。使った方式は図の見出しと結果の `projection` に出る。
  f tan θ でない方式の理想の像高と、視野が実像高（か、ほかの実主光線の条件）のときの理想の像高は、その主光線の物体側の角から作るので、同じ主光線を角度の視野で書いたのと同じ値になる。ケラレ係数は使わない（OpticStudio と同じ）。
  OpticStudio の図のタンジェンシャルの焦点は主光線と +0.001 の片側の差分で、lensbench は ±0.001 の中心差分なので、軸外で 1e-4 mm ほど違う（サジタルは一致）。
  `max_distortion` は絶対値が最大の歪曲を符号つき（たる形は負）で返す。物体が無限遠で像面が近軸の焦点に無いと、基準の倍率は焦点距離でなく
  今の像面での近軸主光線の倍率になるので、両方の値を `scale`（`used`・`focal_length`）と図の注に出す（`grid-distortion` も同じ）。
  アフォーカル像空間では焦点を視度（`unit` が `diopters`。焦点までの主光線に沿った距離 z / cos θ' [m] の逆数で、像面の前の虚の焦点は負）、
  歪曲を主光線の向きの tan（l/n・m/n）と近軸の角倍率 × tan θ（`theta` は × θ。ほかの方式は使えない）の差で出す（OpticStudio と同じ）。
- `longitudinal`（Longitudinal Aberration 相当）: 正規化瞳の高さ 0〜1 を `--points` 帯で、軸上の光線が光軸を横切る点の像面の頂点からの距離（LONA。像面の局所の z に正で、
  ミラーが奇数枚のシステムでは光の進む向きと逆。視度は光の進む向きに正。
  帯 0 は近軸周辺光線。OpticStudio の図の瞳 0 の行は近軸ではなく瞳 0.005 ほどの実光線なので、そこだけ 1e-5 mm ほど違う）。
  アフォーカル像空間では、その距離 [m] の逆数の視度（`unit` が `diopters`。像面の前の虚の焦点は負、軸と平行に出る光は 0）。帯 0 は `focal-shift`・`field-curvature` の軸上と同じ値になる。OpticStudio 26.1 の無焦点の Longitudinal Aberration は、同じ近軸の焦点を像面湾曲・色の焦点ずれとは別の値で出す（試験の望遠鏡の主波長で像面湾曲 −10.83 D に対し縦収差 +8.67 D）ので、それには合わせない。
- `lateral-color`（Lateral Color 相当）: 正規化視野 0〜1 を `--points` 点で、各波長の実主光線の像高（像の上の視野の向きの成分。像が光軸まわりに回るシステムでは、向きも一緒に回る）の主波長からの差と、
  主波長の Airy 半径 1.22 λ F/#（作動 F 値）。主光線はケラレ係数をかけた瞳の中心（OpticStudio と同じ）。視野の端での値は近軸の LACL に近い（LACL は近軸主光線）。
- `focal-shift`（Chromatic Focal Shift 相当）: `--min`〜`--max` [µm]（省くとシステムの最短・最長の波長）の `--points` 個の波長で、近軸焦点の
  主波長の近軸焦点からのずれ（光の進む向きに正。帯 0 の LONA の差、AXCL と同じで、ミラーが奇数枚なら長さの符号だけ逆）。ずれの最大の幅 `range` と回折限界の焦点深度 4 n′ λ (F/#)²（n′ は像空間の屈折率、F/# は作動 F 値）も出す。
  アフォーカル像空間では像面からの近軸焦点の距離 [m] の逆数の差 [視度]、焦点深度は 0（OpticStudio と同じ）。
- `grid-distortion`（Grid Distortion 相当）: 最大の視野の円に内接する `--grid`×`--grid` の正方形（デフォルト 9。理想の像高の等間隔で、角度の視野の f tan θ なら tan θ の等間隔）の各点で、
  実主光線の像面の点と、近軸の倍率と射影方式（`field-curvature` と同じく `--projection`、省くとシステムの設定。`theta` などでは 90° を超える視野も計算できる）からの理想の点、歪曲 %（DISG）。OpticStudio の Grid Number n はグリッド 2n+3（9 は 3）。最大の歪曲とその視野も。回転対称のシステムだけで、
  視野が実像高（か、ほかの実主光線の条件）のシステムのグリッドは、主光線の物体側の角の tan の等間隔（OpticStudio と同じ）。
  アフォーカル像空間では点を像空間の光線の向きの tan（l/n・m/n、`unit` が `tan`）で、理想の点を近軸の角倍率から出す（OpticStudio と同じ）。
- アフォーカル像空間の像面湾曲・色の焦点ずれ・グリッド歪曲と瞳の収差の扇は、OpticStudio 2026 R1.01 の出力（`tests/aber_os_080`。ケプラー式の
  望遠鏡、A0・E0）と出力の桁で合う（`crates/lensbench-analysis/tests/aber080.rs`。視度は中心差分と片側の差分の違いで 5e-7 ほど）。
  歪曲は、倒立（ケプラー式）と正立（ガリレオ式）の望遠鏡の F-Tan・F-Theta を 3 波長の 101 点で、OpticStudio 2026 R1.01 の表（1e-8 % に丸め）と
  1e-7 % で合わせてある。メリットファンクションの DIST（Surf 0）・DISG・DIMX・DISC・DISA も 1e-8 で一致（[最適化](optimize.md)）
- `seidel`（Seidel Coefficients・Seidel Diagram 相当）: 面ごとの 3 次収差の和 S_I〜S_V [レンズ単位]（Welford の定義）、1 次の色収差 C_L（軸上）・
  C_T（倍率、最短と最長の波長の屈折率の差から。符号は OpticStudio の CLA・CTR と同じ）、波面収差の係数 W040・W131・W222・W220・W311 [波]（SPHA・COMA・ASTI・FCUR・DIST）。
  さらに W020 = C_L/2・W111 = C_T・W220S/M/T = (S_III + S_IV)/4・(2S_III + S_IV)/4・(3S_III + S_IV)/4 [波]、横収差の係数 `transverse`
  （`sph` −S_I/(2n′u′)、`sco`・`tco` コマのサジタル・タンジェンシャル、`ast`、`pfc`・`sfc`・`tfc` ガウス像面からペッツバール・サジタル・タンジェンシャルの像面、`dis`、
  `axc` −C_L/(n′u′)・`lac` −C_T/(n′u′)、n′u′ は像空間）と縦収差の係数 `longitudinal`（横 × (−1/u′)）、ペッツバール半径・不変量・近軸光線の勾配。
  回転対称のシステムだけ（ミラーのあるシステムはミラーの後ろの屈折率を負として同じ式で）。OpticStudio 2026 R1.01 の表と、A0・A6・ミラー 2 枚の
  Cassegrain（M1）で表の桁まで合わせた（`crates/lensbench-analysis/tests/seidel_zernike_os.rs`）。違う所: 横収差の `axc`・`lac` は OpticStudio の出力が
  +C/(n′u′) で、自身のマニュアルの表とも T = −u′L の関係とも逆なので、lensbench はマニュアルどおり。主波長でない波長の FCUR・DIST に効く量は
  不変量の取り方で少し違う（下のメリットファンクションと同じ）。
- GUI では解析の一覧の「収差」の群。扇は視野ごとにタンジェンシャル・サジタルの 2 枚（縦軸は全部の視野でそろえる）、像面湾曲は焦点（実線がタンジェンシャル・破線がサジタル）と
  歪曲の 2 枚、ザイデル係数は面ごとの棒（最後の組が和）。Python は `System.ray_fan(field=1)` など。

## 波面の RMS とアポダイゼーション

システムの瞳のアポダイゼーション（.zmx の `GFAC`）は、`wavefront` の RMS、`zernike` の `rms_chief`・`rms_centroid`・`strehl`、`rms` の
`wfe`・`strehl`、最適化の波面の項に、光線のウェイトとして入る。ウェイトは瞳の振幅 A（ガウスなら exp(−G ρ²)）で、平均を引くときも二乗平均を
取るときも使う（収差が無いときを 1 としたストレール比を波面の 2 次まで展開すると、分散のウェイトが A になる）。OpticStudio 2026 R1.01 も同じで、
Cooke トリプレットの 7° の視野で、係数 1.5・3 のガウスの RMS が Wavefront Map・Zernike Coefficients と 1e-4 以内で合う。

- `rms_centroid` は、ピストンとチルトのフィッティングにも同じウェイトを入れる（分散が最小になる。`rms` の重心と同じ）。OpticStudio の Zernike の画面とは
  0.3〜1 % 違う（[OpticStudio との違い](os-diff.md#3-opticstudio-の出力がマニュアルや自分の別の解析と食い違う所合わせていない)）
- 瞳の上の干渉縞（`interference`）の `rms_waves` のウェイトは、2 つの光束の振幅の積 A₁A₂（干渉の項の大きさ）。参照球との干渉では
  `wavefront` の RMS と同じ A になる。OpticStudio の Interferogram は RMS を出さない
- スポット・重心・幾何の MTF と包囲エネルギー、相対照度と実効 F 値、`nsc` の光源（プロジェクトの光源の出方が無いとき）は、光線のウェイトが強度 A²（光の量）
- 光線から作る場（`pop`、`pop-beam` の開始ビーム `rays`）の照度は A² に比例する。パワーは瞳の中で 1 のまま
- 入らない値: Zernike の係数、フィッティングの残りの `rms_fit`、P-V、干渉縞の強度（`interference`）、瞳の光線を等しく数える
  `transmission`・`vignetting`・`footprint`、平行光の円板を光源にする `pst`、自分のモードを持つ `fiber-coupling`・`gaussian-beam`
- アポダイゼーションの無いシステムでは、どのウェイトも 1

## 途中の面での評価（像面を途中の面に置く）

像面で決まる解析（スポット・波面・Zernike・MTF・PSF・収差図など、下の一覧）は、文書を変えずに、像面を途中の面の位置に置いて計算できる。
「この群を出た所の波面」「中間像のスポット」「ミラーで折った先の光束」をその場で見るための設定で、呼び出しの設定 `image_at` で渡す。

```sh
lensbench wavefront sys.json --image-at L1:1 --image-offset focus   # 面 L1:1 の後の近軸の焦点で
lensbench spot sys.json --image-at 7 --image-offset 2.5             # 面 7 から光の進む向きに 2.5 mm の所で
lensbench zernike sys.json --image-at 4 --image-afocal              # 平行光として（平面波に対する波面）
```

| 設定 | CLI | 意味 |
| --- | --- | --- |
| `surface` | `--image-at` | 面の番号か名前（`L1:1`、戻りの面は `L1:1:back`）。この面を通った直後の光を見る |
| `offset` | `--image-offset` | 面の頂点から像面までの距離 [mm]。光の進む向きが正（ミラーの後も）で、負なら面の手前の虚の光。`focus` は近軸の焦点。省くと 0 |
| `afocal` | `--image-afocal` | 平行光として評価する（スポットは角度、波面は平面波に対して）。ひとりでには切り替わらず、平行に近いときは注意で勧める |

- 指した面の後ろの面を除き、平らな像面を置く。像面の材料は指した面の後の媒質と同じなので、ガラスの中の光もそのまま見る。面のすぐ後ろの
  座標ブレーク（要素のチルトを戻す・折った先へ向けるもの）までは残し、次の間隔が始まる向きで像面を置く
- **光は元のシステムと同じ。** 像側の F 値・近軸作動 F 値の開口は元のシステムの入射瞳径に、像高で決めた視野は同じ主光線の角度（有限の物体では物体高）に
  固定してから面を除く。ケラレ係数・自動のクリア半径・ソルブも元の値のまま。指した面が絞りより前なら、元の入射瞳の位置に仮の絞りを置く。光線の
  エイミングは絞りまである元のシステムで解く
- 像高で視野を決めたシステムでは、結果の視野は角度（有限の物体では物体高）で出て、視野を等分するグリッドも角度で等分になる。視野の単位で大きさを書く設定
  （`rms-map`・`mtf-map` の `width_x`・`width_y`、`full-field-aberration` の `half_x`・`half_y`、`image-sim` の `field_height`）を与えるとエラーに
  なるので、省くか、視野を角度で書く
- 波面・PSF・MTF は像面の近くに光が集まっていることを前提にする。`offset` が 0 で光が集まっていない面では、参照球が作れずエラーになることがある。
  `focus` かアフォーカルにする
- 像面のカメラ（画素・ナイキスト周波数・センサの大きさ）は使わない。像面を指して前後にずらしただけのときは使う
- 像面より先の面を越える `offset` は、その面が無いものとして計算し、注意を出す
- 使える解析: `spot`・`wavefront`・`zernike`・`zernike-field`・`full-field-aberration`・`mtf`・`mtf-focus`・`mtf-field`・`mtf-map`・`geo-mtf`・
  `huygens-mtf`・`surface-mtf`・`psf`・`color-psf`・`color-focus`・`encircled`・`line-spread`・`rms`・`rms-map`・`bokeh`・`ray-fan`・`opd-fan`・
  `field-curvature`・`longitudinal`・`lateral-color`・`focal-shift`・`grid-distortion`・`relative-illumination`・`irradiance`・`image-sim`・
  `fiber-coupling`。システム全体で決まる解析（`cardinal`・`seidel`・レイアウト・面の図・部品表・非順次など）で与えるとエラー
- 状態・コンフィグ・比較の相手を重ねるときは、それぞれのシステムの同じ面に置く
- `serve` は `analyze` の `image_at`、Python は `s.run("spot", image_at={"surface": "L1:1", "offset": 2.5})`。Python の `s.image_at("L1:1", 2.5)` は
  像面を置き直したシステムを返すので、光線追跡や関数の形の解析（`s.wavefront` など）にも使える
- GUI は[条件の帯](gui.md#解析)の「像面の位置」で、画面の解析全部を一度に切り替える。カードの 📌 で留めると、そのカードだけ別の面で見られる

## Zernike 係数と視野・円環の Zernike・カーディナルポイント

- `zernike --kind annular --obscuration 0.3`（Zernike Annular Coefficients 相当）: 遮蔽比 ε の円環 ε ≤ ρ ≤ 1 の上で直交する Zernike
  （Standard の順と正規化、ε = 0 なら Standard と同じ）。正規化瞳の半径が ε より内側の点はフィッティングに使わない。項は Standard の動径を円環の上で
  Gram–Schmidt で直交化して作る（Mahajan の円環 Zernike と同じ）。係数は OpticStudio 2026 R1.01 と表の 8 桁で合う（A0・M1、ε = 0・0.3）。
  P-V・RMS はフィッティングに使った円環の上で出す（OpticStudio は遮蔽の内側も含めた円の上で出すので、ε > 0 では違う）。
- `zernike-field`（Zernike Coefficients vs. Field 相当）: 正規化視野 0〜1 の `points` 点（`axis` の向き）で波面をフィッティング、`coefs` の項の係数を
  視野に対して出す。種類・項の数・グリッドは `zernike` と同じ。OpticStudio は表に出す項の最大まででフィッティングするので、合わせるには `terms` を
  `coefs` の最大にする（A0・M1 で表の 5 桁まで合う。A0 の 16° の点だけ最大 5e-4 違い、原因は未確認）。GUI では「画質」の群で、項ごとの線。
- `zernike`・`zernike-field` の `subaperture`・`vertex`（Zernike Coefficients の Sx/Sy/Sr・Ref OPD To Vertex 相当）:
  `subaperture [Sx, Sy, Sr]` は正規化瞳の中心 (Sx, Sy)・半径 Sr の円の上だけでフィッティング、グリッドと項はその円の座標 F（P = S + Sr F）の上。
  円が瞳の外へはみ出しても、その点も追う（OpticStudio と同じ）。OPD は部分開口の中心の光線を基準にする（ピストンが OpticStudio と合う）。
  `vertex` は OPD を主光線でなく像面の頂点に対して測り、主光線の像点の頂点からのずれ (x, y) の分のチルト −n′ (x Px + y Py) (EXPD/2)/|EXPP|/λ を足す
  （ピストンは変えない）。Zernike Coefficients の Surface 相当は、[途中の面での評価](#途中の面での評価像面を途中の面に置く)の `image_at` で `offset` を
  `focus` にする（面 k の後の近軸の焦点。CLI は `--image-at k --image-offset focus`）。OpticStudio 2026 R1.01 と A0・D0・A0 の絞りを面 1 に移した
  システムで、係数が表の 8 桁で合う（`crates/lensbench-analysis/tests/zernike_opts_os.rs`。
  中間の面は絞りの前・後、ガラスの中の虚像の焦点も）。違う所: `vertex` と `subaperture` を一緒に使うと、OpticStudio はチルトを部分開口の座標 F に
  全体の瞳と同じ大きさで足す。lensbench はチルトを瞳の座標 P の関数として足すので、F の係数は Sr 倍になる（光路差そのもの）。
- `full-field-aberration`（Full-Field Aberration 相当）: 視野 `field` を中心に、半幅 `half_x`・`half_y`（省くと視野の |x|・|y| の最大）の
  `nx` × `ny` の視野のグリッド（`shape` が elliptical なら楕円の外は求めない。視野の正規化の外も求めない）の各点で波面を Zernike Standard で
  フィッティングし（`terms` 項、瞳 `n`、`zernike` の `subaperture`・`vertex` も使える）、`aberration` の defocus（Z4）・astigmatism
  （大きさ √(Z5² + Z6²)、向き atan2(−Z5, −Z6)/2）・coma（√(Z7² + Z8²)、atan2(−Z7, −Z8)）か term（`term` の項）を出す。`display` の relative は
  全部の点の平均を引き、average は平均（非点・コマは項ごと）。`average` は平均の大きさ。OpticStudio 2026 R1.01 と A0・D0 の 13 通りで
  表の桁（大きさ 4e-7 波、向き 5e-5°）まで合う。係数はいつも Standard（種類の設定は無い）なので、`zernike` の係数と比べるときは、`zernike` の側に `--kind standard` を付ける。OpticStudio の出力の見出しの「Width of Y-Field」は X の幅を出す（グリッドは Y の幅どおり）。
  GUI では「画質」の群で、地図（非点・コマは大きさと向きを選ぶ）。
- `cardinal`（Cardinal Points 相当）: 面 `first`〜`last`（デフォルトは面 1〜像面）の近軸のシステムの焦点・主点・反主点・節点・反節点と焦点距離（媒質の中・空気換算）。
  物体空間の点は面 `first` の頂点から、像空間の点は面 `last` の頂点から、それぞれの局所 z で測る。`paraxial_image` は軸上の物点の近軸像の位置
  （面 `last` の頂点から。`first` によらず物体から追う。物体が無限遠なら後側焦点と同じ）。値は Python の `System.cardinal()`（CLI の `cardinal` と同じ）・
  メリットファンクションの CARD と同じ（OpticStudio との照合は `crates/lensbench-core/tests/cardinal.rs`）。ミラー 2 枚の M1 では、OpticStudio の物体空間の
  前側焦点・主点（−675.7・−3.2 mm）はそこへ向かう光線が平行に出ない点で、lensbench の値（+675.7・+1348.3 mm、向かう光線が平行に出る）と
  違う（像空間は一致）。GUI では「表・システム」の群。
  円筒・トロイダル・バイコーニックなど、x と y で屈折力の違う面のあるシステムでは、値は YZ 面のもので、`x` に XZ 面の同じ量が付く
  （違うときだけ。`info` は `effl_x`、`elements` は `efl_x`、`system-summary` とレポートは「X-Z 面」の行）。その面が光軸まわりに
  回っていると、近軸の 2 つの断面では正しく出ないので、注意を出す（`gaussian-beam` も同じ）。
- `curvature-centers`: 面ごとの見かけの曲率中心と頂点。前（物体側）から面 1〜j−1 を通して見た位置（面 1 の頂点から）と、
  後ろ（像側）から面 j+1〜最後の面を通して見た位置（像面の手前の最後の面の頂点から）、バージェンス 1000 n / 位置 [1/m]、
  実際の点に対する見かけの点の横倍率・角倍率。心出し・オートコリメーション・干渉計のアライメントに使う表で、OpticStudio に相当する
  解析は無い。`--wave` の波長の YZ 面の近軸で、位置は基準の面の局所 z（`cardinal` と同じくミラーのあとも物理的な向き）。平面の見かけの
  中心は無限遠の点の像（前の面のシステムの焦点）で、前に面が無いときだけ無限遠（null）。チルト・偏心・座標ブレークは追わず、注意を出す。
  `--height` を与えると、近軸の代わりに実光線で求める: 基準の面（前からは面 1、後ろからは最後の面）の頂点の接平面で高さ `height` [mm] の
  光線のうち、実際の点を通るもの（後ろからは実際の点から出るもの）が基準の面の軸と交わる所。強い面で近軸の値からずれる所の確かめに使う。
  実光線は面のチルト・偏心のまま追う（注意は出さない）。横倍率は null、角倍率はその光線の向きの正接の比。光線が面に当たらない・全反射する・
  解が収まらない点は位置を null にして注意を出す
- `prescription`（Prescription Data 相当、設定なし）: システムの一般のデータ（`general`: EFFL・像空間の焦点距離・バックフォーカス・全長・F 値・NA・
  絞りの半径・近軸像高・瞳・最大視野・角倍率など、主波長）、視野と波長、面の表（`surfaces`: 種類・半径・厚み・ガラス・クリア径・レンズの径・
  コーニック・次の面までの縁の厚み x・y・波長ごとの屈折率・熱膨張係数）、グローバル座標（`global`: 頂点・チルト・回転行列・曲率中心、
  基準は `reference_surface`）、ガラスの要素の体積・密度・質量（`elements`、小さい方の面の縁を大きい方のクリア半径まで平らに延ばす）、
  視野・波長ごとの作動 F 値（`fno`、タンジェンシャル・サジタル）、波長ごとのカーディナルポイント（`cardinal`）。縁の厚みは「厚み + 次の面のクリア半径での矢高 −
  この面のクリア半径での矢高」。バックフォーカスはパワーか屈折率の変わる最後の面から近軸の像点まで（ダミーの面は飛ばす）。作動 F 値は主光線と
  瞳の縁の 2 本の像空間の向きの角 θ± から 1 / (n′(sin θ₊ + sin θ₋))（ケラレ係数を入れる）。熱膨張係数・密度はガラスカタログの値で（同梱のカタログも持つ）、
  モデルガラスと値の無いガラスには無い（null と注意）。OpticStudio 2026 R1.01 と A0・M1 で表の桁まで合う（`crates/lensbench-analysis/tests/prescription_os.rs`。
  ミラー 2 枚の M1 の射出瞳の位置・直径だけ相対 1.6e-5 違う。近軸の主光線を手で追った値は lensbench と同じで、原因は未確認）。
- `surface-data`（Surface Data 相当）: 面 `surf` の厚み・クリア径・縁の厚み・波長ごとの屈折率と、置かれたままの面のパワー (n′ − n)·c
  （ミラーの後ろの屈折率は負、OpticStudio と同じ）。面がガラスの要素の面（後ろか前がガラス）なら両面と要素のパワー・焦点距離・F 値
  （焦点距離 / レンズの径）、空気中に置いた同じ値（`in_air`）と形状係数 (R2 + R1)/(R2 − R1)。GUI ではどちらも「表・システム」の群。

## イメージシミュレーション

- `image-sim`（Image Simulation 相当）: 元の画像（`--input` の PNG、グレーか RGB。省くと `--chart` の[組み込みの図](#元の画像の組み込みの図)）を物体の視野に置き、
  検出器に写す。画像の中心は光軸、高さ（全体）は `--field-height`（視野の単位。省くと画像の角が最大の視野に届く高さ。
  正方形の画像では最大の視野の √2 倍で、OpticStudio のデフォルトと同じ）。画素は視野の値に線形に対応し、行 0（上）が +y、列 0（左）が −x。
  視野が近軸像高なら、システムの射影方式（`projection`）の理想の像が元の画像になる（角度の視野なら、角度に等間隔の像）。
  視野が実像高のときは像高に線形に置くことになり、像にシステムの歪曲が出ないので、注意を添える。
- `--field N` で元の画像の中心を視野 N（1 から。OpticStudio の Field）に置き、検出器の中心をその主波長の主光線の像点にする（デフォルトの画素の大きさは
  中心の視野によらず軸上で決める。OpticStudio も同じ）。`--flip-source`（`none`・`top-bottom`・`left-right`・`both`）と `--rotate`（反時計回りに
  0・90・180・270 度、反転の後）で元の画像を置く前に反転・回転し、`--flip-image` で検出器の像を反転する（向きと順は OpticStudio 2026 R1.01 の
  Flip Source・Rotation・Flip Image と同じ。tests/refs/D0/imagesim_os/ の像で照合）。
- プロジェクトの像面にセンサのある検出器（`camera` など）を置いたときは、省いた `--pixel` をセンサの画素の大きさに、`--width`・`--height` の
  両方を省けばセンサの画素の数にする（結果の `detector` がその検出器の id。画素が長方形なら x の大きさの正方形で計算し、注意を出す）。
- 結果の `source` は、元の画像の細かさを像面の値で表す（軸上の倍率で、歪曲は入れない）: 1 画素の像の大きさ `pixel`、100 LW/PH の線が何 lp/mm に
  なるか `lp_mm_at_100_lw_ph`、1 画素の線の細かさ `limit_lp_mm`、組み込みの図のいちばん細かい線 `finest_lw_ph`・`finest_lp_mm`。
  LW/PH は、画像の高さに白と黒の線が合わせて何本入るか。レンズの限界を見るには、`limit_lp_mm` が見たい周波数より十分高くなるように
  `--chart-height`（PNG なら画像の画素の数）を増やすか、`--field-height` を小さくする。
- 主波長の主光線の像点（歪曲）と相対照度は写像のグリッド（`--map-grid`、デフォルト 17 × 17）で求めて補間し、元の画素の明るさをその像点へ置く。
  `--aberrations diffraction`（デフォルト）は PSF のグリッド（`--psf-x`・`--psf-y`、デフォルト 5 × 5）の各点の FFT PSF（像面の上、主波長の主光線の像点が中心なので
  倍率色収差を含む）を検出器の画素に積分し、グリッド点の間はウェイトで混ぜて FFT で畳み込む。`geometric` は FFT PSF の代わりに幾何 PSF
  （瞳のグリッド（`--pupil`、デフォルト 64 × 64）の光線を像面で検出器の画素に数えた密度、瞳のアポダイゼーションの重み付き。中心は同じく主光線の像点）。`huygens` は Huygens PSF
  （`huygens-psf` と同じ。像面が傾いたシステム・斜めの視野でも像面の上の PSF。GPU があれば GPU で足す）。`none` は歪曲と相対照度だけ。`--relative-illumination=false` で相対照度を外す。
- 全部ケラレる視野の点（機構部品・開口で主光線が像面に届かない写像のグリッド点、像面に届く光線の無い PSF のグリッド点）は光が来ないものとして
  暗くし（相対照度 0、PSF 0）、その数を注意に出す。全部の点がそうならエラー。幾何 PSF はケラレた光線を数えない。
  `--relative-illumination=false` かつ `--aberrations none` のときは、ケラレを調べる計算が無いので、その点も明るいままになる。
- 検出器の画素はデフォルトで元の 1 画素の軸上の像の大きさ（`--pixel` で変える）、画素の数は元の画像と同じ（`--width`・`--height`）。
  像の向きは元の画像と同じ（上が像面の +y）。
- 明るさは、一様な元の画像（値 1）が収差なしで相対照度そのものになる単位（出力 ≈ 入力 × 相対照度、検出器の画素の大きさに依らない。
  OpticStudio と同じ）。元の画素ごとに像の面積の比をかける（相対照度は歪曲による面積の変化を含むので、それ以上は割らない）。
  検出器の画素が元の 1 画素の像より小さいときは元の画素を細かく分けて置くので、OpticStudio の Oversampling は要らない。
- 波長はグレーならウェイトのある全波長を重み付けして足す（`--wave` で 1 波長）。
- RGB はチャンネルごとに 1 波長（`--rgb-waves`、省くと波長 1〜3 を短い方から B・G・R。OpticStudio も波長 1・2・3 が B・G・R）。
- OpticStudio 2026 R1.01 と違う所（物理的に正しい方を取り、合わせない）: (1) 元の画素の明るさに歪曲による像の面積の比をかける。OpticStudio は
  点の明るさに面積の比をかけないので、一様な画像が相対照度にならず、歪曲の大きい所の点は明るさが違う（A0 の角の点で lensbench が 5 % 明るい）。
  (2) 偶数の画素の画像の中心は画素の境目（512 画素なら 255.5、0 から数えて）で、画像は光軸について対称に置く。OpticStudio は画素 256 に置くので、
  点の位置が 0.5 画素以内でずれる。(3) 元の画素の像を検出器の画素の位置に丸めない。OpticStudio は丸めて置くので、元の 1 画素の像が
  検出器の 8.52 画素分のとき 9 × 9 画素の正方形になり、中心の視野が軸の外のときは点の位置が最大 1.3 画素ずれる。
- OpticStudio 2026 R1.01 との照合は `tests/refs/<A0・D0>/imagesim_os/`（OS からは 8 bit の PNG しか取れないので、試験の図の点ごとの重心と
  明るさの和を比べる。重心 0.3 px、和は D0 1.5 %・A0 −3〜+5 % で一致。OS は偶数の画像の中心を画素 256 に置く・点の明るさに面積の比をかけない・
  PSF のグリッドが粗いことによる差。中心の視野が軸の外（D0 の視野 2・4）と、細かい検出器の Oversampling X8 の中央の点の形（重心・半値幅）も比べる。
  D0（F/5 の無収差）の回折の像の中央の明るさは、Airy の PSF を元の 1 画素の像の正方形で積分した値に 1 % で合う。
  許容差と理由は `crates/lensbench-verify/tests/imagesim_refs.rs`）。
- PSF のグリッドの一辺（`--psf-points`）を省くと、グリッドの点と波長ごとに、光線の広がりが全部入る大きさ（64〜512）にする（Huygens PSF は 64）。
  グリッドの点の間は帯域の限られた補間で埋めて検出器の画素に積分する。
  それでも光の 5 % 以上がグリッドの外に出る PSF があれば、数といちばん悪い所の値を 1 行の注意に出す。
- 図と PNG の見せ方は `--white`（`one`: 明るさ 1 を白に。デフォルト。`max`: 像の最大の値を白に）と `--gamma`（値の 1/gamma 乗の明るさで見せる。
  2.2 などで暗い所が明るくなる）で変える。点像のように暗い像は `--white max` で見える。結果の `max`・`image` の値と、図のカーソルの値は変わらない
  （使った値は結果の `display`）。
- `--save` で検出器の像を PNG（16 bit、白より上は切る）か JSON（`image` に像の値）に書く。結果の `image` は `--grid` のときだけ。
- Python は `System.image_sim(image, ...)`（NumPy の (高さ, 幅) か (高さ, 幅, 3) を受けて同じ形で返す）。組み込みの図は `lensbench.chart_image(name, height=None)` で配列になる。
  GUI は「MTF・PSF」の群の「イメージシミュレーション」。

### 元の画像の組み込みの図

画像のファイルは持たず、`--chart-height`（図の高さの画素の数。`iso-12233-style` は 16:9、`cipa-style` と `slanted-star` は 3:2、`sine-star` は 29:27、ほかは正方形）の大きさに描く。斜めの縁や、画素の端数の位置の縁は、画素を覆う面積の
割合で塗る。

| `--chart` | 図 | 使い道 |
| --- | --- | --- |
| `grid`（デフォルト） | 黒地に白のグリッドと、升目の中心の点（グレー） | 歪曲、画面の中のぼけの違い |
| `color-grid` | 同じグリッドの RGB。線は白、点は赤・緑・青・白 | 倍率色収差（白い線の縁に色が付く） |
| `points` | 黒地に白い点を 9 × 9（RGB）。1 点は元の画像の 2 × 2 画素分 | 点像の形と色。暗いので `--white max` と合わせる |
| `checker` | 8 × 8 の市松模様（グレー） | 縁の写り方 |
| `usaf-1951` | USAF 1951 と同じ刻みの 3 本線の横と縦（グレー、白地に黒） | 目で見る解像の限界 |
| `gray-steps` | 明るさ 0〜1 を 0.1 ずつの 11 段（グレー） | 階調、周辺減光 |
| `iso-12233-style` | ISO 12233:2000 の形を参考にした解像度の図（16:9、グレー、白地に黒） | 解像の限界、偽解像、斜めのエッジの写り方 |
| `cipa-style` | ISO 12233:2024 附属書 A（CIPA の解像度の図）の寸法から描いた図（3:2、グレー、白地に黒） | 目で見る解像度、画面の四隅の解像、斜めのエッジの写り方 |
| `sine-star` | 同じ規格の附属書 E の寸法から描いた、144 周期のサイン波の星（29:27、グレー） | 向きごとのコントラストの落ち方、偽解像 |
| `slanted-star` | 同じ規格の附属書 C の寸法から描いた、斜めの星 9 個（3:2、グレー） | 画面の 9 か所の、向きごとの斜めエッジの MTF（SFR） |

- `usaf-1951` はグループ 0〜4 を左から右へ、要素 1〜6 を上から下へ並べる（実物の入れ子の並びとは違う）。グループ G・要素 E の線は
  40 × 2^(G + (E − 1)/6) LW/PH で、像での細かさは `lp_mm_at_100_lw_ph` を掛けて 100 で割ると出る。実物の「グループ G・要素 E = 2^(G + (E − 1)/6) lp/mm」とは
  グループの番号の決め方が違う。
- `iso-12233-style` は、カメラの解像度の図 ISO 12233:2000 の形を**参考にした図**で、規格に適合する図ではない。要素の位置・線の太さ・本数を、
  公開されている図（S. H. Westin, "ISO 12233 Test Chart", Cornell University）から読み、計算で描く（元のファイルは入っていない。
  枠の外の縁と説明の文は無い）。数字は 100 LW/PH を 1 とする細かさで、ウェッジは 100〜600・500〜1000・500〜2000 LW/PH、掃引と縞の塊は 100〜1000 LW/PH。
  デフォルトは 1920 × 1080 画素で、1080 LW/PH より細かい線は灰色につぶれる。2000 LW/PH まで見るには `--chart-height 2000`
  にする（3556 × 2000 画素。計算の時間とメモリは約 3 倍）。長い棒と H の縁は 1 : 10（約 5.7°）傾いていて、拡大した像から斜めエッジの MTF（SFR）を求められる。画素の
  分を除いた値は、その向きの回折 MTF と合う。
- `cipa-style`・`sine-star`・`slanted-star` は、ISO 12233:2024 に書かれた寸法と値から計算で描く図で、**規格に適合する図ではない**（規格の図の写しは
  入っていない）。値は反射率をそのまま明るさ（0〜1）にする。規格の図との違い:
  - `cipa-style`: 200〜2500 LW/PH の 5 本線のウェッジ（四隅の小さいものは 200〜2000）と、200〜1500・1400〜2500 LW/PH の掃引。数字は 100 LW/PH を 1 とする
    細かさ。寸法が書かれていない要素（掃引の列の間、四隅のウェッジ）の位置は 0.5 mm にそろえた。目盛りの長さと数字の形は独自で、枠の外の印と説明の文は無い。
  - `sine-star`: 中心から半径 r の所の細かさは、星の半径を R として 99 × R/r LW/PH（縁で 99、中心の印の縁で約 2480）。中心の印の半径は規格では図の作り方で
    決めるものなので、図の高さ 270 mm に対して 5 mm とした。黒と白は 0 と 1（規格は印刷の反射率の比 50〜250 を挙げている）。
  - `slanted-star`: 地と明るい扇が 0.20、暗い扇が 0.05。星は中央と、4:3 の画面の像高の 50 %（左右）・45 %（上下）・70 %（対角）に置く。黒い縁、縦横比の印、
    中央のゾーンプレート、灰色の階段（ISO 14524 で決まるもの）、自動の検出の印は無い。暗いので `--gamma 2.2` か `--white max` と合わせると見やすい。
- 手元の PDF の解像度の図を使うときは、高さ 4000 画素以上の PNG にして `--input` に渡す（例: `pdftoppm -r 600 -png chart.pdf chart` の後、枠の内側を切り出す。
  2000 LW/PH の線が 2 画素になる）。
- RGB の図（`color-grid`・`points`）は波長が 3 つ要る（`--rgb-waves` で選べる）。

## フットプリント・相対照度・ケラレ

- `footprint`（Footprint Diagram 相当）: `--surface`（省くと絞りの面）の上で、視野・波長ごとの瞳のグリッド（直径 `--rays` 本、デフォルト 21）の光線の
  ローカル座標の交点と瞳の縁の光線の交点、面の開口の輪郭（`aperture`）。最大の半径 `max_radius` とクリア半径に対する割合 `fill`（クリア半径を決めていない面と自動の面では、
  クリア半径 `semi`・`fill` は null で、輪郭も無い。自動のクリア半径は光束の大きさそのもので、面の縁ではないため）、像面までケラレずに
  通る割合 `through`、この面でケラレる割合 `clipped`。面より前でケラレた光線は描かない。視野のケラレ係数を使う（OpticStudio と同じ。
  `--no-vignetting-factors` で使わずに、瞳全体を面の開口だけでケラレさせる）。自動のクリア半径では光線は切られない（開口・固定のクリア半径の面が切る）。
  光線を切る縁があるかは `rim`。`false` なら `aperture` の最初の輪郭はクリア半径の円で、図では破線（「クリア半径（光線は切らない）」）になる。
- `relative-illumination`（Relative Illumination 相当）: 正規化視野 0〜1 を `--points` 点で、主光線の像点に届く光束の射影立体角から求めた軸上に対する
  照度（RELI）と実効 F 値（EFNO）。瞳のアポダイゼーションがあれば、射影立体角に光の量 A² のウェイトを掛けて積分する（OpticStudio は A⁴ に
  当たる値を出す。[OpticStudio との違い](os-diff.md#4-物理として違う扱いにした所)）。中心の遮蔽のように光束の縁の内側をさえぎる開口は、
  アポダイゼーションの有無によらず数えない。面の開口でケラレる向きは光束の縁を探して入れる。`--polarization` で瞳で平均したコーティング・
  フレネルの透過率の軸上との比を掛け、実効 F 値は透過を含めた F/√T にする（OpticStudio の Use Polarization と同じ）。OpticStudio の図の実効 F 値は
  瞳の標本（デフォルトの Ray Density 10）で数 % 大きく出る（標本を増やすと lensbench の値に近づく）。OpticStudio は物体の 1 点の光束で求めるので、収差がとても大きく像の 1 点に
  広い視野の光が集まるシステムでは違う（超広角の `tests/aim_wide/W2` の視野 0.6 で OpticStudio 0.964・lensbench 0.81。外側の視野から来る光が面 2 に当たらず抜ける分が lensbench だけに入る）。
  像点に入る向きを先に決めて物体側の光線を解き、主光線の向きから外へ、瞳の縁か開口でケラレる所まで進んだ範囲を光束とする。縁を見る向きの数は `--rim`（デフォルト 128）で、縁に角がある所は
  自動で細かくする（誤差の目安は 1e-4。向きの間、デフォルトで 2.8° に収まる細い欠けは見落とすことがあり、1e-3〜1e-2 ずれた例がある。
  `--rim` を増やして確かめる）。収差がとても大きいと、
  その外の向きにも瞳を通って同じ像点に届く光がある。その光は値に入れず、該当する視野を注意に出す（ふつうは 8 つの向きで調べるので、狭い範囲から届く光は見落とすことがある。ピントから大きく外れたシステムで、値の数割から
  数倍になることがある。入れた照度は光線を多数追って数えるしかない）。
- ケラレ係数（`relative-illumination`・`vignetting`）: デフォルト（`remove_vignetting_factors`）では OpticStudio のデフォルトの Remove Vignetting Factors と同じく、
  係数を使った今のクリア半径（自動の値も）を全部の面で固定にし、前後で媒質が変わる面に浮動開口を付けて、係数を 0 にしたシステムで計算する（係数の無いシステムはそのまま。クリア半径を書いていない面には付けない。OpticStudio 2026 R1.01 の
  A6 で、OpticStudio の道具 Replace Vignetting With Apertures と同じ開口）。ケラレる視野では、OpticStudio の相対照度は瞳の標本が粗く、自分の Vignetting Plot
  とも合わない（A6 の 18° で 4 % 違う）。lensbench の値は、ケラレないシステムの相対照度にケラレずに通る割合を掛けたものと 0.5 % 以内で合う。
  `remove_vignetting_factors` を切ると（CLI は `--remove-vignetting-factors=false`）、相対照度はケラレ係数を使わず、ケラレの図は `footprint` と同じ扱い（係数を使う、`no_vignetting_factors` で使わない）。
- `vignetting`（Vignetting Plot 相当）: 正規化視野 0〜1 を `--points` 点で、瞳のグリッド（直径 `--rays` 本、デフォルト 64）の光線のうち像面までケラレずに
  届く割合。OpticStudio の図は瞳の約 300 本の光線で数える（1 % ほどの刻み）。
- 相対照度・ケラレ図・グリッド歪曲は、視野を振る向きに軸外の視野が無いシステム（視野が軸上だけ、長方形の正規化で振る向きの視野が 0）では
  「軸外の視野が要る」と返す（正規化視野に大きさが無く、横軸の視野の値が決まらない）。
- GUI では解析の一覧の「像の質」の群。フットプリントは開口の輪郭（薄い線）と視野ごとの色の点・瞳の縁の線。


## 光束がレンズより太いとき

軸に一番近い視野の主波長の光線のうち 2 割より多くがレンズ・ミラーを通らない（縁で切れる・面に当たらない・全反射する・回折の次数が伝わらない）と、どの解析の
結果の `warnings` にも、割合・一番多く止める面とその直径・入射瞳径を出す（CLI・serve・Python・GUI で同じ）。その面で止まる理由の多くが全反射か
伝わらない回折の次数なら、直径の代わりにその理由を言う。入射瞳径の打ち間違いなどに気づくための注意で、計算は変えない。空気の中に置いた絞り・開口・遮蔽で止まる光線は、わざと切る物として数えない。

## 像面の照度分布

`irradiance`（GUI は「照度分布」、「干渉・伝搬」の群）。光源から出た光が、像面のどこにどれだけの照度 [W/mm²] で落ちるかの図。

- **光源**: 読み込んだ光束の光源（[光源と検出器のセンサ](project-file.md)）のパワー・スペクトル・出方（ファイバーのガウスなど）。`power` で
  パワーだけを数で与えられる。光源も `power` も無ければ（.zmx も）1 W とし、注意を出す。出方の無い光源の瞳の分布は、瞳のアポダイゼーション
- **損失**: コーティング・吸収・分岐・ケラレ。光量の通し計算（`power-budget`）と同じ光線で、像面に届くパワーは同じ値になる
- **照度の求め方**（`rays`）: 瞳を隙間なく三角形に分け（`grid`、デフォルト 64）、それぞれのパワーを、像面へ写した三角形の重なる面積の割合で升に配る。
  光線を点として数えないので、光がセンサより広くても、升が光線の間隔より細かくても、光線の間の隙間は出ない。
  光源の光が瞳の中心の近くにしか入らないとき（ファイバーの NA が開口の NA よりずっと小さいなど）は、光のある所に光線を集める
- **範囲**: `area` が `auto` なら、像面にカメラ（センサのある検出器のブロック）があればセンサ全体、無ければ光の広がり。`light` でいつも
  光の広がり。`half`（半幅 mm）と `center`（中心 x,y mm）で範囲を数で決められる。升は長い辺に `cells`（デフォルト 128）個で、画素より小さくしない。
  升の値は升の中の平均なので、光がセンサに比べて小さいときの最大は、`area light` で見る
- **カメラがあるとき**: 画素ごとの電子数の図（露光時間が決まれば露光の間の数、無ければ毎秒）と、`power-budget` の検出器と同じ項目
  （センサに入るパワー、照度の平均と最大、飽和までの時間など）の `detector`。色や偏光子の画素のあるセンサでは、図の電子数は
  その種類の平均で、実際の画素の値ではない。飽和は `detector` の `cells`（画素の種類ごとの値）で見る。一番明るい画素が飽和するときは
  注意を出す（図の電子数は飽和で切らない）。図の上には一番明るい画素の電子数と飽和電子数との比を出し、電子数の図では飽和電子数を超えた
  画素を赤で塗る
- **開口の外の光**: 光源の光のうちシステムの開口の外にある分は数えない。1 % より多いときは割合を注意に出す
- **方法** `method`: デフォルトの `rays` は幾何光学で、回折は入らない。光の半径（RMS 半径の √2 倍）が回折の広がり（0.61·λ·|B|/a。a は絞りでの
  光の半径、B は絞りの中心を角度 u（小さい角）で出た光線が像面で高さ B·u に来るときの係数。焦点ではエアリーディスクの半径）の 4 倍より小さい
  ときは注意を出す。そのときは `diffraction` を使う
- **`diffraction`**: 像面の前の自由空間の始めの面（途中に絞りか光をける開口があれば、その面）で、光線から場を作り（振幅は光源の出方と
  損失、位相は光路長）、像面まで伝える（[簡易 POP](pop.md) と同じ伝搬で、方法と標本の数は自動）。全体のパワーは `rays` と同じ値にそろえる。
  波長ごとにコヒーレントで、波長の間はパワーで足す。
  - 像面のすぐ前に自由空間が要る（像面のチルト・偏心、曲がった像面はエラー）。像面の前の面が「後」のチルト・偏心（`after`）を持つとき（ウェッジの
    ウィンドウの 2 面目など）は、その面の後に平面のダミー面を置く。場を作る面より前の回折は入らない（その面で光が細ければ注意を出す）
  - 焦点から遠くて光が回折の縞よりずっと広く、縞を細かく計算できないときはエラーになる。そのときは `rays` が正確
  - 広がりの大きい光（開口の角の大きい点光源など）は近軸の近似で伝えるので、縁の位置のずれが目立つときは注意を出す
  - 開口のすぐ後ろ（縞が場の標本より細かい所）を細かい升で見ると、縞がならされて値が数十 % ずれることがある（注意を出す）。升を大きくすれば升の
    平均は合う
  - 計算はふつう 1 波長あたり数秒まで、小さい開口の少し後ろなど縞が細かい所では 10 秒を超えることがある。計算する範囲の外（遠い裾）に落ちる 1〜3 % ほどのパワーは、図の中のパワーに入らない
  - `light_center_mm`・`light_rms_radius_mm` は、`diffraction` では図の中の値（裾は無限に続くので、範囲で変わる）
  - センサのセルの偏光子を通る割合は、光線の平均で求める
- 1 回に見るのは光束 1 本。同じカメラに落ちる光束の和や干渉は入らない（干渉は `interference`）

## 近軸ガウスビーム

- `gaussian-beam`（Paraxial Gaussian Beam 相当）: 物体空間で与えたビーム（`--waist` 埋め込みのガウスビームのウエストの半径、`--surf1-to-waist`
  面 1 からウエストまでの距離（ウエストが面 1 より後なら正）、`--m2`、`--wave` 省くと主波長）を、近軸光線 2 本から作るシステムの ABCD 行列で各面へ運ぶ。
  面 1 から像面までの各面の後の空間について、頂点でのビーム半径 `size`（1/e²）・ウエストの半径 `waist`・ウエストから頂点までの距離 `position`
  （負ならウエストはこの先）・波面の曲率半径 `radius`（ウエストの上は null）・漸近線の半角 `divergence`（atan(w₀ / z_R)）・レイリー長 `rayleigh`
  （その媒質の中）を出す。M² の混合モードのビームは `mixed_size`・`mixed_waist`（基本モードの √M² 倍）・`mixed_divergence`
  （atan(√M² w₀ / z_R)）で、曲率半径・位置・レイリー長は基本モードと同じ（OpticStudio と同じ約束）。
  入射のビームはシステムからは決まらない（省くとウエストの半径 0.5 mm が面 1 にある）ので、使った値を `input_waist`・`input_distance` と図の注に出す。
- `position`・`radius` の符号は面の局所 z の向き（奇数回の反射の後は逆。OpticStudio と同じ）。`profile` は光軸に沿った基本モードの半径
  （展開した面 1 からの位置。GRIN の媒質の中と無限の間隔は入れない）。
- `--orientation x` は XZ 面の近軸の曲率で運ぶ（OpticStudio の X-Direction）。トロイダル面は回転の曲率 cx、円柱面・Cylinder Fresnel は 0、
  Grid Sag（双三次）とユーザー定義の形は頂点の ∂²z/∂x²、回転対称の面は y と同じ。座標ブレーク・チルト偏心は y と同じく見ない
  （z の周りに回した円柱面も回す前の向きのまま。OpticStudio 26.1 も同じ）。
- 照合: x の断面はトロイダル面の単レンズ・直交の円柱面・トロイダル面の凹面鏡で OpticStudio 26.1 の X-Direction・Y-Direction と
  表示の 6 桁で一致する（`tests/gauss_x`）。y は薄いレンズ・平板・凹面鏡の解析解と、OpticStudio 26.1 の Paraxial Gaussian Beam（A0・C0（ミラー）・D0（近軸レンズ）・E0（非球面）、
  ウエストが面 1 の前・上・後、M² 1 と 1.3、2 波長）と表示の 6 桁で一致する（`tests/refs/<系>/gauss_os.json`、
  `crates/lensbench-analysis/tests/gauss.rs`）。
- GUI では解析の一覧の「干渉・伝搬」の群。光軸に沿ったビーム半径（±、M² > 1 なら混合モードを破線で）と面の位置の縦線。


## 単一モードファイバの結合

- `fiber-coupling`（Single Mode Fiber Coupling・FICL 相当）: 送り側のファイバを物体面の点 `--source x,y`、受け側を像面の点 `--receiver x,y`
  （軸は面のローカル z）に置き、どちらのモードも遠視野の 1/e² の NA（`--na-source`、`--na-receiver` 省くと送り側と同じ）のガウスとして、
  物体空間の方向のグリッド（`--grid` 片側の点の数、奇数）の実光線から受け側の方向空間での重なり積分をとる。結果は結合効率 `eta`
  （= `system` × `receiver`）、受け側まで届いた電力の割合 `system`、モードの重なり `receiver`、グリッドの隣り合う点の位相差の最大 `phase_step`
  （π/2 を超えると警告、`--grid` を増やす）。システムの絞りの外を通る光はデフォルトで損失に数える（`--clip-stop=false` で無視）。有限物体のシステムだけ。
  偏光込み（コーティングの Jones 行列）は Python の `fiber_coupling(pol=True)`。メリットファンクションの項 `Coupling` と同じ計算。
- 物理光学で伝えたビームのファイバ結合は `pop-beam --fiber`（[POP](pop.md)）。
## コーティングの角度・波長特性

- `coating-curve`（OpticStudio の Coatings の Reflection・Transmission・Absorption・Diattenuation・Phase・Retardance vs Angle・
  vs Wavelength 相当）: 1 つの面（`--surface` 番号かコメント。省くとコーティングのある最初の面）について、s・p・平均の反射率
  `r_*`・透過率 `t_*`・吸収 `a_*`（1 − R − T）、二色性 `d_r`・`d_t`（|Rs − Rp|/(Rs + Rp) など）、振幅係数の位相 `phase_*`、
  リタデーション `ret_r`・`ret_t` [deg] を、`--vs angle`（`--wavelength` [µm] 省くと主波長、`--min-angle`〜`--max-angle`）か
  `--vs wavelength`（`--angle`、`--min-wavelength`〜`--max-wavelength` 省くとシステムの波長の範囲）に対して `--points` 点で出す。
- 入射角は光が来る側の媒質の中の角度。`--reverse` は面の後ろの媒質から入る光（ミラーには使えない）。OpticStudio の
  Reverse Direction は非順次の面だけに効き、順次の面では出力が変わらない（2026 R1.01 で確認）ので、OpticStudio で後ろからの
  特性を見るにはシステムの向きを変える。全反射の先は T = 0。
- 係数は偏光追跡と同じコーティングの扱い（COATING.DAT の層・TABLE・理想コーティング `I.xx`・実測表・モデル、`--coatings`
  で LBCT・LBCM を足せる）。屈折面の反射はゴーストの経路と同じ鍵 `コーティング|入射側|反対側|R`。
- 位相の約束（OpticStudio のコーティングの解析と同じ）: 特性行列の r = (η₀B − C)/(η₀B + C)・t = 2η₀/(η₀B + C)
  （η_s = N cosθ、η_p = N/cosθ）の偏角で、基準はコーティングの外側（入射側）の面。偏光追跡の係数（基板の面が基準、透過は
  OpticStudio の層の位相の項込み）とは違い、OpticStudio の「Convert thin film phase to ray equivalent」にもよらない。
  リタデーションは透過が p − s、反射が p − s + 180°（コーティング業界の慣習。垂直入射で 180°）、いずれも −180〜180。
  層の分からないコーティング（TABLE・実測表・モデル）は偏光追跡の係数の位相で、s・p に共通の位相だけ違いうる（注意を出す。
  リタデーションは同じ）。
- ミラーの T は、ミラー（最後の層を基板とみなす。コーティングなしは OpticStudio の金属 0.7 − 7i）に入る分 1 − R、吸収は 0
  （OpticStudio と同じ）。透過して出る光ではない。
- 照合: OpticStudio 2026 R1.01 の Coatings の解析 27 本（空気・ガラスから・貼り合わせ・全反射の先、相対・絶対膜厚の多層膜、
  コールドミラー・コーティングなしのミラー、理想コーティング、吸収のある金属膜、vs Angle と 0°・45° の vs Wavelength）と、
  表の桁（R・T 7 桁、位相 0.0001°）の丸めの範囲で全点一致する（標準のコーティングファイルを使うのでデータは同梱しない）。公開の試験は解析解（フレネル・全反射・
  理想コーティング・金属のミラー）と、`tests/ghost` の Reflection vs Angle（`crates/lensbench-analysis/tests/coat_curve.rs`）。
- GUI では解析の一覧の「表・システム」の群。量（反射・透過・吸収・二色性・位相・リタデーション）を上のタブで切り替える図。

## 面の形の図・断面・Sag Table

- `surface-map`（OpticStudio の Surface Sag・Surface Curvature・Surface Slope・Surface Phase・Phase Slope 相当）: 1 つの面
  （`--surface` 番号かコメント。省くと面 1）の量 `--data`（`sag` [mm]・`curvature` [1/mm]・`slope`（無次元）・`phase`
  [周期 = 2π rad]・`phase-slope` [周期/mm]）を、クリア半径の 2 倍の幅の `--sampling` × `--sampling` 点（奇数、デフォルト 65）のグリッドで
  出す。`values[iy][ix]` は y の小さい行から、クリア半径の外は null（OpticStudio の表では 0）。`pv`・`rms`（√(Σv²/N)）も出す。
- `surface-section`（同じく Cross Section 相当）: 同じ量を、頂点を通り局所の x 軸から `--angle` [deg] の向きの線の上で
  −クリア半径〜＋クリア半径の `--sampling` 点で出す。
- 向き `--dir`（曲率・勾配・位相の勾配）: `tangential` は頂点から点への半径の向き、`sagittal` はそれに垂直な向き、`x`・`y`、
  `modulus`（勾配は勾配ベクトルの長さ、曲率は x・y の曲率のベクトルの長さ）。頂点の点の半径の向きは、図では x、断面では断面の向き
  （OpticStudio と同じ）。曲率は面のその向きの法曲率（第 2 基本形式 ÷ 第 1 基本形式。回転対称の面の sagittal は
  z′/(r√(1 + z′²))）、勾配はその向きの dz/ds。
- `--remove`（矢高・曲率・勾配）: `base-roc` は頂点の曲率の球、`bfs` は最適球（`--bfs` が `min-volume`（削る体積が最小）・
  `min-rms`（頂点を面の頂点に置いて矢高の差の RMS が最小）・`min-rms-offset`（頂点も動かす））を矢高から引いてから曲率・チルトを
  求める。引いた球は `sphere`（半径と頂点のずれ）。図は球の矢高だけを引き、頂点のずれは引かない（OpticStudio と同じ）。最適球は
  クリア半径の中の 257 × 257 点のグリッドにフィッティングする（図の点の数に依らない。回転対称でない面も 2 次元でフィッティングする）。
  `min-volume` の球は面の後ろの媒質の側（後ろがガラスなら前の空気の側）、`--reverse` で反対側。OpticStudio の図の
  Minimum Volume は面の材料に依らず z の小さい側に置く（ガラスから空気への面では lensbench の `--reverse` に当たる）。
- 位相は Binary 2・Binary 1・回折格子と、位相を持つユーザー定義の形の面の位相（回折次数を掛けたもの）。位相の無い面は 0（注意を出す）。
  `--remove-piston`・`--remove-tilt-x`・`--remove-tilt-y`・`--remove-power` はクリア半径を正規化半径にした Zernike Standard の
  Z1〜Z4 を最小二乗でフィッティングして引く。
- `sag-table`（OpticStudio の Sag Table 相当）: 面の y の向きの断面を、頂点から `--max-y`（省くとクリア半径）まで `--step`
  （省くと max-y の 1/30）の刻みで、矢高・最適球の矢高・その差・最適球から削る深さ・勾配・球の勾配・勾配の差を表にする。
  要約に球の半径・頂点のずれ・削る深さの最大と RMS・勾配の差の最大と RMS・削る体積。最適球は max-y までの断面にフィッティングする
  （`min-volume` は面積のウェイト、`min-rms`・`min-rms-offset` は y に等しいウェイト。OpticStudio の Sag Table と同じ）。`min-volume` の
  球は空気の側（`air_to_glass` が「+z が空気からガラスへ」）、`--reverse` で反対側。
- 照合: OpticStudio 2026 R1.01 の 5 種類の図・断面・Sag Table（偶数次非球面・トロイダル・Zernike Standard Sag・奇数次非球面・
  Binary 2・球面、量・向き・角度・最適球の求め方・刻みを変えたもの）と、表の桁の丸め（7 桁）の範囲で一致する。最適球を引いた
  ものは、フィッティングの点の違いで半径が 1e-5 ほどの比で違う。
- OpticStudio との違い（物理の面から合わせていないもの）:
  - OpticStudio の Minimum Volume の球（図・Sag Table）は削る体積の最小から少しずれることがある（同じ面で lensbench の球の方が
    削る体積が小さい。最大の差は半径の比で 1e-3、半径を狭めた Sag Table で 1e-2）。
  - 位相の Remove Piston・Power は OpticStudio では Zernike のフィッティングと合わない結果になる（Piston は頂点の値を 0 にしたまま
    変わらず、Power は Binary 2 の ρ² の項に近いものを引く）。lensbench はマニュアルの説明どおり Zernike のフィッティングで引く。
  - OpticStudio の Sag Table の RMS with offset は、BFS Sag の列に頂点のずれを逆の向きで入れる（Deviation も同じ）。lensbench の
    `bfs_sag` はどの求め方でも頂点を通る球の矢高、`deviation` は矢高 − その球で、頂点のずれは `bfs_offset` に別に出す。
  - Sag Table の刻みを省いたとき、OpticStudio は max-y を狭めると別の決め方で刻みを細かくする。lensbench は max-y の 1/30。
  - 奇数次非球面の頂点のように 2 次の微分が連続でない点の曲率は、差分の幅で値が少し違う（lensbench の方が片側の極限に近い）。
- GUI では解析の一覧の「表・システム」の群（面の図は色の図、断面と Sag Table は線の図）。

## System Summary Graphic

- `system-summary`（OpticStudio の System Summary Graphic 相当）: システムの要点の表（有効焦点距離・バックフォーカス・全長・F 値・NA・
  入射瞳と射出瞳の径と位置・近軸像高・倍率・視野の種類と最大の視野・波長・面の数・絞りの面・レンズの質量。数は `prescription` と同じ）と、
  yz のレイアウトの断面（`layout` のデフォルトと同じ、視野ごとの y の扇）を 1 枚の図にする。設定は無い。
- 結果は `rows`（`label`・`value`・`unit`）・`outlines`（レンズ・ミラー・機構部品の外形 [z, y]）・`surfaces`・`rays`（`field`・`points`）。
- GUI では解析の一覧の「表・システム」の群。`--plot` で SVG、レポート（`report`）の先頭の「システムの要約」もこの図。

## 状態の比較

- `state-compare`: 状態（.zmx はコンフィグ）を列、値を行にして、全部の状態を 1 枚の表に並べる。行は物体距離と近軸倍率（物体が有限の状態があるとき）・
  有効焦点距離・F 値・全長・バックフォーカス・最大視野・近軸像高と、視野ごとの RMS スポット半径（重心基準）。値は、その状態を選んだときの
  `prescription` と `spot` の値と同じ。
  - `--states wide,tele`（並べる状態とその順。.zmx はコンフィグの番号。省くと全部）、`--wave`（スポットの波長。省くと多色）
  - ズームなどの[動き](project-file.md#動き)の位置を当てている間も、状態の列は状態のまま。ズームの位置と、その状態の印のある動きの位置は当てず、
    絞りの位置と、状態に印の無いフォーカスの位置は全部の列に当てる。今の位置は、最後の列（名前は `zoom=85` の形）に出す
  - 組めない状態と求まらない値は null（表では「—」）にし、理由を `warnings` に状態の名前つきで出す
- 結果は `states`（状態ごとの `name`・`effl`・`total_track`・`fields`・`rms_spot` など。`position` が true の列が今の位置）と、長さの単位 `unit`。
  スポットの単位は列ごとの `spot_unit`（図では mm を µm にする）。
- 図は表と、状態を横軸にした視野ごとの RMS スポット。GUI では解析の一覧の「表・システム」の群の「状態の比較」で、スライダーで動かすと今の位置の列が変わる。

## 動きに沿った性能

- `motion-curve`: プロジェクトの[動き](project-file.md#動き)（ズーム・フォーカス）の位置を横軸にして、性能を 1 度に見る。1 つの位置の値は、その位置を
  当てた（`--at zoom=85`）システムの `prescription`・`spot`・`mtf`・`field-curvature`（歪曲）・`relative-illumination` の値と同じで、視野はシステムの視野。
  - `--motion`（動きの名前。省くとズーム、無ければフォーカス）、`--points`（位置の数、デフォルト 21。両端の間を、焦点距離・倍率は対数、
    物体距離は逆数で等間隔に取る。印のある状態の位置も足す）
  - `--freq`（MTF の周波数。省くと、像面の検出器のセンサのナイキスト周波数の半分、センサが無ければ動きの始めの位置の遮断周波数の 1/10）、
    `--wave`（省くと、RMS スポットと MTF は多色、ほかは主波長）、`--n-max`（MTF の自動の点数の上限。`mtf` と同じ）
  - 選んだ状態と、ほかに当てている動き・絞りの位置はそのまま。たとえば `--at focus=1000 --at iris=5.6` を付けると、近距離・F5.6 でのズーム全域を見る。
    足す量がズームの位置で変わるフォーカス（`over`）を横軸にするときは、ズームの位置も選ぶ
- 結果は位置 `at`（物体距離の無限遠は null）と、同じ並びの `effl`・`magnification`・`image_fno`・`working_fno`・`total_track`・`bfl`、
  視野ごと（[視野][位置]）の `rms_spot`・`tangential`・`sagittal`・`distortion`・`illumination`・`chief_angle`（主光線と像面の法線の角度 [°]）。
  `worst` は量ごとの、いちばん悪い値とその位置・視野（並べた位置の中で。MTF はタンジェンシャルとサジタルの低い方）。求まらない値は null にし、理由を `warnings` に位置つきで出す
- 図は量ごとの見方（物体距離の横軸は、無限遠も並ぶように逆数 [1/m]）。点線の縦線は印のある状態、破線の縦線は今の位置。MTF は実線がタンジェンシャル、破線がサジタル。
  GUI では解析の一覧の「表・システム」の群の「動きに沿った性能」

## 動きに沿った検査

- `motion-check`: プロジェクトの[動き](project-file.md#動き)を端から端まで動かして、作れない所を探す。
  - `--motion`（省くとズーム、無ければフォーカス）、`--points`（位置の数、デフォルト 41。表の点と、印のある状態の位置も足す）、
    `--min-gap`（要素の間に許す、いちばん狭い間隔 [mm]。デフォルト 0）
  - `gaps`: 動いて近づき合う要素の間隔。面 `from` と `to` の間の、光軸の上の間隔 `axis` と、縁（2 つの面の小さい方のクリア半径）まで見たいちばん狭い
    間隔 `clearance` を位置ごとに出し、最小 `min` とその位置 `at`・高さ `height` をまとめる。面が大きくチルトし合う所（折り返しのミラーなど）と
    像面の前は光軸の上だけを見る。クリア半径の外（コバ・枠）は見ないので、枠の当たりは機構部品を置いて確かめる
  - `fit`: 動く間に出る、機構部品の当たり・重なり・はみ出し（`mech-check` のエラーの項目。いちばん大きい量とその位置）
  - `ranges`: プロジェクトの `ranges`（カタログのステージはストローク）を書いた量の、動く間の最小・最大と、範囲の外になる位置の数 `out`
  - `moves`: 動かす量ごとのカムのカーブ。向きの変わる位置 `turns`、いちばん急な所の勾配 `steepest`（始めから終わりまで動く幅を 1 として、まっすぐなら 1）、
    表の隣り合う 2 点の間で前後の動きの 5 倍を超えて動く所 `jump`（間の点を解いたときに別の解へ移ったしるし）
  - `ok` は、間隔が `--min-gap` より狭い・部品が当たる・範囲の外に出る・カーブがとぶ・システムを組めない位置がある、のどれかがあれば false。
    折り返しはカムで作れるので、位置を出すだけで false にしない
- 図は項目ごとの表と、位置に対する間隔のグラフ。GUI では「動きに沿った検査」

## カムの表

- `cam-table`: 動きの表を、機構の設計に渡せる形で出す。行ごとに、位置、動かす量の値、要素の群の移動
  （像面を固定したときの、始めからの光軸方向の移動。像の側が正）を並べる。間隔で書いた動きでも、群ごとの移動がそのまま読める。
  ミラーで折り返すシステムでは、群の初めの要素に入る光軸の向きに測る（同じ部品を 2 回通るシステムでは、行きと帰りの面の両方に同じ移動が出る）。
  結果の `table` が列の見出し（単位つき）→ 行ごとの値で、どの列が何かは `position`・`angle`・`moved`（動かす量）・`groups`（群の面の範囲）に書く。
  - 行はカムの角度で等間隔（`--points`、デフォルト 41）。角度は、省くと動きの目盛り（焦点距離・倍率は対数、物体距離は逆数）に比例させる。
    `--by position` は位置の値、`--by G2.shift` は動かす量に比例させる（途中で折り返す量は使えない）。`--angle 120` で全体の回転角を渡すと角度の列を足す
  - `--save cam.csv` か `cam.xlsx`・`cam.npz`・`cam.json` にエクスポートする。物体距離の無限遠は csv では `inf`
- 図は、角度（渡さなければ位置）に対する群の移動と、動かす量の値。GUI では「カムの表」

## ユニバーサルプロット

- `universal-plot`（OpticStudio の Universal Plot 1-D・2-D 相当）: メリットファンクションの項 1 つの値を、変数を振って描く。
  - 量 `--term`: メリットファンクションの項の JSON（`optimize --term` と同じ形。[最適化](optimize.md)の項の表）か、OpticStudio の演算子の行
    （`EFFL 0 1`・`RSCE 3 0 0 1` のように名前と Int1・Int2・Hx・Hy・Px・Py…。.zmx のメリットファンクションと同じに項へ写す。写せない演算子は
    エラー）。省くと `{"type": "spot", "field": 1}`（視野 1 の多色の RMS スポット半径）。目標の要る項（近軸量など）で目標を省くと
    目標 0 を足す（値は目標に依らない）。値はメリットファンクションのエディタと同じで、目標のある項は量そのもの、ない項は RMS。
  - 横軸 `--x`: システムのパラメータの名前（`3.t`・`STOP.r`・`G1.shift`・`wave1`・`fy2`・`temp` など、[パラメータ](params.md)と同じ。
    GUI のシステムのパネルの「パラメータ」と同じ名前）か、`@` を付けた項の鍵（`@px`・`@py`・`@freq` など。`@hx`・`@hy` は項の視野を
    正規化視野 [hx, hy] にし、もう一方は項の視野が [hx, hy] ならその値、なければ 0）。省くと像面の手前の面の厚み（焦点ずれ）。
  - 範囲 `--x-min`・`--x-max`（省くとパラメータは今の値の ±10%、今の値が 0 なら ±1。`@px`・`@py`・`@hx`・`@hy` は −1〜1）と点の
    数 `--x-steps`（デフォルト 21）。`--y`・`--y-min`・`--y-max`・`--y-steps`（デフォルト 11）を渡すと 2-D。
  - 点ごとにパラメータを変えたシステムを作り直して項を評価する（厚み・曲率のソルブ、ピックアップは解き直す）。評価できない点
    （光線が届かない・全反射など）は `values` を null にし、理由を `warnings` に書く（最初の 8 点、ほかは数だけ）。
  - 結果: `x_values`・`y_values`、`values[iy][ix]`（1-D は 1 行）、今のシステムの値 `now` と変数の今の値 `x_now`・`y_now`、`min`・`max`。
    演算子の行から写したときは元の行 `operand` と写した項 `term`。
- GUI では解析の一覧の「表・システム」の群。1-D は線の図（今のシステムの点を印で）、2-D は色の図（縦横の軸の単位は別なので縦横比は固定しない）。

## 偏光の瞳の図・透過率・透過の扇・偏光の位相収差・偏光の光線追跡

コーティング（システムのコーティングファイル）・境界の Fresnel の損失・媒質の内部透過率を入れた偏光追跡の解析。電場の x・y は面のローカル座標。

入射の偏光は、何も書かなければ 5 つともシステムの入射偏光（`input_pol`。デフォルトは偏光なし）で、MTF・点像などの `--polarization` と
同じ光になる。その解析だけを別の偏光にするには、Jones ベクトル `--jx`・`--jy`（規格化する）と位相 `--phase-x`・`--phase-y` [deg] を書く
（どれかを書けば、省いた `--jx` は 0、`--jy` は 1、位相は 0）。1 つの偏光でしか求まらない `pol-pupil-map`・`pol-phase`・`pol-ray-trace` は、
システムが偏光なしなら y の直線偏光で計算する。使った偏光は結果の `input` に出し（`from` は `system` = システム、`settings` = 解析の設定、
`assumed` = システムが偏光なしなので y とした）、図の下にも書く。

- `pol-pupil-map`（OpticStudio の Polarization Pupil Map 相当）: 面 `--surface`（省くと像面）を通った後の電場を、瞳の
  `--sampling` × `--sampling` 点（奇数、デフォルト 17）のグリッドの、瞳の中の点で出す。点は Px の小さい順、同じ Px では Py の小さい順。
  強度は |Ex|² + |Ey|²、位相は Ex の位相 − Ey の位相 [deg]（片方が 0 なら 0）、楕円の向きは x 軸からの 0〜180°、長軸・短軸の
  半径。透過率は瞳の点の |Ex|² + |Ey|² + |Ez|² の平均（ケラレた光線は 0）。
- `transmission`（同じく Transmission 相当）: 視野・波長ごとに n × n（`--sampling`、デフォルト 32）の瞳のグリッド
  （Px, Py = −1 + 2i/n、OpticStudio と同じく原点に対して非対称）の光線の強度の平均（瞳の外・ケラレた光線は 0）、波長の
  ウェイトでの平均、主光線の各面の後までの累積の透過率（`chief_total`）とその面だけの透過率（`chief_relative`。前の媒質の内部
  透過率とその面の境界）。偏光なしは入射の x・y の偏光の平均。システムに偏光を決めてあるときに偏光なしの値を見るには `--unpolarized`（`transmission-fan` も同じ）。
- `transmission-fan`（同じく Transmission Fan 相当）: 瞳の y 軸（タンジェンシャル）と x 軸（サジタル）の −1〜1 の
  2 `--points` + 1 点（デフォルト 100）の光線の像面での強度 |E|²。視野 `--field`・波長 `--wave` を省くと全部。ケラレた光線は null。
- `pol-phase`（同じく Phase Aberration 相当）: 像面の電場の x・y 成分の位相を、サジタル（Px）・タンジェンシャル（Py）の扇の
  2 `--points` + 1 点（デフォルト 200）で、波長単位（±0.5 に折り返す）で出す。光路長は入れず、コーティング・Fresnel・ミラーの位相
  だけ。位相は遅れを正にとる。基準は OpticStudio と同じく各扇の主光線の両隣（±1/points）の光線の位相の平均で、主光線で 0 の
  成分にも基準がある。主光線そのものは 0（ケラレたときは `null`）。
- `pol-ray-trace`（同じく Polarization Ray Trace 相当）: 1 本の光線（正規化視野 `--hx`・`--hy`、瞳 `--px`・`--py`、波長
  `--wave`）の面ごとの表。前の面からの道のり τ（面 1 は無限遠の物体なら面 1 の z = 0 の面から）・吸収係数・内部透過率・伝搬の
  位相の係数 exp(−i 2π n τ / λ)、交点・入射と出射の向き・入射角と出射角の cos・法線（z 成分が負の向き）・S と P の向き
  （S = 法線 × 入射の向き、P = 入射の向き × S、出射の P は出射の向き × S）、境界の前後の電場（x・y・z と s・p）と強度、
  強度の反射率・透過率・吸収と二色性、振幅の係数を 2 通り（`field_r`・`field_t` は `coating-curve` と同じコーティングの入射側の面が
  位相の基準、`ray_r`・`ray_t` は偏光追跡でかける値で層の位相込み。屈折面の反射はコーティングの外側（空気の側）の面が位相の基準）、
  x・y 成分の位相の差と偏光の楕円。`--global` で位置とベクトルをグローバル座標（グローバル基準面から）に。複屈折材と
  ユーザー定義の Jones の面は扱わない。
- 照合: OpticStudio 2026 R1.01 の 5 種類の表（コーティングなしと COATING.DAT のコーティングを付けた 2 枚組、軸上・軸外の視野、
  直線・円・楕円の偏光と偏光なし）と、表の桁の丸めの範囲で一致する。
- OpticStudio との違い: `transmission` の x・y の直線偏光の結果は、軸外の視野で OpticStudio と逆の向きに 2.5e-5 ほど違う
  （偏光なしは 7e-6 でグリッドを細かくすると縮む。同じ光線の `pol-pupil-map` と主光線の表は丸めまで合うので、理由は分かって
  いない）。
- OpticStudio との違い（`pol-ray-trace`）: 直線偏光の楕円の向きを、OpticStudio は 180° − 向きで出すことがある（45° の直線
  偏光を 135° に。同じ表の中でもそろっていない）。lensbench は電場の向きのとおり。振幅が 0 の成分・係数の位相を OpticStudio
  は 0 か π（符号付きの 0 から）で出すが、lensbench は 0。
- GUI では解析の一覧の「表・システム」の群（瞳の図は偏光の楕円、透過率は視野に対する線、扇と位相収差は線の図、偏光の光線追跡は表）。

## 分散（群路長・群遅延・GDD・TOD）

広帯域の光源・短パルスのシステムで、光束ごとの群路長と分散をそろえるための表。OpticStudio に相当する解析は無い。

- `dispersion`: 1 本の光線（正規化視野 `--hx`・`--hy`、瞳 `--px`・`--py`、デフォルトは軸上の主光線）の、中心波長 `--wave`
  （省くと主波長）での位相の光路長 P [mm]、群路長 P − λ dP/dλ [mm]、群遅延 [fs]、群遅延分散 GDD = λ³/(2πc²) d²P/dλ² [fs²]、
  3 次分散 TOD = −λ⁴/(4π²c³) (3 d²P/dλ² + λ d³P/dλ³) [fs³]。区間ごとの寄与（`segments`。媒質・長さ・屈折率・群屈折率）の和が
  合計（`total`）。始まりは無限遠の物体なら面 1 の z = 0 の面、有限の物体なら物点、終わりは像面。光線が戻って進む虚の区間
  （次の面の交点が後ろにある区間）の長さは負。回折の面が足す位相の光路長 (λ/2π)Φ は P に入れない（群路長・GDD・TOD には効かない）
- 屈折率は真空に対する値（システムの相対屈折率 × システムの温度・気圧の空気の屈折率）で、空気の区間も数える。光線の `turn`・
  ミラーで折り返す道も、区間をそのまま足す
- 波長の微分は、中心波長で追跡した道のまま、分散式（AGF の 1〜13・温度と気圧の換算・モデルガラス・nd と vd のずれ・`dn`・`disp`）
  から正確に求める（差分ではない）。拡張の材料（屈折率の式を持たない）だけは差分で、注意が出る
- 道そのものが波長で変わる分（プリズム対・回折格子対の角度分散）は合計に入らない。その GDD を `path_gdd` に出し、合計の GDD の
  0.1 %（か 1 fs²）より大きければ注意を出す。`path_gdd` は、光路長を交点の位置の関数とみたときの 2 階微分（ヘッセ行列）から
  解析的に求める（道は光路長が停留する所なので、道の波長の微分は差分なしで決まる）。位相を持つ面（Binary 2・Binary 1・回折格子・Fresnel）・理想レンズ・
  ユーザー定義の面・複屈折材を通る光線だけは、中心波長の ±0.1 %・±0.2 % で、中心波長の光線と同じ点に着く光線（瞳の座標を合わせる）を
  追跡し直した区間の長さの変化からの 5 点の差分の見積り（解析的な形と相対 5e-5 ほど、焦点のすぐ近くでは 1e-3 ほどで合う）で、ずらした波長で
  光線が通らないか別の面を通るときは `path_gdd` が null で、注意だけ出す（中心波長の量は求める）。位相は決まった 2 点の間で測る:
  入射の平面波の上の始まりから、中心波長の光線の着く点まで（波長で着く点が像面の上をずれた分は入れないので、像面の向きによらない）
  着く点を固定した幾何光学の値は −n (dx/dλ)ᵀ K (dx/dλ)（dx/dλ は着く点の横の色ずれ、K は波面の曲率、n は像側の屈折率）の
  項を持ち、焦点（曲率 → ∞）で発散する。実際の波面の曲率は回折で頭打ちになるので、この項の曲率を、曲率の主方向ごとに幾何光学の
  焦点を腰にしたガウスビームの曲率 κ / (1 + (κ z_R)²) に置き換える（z_R = λ₀ / (π n θ²)、θ は最後に光を曲げる面での光束の
  半径から焦点へ向かう開きの半角）。値は焦点を通して連続で、焦点では 0、焦点から離れると幾何光学の値につながり、平行の光束
  （プリズム対・回折格子対の干渉計の腕）は変わらない。一様な瞳の光束をガウスビームで近似した値なので、焦点の近く（焦点までが
  z_R より短い）で置き換えた分が注意の線より大きければ、焦点までの距離・z_R・置き換えで変わった分を注意に出す。幾何光学の焦点の
  ごく近く（P0 の軸上で 1 nm ほど）は、発散する 2 つの値の差なので、置き換えた後の値に n (dx/dλ)² / (2 z_R) の程度の誤差が残る。
  焦点の近くでずらした波長の光線が通らなければ `path_gdd` は null
- `--other` に別の光束（.zmx はコンフィグの番号、プロジェクトは光束か状態の名前）を書くと、その光束の合計と差（この光束 − 相手）も出す。
  相手の光束に同じ中心波長（相対 1e-9 の違いまで）が要る。
  メリットファンクションの項 `dispersion` と `diff` で、2 本の光束の群路長・GDD・TOD の差を 0 にする最適化ができる（[最適化](optimize.md)、サンプル
  `examples/projects/P21_dispersion_balance.json`）
- GRIN と複屈折材の媒質は扱わない（エラー）
- GUI では解析の一覧の「表・システム」の群（表）
