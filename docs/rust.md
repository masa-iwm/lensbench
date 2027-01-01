# ライブラリ（Rust）

## 入口: 読む・追跡する・解析する

`use lensbench_analysis::prelude::*;` で主な口がそろう（core の prelude に .zmx の読込 `zmx`・`LoadOptions` と解析 `analysis`・`psf` を足したもの）。それ以外の `pub` のモジュールは上の層のクレートと拡張のための口で、
版の間で変わりやすい。

```rust,ignore
use lensbench_analysis::prelude::*;

lensbench_core::init_from_env(); // LENSBENCH_GLASSCAT・LENSBENCH_THREADS など（使わないなら呼ばなくてよい）
lensbench_lang::register(); // 誤りの文・注意の和訳の表（表示の言語が日本語のとき使う。呼ばなければ英語）
let opt = LoadOptions { catalog_dirs: vec!["glass".into()], ..Default::default() };
let sys = zmx::load_with("lens.zmx".as_ref(), &opt)?;
// 視野 1 の瞳座標 (px, py) の光線（Trace.rays の各光線に像面の位置・光路長・けられ）
let t = sys.try_trace(FieldSel::Index(0), &[0.0, 0.5], &[0.0, 0.5], None, None, false)?;
// 回折 MTF（多色）・PSF（2 次元の結果は Grid2: 座標 x()・y() と行優先の data()、psf.i[iy][ix]）
let m = analysis::mtf(&sys, FieldSel::Index(0), Waves::All, None, &[10.0, 50.0])?;
let p = psf::psf(&sys, FieldSel::Index(0), Waves::All, PsfOpts::default())?;
// 近軸量（EFL・瞳など）は report::cardinal、波面は analysis::wavefront、Zernike は analysis::zernike
```

- 計算ごとの設定は文脈で渡す: スレッド数 `with_threads(Some(n), || ..)`、中断 `par::with_cancel(Some(&token), || ..)`、
  拡張の表（カタログの形式・面のモデル・プラグイン）`ext::with(Arc<Ext>, || ..)`、ファイルの口
  `vfs::with(Arc<dyn vfs::Fs>, || ..)`（`vfs::MemFs` に入れたファイルからシステムを読める）。どれも並列の作業のスレッドへ引き継ぐ。
- プロジェクト（レンズ・群・カタログのレンズを組むシステム）は `lensbench_project::open`、CLI・serve と同じ解析の呼び出しは
  `lensbench_engine::Session`。

## 拡張の約束: 外のクレートから足す

別のリポジトリのクレートから解析・プラグイン・検出器・ユーザー定義の面と形・光源・材料・コーティング・カタログの形式を足し、自分の exe・wheel を組める
（DLL は使わない。静的にリンクする）。依存するのは `lensbench-sdk` 1 つ。

- 足すものは `lensbench_sdk::Extensions` 1 つにまとめる: `.plugins(..)`・`.analysis(..)`・`.detector(..)`・
  `.surface_model(..)`・`.shape_model(..)`・`.source_model(..)`・`.material_catalog(..)`・`.coating_catalog(..)`・`.coating_source(..)`・`.catalog_source(..)`・`.messages(訳の表)`。GUI の見せ方は `lensbench_sdk::gui::GuiExtensions`
  （`gui_analysis`・`gui_detector`・`gui_translations`）、Python の関数は `lensbench_sdk::py::PyExtensions`（`py_module`）。
- 入口に渡す: CLI は `lensbench_sdk::cli::main(ext)`、GUI は `lensbench_sdk::gui::main(ext)`、Python の拡張モジュールは
  `#[pymodule]` から `lensbench_sdk::py::module(m, ext)`。呼ぶ順の約束は無い。
- 2 つの拡張を `merge` すると、同じ名前のもの（解析・検出器・プラグイン・面と形と光源のモデル・材料のカタログ・コーティングの一覧と中のコーティング・カタログとコーティングの拡張子）はエラーになる
  （置き換えるときは後の方に `.replacing()`）。`Extensions::named(..)` の名前はエラーの文にだけ使い、サブコマンドなど
  ユーザーに見える名前には入らない。
