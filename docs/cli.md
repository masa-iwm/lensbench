# 使い方（CLI）

視野・波長・コンフィグの番号は 1 始まり。`--json` で JSON 出力。`--threads N` で追跡・解析のスレッド数（1 で逐次。
外側でプロセス並列にするとき用。結果はスレッド数によらず同じビット（CPU の種類による末尾の桁の違いは
[数値の再現性の約束](numerics.md)）。Rust からは `lensbench_core::with_threads`）。
`--max-memory SIZE`（`8G`・`512M`・`50%` など。省略で環境変数 `LENSBENCH_MAX_MEMORY`、無ければ実メモリの半分）で解析が使ってよい
メモリの上限。点の数が多すぎて配列が上限を超える解析は、計算を始める前にエラーの符号 `resource.memory` で止まり、掃引と非順次の追跡は上限に収まる数ずつ点・光線を並列に求める
（Rust からは `lensbench_core::mem::with_budget`）。
ガラスカタログは `--glass-dir`・環境変数 `LENSBENCH_GLASSCAT` の後に、exe の隣の `catalogs/glass` があればそこも探す
（GUI のデフォルトのカタログと同じ配置）。どこにも無いカタログは同梱の SCHOTT・OHARA（分散式・熱膨張・密度だけ、内部透過率なし）を使い、注意を出す。
`lensbench version --json` で版とビルドの身元（組んだコミット・未コミットの変更があったか・プロファイル・対象・rustc、拡張を足した exe か。
Python の `lensbench.__build__` と同じ中身）。結果をどのビルドで出したかを残すとき、キャッシュの鍵にするときに使う。

