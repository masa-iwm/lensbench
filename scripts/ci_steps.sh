#!/usr/bin/env bash
# 公開の CI のジョブの中身（コマンド）。公開の CI（.github/workflows/ci.yml）と、書き出す前に非公開の中で回す
# 手動の workflow（非公開側）の両方から呼ぶ。食い違いを防ぐため、
# コマンドはここだけに置く。ツールチェーン・キャッシュ・Python・Node・mdbook などの用意は呼ぶ側の workflow が行う。
#   scripts/ci_steps.sh <段>   段: test | readback | extension | web | python
# 環境変数: FEAT（test の cargo の追加引数。Windows は --no-default-features）、P（python のプロファイル。既定 ci）
set -euo pipefail
cd "$(dirname "$0")/.."

step=${1:?usage: ci_steps.sh test|readback|extension|web|python}

case "$step" in
  test)
    cargo fmt --all --check
    cargo clippy --locked --workspace --all-targets -- -D warnings
    # nextest で exe をまたいで並べて回す（.config/nextest.toml）
    # shellcheck disable=SC2086
    cargo nextest run --locked --profile ci --cargo-profile ci --workspace ${FEAT:-}
    # doctest は nextest が回さないので別に。Windows では回さない: 動くのは core の 2 件だけで OS に依らず、
    # そのために GUI のクレートを普通の lib として組み直して約 5 分かかる（--exclude で外すと依存の features が変わり、もっと組み直す）
    if [ "${RUNNER_OS:-}" != Windows ]; then
      # shellcheck disable=SC2086
      cargo test --locked --doc --workspace --profile ci ${FEAT:-}
    fi
    ;;
  readback)
    cargo build --locked --profile ci -p lensbench-cli
    python -m pip install -r tests/readback/requirements.txt
    python -m pytest -q tests/readback
    ;;
  extension)
    cp Cargo.lock examples/extension/Cargo.lock
    cargo clippy --manifest-path examples/extension/Cargo.toml --all-features --all-targets -- -D warnings
    cargo test --manifest-path examples/extension/Cargo.toml --profile ci --features gui
    # Web 版の入口（画面用・計算の Web Worker 用の wasm。組み立て全体と起動は web が公開の Web 版で見る）
    rustup target add wasm32-unknown-unknown
    for f in gui worker; do
      cargo clippy --manifest-path examples/extension/Cargo.toml --lib --target wasm32-unknown-unknown \
        --features "$f" -- -D warnings
    done
    ;;
  web)
    cargo clippy --locked --target wasm32-unknown-unknown -p lensbench-web -p lensbench-gui -p lensbench-gui-base -p lensbench-gui-model -p lensbench-gui-run -p lensbench-gui-kit -p lensbench-draw -- -D warnings
    # 画面用・計算用の wasm は feature を片方だけにして作る（scripts/build_web.sh）。片方だけでも通るか
    cargo clippy --locked --target wasm32-unknown-unknown -p lensbench-web --no-default-features --features gui -- -D warnings
    cargo clippy --locked --target wasm32-unknown-unknown -p lensbench-web --no-default-features --features worker -- -D warnings
    # simd128 の経路（AᵀA の gram_block_simd128 など）: core を wasm32-wasip1 ＋ simd128 で検査
    RUSTFLAGS="-C target-feature=+simd128" \
      cargo clippy --locked -p lensbench-core --target wasm32-wasip1 --all-targets -- -D warnings
    python -m pip install fonttools==4.69.1
    REQUIRE_WASM_OPT=1 scripts/build_web.sh target/web
    # wasm32-wasip1 の試験は wasmtime で回す（Node 22 の WASI は .wasm によって SIGSEGV で落ち続けることがあり、
    # 手元では再現しない）。試験は env!("CARGO_MANIFEST_DIR") からの絶対パスで tests/ を読むので、
    # リポジトリの根を同じパスで見せる
    export RUSTFLAGS="-C target-feature=+simd128"
    export CARGO_TARGET_WASM32_WASIP1_RUNNER="wasmtime run --dir . --dir $PWD::$PWD"
    # simd128 の gram_block が gram_tiles とビットまで同じこと（試験 1 本を WASI で。試験は analysis の結合試験 it にある）
    cargo test -p lensbench-analysis --test it --target wasm32-wasip1 column_basis_and_gram_match_the_row_forms
    # まとめ追跡（wasm は f64x2 を名指し、8 本ずつ）が 1 本ずつの追跡とビットまで同じこと
    cargo test --release -p lensbench-core --target wasm32-wasip1 --test batch
    unset RUSTFLAGS CARGO_TARGET_WASM32_WASIP1_RUNNER
    npm install --no-save playwright@1.55.0 && npx playwright install chromium
    # スレッドあり（ヘッダーあり）・GitHub Pages と同じ（ヘッダーなし、coi.js で付け直す）・1 スレッド（?st）
    EXPECT_MT=1 node scripts/web_smoke.mjs target/web web-smoke.png
    HEADERS=0 EXPECT_MT=1 node scripts/web_smoke.mjs target/web web-smoke-coi.png
    ST=1 node scripts/web_smoke.mjs target/web web-smoke-st.png
    ;;
  python)
    P=${P:-ci}
    cargo build --locked --profile "$P" -p lensbench-cli
    exe="$PWD/target/$P/lensbench"
    if [ "${RUNNER_OS:-}" = Windows ]; then exe=$(cygpath -m "$exe.exe"); fi
    export LENSBENCH_CLI="$exe" LENSBENCH_EXE="$exe"
    python -m pip install maturin==1.17.3 numpy==2.5.4 pytest==9.2.0 mypy==2.5.0
    maturin build --locked --profile "$P" -m crates/lensbench-py/Cargo.toml -o dist
    python -m pip install --no-index --find-links dist lensbench
    python -m pytest -q crates/lensbench-py/tests
    # serve のクライアントと図を描く lensbench_plot が wheel に入っているか
    (cd "${RUNNER_TEMP:-/tmp}" && python -c "import lensbench_client, lensbench_plot")
    # 型スタブ: 実行時のモジュールとの照合と、例題の型検査
    python -m mypy.stubtest lensbench --allowlist crates/lensbench-py/stubtest-allowlist.txt
    python -m mypy --strict examples/python
    # serve の Python クライアントと解析ループの例。例は 1 回の往復の時間を出す
    python -m pytest -q clients/python/tests
    python examples/loop/serve_loop.py
    ;;
  *)
    echo "unknown step: $step" >&2
    exit 2
    ;;
esac
