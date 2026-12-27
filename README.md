# lensbench

カタログレンズを組み合わせた光学系の評価・最適化のための光線追跡ツール（順次の追跡が主、迷光・干渉計向けに非順次の追跡も。開発中）。
A ray-tracing tool for evaluating and optimizing systems built from stock lenses (mainly sequential, with non-sequential tracing for stray light and interferometers; work in progress).

**ドキュメント: https://masa-iwm.github.io/lensbench/** （使い方・CLI・Python・Rust API）、**Web 版: https://masa-iwm.github.io/lensbench/app/**

- Windows の GUI（インストール不要の単一 exe）、Linux・Windows の CLI、Python、ブラウザの Web 版
- .zmx（面のまま、またはレンズごと）と AGF のガラスカタログを読み、カタログのレンズをブロックで組む
- スポット・波面・Zernike・MTF・PSF・イメージシミュレーション・簡易 POP・ゴースト・干渉縞・コーティングと偏光、非順次の追跡と迷光（散乱・機構部品）、最適化・モンテカルロ公差・ズーム・カタログレンズの差し替え
- BS で分岐する干渉計・往復のシステムを状態と光束で持つプロジェクトファイル、機構部品（チューブ・マウント）とレイアウトの 2D・3D・STEP のエクスポート、GUI から Python のスクリプトを流すパネル
- 計算結果は OpticStudio の出力と数値で照合している（照合に使った基準データは `tests/` に置く）
- 言語: エラー・CLI の文言は英語が元で、日本語の訳を出来るだけ付ける（`LENSBENCH_LANG=ja`・`en`、無ければ OS の言語）。GUI は日本語と英語を選べる。ドキュメントは日本語。エラーの文の英語への移しかえは途中（まだ日本語だけの文がある）

Zemax および OpticStudio は Ansys, Inc. の商標です。lensbench は Ansys とは関係がなく、その製品の互換品ではありません。

## すぐ試す

CLI だけなら速くできる（GUI・Web 版・Python は作らない）:

```sh
cargo build --release -p lensbench-cli
target/release/lensbench spot tests/refs/A0/system.zmx --glass-dir tests/glass
# examples のプロジェクトはレンズカタログを渡す（ガラスは同梱の SCHOTT・OHARA で足りる）
target/release/lensbench info examples/projects/P8_catalog_two.json --lens-catalog examples/lenses
```

Windows の GUI と CLI の exe は [Releases](https://github.com/masa-iwm/lensbench/releases) の `lensbench-win64-<版>.zip`（v0.5.0 から。インストール不要）。

GUI を作るときは `cargo build --release -p lensbench-gui` のあと `target/release/lensbench-gui examples/projects/P8_catalog_two.json`。
このリポジトリの main はリリースのときに進む。リリースの直後は CI の成果物（`lensbench-gui-windows`・`wheel-<OS>`、7 日で消える）からも exe と Python の wheel を取れる。

## ドキュメント

使い方・CLI・Python・Rust API・構成（ディレクトリごとの中身）は **https://masa-iwm.github.io/lensbench/** 。
元は `docs/`（mdBook）で、ビルドとテストの手順は [ビルドとテスト](https://masa-iwm.github.io/lensbench/build.html)。

メーカーのレンズ・ガラス・コーティングのカタログはこのリポジトリに含めない。ユーザーが手元のファイルを指定して読む（同梱の SCHOTT・OHARA は refractiveindex.info のデータベース（CC0）から作った屈折率だけのもの）。

開発は非公開側でまとめて行い、このリポジトリの main へは公開してよい部分を書き出しています。このリポジトリでは Pull Request を受け付けていません（Issue は受け付けます）。
コードの書き方の約束は [CONTRIBUTING.md](CONTRIBUTING.md)。

## ライセンス

MIT または Apache-2.0 のどちらか（`LICENSE-MIT`、`LICENSE-APACHE`）。
