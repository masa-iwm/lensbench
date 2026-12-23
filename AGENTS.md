# AGENTS.md

AI エージェントと、このリポジトリに初めて入る人のための入口です。ここに置くのは「どこに何が書いてあるか」と、
作業の前に知っておく決まりだけで、説明そのものは各文書が正です。Claude Code は隣の `CLAUDE.md` からこのファイルを読みます。

## これは何か

- lensbench は、カタログレンズを組み合わせた光学系の評価・最適化のための光線追跡ツール（.zmx を読む。Windows の GUI、
  Linux と Windows の CLI、Python、Web 版）。概要は `README.md`、マニュアルの元は `docs/`（目次は `docs/SUMMARY.md`）
- 開発は非公開側でまとめて行い、この木はそこから書き出される。**このリポジトリは Pull Request を受け付けていない**ので、
  直したい所・足したい所は Issue に書く。main は書き出しのとき（ふつうはリリース）にだけ進む
- ドキュメント・コメント・Issue は日本語、識別子は英語（`CONTRIBUTING.md`）

## lensbench を使う側のエージェントへ

自分のプログラムから計算を呼ぶだけなら、この木を書き換える必要はありません。

| したいこと | 読む所 |
| --- | --- |
| コマンドで解析する（結果は `--json`） | `docs/cli.md`、`lensbench <解析> --help` |
| 別のアプリから繰り返し呼ぶ（常駐の serve・watch） | `docs/serve.md`、`clients/python`、`examples/loop` |
| Python から使う | `docs/python-guide.md`、`docs/python.md`、`examples/python` |
| Rust のライブラリとして使う・解析やプラグインを外のクレートから足す | `docs/rust.md`、`examples/extension`（約束の型は `crates/lensbench-sdk/API.txt`） |
| プロジェクトファイル（ブロック・状態・光束）を書く | `docs/project-file.md`、`docs/schema/`、`examples/projects` |
| 番号の始まり・単位・省いたときの既定 | `docs/conventions.md` |
| 結果が OpticStudio と違うとき | `docs/os-diff.md` |
| 版を上げて動かなくなったとき | `docs/changes.md`、`CHANGELOG.md` |

- 視野・波長・構成の番号は 1 始まり、面は 0 始まり、長さは mm、波長は µm（`docs/conventions.md`）
- 結果はスレッド数によらず同じビットになる。どのビルドで出した結果かは `lensbench version --json` で残せる（`docs/numerics.md`）
- メーカーのレンズ・ガラス・コーティングのカタログは入っていない。手元のファイルを `--glass-dir`・`--lens-catalog` で渡す

## 構成

| 場所 | 中身 |
| --- | --- |
| `crates/` | 本体のクレート。入口は `lensbench-cli`（CLI）・`lensbench-gui`（GUI）・`lensbench-py`（Python）・`lensbench-web`（Web 版）・`lensbench-sdk`（拡張の口）。層と依存の向きは `docs/rust.md` |
| `docs/` | マニュアル（mdBook）。`docs/schema/` は JSON スキーマ（型から生成） |
| `examples/` | 見本のプロジェクト・レンズ・Python・拡張の雛形 |
| `tests/` | OpticStudio と照合した基準データ（`tests/refs`）と試験用のガラス |
| `clients/python` | serve のクライアント |
| `scripts/` | 検査・ドキュメント・Web 版のビルドの道具 |
| `third_party/` | 手を入れて持っている外のクレート（公開元のライセンスのまま） |
| `changelog.d/` | 変更の記録の断片 |

## ビルドと試験

ツールチェーンは `rust-toolchain.toml` で固定しています。手順と環境変数の表は `docs/build.md`。

```sh
cargo build --release -p lensbench-cli            # CLI だけ（速い）。GUI は -p lensbench-gui
cargo test --locked --profile ci -p <クレート>     # 試験。全部なら --workspace（CI は cargo t = nextest）
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
python3 scripts/check_public.py                   # 置いてはいけないファイルが無いか
python3 scripts/changelog.py check                # 変更の記録の断片の形
```

- 試験は必ず `--profile ci`（か `--release`）で回す（debug の `opt-level = 0` は光線追跡や照合の試験が非常に遅いため）
- Web 版に入るクレートを変えたら wasm でも通す:
  `cargo clippy --locked --target wasm32-unknown-unknown -p lensbench-web -p lensbench-gui -p lensbench-gui-base -p lensbench-gui-model -p lensbench-gui-run -p lensbench-gui-kit -p lensbench-draw -- -D warnings`。
  wasm では `std::time::Instant` が panic する
- Python の口を変えたら型スタブを作り直す（`crates/lensbench-py/tools/gen_stubs.py`、検査は `--check`）
- プロジェクト・設計の型を変えたらスキーマを作り直す（`LENSBENCH_UPDATE_SCHEMA=1` で schema の試験を回す）。
  拡張の約束の型を変えたら `LB_UPDATE_API=1`（`docs/build.md` の表）
- CI がすることは `.github/workflows/ci.yml` が正（Linux と Windows の試験、GUI の exe、ドキュメント、拡張の雛形、Web 版、Python）

## コードを変えるときの決まり

- 書き方（言葉・文言と訳・コメント・OpticStudio との照合の書き方）は `CONTRIBUTING.md`
- **物理的に正しいことを優先する。** OpticStudio と結果が違っても、理由を確かめずに合わせない。違いは `docs/os-diff.md` に書く
- **過去互換のコードは持たない。** 版の付け方は `docs/versioning.md`。形式・CLI・Python API を変えたら `breaking` の断片と
  `docs/changes.md` に移し方を書き、古い書き方を読む分岐や別名を残さない
- 利用者に見える変更は `changelog.d/` に断片のファイルを 1 つ足す（`changelog.d/README.md`）。`CHANGELOG.md` は直接書き換えない
- 誤った結果を直すときは、直す前は落ちる回帰試験を足す。試験を消す・飛ばす・許容差を広げる、で通さない
- 利用者に見える文言（GUI・誤り・CLI の説明）は英語を元にし、日本語の訳を訳の表に足す（表の場所と文末の決まりは `CONTRIBUTING.md`）
- GUI に道具の窓・パネル・欄を足したら、操作の筋書きの試験（`crates/lensbench-gui/src/app/ui_tests/flows`）を 1 つ足す
- 速さは小さい系だけで測らない（面の多い系・マルチコンフィグ・機構部品つきの系でも測る。`scripts/bench_*.py`）

## 置いてはいけないもの・してはいけないこと

- メーカーのカタログとそれを変換したもの（ZMF・メーカーの AGF・COATING.DAT・暗号化コーティング）を置かない（`scripts/check_public.py` が止める）
- 暗号化されたコーティング（.ZEC）を復号するコードを書かない・使わない（測った係数の表を使う。`docs/coatings.md`）
- 人の名前・メール・手元の絶対パス・秘密（トークン・鍵）をファイルに書かない
- 大きいファイル（1 MB を超えるもの）を足さない。基準データを足すときは出どころ（OpticStudio の版・測り方）を添える
