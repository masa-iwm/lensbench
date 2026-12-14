# ビルドとテスト

```
cargo build --release
cargo test --workspace --release        # CI は --profile ci（同じ最適化で LTO なし、ビルドが速い）
python3 scripts/check_public.py --history
```

試験は `--release` か `--profile ci` で回す。既定の debug（最適化なし）では追跡の核の関数のスタックの枠が約 1.5 MB になり、
光線を追跡する試験がスタックあふれで落ちる（`has overflowed its stack`）。debug で回すときはスレッドのスタックを広げる:
`RUST_MIN_STACK=16777216 cargo test -p lensbench-design --test it`（核だけ最適化する案は、核の debug のビルドが 30 秒から 12 分になるので採らない）

手元で直して組み直しを繰り返すときは、環境変数 `CARGO_PROFILE_CI_INCREMENTAL=true` で `--profile ci` を
インクリメンタルにすると、クレートの小さな変更の後の組み直しが数分の 1 になる（GUI のクレートで約 88 → 34 秒）。
付け外しで全部組み直しになるので、`CARGO_TARGET_DIR` を分けておく。CI とリリースは付けない。

速さ: `cargo bench -p lensbench-core --bench trace`（criterion。tests/refs の A0・C0・A2・C1 を 2 万本、1 スレッドと全コア）。
ほかの実装と同じシステム・光線数で比べるときは `cargo run --release -p lensbench-core --example bench -- system.zmx --rays 200000 --threads 4 --json`
（瞳の点列は `examples/bench.rs` の xorshift64 で再現できる）。
偏光なしの追跡と実光線エイミングは 16 本ずつまとめて追う（SIMD、x86_64 は AVX を実行時に選ぶ）。
結果は 1 本ずつの追跡とビット単位で同じ（`tests/batch.rs`）。比較用に `lensbench_core::par::with_batch(false, || ..)` の中では切れる（計算の文脈。作業のスレッドにも引き継ぐ）。
実光線エイミングは 1024 本以上のとき、格子の光線から初期値を当てはめて解く。格子は入力の瞳座標の範囲に置くので、同じ瞳座標でも
一度に追う光線の組（1024 本以上か未満か、座標の範囲）で結果がわずかに変わる（絞りでの位置はどちらも収束の許容差の範囲、tests/refs の像面で 2e-11 mm 以下。ビット単位の再現はスレッド数と
まとめ追跡の有無についてで、光線の組についてではない）。

### 試験の環境変数

テストのふるまいを変える環境変数（`LB_*` など）。ほかに `LENSBENCH_LANG` はエラーの文の言語（`.cargo/config.toml` で `en`）。

| 変数 | 効く所 | 意味 |
| --- | --- | --- |
| `LB_REFS_DIR` | 結合テスト（`tests/common.rs`）・照合 | 基準データ（`tests/refs`）のフォルダを差し替える |
| `LB_GLASS_DIR` | 結合テスト・照合 | テスト用ガラス（`tests/glass`）のフォルダを差し替える |
| `LB_REFS` | `lensbench-verify` の照合のテスト | 照合するケースの名前を絞る |
| `LB_PRINT_FWD` | `lensbench-optim` の試験 | 差分のヤコビアンの比べを標準エラーに出す（調べ用） |
| `LB_STEP_FILES` | `lensbench-project` の無視したテスト | 手元の STEP（`;` 区切り）を測って出す（`--ignored` で回す） |
| `LENSBENCH_UPDATE_SCHEMA` | `lensbench-design`・`lensbench-project` の schema の試験 | `docs/schema` の JSON スキーマを型から書き直す |
| `LENSBENCH_UPDATE_SAMPLES` | `lensbench-gui` の `sample_combos` の試験 | `examples/combos` の見本の組合せを作り直す |
| `LB_UPDATE_API` | `lensbench-sdk` の `tests/api.rs` | SDK の約束の型の一覧 `crates/lensbench-sdk/API.txt` を書き直す（変えたら [壊れる変更](changes.md) に書く） |
| `LB_UPDATE_EXPECT` | `lensbench-combo` の試験（`tests/unit/expect.rs` を使うもの） | 文書の操作の結果の期待値 `crates/lensbench-combo/tests/data/expect/*.txt` を書き直す（違いを読んでから） |
| `LB_PEEK_ROOT`・`LB_PEEK_GLASS`・`LB_PEEK_DUMP`・`LB_PEEK_UNREAD` | `lensbench-gui` の `readable_files_open_as_combos` | 組合せで開けるかを見るフォルダ・足すガラスのフォルダ・開けないファイルの組合せを書くフォルダ・読めない理由を出す |
| `LENSBENCH_BUILD_COMMIT` | ビルド（`crates/build_info.rs`） | ビルドの身元（`lensbench version`・`lensbench.__build__`）のコミット。git の無い所で組むときに与える（未コミットの変更の有無は「不明」になる） |
| `LENSBENCH_DOCS_URL` | `lensbench-gui` のビルド | ヘルプから開くマニュアルの場所を差し替える |
| `LENSBENCH_GPU_TRACE` | GPU の Huygens PSF | 段ごとの時間を標準エラーに出す（調べ用） |
| `LENSBENCH_TOUR_SIZE` | `lensbench-gui --tour` | 通し確認の窓の大きさ（`1024x700` など。無ければ 1600×1000、画面より大きければ画面の大きさ） |

## 第三者のライセンス

配る exe・wheel には第三者のクレート（egui の既定のフォント OFL・UFL を含む）が静的に入る。MIT・Apache-2.0・OFL は
バイナリの配布でも著作権表示とライセンス文の同梱を求めるので、配る zip には一覧を添える:

```
python scripts/third_party_licenses.py --out THIRD-PARTY-LICENSES.txt          # GUI・CLI（Windows 向けの依存）
python scripts/third_party_licenses.py --check                                  # 許すライセンスだけか（コピーレフトの混入を止める）
python scripts/third_party_licenses.py --root lensbench-py --manifest crates/lensbench-py/Cargo.toml --out THIRD-PARTY-LICENSES-py.txt
```

## ドキュメント

このサイトの元は `docs/`（mdBook、目次は `docs/SUMMARY.md`）。`scripts/build_docs.sh` で `target/book` に作る（mdbook と Python の
numpy・matplotlib が要る。GUI の画面は xvfb-run があれば撮る）。CLI・Python API のリファレンスと JSON スキーマの鍵の一覧（`scripts/gen_docs.py`）、
CLI の例の出力と図（`scripts/docs_examples.py`）、GUI の画面（`lensbench-gui --tour`）、Rust API（`cargo doc`）はそのたびに作り直すので、
リポジトリには入れない。main への push ごとに GitHub Pages に出る。