- 解析の図は `Analysis::figure` で図の記述（`lensbench_sdk::analysis::figure` の `Figure`・`View`・`Panel`・`Series`・`Image`・`Bars`・`Text` など）を返す。
  GUI の結果のカード・レポート（`report --analyses`）・CLI の `--plot`・serve と Python の `figure` が同じ図を描く（GUI 側に図を描くコードは要らない）。
- 足し忘れは `lensbench_sdk::check(&ext)` で見つかる（GUI の見せ方の無い解析・欄の無い検出器・反転の約束を守らない面・勾配が矢高の差分と合わない形・約束を守らない材料）。
  試験で呼ぶ。
- **約束の型** は `lensbench-sdk` が再輸出するものだけ（一覧は `crates/lensbench-sdk/API.txt`）。各クレートのほかの
  `pub` は中の都合で変わる。一覧の試験（`tests/api.rs`）が見るのは再輸出の名前だけで、型の中身（関数の引数・
  フィールドなど）の変化は公開 CI の雛形のジョブ（`examples/extension` を組んで試す）が止める。0.x の間はマイナー版で約束を壊してよく、壊す変更は [変更点](changes.md) の Rust API に書く。
- 外は git のタグ（`v0.5.0` から）か rev で参照する。pyo3・serde・schemars は SDK の再輸出
  （`lensbench_sdk::py::pyo3`・`serde`・`schemars`）を使い、自分の Cargo.toml に直接書かない
  （版がずれると型が合わない）。derive には `#[serde(crate = "lensbench_sdk::serde")]` などを付ける。
- 雛形は `examples/extension`（プラグイン・解析と GUI の見せ方・Python の関数・試験）。写して始める。profile・
  `[patch]` は git 依存から伝わらないので雛形の Cargo.toml に写してある。Cargo.lock は公開のものを写すと、公開の CI で
  試した依存の版になる。
- アロケータは入口の側で決める: SDK の入口（`cli::main`・`gui::main`・`py::module`）は `#[global_allocator]` を
  置かない。公開の exe・wheel は mimalloc を使っていて、外で組む exe・wheel も同じ速さにするには、入口を作るクレートに
  `#[global_allocator] static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;` を 1 つ置く（雛形の `src/lib.rs`。
  wasm では置かない）。置かないと OS のアロケータで動き、値は同じで、光線追跡・カタログの読み込みが遅くなる。
  wasm のアロケータは `lensbench-web`（`lensbench_sdk::web`）が持つ（メモリを大きめに広げる。Windows の Chrome では
  少しずつ広げると大きな一覧で数十秒かかる）ので、外で組む Web の入口では置かない（置くと 2 つになって組めない）。
- Web 版: 雛形の `web`（wasm32 だけ）が `#[wasm_bindgen(start)]` で拡張を入れる（wasm-bindgen は
  `lensbench_sdk::web::wasm_bindgen`）。組み立ては同じタグの公開リポジトリで
  `CRATE=<パッケージ名> MANIFEST=<外の Cargo.toml> scripts/build_web.sh <出力先>`。画面用（feature `gui`）・
  計算の Web Worker 用（`worker`・`threads`）の wasm を作り、公開の Web 版のページ・JS と一緒に置く
  （[Web 版](web.md)）。同梱のファイルは `lensbench_sdk::web::set_extra`。

### 拡張の口（プラグイン・面・形・材料）

- `lensbench_core::plugin`: 検出器・解析のプラグインの約束。`Plugin`（名前・種類・`prepare(&Config)`）と
  `Instance`（`run(&Context, &Arrays) -> Arrays`）を実装し、`Registry` に名前で登録する。`run` は状態を持たず、
  同じ `Instance` を複数スレッドから呼んでよい（`run_many`）。システムを追跡するものは `Context` でシステムとコーティングを受け取る。
  多くの方向の微分を流す解析は、任意の `linearize`（`run` と同じ出力と、入力の微分 1 方向から出力の微分を作る `Linear`）を
  実装すると、呼ぶ側は解析を 1 回で済ませられる（デフォルトは None）。
  同梱のプラグインはワークスペース内の crate（`lensbench-analysis`）で、CLI・Python に組み込む（`lensbench plugins`）