```
lensbench info     system.zmx --glass-dir <AGF のフォルダ>
lensbench spot     system.zmx --field 2 --wave 1
lensbench wavefront system.zmx --n 64
lensbench zernike  system.zmx --kind fringe --terms 37
lensbench mtf      system.zmx --freqs 0,50,100 --wave 2
lensbench mtf      system.zmx --max-freq 200 --freq-steps 40     # 周波数を省いたときの上限と分割数（既定は遮断周波数の 0.95 倍・20 等分）
lensbench mtf-focus system.zmx --field 1 --freqs 50,100 --range 0.05 --points 11
lensbench mtf-field system.zmx --freqs 30,60 --points 11
lensbench mtf-map  system.zmx --freqs 50 --nx 11 --ny 11 --method geometric --diff-limit   # 視野の格子の MTF（MTF Map）
lensbench rms-map  system.zmx --nx 11 --ny 11                    # 視野の格子の RMS（RMS Field Map）
lensbench iris-table system.zmx --f-numbers 2,2.8,4,5.6 --freq 30 # 絞りごとの性能（F 値 × 像高の MTF、使える像高、焦点移動）
lensbench full-field-aberration system.zmx --aberration coma     # 視野のグリッドの Zernike の収差（Full-Field Aberration）
lensbench surface-mtf system.zmx --field 1 --pupil 64 --part modulus   # 2 次元の OTF（Surface MTF）
lensbench rms      system.zmx --vs field --points 11 --reference centroid
lensbench ray-fan  system.zmx --field 3 --rays 20                # 収差図（ほかに opd-fan・pupil-fan・field-curvature・longitudinal・lateral-color・focal-shift・grid-distortion・seidel）
lensbench footprint system.zmx --surface 5                       # 面の上の光束の範囲（ほかに relative-illumination・vignetting）
lensbench gaussian-beam system.zmx --waist 0.5 --surf1-to-waist -20 --m2 1.2   # 近軸ガウスビーム（各面のビーム径・ウエスト・広がり角）
lensbench fiber-coupling finite.zmx --na-source 0.1 --receiver 0,0.05   # 単一モードファイバの結合効率（有限物体）
lensbench optimize system.zmx --var 8.t --var "6.c=0:0.05" --merit wavefront --out opt.zmx
lensbench optimize project.json --iters 50                        # プロジェクトの design.optimize（GUI の保存）を土台に、与えた引数だけ上書き（zoom も design.zoom、focus-curve も design.focus_curve）
lensbench tolerance project.json --set '{"preset":"precision","compensators":["9.t"]}' --trials 500   # --spec が無ければプロジェクトの design.tolerance に重ねる（swap も design.swap）
lensbench zoom     zoom.json --var G2.shift --var G3.shift --efl 95,110,130 --steps 3
lensbench swap     project.json --spec swap.json --lens-catalog lenses --top 10
lensbench psf      system.zmx --field 2 --pupil 64 --image 128 --save psf.npz
lensbench geo-mtf  system.zmx --freqs 0,50,100 --diff-limit
lensbench huygens-mtf system.zmx --field 3 --pupil 128 --image 256
lensbench encircled system.zmx --field 1 --diff-limit            # 包囲エネルギー（--method geometric・huygens、--shape x・y・square）
lensbench line-spread system.zmx --field 2 --method geometric    # 線像・縁像（x・y）
lensbench color-psf  system.zmx --plot points.svg                 # 色つきの点像（波長の色で重ねる）
lensbench color-focus system.zmx --field 2 --plot focus.svg       # 色つきのスルーフォーカスの断面
lensbench bokeh system.zmx --distance 1000,10000 --infinity --plot bokeh.svg  # 手前と奥の点のボケ（ピントは文書のまま）
lensbench camera-correction system.zmx --freqs 10,30 --plot corrected.svg  # 歪曲・倍率色収差・周辺光量をカメラ内で補正した後の性能
lensbench coatings system.zmx --coatings coat_tables.ctab
lensbench coating-curve system.zmx --surface 3 --vs wavelength --angle 45   # 面の膜の反射率・透過率・吸収・二色性・位相・リタデーション（入射角か波長に対して）
lensbench surface-map system.zmx --surface 2 --data curvature --dir sagittal --remove bfs   # 面の形の図（矢高・曲率・傾き・位相）
lensbench surface-section system.zmx --surface 2 --data sag --angle 90   # 面の形の断面
lensbench sag-table system.zmx --surface 2 --step 0.5                 # Sag Table（矢高・最適球・削る深さ）
lensbench system-summary system.zmx --plot summary.svg             # System Summary Graphic（要点の表とレイアウトを 1 枚に）
lensbench state-compare zoom.json                                 # 全部の状態の焦点距離・F 値・全長・RMS スポットを並べる
lensbench motion-curve zoom.json --points 31 --freq 40            # ズーム全域の焦点距離・RMS スポット・MTF・歪曲・周辺光量と、いちばん悪い位置
lensbench motion-check zoom.json --min-gap 0.3                    # ズーム全域で、要素の間隔・機構部品の当たり・可動域・カムの折り返しととびを見る
lensbench cam-table zoom.json --angle 120 --save cam.xlsx          # カムの角度ごとの群の移動量
lensbench universal-plot system.zmx --term "EFFL" --x 3.t             # ユニバーサルプロット（評価関数の項を変数に対して。--y で 2-D）
lensbench universal-plot system.zmx --term '{"type":"mtf","field":1,"freq":30,"dir":"tan"}' --x @hy --y 5.t
lensbench pol-pupil-map system.zmx --field 2 --jx 1 --jy 1 --phase-y 90   # 瞳の偏光の楕円（円偏光の入射）
lensbench transmission system.zmx --sampling 64                    # コーティング・Fresnel・内部透過率を入れた透過率
lensbench transmission-fan system.zmx --field 3                    # 透過の扇（タンジェンシャル・サジタル）
lensbench pol-phase system.zmx --field 2 --jx 1 --jy 1             # 偏光による位相収差
lensbench pol-ray-trace system.zmx --hy 1 --py 0.5 --jx 1 --jy 1    # 1 本の光線の偏光追跡の面ごとの表
lensbench info     project.json --state near
lensbench info     project.json --state near+test                  # 状態を当ててから、光束 test の経路・折り返しを選ぶ（状態+光束）
lensbench catalog-add my.json --name "L2" --from system.zmx --lens 2
lensbench catalog-list my.json
lensbench catalog-search lenses --kind polarizer --spec wavelength_nm=633 --spec "extinction_ratio>=1000"
lensbench catalog-search lenses --fits 25.4                    # 径 25.4 mm の素子が入るチューブ・マウント・ケージ板
lensbench catalog-step item.step --json                       # 品の STEP を測る（枠付きの品はガラスと枠、機構部品は穴・長さ・外径・ねじ・ロッドの間隔）
lensbench catalog-step h45.step --hold 25.4 --fold --json    # 45°・直角のマウントとして測る（斜めの素子の穴と、入る・出る 2 本の穴の軸。枠は fold か、素子の表が外に出たマウントなら incidence を持つ）
lensbench cad-step --catalog thorlabs.json --item CP02F       # 品の公式の STEP を 1 件だけ取ってキャッシュし、簡易外形と比べる
lensbench layout project.json --mech-detail --out tubes.glb --out tubes.step   # 機構部品を取った STEP の詳しい形で
lensbench mech-check project.json --rays 4000                  # 機構部品（チューブ・ケージ板）で切れる光線の割合
lensbench range-check project.json                            # 状態・光束ごとに、動かす量の範囲の外・機構の当たり・ケラレ
lensbench glass-near system.zmx                                # モデルガラスの面ごとに、近い実在のガラスと、替えただけのときのメリットファンクション（最適化しない）
lensbench glass-near system.zmx --surfaces 3 --catalogs SCHOTT,OHARA --count 5
lensbench mtf      system.zmx --at iris=5.6                    # F/5.6 まで絞って解析する（ファイルは変えない）
lensbench coat-kinks scan.ctab
lensbench coat-model measured.ctab --out coat_models.lbcm --kinks 0.45,0.5
lensbench layout   system.zmx --out layout.svg --out layout.png --out lens.glb --out lens.step
lensbench drawing  system.zmx -o drawings.html --tolerance tol.json   # 特注の要素の ISO 10110 の図面（球面でない面の式・係数と矢高の表）
lensbench report   project.json -o report.html                       # プリスクリプション・レンズ・部品表・カーディナルポイント・解析の図を 1 つの HTML に（印刷で PDF）
lensbench layout   project.json --notes all --out layout.svg --out layout.dxf   # 品の名前・型番の引き出し線と主な間隔の寸法線を書く
lensbench layout   project.json --background transparent --out layout.svg --out layout.png   # 背景を透明に
lensbench layout   project.json --whole-rays --out layout.svg    # 途中でケラレる光線を描かない（除いた数は --json の hidden_rays_2d）
lensbench layout   project.json --beam-paths all --out paths.svg     # BS の経路を重ねて描く（--states・.zmx は --cfgs も）
lensbench zmx      project.json --beam-paths all --out paths.zmx     # 経路ごとに 1 コンフィグの .zmx
lensbench zmx-beams paths.zmx --out project.json                    # 腕ごとのコンフィグの .zmx を BS と往路を戻るミラーのプロジェクトに（コンフィグ k が光束 C<k>）
lensbench motion zoom.json --write zoom.json   # 状態からズーム・フォーカスの動きの表を作る（zoom.md）
lensbench focus-curve lens.json --var G2.shift --near 300 --write lens.json   # 物体距離ごとのフォーカス群の位置を解いて、フォーカスの動きにする（zoom.md）
lensbench merge-states wide.zmx mid.zmx tele.zmx --out zoom.json   # 位置ごとに分かれたファイルを 1 つのプロジェクトの状態にまとめる
lensbench from-table patent.txt --out lens.json                    # 特許の処方の表（Optical Bench のテキストも）から状態つきのプロジェクトを作る
lensbench layout   project.json --beams all --out beams.svg          # プロジェクトの光束（beams）を重ねて描く
lensbench beams    project.json                                      # 光束の表（透過・けられ・主光線の光路長と参照との差）
lensbench power-budget project.json                                  # 光量の通し計算（光源のパワーをブロックごと・センサの画素の電子数まで）
lensbench irradiance project.json --area light                      # 像面の照度分布 [W/mm²]（カメラがあればセンサ全体の図と画素の電子数。--area light で光の広がりに合わせる）
lensbench irradiance project.json --area light --method diffraction # 同じ図を、回折を入れて計算する（焦点の近く）
lensbench source-waves project.json --count 5                       # 光源のスペクトル × 検出器の QE から波長とウェイト（GUI の「光源から」と同じ。プロジェクトは変えない）
lensbench bom      project.json --save bom.csv                       # 部品表（品ごとの個数。--by placement で置いた品ごとの大域の座標）
lensbench rays     system.zmx --fan grid --rays 7 --save rays.npz
lensbench zernike  system.zmx --save zernike.csv
lensbench ghost    system.zmx --coatings coat_models.lbcm --out ghosts
lensbench nsc      system.zmx --grid 31 --pixels 128 --reflections 2  # 非順次の追跡（検出器の照度・経路ごとのパワー・収支）
lensbench pst      project.json --angles 0,10,30 --grid 201             # 迷光の PST（角度ごとの点光源透過率と効く経路）
lensbench pop      system.zmx --surf 7 --out-n 64 --out-half 0.02 --save psf.npz
lensbench pop-beam system.zmx --beam gauss --waist 0.5 --start 1 --save beam.npz   # 系をまたぐ POP（面ごとに伝える）
lensbench pop-beam system.zmx --beam file --beam-file in.zbf --end 8 --save out.zbf    # OpticStudio のビームファイルから始めて、結果もビームファイルに
```

