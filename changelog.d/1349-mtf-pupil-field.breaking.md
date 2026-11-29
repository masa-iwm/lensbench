- **`analysis::Mtf` に欄 `pupil`**: 使った瞳の標本の数（`Option<usize>`）の欄を足したので、Rust で `Mtf { .. }` の式で作っている
  コードは `pupil` を足す（`None` でよい）。JSON・Python の出力は鍵が増えただけ
