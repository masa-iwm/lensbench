//! 積和 a·b + c の融合（FMA 命令。丸めが 1 回）。
//!
//! 重い内側のループ（sin・cos の多項式、Huygens の和、MTF の瞳の補間など）は、融合する版（`F = true`）と
//! しない版を 1 本のジェネリックなコードで書き、x86_64 で AVX2・FMA のある CPU では融合する版を実行時に選ぶ。
//! 融合すると末尾の桁が変わる（解析の値で相対 1e-14 前後）。数値の約束（docs/numerics.md）:
//!
//! - 同じ実行ファイル・同じ CPU では、スレッド数によらず同じビット
//! - CPU の種類（FMA の有無）・Web 版（wasm、融合しない）の違いは相対 1e-12 程度まで
//!
//! 融合する版を呼ぶのは `#[target_feature(enable = "avx2,fma")]` の関数の中だけ（それ以外で
//! [`madd`]`::<true>` を使うと FMA をソフトで計算して遅い）。

/// a·b + c。F なら融合（丸め 1 回）、でなければ積と和（丸め 2 回）
#[inline(always)]
pub fn madd<const F: bool>(a: f64, b: f64, c: f64) -> f64 {
    if F {
        a.mul_add(b, c)
    } else {
        a * b + c
    }
}

/// CPU が AVX2・FMA を持つか（融合する版を選べるか）
pub fn cpu() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// 融合する版を使うか: CPU が持ち、[`crate::par::with_fma`] で切られていない
pub fn enabled() -> bool {
    cpu() && crate::par::fma_allowed()
}