- `lensbench_core::usersurf`: ユーザーが定義する面の口。形は頂点の平面に限り、`SurfaceModel`（名前・`prepare(&Config)`）の
  `SurfaceInstance::deflect`（交点・入射方向 → 出射方向・OPD に足す光路長）と `paraxial_power`（近軸の屈折力）を実装して
  拡張の表 `lensbench_core::ext::Ext` に `add_surface_model` で足す（`ext::with` で計算ごとに渡す、
  または `ext::set_default`・`update_default` でプロセスのデフォルトにする。カタログの形式・プラグインも同じ表）。面は種類 `USER` に `user = {"model": 名前, "config": {…}}`（システムファイル・`set_surface_data`・GUI の
  「ユーザー定義の面」）。偏光は理想レンズと同じく方向の変化の最小の回転、dOPL/dp・着地点の微分は未対応、.zmx には書けない、前後は空気。
  同梱のモデル `ideal_mapping`: 画角 θ → 像高 h を与える理想レンズ（`f`、`mapping` = `tan`（f tan θ、理想レンズとビット同じ）・`theta`（f θ）・
  `sin`（f sin θ）・`equisolid`（2f sin(θ/2)）・`stereographic`（2f tan(θ/2)）・`poly`（h = f(θ + c₁θ³ + c₂θ⁵ + …)、`coef`）・
  `table`（`theta_deg`・`height` の表を PCHIP で補間））。同じ方向の光線は焦点面の (h(θ), f) に無収差で集まる（物体は無限遠を想定）
- `lensbench_core::usershape`（SDK では `lensbench_sdk::shape`）: ユーザーが定義する形の口。面の形は土台の二次曲面
  （`c`・`k`）にモデルの矢高を足したもので、働きはふつうの屈折・反射（材料・コーティング・偏光・dOPL/dp・着地点の微分・
  レンズの反転はほかの面と同じに効く）。`ShapeModel`（名前・`prepare(&Config)`）の `ShapeInstance::sag(x, y)`
  （土台に足す矢高と勾配 (z, ∂z/∂x, ∂z/∂y)）を実装し、変数にしたい設定の項目は `dsag(項目, x, y)` も返す。
  `Extensions::shape_model` か拡張の表の `add_shape_model` で足す。面は種類 `USERSHAPE` で、書き方は 2 通り:
  - 編集の操作（`set_surface_data` の `data`）: `"typ": "UserShape", "shape": {"model": 名前, "config": {…}, "flip_z": …, "mirror_x": …}`
  - システムファイルの面の行: `"shape": {"user": {"c": …, "k": …, "model": 名前, "config": {…}, "flip_z": …, "mirror_x": …}}`

  設定の数の項目（`Num`。数の並びは除く）はパラメータ `3.u_<項目>`（変数・ピックアップ・微分）。`params()` に宣言した項目は拡張を入れた時から読め、宣言していない項目はその項目を持つ形を準備するまで読めない。約束は、クリア半径の少し外まで
  有限で勾配が連続、`prepare` は軽い（値を変えるたびに作り直す）、状態を持たずどのスレッドから呼んでもよい。
  ミラーの後・レンズの反転（z・x の向き）は core が包むので、モデルは何もしなくてよい。近軸の曲率は土台の c に頂点の
  2 階（勾配の差分、幅はクリア半径の 1e-6）を足したもので、YZ 面だけ。.zmx には書けない。`check_shape(モデル, 設定, 半径)` で約束を確かめられる
  （`lensbench_sdk::check` は `example_config`・`example_radius` で呼ぶ）

  面の上の位相（回折・メタ面）は `ShapeInstance::phase(x, y)` で (Φ [rad], ∂Φ/∂x, ∂Φ/∂y) を返す（デフォルトは None で位相なし。
  頂点で None なら位相を持たないとみなす）。扱いは Binary 2 と同じ: 屈折・反射の後に回折の式で向きを変え、光路長に
  λ/2π · Φ を足し、電場は向きの変化と同じ最小の回転で回す。近軸は頂点の ∂²Φ/∂y² を屈折力に足す。回折次数・波長には
  よらない値を返す（次数は設定に持つ）。位相を持つ面を通る光線の dOPL/dp・着地点の微分は Binary 2 と同じく未対応（エラー）。
  `check_shape` は位相の勾配も差分と比べる

  位置ごとの Jones 行列（偏光子・波長板・メタ面の偏光の働き）は、`ShapeInstance::jones(x, y, 波長)`（USERSHAPE）と
  `SurfaceInstance::jones(x, y, 波長)`（USER）で [A, B, C, D] を返す（デフォルトは None。頂点・0.55 µm で None なら持たない
  とみなす）。偏光の追跡で、面の処理（USERSHAPE はコーティングの係数と位相の回折、USER は向きの回転）の後に交点ごとにかける。基底は
  Jones 面と同じ（局所の ±z を出射の向きへ移す最小の回転で運んだ x・y、`lensbench_core::trace::apply_jones`）。USERSHAPE の
  反転は core が包み（z では同じ、x では映した点の行列の B・C の符号を替える）、USER では `flip` が同じ約束を守る
  （`check_flip` が確かめる）。モデルが途中の点で None を返すと、その光線は偏光のエラー
