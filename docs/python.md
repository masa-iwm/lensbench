# Python API の約束（版・単位・座標）

`import lensbench as lb` で使う、lensbench の Python バインディングです。計算は Rust のコアが同じプロセスの中で行い、
結果は numpy の配列で返ります。GUI・CLI 本体は Python がなくても動きます。

- 作り方: `maturin build --release -m crates/lensbench-py/Cargo.toml -o dist` → `pip install dist/lensbench-*.whl`
- 型スタブ: wheel に `lensbench.pyi` と `py.typed` が入っています。エディタの補完・mypy・pyright がそのまま使えます
- 例題: [`examples/python/`](https://github.com/masa-iwm/lensbench/tree/main/examples/python)（下の「例題」）
- 画面なしの実行: `lensbench run script.py`（下の「lensbench run」）

## 版と互換

| 名前 | 意味 |
| --- | --- |
| `lb.__version__` | lensbench 本体の版（CLI の `--version` と同じ） |
| `lb.API_VERSION` | Python API の版 `(major, minor)` |
| `lb.__build__` | ビルドの身元の dict: `version`・`commit`（組んだ作業フォルダの git のコミット、分からなければ None）・`dirty`（未コミットの変更があったか、分からなければ None）・`profile`・`target`・`target_cpu`（RUSTFLAGS で決めたときだけ）・`rustc`・`private`（非公開版か）。CLI の `lensbench version --json` と同じ中身 |

- **minor** は足すだけの変更で上がります（関数・引数・返り値の dict のキーを足す）。今までのスクリプトはそのまま動きます。
- **major** は互換を壊す変更で上がります（名前・引数の意味・返り値の形を変える、消す）。
- 互換を壊す前に、まず古い使い方を**非推奨**にします。非推奨の間は古い使い方も動き、呼ぶと `DeprecationWarning` で
  新しい使い方を知らせます。非推奨の期間は、少なくとも 1 つの minor 版、かつ 30 日です。その後の major 版で消します。
- 変更はこの文書の「変更履歴」に書きます。スクリプトの頭で `assert lb.API_VERSION[0] == 8` のように確かめられます。
- 返り値の dict に**キーが増える**のは互換の範囲です（dict を丸ごと比べるテストは、使うキーだけ比べてください）。

### 変更履歴

- **8.1**: `System.make_thermal` に引数 `housing_tce`（鏡筒の線膨張係数 [1e-6/°C]。空気の間隔の伸び）を足した
- **8.0**: 互換を壊す変更（非推奨の期間を置かずに変えた）。`System.zernike`・`System.zernike_field`・`System.full_field_aberration` の引数 `surface` を消した。
  `s.image_at(4, "focus").zernike()` か `s.run("zernike", image_at={"surface": 4, "offset": "focus"})` と書く（[壊れる変更](changes.md)）。足したもの:
  途中の面での評価の `System.image_at` と、`System.run`・`System.run_file` の設定 `image_at`
- **7.0**: 互換を壊す変更（非推奨の期間を置かずに変えた）。`System.mtf_focus`・`System.rms`（`vs="focus"`）の返り値の `dz` と、`System.color_focus` の `shift`・
  `best_focus` は、光の進む向きに正になった（ミラーが奇数枚のシステムだけ符号が逆になる。[壊れる変更](changes.md)）。`System.field_curvature` の引数
  `distortion`（`"f-tan"`・`"f-theta"`）は `projection`（`"tan"`・`"theta"` など）に、返り値の `distortion_kind` は `projection` に名前を変えた。
  足したもの: `System.projection`（射影方式）と、`System.grid_distortion`・`System.camera_correction` の引数 `projection`
- **6.2**: 足したもの: `lensbench.chart_image` の図 `"iso-12233-style"`・`"cipa-style"`・`"sine-star"`・`"slanted-star"`。変えたもの: `System.image_sim` で省いた `field_height` を、画像の角が最大の
  視野に届く高さに（正方形の画像では同じ）
- **6.1**: 足したもの: `lensbench.chart_image(name, height=None)`（イメージシミュレーションの元画像の組み込みの図を配列に）、
  `System.image_sim` の返り値の `source_pixel`（元の 1 画素の軸上の像の大きさ）。変えたもの: `System.image_sim` の `psf_points` の
  デフォルトを `64` から `None`（PSF の広がりから 64〜512 を選ぶ）に
- **6.0**: 非推奨だった `System.analyze`・`System.analyze_file` を消した（`System.run`・`System.run_file` を使う。前と同じリストで
  受けるなら `raw=True`）。`read_batch`・`run_batch` の再開は、JSON でない `NaN`・`Infinity` を含む古い版の行を読まない
  （[壊れる変更](changes.md)）。型スタブの `System.optimize` の `inactive` を `list[int]` に直した（返る値は前から番号）
- **5.0**: 互換を壊す変更（非推奨の期間を置かずに変えた）。`System.mech_check`・`System.range_check` の引数 `grid` を消して `rays`
  （瞳の光線の数）にした。`System.zernike`・`System.zernike_field` の `kind` のデフォルトを `standard` から `fringe` にした
  （[壊れる変更](changes.md)）。足したもの: 解析のメソッド `System.irradiance`（像面・センサの照度分布。プロジェクトの光源を使うときは
  `System.run_file(path, "irradiance")`。CLI の `irradiance` と同じ値）・`System.glass_near`
  （モデルガラスの面に近い実在のガラスと、替えただけのときのメリットファンクション。CLI の `glass-near` と同じ）、`System.spot` の引数 `best_focus`、`System.optimize` の返り値の `notes`。`System.interference` の
  `beam1`・`beam2` は省けるようになった（デフォルトは `"1"`・`"2"` から `None`）
- **4.4**: 足したもの: 解析 `source-waves`（プロジェクトの光束の光源のスペクトル × 検出器の QE から波長とウェイト。GUI のシステムのプロパティの
  「光源から」・CLI の `source-waves` と同じ値。プロジェクトのファイルからは `System.run_file(path, "source-waves", count=5)`）。
  `pixel_mtf` 引数（画素の MTF。`geo_mtf`・`huygens_mtf`・`mtf_focus`・`mtf_field`・`mtf_map` など）も、この版から 4.4 に数える（0.25.0 の配布物は同じ引数を持つが 4.3 のまま）。
  変えたもの: `lensbench.camera_sensor` はカラーの品で `channel` を省くと、色のグリッドのまま（`filter` の `bayer`、色ごとの `qe`）のセンサを返す（前はエラー）
- **4.3**: 足したもの: カタログの検索 `lensbench.catalog_search(lens_catalogs, kinds=None, vendor="", text="", specs=None, glass_dirs=None)`
  （CLI の `catalog-search` と同じ条件。品の dict の list）と、カタログのカメラの品からプロジェクトのセンサの形を作る
  `lensbench.camera_sensor(catalog, part, mode=None, channel=None)`（`{"sensor": …, "notes": […]}`。[プロジェクトファイル](project-file.md) の「カタログのカメラと光源」）
- **4.2**: 足したもの: 解析のメソッド `System.power_budget`（プロジェクトの光源の光量の通し計算。プロジェクトのファイルからは
  `System.run_file(path, "power-budget")`。CLI の `power-budget`・serve の解析 `power-budget` と同じ）、`System.curvature_centers` の
  引数 `height`（実光線で求める）、`System.range_check`（範囲の検査。プロジェクトのファイルの範囲・機構の干渉・ケラレを
  状態と光束ごとに見る）・`System.material_index`（材料の屈折率。システムの波長か `wavelengths` [µm] で、システムの温度・気圧の下の値）
- **4.1**: 足したもの: 解析のメソッド `System.dispersion`（1 本の光線の群路長・GDD・TOD）・`System.curvature_centers`（見かけの曲率中心）・
  `System.bom`（部品表。プロジェクトのファイルからは `System.run_file(path, "bom")`）、GUI のスクリプトの `lensbench_client.jobs(commands, parallel=…)`
- **4.0**: プロジェクトの書式の版 2 に合わせた、互換を壊す変更（非推奨の期間を置かずに変えた）。`beams()` の辞書の鍵 `off` を `analyze` に
  した（意味が逆。`analyze` が False の光束がデフォルトの組から外れる）。`from_project` に渡す辞書は版 2 の書式
  （[壊れる変更](changes.md)）。足したもの: Python の関数を面にする `register_surface(name, func, params=None)`・`unregister_surface(name)`
  （[Python の手引き](python-guide.md)）と、ビルドの身元 `lensbench.__build__`（どのコミットから組んだモジュールかを結果やキャッシュの鍵に残す）
- **3.0**: 解析の登録簿の解析は全部 `System` のメソッドになった（名前の `-` を `_` に。引数・デフォルト値・説明は登録簿の定義から作る）。
  名前で回すのは `System.run(name, **settings)`・`System.run_file(path, name, **settings)`。結果は CLI の `--json` と同じ形で、数の並びは
  NumPy の配列、数だけの点の並び（psf の点など）は列の dict（`raw=True` で CLI の JSON のままのリスト）。互換を壊すもの:
  - 手書きだった `mtf`・`mtf_focus`・`mtf_field`・`geo_mtf`・`huygens_mtf`・`psf`・`huygens_psf`・`rms`・`cardinal`・`mech_check` は、
    登録簿のメソッドに置き換えた。引数は CLI と同じ名前（例 `mtf(field=1, freqs=[10, 20])`、`mtf_focus` の焦点は `range`・`points`、
    `mtf_field`・`rms` の視野・焦点の点は `points`、1 点の RMS は `rms(vs="focus", field=1, points=1)`、`huygens_psf(...)` は `psf(..., huygens=True)`）。視野は番号だけ（正規化の視野 (hx, hy) は
    受けない）。結果は CLI の形（例 `mtf(...)["mtf"][0]["tangential"]`、`psf(...)["psf"]["i"]` は平らな並び、`cardinal()["focal"]["image"]`）。
    結果の `TypedDict`（`_MtfResult`・`_PsfResult`・`_Cardinal`・`_Rms`・`_MechCheck` など）は消した（返り値の型は `dict[str, Any]`）
  - `System.analyze`・`analyze_file` は `run`・`run_file` の別名（`raw=True` の前と同じリスト）として残し、呼ぶと `DeprecationWarning`。
    次の major で消す
  - 今までの非推奨の期間（1 つの minor 版・30 日）を置かずに置き換えた（手書きと登録簿で 2 つの定義を持たない）
- **2.15**: `System.analyze`・`analyze_file` に `figure`（結果に図の記述を足す）、`lensbench.plot_figure`（図の記述を matplotlib で描く）を足した
- **2.14**: `System.optimize` にどの面を非球面にするかの探索（`best_asphere`）の引数と返り値の `best_asphere` を足した
- **2.13**: `System.optimize` に Hammer（`hammer`、良い解を大きく振っては詰めることを繰り返す大域の探索）の引数と返り値の `hammer` を足した
- **2.12**: `System.analyze_file(path, name, glass_dirs=None, lens_catalogs=None, threads=None, **settings)`（ファイルのシステムで登録簿の解析を走らせる。
  CLI の同じ名前のサブコマンドと同じで、プロジェクトのほかの光束・経路・状態も読む。例: 非順次の追跡 `nsc`）を追加
- **2.11**: 機構部品で光線をケラレさせるかの設定 `System.mech_clip`（デフォルト True。プロジェクト・システムファイルの `mech_clip`）を追加。
  True なら光線の追跡（すべての解析）で機構部品の穴の外に出た光線をケラレさせる。機構部品の無いシステムでは何も変わらない
- **2.10**: プロジェクトの光束（`beams`）: `System.beams(path)`（光束の一覧の dict の list）・`System.load_beams(path, beams=None, all=False, ...)`
  （光束の名前 → System の dict。それぞれ `load(path, state=名前)` と同じ）・`System.beam_table(path, field=1, wave=None, grid=21, reference=None, all=False, ...)`
  （光束の表。CLI の `beams`・serve の解析 `beams` と同じ）
- **2.9**: Python の関数を光源・コーティング・形として登録する口（試作用。Python のプロセスの中だけで、CLI・GUI からは使えない）: `register_source(name, func)`・
  `unregister_source(name)`（`func(config, wl) -> {"start", "direction", "weight"}`、波長ごとに 1 回）と、`register_coating_catalog` の `models={膜の名前: func}`
  （`func(wl, n1, n2, cos1, path, from_substrate) -> {"rs", "rp", "ts", "tp"}`。波長・屈折率・経路・向きの組ごとに cos1 の 2001 点のグリッドで 1 回呼び、cos1 で線形に補間する）、
  `register_shape(name, func, params=None)`・`unregister_shape(name)`（面の種類 USERSHAPE の形。`func(config, x, y) -> (z, dzdx, dzdy)` を形の準備ごとに設定 `radius`・`grid` のグリッドで
  1 回呼び、値と勾配の双 3 次 Hermite で引く。設定は変数にできない）。
- **2.8**: 拡張が足したユーザー定義の光源の一覧 `source_models()`（{名前: 説明}）と、光源の光線 `source_rays(system, name, config=None, wave=None, frame="object")`
  （始点・方向・ウェイトの配列の dict。start・direction をそのまま `trace_rays` に渡す）を追加（[ライブラリ（Rust）](rust.md) の `lensbench_core::usersource`）。
- **2.7**: イメージシミュレーション `System.image_sim(image, ...)`（OpticStudio の Image Simulation 相当。NumPy の (高さ, 幅) か (高さ, 幅, 3) を受けて同じ形で返す）を追加。
- **2.6**: コーティングの一覧を登録する `register_coating_catalog(name, files=[], dat=None)`・`unregister_coating_catalog(name)`・
  `coating_catalogs()` を追加。登録したコーティングは面のコーティングの名前で、.zmx のコーティングファイル・コーティングのフォルダより先に引く（拡張の
  `Extensions::coating_catalog` と同じ表。[ライブラリ（Rust）](rust.md) の `lensbench_core::usercoating`）。システムはコーティングを一度だけ読むので、使うシステムを読む前に登録する。
- **2.5**: 温度の状態を作る `System.make_thermal(temps, pressures=None)`（OpticStudio の Make Thermal。新しいシステムと注意の list を返す）を追加。
- **2.4**: `System.optimize` に大域の探索（`starts`・`seed`・`keep`・`spread`）とガラスの置き換え（`glass`）の引数を足した。
  返り値の dict に、回したときだけ `global_search`・`glass` のキーが付く（[最適化](optimize.md)）。`glass` の dict は候補の絞り込み
  （`max_cost`・`max_cr` …・`status`・`exclude`・`exclude_incomplete`）と近さの刻み（`nd_step`・`vd_step`・`dpgf_step`）も受ける
- **2.3**: 状態の表の材料・コーティングの行を名前で書く `System.set_config_names(spec, names)`（spec は `N.material` か `N.coating`、
  コーティングの名前の空はコーティングなし）と、状態ごとの名前を読む `System.config_names(spec)` を追加。`configs()` の材料・コーティングの行の値は名前の番号。
- **2.2**: `huygens_psf`・`huygens_mtf` のデフォルトの計算を速い近似（像のグリッドの区画ごとに位相と振幅を 2 次式で）にした。強度は前と
  1e-7 程度で合う。前と同じ厳密な和は、足した引数 `exact=True` で。
- **2.1**: MTF の `mtf`・`mtf_focus`・`mtf_field`・`geo_mtf`・`huygens_mtf` にタンジェンシャル・サジタルの向き `axes`（`"field"` がデフォルトでタンジェンシャルが視野の向き、
  `"pupil"` は前と同じくタンジェンシャルが瞳の y の向き）を足した。デフォルトの値は x の成分がある視野で前と変わる。
- **2.0**: 引数の名前を CLI・serve とそろえた（用語の表は下の「引数の名前」）。互換を壊す変更で、旧名は受けない
  （全コードの見直しの破壊的変更として、非推奨の期間を置かずに変えた）:
  `load`・`from_project` の `split_path` → `beam_path`、`System.split_paths` → `System.beam_paths`、
  `trace`・`trace_rays`・`trace_many` の `wavelengths` → `waves`、`solve_ray` の `wavelength` → `wave`。
  serve のクライアント（`lensbench_client`）は `glass_dir`・`lens_catalog` → `glass_dirs`・`lens_catalogs`、`trace` の `global_` → `globals`。
- **1.1**: `verify()`・`verify_compare()`（照合試験の枠組み）を追加。
- **1.0**: 今の API を 1.0 とする。`API_VERSION`・`run_settings()`・`progress()` を追加。
  `System.load` などの `coatings=` を省くと環境変数 `LENSBENCH_COATINGS` を使う。`threads=` を省くと
  環境変数 `LENSBENCH_THREADS` があればその数（import したときに読む。CLI は起動したときに読む）。

## 単位と座標の約束

この節が約束の正本です。各関数の説明に書いた単位はここと同じです。

### 単位

| 量 | 単位 |
| --- | --- |
| 長さ（位置・厚み・半径・偏心・光路長 OPL・`opl`・`grad` の分子） | mm |
| 曲率 `c` | 1/mm |
| 波長 | µm（名前に `_nm` が付く引数だけ nm） |
| 角度（面のチルト tx・ty・tz、視野角、入射角、光線のエイミングの角度） | deg（OpticStudio と同じ） |
| 方向 | 方向余弦 (l, m, n)（単位ベクトル） |
| 波面・OPD・Zernike の係数 | 波（その波長の波長単位）。`[mm]` と書いたものは mm |
| 空間周波数（MTF） | cycles/mm |
| NA | 無次元（n sin θ） |

### 番号

- **視野・波長は 1 始まり**（OpticStudio・CLI と同じ）。`s.fields[f - 1]`・`s.wavelengths[w - 1]` のように Python の
  並びを引くときだけ 1 を引きます。
- **面は OpticStudio の面番号**（物体面 0、像面 `s.image`）。多くの引数は面の名前でも指定できます（`s.find_surface`）。
  名前はプロジェクトのブロックの面 `L1:0`・`L1:0:back`・`T/L2:1`（書き方は [番号の約束](conventions.md)）か面のコメントです。
- 返り値の配列の軸は `(波長, 光線)`、面の記録は `(波長, 面, 光線)` です（波長の軸は指定した `waves` の順）。

### 引数の名前

Python・CLI・serve は同じ名前を使います（CLI は下線をハイフンにした旗）。並びを取る引数は Python・serve では複数形、
CLI では単数形の旗を繰り返します。

| 名前 | 意味 | Python | CLI | serve |
| --- | --- | --- | --- | --- |
| `wave` | 波長の番号 1 つ（1 始まり） | `wave=` | `--wave` | `wave` |
| `waves` | 波長の番号の並び | `waves=` | — | `wave`（並び） |
| `wavelengths` | 波長の値 [µm] の並び（システムの波長を置き換える） | `load(wavelengths=)` | — | — |
| `beam_path` | プロジェクトのビームスプリッターの経路（T・R） | `beam_path=` | `--beam-path` | `beam_path` |
| `beam_paths` | 重ねる経路の並び（`all` で全部） | `System.beam_paths()` は一覧 | `--beam-paths` | `beam_paths`（layout） |
| `at` | 動きの位置（`iris` は F 値） | `load(at={"iris": 5.6})` | `--at iris=5.6`（繰り返す） | `at`（load・motion_at） |
| `image_at` | 途中の面を像面にする（像面で決まる解析） | `run("spot", image_at={"surface": "L1:1"})`・`System.image_at(…)` | `--image-at`・`--image-offset`・`--image-afocal` | `image_at`（analyze） |
| `glass_dirs` | ガラスカタログを探すフォルダ | `glass_dirs=` | `--glass-dir`（繰り返す） | `glass_dirs` |
| `lens_catalogs` | レンズカタログ | `lens_catalogs=` | `--lens-catalog`（繰り返す） | `lens_catalogs` |
| `reference` | RMS の基準（centroid・chief） | `reference=` | `--reference` | `reference` |

旧名（`split_path`・`--path`・`path`、`--paths`・`paths`（layout）、`wavelengths=`（番号）・`wavelength=`、
`glass_dir`・`lens_catalog`（serve）、`--ref`・`ref`（rms・公差の設定））は受けません（2.0 で変えた）。
解析のメソッドの名前は CLI のサブコマンド・登録簿の名前の `-` を `_` にしたもの（`geo_mtf`・`mtf_focus`・`mtf_field`）。`trace` の結果の波長の番号は `waves`（引数と同じ名前）。

### 座標

- **ローカル座標**（デフォルト）: 各面の頂点を原点とし、その面のチルト・偏心を当てた後の座標。`trace` の `x, y, z, l, m, n` は
  最後の面（`last`、省くと像面）のローカル座標です。
- **グローバル座標**: `globals=True` で `gx, gy, gz, gl, gm, gn` も返します。基準の面はシステムのグローバル座標の基準面（OpticStudio の
  Global Coordinate Reference Surface）。エクスポート（STEP・glTF）もグローバル座標です。
- 物体: 有限物体なら物体面のローカル座標の物点 (x, y) [mm]、無限遠なら方向 (l, m, n)（`object=`、`object_of(field)`）。

### 瞳座標（`pupil=`）

| 値 | 意味 |
| --- | --- |
| `"normalized"`（デフォルト） | 正規化瞳座標（OpticStudio と同じ）。入射瞳が物体より前の有限物体系では px = 1 が絞りの −x 側を通る |
| `"signed"` | システムによって符号を揃えた正規化瞳座標（px = 1 が常に絞りの同じ側。`System.pupil_reversed` が True のシステムで normalized と逆） |
| `"stop"` | 絞り面のローカル座標 [mm]。その点を通る実光線を光線ごとに解く（エイミングによらない） |

## エラー

- 計算のエラーは `lensbench.Error`（`ValueError` の子）です。種類ごとに `InvalidError`（値・状態が不正）・`UnsupportedError`（対応していない機能）・
  `ReadError`（ファイルの読込）・`CancelledError`（中断した）に分かれます（どれも `lensbench.Error` の子）。範囲外の番号は `IndexError`、型のエラーは `TypeError` です。
  `System.load` はファイルが無い・読めないとき `ReadError`、引数の組み合わせや中身のエラーは `InvalidError` です。
  例外の `code` は機械で見分ける符号です（例 `e.code == "glass.not_found"`。文は表示の言語で変わるので、判定には `code` を使う）。
  今ある符号: `file.not_found`（ファイルが無い）・`file.is_folder`（フォルダを渡した）・`glass.not_found`（ガラス・ガラスカタログが無い）・
`project.state_not_found`（無い状態の名前）・`project.block_not_found`（無いブロックの id）・`project.bad_id`（ブロックの id に `/`・`:`・前後の空白がある、id が重なる）・`catalog.lens_not_found`（カタログに無い品）・
`argument.invalid`（状態・経路の指定のエラー）・`system.pupil_vignetted`（瞳の光線が像面に届かず、MTF などで瞳の大きさを決められない）・`system.all_vignetted`（視野の光線が全部ケラレ、像面に届く光線が無い。全視野の解析ではその視野を注意 `field N: …` にして飛ばす）・`system.chief_ray_missed`（主光線が像面に届かず、OPD の基準が決まらない。全視野の解析ではその視野を注意にして飛ばす。広い視野では光線エイミングを入れると届くことがある）・`system.opd_reference_missed`（光線が主光線の像点から射出瞳の距離より遠くを通り、参照球に届かないので OPD が決まらない。全視野の解析ではその視野を注意にして飛ばす）・`resource.memory`（解析の配列がメモリの上限を超える。上限は `--max-memory`・環境変数 `LENSBENCH_MAX_MEMORY`、デフォルトは実メモリの半分）。符号の無いエラーの `code` は種類と同じ。システムの保存や編集などの一部のエラーは、まだ種類のない `lensbench.Error` になります（順に種類を付けていきます）。
- 文は「種類: 内容」の形です（`不正:`・`未対応:`・`読込:`）。**面に関わるエラーには面の名札が付きます**:
  `面 番号(種類, 材料, コーティング 名前, 「コメント」)`（空の項は省く）。例:

  ```text
  未対応: 面 1(STANDARD, N-SK16, コーティング MYCOAT): コーティング MYCOAT（境界 MYCOAT|AIR|N-SK16）: コーティングファイルになく、実測表もモデルもありません（暗号化されたコーティング？）
  ```

- 警告（分散式の範囲外、プロジェクトの読み替え、コーティングを使う計算（偏光の `trace`・`interference` の `polarized`・システムを渡したプラグインなど）での同じ名前のコーティングの注意など）は Python の `warnings` で出ます。

## 解析の登録簿

CLI のサブコマンド・serve の `analyze`・GUI の解析パネルと同じ解析は、名前で回せます。設定・デフォルト値・結果の形は 1 か所の定義
（解析の設定の型）から作るので、どの入口でも同じです。

```python
import lensbench as lb
s = lb.System.load("system.zmx", glass_dirs=["glass"])
[a["name"] for a in lb.analyses()]        # 解析の名前（各要素の params は設定の項目: name・type・default・unit・doc）
lb.defaults("psf")                         # 既定の設定 {"image": 128, ...}
r = s.mtf(field=1, max_freq=100)           # s.run("mtf", field=1, max_freq=100) と同じ。r["mtf"][0]["tangential"] は NumPy の配列
p = s.psf(1, image=64)                     # 位置引数は定義の順（psf は field, wave, ...）。p["psf"]["i"] は点ごとの強度（列）
c = s.coating_curve(surface="3", vs="wavelength", angle=45)  # 面 3 の膜の反射率・透過率など（波長に対して）
m = s.surface_map(surface=2, data="sag", remove="bfs")       # 面 2 の最適球からのずれの図（m["values"][iy, ix]、外は NaN）
t = s.run("transmission", raw=True)        # CLI の --json と同じリストのまま
help(lb.System.mtf)                        # 設定の説明・単位・既定値（型スタブにも同じものが入る）
```

解析ごとのメソッドは、登録簿の定義（CLI のサブコマンド・serve・GUI と同じ）から import のときに作ります。引数は解析の設定を定義の順に並べたもの
（位置でも名前でも渡せる）と、名前だけの `threads`（スレッド数）・`figure`・`raw` です。渡した設定だけを解析に渡し、省いた設定は定義のデフォルト値です。
設定の名前が Python の予約語のものは後ろに `_` を付けます（`pol_ray_trace(global_=True)`）。`System` に同じ名前の手書きのメソッドがある解析
（`ghost`・`image_sim`・`fiber_coupling`・`beams` など。引数に配列やファイルを取るもの）は手書きのままで、登録簿の解析は `s.run(name)` で回せます。
解析を足すと（プラグインも）、Python にも同じ名前のメソッドが出ます。

結果は CLI の `--json` と同じ形の dict で、次の 2 つだけ変えます（`raw=True` で変えない）:

- 数の並び（入れ子でも、長さがそろっていれば）は NumPy の配列。全部が整数なら int64、そうでなければ float64（null は NaN）
- 数・文字列・真偽だけの dict の並び（psf・spot の点など）は、鍵ごとの列の dict（`{"x": 配列, "y": 配列, "i": 配列, ...}`）

`figure=True` で、GUI の結果のカード・レポート・CLI の `--plot` と同じ図の記述（形は [serve の「図の記述」](serve.md)）が結果の
`figure` に入ります（図の無い解析は None。図の記述は serve と同じリストのまま）。`lb.plot_figure` で matplotlib に描けます（matplotlib は別に入れる）。
見方（GUI の札）ごとに 1 枚の Figure を返し、`view=0` でその 1 枚だけ、`log=True` で PSF などを対数で描きます:

```python
import matplotlib.pyplot as plt
r = s.wavefront(field=1, figure=True)  # 図に要る設定（波面の map など）は省けば足す
lb.plot_figure(r, view=0)
plt.show()
```

serve のクライアント（`lensbench_client.Client`）では `c.analyze("wavefront", field=1, figure=True)` の結果を `lensbench_plot.plot_figure` で描けます
（wheel に入っている、標準ライブラリだけで読み込めるモジュール）。

ファイルのシステムで回す `System.run_file(path, name, glass_dirs=None, lens_catalogs=None, threads=None, figure=False, raw=False, **settings)` は、
プロジェクトのほかの光束・経路・状態も読めます（nsc・interference など）。

`System.optimize`・`lensbench.zoom` などの関数の引数のデフォルト値も同じ定義の値です（`lb.defaults("optimize")`・`lb.defaults("zoom")`。試験で突き合わせています）。

## 結果の型

結果は dict です。`trace`・`trace_rays`・`optimize`・`system_data` などの手書きの関数の結果は型スタブに鍵と型を書いてあり（`lensbench.pyi` の
`_TraceResult` などの `TypedDict`）、エディタの補完と mypy の検査が効きます。実行時の型は dict のままです。オプションで付く鍵（`record=True` の
`rec_x` など）は `total=False` の側にあります。登録簿の解析のメソッドの結果は `dict[str, Any]`（鍵は CLI の `--json` と同じ）。

## 例題

[`examples/python/`](https://github.com/masa-iwm/lensbench/tree/main/examples/python) にあります。リポジトリの中の公開のテスト用のシステム（`tests/refs/`）とガラス（`tests/glass/`）を使い、
どれも数秒で終わります。CI でも毎回実行し、mypy で型も確かめています。

| ファイル | 内容 |
| --- | --- |
| `trace_spot.py` | 視野ごとに瞳のグリッドを追い、RMS スポット半径を出す |
| `grad_opl.py` | 光路長の微分 `trace(grad=...)` を差分と比べる |
| `solve_ray.py` | 像面の指定点を主光線が通る物点を解く（`solve_ray`） |
| `param_sweep.py` | 厚みを掃引して CSV に書く（`with_params`・`progress`・`run_settings`） |
| `ghost_fiber.py` | 折り返すシステムのゴーストごとに、群路長の差とファイバーへ戻る割合を出す（`ghost`・`fiber_coupling`） |

```sh
python examples/python/trace_spot.py
lensbench run --threads 4 --out sweep examples/python/param_sweep.py -- --n 11
```

## lensbench run（画面なしの実行）

```sh
lensbench run [--config run.json] [--python PY] [--threads N] [--glass-dir DIR]... [--coatings FILE]...
              [--out DIR] [--log FILE | --no-log] script.py [スクリプトの引数...]
```

exe に Python は入っていません。外の Python を見つけてスクリプトを起動し、設定を環境変数で渡す薄い入口です。

- **Python の探し方**: `--python`（`"py -3"` のように引数つきも可）→ 設定ファイルの `python` → 環境変数 `LENSBENCH_PYTHON`
  → 仮想環境（`VIRTUAL_ENV`）→ PATH の `python3`・`python`（Windows は `python`・`py -3`）。その Python に lensbench の
  wheel が入っている必要があります（入っていなければそう知らせます）。
- **渡す設定**（スクリプトは `lb.run_settings()` で dict として受け取れます）:

  | 引数 | 環境変数 | 効き方 |
  | --- | --- | --- |
  | `--glass-dir` | `LENSBENCH_GLASSCAT`（前に足す） | `System.load` などがガラスを探す |
  | `--coatings` | `LENSBENCH_COATINGS` | `coatings=` を省いたときのコーティングの実測表・モデル |
  | `--threads` | `LENSBENCH_THREADS`・`RAYON_NUM_THREADS` | `threads=` を省いた計算のスレッド数 |
  | `--max-memory` | `LENSBENCH_MAX_MEMORY` | 解析が使ってよいメモリの上限（`8G`・`512M`・`50%` など。import したときに読む） |
  | `--out` | `LENSBENCH_OUT` | 出力先（無ければ作る）。スクリプトが `run_settings()["out"]` で使う |
  | `--log` | `LENSBENCH_LOG` | ログのファイル |

  パスは絶対パスにして渡します。ほかに `LENSBENCH_RUN=1`・`PYTHONUNBUFFERED=1`・`PYTHONIOENCODING=utf-8` を付けます。
- **設定ファイル**（`--config`、JSON。相対パスはこのファイルのフォルダから。引数が優先）:

  ```json
  {
    "python": "C:/Python312/python.exe",
    "glass_dirs": ["glass"],
    "coatings": ["coat/models.lbcm"],
    "threads": 8,
    "out": "results",
    "log": "results/run.log",
    "env": {"MY_SETTING": "1"}
  }
  ```

- **ログと進み具合**: スクリプトの標準出力・標準エラーはそのまま画面に出し、ログのファイル（`--log`、省くと
  `--out` があれば `<out>/run.log`）にも経過時間と出どころ（out・err・run）つきで書きます。`lb.progress(i, n, "文")` は
  `lensbench:progress i/n 文` の 1 行を標準エラーに出します（ログに残り、将来の GUI が進捗の表示に使います）。
- **終了コード**: スクリプトの終了コードをそのまま返します（例外で終われば 1）。Python を起動できなければ 127、
  設定・スクリプトのパスのエラーは 2。CI やスケジュール実行で成否を判断できます。
- GUI からも同じものを呼べるよう、本体は `lensbench_cli::run::run_script`（行ごとの受け取り口つき）です。

## 型スタブの更新

スタブは実行中のモジュールと Rust のソースから自動で作ります。API を変えたら作り直してください（CI が食い違いを検査します）。

```sh
maturin build --release -m crates/lensbench-py/Cargo.toml -o dist && pip install --force-reinstall dist/lensbench-*.whl
python crates/lensbench-py/tools/gen_stubs.py          # crates/lensbench-py/lensbench.pyi を書き直す
python crates/lensbench-py/tools/gen_stubs.py --check  # 食い違えば 1
```

Rust の型から決まらない引数・返り値は `Any` になります。意味の決まったものは `tools/gen_stubs.py` の `OVERRIDES` で与えます。
結果の dict の鍵は `RESULTS` に書き、`tests/test_stubs_examples.py` が実際の結果と突き合わせます。
