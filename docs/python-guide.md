# Python から使う

`crates/lensbench-py`（pyo3・maturin）。同じプロセスの中で追跡し、結果を numpy 配列で返す。wheel は CI の成果物にもある。
版と互換（`lb.API_VERSION`）、単位と座標の約束、型スタブ、例題（`examples/python/`）、画面なしの実行
（`lensbench run script.py`）は [Python API の約束](python.md)。

```sh
pip install maturin numpy
maturin build --release -m crates/lensbench-py/Cargo.toml -o dist
pip install --find-links dist lensbench
```

```python
import numpy as np, lensbench as lb
s = lb.System.load("system.zmx", glass_dirs=["catalogs"], cfg=1)   # .json のプロジェクトファイルなら state=
r = s.trace(2, px, py, waves=[1, 2, 3], threads=1)          # 視野は番号（1 始まり）か (hx, hy)
r["x"], r["y"], r["opl"], r["ok"]                                 # 形は (波長, 光線)
j = s.trace(2, px, py, waves=[1], pol=True)["jones"]       # (光線, 2, 2) complex128
```

- 番号は CLI と同じ（視野・波長は 1 始まり、面は OpticStudio の面番号）。結果は CLI（`rays --save`）とビット一致し、スレッド数にもよらない
- `last=`（途中の面で止める）、`record=True`（全面の交点 `rec_*`、(波長, 面, 光線)）、`globals=True`（大域の位置・方向と開始点）
- `pol=`: True で主波長、または波長の番号。列は入射偏光（物体側の局所 x・y）、行は最後の面のローカル座標の出射電場の x・y。
  コーティングの振幅・位相込み、E ∝ exp(−ikL)。`pol_phase=True` で伝搬の位相 exp(−ik·OPL) も掛ける（デフォルトは掛けない）
- 偏光で使うコーティングの表・モデルは、プロジェクト・システムファイルの `coating_tables` に書くか `load(..., coatings=[...])`（`coating_tables` の後に足す）、コーティングファイルの置き換えは `coating_file=`
- `pol_grid=25`（または `(nx, ny)`）: 偏光追跡を正規化瞳座標 [−1, 1]² の粗いグリッドで行い、伝搬の位相を除いた Jones を 3 次スプライン
  （not-a-knot）で全光線へ補間する。テスト系 37 本（121² の瞳、主波長、最大視野）で全光線の偏光追跡との差は 25² で 3.4e-6 以下
  （高次の Zernike 面の Z3 だけ 1e-3。瞳の上で急に変わるシステムではグリッドを細かくするか使わない）。止まったグリッド点は最も近い有効な点で埋め、
  瞳の内側で欠けたグリッド点は `pol_grid_missing` に返し、そこから 2 点の範囲のセルの光線は NaN（`pol_grid_bad`）
- `jones_z`（(光線, 2)）に出射電場の z 成分（最後の面のローカル座標）。像面への入射角が大きいシステムでは無視できない
- 物体を直接: `trace(None, px, py, object=(x, y))`（有限物体の物点 [mm]）・`object=(l, m, n)`（無限遠の方向）。`s.object_of(視野)` で視野の物体
- パラメータの変更: `s.get_param("3.t")`、`s.set_param("L1.c", 0.02)`、`s.set_params({"3.t": 10, "5.dx": 0.01})`、
  `s2 = s.with_params({...})`（元のシステムは変えない）。種類は c r k a2〜a16 t dx dy tx ty tz dn disp など（全部の名前は [パラメータの名前](params.md)）
- レンズ・群の単位のパラメータ: `"lens2.tx"`・`"G.shift"` のように `名前.種類`（dx dy tx ty tz shift dn disp）。
  レンズは読込で `lens1`・`lens2` …（レンズモードの番号）、群は `s.define_unit("G", [(3, 7)], pivot=(0, 0, 1))`
  （ダブルパスなら往きと戻りの範囲を 2 つ）、プロジェクトではブロック・群の id。`s.units()` で一覧。偏心・チルトは
  レンズ・群を剛体として回転の中心 pivot のまわりに動かす（範囲の外は動かない）。`shift` は前の間隔に足して後の間隔から引く移動で、
  ミラーかビームスプリッターで光が折れる部品では、部品だけを入口の軸に沿って動かす（面の厚みは変わらず、近軸量に効かない）。`grad=` でも同じ名前