- `lensbench_core::usersource`（SDK では `lensbench_sdk::source`）: ユーザーが定義する光源の口。`SourceModel`（名前・`prepare(&Config)`）の
  `SourceInstance::rays(波長 µm)` が光線の始点・方向・ウェイト（`SourceRays` の `p`・`k`・`w`）を返す。光線は物体の座標系（有限物体は物体面、
  無限遠物体は面 1 の変換の前の座標系）で、方向は規格化しなくてよい（長さ 0 はエラー）、ウェイトは 0 以上の相対的な強さ。
  `Extensions::source_model` か拡張の表の `add_source_model` で足し、`source_model(名前)` で引く。`System::source_rays(光源, 波長の番号)` が
  大域に直し（`Launch::Rays` にそのまま渡せる）、約束を守らない光線はエラー。約束は、同じ設定・波長なら同じ光線（乱数は種を設定に持つ）、
  状態を持たずどのスレッドから呼んでもよい。`check_source(モデル, 設定)` で約束（F・d・C 線で 1 本以上、有限、ウェイトが 0 以上、2 回で同じ）を
  確かめられる（`lensbench_sdk::check` は `example_config` で呼ぶ）。Python からは `lensbench.source_models()`・`lensbench.source_rays(系, 名前, 設定)`
- 光線のウェイト（非順次の追跡の段 0）: `System::trace_source(光源, 波長の番号, 止める面, 記録)` は光源の光線を追い、追跡の結果
  `Trace::w` に光源のウェイトを持たせる（`Trace::weight(i)`、ウェイトの無い追跡は `w` が None で 1。光線の値は `Launch::Rays` の追跡と同じビット）。
  順次の追跡はコーティング・吸収の透過率をウェイトに掛けない（透過率は偏光追跡の結果にあり、掛けるのは解析の側）。非順次の追跡では境界で分かれる
  たびにウェイトに掛ける。`SourceRays::powers(全パワー W)` は光線のパワー P × w / Σw（ウェイトは相対的な強さのままで、絶対の値は全パワーで決める）。
  `lensbench_analysis::irradiance::detect(追跡, 設定)` は光線を最後の面のローカル座標で画素に数える検出器（インコヒーレント、ウェイトの和・照度 W/mm²・
  本数。画素の和は検出面に届いたウェイトの和、画素の座標は干渉の検出器と同じ中心の約束）、`spot_moments` は重み付きの重心と RMS 半径。
  `lensbench_core::rng::CounterRng` は種・光線の番号・出来事の回数・何個目かだけで決まる乱数（光線をどの順・スレッドで追っても同じ数）。
  `lensbench_project::raypath` は出来事（面の名前 `FaceId`・透過・反射・全反射・散乱・吸収・検出）と経路（出来事の列）の型で、
  `RayPath::sequential`（光束の path・turn を当てて展開したシステムの面の列）と `RayPath::ghost`（ゴーストの面 a・b）で順次のシステムの経路を作る
