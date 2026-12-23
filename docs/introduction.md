# lensbench

カタログレンズを組み合わせた光学系の評価・最適化のための、順次光線追跡ツール（開発中）。
A sequential ray-tracing tool for evaluating and optimizing systems built from stock lenses (work in progress).

**ブラウザで試す: [Web 版](app/)**（GUI をそのままブラウザで動かす。サンプルのシステムだけ同梱）

- Windows の GUI（インストール不要の単一 exe）、Linux・Windows の CLI、Python、ブラウザの Web 版
- .zmx（面のまま、またはレンズごと）と AGF のガラスカタログを読み、カタログのレンズをブロックで組む
- スポット・波面・Zernike・MTF・PSF・簡易 POP・ゴースト・干渉縞・コーティングと偏光、最適化・モンテカルロ公差・ズーム・カタログレンズの差し替え
- 計算結果は OpticStudio の出力と数値で照合している（照合に使った基準データは `tests/` に置く）

Zemax および OpticStudio は Ansys, Inc. の商標です。lensbench は Ansys とは関係がなく、その製品の互換品ではありません。

## 構成

| ディレクトリ | 中身 |
|---|---|
| `crates/lensbench-core` | 光線追跡のライブラリ（システム・追跡・ソルブ・OPD） |
| `crates/lensbench-lang` | エラーの文・注意などの和訳の表（`lensbench_lang::register()` で core の訳に足す） |
| `crates/lensbench-formats` | core の上のファイルの形式（.zmx の読込とエクスポート） |
| `crates/lensbench-step` | STEP（ISO 10303-21）の読み取り。依存なし |
| `crates/lensbench-catalog` | カタログの検索・絞り込み・品の項目の補完、STEP からの寸法の測定（project の上） |
| `crates/lensbench-project` | ブロックで組むプロジェクトファイルと面への展開 |
| `crates/lensbench-nsc` | 非順次の追跡（物の場面の上で交点の距離で次の面を決め、Fresnel で分岐・散乱・検出器・経路の表。project の上） |
| `crates/lensbench-runs` | 一括実行（公差・モンテカルロ・掃引を並列に回し、JSONL に書いて途中から再開）、共通の乱数と検出器の雑音 |
| `crates/lensbench-optim` | 減衰最小二乗の最適化（メリットファンクションの項・ZPL マクロの項 ZPLM）とズームカーブ |
| `crates/lensbench-design` | メリットファンクションの項・モンテカルロ公差・レンズの差し替え（設定と結果の JSON、公差の計算）、コーティングのモデルのフィッティングと設計 |
| `crates/lensbench-export` | エクスポート（レイアウトの 2D・3D・STEP、追跡結果の CSV・JSON・npz） |
| `crates/lensbench-cad` | メーカーの品の CAD データ（公式の STEP）の取得・保管場所・形の測定、コーティングのモデルの取得 |
| `crates/lensbench-analysis` | 実光線の解析（MTF・スポット・Zernike・波面・PSF・POP・焦点の掃引・ファイバ結合・収差図・フットプリント・相対照度）と同梱のプラグイン: システムを追跡する解析（スポット・MTF・PSF など）、Huygens PSF・MTF・ゴーストの経路・単色の干渉縞・偏光のグリッドの計算 |
| `crates/lensbench-gpu` | GPU（wgpu の compute shader）の計算。今は Huygens PSF の和（単精度） |
| `crates/lensbench-verify` | 照合試験の枠組み（`lensbench verify`） |
| `crates/lensbench-sdk` | 外のクレートから解析・プラグイン・面・形・材料を足して自分の exe・wheel を組むときに依存する 1 つのクレート（[ライブラリ](rust.md) の拡張の約束） |
| `crates/lensbench-engine` | 実行の層: 解析の登録簿・システムの読み方・serve の場（`Session::call`）。CLI・GUI・Web 版が使う |
| `crates/lensbench-cli` | コマンドライン（`lensbench`）。引数の解釈と serve の要求を運ぶ道（TCP・パイプ） |
| `crates/lensbench-docedit` | GUI の編集（要素の欄・図・表・システムの設定）を文書の操作にする層と、文書の見え方（経路に沿った要素の行、ロック・今の状態）、ファイル・.zmx を開いて編集する文書にする所。画面に依らない（GUI が使う。[ライブラリ](rust.md) の「文書の編集」） |
| `crates/lensbench-gui-base` | GUI の決まりと値のうち、ツールキット（egui）に依らない所（同梱の解析の一覧・引数の欄の値の決まりと計算に渡す引数の組み立て・訳を引く口・区画の枠の大きさとたたみ・書き換える表のセルと行の決まり・表と表計算の行き来・色の値）。計算は呼ばない（図の描き手 `lensbench-draw` を通して、図の記述の型だけを `lensbench-analysis` から使う） |
| `crates/lensbench-gui-model` | GUI の画面の中身のうち、ツールキット（egui）に依らない所（レンズデータの表と状態の表の行・列・見出し・セルの字と打った字の読み方、状態の表の編集を文書の操作にする所、レンズ・群のブロックの木とロック、見せ方の好み、上の帯のメニューとパレットの項目、構造の木の物への操作、キーの一覧、注意の一覧の行、カタログの一覧の行と絞り込み・品の説明・文書に足す・差し替える編集・未完の品を補う値・カメラと光源の参照、実行（最適化・差し替え探索・ズーム軌跡・公差・熱の構成）の設定の欄と値・表・パラメータの名前の候補、解析の結果の表とそのエクスポート、実行の結果の表・図と文書への反映、スクリプトの実行の中身）。計算は呼ばない（`lensbench-engine` に依らない） |
| `crates/lensbench-gui-run` | GUI の計算の回し方（要求の順番待ち・中断・進み具合、値を動かしている間に回す解析、Web 版の計算の Web Worker との受け渡しとブラウザに残すファイル）。計算は serve と同じ API をプロセス内で呼ぶ。ツールキット（egui）に依らない |
| `crates/lensbench-gui-kit` | GUI の部品（欄・表・メニュー・図の拡大縮小・グラフの道具・色・フォント）。計算は呼ばず、部品を直してもパネルとアプリの組み直しだけで済む（図の描き手を通して `lensbench-analysis` の図の記述の型に依るので、解析を直すとこのクレートも組み直す） |
| `crates/lensbench-draw` | GUI の図の描き手のうち、ツールキット（egui）に依らない所（serve の `layout` の答えの読み方・場面・見る向き・塗る形の並び）と、図の拡大・移動の操作の決まり（入力の読み方・囲んで拡大・戻る進む・縮尺の刻み）。3D と 2D のレイアウト、スポット図・機構のケラレの瞳・ガラスマップ（点と線の図）、解析の図（`lensbench-analysis` の図の記述を軸・線・色の図・凡例にする）。egui 無しで試験でき、ほかの描き方（GPU の頂点の束など）にも渡せる。塗る形の並びを SVG に書く口もあり、レポートと CLI の `--plot` の図も同じ描き手で描く |
| `crates/lensbench-gui` | GUI（`lensbench-gui`、eframe・egui）。パネルとアプリ。計算は serve と同じ API をプロセス内で呼ぶ |
| `crates/lensbench-web` | Web 版（GUI を wasm にしたもの） |
| `crates/lensbench-py` | Python バインディング（pyo3・maturin、ワークスペースのメンバー） |
| `clients/python` | `lensbench serve` の Python クライアントの試験（クライアントは `crates/lensbench-py/lensbench_client.py`、wheel に同梱） |
| `examples` | サンプルのプロジェクトファイル・組み合わせ・ユーザーカタログのレンズ・Python の例・serve のループの例 |
| `tests` | 照合とテストのデータ（下の「テスト用データ」） |
| `third_party` | 手を入れた依存の写し（winit の混在 DPI の修正など、`[patch]` で差し替え） |
| `docs` | このドキュメント（mdBook の元）と JSON スキーマ（`docs/schema`） |
| `scripts/check_public.py` | 公開できないファイル（メーカーのカタログなど）が入っていないかの検査。CI で全履歴に対して実行 |

メーカーのレンズ・ガラス・コーティングのカタログはこのリポジトリに含めない。ユーザーが手元のファイルを指定して読む。

## テスト用データ

- `tests/glass/`: refractiveindex.info のデータベース（CC0）から `scripts/make_test_glass.py` で作った AGF。メーカー配布のカタログではない
- `tests/verify/`: 照合試験の例題
- `tests/refs/`: lensbench 独自の処方のテスト光学系（トリプレット、チルト偏心、理想レンズ、非球面など）について OpticStudio で求めた基準値

## ライセンス

MIT または Apache-2.0 のどちらか（`LICENSE-MIT`、`LICENSE-APACHE`）。
