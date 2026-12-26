#!/usr/bin/env bash
# wasm-opt（binaryen）を入れて PATH に足す: .github/scripts/install_binaryen.sh
# 版を上げるときは、リリースの .sha256 の値も一緒に書き換える
set -euo pipefail

v=version_123
sum=e959f2170af4c20c552e9de3a0253704d6a9d2766e8fdb88e4d6ac4bae9388fe

f="$RUNNER_TEMP/binaryen.tar.gz"
curl -sSfL -o "$f" "https://github.com/WebAssembly/binaryen/releases/download/$v/binaryen-$v-x86_64-linux.tar.gz"
echo "$sum  $f" | sha256sum -c -
tar xzf "$f" -C "$RUNNER_TEMP"
echo "$RUNNER_TEMP/binaryen-$v/bin" >> "$GITHUB_PATH"