**腕ごとのコンフィグの .zmx（zmx-beams）**: キューブの BS に入り、片方の腕のミラーで同じ面を戻ってキューブを出る、をコンフィグごとに
書いたコンフィグの .zmx（戻りの面も書き並べ、通らない腕の面は IGNR で無視したもの。`zmx --beam-paths` のエクスポートも同じ形）を、
BS の腕の先に往路を戻るミラー（`back`）を置いたプロジェクトに読み替える。コンフィグ k は光束 `C<k>`（経路は往きと戻りの分ける面の
T・R、状態 `Config k`）。コンフィグごとの絞りは状態の `set` のブロックの `stop`。戻りの面が往路の面と合わない（往路を戻らない）、
ミラーで何度も往復する、などの形はエラー。

**位置ごとのファイルを状態に（merge-states）**: ズームやフォーカスの位置ごとに分かれた同じレンズのファイル（.zmx・.json）を、1 つの
プロジェクトの状態にまとめる。1 つ目のファイルが基本で、ほかは違う値（間隔・面の値・ガラス・絞り・開口・視野・波長など）だけを
状態に書く。状態の名前はファイル名の共通の部分を除いた所（`lens 24mm.zmx`・`lens 70mm.zmx` なら `24mm`・`70mm`）。コンフィグや状態の
あるファイルは、その 1 つごとに状態にする。まとめた後の状態ごとのシステムが元のファイルと同じことを確かめてから書く。要素の数・種類や
面の数が違う、ソルブやピックアップ・インポートの中の群の数・コーティングのファイルが違うなど、状態で持てない違いがあるときは、どこが違うかを出してエラーにする。
システムの結果を変えないもの（名前、最適化などの設計の設定、変数の範囲、部品表の欄、画面の設定）は 1 つ目のファイルのものだけを残す。

