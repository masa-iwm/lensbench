#!/usr/bin/env bash
# Web 版をビルドして配る形のフォルダ（既定 target/web）を作る。docs/web.md
#
# wasm は画面用と計算用に分ける（lensbench-web の feature gui・worker）。3 つ作る:
# - そのまま（stable、gui）: 画面（index.html）。計算のコードは入らない
# - worker/（stable、worker）: 計算の Web Worker の 1 スレッドの版。どこでも動く
# - mt/（nightly、atomics、worker）: 計算の Web Worker の中で rayon のスレッドを使う版。ページが
#   cross-origin isolated（COOP/COEP のヘッダー）のときだけ使う（index.html・worker.js が選ぶ）
# どれも simd128 を使う。THREADS=0 で mt/ を作らない
#
# 要るもの: rustup の wasm32-unknown-unknown、mt/ には nightly（$NIGHTLY）と rust-src、
# wasm-bindgen-cli（Cargo.lock の wasm-bindgen と同じ版）、python3 と fonttools（日本語フォントを作る）。
# wasm-opt（binaryen）があれば小さくする
#
# 外の wasm のクレート（自分の feature gui・worker・threads から lensbench-sdk の feature gui（web と一緒で画面用）・
# web-worker・web-threads を選ぶもの）を組むときは、CRATE にそのパッケージ名、MANIFEST にその Cargo.toml を渡す。JS の口・
# ページは公開の Web 版のまま（出力の名前も lensbench_web.js に揃える）。docs/rust.md の「拡張の約束」
set -euo pipefail
OUT="$(realpath -m "${1:-target/web}")"
MANIFEST="${MANIFEST:+$(realpath "$MANIFEST")}"
cd "$(dirname "$0")/.."
CRATE="${CRATE:-lensbench-web}"
TD="$(realpath -m "${CARGO_TARGET_DIR:-target}")"
WASM="${CRATE//-/_}.wasm"
PROFILE="${PROFILE:-release}"
THREADS="${THREADS:-1}"
NIGHTLY="${NIGHTLY:-nightly-2026-10-15}"

bindgen() { # wasm 出力先
  wasm-bindgen --target web --no-typescript --out-name lensbench_web --out-dir "$2" "$1"
  if command -v wasm-opt >/dev/null; then
    wasm-opt -O2 --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext \
      --enable-mutable-globals --enable-reference-types --enable-simd --enable-threads \
      "$2/lensbench_web_bg.wasm" -o "$2/lensbench_web_bg.wasm"
  elif [ -n "${REQUIRE_WASM_OPT:-}" ]; then
    echo "wasm-opt（binaryen）が無い" >&2; exit 1
  fi
  # Cloudflare Pages は 1 ファイル 25 MiB まで（限定公開の版の配備と同じ上限で見る）。限定公開の版は 3 つとも
  # gzip で置く（ページと worker.js がほどいて読む）ので、gzip した大きさで見る。GitHub Pages は 100 MB まで
  local n f="$2/lensbench_web_bg.wasm"
  n=$(gzip -9 -n -c "$f" | wc -c)
  echo "$f: $(($(stat -c %s "$f") / 1000000)) MB（gzip で $((n / 1000000)) MB）"
  [ "$n" -lt $((25 * 1048576)) ] || { echo "gzip した wasm が 25 MiB を超える" >&2; exit 1; }
}

st() { # feature 出力先（同じ target に続けて作るので、作るたびに bindgen へ回す）
  RUSTFLAGS="-C target-feature=+simd128" \
    cargo build --profile "$PROFILE" --target wasm32-unknown-unknown "${PKG[@]}" --lib \
    --no-default-features --features "$1" --target-dir "$TD"
  bindgen "$TD/wasm32-unknown-unknown/$PROFILE/$WASM" "$2"
}
if [ -n "$MANIFEST" ]; then PKG=(--manifest-path "$MANIFEST"); else PKG=(-p "$CRATE"); fi
rm -rf "$OUT"
mkdir -p "$OUT/fonts"
st gui "$OUT"
st worker "$OUT/worker"
if [ "$THREADS" != 0 ]; then
  # 共有メモリ（外から渡す）とスレッドごとの TLS の口。上限は 4 GiB（既定のままだと足りない）
  L="-C link-arg=--shared-memory -C link-arg=--import-memory -C link-arg=--max-memory=4294967296"
  L="$L -C link-arg=--export=__wasm_init_tls -C link-arg=--export=__tls_size"
  L="$L -C link-arg=--export=__tls_align -C link-arg=--export=__tls_base"
  RUSTFLAGS="-C target-feature=+atomics,+bulk-memory,+simd128 $L" \
    cargo "+$NIGHTLY" build --profile "$PROFILE" --target wasm32-unknown-unknown "${PKG[@]}" --lib \
    --no-default-features --features threads -Z build-std=panic_abort,std --target-dir "$TD/mt"
  bindgen "$TD/mt/wasm32-unknown-unknown/$PROFILE/$WASM" "$OUT/mt"
  # wasm-bindgen-rayon のスレッドの補助は '../../..'（バンドラ向け）で本体を読むので、ファイルを名指しにする
  H=$(find "$OUT/mt/snippets" -name workerHelpers.js)
  grep -q "import('../../..')" "$H"
  sed -i "s#import('../../..')#import('../../../lensbench_web.js')#" "$H"
  # スレッドが止まったら（panic・wasm の trap）、その理由を見張りに渡してもらう（渡さないと計算が止まったまま待ち続ける）
  grep -q '^  pkg.wbg_rayon_start_worker(receiver);' "$H"
  sed -i 's#^  pkg.wbg_rayon_start_worker(receiver);#  try { pkg.wbg_rayon_start_worker(receiver); } catch (e) { pkg.thread_failed(String((e \&\& e.stack) || e)); throw e; }#' "$H"
fi
cp crates/lensbench-web/web/{index.html,cloud.html,_headers,icon.png,worker.js,monitor.js,coi.js} "$OUT/"
python3 scripts/web_font.py "$OUT/fonts/jp.ttf"
ls -la "$OUT" "$OUT/fonts"