- システムの編集: `s.insert_surface(4, r=50, t=5, material="N-BK7", semi=8, comment="L1")`（面 4 の前に入れる。
  値は `s.surface(4)` の dict と同じ名前: type comment t c r k asph cx material coating semi ignore aperture cb cb_order cb_return focal jones dn disp）、
  `s.set_surface(j, ...)`、`s.delete_surface(j)`（外したピックアップ・ソルブの説明を返す）、`s.set_surface_type(j, "COORDBRK")`、
  `s.set_material(j, "MIRROR")`、`s.set_stop(j)`、`s.add_glass_catalogs(["SCHOTT"], dirs=[...])`。
  ピックアップ `s.add_pickup(dst, src, "c", scale=-1)`（面の前・後のチルト偏心も `"before0"`〜`"before4"`・`"after0"`〜`"after4"` で。
  面の後を元の面の前から引くなら `src_what="before0"`）・`remove_pickup`・`pickups()`、厚みのソルブ `s.add_solve(j, height=0)`・
  `remove_solve`・`solves()`。状態の表 `s.set_config_count(3)`・`s.set_config_row("5.t", [10, 12, 14])`・材料・コーティングの行 `s.set_config_names("3.material", ["N-BK7", "N-SF6", "N-BK7"])`・`s.config_names("3.material")`・`s.config(2)`（新しいシステム）・
  `s.set_config(2)`・`s.configs()`。温度の状態を作る `t, notes = s.make_thermal([-20, 60], pressures=None, housing_tce=23.6)`（新しいシステムと注意、[エクスポート](export.md) の make-thermal）。どの編集も失敗すればシステムは元のまま。編集の後はピックアップとソルブを解き直し、面番号は付け替える
- 光路長の微分: `trace(..., grad=["3.t", "objx"])` で `grad`（(波長, 光線, パラメータ)）
- 多数のシステムをまとめて: `lb.trace_many([s1, s2, ...], 1, px, py, grad=[...])` → システムごとの dict の list。
  引数は `trace` と同じで、結果はシステムごとの `trace` とビット一致。システムの単位でも並列にするので、システムごとの光線が少なくても
  コアを使い切る（4 コア・256 本・32〜1716 本で、システムごとの 1 スレッドの 2.2〜4.1 倍、システムごとに 4 スレッドで呼ぶときの 3.3〜5.9 倍）
- 近軸量: `s.cardinal(wave=None)` でカーディナルポイント（OpticStudio の Cardinal Points 相当: 焦点・主点・反主点・節点・反節点、物体空間は面 1 から・像空間は像面から、媒質の中の焦点距離 `focal_length`、空気換算の `efl`、`bfl`・`ffl`。CLI の `cardinal` と同じ dict）、`s.system_data()` でシステムデータ（`effl`・`enpp`・`expp`・`wfno` など OpticStudio のオペランド名の小文字）。変更後のシステムの値
- ファイバ結合: `s.fiber_coupling(na_source, na_receiver=None, wave=None, source=(0, 0), receiver=(0, 0), grid=101, pol=False, clip_stop=True)` → `eta`・`system`・`receiver`・`phase_step`（グリッドの隣り合う点の位相の差の最大 [rad]、π/2 を超えたら警告を出すので grid を増やす）（pol=True ならコーティング込みの `jones` (2, 2)、入射偏光 e の結合は |jones @ e|²）。送り側は物点、受け側は像面の点の、遠視野 1/e² の NA のガウスモードで、受け側の方向空間で重なり積分をとる（有限物体のシステム）。システムの絞りの外を通る光はデフォルトでシステムの損失 `system` に数える（`clip_stop=False` で無視）
- システムファイル: `s.save("x.json")` で lensbench 独自の JSON（版 3）に、書いた値を欠けなく保存し（面・ガラスの名前・パラメータの変更・
  ピックアップ・ソルブ・レンズと群・状態の表・dn と disp・`coatings=` のパス）、`lb.System.load("x.json")` で読み直す（追跡はビット一致）。
  ガラスは名前と、使ったカタログの名前・ファイルの hash だけを書き、読むときにカタログを探す（`glass_dirs=`・システムファイルのフォルダ・
  LENSBENCH_GLASSCAT・そのプロセスで読んだカタログの順。中身が保存時と違えば警告を出し、今のカタログの値で追う）。
  `s.to_json()`・`lb.System.from_json(txt, glass_dirs=None)`、`s.hash`（システムの SHA-256、同じシステムなら同じ値。結果に刻んで後から確かめる。コーティングのファイル（コーティングファイル・その隣の自動の表・`coating_tables`）はパスでなく名前と中身の SHA-256 で入るので、フォルダごと写しても同じで、表を測り直すと変わる）。
  形は [JSON スキーマ](reference/schema.md) の system。
  CLI は `lensbench convert x.zmx -o x.json`（.zmx・プロジェクトから）、どの解析もシステムファイルを読め、`--save` の JSON と `info` に
  `lensbench`（版）と `system_hash` を書く。serve は `save`・`edit`・`surface`（docs/serve.md）