**特許の処方の表から（from-table）**: 面の表・非球面係数・可変間隔の表の文字から、状態つきのプロジェクトを作る。書き方と、作ったシステムの
確かめ方は[特許の処方から始める](lens-table.md)。

**絞りの位置（`--at iris=5.6`）**: ファイルを変えずに、システムを F/5.6 まで絞って解析する。.zmx・システムファイル・プロジェクトのどれにも使える。

- F 値の意味は開口の書き方で決まる。入射瞳径・像側 F 値・絞り径（Float by Stop Size）で書いたシステムは像側の F 値（焦点距離 / 入射瞳径）、
  近軸作動 F 値・物体側の NA・コーン角で書いたシステムは近軸の作動 F 値。無限遠の物体ではどちらも同じ
- 変えるのは開口だけで、レンズの径（自動のクリア半径も）は開放のときのまま。絞るほど周辺光量のケラレが減る様子がそのまま出る。
  文書の開口を小さく書き換えたときは、自動のクリア半径が絞った光線に合わせて小さくなるので、縁のケラレの量が違う
- 視野のケラレ係数は、絞った瞳で求め直す。開口で値の変わるソルブは開放で解いた値のまま、ガウスのアポダイゼーションは光の強さの分布が変わらないように係数を直す
- 開放より明るい F 値は開放で止めて、注意を出す。アフォーカルのシステムは F 値が無いのでエラー
- 重ねて描く状態・コンフィグや `--compare` の相手にも同じ F 値を当てる。ファイルの値で回す `optimize`・`tolerance`・`drawing`・`make-thermal`・`zmx-beams` では使えない（エラーになる）