- 物の場面（非順次の追跡の段 1）: `lensbench_project::scene::Scene::from_project(プロジェクト, 環境)` は、光束ごと（無ければ BS の経路ごと）の
  展開を全部足して、物（レンズ・ミラー・絞り・面・検出器・機構部品）を大域の座標に 1 回だけ置いた場面を作る（`scene::expansions` が使う展開）。
  往復・別の経路で同じ所・同じ形の面は 1 つの面にまとめ（`SAME_TOL` = 1e-9 mm）、どのシステムの何番の面・どの `FaceId` から来たかを `Face::refs` に持つ。
  レンズはガラスの区間（`Region`）でつながった面の集まりで、縁は OpticStudio のレンズの形（形はクリア半径＋チップゾーンまで、その外はレンズの半径まで
  平らな輪、側面はレンズの半径の円柱）。軸のそろわない区間・円でない開口の面（BS のキューブ）の縁は作らない（`Object::closed` が false、
  `Scene::notes`）。面の両側の媒質は局所の −z 側 `minus`・+z 側 `plus`（円柱は内側が `minus`）。順次のシステムだけから作るときは `add_system` と `finish`
- `lensbench_core::usermaterial`（SDK では `lensbench_sdk::material`）: ユーザーが定義する材料の口。`MaterialModel`
  （名前・`index(波長 µm, 温度 °C, 気圧 atm)`、任意で `tref`・`range`・`transmittance`）を、名前つきのカタログの単位で
  `Extensions::material_catalog(名前, モデルの並び)` か拡張の表の `add_material_catalog` で足す。カタログは AGF の
  カタログと同じに名前で引く（.zmx の GCAT・プロジェクトの `glass_catalogs`・`材料@カタログ`、大文字小文字は問わない。
  フォルダの同じ名前の AGF より先で、システムファイルを読むときは注意を返す。同梱のカタログ SCHOTT・OHARA と同じ名前は
  `Extensions` を入れる時（`install`・`ext`・`check`）のエラー）。屈折率は組み立てた時でなく求める時の拡張の表で決まる（システムはモデルを持たない。
  表に無ければ材料とカタログの名前を言うエラー）。システムのガラスの表に分散式の枝の 1 つとして入るので、dn・disp・範囲の外の注意・
  内部透過率はガラスと同じに効く。約束は、`index` がシステムの空気に対する相対屈折率をシステムの温度・気圧で返す（空気・温度の
  換算はモデルが持つ。屈折率を環境に合わせないときは `tref` と 1 atm で呼ぶ）、状態を持たずどのスレッドから呼んでも
  よい。システムファイルにはカタログの名前だけを書き（hash は空）、カタログを足していないプロセスで読むとカタログが
  無いエラー。.zmx に書くと GCAT にカタログの名前が入るが、OpticStudio には無い（エクスポートの注意に挙げる）。`check_material` で約束を確かめられる