- 一括実行: 公差・モンテカルロ・掃引を、スレッドで並列に回して JSONL に逐次書き、止まっても続きから。
  ```python
  plan = lb.Sampler(s, {"3.t": 0.02, "5.dx": ("uniform", -0.01, 0.01), "G.tx": ("trunc", 0.05, 2.0)}, corr=None, seed=1)
  # 掃引なら lb.Grid(s, {"3.t": [10, 11, 12], "5.t": [3, 4]})（直積）
  def f(i, sys, seed):                    # sys は i 番目の組の値を入れたシステム、seed はタスクごとの種
      return {"rms": float(sys.rms(vs="focus", field=1, points=1)["rms"]["spot"][0])}
  res = lb.run_batch(f, plan, n=1000, out="mc.jsonl", threads=8)   # 進み具合と残り時間を標準エラーに
  head, rows = lb.read_batch("mc.jsonl")  # 頭（版・システムの hash・種・組の作り方）と {"i", "seed", "result"}
  ```
  i 番目の組は (種, i) だけで決まる（スレッド数・再開・順序によらない）。相関はガウスのコピュラ（周辺分布はそのまま）。
  同じファイルに同じ計算（頭が同じ）なら終わった組を飛ばす。func の中の lensbench の追跡・解析は GIL を外すので並列に進む
  （Python の計算ばかりの func は並列にならない）。Rust からは `lensbench_runs`（`Sampler`・`Grid`・`run`）
- pickle: `pickle.dumps(s)` でシステムをシステムファイルの JSON のバイト列にし、別プロセスで作り直せる（パラメータ変更・ピックアップ・ガラス・エイミング・視野の種類を含め、追跡はビット一致）。コーティングファイルと `coatings=` の表とガラスのカタログは同じパスから読み直す（同じ計算機向け）
- コンフィグをまとめて: `cs = lb.System.load_configs("x.zmx", configs=None)`（省くと全コンフィグ、ファイルは 1 回だけ読む）→
  `lb.trace_many(cs, None, px, py, object=物点)` で同じ物点・同じ瞳のグリッドで全コンフィグを一度に追跡（絞りの径の切替 APMX・APER などもコンフィグどおり）
- システムの値: `s.surface_count`（物体面・像面を含む面の数）、`s.primary`（主波長の番号、1 始まり）、`s.infinite`（物体が無限遠か）、`s.hxhy(i)`（視野 i の正規化視野 (hx, hy)）、
  `s.weights`（波長のウェイト）、`s.aiming`（光線のエイミング `"off"`・`"paraxial"`・`"real"`）、`s.projection`（視野の近軸像高の射影方式。`"tan"`・`"theta"` など、[プロジェクトファイル](project-file.md)と同じ形。代入しても視野の値は変えない）、`s.floating_clip`（半径を固定した面の外の光線をケラレさせるか。
  デフォルトは True で、代入で変えられる）、`s.config_count`・`s.active_config`（状態の数と今の状態、1 始まり）。
  警告は `s.dispersion_warnings()`（分散式の有効な範囲の外の波長で屈折率を求めた材料）と `s.macro_warnings()`（解かずに保存の値のままにした ZPL マクロのソルブと、その理由）
- 編集の続き: `s.remove_config_row("5.t")`（状態の表の行を外す。システムの値はそのまま）、`s.set_unit_pivot("G", (0, 0, 1))`（レンズ・群の回転の中心を変える）
- 最適化の反復を自分で回す: `r, J = s.merit_jacobian(["3.c", "5.t"], merit=None)` で、今の変数の値でのメリットの残差 r と
  Jacobian J（[残差][変数]）。引数は optimize と同じ（terms も使える）
- 一括実行の組の値: `plan.draw(i)`（`Sampler`・`Grid` の i 番目の組の {名前: 値}。`Sampler` は設計値＋ずれ）
- 視野の種類: `s.field_type`、`s.set_field_type(kind, cond=None, fields=None)`（条件で定める視野はプロジェクトファイルの節を参照）
- 物点・瞳座標の解き: `s.solve_ray("object", ("dirsum", 12, 30), object=(0.1, 0.0))`、
  `s.solve_ray("pupil", ("position", 40, (0.0, 0.0)), field=1)` → object・pupil・residual・iterations