**動きの位置（`--at zoom=50 --at focus=800`）**: プロジェクトの[動き](project-file.md#動き)の表から、選んだ位置の値を当てて解析する。ファイルは変えない。
位置の単位は動きの横軸（焦点距離・倍率・物体距離）で、無限遠は `focus=inf`。`iris` と一緒に使える（動きを当ててから絞る）。
フォーカスの表がズームの位置で変わるとき、ズームの位置を省くと、`--state` の状態の印の位置を使う。重ねて描く状態では、状態ごとの印の位置になる。

**途中の面での評価（`--image-at L1:1 --image-offset 2.5`）**: 像面で決まる解析（spot・wavefront・mtf など）を、ファイルを変えずに、途中の面を通った
直後の光で計算する。`--image-offset` は面から像面までの距離 [mm]（光の進む向きが正）か `focus`（近軸の焦点）、`--image-afocal` は平行光として評価する。
光は元のシステムと同じ。くわしくは [途中の面での評価](analysis.md#途中の面での評価像面を途中の面に置く)。

**デフォルトが真の旗**: デフォルトで入っている真偽の設定（`relative-illumination`・`vignetting` の `--remove-vignetting-factors`）は、
`--remove-vignetting-factors=false` で切る（`=` で付ける。値なしと `=true` はデフォルトと同じ）。ほかの真偽の旗は値を取らず、付けると入る。

**負の数**: `--dist -5`・`--pmag -0.5` のように値として渡せる（`--center -1,2` のような数の並びも）。

**設定のファイル**: 解析のサブコマンド（spot・mtf・zernike など、設定を旗で受けるもの）は `--params-file settings.json` で
設定をまとめて渡せる。中身は JSON のオブジェクトで、鍵は旗の名前のハイフンを下線にしたもの（`{"terms": 37, "field": 2}`。
GUI・`serve` の `analyze`・Python の設定と同じ名前）。コマンド行で明示した旗がファイルより優先し、旗のデフォルト値はファイルを
上書きしない。ファイルの中の相対パスはファイルの場所から読む。真偽の旗（`--diff-limit` など）はファイルで `true` に
すると、コマンド行から外せない。知らない鍵はエラー。

**図のエクスポート**: 図の記述を作る解析（スポットダイアグラム・MTF の系統・スルーフォーカス・フィールド MTF・幾何 MTF・RMS・包囲エネルギー・
線像・横収差と OPD と瞳収差の扇・像面湾曲と歪曲・縦収差・倍率色収差・色の焦点ずれ・相対照度・ケラレ図・Zernike と視野・
近軸ガウスビーム・コーティングの特性の折れ線、波面・PSF・MTF Map・RMS Field Map・Surface MTF・Full-Field Aberration・面の図・
2-D のユニバーサルプロット・干渉縞・POP・イメージシミュレーションの色の図、Zernike 係数・ザイデル係数の棒、面の断面・Sag Table・
1-D のユニバーサルプロット・偏光の瞳の図・透過率・透過の扇・偏光の位相収差・グリッド歪曲・フットプリント）は
`--plot out.svg` で図を SVG に書く（`lensbench mtf sys.zmx --plot mtf.svg`）。GUI・レポートと同じ図の記述を、GUI と同じ描き手で描く。
見方が複数ある図（視野ごとの波面・PSF、スルーフォーカスの周波数、RMS の量など）は全部を縦に並べる。色の図は色の帯つきで、
画素は SVG に埋めた PNG。図に要る設定（波面のグリッドなど）は `--plot` のときに足す。文字はエラーの文と同じ言語。
結果は今までどおり標準出力・`--save` に出る。

**比較の基準（`--compare <FILE>`）**: どの解析のコマンドにも付く。同じ読み方（`--glass-dir`・`--cfg` など）と同じ設定で相手のシステムでも計算し、
結果の JSON の値の鍵 `k` の隣に相手の値 `k_other` と差 `k_diff`（今 − 相手）を並べる（数・数の並び・地図の行。視野の番号・グリッドの点数などの整数は
差を出さず、同じならそのまま・違えば相手の値だけ。`unit` が違えば差なし）。頭に `"compare": {"with": 相手のファイル名, "diff": "this - other"}`。`--plot` と一緒なら
相手を図に重ね、色の図は相手と差の見方を足す（`lensbench wavefront a.zmx --compare b.zmx --plot wf.svg`）。`--save` は今のシステムの結果だけ。
横軸（MTF の周波数など）が自動で、2 つのシステムで違うときは、相手を今の横軸で計算し直してから引く（できない解析は補間）。
対応した解析と横軸の扱いは [GUI の比較の基準](gui.md#文書のタブと比較の基準) の表

**エラーの文の言語**: 英語が元で、日本語の表示では訳す。`LENSBENCH_LANG=ja`（日本語）・`en`（英語）で選び、無ければ OS の言語。
解析の結果の JSON の `warnings` は言語によらず英語の文で、標準エラーに出すときに訳す。

**STEP の測りの規格**: 品の STEP から寸法を測るときのねじ・ロッドの間隔の表は同梱のもの。環境変数 `LENSBENCH_STEP_STANDARDS` に JSON のファイルを与えると足せる（書き方は [プロジェクトファイル](project-file.md) の STEP の測りの段）。

**終了コード**: エラーの種類で分かれる（`lensbench --help` の末尾にも同じ表）。エラーの文の次の行に `hint:`（日本語の表示は `案内:`）で次の手を出すことがある。

| コード | 意味 |
|---|---|
| 0 | 成功 |
| 1 | 失敗（システム・値の不正、計算の失敗、`verify` の不一致、一部の品・コーティングの上げ・取り・読みの失敗。一部の失敗は結果を出したうえで 1） |
| 2 | 使い方のエラー（引数・設定ファイル。`run` の設定のエラーも） |
| 3 | ファイルが無い・読めない・書けない（結果を標準出力に書けないときも） |
| 4 | 未対応の機能（.zmx の未対応の面・項目など、[.zmx の読込の約束](zmx.md)） |
| 127 | `run`: Python が見つからない |
| 130 | 中断した |

**システムの出力先（`--out`）**: `convert`・`make-thermal`・`optimize`・`tolerance` は、拡張子が .json ならシステムファイル、.zmx なら .zmx を書き、
ほかの拡張子はエラーにする（`zmx`・`elements` は .zmx だけ）。システムファイルにはブロック・状態・光束が無いので、読んでいるプロジェクトを
出力先にするとエラーにする。解析の結果・図・レポートも、読んでいるファイルの上には書かない。どちらも計算の前に確かめる。

`--save` の中身は `--json` の有無によらず同じ（画面の文字の出力だけ要点に絞る）。

この CLI を組み込んだ exe（非公開版など）は、解析を足せる（`lensbench_engine::register`）。足したサブコマンドも
`serve` の `analyze`・`watch`・GUI の解析で同じに使える。

## 例と出力

例のシステムは `tests/refs/A0`（独自の処方のトリプレット、4 視野・3 波長）。コマンド・出力・図は、ドキュメントを作るたびに CLI を実際に走らせて作り直している（`scripts/docs_examples.py`）。

{{#include gen/sys-A0.md}}

### システムの情報（info）

焦点距離・F 値・瞳などのシステムのデータ。

{{#include gen/info.md}}

### スポット（spot）

視野ごとの RMS・GEO 半径。`--plot` の図の点は値を求めた光線で、`--rings` で細かさが変わる（図は 32 リングまで。超えると注意を出し、
値は指定のリング数で求める）。図の見出しの RMS・GEO 半径は重心から、点の位置は主光線から測る。`--best-focus` で、RMS スポットが最小になる像面の位置も出す（`best_focus`: 今の像面からのずれ `shift`・手前の面からの距離 `distance`（どちらも光の進む向きに正）・面の表の厚み `thickness`・そこでの RMS `rms`。出した視野について視野と波長のウェイトつきで求める）。下の図は同じシステムを `rays --save rays.npz` でエクスポートした像面の交点を描いたもの。

{{#include gen/spot.md}}

### 回折 MTF（mtf）

タンジェンシャル（T）・サジタル（S）の MTF。`--json` で全部の値が出る（図はそれを描いたもの）。

{{#include gen/mtf.md}}

### フィールド MTF（mtf-field）

正規化視野に対する MTF。

{{#include gen/mtf-field.md}}

### スルーフォーカス MTF（mtf-focus）

像面をずらしたときの MTF。

{{#include gen/mtf-focus.md}}

### RMS の視野依存（rms）

RMS スポット半径・RMS 波面収差を視野・フォーカス・波長に対して。

{{#include gen/rms.md}}

### 波面収差（wavefront）と干渉縞（interference）

主光線基準の OPD の P-V・RMS [波]。

{{#include gen/wavefront.md}}

重ねる 2 つの光束は `--beam1`・`--beam2` で選ぶ。省くと、.zmx はコンフィグ 1 と 2、プロジェクトは役割が試料光・参照光の光束、2 本だけの光束（迷光は数えない）、
2 つだけの状態の順に決まる。結果の `path_difference_mm`・`tilt_difference_deg` は、2 本の主光線の像面での光路長の差（光束 1 − 光束 2）とチルトの差（x・y）。
デフォルトの瞳上の縞は、光束ごとの主光線と参照球を基準にするので、腕のチルトと光路長の差は縞に出ない（チルトがあれば注意が付く）。チルトの縞は `--mode detector` で見る。
像面上の 2 本の強度は、偏光なしではどちらも透過率 1 とした値で、分岐比・コーティングは `--polarized` で入る。

`interference --beam2 ref` で参照球との干渉縞（瞳の上、OpticStudio の Interferogram に当たる）。光束の無いプロジェクトで `--beam1` を省くと、
今のシステム（`--state` を付ければその状態）の波面の縞になり、結果の `beam1` は null。光束が 1 本だけならその光束を使う。
`interference --mode detector --beams all`（名前をカンマで区切っても）でプロジェクトの光束を 3 本以上でも像面で重ねる
（多光束の干渉計・裏面反射の重なり。画素ごとに場を足す。偏光なしでは光束ごとの瞳の平均の透過率（コーティング・フレネル・分岐比、解析 `beams` と同じ）を強さにかけ（`beam_weight`）、`--polarized` では電場に入る。`--polarized` の 2 本なら `--beam1`・`--beam2` と同じ）。

{{#include gen/interference.md}}

### Zernike 係数（zernike）

Fringe（デフォルト、正規化なし、37 項まで）か Standard（`--kind standard`、Noll の順、OpticStudio と同じ正規化）の係数 [波]。同じ番号の項でも
値が違う（デフォーカスの Z4 は Standard が Fringe の 1/√3）。`zernike-field` とメリットファンクションの項 `zernike` のデフォルトも Fringe。

{{#include gen/zernike.md}}

### 回折 PSF（psf）

瞳関数の DFT。`--save` の npz を描いたもの。

{{#include gen/psf.md}}

### レイアウト図（layout）

`--out` の拡張子で形式が決まる（2D は svg・png・dxf、3D は gltf・glb・obj・stl、CAD は step）。詳しくは [エクスポート](export.md)。

{{#include gen/layout.md}}