- `lensbench_core::usercoating`（SDK では `lensbench_sdk::coating`）: コーティングのカタログに外から足す口。コーティングの中身は今ある型の
  `CoatingSet`（層の並びとその材料 `mate`・`coat`、TABLE の `table`、特性行列のモデル `models`、実測表 `measured`、係数を計算で返すコーティング `user`。
  `CoatingSet::parse_dat` で COATING.DAT の形式の文から作れる）。2 つの口がある:
  - **コーティングの一覧**: `Extensions::coating_catalog(名前, 膜の組)`（拡張の表では `add_coating_catalog`）。中のコーティングは .zmx の
    面のコーティングの名前で引く（大文字小文字は問わない）。2 つの一覧に同じ名前のコーティングがあると `Extensions` を入れる時のエラー
  - **コーティングのファイル形式**: `Extensions::coating_source(..)`（`CoatingSource`: 拡張子と `load(パス) → CoatingSet`）。
    .zmx のコーティングファイルと同じフォルダの `<膜の名前>.<拡張子>` を、同梱の `.lbcb` などと同じにコーティングの名前で読む（同梱の
    形式が先。同梱と同じ拡張子を足すと足した方で読む）。CLI の `--coatings` などで明示して読むファイルも拡張子で選ぶ

  コーティングの名前を引く順（上ほど先）: システムに書いた表 → 明示して読んだモデル・実測表（`--coatings`）→ 登録したコーティングの一覧 →
  .zmx のコーティングファイル（COATING.DAT）の COAT・TABLE → コーティングのフォルダのファイル → 共有の保管場所。拡張を入れると、同じ .zmx
  でも COATING.DAT の同じ名前のコーティングが一覧のコーティングに替わる。一覧のコーティングと同じ名前のコーティングがほかにあれば注意を返す（`Coatings::notes`、
  CLI の `coatings` の `notes`。どのコーティングを一覧から入れたかは `registered_coatings`）。一覧の層の材料がコーティングファイルの同じ名前の
  材料と違えば `<材料>@<一覧の名前>` に替えて入れる。コーティングの計算は同梱のコーティングと同じ。
  - **係数を計算で返すコーティング**: `CoatingModel`（`coefs(&CoatInput) → CoatCoefs`: 波長・前後の屈折率・入射角の cos・
    透過/ミラー/屈折面での反射・基板の側から入るかを受けて rs・rp・ts・tp を返す）を `CoatingSet::add_user(名前, モデル)` で
    コーティングの組に入れ、一覧かコーティングのファイル形式から名前で引く。約束は同梱のコーティングと同じ（パワーで規格化した複素振幅、各側で
    p = s × k、伝搬の位相なし、反射の p は反射の後で反転）。偏光追跡・ghost・干渉などコーティングを使う所は全部同じ経路を通る。
    `check_coating_model`（`check_coatings` も呼ぶ）で有限・|r|² + |t|² ≤ 1・垂直入射で s と p が同じを確かめる。
    CLI の `coatings` の種類は `user`（注記はモデルの `doc`）。光線ごとに呼ぶので重い計算は避ける

  `check_coatings` で約束（コーティングの名前・材料の行・層の厚み・表の角度の昇順など）を確かめられる。Python からは
  `lensbench.register_coating_catalog(名前, files=[…], dat=…)` で同じ表に一覧を足せる。GUI のコーティングの欄の補完の候補にも一覧のコーティングが出る

## 文書の編集: `lensbench_project::doc_ops` と lensbench-docedit

プロジェクトを編集する道は 2 つの層に分かれる。

- **`lensbench_project::doc_ops`（文書の操作）**: プロジェクトのブロックを id で指して変える・足す・消す・動かす、群にする・
  解く、面の並びにまとめる・分ける、状態の操作、面の番号の付け替え（`DocOp`、スキーマ `docs/schema/doc-ops.schema.json`）。当てると id の参照（状態の値・
  ピックアップ・面の参照・機構部品・設計の変数の名前など、`refs`・`var_refs`）も付いて来て、当てた後のプロジェクトを型で
  読み直して確かめる。2 つの文書の差を操作にする `diff` もここ。serve の `doc_edit` はこの操作をそのまま受ける。
  画面の言葉（行・欄・図の場所）は知らない
- **lensbench-docedit（文書の編集）**: GUI の編集を文書の操作にする。要素の欄（`elem_doc`）・図のキー・ドラッグ・差し込み
  （`fig_edit`）・BS のポートの先（`port_edit`）・上の並びの状態・群・経路（`bar_edit`）・光束と仕上げ（`beam_doc`）・システムの設定
  （`sys_doc`）・面の表（`doc_edit`・`face_edit`）が、文書と見え方を読んで `DocOp` の並びを返す。見え方は、保存の
  `gui.view`（`gui_view`。ロック・今の状態と光束）と、それを当てた要素の行の並び（`doc_view`）。図・要素の札・面の表で選んだ物（`selection`、要素の id と要素の中の面の番号で持つ）と、
  計算の条件の帯（`conditions`）、結果のボードのカード・組・比較の基準・文書の控え（`board`。カードの解析はレポートの並びの `AnalysisItem` と同じ型）も
  ここに置き、画面は描く前に番号へ直して読むだけ。ファイル・.zmx を開いて編集する
  文書にする所（`doc_open`、前の絞り・要素の id・先頭の空気）もここ。位置ごとに分かれた複数のファイルを 1 つの文書の
  状態にまとめる所は `merge_states`（CLI の `merge-states` も使う）、特許などの処方の表の文字から文書を作る所は `lens_table`（CLI の `from-table`）。元に戻す段の名前（`steps`、変わった所と前後の値）と、
  文書の行をレイアウトの 2D の図（lensbench-draw の `view2d`）の要素・寸法線に読み、図の上の動きを文書の量に直す所（`figure`）も持つ。編集している文書 1 つは `doc::Doc`（正のプロジェクト
  と見え方。開く・保存の形・操作を当てた文書）、開いている文書の並び（タブの次・前、最近のファイル、題、閉じる前に聞く文）は `docs`、
  保存する JSON と変更の印は `doc_save`。今の文書を替えるのは操作を当てる側（GUI）だけ

