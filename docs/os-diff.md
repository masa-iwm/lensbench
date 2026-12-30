# OpticStudio との違い

lensbench は OpticStudio（主に 2026 R1.01、26.1）の出力と照合しているが、同じシステム・同じ解析でも値が違う所がある。
このページはその一覧で、違いの種類ごとに並べる。数値・照合の試験・許容差は各ページの該当の節にある（行の終わりのリンク）。

方針: 物理的に正しい方、マニュアルや自分のほかの解析と一貫する方を取る。OpticStudio の出力がそれと食い違うときは合わせず、ここに書く。
読込・エクスポートの約束は [.zmx の読込の約束](zmx.md) に、番号・単位の約束は [番号・単位・省いたときの約束](conventions.md) にある。

## 1. 約束・デフォルトが違う所（設定で合わせられる）

| 解析 | OpticStudio | lensbench | 合わせ方 |
|---|---|---|---|
| MTF・幾何 MTF・Huygens MTF のタンジェンシャル・サジタル | 瞳の y・x の向き | 視野の向き（物理のタンジェンシャル面）。像面を回しても向きは像と一緒に回る。違うのは x の成分のある視野と、像面を z まわりに回したシステムだけ | `--axes pupil`（[回折 MTF](analysis.md#回折-mtf)） |
| FFT PSF・線像・包囲エネルギー・Surface MTF の面 | 主光線に垂直な面 | 像面の上（傾いた視野で目盛りが cos θ′ 分違う） | `psf`・`surface-mtf` は `--plane chief`（[解析](analysis.md#mtf-のまわりの解析)） |
| 線像の「X」 | X に平行な線（y の向きの分布） | `lsf_y`・`esf_y` がそれに当たる | 名前を読み替える（[包囲エネルギー](analysis.md#包囲エネルギー線像と縁像)） |
| スルーフォーカスのずらしの向き（Through Focus MTF・RMS vs Focus） | 座標の +z が正（最後の面の厚みに足す） | 光の進む向きが正（`mtf-focus`・`color-focus`・`rms --vs focus`）。違うのはミラーが奇数枚のシステムだけ。OpticStudio でも Chromatic Focal Shift は光の進む向きが正 | 符号を読み替える（[解析](analysis.md#mtf-のまわりの解析)） |
| Geometric MTF Map | 回折限界を常にかける（設定に無い） | デフォルトではかけない | `--method geometric --diff-limit` |
| Multiply by Diffraction Limit | 円の包囲エネルギーだけに効く（帯・正方形では黙って効かない） | 形ごとの式でかける | 円で比べる |
| Zernike vs Field のフィッティング | 表に出す項の最大まででフィッティングする | `terms` で決める | `terms` を出す項の最大に |
| メリットファンクションの ZERN | Fringe はいつも 37 項でフィッティングする | `fit` 項（デフォルトは 37 以上） | `fit` を合わせる（[最適化](optimize.md#メリットファンクションの項)） |
| デフォルトのスポット・波面のメリットファンクションの求積 | 腕 2·Ring 本 | 腕 4·rings + 2 本（少ない rings でも収束に近い。Ring 2 で 14 % 違う例） | `.zmx` から読んだ行は `quadrature: "opticstudio"` になる |
| 面の形の図のクリア半径の外 | 0 | null | — |
| Biconic の面の無い所（半径より外）の矢高 | 根号の中を 0 とした値 | 値なし（ほかの面と同じ） | — |
| POP の面の扱い（`pop-beam`） | 面を薄い位相板として扱う（曲がった面の後で実光線より 1〜2 % 細い） | 場を実光線の着地点へ写す | `--thin`（[POP](pop.md#システムをまたぐ-poppop-beam)） |
| ガラスの屈折率の環境の補正（新しく作るプロジェクト） | デフォルトは補正しない（Adjust Index Data To Environment が切） | デフォルトは補正する。基準温度が 25 °C のガラス（OHARA・HOYA）は 20 °C でも屈折率がカタログの値と違う。.zmx を開いたときは .zmx の値のまま | `"adjust_index": false`（[プロジェクトファイル](project-file.md)） |
| 定義した視野の間の点のケラレ係数 | 視野の間で段差（x ≠ 0 の視野があると、最も近い視野の係数を使う） | デフォルトは視野の間で連続に補間する | `"vig_interp": "opticstudio"`（[プロジェクトファイル](project-file.md)） |
| 近軸像高の視野の射影 | f tan θ だけ | `"projection"` で f θ・2f sin(θ/2) なども選べる。.zmx には同じ主光線の角度の視野にして書く | デフォルトの `"tan"`（[プロジェクトファイル](project-file.md)） |
| 公差の乱数 | OpticStudio の乱数の列 | 別の乱数。SEED は読むが試行ごとの値は同じにならない（統計は同じ） | 感度・逆感度で比べる（[公差](tolerance.md)） |

## 2. 標本の数・数え方で値が違う所

どれも OpticStudio の標本を上げると lensbench の値に近づく。

- 回折 MTF・PSF の瞳の標本: lensbench は位相を細かく標本化する数を自動で決める。収差の大きいシステムでは OpticStudio のデフォルト（32〜64）より
  ずっと大きい（[回折 MTF](analysis.md#回折-mtf)）。
- Huygens MTF: OpticStudio の自動の像のグリッドは狭く、PSF を覆いきれないと低周波が高く出る。収差の大きいシステムでは値そのものが変わる
  （PSF の直径 1 mm に対しグリッド 25 µm で、67 c/mm が 0.18。グリッドが覆う設定では OpticStudio も 0.001 以下で lensbench と合う）。
  比べるときは像のグリッドが PSF を覆う設定にそろえる。Huygens PSF は瞳 256 で 3e-3〜2e-2。
- MTF vs Field: OpticStudio は FieldDensity 点で求めて 3 次スプラインで補う。同じ点で比べる。
- 幾何 MTF: ピントを大きく外すと lensbench は 0 を通るが、OpticStudio は 0 まで下がらない。幾何の包囲エネルギーは、OpticStudio が刻みの
  数個分より小さい所を均す。
- 像の質のオペランド（MTF*・MSW*・GMT*・STRH・EFNO・RELI）: OpticStudio の Samp を 1 段上げるごとに差が約半分になる。MTH* は Samp 1〜3 で
  大きくずれる（[.zmx のメリットファンクション](optimize.md#zmx-のメリットファンクション)）。
- 相対照度の実効 F 値: OpticStudio のデフォルトの Ray Density 10 では数 % 大きい。ケラレる視野では瞳の標本が粗い
  （[相対照度](analysis.md#フットプリント相対照度ケラレ)）。
- 実光線エイミングをかけた光線: OpticStudio のエイミングは絞りの上で 1e-7 mm ほどまで合わせて止まるので、光線の位置は 2e-7 mm、
  方向は 1e-8、OPD は 2e-3 波まで合う（エイミングなしは丸め誤差まで合う: 位置 1e-11 mm、方向 1e-12、OPD 5e-6 波。OpticStudio 26.1）。
- 像面湾曲のタンジェンシャルの焦点: OpticStudio は主光線と +0.001 の片側の差分、lensbench は中心差分（軸外で 1e-4 mm）。縦収差の瞳 0 の行は、
  OpticStudio が瞳 0.005 ほどの実光線、lensbench は近軸（1e-5 mm）。
- Sag Table の刻みを省いたとき: lensbench は max-y の 1/30。OpticStudio は max-y を狭めると別の決め方になる。

## 3. OpticStudio の出力が、マニュアルや自分の別の解析と食い違う所（合わせていない）

- 絞りより前にチルト・偏心のあるシステムの、実光線エイミングの絞りの半径: OpticStudio は、入射瞳の上端・右端へ向けた片側の光線が絞りに当たる
  座標を、そのまま半径にする。絞りの中心からの主光線のずれが半径に混ざるので、同じ絞りでもレンズを偏心させただけで半径が変わる。
  lensbench は絞りの中心を通る光線のまわりの、両側の光線の半幅にする。レンズに 1° ほどのチルトと 0.1〜0.3 mm の偏心のある
  トリプレットで、半径は OpticStudio が 4.046・4.012 mm（x・y）、lensbench が 4.102 mm。半径を合わせれば、光線は上のエイミングの差で合う。
  同軸のシステム、近軸エイミング、エイミングなしでは差が無い（OpticStudio 26.1）
- Seidel の横収差 TAXC・TLAC: OpticStudio の出力は +C/(n′u′) で、自身のマニュアルの表と逆の符号。lensbench はマニュアルどおり
  （[収差図](analysis.md#収差図)）。
- ミラー 2 枚のシステムのカーディナルポイント: OpticStudio の物体空間の前側焦点・主点は、そこへ向かう光線が平行に出ない点（符号が逆）。像空間は一致
  （[カーディナルポイント](analysis.md#zernike-係数と視野円環の-zernikeカーディナルポイント)）。
- 円環 Zernike の P-V・RMS: OpticStudio は遮蔽の内側も含めた円の上で出す。lensbench はフィッティングに使った円環の上。係数は 8 桁で合う。
- アポダイゼーションのある瞳の Zernike の RMS（重心）・Strehl: OpticStudio の Zernike Coefficients は、チルトをウェイトなしでフィッティングしてから
  分散だけに瞳の振幅のウェイトを入れるので、「分散を最小にする基準点」にならない。lensbench はフィッティングにもウェイトを入れる（自身の RMS vs Field と
  同じ扱い）。Cooke トリプレットの 7° で、RMS の差はガウス 1.5 で 0.3 %、3 で 1.1 %。主光線を基準にした RMS は合う
  （[波面の RMS とアポダイゼーション](analysis.md#波面の-rms-とアポダイゼーション)）。
- Zernike のフィッティングの残りの RMS: OpticStudio は、残りの 2 乗の和を振幅のウェイトの和で割る（分子にウェイトが無い）ので、残りが同じでも
  アポダイゼーションを入れると大きくなる。lensbench の `rms_fit` はウェイトなしの RMS。
- Zernike の頂点の基準と部分開口を一緒に使うとき: OpticStudio はチルトを部分開口の座標に全体の瞳と同じ大きさで足す。lensbench は
  光路差そのもの（部分開口の比を掛けた係数）。
- Full-Field Aberration の見出しの「Width of Y-Field」は X の幅を出す（グリッドは Y の幅どおり）。
- Surface MTF: 0 周波数の値が 1 にならない（0.98〜0.995）。y に傾いた視野の y の周波数の目盛りが、OpticStudio 自身の FFT MTF のタンジェンシャルと
  合わない。lensbench の目盛りは 1 次元の MTF と合う（[MTF のまわりの解析](analysis.md#mtf-のまわりの解析)）。
- 無焦点の Longitudinal Aberration: OpticStudio は同じ近軸の焦点を、像面湾曲・色の焦点ずれとは別の値で出す（−10.83 D に対し +8.67 D）。
  lensbench は 3 つの解析で同じ値。
- 包囲エネルギーのオペランド GENC・GENF（原点が基準）: OpticStudio の値は Frac を動かすと不自然に変わり、GENF が 1 を超える。
- アフォーカル像空間の Seidel の面の DIST: 行の並びで値が変わる。
- スポットのオペランド RSCE: Ring 1 で Hx = 0 のときだけ OpticStudio は重心を引かず、RSCH と同じ値を返す（Hx を 1e-6 ずらすと
  重心を引いた値になる）。アフォーカル系のちょうど軸上も別の計算になり、Ring ごとに値が揃わない。RSRH は瞳の Px > 0 の半分だけで
  計算するので、x にずれた視野で値が狂う（[.zmx のメリットファンクション](optimize.md#zmx-のメリットファンクション)）。
- 面の形: Minimum Volume の球が削る体積の最小から少しずれる。位相の Remove Piston・Power が Zernike のフィッティングと合わない。
  Sag Table の RMS with offset は頂点のずれを逆の向きで入れる。図の Minimum Volume の球は lensbench では面の材料の側
  （[面の形の図](analysis.md#面の形の図断面sag-table)）。
- 偏光の光線追跡: 直線偏光の楕円の向きを 180° − 向きで出すことがある（同じ表の中でもそろわない）。振幅 0 の成分の位相が 0 か π。
- コーティングの解析の Reverse Direction は順次の面では出力が変わらない。lensbench の `--reverse` は面の後ろの媒質から入る光
  （[コーティングの角度・波長特性](analysis.md#コーティングの角度波長特性)）。
- 公差の MPVT（回転の中心）: OpticStudio 26.1 は感度では無視して前の頂点で回す（モンテカルロのシステムでは使う）。lensbench は両方で使う。
  コーティングの公差（TCMU・TCIO・TCEO）が 1 行でもあると OpticStudio の公差解析は結果を書かない（lensbench は今は読まずに警告）。
- ゴースト: OpticStudio の保存するゴーストのシステムは、戻りの経路で傾いた面のチルトを落とす。透過率 GPRT は反射面をコーティングなしのミラーとして
  数える（[ゴースト](ghost.md)）。

## 4. 物理として違う扱いにした所

- 自動のクリア半径（Semi-Diameter の Automatic）: lensbench は、像面まで届く光線が面を通る高さの最大を、瞳の途中の光線も見て取る。
  OpticStudio は瞳の縁の光線だけを見て（回転対称なシステムは視野ごとに 2 本。Fast Semi-Diameters を切ると 8 本以上）、縁の光線が途中で
  止まるときは瞳座標を 0.05 ずつ内へ下げる。縁の光線が一番外を通るシステムでは同じ値になる（相対 1e-7）。強い非球面を重ねたレンズや
  中間像の近くの面では、OpticStudio の値は光線の通る範囲より最大 21 % 小さく、lensbench はその分大きい。自由曲面のシステムでも、
  瞳の全面を見る分だけ大きいことがある（OpticStudio 26.1）。
  光線の一部が途中で止まる（当たらない・全反射）システムでは、止まる光線から瞳座標で 0.05 以内の光線を数えない（すぐ隣の光線は
  大きく曲がって面の遠くを通り、光束の大きさを表さない）。そのため、レイアウトで縁の外を通る光線が少し残ることがある。
- イメージシミュレーション（`image-sim`）: (1) 元の画素の明るさに歪曲による像の面積の比をかける（一様な画像が相対照度になる）。(2) 偶数の画素の画像の
  中心は画素の境目。(3) 元の画素の像を検出器の画素の位置に丸めない（[イメージシミュレーション](analysis.md#イメージシミュレーション)）。
- アポダイゼーションのあるシステムの相対照度・実効 F 値（RELI・EFNO も）: 像面の照度は光の量に比例するので、lensbench は瞳の振幅 A の 2 乗を
  ウェイトにする。OpticStudio 2026 R1.01 の値は A⁴ に当たる（自身のスポットは A²）。Cooke トリプレットの軸上の実効 F 値は、ガウス 1.5・3 で
  lensbench 8.85・12.2、OpticStudio 12.2・17.3。相対照度は軸上との比なので、ケラレの無い視野では 1e-3 以下の差だが、ケラレる視野では違う
  （14° の例で A² なら 0.73・0.84、OpticStudio は 0.83・0.88）。
- 座標ブレークで 180° 回して、光を局所の +z へ戻した（ミラーの無い所では −z へ向けた）システム: OpticStudio は球面・二次曲面の光線を球の
  反対側に当て（半径 20 mm の面で z ≈ 39 mm）、軸上の光線はエラーになり、焦点距離の符号も逆になる。lensbench は頂点の側に当て、負の間隔で
  そのまま続けた同じシステムと同じ結果にする（[.zmx の読込の約束](zmx.md)）。
- 相対照度: OpticStudio は物体の 1 点の光束で求める。収差がとても大きく、像の 1 点に広い視野の光が集まる超広角のシステムでは違う
  （0.964 と 0.81 の例）。
- FFT の PSF・MTF の像の目盛り: 瞳の座標あたりの向きの変化を、参照球の上の点から主光線の像点へ向かう向きの差で決める（FFT の核
  exp(−2πi x·ΔL / λ) の ΔL は参照球の上の位置で決まる）。OpticStudio は瞳の縁の光線の向きの差に当たる値のようで、収差が無ければ同じだが、
  縁の光線が像点から外れるほど違う。大きな焦点ずれでは光線が本当の焦点へ向かうため、光線の向きでは像が (R − δ) / R に縮む
  （R は参照球の半径、δ は焦点ずれ。P1_tilted の例で 0.855 倍、包囲エネルギーが Huygens・幾何より 2 割高く出た）。よく結像したシステムでも縁の光線の
  横収差の分だけ目盛りが違い（A 系・B 系で 0.5〜1 %、球面収差の大きい B2 で 2〜3 %）、MTF の差は A0 の 20° の視野で 9e-3、B2 で 1.9e-2 ほど
  （照合の許容をその分広げた。矩形波の MTF も同じで、A0 の 14° の視野で 4.4e-3）。
- 像面の材料: lensbench は像面の材料を使わず、像面での光線の方向は像面の前の媒質の中の向き（[単位と番号の約束](conventions.md)）。
  像面の材料が前の媒質と違うシステム（ガラスの中の像面で、像面の材料が空欄など）で効く。OpticStudio の光線の表・RAGA〜RAGC は像面で屈折した
  後の向き、EXPP・ISNA も像面の材料の屈折率で変わる。作動 F 値・MTF・PSF・波面収差は、OpticStudio も像面の材料によらず同じ値で、lensbench と合う。
- 色の焦点ずれの回折限界の焦点深度: lensbench は 4 n′ λ (F/#)²（n′ は像空間の屈折率。媒質の中で波面が λ/4 ずれる焦点の幅）、OpticStudio は
  像空間が空気でなくても 4 λ (F/#)²。
- 像空間の NA: lensbench は n′ · sin(atan u′)（OpticStudio のヘルプの定義）。OpticStudio の表示は sin(atan(n′u′)) で、像空間が空気でない
  システムで少し違う。
- ファイバ結合（`fiber-coupling`、FICL）: OpticStudio は重なりを射出瞳の一様なグリッドで近似する（NA 0.1 と 0.05 の厳密な値 0.64 に対し
  0.6371）。lensbench は解析解に合う方式（0.6400）。システムの絞りの外を通る光は、どちらも損失に数える
  （[ファイバ結合](analysis.md#単一モードファイバの結合)）。
- メリットファンクションの Seidel の項の、主波長でない波長の不変量 H: OpticStudio は絞りでの n ū y、lensbench は物理の n(ū y − u ȳ)（差は 0.9 % 以下。
  FCUR・DIST に効く）。像面湾曲のオペランド FCGT・FCGS は中心差分（OpticStudio は片側の差分。軸外で 1.2e-4 mm）。
- 超広角のシステムの縁の光線: OpticStudio が止める縁の光線を lensbench は通すことがある（超広角の例の最も外の視野で、幾何の包囲エネルギーが
  0.05 違う）。
- 係数の効きが強い非球面で、曲率と円錐だけの面には当たらず、頂点から遠い所で面に当たる光線: OpticStudio は一部を「当たらない」
  （エラー）にし、隣の光線は通す。lensbench は面との交点があれば当てる（面の外側を通さないときは開口を付ける）。頂点の近くで当たる光線は
  どちらも同じ点に当たる。
- 偏光の追跡の、垂直入射に近い光線（8e-5〜1.4e-4 rad）: OpticStudio の電場には 5.8e-5 の非等方が出る。lensbench は s・p を同じに扱う。
- 包囲エネルギーのオペランド DENC・DENF: OpticStudio は主光線に垂直な面、lensbench は像面で測る（軸外で 1.2 % の例）。
- 非順次の散乱: ABg の散乱の割合は、lensbench がその入射角の BSDF を積分し、OpticStudio は表の入射角の TIS を補間する（1.5 % の例）。
  Lambert の散乱はデフォルトで偏光を失わせる（[非順次の追跡](nsc.md#照合)）。
- 複屈折材の異常光: 光路長を波数ベクトルから数える（OpticStudio は光線の長さあたり no）。Gradium・Gradient 9 の近軸は小さい実光線の
  極限で、OpticStudio の近軸と 1 % 程度違うシステムがある（[.zmx の読込の約束](zmx.md)）。
- コーティングの透過の位相: デフォルトは OpticStudio と同じ約束。`PhaseConvention::Physical` で層の中の横ずれの項を外せる
  （[コーティング](coatings.md)）。
- メリットファンクションが計算できないとき: OpticStudio は全体を 9.0E+09 にする。lensbench は評価できない点として扱う
  （[自前の項](optimize.md#自前の項pythonzpl-マクロプラグイン)）。
- 実像高の視野の歪曲: OpticStudio 2026 R1.01 は、実像高の視野を角度の視野に替えてから DISG・DIMX・DISA・ABCD・Grid Distortion・Field Curvature/Distortion を
  計算する（表に「Field units have been changed from real image height to field angle」と出る）。最大の視野と、視野の番号で指した基準の値は lensbench と同じ（1e-6）。
  途中の視野の正規化座標は、OpticStudio では角度の割合、lensbench では定義のとおり実像高の割合なので、同じ数でも指す主光線が違う（DISG の Hy 0.5 など）。
  DIST の Surf 0・Absolute は、OpticStudio では実像高の値を近軸像高とみなした別の主光線の歪曲になる（歪曲 −4.28 % のシステムで −3.79 %）。lensbench は最大の視野の
  主光線の歪曲。LACL は、OpticStudio では近軸主光線の像面での高さを実像高に合わせ、lensbench は LINV・ザイデル係数と同じく近軸像高を合わせる（同じシステムで 1.6 %）

## 5. 理由が分かっていない小さな差

- `transmission` の x・y の直線偏光: 軸外の視野で 2.5e-5（同じ光線の瞳の図と主光線の表は丸めまで合う）。
- Zernike vs Field: 1 つのシステムの 16° の視野だけ 5e-4。
- 回折限界の MTF（Show Diffraction Limit）: OpticStudio の曲線は円形の瞳の解析式より最大 2.7e-3 低い（矩形波は 3.5e-3。2 つのシステムで同じ形
  なので瞳の標本化によるとみているが、確かめていない）。lensbench は解析式（[回折 MTF](analysis.md#回折-mtf)）。
- ミラー 2 枚のシステムの射出瞳の位置: 1.6e-5。
- 多色の RWRE の軸外: 1e-5。
- `pop-beam` の Top Hat を像面まで伝えた透過: 4 %（主に 1 の表の面の扱いの違い。断面は最大の 1 割以内）。