- プラグイン（検出器・解析）: 名前で呼ぶ。設定は数・文字列・数の並びの辞書、入出力は名前つきの配列
  ```python
  lb.plugins()                                   # [("rms", "analysis"), ...]。lb.plugin_spec(name) で入出力の説明
  p = lb.Plugin("rms", rings=4)                  # 設定を確かめて準備（知らない設定名はエラー）
  out = p.run(system=s, field=1)                 # システムを追跡するプラグインにはシステムを渡す → {"wfe", "spot", ...}
  outs = p.run_many([dict(field=1), dict(field=2)], system=s, threads=8)  # 入力ごとに並列、結果は入力の順

  def fringe(config, inputs, system=None):       # 試作用: Python の関数を登録（配列はまとめて渡す）
      return {"tilt": ...}
  lb.register_plugin("fringe", fringe, kind="analysis")
  lb.Plugin("fringe", deg=4).run(img=img4)
  ```
- ユーザー定義の光源（拡張が足したもの）: 光線を作って `trace_rays` に渡す。ウェイトは結果に掛けて使う
  ```python
  lb.source_models()                             # {"example_point": "Point source ...", ...}
  r = lb.source_rays(s, "example_point", {"y": 1.0}, wave=2)   # start・direction (n, 3)、weight (n,)。物体の座標系
  t = s.trace_rays(r["start"], r["direction"], waves=[2])

  def fan(config, wl):                           # 試作用: Python の関数を光源に（波長ごとに 1 回、配列で返す）
      return {"start": ..., "direction": ..., "weight": ...}
  lb.register_source("fan", fan)

  def nd50(wl, n1, n2, cos1, path, from_substrate):   # 試作用: 係数を計算で返す膜（cos1 の格子でまとめて呼び、補間する）
      return {"rs": 0 * cos1, "rp": 0 * cos1, "ts": 0.5 ** 0.5 + 0 * cos1, "tp": 0.5 ** 0.5 + 0 * cos1}
  lb.register_coating_catalog("MINE", models={"ND50": nd50})   # 面の膜の名前 ND50 で引く（系を読む前に登録）

  def bump(config, x, y):                        # 試作用: USERSHAPE の形（形の準備ごとに格子でまとめて呼び、補間する）
      a = config["a"]
      return a * x * y, a * y, a * x
  lb.register_shape("bump", bump, params={"a": 1e-4})   # システムファイルの "shape": {"user": {"model": "bump", "config": {"a": …, "radius": 10, "grid": 65}}}

  def vortex(config, x, y):                      # 試作用: 位相板・位置で変わる波長板（USER の面。格子でまとめて呼び、補間する）
      wl, m = 0.55e-3, config["charge"]          # opd は mm。光線は局所の回折格子の式で opd の勾配だけ曲がる
      r2 = x * x + y * y + 1e-12
      return {"opd": m * wl / (2 * np.pi) * np.arctan2(y, x),
              "opd_x": -m * wl / (2 * np.pi) * y / r2, "opd_y": m * wl / (2 * np.pi) * x / r2}
  def radial_hwp(config, x, y):                  # jones は (…, 2, 2) の複素数。opd を返さなければ曲げない
      t = np.arctan2(y, x)
      c, s = np.cos(2 * t), np.sin(2 * t)
      return {"jones": np.stack([np.stack([c, s], -1), np.stack([s, -c], -1)], -2).astype(complex)}
  lb.register_surface("vortex", vortex, params={"charge": 1})
  lb.register_surface("rhwp", radial_hwp)       # 面の行は {"action": {"user": {"model": "rhwp", "config": {"radius": 10, "grid": 129}}}}
  ```
  Python の関数の光源・コーティング・形・面は Python のプロセスの中だけで使え、CLI・GUI からは使えない。登録は `lb.unregister_plugin(name)`・
  `unregister_surface(name)`・`unregister_shape(name)`・`unregister_source(name)` で外せる（登録があれば True）
- 2 光束の干渉縞: `lb.interferogram(beam1, beam2=None, field=1, n=64, scale=1.0, xtilt=0, ytilt=0)` は瞳の上の干渉縞
  （OpticStudio の Interferogram に当たる。`beam2` を省くと参照球と）、`lb.interference_detector(sample, reference, pupil=65, npx=256, ...)` は
  試料と参照の 2 つの経路の場を像面の画素に補間して足した干渉縞（`polarized=True` で偏光の追跡の場）。CLI の `interference` と同じ計算で、
  プロジェクトの光束は `System.load_beams` で読んで渡す
- px・py は list・float32・飛び飛びの配列も受け付ける（float64 に直す）
- ゴースト: `s.ghost_pairs()` → [(a, b), ...]、`g = s.ghost(a, b)` で 2 回反射の経路を展開したシステム（`trace`・`pol` など
  そのまま）。`s.ghost_origin(a, b)` で展開したシステムの面ごとの元の面と反射の面の番号
- システムはオブジェクトごとに独立（プロセス並列にしてよい）。追跡の間は GIL を外す