画面に出す行・列・字と、打った字の読み方、頼む操作、変えられない理由は lensbench-gui-model（ツールキットに依らない。今はレンズ
データの表 `lens_data`・状態の表 `state_table`・プロパティの要素 `elem_fields`、システム `sys_fields`、面の詳細 `surf_fields`、機構部品 `mech`・上の帯のメニューとパレット `menu`・構造の木の物への操作 `node`・注意の一覧
`notices`・カタログの部品とガラス `catalog`・カタログに無いガラスで開けなかったシステム `missing_glass`・実行の設定 `run_set`・解析の結果の表 `results`・スクリプトの実行の中身 `script`）。設定の欄は `fields` の `Row` の並びで、値を読む・書く関数を持つ。メニューは画面が今の様子を `menu::Host` で答えて行を受け取り、押した行の `Cmd` を当てる。面の挿入・削除（`SysOps`）、面の値の変更（`route`・`write_ops`）、状態の表の編集
（`McEdit::ops`）は、文書を借りて読み、`DocOp` の並びを返す。当てるのは画面の側。
カタログは、serve の `lenses`・`glasses` の答えを行に読み（`parse_lenses`・`parse_glasses`）、絞り込み・並べ替え・選んだ行を `List` が持つ。文書に足す・
差し替えるのは `Target`（文書と、選んでいる物・足す所）で、編集 `CatEdit` を返す。未完の品を補う欄と保存する値は `catalog::fill` の `Draft`、
検出器・光源の欄と状態の表が選ぶカメラ・光源は `Devices`。
画面が持つ文書は `doc_core::DocCore`。文書（`combo_doc::ComboDoc`。正と見え方・版・行の覚え。操作は `apply_ops` で当てる）・
保存先と読んだ元（`DocLoc`）・組んだシステムの写し（`SysCopy`）を 1 つに持ち、表の行が今の文書の物か、組み直しを待たせた値の行き先、
組めない編集を戻す所、未保存の印を決める。元に戻す・やり直すの段（下の `ComboHist`・`ServeHist`）も持ち、次に動かす段と、読ませ方（`LoadPlan`）を決める。
前の読み込みを待つ間に変えた文書をいつ読ませるか・組み始めるか、待つ間に文書が変わった返事を使わないこともここで決める。
計算もファイルの読み書きもせず、画面は組み直しの始まりと終わりを知らせ、返った次にすること（`Next`）をする。元に戻す・やり直すの段は `undo` が持つ: `ComboHist` は画面での
変更を落ち着いたところで 1 段にまとめて名前を付け、serve に積むまで持ち、`ServeHist` は serve の段の写し。`undo::sets::SetHist` は文書に入らない
実行の設定の段で、`merged` が文書の段と積んだ順に合わせて 1 本にする。serve に頼む所と、文書を替えた段（新規・開く）は画面の側。
実行の設定は `run_set` の `OptSet`・`SwapSet`・`TolSet`・`ThermalSet` と `lensbench_project::ZoomSaved` が値を持ち、serve の params と行き来する。設定の欄は、計算の設定の型の
スキーマと `Desc`（欄の並びと短い名前）から作る。表（変数・メリットファンクションの項・差し替えるレンズ・出発点・状態・公差）は
設定を借りる `Sheet` で、`run_set::names` がパラメータの名前の候補と説明を作る。表の選択と書き換え中の字は画面の側が別に持つ。
解析の結果（JSON）は `results::sheet::Sheets` が、名前と単位の付いた表の並びにする（丸め・並べ替えの順も）。写し・CSV の表は `results::tables`。
実行の結果は `run_result::RunResult`（計算の側の型のまま）で、カードに出す字・表・図・畳める節は `run_out` が `Part` の並びにする。文書に入れる操作は `run_apply`。
面の表の値の型は `lensbench_project::surface_view`（serve の `surface` の答え）、注意の型は `lensbench_project::notices`（`notices` の答え）。

計算を回す所は lensbench-gui-run（ツールキットに依らない。計算の口 `lensbench-engine` に依る）。`worker::Worker` が要求（`Tag` と serve の
呼び出し）を文書ごとの順番で別のスレッドに渡し、システムが変わったら待っている解析を捨てて回っている解析をやめさせる。最適化などの長い計算は
別のスレッドで回す。文書ごとの `lanes::Lanes` は、本体と図の下書きの 2 本の列を持つ。図を読み込みと解析より先に出し、画面が溜めた要求も
待っている数に入れ、システムが変わる前の返事（`Back::Dropped`）を使う物と分けて返す。結果が出たら渡された関数を呼ぶので、画面はそこで描き直して `poll` する。値を動かしている間にどの解析を
すぐ回すか・粗いグリッドで回すかは lensbench-gui-model の `pace`。Web 版では同じ `Worker` が計算の Web Worker に要求を渡し、中の入口は `worker::entry`。

カタログの品のページを読むアプリ内のブラウザは lensbench-browser（Windows の WebView2。同じ exe をもう 1 つ起こし、字と落としたファイルを標準出力で受け取る）。
届いた物の扱いと、選んだ行を裏で読む順は lensbench-gui-model の `catalog::auto_fill`。

操作で書けない形は、lensbench-docedit が理由のエラーを返す（黙って文書を書き換えない）。外のプログラムから編集するときは、画面の層を
通さずに `doc_ops` の操作を作って serve の `doc_edit` か `doc_ops::apply` に渡す。

## パラメータ変更・光路長の微分・光線の解き

- `lensbench_core::param`: システムを作り直さずにパラメータを変える。面は番号か名前（コメント）で、`sys.param("L1.t")`・
  `sys.param("3.c")` のように指定し、`set_param`・`with_params`（軽い複製）で変える。種類は `c` `r` `k` `a2`〜`a16`
  `t` `dx` `dy` `tx` `ty` `tz`（座標ブレークならその値、他の面は前のチルト偏心）、`dn`・`disp`（媒質の屈折率のずれと
  分散の相対変化: n = n0 + dn + disp·(n0 − n0(主波長))）。変えたシステムの追跡は同じ値の .zmx を読み直したシステムとビット一致する。
  ほかの種類（クリア半径・開口・システムの値・ソルブの条件の値など、状態の表の行にするもの）は [パラメータの名前](params.md)
- `lensbench_core::edit`: システムの編集。`insert_surface`・`delete_surface`・`set_surface_fields`（名前と値の組）・
  `set_surface_type`・`set_material`・`add_pickup`・`add_solve`・状態の表 `Configs`（`set_config_row`・`config(k)`）。
  システムの欄は書き換えられない（読むのは `sys.surfaces` など、文書は `sys.prescription()`）。値を直すときは
  `sys.edit(|p| { p.surfaces[3].t = 5.0; Ok(()) })`（屈折率・ピックアップ・ソルブ・自動のクリア半径を作り直す）か、
  値をそのまま置く `edit_raw`。文書から作るのは `Prescription::build`・`build_raw`。媒質の約束は OpticStudio と同じ
  （面の後ろは面の材料、ミラー・座標ブレークは前の媒質）
- `lensbench_core::units`: レンズ・群（面の範囲の組）の単位のパラメータ `lens2.tx`・`G.shift` など。剛体の偏心・チルトは
  座標系にかけ、`shift`・`dn`・`disp` は面のパラメータの組合せ（光を折る部品の `shift` は剛体の動き）。`flatten_units` で座標ブレークに展開（.zmx のエクスポートで使う）
- `lensbench_core::fermat`: `opl_grad`・`trace_grad` で、1 回の追跡の交点から光線ごとの dOPL/dp を全パラメータ分まとめて
  求める（フェルマーの原理。始点と最後の面の交点を固定した微分）。物点の移動 `objx`・`objy` も
- `lensbench_core::solve`: `solve_ray` で、未知数 2 つ（物点の x・y か瞳座標）を、残差 2 つ（面での位置と目標の差、
  または 2 つの面での方向余弦の和・差）が 0 になるよう解く。ダブルパスで主光線を法線入射させる物点などに使う
